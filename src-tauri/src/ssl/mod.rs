//! # SSL-Zertifikate mit eigener lokaler CA
//!
//! Taurigon erzeugt pro Projekt ein Zertifikat für `<name>.localhost` und
//! signiert es mit der eigenen CA (siehe [`ca`]). Ein Wildcard-Zertifikat
//! (`*.localhost`) wird bewusst **nicht** genutzt: Browser lehnen Wildcards
//! direkt unter einer Top-Level-Domain ab.
//!
//! - Die Zertifikate liegen unter `~/.local/share/taurigon/certs/` als
//!   `<name>.crt.pem` und `<name>.key.pem` und werden read-only in den
//!   Proxy-Container gemountet (siehe [`crate::web::catalog::PROXY_CERTS_DIR`]).
//! - Vertrauen muss einmalig eingetragen werden: Linux (siehe [`trust`]),
//!   unter WSL zusätzlich Windows (siehe [`windows_ca`]).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rcgen::{
    CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose,
};
use serde::Serialize;
use time::OffsetDateTime;

use crate::projects::validate_name;
use crate::system::inspector::Distro;

mod ca;
mod trust;
mod windows_ca;

pub(crate) use ca::{default_ca_dir, load_or_create, Ca, ROOT_CA_FILE};

/// Laufzeit eines Projekt-Zertifikats in Tagen (Obergrenze mancher Browser).
const LEAF_VALID_DAYS: i64 = 825;

/// Ab diesem Alter wird ein Zertifikat beim Schreiben der vHosts erneuert.
const RENEW_AFTER: Duration = Duration::from_secs(700 * 24 * 60 * 60);

/// SSL-Status fürs Frontend.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct SslStatusDto {
    /// Ordner der lokalen CA.
    pub ca_root: Option<String>,
    /// Warum die CA nicht angelegt bzw. geladen werden konnte.
    pub ca_error: Option<String>,
    /// CA im Linux-Systemspeicher? `None` = nicht prüfbar.
    pub system_trusted: Option<bool>,
    /// CA in den NSS-Datenbanken (Chrome/Firefox)? `None` = nicht prüfbar.
    pub nss_trusted: Option<bool>,
    /// `certutil` (NSS) ist installiert.
    pub nss_tool_available: bool,
    /// Befehl fürs Terminal, der die CA in den Systemspeicher einträgt.
    pub trust_command: Option<String>,
    /// Die App läuft unter WSL (Browser dann meist unter Windows).
    pub is_wsl: bool,
    /// Nur unter WSL mit vorhandener CA: einzeiliger Befehl als Anzeigetext
    /// zum manuellen Kopieren, der die CA in den Windows-Store des Benutzers einträgt
    /// (`certutil.exe -user -addstore Root '<Pfad>'`).
    pub windows_ca_command: Option<String>,
    /// Nur unter WSL mit vorhandener CA: CA im Windows-Store des Benutzers
    /// eingetragen? `None` = nicht prüfbar (kein WSL, Interop aus, Timeout).
    pub windows_ca_installed: Option<bool>,
    /// Nur unter WSL: Grund, warum die CA nicht in Windows eingetragen wird
    /// (z. B. `rootCA.pem` fremd oder für andere beschreibbar). Dann sind
    /// `windows_ca_command` und `cmd_install_windows_ca` gesperrt.
    pub windows_ca_blocked_reason: Option<String>,
    /// Nur unter WSL mit vorhandener CA: SHA-1-Thumbprint der CA zum
    /// Abgleich im Windows-Dialog, z. B. "CFDD34AB 5CF1A3F5 1B075B79 7F087F33 0341627D".
    pub ca_thumbprint: Option<String>,
}

/// Verzeichnis für die Projekt-Zertifikate.
pub(crate) fn default_certs_dir() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("taurigon").join("certs"))
        .unwrap_or_else(|| PathBuf::from("./taurigon-data/certs"))
}

/// Dateiname des Zertifikats eines Projekts (Name muss validiert sein).
pub(crate) fn cert_file_name(name: &str) -> String {
    format!("{name}.crt.pem")
}

/// Dateiname des privaten Schlüssels eines Projekts (Name muss validiert sein).
pub(crate) fn key_file_name(name: &str) -> String {
    format!("{name}.key.pem")
}

