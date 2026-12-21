//! # Port-Verwaltung
//!
//! Dienste und Web-Proxy werden auf festen Standard-Ports veröffentlicht
//! (siehe [`crate::services::catalog`] und [`crate::web::catalog`]). Ist ein
//! Port schon von einem anderen Programm belegt, kann der Nutzer ihn ändern.
//! Diese Overrides liegen in der SQLite-Tabelle `port_overrides`; ohne
//! Eintrag gilt der Katalog-Standard.
//!
//! [`EffectivePorts`] ist die **einzige** Quelle für den tatsächlich genutzten
//! Port – sowohl für das Port-Mapping als auch für die Anzeige.
//!
//! Gebunden wird weiterhin ausschließlich an [`PUBLISH_HOST`] (127.0.0.1).

use std::net::TcpListener;

use rusqlite::{params, Connection};

use crate::engine::{EngineError, EngineResult, PUBLISH_HOST};
use crate::services::catalog::ServiceKind;
use crate::web::catalog::{ProxyPorts, PROXY_HTTPS_PORT, PROXY_HTTP_PORT};

/// Kleinster erlaubter Port. Rootless-Podman kann Ports < 1024 nicht binden.
pub const MIN_PORT: u16 = 1024;

/// Alles, was Taurigon auf einem Host-Port veröffentlicht.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortTarget {
    /// Ein Datendienst (MariaDB, PostgreSQL, Redis).
    Service(ServiceKind),
    /// Der Nginx-Reverse-Proxy (HTTP).
    Proxy,
    /// Der Nginx-Reverse-Proxy (HTTPS, Container-Port 443).
    ProxyHttps,
}

impl PortTarget {
    /// Alle Port-Ziele (Reihenfolge = Index in [`EffectivePorts`]).
    pub const ALL: [PortTarget; 5] = [
        PortTarget::Service(ServiceKind::MariaDB),
        PortTarget::Service(ServiceKind::Postgres),
        PortTarget::Service(ServiceKind::Redis),
        PortTarget::Proxy,
        PortTarget::ProxyHttps,
    ];

    /// Schlüssel in der Tabelle `port_overrides`.
    pub fn key(&self) -> &'static str {
        match self {
            PortTarget::Service(kind) => kind.id(),
            PortTarget::Proxy => "proxy",
            PortTarget::ProxyHttps => "proxy_https",
        }
    }

    /// Anzeigename für Fehlermeldungen.
    pub fn display_name(&self) -> &'static str {
        match self {
            PortTarget::Service(kind) => kind.display_name(),
            PortTarget::Proxy => "Nginx-Proxy",
            PortTarget::ProxyHttps => "Nginx-Proxy (HTTPS)",
        }
    }

    /// Standard-Port laut Katalog.
    pub fn default_port(&self) -> u16 {
        match self {
            PortTarget::Service(kind) => kind.default_host_port(),
            PortTarget::Proxy => PROXY_HTTP_PORT,
            PortTarget::ProxyHttps => PROXY_HTTPS_PORT,
        }
    }

    /// Position in [`PortTarget::ALL`].
    fn index(&self) -> usize {
        match self {
            PortTarget::Service(ServiceKind::MariaDB) => 0,
            PortTarget::Service(ServiceKind::Postgres) => 1,
            PortTarget::Service(ServiceKind::Redis) => 2,
            PortTarget::Proxy => 3,
            PortTarget::ProxyHttps => 4,
        }
    }

    /// Findet das Port-Ziel zu einem Tabellen-Schlüssel.
    fn from_key(key: &str) -> Option<Self> {
        PortTarget::ALL.into_iter().find(|t| t.key() == key)
    }
}

/// Die effektiven Host-Ports aller Port-Ziele (Override oder Standard).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectivePorts {
    /// Ports in der Reihenfolge von [`PortTarget::ALL`].
    ports: [u16; 5],
}

impl EffectivePorts {
    /// Nur Katalog-Standards, ohne Overrides.
    pub fn defaults() -> Self {
        Self {
            ports: PortTarget::ALL.map(|t| t.default_port()),
        }
    }

