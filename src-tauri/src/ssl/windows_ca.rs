//! # mkcert-CA im Windows-Trust-Store (nur WSL)
//!
//! Unter WSL läuft der Browser meist unter Windows. `mkcert -install` trägt
//! die CA aber nur in die Linux-Trust-Stores ein – der Windows-Browser warnt
//! dann weiterhin.
//!
//! ## Eintragen ([`install`])
//! `certutil.exe -user -addstore Root <Windows-Pfad zu rootCA.pem>` direkt
//! per Argumentliste – ohne Shell und ohne Terminal-Dock (Shells wie fish
//! oder tcsh werten `\\` bzw. `!` auch in `'…'` aus). `-user`: Store des
//! aktuellen Windows-Benutzers, keine Admin-Rechte nötig; Windows zeigt
//! selbst einen Bestätigungsdialog (deshalb [`INSTALL_TIMEOUT`]).
//! [`addstore_command`] liefert denselben Befehl nur noch als Anzeigetext
//! zum Kopieren.
//!
//! `certutil.exe` wird über einen absoluten Pfad aufgerufen
//! ([`certutil_path`], per `wslpath -u`), nicht über den `PATH` – das
//! funktioniert auch mit `appendWindowsPath=false`.
//!
//! ## Vertrauen
//! Eingetragen wird nur eine CA, deren `rootCA.pem` und CAROOT-Verzeichnis
//! dem aktuellen Benutzer gehören und weder für Gruppe noch für andere
//! beschreibbar sind ([`trust_problem`]) – sonst könnte ein anderer Benutzer
//! eine eigene CA unterschieben.
//!
//! ## Prüfung „in Windows installiert“
//! `certutil.exe -user -verifystore Root <SHA1-Thumbprint>`; Exit 0 =
//! installiert ([`interpret_exit`]). Der Thumbprint ist der SHA-1 der
//! DER-Bytes des Zertifikats. Dafür gibt es hier einen kleinen
//! Base64-Decoder und eine SHA-1-Implementierung: keine neue Crate, kein
//! zusätzlicher Prozess (`sha1sum`), rein und mit Testvektoren prüfbar.
//! SHA-1 dient nur als Kennung des Zertifikats (so adressiert Windows es),
//! nicht der Sicherheit.
//!
//! Alle Aufrufe laufen im Hintergrund-Thread mit Timeout; das Ergebnis der
//! Prüfung wird zwischengespeichert ([`CACHE_TTL`], „installiert“ dauerhaft
//! pro Thumbprint), ein ausdrücklicher Refresh oder [`install`] prüft neu.

use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::ROOT_CA_FILE;
use crate::system::path::is_executable;
use crate::system::process::{run_captured, Outcome};

/// Zeitlimit für `certutil.exe -verifystore`.
pub(crate) const VERIFY_TIMEOUT: Duration = Duration::from_secs(5);

/// Zeitlimit für `certutil.exe -addstore` (Windows-Bestätigungsdialog).
pub(crate) const INSTALL_TIMEOUT: Duration = Duration::from_secs(120);

/// Zeitlimit für `wslpath`.
const WSLPATH_TIMEOUT: Duration = Duration::from_secs(5);

/// So lange gilt ein Ergebnis „nicht installiert“/„nicht prüfbar“.
pub(crate) const CACHE_TTL: Duration = Duration::from_secs(60);

/// Programmname im Anzeigetext ([`addstore_command`]).
const CERTUTIL: &str = "certutil.exe";

/// Windows-Pfad von certutil (für `wslpath -u`).
const CERTUTIL_WINDOWS: &str = r"C:\Windows\System32\certutil.exe";

/// Fallback, falls `wslpath -u` scheitert.
pub(crate) const CERTUTIL_FALLBACK: &str = "/mnt/c/Windows/System32/certutil.exe";

/// Maximale Länge übernommener Ausgaben von `wslpath`.
const WSLPATH_OUTPUT_LIMIT: usize = 4096;

/// Zuletzt ermitteltes Ergebnis.
struct CacheEntry {
    thumbprint: String,
    installed: Option<bool>,
    at: Instant,
}

static CACHE: Mutex<Option<CacheEntry>> = Mutex::new(None);

