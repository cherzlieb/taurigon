//! # Eigene lokale Zertifizierungsstelle (CA)
//!
//! Taurigon erzeugt einmalig eine CA und signiert damit die Zertifikate der
//! Projekte. Der Nutzer muss nur diese CA als vertrauenswürdig eintragen
//! (siehe [`super::trust`] und [`super::windows_ca`]).
//!
//! - ECDSA P-256, 10 Jahre, `pathlen 0` (keine Zwischen-CAs).
//! - **Name Constraints:** nur DNS `localhost` (inkl. Subdomains), alle
//!   IP-Adressen ausgeschlossen. Ein entwendeter Schlüssel taugt damit nicht
//!   für fremde Domains.
//! - Ablage in `~/.local/share/taurigon/ca/` (`0700`, Schlüssel `0600`) –
//!   bewusst **nicht** im Zertifikats-Ordner, der in den Proxy gemountet wird.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType, GeneralSubtree,
    IsCa, Issuer, KeyPair, KeyUsagePurpose, NameConstraints, PublicKeyData,
};
use time::{Duration, OffsetDateTime};

/// Dateiname des CA-Zertifikats.
pub(crate) const ROOT_CA_FILE: &str = "rootCA.pem";

/// Dateiname des privaten CA-Schlüssels.
pub(crate) const ROOT_KEY_FILE: &str = "rootCA-key.pem";

/// Laufzeit der CA in Tagen (rund 10 Jahre).
const CA_VALID_DAYS: i64 = 3650;

/// Verhindert, dass zwei Aufrufe gleichzeitig eine CA anlegen.
static CREATE_LOCK: Mutex<()> = Mutex::new(());

/// Geladene CA, bereit zum Signieren.
pub(crate) struct Ca {
    /// Signierer (Name + privater Schlüssel der CA).
    pub issuer: Issuer<'static, KeyPair>,
}

/// Standard-Verzeichnis der CA.
pub(crate) fn default_ca_dir() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("taurigon").join("ca"))
        .unwrap_or_else(|| PathBuf::from("./taurigon-data/ca"))
}

/// Lädt die CA und legt sie beim ersten Mal an.
///
/// Eine unvollständige oder defekte CA wird gemeldet und **nicht**
/// überschrieben: Sie ist vermutlich schon als vertrauenswürdig eingetragen.
///
/// # Errors
/// Verständliche deutsche Meldung (nicht anlegbar, unvollständig, defekt).
pub(crate) fn load_or_create(dir: &Path) -> Result<Ca, String> {
    let _guard = CREATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let has_cert = dir.join(ROOT_CA_FILE).exists();
    let has_key = dir.join(ROOT_KEY_FILE).exists();
    match (has_cert, has_key) {
        (false, false) => create(dir)?,
        (true, true) => {}
        _ => {
            return Err(format!(
                "Die lokale CA in {} ist unvollständig ({ROOT_CA_FILE} und {ROOT_KEY_FILE} \
                 gehören zusammen). Bitte den Ordner prüfen oder löschen.",
                dir.display()
            ))
        }
    }
    load(dir)
}

/// Liest Zertifikat und Schlüssel und prüft, dass beide zusammenpassen.
fn load(dir: &Path) -> Result<Ca, String> {
    let broken = |what: String| {
        format!(
            "Die lokale CA in {} ist defekt: {what}. Bitte den Ordner prüfen oder löschen.",
            dir.display()
        )
    };
    let cert_pem = std::fs::read_to_string(dir.join(ROOT_CA_FILE))
        .map_err(|e| broken(format!("{ROOT_CA_FILE} nicht lesbar ({e})")))?;
    let key_pem = std::fs::read_to_string(dir.join(ROOT_KEY_FILE))
        .map_err(|e| broken(format!("{ROOT_KEY_FILE} nicht lesbar ({e})")))?;
    let key = KeyPair::from_pem(&key_pem).map_err(|e| broken(format!("Schlüssel: {e}")))?;

    let (_, pem) = x509_parser::pem::parse_x509_pem(cert_pem.as_bytes())
        .map_err(|e| broken(format!("Zertifikat: {e}")))?;
    let cert = pem
        .parse_x509()
        .map_err(|e| broken(format!("Zertifikat: {e}")))?;
    if cert.public_key().raw != key.subject_public_key_info().as_slice() {
        return Err(broken(
            "Schlüssel und Zertifikat passen nicht zusammen".into(),
        ));
    }

    let issuer =
        Issuer::from_ca_cert_pem(&cert_pem, key).map_err(|e| broken(format!("Zertifikat: {e}")))?;
    Ok(Ca { issuer })
}