    /// Lädt die effektiven Ports (Standards + gespeicherte Overrides).
    ///
    /// Unbekannte Schlüssel, ungültige gespeicherte Ports und Zeilen mit
    /// falschem Typ (z. B. `port = 'abc'`) werden einzeln übersprungen (es
    /// gilt dann der Standard) – eine kaputte Zeile darf nie alle
    /// Dienst-Commands lahmlegen.
    ///
    /// # Errors
    /// Fehlerstring, wenn die Tabelle nicht gelesen werden kann.
    pub fn load(conn: &Connection) -> Result<Self, String> {
        let mut result = Self::defaults();

        let mut stmt = conn
            .prepare("SELECT key, port FROM port_overrides")
            .map_err(|e| format!("Ports konnten nicht geladen werden: {e}"))?;
        // Typen tolerant lesen: falscher Typ → None statt Fehler.
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get_ref(0)?.as_str().ok().map(str::to_owned),
                    r.get_ref(1)?.as_i64().ok(),
                ))
            })
            .map_err(|e| format!("Ports konnten nicht geladen werden: {e}"))?;

        for row in rows {
            let (key, port) = match row {
                Ok((Some(key), Some(port))) => (key, port),
                Ok((key, _)) => {
                    log::warn!(
                        "Port-Override mit ungültigem Typ wird ignoriert (Schlüssel: {key:?})"
                    );
                    continue;
                }
                Err(e) => {
                    log::warn!("Port-Override konnte nicht gelesen werden und wird ignoriert: {e}");
                    continue;
                }
            };
            let Some(target) = PortTarget::from_key(&key) else {
                log::warn!("Unbekannter Port-Override '{key}' wird ignoriert");
                continue;
            };
            match u16::try_from(port) {
                Ok(p) if p >= MIN_PORT => result.ports[target.index()] = p,
                _ => log::warn!("Ungültiger Port {port} für '{key}' wird ignoriert"),
            }
        }

        Ok(result)
    }

    /// Effektiver Port eines Port-Ziels.
    pub fn get(&self, target: PortTarget) -> u16 {
        self.ports[target.index()]
    }

    /// Effektiver Port eines Dienstes.
    pub fn service(&self, kind: ServiceKind) -> u16 {
        self.get(PortTarget::Service(kind))
    }

    /// Effektiver Port des Proxys.
    pub fn proxy(&self) -> u16 {
        self.get(PortTarget::Proxy)
    }

    /// Effektiver HTTPS-Port des Proxys.
    pub fn proxy_https(&self) -> u16 {
        self.get(PortTarget::ProxyHttps)
    }

    /// Beide effektiven Proxy-Ports (HTTP + HTTPS).
    pub fn proxy_ports(&self) -> ProxyPorts {
        ProxyPorts {
            http: self.proxy(),
            https: self.proxy_https(),
        }
    }

    /// Prüft vor einem Start, dass keines der `targets` seinen effektiven
    /// Port mit einem anderen Port-Ziel teilt.
    ///
    /// Das kann nach einem Update passieren: Ein alter Override (z. B. 8443
    /// für den Proxy oder einen Dienst) kollidiert mit einem neuen Standard
    /// (HTTPS-Port 8443). Taurigon belegt dann nichts still um, sondern
    /// meldet die Kollision.
    ///
    /// # Arguments
    /// * `targets` - Die Ziele, die gestartet werden sollen.
    ///
    /// # Errors
    /// Deutsche Meldung mit beiden Beteiligten und einem Lösungshinweis.
    pub fn ensure_no_conflict(&self, targets: &[PortTarget]) -> Result<(), String> {
        for target in targets {
            let port = self.get(*target);
            let Some(other) = PortTarget::ALL
                .into_iter()
                .find(|t| t != target && self.get(*t) == port)
            else {
                continue;
            };
            let hint = if *target == PortTarget::ProxyHttps || other == PortTarget::ProxyHttps {
                "Bitte auf der Dienste-Seite den HTTPS-Port des Nginx-Proxys ändern.".to_string()
            } else {
                format!(
                    "Bitte auf der Dienste-Seite den Port von {} oder {} ändern.",
                    target.display_name(),
                    other.display_name()
                )
            };
            return Err(format!(
                "Port {port} ist doppelt vergeben: {} und {} nutzen denselben Port. {hint}",
                target.display_name(),
                other.display_name()
            ));
        }
        Ok(())
    }

    /// Kopie mit geändertem Port für ein Ziel.
    pub fn with(mut self, target: PortTarget, port: u16) -> Self {
        self.ports[target.index()] = port;
        self
    }
}

/// Speichert einen Port-Override (überschreibt einen vorhandenen).
///
/// # Errors
/// Fehlerstring, wenn nicht geschrieben werden konnte.
pub fn save_override(conn: &Connection, target: PortTarget, port: u16) -> Result<(), String> {
    conn.execute(
        "INSERT INTO port_overrides (key, port) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET port = excluded.port",
        params![target.key(), port],
    )
    .map(|_| ())
    .map_err(|e| format!("Port konnte nicht gespeichert werden: {e}"))
}