/// Windows-Status der CA fürs Frontend.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct WindowsCaStatus {
    /// Befehl als Anzeigetext zum Kopieren (oder `None`).
    pub command: Option<String>,
    /// `Some(true)` installiert, `Some(false)` nicht, `None` nicht prüfbar.
    pub installed: Option<bool>,
    /// Warum die CA nicht eingetragen werden darf (siehe [`trust_problem`]).
    pub blocked_reason: Option<String>,
    /// SHA-1-Thumbprint zum Abgleich im Windows-Dialog
    /// ([`display_thumbprint`]).
    pub thumbprint: Option<String>,
}

/// Die geprüfte CA-Datei.
struct PreparedCa {
    /// Kanonischer Pfad zu `rootCA.pem`.
    file: PathBuf,
    /// Thumbprint (Kleinbuchstaben-Hex), falls lesbar.
    thumbprint: Option<String>,
    /// Grund, die CA nicht einzutragen.
    blocked: Option<String>,
}

/// Ermittelt Befehl, Status und Thumbprint (nur unter WSL aufrufen).
/// Blockiert nicht den aufrufenden Thread.
///
/// # Arguments
/// * `ca_root` - CAROOT von mkcert.
/// * `refresh` - Zwischenspeicher ignorieren und neu prüfen.
pub(crate) async fn status(ca_root: &Path, refresh: bool) -> WindowsCaStatus {
    let ca_root = ca_root.to_path_buf();
    tokio::task::spawn_blocking(move || status_blocking(&ca_root, refresh))
        .await
        .unwrap_or_default()
}

/// Trägt die CA in den Windows-Store des Benutzers ein (nur unter WSL).
/// Danach ist der Zwischenspeicher geleert.
///
/// # Errors
/// Verständliche deutsche Meldung (nicht vertrauenswürdig, abgebrochen,
/// Timeout, certutil nicht startbar).
pub(crate) async fn install(ca_root: &Path) -> Result<(), String> {
    let ca_root = ca_root.to_path_buf();
    tokio::task::spawn_blocking(move || install_blocking(&ca_root))
        .await
        .map_err(|e| format!("Eintragen fehlgeschlagen: {e}"))?
}

/// Blockierende Variante von [`status`].
fn status_blocking(ca_root: &Path, refresh: bool) -> WindowsCaStatus {
    let prepared = match prepare(ca_root) {
        Ok(p) => p,
        Err(e) => {
            log::warn!("mkcert-CA kann nicht geprüft werden: {e}");
            return WindowsCaStatus {
                blocked_reason: Some(e),
                ..WindowsCaStatus::default()
            };
        }
    };
    let installed = prepared
        .thumbprint
        .as_deref()
        .and_then(|t| cached_or_verify(t, refresh));
    let command = if prepared.blocked.is_some() {
        None
    } else {
        windows_path(&prepared.file).and_then(|win| {
            let cmd = addstore_command(&win);
            if cmd.is_none() {
                log::warn!(
                    "Windows-Pfad der mkcert-CA enthält Zeichen, die im Anzeige-Befehl \
                     nicht erlaubt sind (', Steuerzeichen oder Nicht-ASCII): {win:?}"
                );
            }
            cmd
        })
    };
    WindowsCaStatus {
        command,
        installed,
        blocked_reason: prepared.blocked,
        thumbprint: prepared.thumbprint.as_deref().map(display_thumbprint),
    }
}

/// Blockierende Variante von [`install`].
fn install_blocking(ca_root: &Path) -> Result<(), String> {
    let prepared = prepare(ca_root)?;
    if let Some(reason) = prepared.blocked {
        return Err(reason);
    }
    let win = windows_path(&prepared.file).ok_or_else(|| {
        "Der Windows-Pfad der mkcert-CA konnte nicht ermittelt werden (wslpath).".to_string()
    })?;
    if win.chars().any(char::is_control) {
        return Err("Der Windows-Pfad der mkcert-CA enthält Steuerzeichen.".into());
    }
    log::info!("Trage mkcert-CA in den Windows-Store ein: {win}");
    let outcome = run_captured(certutil_path(), &addstore_args(&win), INSTALL_TIMEOUT, 0);
    clear_cache();
    install_result(&outcome)
}