/// Erzeugt eine neue CA. Geschrieben wird in ein Nachbarverzeichnis, das am
/// Ende in einem Schritt umbenannt wird – so entsteht nie eine halbe CA.
fn create(dir: &Path) -> Result<(), String> {
    let fail =
        |e: &dyn std::fmt::Display| format!("Die lokale CA konnte nicht angelegt werden: {e}");

    let key = KeyPair::generate().map_err(|e| fail(&e))?;
    let cert = ca_params().self_signed(&key).map_err(|e| fail(&e))?;

    let parent = dir.parent().ok_or_else(|| fail(&"ungültiger Pfad"))?;
    std::fs::create_dir_all(parent).map_err(|e| fail(&e))?;
    let staging = dir.with_extension(format!("tmp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&staging)
        .map_err(|e| fail(&e))?;

    let result = write_new(&staging.join(ROOT_KEY_FILE), &key.serialize_pem(), 0o600)
        .and_then(|()| write_new(&staging.join(ROOT_CA_FILE), &cert.pem(), 0o644))
        // Ersetzt auch ein vorhandenes, leeres Verzeichnis.
        .and_then(|()| std::fs::rename(&staging, dir));
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result.map_err(|e| fail(&e))
}

/// Legt eine neue Datei mit den gewünschten Rechten an.
pub(super) fn write_new(path: &Path, content: &str, mode: u32) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()
}

/// Parameter des CA-Zertifikats.
fn ca_params() -> CertificateParams {
    let mut params = CertificateParams::default();
    let mut name = DistinguishedName::new();
    name.push(DnType::OrganizationName, "Taurigon");
    name.push(DnType::CommonName, common_name());
    params.distinguished_name = name;

    let now = OffsetDateTime::now_utc();
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(CA_VALID_DAYS);
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![GeneralSubtree::DnsName("localhost".into())],
        excluded_subtrees: vec![
            GeneralSubtree::IpAddress(CidrSubnet::V4([0; 4], [0; 4])),
            GeneralSubtree::IpAddress(CidrSubnet::V6([0; 16], [0; 16])),
        ],
    });
    params
}

/// „Taurigon Local CA (user@host)“ – damit man die CA im Trust-Store
/// zuordnen kann.
fn common_name() -> String {
    let clean = |s: String| {
        s.trim()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
            .take(32)
            .collect::<String>()
    };
    let user = clean(std::env::var("USER").unwrap_or_default());
    let host = clean(std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default());
    format!("Taurigon Local CA ({user}@{host})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssl::tests::TempDir;
    use std::os::unix::fs::PermissionsExt;
    use x509_parser::extensions::GeneralName;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn creates_ca_once_with_tight_permissions() {
        let tmp = TempDir::new("ca-create");
        let dir = tmp.0.join("ca");
        load_or_create(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(ROOT_KEY_FILE)), 0o600);
        assert_eq!(mode(&dir.join(ROOT_CA_FILE)) & 0o022, 0);

        let first = std::fs::read_to_string(dir.join(ROOT_CA_FILE)).unwrap();
        load_or_create(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(ROOT_CA_FILE)).unwrap(),
            first
        );
    }

    #[test]
    fn ca_is_constrained_to_localhost() {
        let tmp = TempDir::new("ca-constraints");
        let dir = tmp.0.join("ca");
        load_or_create(&dir).unwrap();

        let pem = std::fs::read(dir.join(ROOT_CA_FILE)).unwrap();
        let (_, pem) = x509_parser::pem::parse_x509_pem(&pem).unwrap();
        let cert = pem.parse_x509().unwrap();
        let basic = cert.basic_constraints().unwrap().unwrap().value;
        assert!(basic.ca);
        assert_eq!(basic.path_len_constraint, Some(0));

        let constraints = cert.name_constraints().unwrap().unwrap().value;
        let permitted = constraints.permitted_subtrees.as_ref().unwrap();
        assert_eq!(permitted.len(), 1);
        assert!(matches!(
            permitted[0].base,
            GeneralName::DNSName("localhost")
        ));
        assert_eq!(constraints.excluded_subtrees.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn incomplete_or_mismatched_ca_is_never_overwritten() {
        let tmp = TempDir::new("ca-broken");
        let dir = tmp.0.join("ca");
        load_or_create(&dir).unwrap();
        let cert = std::fs::read_to_string(dir.join(ROOT_CA_FILE)).unwrap();

        // Fremder Schlüssel passt nicht zum Zertifikat.
        let other = KeyPair::generate().unwrap().serialize_pem();
        std::fs::write(dir.join(ROOT_KEY_FILE), other).unwrap();
        let err = load_or_create(&dir).err().unwrap();
        assert!(err.contains("passen nicht zusammen"), "{err}");

        std::fs::remove_file(dir.join(ROOT_KEY_FILE)).unwrap();
        let err = load_or_create(&dir).err().unwrap();
        assert!(err.contains("unvollständig"), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.join(ROOT_CA_FILE)).unwrap(),
            cert
        );
    }
}
