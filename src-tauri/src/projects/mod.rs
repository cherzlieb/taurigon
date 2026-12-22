//! # Projekt-Verwaltung
//!
//! Der [`ProjectManager`] verwaltet Projekte: anlegen (inkl. Verzeichnis +
//! Start-Dateien), auflisten und löschen. Die Metadaten liegen in SQLite,
//! die Projektdateien unter `~/.local/share/taurigon/projects/<name>/`.

pub mod model;

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

use crate::web::catalog::is_supported_php_version;
use crate::web::php_env::{normalize_extra, normalize_tools};
use model::Project;

/// Vorlage für ein leeres PHP-Projekt.
const PHP_INDEX: &str = r#"<?php
phpinfo();
"#;

/// Vorlage für ein statisches Projekt.
const STATIC_HTML: &str = r#"<!DOCTYPE html>
<html lang="de">
  <head>
    <meta charset="utf-8" />
    <title>Neues Taurigon-Projekt</title>
  </head>
  <body>
    <h1>Es funktioniert! 🎉</h1>
    <p>Dieses Projekt wird von Taurigon verwaltet.</p>
  </body>
</html>
"#;

/// Zerlegt die gespeicherte Tool-Liste (`node,wpcli`).
fn split_tools(value: &str) -> Vec<String> {
    value
        .split(',')
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect()
}

/// Verwaltet Projekte über eine geliehene DB-Verbindung.
pub struct ProjectManager<'a> {
    /// Geliehene SQLite-Verbindung.
    conn: &'a Connection,
    /// Basisverzeichnis für Projektdateien.
    projects_root: PathBuf,
    /// Verzeichnis der Projekt-Zertifikate (für [`Project::https`]).
    certs_dir: PathBuf,
}

impl<'a> ProjectManager<'a> {
    /// Erstellt einen ProjectManager mit dem Standard-Projektverzeichnis.
    pub fn new(conn: &'a Connection) -> Self {
        Self {
            conn,
            projects_root: default_projects_root(),
            certs_dir: crate::ssl::default_certs_dir(),
        }
    }

