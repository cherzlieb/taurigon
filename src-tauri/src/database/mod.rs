//! # Datenbank-Verwaltung
//!
//! Der [`DatabaseManager`] verwaltet Datenbanken und Benutzer in den laufenden
//! MariaDB- und PostgreSQL-Containern. Die SQL-Befehle werden per
//! `engine.exec()` **im jeweiligen Container** ausgeführt – es wird kein
//! separater DB-Client auf dem Host benötigt.
//!
//! ## Sicherheit
//! Es ist nie eine Shell beteiligt: SQL wird als eigenes argv-Element an
//! `mariadb -e` bzw. `psql -c` übergeben. Namen werden per Allowlist
//! ([`validate_ident`]) geprüft, Passwörter per [`validate_password`] geprüft
//! und mit [`escape_sql_literal`] escaped.
//!
//! ## Voraussetzung
//! Der jeweilige Dienst-Container muss laufen. Andernfalls schlägt `exec` fehl.

use serde::Serialize;

use crate::engine::{ContainerEngine, EngineError, EngineResult};

/// Container-Name des MariaDB-Dienstes.
const MARIADB_CONTAINER: &str = "taurigon-mariadb";
/// Container-Name des PostgreSQL-Dienstes.
const POSTGRES_CONTAINER: &str = "taurigon-postgres";

/// Root-Zugang MariaDB (siehe services/catalog.rs).
const MARIADB_ROOT_PW: &str = "root";
/// Superuser-Zugang PostgreSQL (siehe services/catalog.rs).
const POSTGRES_SUPERUSER: &str = "postgres";
const POSTGRES_PW: &str = "postgres";

/// Systemdatenbanken, die nicht in der UI angezeigt werden sollen.
const MARIADB_SYSTEM_DBS: [&str; 4] = ["information_schema", "mysql", "performance_schema", "sys"];
const POSTGRES_SYSTEM_DBS: [&str; 2] = ["postgres", "template1"];

/// Welche Datenbank-Engine gemeint ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbKind {
    MariaDB,
    Postgres,
}

impl DbKind {
    /// Parst die String-Kennung ("mariadb" | "postgres").
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "mariadb" => Some(DbKind::MariaDB),
            "postgres" => Some(DbKind::Postgres),
            _ => None,
        }
    }

    /// Der zugehörige Container-Name.
    fn container(&self) -> &'static str {
        match self {
            DbKind::MariaDB => MARIADB_CONTAINER,
            DbKind::Postgres => POSTGRES_CONTAINER,
        }
    }
}

/// Eine Datenbank-Information für das Frontend.
#[derive(Debug, Serialize)]
pub struct DatabaseInfo {
    /// Name der Datenbank.
    pub name: String,
}

/// Verwaltet Datenbanken über eine Container-Engine.
pub struct DatabaseManager<'a> {
    engine: &'a dyn ContainerEngine,
}

impl<'a> DatabaseManager<'a> {
    /// Erstellt einen DatabaseManager.
    pub fn new(engine: &'a dyn ContainerEngine) -> Self {
        Self { engine }
    }

    /// Listet die Benutzer-Datenbanken (ohne Systemdatenbanken).
    pub async fn list(&self, kind: DbKind) -> EngineResult<Vec<DatabaseInfo>> {
        let output = match kind {
            DbKind::MariaDB => self.mariadb_sql("SHOW DATABASES;").await?,
            DbKind::Postgres => {
                self.postgres_sql("SELECT datname FROM pg_database WHERE datistemplate = false;")
                    .await?
            }
        };

        let system: &[&str] = match kind {
            DbKind::MariaDB => &MARIADB_SYSTEM_DBS,
            DbKind::Postgres => &POSTGRES_SYSTEM_DBS,
        };

        let dbs = output
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .filter(|l| !system.contains(l))
            .map(|l| DatabaseInfo {
                name: l.to_string(),
            })
            .collect();

        Ok(dbs)
    }

