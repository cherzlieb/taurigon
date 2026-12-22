//! # Vertrauen unter Linux
//!
//! - **Systemspeicher:** braucht root. Taurigon führt selbst kein `sudo` aus,
//!   sondern liefert den Befehl fürs Terminal-Dock ([`system_command`]).
//!   Geprüft wird ohne Root über das zusammengebaute CA-Bundle.
//! - **NSS** (Chrome/Chromium und Firefox): Benutzer-Datenbanken, ohne Root
//!   per `certutil` ([`install_nss`]). Flatpak-/Snap-Browser haben eigene
//!   Datenbanken und werden nicht erreicht.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::system::inspector::Distro;
use crate::system::process::{run_captured, Outcome};

/// CA-Bundles der gängigen Distributionen.
const BUNDLES: [&str; 4] = [
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/ca-certificates/extracted/tls-ca-bundle.pem",
];

/// Ziel im Debian-Verfahren (Endung `.crt` ist Pflicht).
const DEBIAN_TARGET: &str = "/usr/local/share/ca-certificates/taurigon.crt";

/// Zeitlimit je `certutil`-Aufruf.
const CERTUTIL_TIMEOUT: Duration = Duration::from_secs(10);

/// Fehlermeldung, wenn `certutil` fehlt.
const ERR_CERTUTIL_MISSING: &str = "certutil wurde nicht gefunden. Bitte die NSS-Werkzeuge \
     installieren (Fedora: nss-tools, Debian/Ubuntu: libnss3-tools, Arch: nss).";

/// Befehl (eine Zeile, druckbares ASCII), der die CA in den Systemspeicher
/// einträgt.
///
/// # Returns
/// `None`, wenn die Distribution unbekannt ist oder der Pfad Zeichen enthält,
/// die eine Shell trotz `'…'` auswerten könnte.
pub(crate) fn system_command(distro: &Distro, ca_file: &Path) -> Option<String> {
    let path = ca_file.to_str()?;
    let safe = path
        .bytes()
        .all(|b| (0x20..=0x7e).contains(&b) && !b"'\\!".contains(&b));
    if !safe {
        return None;
    }
    match distro {
        Distro::Arch(_) | Distro::Fedora(_) => Some(format!("sudo trust anchor '{path}'")),
        Distro::Debian(_) => Some(format!(
            "sudo cp '{path}' {DEBIAN_TARGET} && sudo update-ca-certificates"
        )),
        Distro::Other(_) => None,
    }
}

/// Base64-Teil des ersten Zertifikats ohne Leerraum.
fn pem_body(pem: &str) -> Option<String> {
    let start = pem.find("-----BEGIN CERTIFICATE-----")? + 27;
    let len = pem[start..].find("-----END CERTIFICATE-----")?;
    let body: String = pem[start..start + len].split_whitespace().collect();
    (!body.is_empty()).then_some(body)
}

/// Steht die CA in einem der Bundles? `None`, wenn keines lesbar ist.
fn found_in_bundles(ca_pem: &str, bundles: &[&Path]) -> Option<bool> {
    let needle = pem_body(ca_pem)?;
    let mut readable = false;
    for bundle in bundles {
        if let Ok(content) = std::fs::read_to_string(bundle) {
            readable = true;
            let haystack: String = content.split_whitespace().collect();
            if haystack.contains(&needle) {
                return Some(true);
            }
        }
    }
    readable.then_some(false)
}

/// Steht die CA im Systemspeicher?
pub(crate) fn system_trusted(ca_file: &Path) -> Option<bool> {
    let pem = std::fs::read_to_string(ca_file).ok()?;
    found_in_bundles(&pem, &BUNDLES.map(Path::new))
}

/// Pfad zu `certutil` (NSS), falls installiert.
pub(crate) fn find_certutil() -> Option<PathBuf> {
    crate::system::path::find_program("certutil")
}

/// Vorhandene NSS-Datenbanken: `~/.pki/nssdb` und die Firefox-Profile.
fn nss_databases(home: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let shared = home.join(".pki/nssdb");
    if shared.join("cert9.db").is_file() {
        found.push(shared);
    }
    for root in [".mozilla/firefox", ".config/mozilla/firefox"] {
        let Ok(entries) = std::fs::read_dir(home.join(root)) else {
            continue;
        };
        found.extend(
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.join("cert9.db").is_file()),
        );
    }
    found
}

/// `sql:<verzeichnis>` als ein Argument.
fn db_arg(db: &Path) -> OsString {
    let mut arg = OsString::from("sql:");
    arg.push(db);
    arg
}

fn succeeded(certutil: &Path, args: &[OsString]) -> bool {
    matches!(
        run_captured(certutil, args, CERTUTIL_TIMEOUT, 0),
        Outcome::Exited { code: Some(0), .. }
    )
}

