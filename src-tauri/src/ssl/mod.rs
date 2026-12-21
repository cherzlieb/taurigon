//! # SSL-Zertifikate via mkcert
//!
//! Taurigon erzeugt pro Projekt ein lokal vertrauenswürdiges Zertifikat für
//! `<name>.localhost` mit [mkcert](https://github.com/FiloSottile/mkcert).
//! Ein Wildcard-Zertifikat (`*.localhost`) wird bewusst **nicht** genutzt:
//! Browser lehnen Wildcards direkt unter einer Top-Level-Domain ab.
//!
//! - mkcert wird über den `PATH` gesucht und ohne Shell aufgerufen.
//! - Die Zertifikate liegen unter `~/.local/share/taurigon/certs/` als
//!   `<name>.crt.pem` und `<name>.key.pem` und werden read-only in den
//!   Proxy-Container gemountet (siehe [`crate::web::catalog::PROXY_CERTS_DIR`]).
//! - Die lokale CA muss einmalig per `mkcert -install` in den Trust-Store
//!   (macht der Nutzer selbst im Terminal, ggf. mit sudo-Abfrage).
//!
//! ## Einschränkung „CA installiert“
//! Als installiert gilt die CA, sobald `rootCA.pem` im Verzeichnis von
//! `mkcert -CAROOT` existiert. Ob sie tatsächlich im System- bzw.
//! Browser-Trust-Store (NSS/Firefox) eingetragen ist, lässt sich ohne Root
//! und ohne Zusatz-Tools nicht zuverlässig prüfen. Wurde die CA nur erzeugt,
//! aber nicht installiert, zeigt der Browser trotzdem eine Warnung.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tokio::process::Command;

use crate::projects::validate_name;

mod windows_ca;

/// Name des mkcert-Binaries im `PATH`.
const MKCERT: &str = "mkcert";

/// Dateiname der CA im CAROOT-Verzeichnis.
const ROOT_CA_FILE: &str = "rootCA.pem";

/// Fehlermeldung, wenn mkcert fehlt.
pub const ERR_MKCERT_MISSING: &str = "mkcert wurde nicht gefunden. Bitte mkcert installieren \
     (z. B. über den Paketmanager) und anschließend einmal „mkcert -install“ im Terminal ausführen.";

/// Fehlermeldung, wenn die lokale CA nicht installiert ist.
pub const ERR_CA_MISSING: &str = "Die lokale mkcert-Zertifizierungsstelle ist nicht installiert. \
     Bitte einmal „mkcert -install“ im Terminal ausführen (fragt ggf. nach dem sudo-Passwort).";

/// SSL-Status fürs Frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SslStatusDto {
    /// mkcert wurde im `PATH` gefunden.
    pub mkcert_available: bool,
    /// Ausgabe von `mkcert -version` (z. B. "v1.4.4").
    pub mkcert_version: Option<String>,
    /// Ausgabe von `mkcert -CAROOT`.
    pub ca_root: Option<String>,
    /// `rootCA.pem` existiert im CAROOT (siehe Modul-Doku zur Einschränkung).
    pub ca_installed: bool,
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

/// Argumentliste für `mkcert`, um das Zertifikat eines Projekts zu erzeugen:
/// `-cert-file <dir>/<name>.crt.pem -key-file <dir>/<name>.key.pem <name>.localhost`.
pub(crate) fn cert_args(dir: &Path, name: &str) -> Vec<OsString> {
    vec![
        "-cert-file".into(),
        dir.join(cert_file_name(name)).into_os_string(),
        "-key-file".into(),
        dir.join(key_file_name(name)).into_os_string(),
        format!("{name}.localhost").into(),
    ]
}

/// Pfad zu mkcert, falls im `PATH` vorhanden.
pub(crate) fn find_mkcert() -> Option<PathBuf> {
    crate::system::path::find_program(MKCERT)
}