/// Prüft einen gewünschten Port für ein Port-Ziel.
///
/// Regeln:
/// 1. Bereich 1024–65535.
/// 2. Keine Kollision mit dem effektiven Port eines anderen Taurigon-Ziels.
/// 3. Muss auf 127.0.0.1 frei sein – außer es ist der aktuelle Port
///    desselben Ziels (den belegt ggf. der eigene Container).
///
/// # Arguments
/// * `target`    - Wessen Port geändert werden soll.
/// * `requested` - Gewünschter Port (roh vom Frontend).
/// * `current`   - Aktuell effektive Ports.
/// * `is_free`   - Prüft, ob ein Port frei ist (in Tests austauschbar).
///
/// # Returns
/// Den geprüften Port.
///
/// # Errors
/// Verständliche deutsche Fehlermeldung.
pub fn validate_port(
    target: PortTarget,
    requested: i64,
    current: &EffectivePorts,
    is_free: impl Fn(u16) -> bool,
) -> Result<u16, String> {
    let port = u16::try_from(requested)
        .ok()
        .filter(|p| *p >= MIN_PORT)
        .ok_or_else(|| {
            format!(
                "Port {requested} ist nicht möglich. Bitte einen Port zwischen {MIN_PORT} und 65535 wählen."
            )
        })?;

    if let Some(other) = PortTarget::ALL
        .into_iter()
        .find(|t| *t != target && current.get(*t) == port)
    {
        return Err(format!(
            "Port {port} wird bereits von {} genutzt. Bitte einen anderen Port wählen.",
            other.display_name()
        ));
    }

    if port != current.get(target) && !is_free(port) {
        return Err(format!(
            "Port {port} ist bereits belegt (anderes Programm). Bitte einen anderen Port wählen."
        ));
    }

    Ok(port)
}

/// Prüft, ob ein Port auf [`PUBLISH_HOST`] frei ist (kurzer Bind-Versuch).
pub fn is_port_free(port: u16) -> bool {
    TcpListener::bind((PUBLISH_HOST, port)).is_ok()
}