fn has_entry(certutil: &Path, db: &Path, nickname: &str) -> bool {
    let args = [
        "-L".into(),
        "-d".into(),
        db_arg(db),
        "-n".into(),
        nickname.into(),
    ];
    succeeded(certutil, &args)
}

/// Ist die CA in **allen** NSS-Datenbanken eingetragen? `None` = nicht
/// prüfbar (`certutil` fehlt).
pub(crate) fn nss_trusted(nickname: &str) -> Option<bool> {
    let certutil = find_certutil()?;
    let dbs = nss_databases(&dirs::home_dir()?);
    Some(!dbs.is_empty() && dbs.iter().all(|db| has_entry(&certutil, db, nickname)))
}

/// Trägt die CA in alle NSS-Datenbanken des Benutzers ein. Fehlt
/// `~/.pki/nssdb`, wird sie angelegt (Chrome nutzt sie dann).
///
/// # Errors
/// `certutil` fehlt oder mindestens eine Datenbank ließ sich nicht ändern.
pub(crate) fn install_nss(ca_file: &Path, nickname: &str) -> Result<(), String> {
    let certutil = find_certutil().ok_or(ERR_CERTUTIL_MISSING)?;
    let home = dirs::home_dir().ok_or("Home-Verzeichnis nicht ermittelbar.")?;
    install_into(&certutil, &home, ca_file, nickname)
}

fn install_into(
    certutil: &Path,
    home: &Path,
    ca_file: &Path,
    nickname: &str,
) -> Result<(), String> {
    let shared = home.join(".pki/nssdb");
    if !shared.join("cert9.db").is_file() {
        std::fs::create_dir_all(&shared)
            .map_err(|e| format!("{} konnte nicht angelegt werden: {e}", shared.display()))?;
        let args = [
            "-N".into(),
            "--empty-password".into(),
            "-d".into(),
            db_arg(&shared),
        ];
        if !succeeded(certutil, &args) {
            return Err("Die NSS-Datenbank konnte nicht angelegt werden.".into());
        }
    }
    let failed: Vec<String> = nss_databases(home)
        .iter()
        .filter(|db| !has_entry(certutil, db, nickname))
        .filter(|db| {
            let args = [
                "-A".into(),
                "-d".into(),
                db_arg(db),
                "-t".into(),
                "C,,".into(),
                "-n".into(),
                nickname.into(),
                "-i".into(),
                ca_file.as_os_str().to_owned(),
            ];
            !succeeded(certutil, &args)
        })
        .map(|db| db.display().to_string())
        .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "Die CA konnte nicht eingetragen werden in: {}",
            failed.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssl::tests::TempDir;

    #[test]
    fn system_command_per_distro() {
        let ca = Path::new("/home/u/.local/share/taurigon/ca/rootCA.pem");
        let p11 = "sudo trust anchor '/home/u/.local/share/taurigon/ca/rootCA.pem'";
        assert_eq!(system_command(&Distro::Fedora(None), ca).unwrap(), p11);
        assert_eq!(system_command(&Distro::Arch(None), ca).unwrap(), p11);
        assert_eq!(
            system_command(&Distro::Debian(None), ca).unwrap(),
            "sudo cp '/home/u/.local/share/taurigon/ca/rootCA.pem' \
             /usr/local/share/ca-certificates/taurigon.crt && sudo update-ca-certificates"
        );
        assert_eq!(system_command(&Distro::Other("void".into()), ca), None);
    }

    #[test]
    fn system_command_rejects_unsafe_paths() {
        for bad in [
            "/h/o'brien/ca.pem",
            "/h/a\nb",
            "/h/!x",
            "/h/a\\b",
            "/h/jürgen",
        ] {
            assert_eq!(
                system_command(&Distro::Fedora(None), Path::new(bad)),
                None,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn bundle_search_ignores_line_wrapping() {
        let tmp = TempDir::new("bundle");
        let bundle = tmp.0.join("bundle.crt");
        let ca = "-----BEGIN CERTIFICATE-----\nQUJD\nREVG\n-----END CERTIFICATE-----\n";
        assert_eq!(found_in_bundles(ca, &[&bundle]), None);
        std::fs::write(&bundle, "# leer\n").unwrap();
        assert_eq!(found_in_bundles(ca, &[&bundle]), Some(false));
        std::fs::write(&bundle, "# x\n-----BEGIN CERTIFICATE-----\nQUJDREVG\n").unwrap();
        assert_eq!(found_in_bundles(ca, &[&bundle]), Some(true));
    }

    #[test]
    fn finds_shared_and_firefox_databases() {
        let home = TempDir::new("nss");
        assert!(nss_databases(&home.0).is_empty());
        for dir in [".pki/nssdb", ".mozilla/firefox/abc.default"] {
            std::fs::create_dir_all(home.0.join(dir)).unwrap();
            std::fs::write(home.0.join(dir).join("cert9.db"), "").unwrap();
        }
        assert_eq!(nss_databases(&home.0).len(), 2);
    }
}