/// Prüft, ob für ein Projekt Zertifikat **und** Schlüssel existieren.
/// Ungültige Namen liefern immer `false`.
pub(crate) fn has_cert(dir: &Path, name: &str) -> bool {
    validate_name(name).is_ok()
        && dir.join(cert_file_name(name)).is_file()
        && dir.join(key_file_name(name)).is_file()
}

/// Entfernt Zertifikat und Schlüssel eines Projekts. Fehlende Dateien sind
/// kein Fehler.
///
/// # Errors
/// Ungültiger Name oder I/O-Fehler beim Löschen.
pub(crate) fn remove_cert(dir: &Path, name: &str) -> Result<(), String> {
    validate_name(name)?;
    for file in [cert_file_name(name), key_file_name(name)] {
        match std::fs::remove_file(dir.join(&file)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Zertifikatsdatei {file} konnte nicht gelöscht werden: {e}"
                ))
            }
        }
    }
    Ok(())
}

/// Nickname der CA in den NSS-Datenbanken. Der Anfang des Thumbprints hält
/// ihn eindeutig, falls die CA einmal neu erzeugt wird.
fn nss_nickname(ca_file: &Path) -> Option<String> {
    let pem = std::fs::read_to_string(ca_file).ok()?;
    let thumbprint = windows_ca::thumbprint(&pem)?;
    Some(format!("Taurigon Local CA {}", &thumbprint[..8]))
}

/// Liefert den Status der lokalen CA (legt sie beim ersten Mal an).
///
/// # Arguments
/// * `distro`  - Bestimmt den Befehl für den Systemspeicher.
/// * `refresh` - Windows-Prüfung erzwingen statt Zwischenspeicher nutzen.
pub(crate) async fn status(distro: Distro, refresh: bool) -> SslStatusDto {
    let is_wsl = crate::system::path::is_wsl();
    let ca_dir = default_ca_dir();
    let checked = tokio::task::spawn_blocking(move || linux_status(&ca_dir, &distro))
        .await
        .unwrap_or_else(|e| SslStatusDto {
            ca_error: Some(format!("Statusprüfung fehlgeschlagen: {e}")),
            ..SslStatusDto::default()
        });
    let windows = match checked.ca_root.as_deref() {
        Some(root) if is_wsl => windows_ca::status(Path::new(root), refresh).await,
        _ => windows_ca::WindowsCaStatus::default(),
    };
    SslStatusDto {
        is_wsl,
        windows_ca_command: windows.command,
        windows_ca_installed: windows.installed,
        windows_ca_blocked_reason: windows.blocked_reason,
        ca_thumbprint: windows.thumbprint,
        ..checked
    }
}

/// Linux-Teil von [`status`] (blockierend).
fn linux_status(ca_dir: &Path, distro: &Distro) -> SslStatusDto {
    if let Err(e) = load_or_create(ca_dir) {
        return SslStatusDto {
            ca_error: Some(e),
            ..SslStatusDto::default()
        };
    }
    let file = ca_dir.join(ROOT_CA_FILE);
    SslStatusDto {
        ca_root: Some(ca_dir.display().to_string()),
        system_trusted: trust::system_trusted(&file),
        nss_trusted: nss_nickname(&file).and_then(|n| trust::nss_trusted(&n)),
        nss_tool_available: trust::find_certutil().is_some(),
        trust_command: trust::system_command(distro, &file),
        ..SslStatusDto::default()
    }
}

/// Trägt die CA in die NSS-Datenbanken des Benutzers ein (ohne Root).
///
/// # Errors
/// CA nicht ladbar, `certutil` fehlt oder Eintragen fehlgeschlagen.
pub(crate) async fn install_nss_ca() -> Result<(), String> {
    tokio::task::spawn_blocking(|| {
        let dir = default_ca_dir();
        load_or_create(&dir)?;
        let file = dir.join(ROOT_CA_FILE);
        let nickname = nss_nickname(&file).ok_or("Die CA ist nicht lesbar.")?;
        trust::install_nss(&file, &nickname)
    })
    .await
    .map_err(|e| format!("Eintragen fehlgeschlagen: {e}"))?
}

/// Trägt die CA unter WSL in den Windows-Trust-Store des Benutzers ein
/// (`certutil.exe -user -addstore Root …` ohne Shell, siehe [`windows_ca`]).
///
/// # Errors
/// Verständliche deutsche Meldung: kein WSL, CA nicht ladbar oder nicht
/// vertrauenswürdig, Dialog abgebrochen, Timeout, certutil nicht startbar.
pub(crate) async fn install_windows_ca() -> Result<(), String> {
    if !crate::system::path::is_wsl() {
        return Err("Das Eintragen in Windows ist nur unter WSL nötig.".into());
    }
    let dir = default_ca_dir();
    load_or_create(&dir)?;
    windows_ca::install(&dir).await
}