    /// Listet alle Projekte, neueste zuerst.
    pub fn list(&self) -> Result<Vec<Project>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, name, domain, project_type, php_version, path, created_at,
                        tools, containerfile_extra
                 FROM projects ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |r| {
                Ok(Project {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    domain: r.get(2)?,
                    project_type: r.get(3)?,
                    php_version: r.get(4)?,
                    path: r.get(5)?,
                    created_at: r.get(6)?,
                    tools: split_tools(&r.get::<_, String>(7)?),
                    containerfile_extra: r.get(8)?,
                    https: false,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for row in rows {
            let mut project = row.map_err(|e| e.to_string())?;
            project.https = crate::ssl::has_cert(&self.certs_dir, &project.name);
            out.push(project);
        }
        Ok(out)
    }

    /// Sucht ein Projekt über seinen Namen.
    ///
    /// # Errors
    /// Ungültiger Name, Projekt nicht gefunden oder DB-Fehler.
    pub fn find_by_name(&self, name: &str) -> Result<Project, String> {
        validate_name(name)?;
        self.list()?
            .into_iter()
            .find(|p| p.name == name)
            .ok_or_else(|| format!("Das Projekt „{name}“ wurde nicht gefunden."))
    }

    /// Legt ein neues Projekt an: Verzeichnis + Start-Dateien + DB-Eintrag.
    ///
    /// # Arguments
    /// * `name`         - Gewünschter Projektname (wird normalisiert).
    /// * `project_type` - "php" oder "static".
    /// * `php_version`  - z. B. Some("8.3") bei PHP-Projekten.
    ///
    /// # Errors
    /// - Ungültiger Name
    /// - Verzeichnis existiert bereits
    /// - I/O- oder DB-Fehler (mit Rollback des Verzeichnisses)
    pub fn create(
        &self,
        name: &str,
        project_type: &str,
        php_version: Option<String>,
    ) -> Result<Project, String> {
        let name = name.trim().to_lowercase();
        validate_name(&name)?;
        validate_project_type(project_type)?;
        let php_version = normalize_php_version(project_type, php_version)?;

        let domain = format!("{name}.localhost");
        let path = self.projects_root.join(&name);

        if path.exists() {
            return Err(format!("Verzeichnis existiert bereits: {}", path.display()));
        }

        // Verzeichnis + Start-Dateien anlegen.
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("Verzeichnis konnte nicht angelegt werden: {e}"))?;
        scaffold(&path, project_type)
            .map_err(|e| format!("Start-Dateien konnten nicht erstellt werden: {e}"))?;

        let path_str = path.to_string_lossy().to_string();

        // DB-Eintrag (bei Fehler Verzeichnis wieder entfernen).
        let insert = self.conn.execute(
            "INSERT INTO projects (name, domain, project_type, php_version, path)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![name, domain, project_type, php_version, path_str],
        );

        if let Err(e) = insert {
            let _ = std::fs::remove_dir_all(&path);
            return Err(format!("DB-Eintrag fehlgeschlagen: {e}"));
        }

        let id = self.conn.last_insert_rowid();

        Ok(Project {
            id,
            name,
            domain,
            project_type: project_type.to_string(),
            php_version,
            path: path_str,
            created_at: String::new(),
            tools: Vec::new(),
            containerfile_extra: String::new(),
            https: false,
        })
    }

    /// Ändert die PHP-Version eines PHP-Projekts.
    ///
    /// Die Projektdateien bleiben unberührt; der Aufrufer lädt danach die
    /// Web-Konfiguration neu (vHost zeigt dann auf den neuen PHP-FPM).
    ///
    /// # Errors
    /// - Projekt existiert nicht
    /// - Projekt ist nicht vom Typ „php“
    /// - Version nicht in der Allowlist
    pub fn set_php_version(&self, id: i64, php_version: &str) -> Result<(), String> {
        let project_type: String = self
            .conn
            .query_row(
                "SELECT project_type FROM projects WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .map_err(|_| "Das Projekt wurde nicht gefunden.".to_string())?;
        if project_type != "php" {
            return Err("Nur PHP-Projekte haben eine PHP-Version.".into());
        }
        let version = normalize_php_version(&project_type, Some(php_version.to_string()))?;
        self.conn
            .execute(
                "UPDATE projects SET php_version = ?1 WHERE id = ?2",
                params![version, id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Speichert die PHP-Umgebung (Tools und eigene Zeilen) eines
    /// PHP-Projekts.
    ///
    /// # Errors
    /// Projekt fehlt oder ist nicht PHP, unbekanntes Tool, unzulässige Zeilen.
    pub fn set_php_env(&self, name: &str, tools: &[String], extra: &str) -> Result<(), String> {
        let project = self.find_by_name(name)?;
        if project.project_type != "php" {
            return Err("Nur PHP-Projekte haben eine PHP-Umgebung.".into());
        }
        let tools = normalize_tools(tools)?;
        let extra = normalize_extra(extra)?;
        self.conn
            .execute(
                "UPDATE projects SET tools = ?1, containerfile_extra = ?2 WHERE id = ?3",
                params![tools.join(","), extra, project.id],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Löscht ein Projekt (DB-Eintrag + optional die Dateien).
    ///
    /// # Arguments
    /// * `id`           - Projekt-ID.
    /// * `delete_files` - Wenn `true`, wird auch das Verzeichnis gelöscht.
    pub fn delete(&self, id: i64, delete_files: bool) -> Result<(), String> {
        // Pfad vor dem Löschen merken.
        let path: Option<String> = self
            .conn
            .query_row(
                "SELECT path FROM projects WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .ok();

        self.conn
            .execute("DELETE FROM projects WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;

        if delete_files {
            if let Some(p) = path {
                let _ = std::fs::remove_dir_all(p);
            }
        }
        Ok(())
    }
}

/// Legt die Start-Dateien je nach Projekttyp an.
fn scaffold(path: &Path, project_type: &str) -> std::io::Result<()> {
    match project_type {
        "static" => std::fs::write(path.join("index.html"), STATIC_HTML)?,
        // Default: PHP.
        _ => std::fs::write(path.join("index.php"), PHP_INDEX)?,
    }
    Ok(())
}

/// Unterstützte Projekttypen.
pub const PROJECT_TYPES: [&str; 2] = ["php", "static"];

/// Maximale Länge eines Projektnamens (= DNS-Label von `<name>.localhost`).
const MAX_NAME_LEN: usize = 63;

/// Validiert den Projekttyp gegen [`PROJECT_TYPES`].
pub(crate) fn validate_project_type(project_type: &str) -> Result<(), String> {
    if PROJECT_TYPES.contains(&project_type) {
        Ok(())
    } else {
        Err(format!("Unbekannter Projekttyp: {project_type}"))
    }
}

/// Prüft die PHP-Version passend zum Projekttyp.
///
/// - `"php"`: Version ist Pflicht und muss in
///   [`PHP_VERSIONS`](crate::web::catalog::PHP_VERSIONS) stehen.
/// - sonst (statisch): Version wird verworfen (`None`).
///
/// Die Version fließt in Image-, Container-Namen und vHost-Config ein,
/// deshalb gilt eine strikte Allowlist.
pub(crate) fn normalize_php_version(
    project_type: &str,
    php_version: Option<String>,
) -> Result<Option<String>, String> {
    if project_type != "php" {
        return Ok(None);
    }
    match php_version {
        Some(v) if is_supported_php_version(&v) => Ok(Some(v)),
        Some(v) => Err(format!("Nicht unterstützte PHP-Version: {v}")),
        None => Err("Für PHP-Projekte muss eine PHP-Version angegeben werden.".into()),
    }
}

/// Validiert einen Projektnamen: nur `a-z`, `0-9`, `-`; 1–63 Zeichen; kein
/// Bindestrich am Anfang/Ende.
///
/// Der Name wird zu Verzeichnisname, Dateiname der vHost-Config und
/// Subdomain – daher keine Punkte, Schrägstriche oder Leerzeichen.
pub(crate) fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Der Projektname darf nicht leer sein.".into());
    }
    if name.len() > MAX_NAME_LEN {
        return Err(format!(
            "Der Projektname darf höchstens {MAX_NAME_LEN} Zeichen lang sein."
        ));
    }
    let valid = name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid {
        return Err("Nur Kleinbuchstaben, Ziffern und Bindestriche sind erlaubt.".into());
    }
    if name.starts_with('-') || name.ends_with('-') {
        return Err("Der Name darf nicht mit einem Bindestrich beginnen/enden.".into());
    }
    Ok(())
}

/// Liefert das Basisverzeichnis für Projektdateien.
pub(crate) fn default_projects_root() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("taurigon").join("projects"))
        .unwrap_or_else(|| PathBuf::from("./taurigon-data/projects"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- set_php_version -----------------------------------------------------

    /// In-Memory-DB mit je einem PHP- und einem statischen Projekt (IDs 1, 2).
    fn db_with_projects() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO projects (name, domain, project_type, php_version, path)
               VALUES ('shop', 'shop.localhost', 'php', '8.3', '/tmp/shop');
             INSERT INTO projects (name, domain, project_type, php_version, path)
               VALUES ('site', 'site.localhost', 'static', NULL, '/tmp/site');",
        )
        .unwrap();
        conn
    }

    fn php_version_of(conn: &Connection, id: i64) -> Option<String> {
        conn.query_row(
            "SELECT php_version FROM projects WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn php_version_can_be_changed() {
        let conn = db_with_projects();
        ProjectManager::new(&conn)
            .set_php_version(1, "8.5")
            .unwrap();
        assert_eq!(php_version_of(&conn, 1).as_deref(), Some("8.5"));
    }

    #[test]
    fn php_version_change_validates_input() {
        let conn = db_with_projects();
        let m = ProjectManager::new(&conn);
        assert!(m.set_php_version(1, "../evil").is_err());
        assert!(m.set_php_version(1, "7.4").is_err());
        assert!(m.set_php_version(1, "").is_err());
        // Statische Projekte haben keine PHP-Version.
        assert!(m.set_php_version(2, "8.3").is_err());
        // Unbekanntes Projekt.
        assert!(m.set_php_version(99, "8.3").is_err());
        // Nichts wurde verändert.
        assert_eq!(php_version_of(&conn, 1).as_deref(), Some("8.3"));
        assert_eq!(php_version_of(&conn, 2), None);
    }

    #[test]
    fn find_by_name_and_https_flag_from_cert_files() {
        let conn = db_with_projects();
        let certs = std::env::temp_dir().join(format!(
            "taurigon-projects-test-{}-certs",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&certs);
        std::fs::create_dir_all(&certs).unwrap();
        let m = ProjectManager {
            conn: &conn,
            projects_root: PathBuf::from("/tmp"),
            certs_dir: certs.clone(),
        };
        assert!(!m.find_by_name("shop").unwrap().https);
        std::fs::write(certs.join("shop.crt.pem"), "c").unwrap();
        std::fs::write(certs.join("shop.key.pem"), "k").unwrap();
        assert!(m.find_by_name("shop").unwrap().https);
        assert!(!m.find_by_name("site").unwrap().https);
        assert!(m.find_by_name("nope").is_err());
        assert!(m.find_by_name("../shop").is_err());

        let json = serde_json::to_value(m.find_by_name("shop").unwrap()).unwrap();
        assert_eq!(json["https"], true);
        let _ = std::fs::remove_dir_all(&certs);
    }

    // ---- validate_name -------------------------------------------------------

    #[test]
    fn name_accepts_valid_names() {
        let max = "a".repeat(MAX_NAME_LEN);
        for name in [
            "a",
            "1",
            "shop",
            "my-app",
            "app2",
            "a-b-c",
            "123",
            max.as_str(),
        ] {
            assert!(validate_name(name).is_ok(), "sollte gültig sein: {name:?}");
        }
    }

    #[test]
    fn name_rejects_empty_and_too_long() {
        assert!(validate_name("").is_err());
        assert!(validate_name(&"a".repeat(MAX_NAME_LEN + 1)).is_err());
        assert_eq!(MAX_NAME_LEN, 63);
    }

    #[test]
    fn name_rejects_leading_or_trailing_hyphen() {
        for name in ["-", "-a", "a-", "-a-"] {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn name_rejects_path_traversal_and_separators() {
        let cases = [
            "..",
            ".",
            "../x",
            "x/..",
            "a/b",
            "a\\b",
            "..\\x",
            "/etc",
            "a.b",
            "a.localhost",
            "x\0",
            "%2e%2e",
        ];
        for name in cases {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
    }

    #[test]
    fn name_rejects_uppercase_whitespace_and_special_chars() {
        let cases = [
            "App",
            "A",
            "a b",
            " a",
            "a ",
            "a\n",
            "a_b",
            "a;b",
            "a'b",
            "a\"b",
            "a`b",
            "a$b",
            "a{b",
            "a}b",
            "a#b",
            "ä",
            "straße",
            "\u{0430}pp",
            "\u{FF41}",
        ];
        for name in cases {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
    }

    // ---- validate_project_type -----------------------------------------------

    #[test]
    fn project_type_accepts_known_types() {
        for t in PROJECT_TYPES {
            assert!(validate_project_type(t).is_ok(), "{t:?}");
        }
        assert!(validate_project_type("php").is_ok());
        assert!(validate_project_type("static").is_ok());
    }

    #[test]
    fn project_type_rejects_unknown_types() {
        for t in [
            "", "PHP", "Static", "php ", " php", "node", "../php", "php\n", "html",
        ] {
            assert!(validate_project_type(t).is_err(), "{t:?}");
        }
    }

    // ---- normalize_php_version -----------------------------------------------

    #[test]
    fn php_requires_version() {
        assert!(normalize_php_version("php", None).is_err());
    }

    #[test]
    fn php_accepts_supported_versions() {
        for v in crate::web::catalog::PHP_VERSIONS {
            assert_eq!(
                normalize_php_version("php", Some(v.to_string())),
                Ok(Some(v.to_string()))
            );
        }
    }

    #[test]
    fn php_rejects_unknown_versions() {
        let cases = [
            "",
            "7.4",
            "8",
            "8.1",
            "8.7",
            "9.0",
            "8.3.1",
            " 8.3",
            "8.3 ",
            "8,3",
            "83",
            "latest",
            "8.3-fpm",
            "../x",
            "../../etc/passwd",
            "8.3/../x",
            "8.3;rm",
            "8.3\n",
        ];
        for v in cases {
            assert!(
                normalize_php_version("php", Some(v.to_string())).is_err(),
                "{v:?}"
            );
        }
    }

    #[test]
    fn static_discards_version() {
        assert_eq!(normalize_php_version("static", None), Ok(None));
        assert_eq!(
            normalize_php_version("static", Some("8.3".into())),
            Ok(None)
        );
        assert_eq!(
            normalize_php_version("static", Some("../x".into())),
            Ok(None)
        );
    }
}