/// Kanonisiert CAROOT und `rootCA.pem`, prüft Besitz/Rechte und liest den
/// Thumbprint.
fn prepare(ca_root: &Path) -> Result<PreparedCa, String> {
    let dir = ca_root
        .canonicalize()
        .map_err(|e| format!("Das CAROOT-Verzeichnis ist nicht lesbar: {e}"))?;
    if !dir.is_absolute() || !dir.starts_with("/") {
        return Err("Das CAROOT-Verzeichnis hat keinen absoluten Pfad.".into());
    }
    let file = dir
        .join(ROOT_CA_FILE)
        .canonicalize()
        .map_err(|e| format!("{ROOT_CA_FILE} ist nicht lesbar: {e}"))?;
    let my_uid = std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .map_err(|e| format!("Aktueller Benutzer nicht ermittelbar: {e}"))?;
    let dir_meta = std::fs::metadata(&dir).map_err(|e| e.to_string())?;
    let file_meta = std::fs::metadata(&file).map_err(|e| e.to_string())?;
    let blocked = trust_problem(
        "Das CAROOT-Verzeichnis",
        dir_meta.uid(),
        dir_meta.mode(),
        my_uid,
    )
    .or_else(|| trust_problem(ROOT_CA_FILE, file_meta.uid(), file_meta.mode(), my_uid))
    .map(|detail| format!("Die mkcert-CA wird nicht in Windows eingetragen: {detail}"));
    let thumbprint = std::fs::read_to_string(&file)
        .ok()
        .and_then(|pem| thumbprint(&pem));
    if thumbprint.is_none() {
        log::warn!("Thumbprint der mkcert-CA konnte nicht ermittelt werden");
    }
    Ok(PreparedCa {
        file,
        thumbprint,
        blocked,
    })
}

/// Prüft Besitz und Rechte einer CA-Datei bzw. ihres Verzeichnisses (reine
/// Funktion).
///
/// # Arguments
/// * `what`   - Bezeichnung für die Meldung.
/// * `owner`  - UID des Besitzers.
/// * `mode`   - Rechte (`st_mode`).
/// * `my_uid` - UID des App-Prozesses.
///
/// # Returns
/// Begründung, falls nicht vertrauenswürdig.
pub(crate) fn trust_problem(what: &str, owner: u32, mode: u32, my_uid: u32) -> Option<String> {
    if owner != my_uid {
        return Some(format!(
            "{what} gehört nicht dem aktuellen Benutzer (UID {owner} statt {my_uid})."
        ));
    }
    if mode & 0o022 != 0 {
        return Some(format!(
            "{what} ist für Gruppe oder andere beschreibbar (Rechte {:o}). \
             Bitte mit „chmod go-w“ korrigieren.",
            mode & 0o777
        ));
    }
    None
}

/// Wertet das Ergebnis von `certutil -addstore` aus (reine Funktion).
pub(crate) fn install_result(outcome: &Outcome) -> Result<(), String> {
    match outcome {
        Outcome::Exited { code: Some(0), .. } => Ok(()),
        Outcome::Exited { code, .. } => Err(format!(
            "Die mkcert-CA wurde nicht in Windows eingetragen – der Bestätigungsdialog \
             wurde abgebrochen oder certutil meldete einen Fehler (Exit-Code {}).",
            code.map_or_else(|| "?".to_string(), |c| c.to_string())
        )),
        Outcome::TimedOut => Err(format!(
            "Keine Bestätigung innerhalb von {} Sekunden – die mkcert-CA wurde nicht \
             eingetragen. Bitte erneut versuchen.",
            INSTALL_TIMEOUT.as_secs()
        )),
        Outcome::SpawnFailed(e) if crate::system::open::interop_broken(false, true, e) => {
            Err(crate::system::open::ERR_WSL_INTEROP.to_string())
        }
        Outcome::SpawnFailed(e) => Err(format!("{CERTUTIL} konnte nicht gestartet werden: {e}")),
    }
}

/// Leert den Zwischenspeicher der Prüfung.
fn clear_cache() {
    if let Ok(mut cache) = CACHE.lock() {
        *cache = None;
    }
}