/// Führt mkcert aus und liefert stdout (getrimmt).
///
/// # Errors
/// Verständliche Meldung inkl. stderr von mkcert.
async fn run_mkcert(bin: &Path, args: &[OsString]) -> Result<String, String> {
    let output = Command::new(bin)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("mkcert konnte nicht gestartet werden: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "mkcert ist fehlgeschlagen: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Liefert den Status von mkcert und der lokalen CA (unter WSL inkl.
/// Windows-Trust-Store, siehe [`windows_ca`]).
///
/// # Arguments
/// * `refresh` - Windows-Prüfung erzwingen statt Zwischenspeicher nutzen.
pub(crate) async fn status(refresh: bool) -> SslStatusDto {
    let is_wsl = crate::system::path::is_wsl();
    let Some(bin) = find_mkcert() else {
        return SslStatusDto {
            mkcert_available: false,
            mkcert_version: None,
            ca_root: None,
            ca_installed: false,
            is_wsl,
            windows_ca_command: None,
            windows_ca_installed: None,
            windows_ca_blocked_reason: None,
            ca_thumbprint: None,
        };
    };
    let version = run_mkcert(&bin, &["-version".into()])
        .await
        .ok()
        .filter(|v| !v.is_empty());
    let ca_root = run_mkcert(&bin, &["-CAROOT".into()])
        .await
        .ok()
        .filter(|v| !v.is_empty());
    let ca_installed = ca_root.as_deref().is_some_and(ca_installed_in);
    let windows = match ca_root.as_deref() {
        Some(root) if is_wsl && ca_installed => windows_ca::status(Path::new(root), refresh).await,
        _ => windows_ca::WindowsCaStatus::default(),
    };
    SslStatusDto {
        mkcert_available: true,
        mkcert_version: version,
        ca_root,
        ca_installed,
        is_wsl,
        windows_ca_command: windows.command,
        windows_ca_installed: windows.installed,
        windows_ca_blocked_reason: windows.blocked_reason,
        ca_thumbprint: windows.thumbprint,
    }
}

/// Trägt die mkcert-CA unter WSL in den Windows-Trust-Store des Benutzers
/// ein (`certutil.exe -user -addstore Root …` ohne Shell, siehe
/// [`windows_ca`]) und liefert danach den neu geprüften Status.
///
/// # Errors
/// Verständliche deutsche Meldung: kein WSL, mkcert/CA fehlt, CA nicht
/// vertrauenswürdig, Dialog abgebrochen, Timeout, certutil nicht startbar.
pub(crate) async fn install_windows_ca() -> Result<SslStatusDto, String> {
    if !crate::system::path::is_wsl() {
        return Err("Das Eintragen in Windows ist nur unter WSL nötig.".into());
    }
    let bin = find_mkcert().ok_or_else(|| ERR_MKCERT_MISSING.to_string())?;
    let ca_root = run_mkcert(&bin, &["-CAROOT".into()]).await?;
    if ca_root.is_empty() || !ca_installed_in(&ca_root) {
        return Err(ERR_CA_MISSING.to_string());
    }
    windows_ca::install(Path::new(&ca_root)).await?;
    Ok(status(true).await)
}

/// CA gilt als installiert, wenn `rootCA.pem` im CAROOT existiert.
fn ca_installed_in(ca_root: &str) -> bool {
    Path::new(ca_root).join(ROOT_CA_FILE).is_file()
}

/// Prüft die Voraussetzungen (mkcert + CA) und liefert den mkcert-Pfad.
///
/// # Errors
/// [`ERR_MKCERT_MISSING`] bzw. [`ERR_CA_MISSING`].
pub(crate) async fn ensure_ready() -> Result<PathBuf, String> {
    let bin = find_mkcert().ok_or_else(|| ERR_MKCERT_MISSING.to_string())?;
    let ca_root = run_mkcert(&bin, &["-CAROOT".into()]).await?;
    if ca_root.is_empty() || !ca_installed_in(&ca_root) {
        return Err(ERR_CA_MISSING.to_string());
    }
    Ok(bin)
}

/// Erzeugt (oder erneuert) das Zertifikat eines Projekts.
///
/// # Arguments
/// * `bin`  - mkcert-Pfad (aus [`ensure_ready`]).
/// * `dir`  - Zertifikats-Verzeichnis (wird bei Bedarf angelegt).
/// * `name` - Projektname (wird validiert, landet in Dateinamen).
///
/// # Errors
/// Ungültiger Name, Verzeichnis nicht anlegbar oder mkcert-Fehler.
pub(crate) async fn create_cert(bin: &Path, dir: &Path, name: &str) -> Result<(), String> {
    validate_name(name)?;
    ensure_certs_dir(dir)
        .map_err(|e| format!("Zertifikats-Verzeichnis konnte nicht angelegt werden: {e}"))?;
    run_mkcert(bin, &cert_args(dir, name)).await?;
    if !has_cert(dir, name) {
        return Err("mkcert hat kein Zertifikat erzeugt.".into());
    }
    restrict_key(dir, name)
        .map_err(|e| format!("Rechte des privaten Schlüssels konnten nicht gesetzt werden: {e}"))
}

/// Legt das Zertifikats-Verzeichnis an und setzt es (auch wenn es schon
/// existiert) auf `0700` – es enthält private Schlüssel.
pub(crate) fn ensure_certs_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// Setzt den privaten Schlüssel eines Projekts auf `0600` (mkcert legt ihn
/// je nach Version/umask lesbarer an).
fn restrict_key(dir: &Path, name: &str) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(
        dir.join(key_file_name(name)),
        std::fs::Permissions::from_mode(0o600),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // PATH-Suche liegt in system::path (mkcert nutzt sie über find_program).
    use crate::system::path::find_in_path;
    use std::ffi::OsStr;

    /// Temporäres Verzeichnis, wird beim Drop gelöscht.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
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

    #[test]
    fn mkcert_args_are_per_project_without_wildcard() {
        let args = cert_args(Path::new("/data/certs"), "shop");
        let args: Vec<_> = args.iter().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "-cert-file",
                "/data/certs/shop.crt.pem",
                "-key-file",
                "/data/certs/shop.key.pem",
                "shop.localhost"
            ]
        );
        assert!(!args.iter().any(|a| a.contains('*')));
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

    #[tokio::test]
    async fn create_cert_validates_name_before_running_mkcert() {
        let dir = TempDir::new("create");
        let err = create_cert(Path::new("/nonexistent/mkcert"), &dir.0, "../evil")
            .await
            .unwrap_err();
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
    fn ca_counts_as_installed_with_root_ca_file() {
        let dir = TempDir::new("ca");
        let root = dir.0.to_str().unwrap();
        assert!(!ca_installed_in(root));
        std::fs::write(dir.0.join("rootCA.pem"), "ca").unwrap();
        assert!(ca_installed_in(root));
    }

    #[test]
    fn status_dto_serializes_expected_keys() {
        let dto = SslStatusDto {
            mkcert_available: false,
            mkcert_version: None,
            ca_root: None,
            ca_installed: false,
            is_wsl: true,
            windows_ca_command: None,
            windows_ca_installed: None,
            windows_ca_blocked_reason: None,
            ca_thumbprint: None,
        };
        let json = serde_json::to_value(&dto).unwrap();
        assert!(json["windows_ca_command"].is_null());
        assert!(json["windows_ca_installed"].is_null());
        assert_eq!(json["is_wsl"], true);
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "ca_installed",
                "ca_root",
                "ca_thumbprint",
                "is_wsl",
                "mkcert_available",
                "mkcert_version",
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
    fn private_key_is_restricted_to_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("perm-key");
        let key = dir.0.join(key_file_name("shop"));
        std::fs::write(&key, "k").unwrap();
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
        restrict_key(&dir.0, "shop").unwrap();
        assert_eq!(mode(&key), 0o600);
    }
}
