//! # Datenbank-Modul
//!
//! Kapselt den SQLite-Zugang für persistente Metadaten (aktuell: Projekte).
//! Die Datenbank liegt XDG-konform unter `~/.local/share/taurigon/taurigon.db`.
//!
//! Wir nutzen `rusqlite` mit gebündeltem SQLite (Feature "bundled") – dadurch
//! gibt es keine System-Abhängigkeit zu einer libsqlite.

use std::path::PathBuf;

use rusqlite::Connection;

/// Öffnet die Datenbank und führt ausstehende Migrationen aus.
///
/// Legt bei Bedarf das übergeordnete Verzeichnis an.
///
/// # Errors
/// Gibt einen Fehlerstring zurück, wenn Verzeichnis/DB nicht erstellt oder
/// die Migration nicht ausgeführt werden konnte.
pub fn open_and_migrate() -> Result<Connection, String> {
    let path = db_path();

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("DB-Verzeichnis konnte nicht angelegt werden: {e}"))?;
    }

    let conn = Connection::open(&path)
        .map_err(|e| format!("Datenbank konnte nicht geöffnet werden: {e}"))?;

    migrate(&conn)?;
    Ok(conn)
}

/// Führt das Schema-Setup aus (idempotent via `IF NOT EXISTS`).
///
/// `port_overrides` enthält vom Nutzer gesetzte Host-Ports (Schlüssel siehe
/// [`crate::ports::PortTarget::key`]); ohne Eintrag gilt der Standard-Port.
pub(crate) fn migrate(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS projects (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            name          TEXT NOT NULL UNIQUE,
            domain        TEXT NOT NULL,
            project_type  TEXT NOT NULL,
            php_version   TEXT,
            path          TEXT NOT NULL,
            created_at    TEXT NOT NULL DEFAULT (datetime('now'))
        );
        CREATE TABLE IF NOT EXISTS port_overrides (
            key   TEXT PRIMARY KEY,
            port  INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS settings (
            key    TEXT PRIMARY KEY,
            value  TEXT NOT NULL
        );",
    )
    .map_err(|e| format!("Migration fehlgeschlagen: {e}"))?;
    // PHP-Umgebung je Projekt (Spalten kamen später dazu).
    add_column(conn, "projects", "tools", "TEXT NOT NULL DEFAULT ''")?;
    add_column(
        conn,
        "projects",
        "containerfile_extra",
        "TEXT NOT NULL DEFAULT ''",
    )
}

/// Ergänzt eine Spalte, falls sie fehlt. Alle Werte sind feste Literale.
fn add_column(conn: &Connection, table: &str, column: &str, decl: &str) -> Result<(), String> {
    let exists: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
            [table, column],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .map_err(|e| format!("Migration fehlgeschlagen: {e}"))?;
    if !exists {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {column} {decl};"))
            .map_err(|e| format!("Migration fehlgeschlagen: {e}"))?;
    }
    Ok(())
}

/// Liest eine Einstellung (`None`, wenn nicht gesetzt).
///
/// # Arguments
/// * `key` - Name der Einstellung (z. B. [`SETTING_ENGINE`]).
pub(crate) fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .map(Some)
    .or_else(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => Ok(None),
        other => Err(other.to_string()),
    })
}

/// Speichert eine Einstellung. Ein leerer Wert löscht sie (= Standard).
pub(crate) fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    let result = if value.is_empty() {
        conn.execute("DELETE FROM settings WHERE key = ?1", [key])
    } else {
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, value],
        )
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Schlüssel der bevorzugten Container-Engine („podman“ / „docker“).
pub(crate) const SETTING_ENGINE: &str = "engine";

/// Liefert den Pfad zur Datenbankdatei.
pub(crate) fn db_path() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("taurigon").join("taurigon.db"))
        .unwrap_or_else(|| PathBuf::from("./taurigon-data/taurigon.db"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        conn
    }

    #[test]
    fn unset_setting_is_none() {
        assert_eq!(get_setting(&conn(), SETTING_ENGINE).unwrap(), None);
    }

    #[test]
    fn setting_can_be_saved_replaced_and_cleared() {
        let conn = conn();
        set_setting(&conn, SETTING_ENGINE, "docker").unwrap();
        assert_eq!(
            get_setting(&conn, SETTING_ENGINE).unwrap().as_deref(),
            Some("docker")
        );
        set_setting(&conn, SETTING_ENGINE, "podman").unwrap();
        assert_eq!(
            get_setting(&conn, SETTING_ENGINE).unwrap().as_deref(),
            Some("podman")
        );
        // Leerer Wert = zurück auf Standard.
        set_setting(&conn, SETTING_ENGINE, "").unwrap();
        assert_eq!(get_setting(&conn, SETTING_ENGINE).unwrap(), None);
    }

    #[test]
    fn migration_is_idempotent() {
        let conn = conn();
        migrate(&conn).unwrap();
        set_setting(&conn, "a", "b").unwrap();
        migrate(&conn).unwrap();
        assert_eq!(get_setting(&conn, "a").unwrap().as_deref(), Some("b"));
    }
}
