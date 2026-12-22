//! # Projekt-Datenmodell
//!
//! Definiert die Datenstruktur eines Projekts, wie sie in der Datenbank
//! gespeichert und ans Frontend serialisiert wird.

use serde::{Deserialize, Serialize};

/// Ein Web-Projekt, das über Taurigon verwaltet wird.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    /// Eindeutige ID (Primärschlüssel).
    pub id: i64,
    /// Projektname (klein, alphanumerisch + Bindestrich), z. B. "myapp".
    pub name: String,
    /// Vollständige Domain, z. B. "myapp.localhost".
    pub domain: String,
    /// Projekttyp: "php" oder "static".
    pub project_type: String,
    /// PHP-Version (nur bei PHP-Projekten), z. B. "8.3".
    pub php_version: Option<String>,
    /// Ausgewählte Tools der PHP-Umgebung (siehe
    /// [`crate::web::php_env::PHP_TOOLS`]).
    #[serde(default)]
    pub tools: Vec<String>,
    /// Eigene Containerfile-Zeilen der PHP-Umgebung.
    #[serde(default)]
    pub containerfile_extra: String,
    /// Absoluter Pfad zum Projektverzeichnis.
    pub path: String,
    /// Erstellungszeitpunkt (SQLite-datetime-String).
    pub created_at: String,
    /// HTTPS aktiv: Zertifikat + Schlüssel für das Projekt liegen
    /// vor (nicht in der DB gespeichert, sondern aus den Dateien abgeleitet).
    #[serde(default)]
    pub https: bool,
}