/// Lädt die CA (legt sie beim ersten Mal an) zum Signieren.
///
/// # Errors
/// Siehe [`load_or_create`].
pub(crate) fn ensure_ready() -> Result<Ca, String> {
    load_or_create(&default_ca_dir())
}

/// Erzeugt (oder erneuert) das Zertifikat eines Projekts.
///
/// # Arguments
/// * `ca`   - Signierende CA (aus [`ensure_ready`]).
/// * `dir`  - Zertifikats-Verzeichnis (wird bei Bedarf angelegt).
/// * `name` - Projektname (wird validiert, landet in Dateinamen).
///
/// # Errors
/// Ungültiger Name, Verzeichnis nicht anlegbar, Signier- oder I/O-Fehler.
pub(crate) fn create_cert(ca: &Ca, dir: &Path, name: &str) -> Result<(), String> {
    validate_name(name)?;
    ensure_certs_dir(dir)
        .map_err(|e| format!("Zertifikats-Verzeichnis konnte nicht angelegt werden: {e}"))?;
    let fail = |e: &dyn std::fmt::Display| format!("Zertifikat konnte nicht erzeugt werden: {e}");

    let domain = format!("{name}.localhost");
    let mut params = CertificateParams::new(vec![domain.clone()]).map_err(|e| fail(&e))?;
    let mut subject = DistinguishedName::new();
    subject.push(DnType::CommonName, domain);
    params.distinguished_name = subject;
    let now = OffsetDateTime::now_utc();
    params.not_before = now - time::Duration::days(1);
    params.not_after = params.not_before + time::Duration::days(LEAF_VALID_DAYS);
    params.is_ca = IsCa::ExplicitNoCa;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;

    let key = KeyPair::generate().map_err(|e| fail(&e))?;
    let cert = params.signed_by(&key, &ca.issuer).map_err(|e| fail(&e))?;
    replace(&dir.join(key_file_name(name)), &key.serialize_pem(), 0o600).map_err(|e| fail(&e))?;
    replace(&dir.join(cert_file_name(name)), &cert.pem(), 0o644).map_err(|e| fail(&e))
}

/// Ersetzt eine Datei in einem Schritt; die Rechte gelten von Anfang an.
fn replace(path: &Path, content: &str, mode: u32) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    ca::write_new(&tmp, content, mode)?;
    std::fs::rename(&tmp, path)
}

/// Muss ein Zertifikat neu ausgestellt werden? Ja, wenn es älter als die CA
/// ist (z. B. noch von mkcert signiert) oder älter als [`RENEW_AFTER`].
fn is_stale(cert: SystemTime, ca: SystemTime, now: SystemTime) -> bool {
    cert < ca || now.duration_since(cert).is_ok_and(|age| age > RENEW_AFTER)
}

/// Stellt das vorhandene Zertifikat eines Projekts bei Bedarf neu aus (siehe
/// [`is_stale`]). Projekte ohne Zertifikat bleiben ohne.
///
/// # Returns
/// `true`, wenn neu ausgestellt wurde (Nginx muss dann neu laden).
///
/// # Errors
/// CA nicht ladbar oder Zertifikat nicht erzeugbar.
pub(crate) fn renew_if_stale(ca_dir: &Path, certs_dir: &Path, name: &str) -> Result<bool, String> {
    if !has_cert(certs_dir, name) {
        return Ok(false);
    }
    let ca = load_or_create(ca_dir)?;
    let modified = |path: PathBuf| {
        std::fs::metadata(path)
            .and_then(|m| m.modified())
            .map_err(|e| format!("Alter der Zertifikate nicht lesbar: {e}"))
    };
    let cert_time = modified(certs_dir.join(cert_file_name(name)))?;
    let ca_time = modified(ca_dir.join(ROOT_CA_FILE))?;
    if !is_stale(cert_time, ca_time, SystemTime::now()) {
        return Ok(false);
    }
    create_cert(&ca, certs_dir, name)?;
    Ok(true)
}