/// Liefert das zwischengespeicherte Ergebnis oder prüft per certutil neu.
fn cached_or_verify(thumbprint: &str, refresh: bool) -> Option<bool> {
    if !refresh {
        if let Ok(cache) = CACHE.lock() {
            if let Some(entry) = cache.as_ref() {
                if cache_is_fresh(entry, thumbprint, entry.at.elapsed()) {
                    return entry.installed;
                }
            }
        }
    }
    let args: Vec<OsString> = verify_args(thumbprint)
        .into_iter()
        .map(Into::into)
        .collect();
    let installed = match run_captured(certutil_path(), &args, VERIFY_TIMEOUT, 0) {
        Outcome::Exited { code, .. } => interpret_exit(code),
        other => {
            log::info!("Windows-CA nicht prüfbar: {other:?}");
            None
        }
    };
    if let Ok(mut cache) = CACHE.lock() {
        *cache = Some(CacheEntry {
            thumbprint: thumbprint.to_string(),
            installed,
            at: Instant::now(),
        });
    }
    installed
}

/// Ein Cache-Eintrag gilt für denselben Thumbprint: „installiert“ dauerhaft,
/// sonst [`CACHE_TTL`] lang.
///
/// # Arguments
/// * `age` - Alter des Eintrags.
fn cache_is_fresh(entry: &CacheEntry, thumbprint: &str, age: Duration) -> bool {
    entry.thumbprint == thumbprint && (entry.installed == Some(true) || age < CACHE_TTL)
}

/// Absoluter Pfad zu `certutil.exe` (einmal ermittelt, siehe
/// [`choose_certutil`]).
fn certutil_path() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        let resolved = wslpath(&["-u".into(), CERTUTIL_WINDOWS.into()]);
        let path = choose_certutil(resolved.as_deref(), is_executable);
        log::info!("certutil: {}", path.display());
        path
    })
}

/// Wählt den certutil-Pfad: Ergebnis von `wslpath -u`, wenn absolut und
/// ausführbar, sonst [`CERTUTIL_FALLBACK`] (reine Funktion).
pub(crate) fn choose_certutil(
    resolved: Option<&str>,
    executable: impl Fn(&Path) -> bool,
) -> PathBuf {
    resolved
        .map(Path::new)
        .filter(|p| p.is_absolute() && executable(p))
        .map_or_else(|| PathBuf::from(CERTUTIL_FALLBACK), Path::to_path_buf)
}

/// Wandelt einen (kanonischen) Linux-Pfad per `wslpath -w` um.
fn windows_path(path: &Path) -> Option<String> {
    wslpath(&["-w".into(), path.as_os_str().to_owned()])
}

/// Ruft `wslpath` ohne Shell mit Timeout auf und liefert die erste Zeile.
fn wslpath(args: &[OsString]) -> Option<String> {
    match run_captured(
        Path::new("wslpath"),
        args,
        WSLPATH_TIMEOUT,
        WSLPATH_OUTPUT_LIMIT,
    ) {
        Outcome::Exited {
            code: Some(0),
            stdout,
        } => parse_wslpath_output(&stdout),
        other => {
            log::info!("wslpath fehlgeschlagen: {other:?}");
            None
        }
    }
}

/// Erste Zeile der wslpath-Ausgabe ohne Zeilenende (reine Funktion).
pub(crate) fn parse_wslpath_output(stdout: &str) -> Option<String> {
    let line = stdout.lines().next()?.trim_end_matches('\r');
    (!line.is_empty()).then(|| line.to_string())
}

/// Prüft einen Windows-Pfad für den Anzeige-Befehl: nur druckbares ASCII
/// (das Frontend erlaubt im Startbefehl nichts anderes), kein `'` (würde
/// das Quoting brechen).
pub(crate) fn is_safe_windows_path(path: &str) -> bool {
    !path.is_empty()
        && path
            .bytes()
            .all(|b| (0x20..=0x7e).contains(&b) && b != b'\'')
}