    /// Legt eine neue Datenbank an.
    ///
    /// # Arguments
    /// * `kind` - MariaDB oder Postgres.
    /// * `name` - Datenbankname (validiert).
    pub async fn create_database(&self, kind: DbKind, name: &str) -> EngineResult<()> {
        validate_ident(name)?;
        match kind {
            DbKind::MariaDB => {
                let sql = format!("CREATE DATABASE `{name}`;");
                self.mariadb_sql(&sql).await.map(|_| ())
            }
            DbKind::Postgres => {
                let sql = format!("CREATE DATABASE \"{name}\";");
                self.postgres_sql(&sql).await.map(|_| ())
            }
        }
    }

    /// Löscht eine Datenbank.
    pub async fn drop_database(&self, kind: DbKind, name: &str) -> EngineResult<()> {
        validate_ident(name)?;
        match kind {
            DbKind::MariaDB => {
                let sql = format!("DROP DATABASE `{name}`;");
                self.mariadb_sql(&sql).await.map(|_| ())
            }
            DbKind::Postgres => {
                let sql = format!("DROP DATABASE \"{name}\";");
                self.postgres_sql(&sql).await.map(|_| ())
            }
        }
    }

    /// Legt einen Benutzer an und gewährt ihm alle Rechte auf eine Datenbank.
    ///
    /// # Arguments
    /// * `kind`     - MariaDB oder Postgres.
    /// * `database` - Ziel-Datenbank (muss existieren).
    /// * `user`     - Benutzername (validiert).
    /// * `password` - Passwort (validiert und als SQL-Literal escaped).
    pub async fn create_user(
        &self,
        kind: DbKind,
        database: &str,
        user: &str,
        password: &str,
    ) -> EngineResult<()> {
        validate_ident(database)?;
        validate_ident(user)?;
        validate_password(password)?;

        let pw = escape_sql_literal(password);
        let result = match kind {
            DbKind::MariaDB => {
                let sql = format!(
                    "CREATE USER '{user}'@'%' IDENTIFIED BY '{pw}'; \
                     GRANT ALL PRIVILEGES ON `{database}`.* TO '{user}'@'%'; \
                     FLUSH PRIVILEGES;"
                );
                self.mariadb_sql(&sql).await
            }
            DbKind::Postgres => {
                // E'...' wertet Backslashes unabhängig von
                // `standard_conforming_strings` immer als Escape aus – passend
                // zu escape_sql_literal().
                let sql = format!(
                    "CREATE USER \"{user}\" WITH PASSWORD E'{pw}'; \
                     GRANT ALL PRIVILEGES ON DATABASE \"{database}\" TO \"{user}\";"
                );
                self.postgres_sql(&sql).await
            }
        };

        // Das SQL enthält das Passwort – nicht in Fehlermeldungen durchreichen.
        result.map(|_| ()).map_err(hide_command)
    }

    /// Prüft, ob der DB-Container läuft (für UI-Hinweise).
    pub async fn is_available(&self, kind: DbKind) -> EngineResult<bool> {
        use crate::engine::ContainerState;
        Ok(matches!(
            self.engine.container_status(kind.container()).await?.state,
            ContainerState::Running
        ))
    }

    // ---- interne SQL-Helfer ------------------------------------------------

    /// Führt SQL im MariaDB-Container aus und liefert stdout.
    async fn mariadb_sql(&self, sql: &str) -> EngineResult<String> {
        self.engine
            .exec(
                MARIADB_CONTAINER,
                &[
                    "mariadb",
                    "-uroot",
                    &format!("-p{MARIADB_ROOT_PW}"),
                    "-N", // keine Spaltenköpfe
                    "-e",
                    sql,
                ],
            )
            .await
    }

    /// Führt SQL im Postgres-Container aus und liefert stdout.
    ///
    /// Ohne Shell: `env` setzt `PGPASSWORD`, das SQL ist ein eigenes
    /// argv-Element von `psql -c` und wird nirgends von einer Shell geparst.
    async fn postgres_sql(&self, sql: &str) -> EngineResult<String> {
        let pgpassword = format!("PGPASSWORD={POSTGRES_PW}");
        self.engine
            .exec(
                POSTGRES_CONTAINER,
                &[
                    "env",
                    &pgpassword,
                    "psql",
                    "-U",
                    POSTGRES_SUPERUSER,
                    "-tA", // nur Werte, keine Ausrichtung/Kopfzeilen
                    "-c",
                    sql,
                ],
            )
            .await
    }
}