/// Stellt vor dem Start eines Containers sicher, dass sein Port frei ist.
///
/// Ersetzt die kryptische Meldung der Engine durch einen klaren Hinweis.
///
/// # Arguments
/// * `name` - Anzeigename des Dienstes (für die Meldung).
/// * `port` - Benötigter Host-Port.
///
/// # Errors
/// [`EngineError::PortInUse`] mit verständlicher Meldung.
pub fn ensure_free(name: &str, port: u16) -> EngineResult<()> {
    if is_port_free(port) {
        return Ok(());
    }
    Err(EngineError::PortInUse(format!(
        "Port {port} ist bereits belegt (anderes Programm), {name} kann daher nicht starten. \
         Bitte auf der Dienste-Seite den Port von {name} ändern."
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate(&conn).unwrap();
        conn
    }

    const MARIADB: PortTarget = PortTarget::Service(ServiceKind::MariaDB);
    const POSTGRES: PortTarget = PortTarget::Service(ServiceKind::Postgres);

    #[test]
    fn keys_are_unique_and_match_service_ids() {
        let keys: Vec<_> = PortTarget::ALL.iter().map(|t| t.key()).collect();
        assert_eq!(
            keys,
            ["mariadb", "postgres", "redis", "proxy", "proxy_https"]
        );
        for (i, t) in PortTarget::ALL.iter().enumerate() {
            assert_eq!(t.index(), i);
            assert_eq!(PortTarget::from_key(t.key()), Some(*t));
        }
        assert_eq!(PortTarget::from_key("nope"), None);
    }

    #[test]
    fn defaults_come_from_catalogs() {
        let ports = EffectivePorts::defaults();
        assert_eq!(ports.service(ServiceKind::MariaDB), 8306);
        assert_eq!(ports.service(ServiceKind::Postgres), 8432);
        assert_eq!(ports.service(ServiceKind::Redis), 8379);
        assert_eq!(ports.proxy(), PROXY_HTTP_PORT);
        assert_eq!(ports.proxy_https(), PROXY_HTTPS_PORT);
        assert_eq!(
            ports.proxy_ports(),
            ProxyPorts {
                http: 8080,
                https: 8443
            }
        );
    }

    #[test]
    fn proxy_https_override_is_loaded() {
        let conn = db();
        save_override(&conn, PortTarget::ProxyHttps, 9443).unwrap();
        let ports = EffectivePorts::load(&conn).unwrap();
        assert_eq!(ports.proxy_https(), 9443);
        assert_eq!(ports.proxy(), PROXY_HTTP_PORT);
        assert_eq!(
            PortTarget::from_key("proxy_https"),
            Some(PortTarget::ProxyHttps)
        );
    }

    #[test]
    fn duplicate_effective_ports_after_update_are_reported() {
        // Alter Override: Proxy (HTTP) auf 8443 – kollidiert mit dem neuen
        // HTTPS-Standard.
        let conn = db();
        save_override(&conn, PortTarget::Proxy, 8443).unwrap();
        let ports = EffectivePorts::load(&conn).unwrap();
        // Keine stille Umbelegung.
        assert_eq!(ports.proxy(), 8443);
        assert_eq!(ports.proxy_https(), 8443);
        let err = ports
            .ensure_no_conflict(&[PortTarget::Proxy, PortTarget::ProxyHttps])
            .unwrap_err();
        assert!(err.contains("Port 8443 ist doppelt vergeben"), "{err}");
        assert!(err.contains("Nginx-Proxy und Nginx-Proxy (HTTPS)"), "{err}");
        assert!(err.contains("HTTPS-Port des Nginx-Proxys ändern"), "{err}");

        // Dienst mit altem Override auf 8443.
        let ports = EffectivePorts::defaults().with(MARIADB, 8443);
        let err = ports.ensure_no_conflict(&[MARIADB]).unwrap_err();
        assert!(
            err.contains("MariaDB") && err.contains("Nginx-Proxy (HTTPS)"),
            "{err}"
        );
        assert!(err.contains("HTTPS-Port"), "{err}");
        // Unbeteiligte Ziele starten weiter.
        assert!(ports
            .ensure_no_conflict(&[POSTGRES, PortTarget::Proxy])
            .is_ok());
        assert!(EffectivePorts::defaults()
            .ensure_no_conflict(&PortTarget::ALL)
            .is_ok());
    }

    #[test]
    fn validate_proxy_https_port() {
        let ports = EffectivePorts::defaults();
        let https = PortTarget::ProxyHttps;
        // Kollision mit dem HTTP-Port des Proxys und mit Diensten.
        let err = validate_port(https, 8080, &ports, |_| true).unwrap_err();
        assert!(err.contains("Nginx-Proxy"), "{err}");
        let err = validate_port(https, 8306, &ports, |_| true).unwrap_err();
        assert!(err.contains("MariaDB"), "{err}");
        // Umgekehrt: HTTP-Port bzw. Dienst-Port darf nicht den HTTPS-Port nehmen.
        let err = validate_port(PortTarget::Proxy, 8443, &ports, |_| true).unwrap_err();
        assert!(err.contains("Nginx-Proxy (HTTPS)"), "{err}");
        let err = validate_port(MARIADB, 8443, &ports, |_| true).unwrap_err();
        assert!(err.contains("Nginx-Proxy (HTTPS)"), "{err}");
        // Bereich, belegt, eigener Port.
        assert!(validate_port(https, 443, &ports, |_| true).is_err());
        assert!(validate_port(https, 9443, &ports, |_| false).is_err());
        assert_eq!(validate_port(https, 9443, &ports, |_| true), Ok(9443));
        assert_eq!(validate_port(https, 8443, &ports, |_| false), Ok(8443));
    }

    #[test]
    fn load_without_overrides_returns_defaults() {
        assert_eq!(
            EffectivePorts::load(&db()).unwrap(),
            EffectivePorts::defaults()
        );
    }

    #[test]
    fn saved_override_is_effective_and_can_be_replaced() {
        let conn = db();
        save_override(&conn, MARIADB, 9306).unwrap();
        save_override(&conn, PortTarget::Proxy, 9080).unwrap();
        let ports = EffectivePorts::load(&conn).unwrap();
        assert_eq!(ports.service(ServiceKind::MariaDB), 9306);
        assert_eq!(ports.proxy(), 9080);
        assert_eq!(ports.service(ServiceKind::Postgres), 8432);

        save_override(&conn, MARIADB, 9307).unwrap();
        let ports = EffectivePorts::load(&conn).unwrap();
        assert_eq!(ports.service(ServiceKind::MariaDB), 9307);
    }

    #[test]
    fn invalid_or_unknown_rows_fall_back_to_defaults() {
        let conn = db();
        conn.execute_batch(
            "INSERT INTO port_overrides (key, port) VALUES
                ('mariadb', 80), ('postgres', 70000), ('redis', -1), ('foo', 9000);",
        )
        .unwrap();
        assert_eq!(
            EffectivePorts::load(&conn).unwrap(),
            EffectivePorts::defaults()
        );
    }

    #[test]
    fn rows_with_wrong_types_are_skipped_individually() {
        // SQLite-Typaffinität: '9306' (Text) bzw. 9306.0 würden in der
        // INTEGER-Spalte zu Ganzzahlen – daher wirklich unpassende Werte.
        let conn = db();
        conn.execute_batch(
            "INSERT INTO port_overrides (key, port) VALUES
                ('mariadb', 'abc'), ('postgres', 9432.5), (X'7265646973', 9379),
                (42, 9000), ('proxy', 9080);",
        )
        .unwrap();
        let ports = EffectivePorts::load(&conn).unwrap();
        // Kaputte Zeilen → Standard, die gültige Zeile wirkt trotzdem.
        assert_eq!(
            ports,
            EffectivePorts::defaults().with(PortTarget::Proxy, 9080)
        );
    }

    #[test]
    fn migration_is_idempotent() {
        let conn = db();
        crate::db::migrate(&conn).unwrap();
        save_override(&conn, MARIADB, 9306).unwrap();
        crate::db::migrate(&conn).unwrap();
        assert_eq!(
            EffectivePorts::load(&conn)
                .unwrap()
                .service(ServiceKind::MariaDB),
            9306
        );
    }

    #[test]
    fn validate_rejects_out_of_range() {
        let ports = EffectivePorts::defaults();
        for p in [-1, 0, 80, 1023, 65536, 100_000] {
            let err = validate_port(MARIADB, p, &ports, |_| true).unwrap_err();
            assert!(err.contains("zwischen 1024 und 65535"), "{p}: {err}");
        }
        assert_eq!(validate_port(MARIADB, 1024, &ports, |_| true), Ok(1024));
        assert_eq!(validate_port(MARIADB, 65535, &ports, |_| true), Ok(65535));
    }

    #[test]
    fn validate_rejects_collision_with_other_target() {
        let ports = EffectivePorts::defaults().with(PortTarget::Proxy, 9000);
        let err = validate_port(MARIADB, 8432, &ports, |_| true).unwrap_err();
        assert!(err.contains("PostgreSQL"), "{err}");
        let err = validate_port(POSTGRES, 9000, &ports, |_| true).unwrap_err();
        assert!(err.contains("Nginx-Proxy"), "{err}");
        // Der alte Standard des Proxys ist durch den Override wieder frei.
        assert_eq!(validate_port(POSTGRES, 8080, &ports, |_| true), Ok(8080));
    }

    #[test]
    fn validate_rejects_occupied_port() {
        let ports = EffectivePorts::defaults();
        let err = validate_port(MARIADB, 9306, &ports, |_| false).unwrap_err();
        assert!(err.contains("bereits belegt (anderes Programm)"), "{err}");
        assert_eq!(validate_port(MARIADB, 9306, &ports, |_| true), Ok(9306));
    }

    #[test]
    fn validate_allows_own_current_port_even_if_bound() {
        let ports = EffectivePorts::defaults().with(MARIADB, 9306);
        assert_eq!(validate_port(MARIADB, 9306, &ports, |_| false), Ok(9306));
    }

    #[test]
    fn bound_port_is_detected() {
        let listener = TcpListener::bind((PUBLISH_HOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!is_port_free(port));
        match ensure_free("MariaDB", port) {
            Err(EngineError::PortInUse(msg)) => {
                assert!(
                    msg.contains(&port.to_string()) && msg.contains("MariaDB"),
                    "{msg}"
                );
            }
            other => panic!("unerwartet: {other:?}"),
        }
    }

    #[test]
    fn validate_rejects_extreme_values() {
        let ports = EffectivePorts::defaults();
        for p in [i64::MIN, i64::MAX, i64::from(u16::MAX) + 1] {
            assert!(validate_port(MARIADB, p, &ports, |_| true).is_err(), "{p}");
        }
    }

    #[test]
    fn validate_unchanged_port_is_accepted_for_every_target() {
        // Grundlage für den No-op in cmd_set_*_port: der eigene aktuelle Port
        // gilt nie als Kollision und nie als belegt.
        let ports = EffectivePorts::defaults();
        for t in PortTarget::ALL {
            assert_eq!(
                validate_port(t, i64::from(ports.get(t)), &ports, |_| false),
                Ok(ports.get(t)),
                "{t:?}"
            );
        }
    }

    #[test]
    fn validate_rejects_proxy_port_for_service_and_vice_versa() {
        let ports = EffectivePorts::defaults();
        let err = validate_port(
            PortTarget::Service(ServiceKind::Redis),
            i64::from(PROXY_HTTP_PORT),
            &ports,
            |_| true,
        )
        .unwrap_err();
        assert!(err.contains("Nginx-Proxy"), "{err}");
        let err = validate_port(PortTarget::Proxy, 8306, &ports, |_| true).unwrap_err();
        assert!(err.contains("MariaDB"), "{err}");
    }

    #[test]
    fn collision_check_runs_before_bind_test() {
        // Ein Port eines anderen Taurigon-Dienstes soll als solcher gemeldet
        // werden, nicht als „anderes Programm“.
        let ports = EffectivePorts::defaults();
        let err = validate_port(MARIADB, 8432, &ports, |_| false).unwrap_err();
        assert!(err.contains("PostgreSQL"), "{err}");
        assert!(!err.contains("anderes Programm"), "{err}");
    }

    // ---- ServiceManager mit Fake-Engine (Port-Prüfung, take_down) -----------

    use crate::engine::{ContainerEngine, ContainerSpec, ContainerState, ContainerStatus};
    use crate::services::ServiceManager;
    use crate::system::inspector::ContainerEngineKind;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Fake-Engine mit Zustand pro Container; `fail_remove` simuliert einen
    /// Fehler beim Entfernen, `unmanaged` listet Container ohne
    /// Taurigon-Label.
    #[derive(Default)]
    struct FakeEngine {
        states: Mutex<HashMap<String, ContainerState>>,
        calls: Mutex<Vec<String>>,
        fail_remove: bool,
        unmanaged: Vec<String>,
        /// Host-Ports der per `run_container` erzeugten Container.
        run_ports: Mutex<Vec<u16>>,
    }

    impl FakeEngine {
        fn with(kind: ServiceKind, state: ContainerState) -> Self {
            let e = Self::default();
            e.set(&kind.container_name(), state);
            e
        }
        fn state(&self, name: &str) -> ContainerState {
            *self
                .states
                .lock()
                .unwrap()
                .get(name)
                .unwrap_or(&ContainerState::NotFound)
        }
        fn set(&self, name: &str, state: ContainerState) {
            self.states.lock().unwrap().insert(name.into(), state);
        }
        fn log(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl ContainerEngine for FakeEngine {
        fn kind(&self) -> ContainerEngineKind {
            ContainerEngineKind::Podman
        }
        async fn ensure_network(&self) -> EngineResult<()> {
            Ok(())
        }
        async fn run_container(&self, spec: &ContainerSpec) -> EngineResult<String> {
            self.log(format!("run {}", spec.name));
            self.run_ports
                .lock()
                .unwrap()
                .extend(spec.ports.iter().map(|p| p.host));
            self.set(&spec.name, ContainerState::Running);
            Ok("id".into())
        }
        async fn start_container(&self, name: &str) -> EngineResult<()> {
            self.log(format!("start {name}"));
            self.set(name, ContainerState::Running);
            Ok(())
        }
        async fn stop_container(&self, name: &str) -> EngineResult<()> {
            self.log(format!("stop {name}"));
            self.set(name, ContainerState::Stopped);
            Ok(())
        }
        async fn restart_container(&self, name: &str) -> EngineResult<()> {
            self.log(format!("restart {name}"));
            self.set(name, ContainerState::Running);
            Ok(())
        }
        async fn remove_container(&self, name: &str, _force: bool) -> EngineResult<()> {
            self.log(format!("remove {name}"));
            if self.fail_remove {
                return Err(EngineError::CommandFailed {
                    command: format!("podman rm {name}"),
                    stderr: "boom".into(),
                });
            }
            self.set(name, ContainerState::NotFound);
            Ok(())
        }
        async fn container_status(&self, name: &str) -> EngineResult<ContainerStatus> {
            Ok(ContainerStatus {
                state: self.state(name),
            })
        }
        async fn container_is_managed(&self, name: &str) -> EngineResult<bool> {
            assert_ne!(self.state(name), ContainerState::NotFound, "{name}");
            Ok(!self.unmanaged.iter().any(|n| n == name))
        }
        async fn image_exists(&self, _image: &str) -> EngineResult<bool> {
            Ok(true)
        }
        async fn pull_image(&self, image: &str) -> EngineResult<()> {
            self.log(format!("pull {image}"));
            Ok(())
        }
        async fn exec(&self, _name: &str, _cmd: &[&str]) -> EngineResult<String> {
            Ok(String::new())
        }
    }

    /// Belegt einen freien Port auf 127.0.0.1 (solange der Listener lebt).
    fn occupy() -> (TcpListener, u16) {
        let l = TcpListener::bind((PUBLISH_HOST, 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        (l, port)
    }

    const REDIS: ServiceKind = ServiceKind::Redis;

    #[tokio::test]
    async fn take_down_running_stops_then_removes() {
        let engine = FakeEngine::with(REDIS, ContainerState::Running);
        let m = ServiceManager::new(&engine, EffectivePorts::defaults());
        assert!(m.take_down(REDIS).await.unwrap());
        let name = REDIS.container_name();
        assert_eq!(
            engine.calls(),
            [format!("stop {name}"), format!("remove {name}")]
        );
        assert_eq!(engine.state(&name), ContainerState::NotFound);
    }

    #[tokio::test]
    async fn take_down_stopped_and_missing() {
        let engine = FakeEngine::with(REDIS, ContainerState::Stopped);
        let m = ServiceManager::new(&engine, EffectivePorts::defaults());
        assert!(!m.take_down(REDIS).await.unwrap());
        assert_eq!(
            engine.calls(),
            [format!("remove {}", REDIS.container_name())]
        );
        // Nicht vorhanden → kein Fehler, kein weiterer Aufruf.
        assert!(!m.take_down(REDIS).await.unwrap());
        assert_eq!(engine.calls().len(), 1);
    }

    #[tokio::test]
    async fn take_down_propagates_remove_error() {
        // cmd_set_service_port speichert den Override erst NACH take_down –
        // ein Fehler hier muss also durchgereicht werden, damit kein Override
        // ohne passenden Container-Zustand entsteht.
        let engine = FakeEngine {
            fail_remove: true,
            ..FakeEngine::default()
        };
        engine.set(&REDIS.container_name(), ContainerState::Running);
        let m = ServiceManager::new(&engine, EffectivePorts::defaults());
        assert!(m.take_down(REDIS).await.is_err());
        // Gestoppt, aber noch vorhanden (mit altem Port).
        assert_eq!(
            engine.state(&REDIS.container_name()),
            ContainerState::Stopped
        );
    }

    #[tokio::test]
    async fn start_stopped_service_on_occupied_override_port_fails_clearly() {
        let (_guard, port) = occupy();
        let engine = FakeEngine::with(REDIS, ContainerState::Stopped);
        let ports = EffectivePorts::defaults().with(PortTarget::Service(REDIS), port);
        let err = ServiceManager::new(&engine, ports)
            .start(REDIS)
            .await
            .unwrap_err();
        match err {
            EngineError::PortInUse(msg) => {
                assert!(
                    msg.contains(&port.to_string()) && msg.contains("Redis"),
                    "{msg}"
                )
            }
            other => panic!("unerwartet: {other:?}"),
        }
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn start_missing_service_on_occupied_port_fails_before_pull() {
        let (_guard, port) = occupy();
        let engine = FakeEngine::default();
        let ports = EffectivePorts::defaults().with(PortTarget::Service(REDIS), port);
        let err = ServiceManager::new(&engine, ports)
            .start(REDIS)
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::PortInUse(_)), "{err:?}");
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn running_service_holding_its_own_port_is_not_blocked() {
        let (_guard, port) = occupy();
        let engine = FakeEngine::with(REDIS, ContainerState::Running);
        let ports = EffectivePorts::defaults().with(PortTarget::Service(REDIS), port);
        let m = ServiceManager::new(&engine, ports);
        m.start(REDIS).await.unwrap();
        m.restart(REDIS).await.unwrap();
        assert_eq!(
            engine.calls(),
            [format!("restart {}", REDIS.container_name())]
        );
    }

    #[tokio::test]
    async fn restart_of_stopped_service_checks_port() {
        let (_guard, port) = occupy();
        let engine = FakeEngine::with(REDIS, ContainerState::Stopped);
        let ports = EffectivePorts::defaults().with(PortTarget::Service(REDIS), port);
        let err = ServiceManager::new(&engine, ports)
            .restart(REDIS)
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::PortInUse(_)), "{err:?}");
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn status_reports_effective_port() {
        let engine = FakeEngine::default();
        let ports = EffectivePorts::defaults().with(PortTarget::Service(REDIS), 9379);
        let all = ServiceManager::new(&engine, ports)
            .status_all()
            .await
            .unwrap();
        let redis = all.iter().find(|s| s.id == "redis").unwrap();
        assert_eq!(redis.host_port, 9379);
        assert_eq!(redis.state, "not_found");
        let maria = all.iter().find(|s| s.id == "mariadb").unwrap();
        assert_eq!(maria.host_port, 8306);
    }

    // ---- Fremde Container (ohne Taurigon-Label) -------------------------------

    fn unmanaged(kind: ServiceKind, state: ContainerState) -> FakeEngine {
        let engine = FakeEngine {
            unmanaged: vec![kind.container_name()],
            ..FakeEngine::default()
        };
        engine.set(&kind.container_name(), state);
        engine
    }

    #[tokio::test]
    async fn foreign_container_is_neither_taken_down_nor_removed() {
        let engine = unmanaged(REDIS, ContainerState::Running);
        let m = ServiceManager::new(&engine, EffectivePorts::defaults());
        let name = REDIS.container_name();

        for err in [
            m.take_down(REDIS).await.unwrap_err(),
            m.remove(REDIS).await.unwrap_err(),
            m.remove_with_data(REDIS).await.unwrap_err(),
        ] {
            assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
            let msg = err.to_string();
            assert!(
                msg.contains(&name) && msg.contains("nicht von Taurigon angelegt"),
                "{msg}"
            );
        }
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
        assert_eq!(engine.state(&name), ContainerState::Running);
    }

    // ---- Port-Wechsel inkl. Teilfehler ----------------------------------------

    /// Zwei verschiedene, (sehr wahrscheinlich) freie Ports.
    fn two_free_ports() -> (u16, u16) {
        let (_a, a) = occupy();
        let (_b, b) = occupy();
        (a, b)
    }

    /// ServiceManager mit Test-Datenverzeichnis und Redis auf `port`.
    fn redis_manager(engine: &FakeEngine, port: u16) -> ServiceManager<'_> {
        ServiceManager::new(
            engine,
            EffectivePorts::defaults().with(PortTarget::Service(REDIS), port),
        )
        .with_data_root(std::env::temp_dir().join("taurigon-test-ports"))
    }

    #[tokio::test]
    async fn change_port_recreates_running_service_with_new_port() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine::with(REDIS, ContainerState::Running);
        let saved = Mutex::new(None);
        redis_manager(&engine, old)
            .change_port(REDIS, new, |p| {
                *saved.lock().unwrap() = Some(p);
                Ok(())
            })
            .await
            .unwrap();
        let name = REDIS.container_name();
        assert_eq!(*saved.lock().unwrap(), Some(new));
        assert_eq!(
            engine.calls(),
            [
                format!("stop {name}"),
                format!("remove {name}"),
                format!("run {name}")
            ]
        );
        assert_eq!(*engine.run_ports.lock().unwrap(), [new]);
    }

    #[tokio::test]
    async fn change_port_save_failure_restarts_with_old_port() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine::with(REDIS, ContainerState::Running);
        let err = redis_manager(&engine, old)
            .change_port(REDIS, new, |_| Err("DB gesperrt".into()))
            .await
            .unwrap_err();
        assert!(err.contains("DB gesperrt"), "{err}");
        assert!(
            err.contains(&format!("Der Port bleibt {old}; Redis läuft wieder.")),
            "{err}"
        );
        // Mit dem ALTEN Port neu erzeugt.
        assert_eq!(*engine.run_ports.lock().unwrap(), [old]);
        assert_eq!(
            engine.state(&REDIS.container_name()),
            ContainerState::Running
        );
    }

    #[tokio::test]
    async fn change_port_remove_failure_restarts_without_saving() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine {
            fail_remove: true,
            ..FakeEngine::default()
        };
        engine.set(&REDIS.container_name(), ContainerState::Running);
        let saved = Mutex::new(false);
        let err = redis_manager(&engine, old)
            .change_port(REDIS, new, |_| {
                *saved.lock().unwrap() = true;
                Ok(())
            })
            .await
            .unwrap_err();
        assert!(
            !*saved.lock().unwrap(),
            "Port darf nicht gespeichert werden"
        );
        assert!(err.contains("boom"), "{err}");
        assert!(err.contains("läuft wieder"), "{err}");
        let name = REDIS.container_name();
        // Der gestoppte (alte) Container wurde wieder gestartet.
        assert_eq!(engine.calls().last(), Some(&format!("start {name}")));
        assert_eq!(engine.state(&name), ContainerState::Running);
    }

    #[tokio::test]
    async fn change_port_reports_stopped_when_restart_fails_too() {
        // Alter Port inzwischen von einem anderen Programm belegt → der
        // Wiederanlauf scheitert; die Meldung muss „gestoppt“ sagen.
        let (_guard, old) = occupy();
        let (_, new) = two_free_ports();
        let engine = FakeEngine::with(REDIS, ContainerState::Running);
        let err = redis_manager(&engine, old)
            .change_port(REDIS, new, |_| Err("kaputt".into()))
            .await
            .unwrap_err();
        assert!(err.contains(&format!("Der Port bleibt {old}")), "{err}");
        assert!(err.contains("ist jetzt gestoppt"), "{err}");
        assert_eq!(
            engine.state(&REDIS.container_name()),
            ContainerState::NotFound
        );
    }

    #[tokio::test]
    async fn change_port_of_stopped_service_does_not_start_it() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine::with(REDIS, ContainerState::Stopped);
        let err = redis_manager(&engine, old)
            .change_port(REDIS, new, |_| Err("kaputt".into()))
            .await
            .unwrap_err();
        assert!(err.ends_with(&format!("Der Port bleibt {old}.")), "{err}");
        assert_eq!(
            engine.calls(),
            [format!("remove {}", REDIS.container_name())]
        );

        // Erfolgsfall: nur entfernen, nicht starten.
        let engine = FakeEngine::with(REDIS, ContainerState::Stopped);
        redis_manager(&engine, old)
            .change_port(REDIS, new, |_| Ok(()))
            .await
            .unwrap();
        assert_eq!(
            engine.calls(),
            [format!("remove {}", REDIS.container_name())]
        );
    }

    #[tokio::test]
    async fn change_port_leaves_foreign_container_alone() {
        let (old, new) = two_free_ports();
        let engine = unmanaged(REDIS, ContainerState::Running);
        let saved = Mutex::new(false);
        let err = redis_manager(&engine, old)
            .change_port(REDIS, new, |_| {
                *saved.lock().unwrap() = true;
                Ok(())
            })
            .await
            .unwrap_err();
        assert!(err.contains("nicht von Taurigon angelegt"), "{err}");
        assert!(!*saved.lock().unwrap());
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[test]
    fn with_proxy_https_changes_only_the_https_proxy_port() {
        let ports = EffectivePorts::defaults();
        let new = ports.clone().with(PortTarget::ProxyHttps, 9443);
        assert_eq!(
            new.proxy_ports(),
            ProxyPorts {
                http: PROXY_HTTP_PORT,
                https: 9443
            }
        );
        let new = ports.with(PortTarget::Proxy, 9080);
        assert_eq!(
            new.proxy_ports(),
            ProxyPorts {
                http: 9080,
                https: PROXY_HTTPS_PORT
            }
        );
    }

    #[test]
    fn proxy_https_save_and_invalid_override_roundtrip() {
        let conn = db();
        save_override(&conn, PortTarget::ProxyHttps, 9443).unwrap();
        save_override(&conn, PortTarget::Proxy, 9080).unwrap();
        let ports = EffectivePorts::load(&conn).unwrap();
        assert_eq!(
            ports.proxy_ports(),
            ProxyPorts {
                http: 9080,
                https: 9443
            }
        );
        // Ungültiger gespeicherter HTTPS-Port → Standard.
        conn.execute(
            "UPDATE port_overrides SET port = 443 WHERE key = 'proxy_https'",
            [],
        )
        .unwrap();
        assert_eq!(
            EffectivePorts::load(&conn).unwrap().proxy_https(),
            PROXY_HTTPS_PORT
        );
    }
}