/// Legt das Zertifikats-Verzeichnis an und setzt es (auch wenn es schon
/// existiert) auf `0700` – es enthält private Schlüssel.
pub(crate) fn ensure_certs_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    // PATH-Suche liegt in system::path (certutil nutzt sie über find_program).
    use crate::system::path::find_in_path;
    use std::ffi::OsStr;

    /// Temporäres Verzeichnis, wird beim Drop gelöscht.
    pub(crate) struct TempDir(pub PathBuf);

    impl TempDir {
        pub(crate) fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("taurigon-ssl-test-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// CA und ein Zertifikat für `shop` in einem temporären Verzeichnis.
    fn issued(tag: &str) -> (TempDir, PathBuf, PathBuf) {
        let tmp = TempDir::new(tag);
        let (ca_dir, certs) = (tmp.0.join("ca"), tmp.0.join("certs"));
        let ca = load_or_create(&ca_dir).unwrap();
        create_cert(&ca, &certs, "shop").unwrap();
        (tmp, ca_dir, certs)
    }

    fn der(path: &Path) -> Vec<u8> {
        let pem = std::fs::read(path).unwrap();
        x509_parser::pem::parse_x509_pem(&pem).unwrap().1.contents
    }

    #[test]
    fn leaf_is_signed_by_ca_and_limited_to_the_project_domain() {
        use x509_parser::extensions::GeneralName;
        let (_tmp, ca_dir, certs) = issued("leaf");
        let ca_der = der(&ca_dir.join(ROOT_CA_FILE));
        let leaf_der = der(&certs.join("shop.crt.pem"));
        let (_, ca) = x509_parser::parse_x509_certificate(&ca_der).unwrap();
        let (_, leaf) = x509_parser::parse_x509_certificate(&leaf_der).unwrap();

        leaf.verify_signature(Some(ca.public_key())).unwrap();
        assert_eq!(leaf.issuer(), ca.subject());
        assert!(!leaf.is_ca());
        let san = leaf.subject_alternative_name().unwrap().unwrap().value;
        assert_eq!(san.general_names, [GeneralName::DNSName("shop.localhost")]);
        assert!(
            leaf.extended_key_usage()
                .unwrap()
                .unwrap()
                .value
                .server_auth
        );
        let validity = leaf.validity();
        let seconds = validity.not_after.timestamp() - validity.not_before.timestamp();
        assert_eq!(seconds, LEAF_VALID_DAYS * 24 * 60 * 60);
    }

    #[test]
    fn renews_only_certificates_older_than_ca_or_too_old() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let day = Duration::from_secs(86_400);
        assert!(!is_stale(t + day, t, t + 2 * day));
        assert!(is_stale(t - day, t, t));
        assert!(is_stale(t + day, t, t + 702 * day));
    }

    #[test]
    fn foreign_certificate_is_reissued_missing_one_is_not_created() {
        let (_tmp, ca_dir, certs) = issued("renew");
        assert!(!renew_if_stale(&ca_dir, &certs, "shop").unwrap());
        // Zertifikat von vor der CA (z. B. von mkcert).
        let file = std::fs::File::options()
            .write(true)
            .open(certs.join("shop.crt.pem"))
            .unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        assert!(renew_if_stale(&ca_dir, &certs, "shop").unwrap());
        assert!(!renew_if_stale(&ca_dir, &certs, "shop").unwrap());

        assert!(!renew_if_stale(&ca_dir, &certs, "other").unwrap());
        assert!(!certs.join("other.crt.pem").exists());
    }

    #[test]
    fn has_and_remove_cert() {
        let dir = TempDir::new("files");
        assert!(!has_cert(&dir.0, "shop"));
        std::fs::write(dir.0.join("shop.crt.pem"), "c").unwrap();
        // Nur Zertifikat ohne Schlüssel zählt nicht.
        assert!(!has_cert(&dir.0, "shop"));
        std::fs::write(dir.0.join("shop.key.pem"), "k").unwrap();
        assert!(has_cert(&dir.0, "shop"));

        remove_cert(&dir.0, "shop").unwrap();
        assert!(!has_cert(&dir.0, "shop"));
        assert!(!dir.0.join("shop.crt.pem").exists());
        // Erneut löschen: kein Fehler.
        remove_cert(&dir.0, "shop").unwrap();
    }

    #[test]
    fn invalid_names_are_rejected() {
        let dir = TempDir::new("invalid");
        std::fs::write(dir.0.join("x.crt.pem"), "c").unwrap();
        for name in ["../x", "", "a/b", "A", "*", "x.localhost"] {
            assert!(remove_cert(&dir.0, name).is_err(), "{name:?}");
            assert!(!has_cert(&dir.0, name), "{name:?}");
        }
        assert!(dir.0.join("x.crt.pem").exists());
    }

    #[test]
    fn create_cert_validates_name() {
        let tmp = TempDir::new("create");
        let ca = load_or_create(&tmp.0.join("ca")).unwrap();
        let err = create_cert(&ca, &tmp.0, "../evil").unwrap_err();
        assert!(err.contains("Kleinbuchstaben"), "{err}");
    }

    #[test]
    fn find_in_path_finds_only_executables() {
        use std::os::unix::fs::PermissionsExt;
        let a = TempDir::new("path-a");
        let b = TempDir::new("path-b");
        // In a: nicht ausführbar, in b: ausführbar.
        std::fs::write(a.0.join("mkcert"), "").unwrap();
        let exe = b.0.join("mkcert");
        std::fs::write(&exe, "").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();

        let path = std::env::join_paths([&a.0, &b.0]).unwrap();
        assert_eq!(find_in_path(&path, "mkcert"), Some(exe));
        let only_a = std::env::join_paths([&a.0]).unwrap();
        assert_eq!(find_in_path(&only_a, "mkcert"), None);
        // Relative Einträge und /mnt (WSL) werden ignoriert.
        assert_eq!(find_in_path(OsStr::new(".:/mnt/c/bin"), "mkcert"), None);
    }

    #[test]
    fn status_dto_serializes_expected_keys() {
        let json = serde_json::to_value(SslStatusDto::default()).unwrap();
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "ca_error",
                "ca_root",
                "ca_thumbprint",
                "is_wsl",
                "nss_tool_available",
                "nss_trusted",
                "system_trusted",
                "trust_command",
                "windows_ca_blocked_reason",
                "windows_ca_command",
                "windows_ca_installed"
            ]
        );
    }

    #[test]
    fn remove_cert_leaves_other_projects_alone() {
        let dir = TempDir::new("others");
        for f in [
            "shop.crt.pem",
            "shop.key.pem",
            "shop2.crt.pem",
            "shop2.key.pem",
        ] {
            std::fs::write(dir.0.join(f), "x").unwrap();
        }
        remove_cert(&dir.0, "shop").unwrap();
        assert!(has_cert(&dir.0, "shop2"));
        assert!(!has_cert(&dir.0, "shop"));
    }

    /// Regression: Früher kollidierten Projekt `x` (Schlüssel `x.key.pem`)
    /// und Projekt `x-key` (Zertifikat `x.key.pem`). Mit `<name>.crt.pem` /
    /// `<name>.key.pem` sind die Namen eindeutig, da Projektnamen keinen
    /// Punkt enthalten dürfen.
    #[test]
    fn cert_files_of_different_projects_never_collide() {
        assert!(validate_name("shop-key").is_ok());
        let mut files = Vec::new();
        for name in ["shop", "shop-key", "shop-key-key"] {
            files.push(cert_file_name(name));
            files.push(key_file_name(name));
        }
        let mut unique = files.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), files.len(), "Kollision: {files:?}");

        // Verhalten: Zertifikat von „shop-key“ entfernen darf „shop“ nicht treffen.
        let dir = TempDir::new("collide");
        for name in ["shop", "shop-key"] {
            std::fs::write(dir.0.join(cert_file_name(name)), name).unwrap();
            std::fs::write(dir.0.join(key_file_name(name)), name).unwrap();
        }
        remove_cert(&dir.0, "shop-key").unwrap();
        assert!(
            has_cert(&dir.0, "shop"),
            "Schlüssel von „shop“ wurde gelöscht"
        );
    }

    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn certs_dir_is_created_and_tightened_to_0700() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new("perm-dir");
        // Neu anlegen.
        let fresh = tmp.0.join("certs");
        ensure_certs_dir(&fresh).unwrap();
        assert_eq!(mode(&fresh), 0o700);
        // Bestehendes, zu offenes Verzeichnis wird verschärft.
        let open = tmp.0.join("open");
        std::fs::create_dir_all(&open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
        ensure_certs_dir(&open).unwrap();
        assert_eq!(mode(&open), 0o700);
    }

    #[test]
    fn private_key_is_0600() {
        let (_tmp, _ca, certs) = issued("perm-key");
        assert_eq!(mode(&certs.join("shop.key.pem")), 0o600);
    }
}