/// Baut den Befehl zum Eintragen der CA als Anzeigetext (zum Kopieren);
/// `None` bei unsicherem Pfad ([`is_safe_windows_path`]). Ausgeführt wird
/// er von Taurigon nie über eine Shell, sondern per [`addstore_args`].
pub(crate) fn addstore_command(windows_path: &str) -> Option<String> {
    is_safe_windows_path(windows_path)
        .then(|| format!("{CERTUTIL} -user -addstore Root '{windows_path}'"))
}

/// Argumente für das Eintragen per certutil (ohne Shell).
pub(crate) fn addstore_args(windows_path: &str) -> [OsString; 4] {
    [
        "-user".into(),
        "-addstore".into(),
        "Root".into(),
        windows_path.into(),
    ]
}

/// Argumente für die (lesende) Prüfung per certutil.
pub(crate) fn verify_args(thumbprint: &str) -> [String; 4] {
    [
        "-user".into(),
        "-verifystore".into(),
        "Root".into(),
        thumbprint.into(),
    ]
}

/// Wertet den Exit-Code von `certutil -verifystore` aus.
///
/// `Some(0)` → installiert, anderer Code → nicht installiert, `None` (Ende
/// per Signal) → nicht prüfbar.
pub(crate) fn interpret_exit(code: Option<i32>) -> Option<bool> {
    code.map(|c| c == 0)
}

/// Thumbprint zur Anzeige wie im Windows-Sicherheitsdialog: Großbuchstaben
/// in Gruppen zu acht Hex-Zeichen (`CFDD34AB 5CF1A3F5 …`). certutil selbst zeigt
/// ihn klein und ohne Trenner; beim Abgleich zählen nur die Zeichen.
pub(crate) fn display_thumbprint(hex: &str) -> String {
    hex.to_ascii_uppercase()
        .as_bytes()
        .chunks(8)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

/// SHA-1-Thumbprint (Kleinbuchstaben-Hex) des ersten Zertifikats in einer
/// PEM-Datei.
pub(crate) fn thumbprint(pem: &str) -> Option<String> {
    let der = pem_to_der(pem)?;
    Some(sha1(&der).iter().map(|b| format!("{b:02x}")).collect())
}

/// DER-Bytes des ersten `CERTIFICATE`-Blocks.
fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let start = pem.find(BEGIN)? + BEGIN.len();
    let len = pem[start..].find(END)?;
    base64_decode(&pem[start..start + len]).filter(|der| !der.is_empty())
}

/// Dekodiert Standard-Base64 (RFC 4648, mit `=`-Padding). Leerraum wird
/// ignoriert; ungültige Zeichen oder Längen → `None`.
pub(crate) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let chars: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !chars.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(chars.len() / 4 * 3);
    let blocks = chars.len() / 4;
    for (i, block) in chars.chunks(4).enumerate() {
        let pad = block.iter().rev().take_while(|&&c| c == b'=').count();
        // Padding nur im letzten Block, höchstens zwei Zeichen.
        if pad > 2 || (pad > 0 && i + 1 != blocks) {
            return None;
        }
        let mut n = 0u32;
        for &c in &block[..4 - pad] {
            n = (n << 6) | value(c)?;
        }
        n <<= 6 * pad as u32;
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    Some(out)
}