/// Maximale Länge eines Bezeichners (PostgreSQL: NAMEDATALEN - 1).
const MAX_IDENT_LEN: usize = 63;

/// Validiert einen Bezeichner (DB-/Benutzername) per Allowlist.
///
/// Entspricht `^[A-Za-z_][A-Za-z0-9_]{0,62}$`: nur ASCII-Buchstaben, Ziffern
/// und Unterstriche, 1–63 Zeichen, nicht mit einer Ziffer beginnend. Damit
/// kann ein Name weder aus Quotes (`` ` ``, `"`, `'`) ausbrechen noch
/// Shell-/SQL-Sonderzeichen enthalten.
pub(crate) fn validate_ident(name: &str) -> Result<(), EngineError> {
    if name.is_empty() {
        return Err(invalid("Name darf nicht leer sein"));
    }
    if name.len() > MAX_IDENT_LEN {
        return Err(invalid(format!(
            "Name darf höchstens {MAX_IDENT_LEN} Zeichen lang sein"
        )));
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(invalid("Nur Buchstaben, Ziffern und Unterstriche erlaubt"));
    }
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(invalid("Name darf nicht mit einer Ziffer beginnen"));
    }
    Ok(())
}

/// Validiert ein Datenbank-Passwort.
///
/// Nicht leer, keine Steuerzeichen (inkl. NUL, Zeilenumbruch, Tab, DEL).
/// Alle übrigen Zeichen sind erlaubt und werden von [`escape_sql_literal`]
/// sicher in ein SQL-String-Literal überführt.
pub(crate) fn validate_password(password: &str) -> Result<(), EngineError> {
    if password.is_empty() {
        return Err(invalid("Passwort darf nicht leer sein"));
    }
    if password.chars().any(char::is_control) {
        return Err(invalid("Passwort darf keine Steuerzeichen enthalten"));
    }
    Ok(())
}

/// Escaped einen Wert für ein SQL-String-Literal in einfachen Quotes.
///
/// Verdoppelt `\` und `'`. Passt für MariaDB (`'...'`, Backslash ist dort
/// standardmäßig Escape-Zeichen) und PostgreSQL-Escape-Strings (`E'...'`).
/// Der Backslash wird zuerst ersetzt, damit das Ergebnis eindeutig bleibt.
pub(crate) fn escape_sql_literal(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "''")
}

/// Baut einen Validierungsfehler.
fn invalid(msg: impl Into<String>) -> EngineError {
    EngineError::InvalidInput(msg.into())
}