/// SHA-1 (FIPS 180-4). Nur zur Kennung des Zertifikats (Windows-Thumbprint).
pub(crate) fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];

    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        for (hi, v) in h.iter_mut().zip([a, b, c, d, e]) {
            *hi = hi.wrapping_add(v);
        }
    }

    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Öffentliches Root-Zertifikat „ISRG Root X2“ (Let's Encrypt). Sein
    /// SHA-1-Fingerprint ist veröffentlicht:
    /// BD:B1:B9:3C:D5:97:8D:45:C6:26:14:55:F8:DB:95:C7:5A:D1:53:AF.
    const ISRG_ROOT_X2: &str = "-----BEGIN CERTIFICATE-----
MIICGzCCAaGgAwIBAgIQQdKd0XLq7qeAwSxs6S+HUjAKBggqhkjOPQQDAzBPMQsw
CQYDVQQGEwJVUzEpMCcGA1UEChMgSW50ZXJuZXQgU2VjdXJpdHkgUmVzZWFyY2gg
R3JvdXAxFTATBgNVBAMTDElTUkcgUm9vdCBYMjAeFw0yMDA5MDQwMDAwMDBaFw00
MDA5MTcxNjAwMDBaME8xCzAJBgNVBAYTAlVTMSkwJwYDVQQKEyBJbnRlcm5ldCBT
ZWN1cml0eSBSZXNlYXJjaCBHcm91cDEVMBMGA1UEAxMMSVNSRyBSb290IFgyMHYw
EAYHKoZIzj0CAQYFK4EEACIDYgAEzZvVn4CDCuwJSvMWSj5cz3es3mcFDR0HttwW
+1qLFNvicWDEukWVEYmO6gbf9yoWHKS5xcUy4APgHoIYOIvXRdgKam7mAHf7AlF9
ItgKbppbd9/w+kHsOdx1ymgHDB/qo0IwQDAOBgNVHQ8BAf8EBAMCAQYwDwYDVR0T
AQH/BAUwAwEB/zAdBgNVHQ4EFgQUfEKWrt5LSDv6kviejM9ti6lyN5UwCgYIKoZI
zj0EAwMDaAAwZQIwe3lORlCEwkSHRhtFcP9Ymd70/aTSVaYgLXTWNLxBo1BfASdW
tL4ndQavEi51mI38AjEAi/V3bNTIZargCyzuFJ0nN6T5U6VR5CmD1/iQMVtCnwr1
/q4AaOeMSQ+2b1tbFfLn
-----END CERTIFICATE-----
";

    #[test]
    fn sha1_known_vectors() {
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            hex(&sha1(b"abc")),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            hex(&sha1(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        // Mehrere Blöcke (1 Mio. × 'a').
        assert_eq!(
            hex(&sha1(&vec![b'a'; 1_000_000])),
            "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
        );
    }

    #[test]
    fn base64_known_vectors() {
        let cases: [(&str, &[u8]); 7] = [
            ("", b""),
            ("Zg==", b"f"),
            ("Zm8=", b"fo"),
            ("Zm9v", b"foo"),
            ("Zm9vYg==", b"foob"),
            ("Zm9vYmE=", b"fooba"),
            ("Zm9v\nYmFy\r\n", b"foobar"),
        ];
        for (input, expected) in cases {
            assert_eq!(base64_decode(input).as_deref(), Some(expected), "{input:?}");
        }
        assert_eq!(base64_decode("+/+/").unwrap(), [0xfb, 0xff, 0xbf]);
    }

    #[test]
    fn base64_rejects_invalid_input() {
        for bad in [
            "Zg", "Zg=", "Z===", "Zg==Zm9v", "Zm9-", "Zm9_", "Zm9ä", "====",
        ] {
            assert_eq!(base64_decode(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn thumbprint_of_known_certificate() {
        assert_eq!(
            thumbprint(ISRG_ROOT_X2).as_deref(),
            Some("bdb1b93cd5978d45c6261455f8db95c75ad153af")
        );
        // Text vor/nach dem Block (z. B. Kommentar) stört nicht.
        let with_noise = format!("# Kommentar\n{ISRG_ROOT_X2}\nRest");
        assert_eq!(thumbprint(&with_noise), thumbprint(ISRG_ROOT_X2));
    }

    #[test]
    fn thumbprint_rejects_non_certificates() {
        assert_eq!(thumbprint(""), None);
        assert_eq!(
            thumbprint("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----"),
            None
        );
        assert_eq!(
            thumbprint("-----BEGIN CERTIFICATE-----\n-----END CERTIFICATE-----"),
            None
        );
        assert_eq!(
            thumbprint("-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----"),
            None
        );
        assert_eq!(thumbprint("-----BEGIN CERTIFICATE-----\nZm9v\n"), None);
    }

    #[test]
    fn addstore_command_quotes_safe_path() {
        let win = r"\\wsl.localhost\FedoraLinux-44\home\u\.local\share\mkcert\rootCA.pem";
        assert_eq!(
            addstore_command(win).as_deref(),
            Some(
                r"certutil.exe -user -addstore Root '\\wsl.localhost\FedoraLinux-44\home\u\.local\share\mkcert\rootCA.pem'"
            )
        );
        // Leerzeichen und Shell-Sonderzeichen sind innerhalb von '…' harmlos.
        let spaced = r"C:\Users\Max Muster\mkcert (alt)\rootCA.pem";
        let cmd = addstore_command(spaced).unwrap();
        assert!(cmd.ends_with(&format!("'{spaced}'")), "{cmd}");
        assert!(cmd.bytes().all(|b| (0x20..=0x7e).contains(&b)), "{cmd}");
    }

    #[test]
    fn unsafe_windows_paths_are_rejected() {
        for bad in [
            "",
            r"C:\Users\O'Brien\rootCA.pem",
            "C:\\x\nrootCA.pem",
            "C:\\x\trootCA.pem",
            "C:\\x\u{7f}",
            r"C:\Users\Jürgen\rootCA.pem",
            "C:\\x\u{0}",
        ] {
            assert!(!is_safe_windows_path(bad), "{bad:?}");
            assert_eq!(addstore_command(bad), None, "{bad:?}");
        }
        assert!(is_safe_windows_path(
            r"C:\Users\max\AppData\Local\mkcert\rootCA.pem"
        ));
    }

    #[test]
    fn verify_uses_user_root_store_and_thumbprint() {
        assert_eq!(
            verify_args("bdb1b93cd5978d45c6261455f8db95c75ad153af"),
            [
                "-user",
                "-verifystore",
                "Root",
                "bdb1b93cd5978d45c6261455f8db95c75ad153af"
            ]
        );
    }

    #[test]
    fn exit_code_interpretation() {
        assert_eq!(interpret_exit(Some(0)), Some(true));
        assert_eq!(interpret_exit(Some(1)), Some(false));
        // 0x80092004 (CRYPT_E_NOT_FOUND) kommt über WSL als 4 an.
        assert_eq!(interpret_exit(Some(4)), Some(false));
        assert_eq!(interpret_exit(None), None);
    }

    #[test]
    fn cache_freshness() {
        let entry = |installed| CacheEntry {
            thumbprint: "aa".into(),
            installed,
            at: Instant::now(),
        };
        let sec = Duration::from_secs(1);
        // „installiert“ bleibt gültig.
        assert!(cache_is_fresh(&entry(Some(true)), "aa", CACHE_TTL * 10));
        // Sonst nur innerhalb der TTL.
        assert!(cache_is_fresh(&entry(Some(false)), "aa", sec));
        assert!(!cache_is_fresh(&entry(Some(false)), "aa", CACHE_TTL));
        assert!(cache_is_fresh(&entry(None), "aa", sec));
        assert!(!cache_is_fresh(&entry(None), "aa", CACHE_TTL * 2));
        // Andere CA (neuer Thumbprint) → neu prüfen.
        assert!(!cache_is_fresh(&entry(Some(true)), "bb", Duration::ZERO));
    }

    #[test]
    fn trust_check_requires_own_and_not_group_writable() {
        assert_eq!(trust_problem("rootCA.pem", 1000, 0o100644, 1000), None);
        assert_eq!(trust_problem("CAROOT", 1000, 0o40700, 1000), None);
        let other = trust_problem("rootCA.pem", 0, 0o100644, 1000).unwrap();
        assert!(
            other.contains("gehört nicht dem aktuellen Benutzer"),
            "{other}"
        );
        assert!(other.contains("UID 0 statt 1000"), "{other}");
        for mode in [0o100664, 0o100646, 0o40775, 0o40777, 0o100622] {
            let msg = trust_problem("x", 1000, mode, 1000).unwrap();
            assert!(
                msg.contains("beschreibbar") && msg.contains("chmod go-w"),
                "{msg}"
            );
        }
    }

    #[test]
    fn prepare_rejects_group_writable_ca_and_canonicalizes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("taurigon-wca-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let file = dir.join(ROOT_CA_FILE);
        std::fs::write(&file, ISRG_ROOT_X2).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();

        // Relativer Umweg über „..“ wird kanonisiert.
        let indirect = dir.join("..").join(dir.file_name().unwrap());
        let ok = prepare(&indirect).unwrap();
        assert_eq!(ok.blocked, None);
        assert_eq!(ok.file, file.canonicalize().unwrap());
        assert!(ok.file.starts_with("/"));
        assert_eq!(
            ok.thumbprint.as_deref(),
            Some("bdb1b93cd5978d45c6261455f8db95c75ad153af")
        );

        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o664)).unwrap();
        let blocked = prepare(&dir).unwrap().blocked.unwrap();
        assert!(
            blocked.starts_with("Die mkcert-CA wird nicht in Windows eingetragen"),
            "{blocked}"
        );
        assert!(blocked.contains("rootCA.pem"), "{blocked}");
        // install verweigert dann (vor jedem certutil-Aufruf).
        assert_eq!(install_blocking(&dir).unwrap_err(), blocked);

        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
        let blocked = prepare(&dir).unwrap().blocked.unwrap();
        assert!(blocked.contains("CAROOT-Verzeichnis"), "{blocked}");

        let _ = std::fs::remove_dir_all(&dir);
        assert!(prepare(&dir).is_err());
    }

    #[test]
    fn addstore_runs_without_shell_with_single_path_argument() {
        // Pfad mit Zeichen, die Shells auswerten würden, bleibt ein Argument.
        let win = r"\\wsl.localhost\Distro\home\u\it's !here\rootCA.pem";
        let args = addstore_args(win);
        assert_eq!(
            args[..3],
            ["-user", "-addstore", "Root"].map(OsString::from)
        );
        assert_eq!(args[3], OsString::from(win));
    }

    #[test]
    fn install_result_messages() {
        assert_eq!(
            install_result(&Outcome::Exited {
                code: Some(0),
                stdout: String::new()
            }),
            Ok(())
        );
        let cancelled = install_result(&Outcome::Exited {
            code: Some(199),
            stdout: String::new(),
        })
        .unwrap_err();
        assert!(
            cancelled.contains("abgebrochen") && cancelled.contains("199"),
            "{cancelled}"
        );
        let timeout = install_result(&Outcome::TimedOut).unwrap_err();
        assert!(timeout.contains("120 Sekunden"), "{timeout}");
        assert_eq!(
            install_result(&Outcome::SpawnFailed(
                "Exec format error (os error 8)".into()
            ))
            .unwrap_err(),
            crate::system::open::ERR_WSL_INTEROP
        );
        let missing =
            install_result(&Outcome::SpawnFailed("No such file or directory".into())).unwrap_err();
        assert!(
            missing.starts_with("certutil.exe konnte nicht gestartet werden"),
            "{missing}"
        );
    }

    #[test]
    fn certutil_path_is_absolute_with_fallback() {
        let resolved = "/mnt/c/Windows/System32/certutil.exe";
        assert_eq!(
            choose_certutil(Some(resolved), |_| true),
            PathBuf::from(resolved)
        );
        // Abweichendes Automount-Verzeichnis.
        assert_eq!(
            choose_certutil(Some("/c/Windows/System32/certutil.exe"), |_| true),
            PathBuf::from("/c/Windows/System32/certutil.exe")
        );
        for bad in [None, Some("certutil.exe"), Some("")] {
            assert_eq!(
                choose_certutil(bad, |_| true),
                PathBuf::from(CERTUTIL_FALLBACK)
            );
        }
        assert_eq!(
            choose_certutil(Some(resolved), |_| false),
            PathBuf::from(CERTUTIL_FALLBACK)
        );
        assert!(Path::new(CERTUTIL_FALLBACK).is_absolute());
    }

    #[test]
    fn wslpath_output_is_first_line_without_line_end() {
        assert_eq!(
            parse_wslpath_output("/mnt/c/Windows/System32/certutil.exe\n").as_deref(),
            Some("/mnt/c/Windows/System32/certutil.exe")
        );
        assert_eq!(parse_wslpath_output("C:\\x\r\n").as_deref(), Some("C:\\x"));
        assert_eq!(parse_wslpath_output(""), None);
        assert_eq!(parse_wslpath_output("\n"), None);
    }

    #[test]
    fn thumbprint_display_like_windows_dialog() {
        assert_eq!(
            display_thumbprint("cfdd34ab5cf1a3f51b075b797f087f330341627d"),
            "CFDD34AB 5CF1A3F5 1B075B79 7F087F33 0341627D"
        );
    }
}