/// Entfernt das ausgeführte Kommando aus einem Fehler, z. B. weil das SQL
/// ein Passwort enthält. stderr bleibt für die Fehlersuche erhalten.
fn hide_command(err: EngineError) -> EngineError {
    match err {
        EngineError::CommandFailed { stderr, .. } => EngineError::CommandFailed {
            command: "exec <SQL ausgeblendet>".into(),
            stderr,
        },
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_invalid_input<T: std::fmt::Debug>(r: Result<T, EngineError>) -> bool {
        matches!(r, Err(EngineError::InvalidInput(_)))
    }

    // ---- validate_ident ------------------------------------------------------

    #[test]
    fn ident_accepts_valid_names() {
        let max = "a".repeat(MAX_IDENT_LEN);
        for name in ["a", "_x", "_", "shop_db1", "A_Z_09", "Shop", max.as_str()] {
            assert!(validate_ident(name).is_ok(), "sollte gültig sein: {name:?}");
        }
    }

    #[test]
    fn ident_accepts_exactly_63_chars() {
        assert_eq!(MAX_IDENT_LEN, 63);
        let name = format!("a{}", "1".repeat(62));
        assert_eq!(name.len(), 63);
        assert!(validate_ident(&name).is_ok());
    }

    #[test]
    fn ident_rejects_empty() {
        assert!(is_invalid_input(validate_ident("")));
    }

    #[test]
    fn ident_rejects_64_chars() {
        let name = "a".repeat(64);
        assert!(is_invalid_input(validate_ident(&name)));
    }

    #[test]
    fn ident_rejects_leading_digit() {
        for name in ["1abc", "0", "9_x"] {
            assert!(is_invalid_input(validate_ident(name)), "{name:?}");
        }
    }

    #[test]
    fn ident_rejects_special_characters() {
        let cases = [
            "a-b",
            "a b",
            "a'b",
            "a`b",
            "a\"b",
            "a;b",
            "a.b",
            "a/b",
            "a\\b",
            "a%b",
            "a@b",
            "a$b",
            "a(b",
            "a)b",
            "a,b",
            "a=b",
            "a*b",
            "a\nb",
            "a\0b",
            "a\tb",
            " a",
            "a ",
            "../x",
            "x`; DROP DATABASE mysql; --",
            "x\"; DROP DATABASE postgres; --",
            "x'@'%'; DROP USER root; --",
        ];
        for name in cases {
            assert!(is_invalid_input(validate_ident(name)), "{name:?}");
        }
    }

    #[test]
    fn ident_rejects_umlauts_and_non_ascii() {
        for name in ["ä", "shop_ä", "straße", "Ä_db", "é"] {
            assert!(is_invalid_input(validate_ident(name)), "{name:?}");
        }
    }

    #[test]
    fn ident_rejects_unicode_lookalikes() {
        let cases = [
            "\u{0430}dmin",       // kyrillisches a
            "r\u{043E}\u{043E}t", // kyrillisches o
            "\u{FF41}",           // Vollbreite a
            "\u{FF21}B",          // Vollbreite A
            "a\u{FF3F}b",         // Vollbreite Unterstrich
            "a\u{02BC}b",         // Modifier-Apostroph
            "a\u{2019}b",         // typografisches Apostroph
            "a\u{FF07}b",         // Vollbreite Apostroph
            "a\u{FF02}b",         // Vollbreite Anführungszeichen
            "a\u{FF1B}b",         // Vollbreite Semikolon
            "a\u{037E}b",         // griechisches Fragezeichen (sieht aus wie ;)
            "a\u{200B}b",         // Zero-Width-Space
            "a\u{00A0}b",         // geschütztes Leerzeichen
            "x\u{0661}",          // arabisch-indische Ziffer 1
            "\u{0661}x",          // ... am Anfang
        ];
        for name in cases {
            assert!(is_invalid_input(validate_ident(name)), "{name:?}");
        }
    }

    #[test]
    fn ident_length_counts_bytes_for_non_ascii() {
        // 32 × 'ä' = 64 Bytes: muss abgelehnt werden (egal ob wegen Länge oder Zeichen).
        let name = "ä".repeat(32);
        assert!(is_invalid_input(validate_ident(&name)));
    }

    // ---- validate_password ---------------------------------------------------

    #[test]
    fn password_rejects_empty() {
        assert!(is_invalid_input(validate_password("")));
    }

    #[test]
    fn password_rejects_control_characters() {
        let cases = [
            "a\nb", "a\rb", "a\0b", "a\tb", "a\u{7F}b", "\n", "\0", "pw\n", "a\u{1B}b",
            "a\u{85}b", // NEL (C1-Steuerzeichen)
            "a\u{9F}b",
        ];
        for pw in cases {
            assert!(is_invalid_input(validate_password(pw)), "{pw:?}");
        }
    }

    #[test]
    fn password_allows_special_characters() {
        let cases = [
            "'",
            "\"",
            "\\",
            "`",
            "$",
            ";",
            "'\"\\`$;",
            "p@ss w0rd!",
            "$(rm -rf /)",
            "`id`",
            "x'; DROP USER root; --",
            "x\\'; DROP USER root; --",
            "Pässwörd€",
            "%_*?&|<>",
        ];
        for pw in cases {
            assert!(validate_password(pw).is_ok(), "{pw:?}");
        }
    }

    // ---- escape_sql_literal --------------------------------------------------

    #[test]
    fn escape_doubles_single_quote() {
        assert_eq!(escape_sql_literal("'"), "''");
        assert_eq!(escape_sql_literal("a'b"), "a''b");
    }

    #[test]
    fn escape_doubles_backslash() {
        assert_eq!(escape_sql_literal("\\"), "\\\\");
        assert_eq!(escape_sql_literal("a\\b"), "a\\\\b");
    }

    #[test]
    fn escape_backslash_quote_combination() {
        // \' → \\''
        assert_eq!(escape_sql_literal("\\'"), "\\\\''");
    }

    #[test]
    fn escape_leaves_other_chars_untouched() {
        assert_eq!(escape_sql_literal("abc\"`$;%_"), "abc\"`$;%_");
        assert_eq!(escape_sql_literal(""), "");
    }

    /// Ergebnis eines simulierten Parsens eines SQL-Literals `'...'`.
    struct Parsed {
        /// Dekodierter Wert.
        value: String,
        /// Byte-Position direkt hinter dem schließenden Quote.
        end: usize,
    }

    /// Parst ein SQL-Literal, das bei `sql[0] == '\''` beginnt.
    ///
    /// `backslash_escapes = true`: MariaDB-Standard bzw. PostgreSQL `E'...'`.
    /// `backslash_escapes = false`: Standard-SQL (`NO_BACKSLASH_ESCAPES`).
    fn parse_literal(sql: &str, backslash_escapes: bool) -> Option<Parsed> {
        let mut chars = sql.char_indices().peekable();
        if chars.next()?.1 != '\'' {
            return None;
        }
        let mut value = String::new();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' if backslash_escapes => value.push(chars.next()?.1),
                '\'' => {
                    if matches!(chars.peek(), Some((_, '\''))) {
                        chars.next();
                        value.push('\'');
                    } else {
                        return Some(Parsed { value, end: i + 1 });
                    }
                }
                other => value.push(other),
            }
        }
        None // Literal nicht geschlossen
    }

    const PAYLOADS: [&str; 14] = [
        "x'; DROP USER root; --",
        "x\\'; DROP USER root; --",
        "x\\\\'; DROP USER root; --",
        "x\\",
        "x\\\\",
        "\\",
        "'",
        "''",
        "\\'",
        "'\\",
        "a'b\\c'd\\'e",
        "'; GRANT ALL ON *.* TO 'evil'@'%'; --",
        "pw' OR '1'='1",
        "normal",
    ];

    #[test]
    fn escaped_literal_does_not_break_out_with_backslash_escapes() {
        for payload in PAYLOADS {
            let escaped = escape_sql_literal(payload);
            let sql = format!("'{escaped}'; REST");
            let parsed = parse_literal(&sql, true)
                .unwrap_or_else(|| panic!("Literal nicht geschlossen: {payload:?}"));
            assert_eq!(
                &sql[parsed.end..],
                "; REST",
                "Ausbruch aus dem Literal: {payload:?}"
            );
            assert_eq!(parsed.value, payload, "Wert verfälscht: {payload:?}");
        }
    }

    #[test]
    fn escaped_literal_does_not_break_out_without_backslash_escapes() {
        // Auch bei NO_BACKSLASH_ESCAPES darf kein Ausbruch möglich sein
        // (der Wert wäre dann zwar anders, aber das Literal bleibt geschlossen).
        for payload in PAYLOADS {
            let escaped = escape_sql_literal(payload);
            let sql = format!("'{escaped}'; REST");
            let parsed = parse_literal(&sql, false)
                .unwrap_or_else(|| panic!("Literal nicht geschlossen: {payload:?}"));
            assert_eq!(
                &sql[parsed.end..],
                "; REST",
                "Ausbruch aus dem Literal: {payload:?}"
            );
        }
    }

    #[test]
    fn escaped_literal_has_only_paired_quotes() {
        // Unabhängig von Backslashes: jede Folge von ' im Ergebnis hat gerade Länge.
        for payload in PAYLOADS {
            let escaped = escape_sql_literal(payload);
            let mut run = 0;
            for c in escaped.chars().chain(std::iter::once('\0')) {
                if c == '\'' {
                    run += 1;
                } else {
                    assert_eq!(run % 2, 0, "ungepaartes ' in {escaped:?} (aus {payload:?})");
                    run = 0;
                }
            }
        }
    }

    #[test]
    fn escaped_literal_has_no_dangling_backslash() {
        // Jede Folge von \ im Ergebnis hat gerade Länge – sonst könnte ein
        // Backslash das schließende ' maskieren.
        for payload in PAYLOADS {
            let escaped = escape_sql_literal(payload);
            let mut run = 0;
            for c in escaped.chars().chain(std::iter::once('\0')) {
                if c == '\\' {
                    run += 1;
                } else {
                    assert_eq!(
                        run % 2,
                        0,
                        "ungepaarter \\ in {escaped:?} (aus {payload:?})"
                    );
                    run = 0;
                }
            }
        }
    }

    // ---- hide_command / DbKind -----------------------------------------------

    #[test]
    fn hide_command_removes_sql_but_keeps_stderr() {
        let err = EngineError::CommandFailed {
            command: "podman exec x mariadb -e CREATE USER 'u' IDENTIFIED BY 'geheim'".into(),
            stderr: "ERROR 1396".into(),
        };
        match hide_command(err) {
            EngineError::CommandFailed { command, stderr } => {
                assert!(!command.contains("geheim"));
                assert_eq!(stderr, "ERROR 1396");
            }
            other => panic!("unerwartet: {other:?}"),
        }
    }

    #[test]
    fn hide_command_passes_other_errors_through() {
        assert!(matches!(
            hide_command(EngineError::Io("x".into())),
            EngineError::Io(_)
        ));
    }

    #[test]
    fn db_kind_from_id() {
        assert_eq!(DbKind::from_id("mariadb"), Some(DbKind::MariaDB));
        assert_eq!(DbKind::from_id("postgres"), Some(DbKind::Postgres));
        assert_eq!(DbKind::from_id("mysql"), None);
        assert_eq!(DbKind::from_id(""), None);
    }

    // ---- DatabaseManager mit Fake-Engine -------------------------------------

    use crate::engine::{ContainerSpec, ContainerStatus};
    use crate::system::inspector::ContainerEngineKind;
    use std::sync::Mutex;

    /// Zeichnet alle `exec`-Aufrufe auf; schlägt optional mit `CommandFailed` fehl.
    struct FakeEngine {
        calls: Mutex<Vec<(String, Vec<String>)>>,
        fail: bool,
    }

    impl FakeEngine {
        fn new(fail: bool) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                fail,
            }
        }

        fn calls(&self) -> Vec<(String, Vec<String>)> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl ContainerEngine for FakeEngine {
        fn kind(&self) -> ContainerEngineKind {
            ContainerEngineKind::Podman
        }
        async fn ensure_network(&self) -> EngineResult<()> {
            unimplemented!()
        }
        async fn run_container(&self, _spec: &ContainerSpec) -> EngineResult<String> {
            unimplemented!()
        }
        async fn start_container(&self, _name: &str) -> EngineResult<()> {
            unimplemented!()
        }
        async fn stop_container(&self, _name: &str) -> EngineResult<()> {
            unimplemented!()
        }
        async fn restart_container(&self, _name: &str) -> EngineResult<()> {
            unimplemented!()
        }
        async fn remove_container(&self, _name: &str, _force: bool) -> EngineResult<()> {
            unimplemented!()
        }
        async fn container_status(&self, _name: &str) -> EngineResult<ContainerStatus> {
            unimplemented!()
        }
        async fn container_is_managed(&self, _name: &str) -> EngineResult<bool> {
            unimplemented!()
        }
        async fn image_exists(&self, _image: &str) -> EngineResult<bool> {
            unimplemented!()
        }
        async fn pull_image(&self, _image: &str) -> EngineResult<()> {
            unimplemented!()
        }
        async fn exec(&self, name: &str, cmd: &[&str]) -> EngineResult<String> {
            let cmd: Vec<String> = cmd.iter().map(|s| s.to_string()).collect();
            self.calls
                .lock()
                .unwrap()
                .push((name.to_string(), cmd.clone()));
            if self.fail {
                Err(EngineError::CommandFailed {
                    command: format!("podman exec {name} {}", cmd.join(" ")),
                    stderr: "boom".into(),
                })
            } else {
                Ok(String::new())
            }
        }
    }

    const EVIL_PW: &str = "x'; DROP USER root; -- $(id) `id`";

    #[tokio::test]
    async fn postgres_create_user_uses_no_shell() {
        let engine = FakeEngine::new(false);
        DatabaseManager::new(&engine)
            .create_user(DbKind::Postgres, "shop", "shop_user", EVIL_PW)
            .await
            .unwrap();

        let calls = engine.calls();
        assert_eq!(calls.len(), 1);
        let (container, argv) = &calls[0];
        assert_eq!(container, POSTGRES_CONTAINER);
        assert_eq!(
            argv[..7],
            [
                "env",
                "PGPASSWORD=postgres",
                "psql",
                "-U",
                "postgres",
                "-tA",
                "-c"
            ]
        );
        assert_eq!(argv.len(), 8, "SQL muss genau ein argv-Element sein");
        assert!(!argv
            .iter()
            .any(|a| a == "sh" || a == "bash" || a == "/bin/sh"));
        let expected_pw = format!("E'{}'", escape_sql_literal(EVIL_PW));
        assert!(argv[7].contains(&expected_pw), "{}", argv[7]);
    }

    #[tokio::test]
    async fn mariadb_create_user_passes_sql_as_single_arg() {
        let engine = FakeEngine::new(false);
        DatabaseManager::new(&engine)
            .create_user(DbKind::MariaDB, "shop", "shop_user", EVIL_PW)
            .await
            .unwrap();

        let calls = engine.calls();
        assert_eq!(calls.len(), 1);
        let (container, argv) = &calls[0];
        assert_eq!(container, MARIADB_CONTAINER);
        assert_eq!(argv[0], "mariadb");
        assert_eq!(argv.len(), 6, "SQL muss genau ein argv-Element sein");
        assert_eq!(argv[4], "-e");
        let expected_pw = format!("IDENTIFIED BY '{}'", escape_sql_literal(EVIL_PW));
        assert!(argv[5].contains(&expected_pw), "{}", argv[5]);
    }

    #[tokio::test]
    async fn create_user_error_hides_password() {
        for kind in [DbKind::MariaDB, DbKind::Postgres] {
            let engine = FakeEngine::new(true);
            let err = DatabaseManager::new(&engine)
                .create_user(kind, "shop", "shop_user", "SuperGeheim123")
                .await
                .unwrap_err();
            let msg = err.to_string();
            assert!(!msg.contains("SuperGeheim123"), "{kind:?}: {msg}");
            assert!(msg.contains("boom"), "{kind:?}: stderr fehlt: {msg}");
        }
    }

    #[tokio::test]
    async fn invalid_input_never_reaches_engine() {
        let engine = FakeEngine::new(false);
        let db = DatabaseManager::new(&engine);
        for kind in [DbKind::MariaDB, DbKind::Postgres] {
            assert!(is_invalid_input(
                db.create_user(kind, "shop", "u\"; DROP", "pw").await
            ));
            assert!(is_invalid_input(
                db.create_user(kind, "shop`", "u", "pw").await
            ));
            assert!(is_invalid_input(
                db.create_user(kind, "shop", "u", "pw\n").await
            ));
            assert!(is_invalid_input(
                db.create_user(kind, "shop", "u", "").await
            ));
            assert!(is_invalid_input(
                db.create_database(kind, "x\"; DROP DATABASE y; --").await
            ));
            assert!(is_invalid_input(db.drop_database(kind, "a`b").await));
        }
        assert!(engine.calls().is_empty());
    }
}
