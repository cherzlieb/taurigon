//! # Web-Layer
//!
//! Der [`WebManager`] verwaltet die Web-Infrastruktur:
//! - Nginx-Reverse-Proxy (Standard-Ports 8080/HTTP und 8443/HTTPS, änderbar)
//! - PHP-FPM-Container pro Version (geteilt)
//! - vHost-Konfigurationen pro Projekt
//!
//! ## Ablauf beim Start
//! 1. vHost-Configs für alle Projekte schreiben
//! 2. Benötigte PHP-FPM-Container sicherstellen
//! 3. Proxy sicherstellen (lädt Configs beim Start)
//! 4. Falls Proxy bereits lief: `nginx -s reload`

pub mod catalog;
pub mod vhost;

use std::collections::HashSet;
use std::path::PathBuf;

use serde::Serialize;

use crate::engine::{
    ensure_managed, ContainerEngine, ContainerSpec, ContainerState, EngineError, EngineResult,
    RestartPolicy,
};
use crate::ports;
use crate::projects::model::Project;
use crate::projects::{normalize_php_version, validate_name, validate_project_type};
use crate::services::state_to_str;
use catalog::{
    is_supported_php_version, php_container_name, php_image, ProxyPorts, WebComponent,
    PHP_CONTAINERFILE, PHP_VERSIONS, PROXY_CERTS_DIR, PROXY_IMAGE, PROXY_NAME,
};

/// Status einer Web-Komponente (Proxy / PHP-FPM) – fürs Frontend.
#[derive(Debug, Serialize)]
pub struct WebComponentInfo {
    /// Kennung (z. B. "proxy", "php83").
    pub id: String,
    /// Anzeigename (z. B. "Nginx-Proxy", "PHP-FPM 8.3").
    pub name: String,
    /// "running" | "stopped" | "not_found" (wie bei den Diensten).
    pub state: String,
    /// Effektiver Host-Port (HTTP) – nur beim Proxy gesetzt.
    pub host_port: Option<u16>,
    /// Effektiver HTTPS-Host-Port – nur beim Proxy gesetzt.
    pub https_port: Option<u16>,
    /// Container-Image der Komponente.
    pub image: String,
    /// Anzahl Projekte, die die Komponente nutzen: beim Proxy alle Projekte,
    /// bei PHP-FPM die PHP-Projekte dieser Version.
    pub project_count: usize,
}

/// Default-Server, der unbekannte Domains sauber ablehnt (statt auf den
/// ersten Projekt-vHost zurückzufallen).
///
/// Für HTTPS (Port 443) bricht `ssl_reject_handshake on` den TLS-Handshake
/// unbekannter Domains ab (nginx ≥ 1.19.4). Dafür braucht dieser Server
/// kein Zertifikat – Nginx startet also auch, wenn noch kein einziges
/// Projekt-Zertifikat existiert.
const DEFAULT_VHOST: &str = r#"server {
    listen 80 default_server;
    server_name _;
    return 404 "Taurigon: Keine Website fuer diese Domain.\n";
    default_type text/plain;
}

server {
    listen 443 ssl default_server;
    server_name _;
    ssl_reject_handshake on;
}
"#;

/// Verwaltet die Web-Infrastruktur über eine Container-Engine.
pub struct WebManager<'a> {
    engine: &'a dyn ContainerEngine,
    /// Host-Verzeichnis mit den Projektdateien.
    projects_root: PathBuf,
    /// Host-Verzeichnis für generierte Nginx-Configs.
    nginx_conf_dir: PathBuf,
    /// Host-Verzeichnis der Projekt-Zertifikate (read-only im Proxy).
    certs_dir: PathBuf,
    /// Host-Verzeichnis der lokalen CA (nie in einen Container gemountet).
    ca_dir: PathBuf,
}

impl<'a> WebManager<'a> {
    /// Erstellt einen WebManager mit Standard-Verzeichnissen.
    pub fn new(engine: &'a dyn ContainerEngine) -> Self {
        Self {
            engine,
            projects_root: default_projects_root(),
            nginx_conf_dir: default_nginx_conf_dir(),
            certs_dir: crate::ssl::default_certs_dir(),
            ca_dir: crate::ssl::default_ca_dir(),
        }
    }

    /// Startet die Web-Umgebung für die gegebenen Projekte.
    ///
    /// Idempotent: Bereits laufende Container werden nicht neu gestartet.
    ///
    /// # Arguments
    /// * `projects`    - Alle Projekte (für vHosts und PHP-Versionen).
    /// * `proxy_ports` - Effektive Host-Ports des Proxys (HTTP + HTTPS).
    pub async fn start(&self, projects: &[Project], proxy_ports: ProxyPorts) -> EngineResult<()> {
        self.engine.ensure_network().await?;

        // 1. Config-Verzeichnis anlegen + vHosts schreiben.
        self.ensure_dirs();
        self.write_all_vhosts(projects, None)?;

        // 2. Benötigte PHP-Versionen ermitteln und starten.
        let needed = needed_php_versions(projects);
        for version in &needed {
            self.ensure_php(version).await?;
        }

        // 3. Lief der Proxy schon? (entscheidet über reload).
        let was_running = matches!(
            self.engine.container_status(PROXY_NAME).await?.state,
            ContainerState::Running
        );

        // 4. Proxy sicherstellen.
        self.ensure_proxy(proxy_ports).await?;

        // 5. Bei bereits laufendem Proxy: Configs neu laden.
        if was_running {
            // Best effort – schlägt reload fehl, ist es nicht kritisch.
            let _ = self
                .engine
                .exec(PROXY_NAME, &["nginx", "-s", "reload"])
                .await;
        }

        Ok(())
    }

    /// Stoppt die Web-Umgebung (Proxy + alle PHP-FPM-Container).
    pub async fn stop(&self) -> EngineResult<()> {
        // Proxy stoppen.
        if matches!(
            self.engine.container_status(PROXY_NAME).await?.state,
            ContainerState::Running
        ) {
            self.engine.stop_container(PROXY_NAME).await?;
        }

        // Alle PHP-FPM-Container stoppen.
        for version in PHP_VERSIONS {
            let name = php_container_name(version);
            if matches!(
                self.engine.container_status(&name).await?.state,
                ContainerState::Running
            ) {
                self.engine.stop_container(&name).await?;
            }
        }

        Ok(())
    }

    /// Prüft, ob der Proxy läuft.
    pub async fn is_running(&self) -> EngineResult<bool> {
        Ok(matches!(
            self.engine.container_status(PROXY_NAME).await?.state,
            ContainerState::Running
        ))
    }

    /// Liefert den Status aller Web-Komponenten (immer alle, auch nicht
    /// vorhandene).
    ///
    /// # Arguments
    /// * `proxy_ports` - Effektive Host-Ports des Proxys (für die Anzeige).
    /// * `projects`    - Alle Projekte (für die Nutzungs-Anzahl je Komponente).
    pub async fn components(
        &self,
        proxy_ports: ProxyPorts,
        projects: &[Project],
    ) -> EngineResult<Vec<WebComponentInfo>> {
        let mut result = Vec::new();
        for component in WebComponent::all() {
            let status = self
                .engine
                .container_status(&component.container_name())
                .await?;
            let (image, project_count) = match component {
                WebComponent::Proxy => (PROXY_IMAGE.to_string(), projects.len()),
                WebComponent::Php(v) => (
                    php_image(v),
                    projects
                        .iter()
                        .filter(|p| p.project_type == "php" && p.php_version.as_deref() == Some(v))
                        .count(),
                ),
            };
            result.push(WebComponentInfo {
                id: component.id(),
                name: component.display_name(),
                state: state_to_str(status.state).to_string(),
                host_port: (component == WebComponent::Proxy).then_some(proxy_ports.http),
                https_port: (component == WebComponent::Proxy).then_some(proxy_ports.https),
                image,
                project_count,
            });
        }
        Ok(result)
    }

    /// Startet eine einzelne Web-Komponente (legt den Container bei Bedarf
    /// an).
    ///
    /// - **Proxy:** wie [`Self::start`] – vHosts schreiben, benötigte
    ///   PHP-FPM-Container sicherstellen, Proxy starten. Nginx löst die
    ///   PHP-Container beim Start auf; ohne sie würde er nicht hochfahren.
    /// - **PHP-FPM:** nur dieser Container. Läuft der Proxy, lädt er danach
    ///   die Konfiguration neu (best effort), weil sich die Container-IP
    ///   geändert haben kann.
    ///
    /// Idempotent: Eine bereits laufende Komponente bleibt unberührt.
    ///
    /// # Arguments
    /// * `projects`    - Alle Projekte.
    /// * `proxy_ports` - Effektive Host-Ports des Proxys.
    pub async fn start_component(
        &self,
        component: WebComponent,
        projects: &[Project],
        proxy_ports: ProxyPorts,
    ) -> EngineResult<()> {
        self.engine.ensure_network().await?;
        self.ensure_dirs();
        match component {
            WebComponent::Proxy => {
                // Nur den Proxy starten. PHP-Projekte, deren PHP-FPM nicht
                // läuft, bekommen eine 503-Seite (Nginx startet sonst nicht,
                // weil er den PHP-Container beim Start auflösen muss).
                self.write_all_vhosts(projects, Some(&self.running_php_versions().await?))?;
                let was_running = self.is_running().await?;
                self.ensure_proxy(proxy_ports).await?;
                if was_running {
                    self.reload_proxy_if_running().await;
                }
                Ok(())
            }
            WebComponent::Php(version) => {
                self.ensure_php(version).await?;
                self.sync_vhosts(projects, proxy_ports).await
            }
        }
    }

    /// Schreibt die vHosts passend zu den laufenden PHP-FPM-Containern neu
    /// und lädt Nginx neu, falls der Proxy läuft (Reload best effort).
    ///
    /// Nötig nach jedem Start/Stopp/Neustart eines einzelnen PHP-FPM, damit
    /// die Projekte auf die richtige Konfiguration (PHP oder 503) zeigen.
    ///
    /// Läuft ein veralteter Proxy (ohne HTTPS-Mapping), wird er statt eines
    /// Reloads neu erzeugt – sonst scheitert der Reload an vHosts, die auf
    /// [`PROXY_CERTS_DIR`] zeigen. Fremde Container bleiben unberührt
    /// (Fehler).
    ///
    /// # Arguments
    /// * `projects`    - Alle Projekte.
    /// * `proxy_ports` - Effektive Host-Ports (für ein Neuerzeugen).
    pub async fn sync_vhosts(
        &self,
        projects: &[Project],
        proxy_ports: ProxyPorts,
    ) -> EngineResult<()> {
        self.ensure_dirs();
        let running = self.running_php_versions().await?;
        self.write_all_vhosts(projects, Some(&running))?;
        if self.is_running().await? && !self.recreate_proxy_if_outdated(proxy_ports).await? {
            self.reload_proxy_if_running().await;
        }
        Ok(())
    }

    /// Erzeugt den **laufenden** Proxy neu, falls er veraltet ist (kein
    /// HTTPS-Mapping). Prüft vorher das Taurigon-Label.
    ///
    /// # Returns
    /// `true`, wenn neu erzeugt wurde (dann ist kein Reload mehr nötig).
    async fn recreate_proxy_if_outdated(&self, proxy_ports: ProxyPorts) -> EngineResult<bool> {
        ensure_managed(self.engine, PROXY_NAME).await?;
        if !self.proxy_is_outdated().await? {
            return Ok(false);
        }
        // ensure_proxy entfernt den alten Container und legt ihn neu an.
        self.ensure_proxy(proxy_ports).await?;
        Ok(true)
    }

    /// Versionen, deren PHP-FPM-Container gerade läuft.
    async fn running_php_versions(&self) -> EngineResult<HashSet<String>> {
        let mut running = HashSet::new();
        for version in PHP_VERSIONS {
            let state = self
                .engine
                .container_status(&php_container_name(version))
                .await?
                .state;
            if state == ContainerState::Running {
                running.insert(version.to_string());
            }
        }
        Ok(running)
    }

    /// Stoppt eine einzelne Web-Komponente. Eine nicht laufende Komponente
    /// ist kein Fehler; ein Container ohne Taurigon-Label wird nicht
    /// angefasst.
    ///
    /// Wird ein PHP-FPM gestoppt, zeigen dessen Projekte danach eine
    /// 503-Seite (vHosts werden neu geschrieben, Nginx lädt neu).
    ///
    /// # Arguments
    /// * `proxy_ports` - Effektive Host-Ports (siehe [`Self::sync_vhosts`]).
    pub async fn stop_component(
        &self,
        component: WebComponent,
        projects: &[Project],
        proxy_ports: ProxyPorts,
    ) -> EngineResult<()> {
        let name = component.container_name();
        let state = self.engine.container_status(&name).await?.state;
        if state == ContainerState::NotFound {
            return Ok(());
        }
        ensure_managed(self.engine, &name).await?;
        if state == ContainerState::Running {
            self.engine.stop_container(&name).await?;
            if matches!(component, WebComponent::Php(_)) {
                self.sync_vhosts(projects, proxy_ports).await?;
            }
        }
        Ok(())
    }

    /// Startet eine einzelne Web-Komponente neu. Ist sie nicht vorhanden oder
    /// gestoppt, wird sie stattdessen gestartet (inkl. Port-Prüfung).
    pub async fn restart_component(
        &self,
        component: WebComponent,
        projects: &[Project],
        proxy_ports: ProxyPorts,
    ) -> EngineResult<()> {
        let name = component.container_name();
        let state = self.engine.container_status(&name).await?.state;
        if state != ContainerState::Running {
            return self.start_component(component, projects, proxy_ports).await;
        }

        ensure_managed(self.engine, &name).await?;
        if let WebComponent::Php(version) = component {
            if self.php_is_outdated(version).await? {
                // Neu erzeugen statt neu starten (lädt auch Nginx neu).
                return self.start_component(component, projects, proxy_ports).await;
            }
        }
        if component == WebComponent::Proxy && self.proxy_is_outdated().await? {
            // Alter Proxy ohne HTTPS-Mapping: neu erzeugen statt neu starten.
            self.remove_component(WebComponent::Proxy).await?;
            return self.start_component(component, projects, proxy_ports).await;
        }
        if component == WebComponent::Proxy {
            // Frische vHosts, falls sich seit dem letzten Start etwas geändert hat.
            self.ensure_dirs();
            self.write_all_vhosts(projects, Some(&self.running_php_versions().await?))?;
        }
        self.engine.restart_container(&name).await?;
        if component != WebComponent::Proxy {
            // Die Container-IP kann sich geändert haben → Nginx neu laden.
            self.sync_vhosts(projects, proxy_ports).await?;
        }
        Ok(())
    }

    /// Lädt die Nginx-Konfiguration neu, falls der Proxy läuft (best effort:
    /// ein Fehler ist nicht kritisch).
    async fn reload_proxy_if_running(&self) {
        if matches!(self.is_running().await, Ok(true)) {
            let _ = self
                .engine
                .exec(PROXY_NAME, &["nginx", "-s", "reload"])
                .await;
        }
    }

    /// Entfernt den Container einer Web-Komponente (stoppt ihn vorher
    /// sauber, falls er läuft).
    ///
    /// Konfigurations- und Projektdateien bleiben unangetastet; ein erneutes
    /// „Webserver starten“ legt den Container wieder an.
    ///
    /// Idempotent: Ein nicht vorhandener Container ist kein Fehler. Ein
    /// Container ohne Taurigon-Label wird nicht angefasst (Fehler).
    ///
    /// # Returns
    /// `true`, wenn der Container vorher lief.
    pub async fn remove_component(&self, component: WebComponent) -> EngineResult<bool> {
        let name = component.container_name();
        let state = self.engine.container_status(&name).await?.state;

        if state != ContainerState::NotFound {
            ensure_managed(self.engine, &name).await?;
        }
        if state == ContainerState::Running {
            self.engine.stop_container(&name).await?;
        }
        if state != ContainerState::NotFound {
            self.engine.remove_container(&name, true).await?;
        }

        Ok(state == ContainerState::Running)
    }

    /// Ändert einen Host-Port des Proxys (HTTP oder HTTPS): Proxy-Container
    /// entfernen, Port speichern, und – lief der Proxy vorher – die
    /// Web-Umgebung mit neuem Port erneut starten.
    ///
    /// Scheitert das Entfernen oder Speichern, bleibt der bisherige Port; ein
    /// vorher laufender Webserver wird dann (best effort) mit dem alten Port
    /// wieder gestartet. Die Fehlermeldung nennt den Endzustand.
    ///
    /// Der Port muss vorher geprüft sein ([`ports::validate_port`]); der
    /// Aufrufer hält die Lebenszyklus-Sperre.
    ///
    /// # Arguments
    /// * `projects` - Alle Projekte (für den Neustart).
    /// * `old`      - Bisherige effektive Proxy-Ports.
    /// * `new`      - Neue Proxy-Ports (genau ein Port geändert und geprüft).
    /// * `save`     - Speichert den Port-Override (synchron, kurz).
    ///
    /// # Errors
    /// Verständliche deutsche Fehlermeldung inkl. Endzustand.
    pub async fn change_proxy_port(
        &self,
        projects: &[Project],
        old: ProxyPorts,
        new: ProxyPorts,
        save: impl FnOnce(ProxyPorts) -> Result<(), String>,
    ) -> Result<(), String> {
        // Für die Meldungen: der geänderte Port.
        let (old_port, new_port, which) = if old.https != new.https && old.http == new.http {
            (old.https, new.https, "HTTPS-Port")
        } else {
            (old.http, new.http, "Port")
        };
        let state = self
            .engine
            .container_status(PROXY_NAME)
            .await
            .map_err(|e| e.to_string())?
            .state;
        // Fremde Container gar nicht erst anfassen (nichts wiederherzustellen).
        if state != ContainerState::NotFound {
            ensure_managed(self.engine, PROXY_NAME)
                .await
                .map_err(|e| e.to_string())?;
        }
        let was_running = state == ContainerState::Running;

        let changed = match self.remove_component(WebComponent::Proxy).await {
            Ok(_) => save(new),
            Err(e) => Err(e.to_string()),
        };

        if let Err(e) = changed {
            let outcome = if !was_running {
                format!("Der Port bleibt {old_port}.")
            } else {
                match self.start(projects, old).await {
                    Ok(()) => format!("Der Port bleibt {old_port}; der Webserver läuft wieder."),
                    Err(e2) => format!(
                        "Der Port bleibt {old_port}; der Webserver konnte nicht wieder \
                         gestartet werden ({e2}) und ist jetzt gestoppt."
                    ),
                }
            };
            return Err(format!(
                "Der {which} des Nginx-Proxys konnte nicht auf {new_port} geändert werden: {e}\n{outcome}"
            ));
        }

        if was_running {
            self.start(projects, new).await.map_err(|e| {
                format!(
                    "Port {new_port} wurde gespeichert, aber der Webserver konnte nicht neu \
                     gestartet werden und ist jetzt gestoppt: {e}"
                )
            })?;
        }

        Ok(())
    }

    /// Übernimmt geänderte Zertifikate (HTTPS an/aus) in den Web-Stack.
    ///
    /// Läuft der Proxy, wird er wie bei [`Self::start_component`] behandelt:
    /// vHosts passend zu den laufenden PHP-FPM schreiben, einen alten Proxy
    /// ohne HTTPS-Mapping neu erzeugen und Nginx neu laden. Läuft er nicht,
    /// werden nur die vHosts geschrieben.
    ///
    /// Der Aufrufer hält die Lebenszyklus-Sperre.
    pub async fn apply_https_change(
        &self,
        projects: &[Project],
        proxy_ports: ProxyPorts,
    ) -> EngineResult<()> {
        if self.is_running().await? {
            self.start_component(WebComponent::Proxy, projects, proxy_ports)
                .await
        } else {
            self.sync_vhosts(projects, proxy_ports).await
        }
    }

    /// Lädt die vHost-Konfiguration neu (ohne Container-Neustart).
    ///
    /// Schreibt alle vHosts neu, stellt benötigte PHP-FPM-Container sicher
    /// und führt `nginx -s reload` aus – aber **nur**, wenn der Proxy läuft.
    /// Läuft er nicht, passiert nichts (die Configs sind aber geschrieben).
    /// Ein laufender, veralteter Proxy (ohne HTTPS-Mapping) wird statt des
    /// Reloads neu erzeugt (Taurigon-Label wird geprüft).
    ///
    /// # Arguments
    /// * `projects`    - Aktuelle Projektliste.
    /// * `proxy_ports` - Effektive Host-Ports (für ein Neuerzeugen).
    pub async fn reload(&self, projects: &[Project], proxy_ports: ProxyPorts) -> EngineResult<()> {
        self.ensure_dirs();
        self.write_all_vhosts(projects, None)?;

        // Nur reloaden, wenn der Proxy läuft.
        if !self.is_running().await? {
            return Ok(());
        }

        // Neue PHP-Versionen könnten dazugekommen sein.
        for version in needed_php_versions(projects) {
            self.ensure_php(&version).await?;
        }

        if self.recreate_proxy_if_outdated(proxy_ports).await? {
            return Ok(());
        }
        self.engine
            .exec(PROXY_NAME, &["nginx", "-s", "reload"])
            .await
            .map(|_| ())
    }

    /// Entfernt die vHost-Config eines Projekts und lädt neu.
    ///
    /// # Arguments
    /// * `name`     - Projektname (Dateiname der Config).
    /// * `projects` - Verbleibende Projekte (für den Reload).
    pub async fn remove_vhost(&self, name: &str, projects: &[Project]) -> EngineResult<()> {
        // Name landet im Dateipfad – nur gültige Projektnamen zulassen.
        validate_name(name).map_err(EngineError::InvalidInput)?;
        let file = self.nginx_conf_dir.join(format!("{name}.conf"));
        if file.exists() {
            let _ = std::fs::remove_file(&file);
        }

        // Reload, falls Proxy läuft (best effort).
        if self.is_running().await? {
            let _ = self
                .engine
                .exec(PROXY_NAME, &["nginx", "-s", "reload"])
                .await;
        }

        // projects wird aktuell nicht weiter gebraucht, aber für spätere
        // Erweiterungen (z. B. PHP-Container aufräumen) vorgehalten.
        let _ = projects;
        Ok(())
    }

    // ---- interne Helfer ----------------------------------------------------

    /// Stellt sicher, dass ein Container läuft (start/run bei Bedarf).
    ///
    /// Vor einem Start werden die Host-Ports der Spezifikation geprüft, damit
    /// statt der Engine-Meldung ein verständlicher Hinweis kommt.
    ///
    /// # Arguments
    /// * `spec` - Container-Spezifikation.
    /// * `label` - Anzeigename (für Fehlermeldungen).
    async fn ensure_running(&self, spec: &ContainerSpec, label: &str) -> EngineResult<()> {
        let status = self.engine.container_status(&spec.name).await?;
        if status.state != ContainerState::Running {
            for p in &spec.ports {
                ports::ensure_free(label, p.host)?;
            }
        }
        match status.state {
            ContainerState::Running => Ok(()),
            ContainerState::Stopped => self.engine.start_container(&spec.name).await,
            ContainerState::NotFound => {
                if !self.engine.image_exists(&spec.image).await? {
                    log::info!("Pulle Image {} …", spec.image);
                    self.engine.pull_image(&spec.image).await?;
                }
                self.engine.run_container(spec).await.map(|_| ())
            }
        }
    }

    /// Container-Spezifikation des Nginx-Proxys.
    ///
    /// # Arguments
    /// * `ports` - Effektive Host-Ports (HTTP → 80, HTTPS → 443).
    fn proxy_spec(&self, ports: ProxyPorts) -> ContainerSpec {
        let conf = self.nginx_conf_dir.to_string_lossy().to_string();
        let www = self.projects_root.to_string_lossy().to_string();
        let certs = self.certs_dir.to_string_lossy().to_string();

        ContainerSpec::new(PROXY_NAME, PROXY_IMAGE)
            .with_port(ports.http, 80)
            .with_port(ports.https, 443)
            // conf.d: nur der Proxy nutzt es → privat (:Z).
            .with_volume(conf, "/etc/nginx/conf.d", true)
            // Zertifikate: nur der Proxy, nur lesend (:ro,Z).
            .with_readonly_volume(certs, PROXY_CERTS_DIR)
            // Projektdateien: Proxy + PHP-FPM → geteilt (:z).
            .with_shared_volume(www, "/var/www")
            .with_restart(RestartPolicy::UnlessStopped)
    }

    /// Stellt den Nginx-Proxy sicher. Ein vorhandener Proxy aus einer
    /// älteren Version (ohne HTTPS-Mapping) wird vorher entfernt und neu
    /// erzeugt – sonst fehlen Port 443 und der Zertifikats-Mount.
    ///
    /// # Arguments
    /// * `ports` - Effektive Host-Ports des Proxys.
    async fn ensure_proxy(&self, ports: ProxyPorts) -> EngineResult<()> {
        let state = self.engine.container_status(PROXY_NAME).await?.state;
        if state != ContainerState::NotFound {
            // Fremde Container nie anfassen.
            ensure_managed(self.engine, PROXY_NAME).await?;
            if self.proxy_is_outdated().await? {
                log::info!("Proxy ohne HTTPS-Mapping wird neu erzeugt");
                self.remove_component(WebComponent::Proxy).await?;
            }
        }

        self.ensure_running(&self.proxy_spec(ports), &WebComponent::Proxy.display_name())
            .await
    }

    /// Prüft, ob der **existierende** Proxy-Container Container-Port 443
    /// nicht veröffentlicht (angelegt vor der HTTPS-Unterstützung). Kann die
    /// Engine das nicht ermitteln, gilt er als aktuell.
    async fn proxy_is_outdated(&self) -> EngineResult<bool> {
        Ok(self
            .engine
            .published_container_ports(PROXY_NAME)
            .await?
            .is_some_and(|ports| !ports.contains(&443)))
    }

    /// Wurde der **existierende** PHP-Container aus einem anderen Image
    /// erzeugt (z. B. dem offiziellen ohne Erweiterungen)?
    async fn php_is_outdated(&self, version: &str) -> EngineResult<bool> {
        Ok(self
            .engine
            .container_image(&php_container_name(version))
            .await?
            .is_some_and(|image| image != php_image(version)))
    }

    /// Stellt einen PHP-FPM-Container für eine Version sicher. Fehlt das
    /// Image, wird es gebaut (dauert beim ersten Mal einige Minuten). Ein
    /// Container mit altem Image wird erst **nach** erfolgreichem Bau
    /// ersetzt.
    async fn ensure_php(&self, version: &str) -> EngineResult<()> {
        let www = self.projects_root.to_string_lossy().to_string();

        let spec = ContainerSpec::new(php_container_name(version), php_image(version))
            // PHP-FPM braucht die Projektdateien (geteilt mit Proxy).
            .with_shared_volume(www, "/var/www")
            // Dev-Modus: OPcache soll Dateiänderungen sofort erkennen,
            // damit kein veralteter Code ausgeliefert wird.
            .with_env("PHP_OPCACHE_VALIDATE_TIMESTAMPS", "1")
            .with_env("PHP_OPCACHE_REVALIDATE_FREQ", "0")
            .with_restart(RestartPolicy::UnlessStopped);

        let exists =
            self.engine.container_status(&spec.name).await?.state != ContainerState::NotFound;
        let outdated = exists && self.php_is_outdated(version).await?;
        if outdated {
            // Fremde Container nie anfassen.
            ensure_managed(self.engine, &spec.name).await?;
        }
        if (!exists || outdated) && !self.engine.image_exists(&spec.image).await? {
            log::info!("Baue Image {} …", spec.image);
            self.engine
                .build_image(&spec.image, PHP_CONTAINERFILE, &[("PHP_VERSION", version)])
                .await?;
        }
        if outdated {
            log::info!("PHP-FPM {version} wird mit neuem Image neu erzeugt");
            let name = &spec.name;
            if self.engine.container_status(name).await?.state == ContainerState::Running {
                self.engine.stop_container(name).await?;
            }
            self.engine.remove_container(name, false).await?;
        }

        self.ensure_running(&spec, &format!("PHP-FPM {version}"))
            .await
    }

    /// Legt die benötigten Host-Verzeichnisse an.
    fn ensure_dirs(&self) {
        if let Err(e) = std::fs::create_dir_all(&self.nginx_conf_dir) {
            log::warn!("nginx-conf-Verzeichnis konnte nicht angelegt werden: {e}");
        }
        if let Err(e) = std::fs::create_dir_all(&self.projects_root) {
            log::warn!("Projektverzeichnis konnte nicht angelegt werden: {e}");
        }
        // Muss vor dem Anlegen des Proxys existieren (Mount-Quelle).
        // Enthält private Schlüssel → 0700.
        if let Err(e) = crate::ssl::ensure_certs_dir(&self.certs_dir) {
            log::warn!("Zertifikats-Verzeichnis konnte nicht angelegt werden: {e}");
        }
    }

    /// Schreibt die vHost-Configs für alle Projekte (überschreibt bestehende).
    ///
    /// # Arguments
    /// * `projects`    - Alle Projekte.
    /// * `running_php` - Laufende PHP-Versionen. PHP-Projekte anderer
    ///   Versionen bekommen eine 503-Platzhalter-Config (siehe
    ///   [`vhost::generate_php_unavailable`]). `None` = alle PHP-Container
    ///   gelten als vorhanden (der Aufrufer startet sie).
    fn write_all_vhosts(
        &self,
        projects: &[Project],
        running_php: Option<&HashSet<String>>,
    ) -> EngineResult<()> {
        // Default-Server zuerst: fängt alle unbekannten Domains ab.
        let default_file = self.nginx_conf_dir.join("00-default.conf");
        if let Err(e) = std::fs::write(&default_file, DEFAULT_VHOST) {
            log::warn!("Default-vHost konnte nicht geschrieben werden: {e}");
        }

        for project in projects {
            if !is_valid_project(project) {
                log::warn!(
                    "Projekt '{}' hat ungültige Daten, vHost wird übersprungen",
                    project.name
                );
                continue;
            }
            let php_down =
                running_php
                    .zip(project.php_version.as_deref())
                    .filter(|(running, version)| {
                        project.project_type == "php" && !running.contains(*version)
                    });
            // Alte Zertifikate (auch von mkcert) neu ausstellen; die
            // Aufrufer laden Nginx danach ohnehin neu.
            if let Err(e) = crate::ssl::renew_if_stale(&self.ca_dir, &self.certs_dir, &project.name)
            {
                log::warn!("Zertifikat von '{}' nicht erneuert: {e}", project.name);
            }
            let ssl = crate::ssl::has_cert(&self.certs_dir, &project.name);
            let config = match php_down {
                Some((_, version)) => {
                    vhost::generate_php_unavailable(&project.name, &project.domain, version, ssl)
                }
                None => vhost::generate(
                    &project.name,
                    &project.domain,
                    &project.project_type,
                    project.php_version.as_deref(),
                    ssl,
                ),
            };
            let file = self.nginx_conf_dir.join(format!("{}.conf", project.name));
            if let Err(e) = std::fs::write(&file, config) {
                log::warn!(
                    "vHost für '{}' konnte nicht geschrieben werden: {e}",
                    project.name
                );
            }
        }
        Ok(())
    }
}

/// Ermittelt die von PHP-Projekten benötigten PHP-Versionen (dedupliziert).
///
/// Nur unterstützte Versionen, da sie in Image- und Container-Namen landen.
fn needed_php_versions(projects: &[Project]) -> Vec<String> {
    let mut set = HashSet::new();
    for p in projects {
        if p.project_type == "php" {
            if let Some(v) = &p.php_version {
                if is_supported_php_version(v) {
                    set.insert(v.clone());
                }
            }
        }
    }
    set.into_iter().collect()
}

/// Prüft die Projektdaten aus der DB erneut, bevor sie in Dateinamen und
/// Nginx-Configs einfließen (Schutz gegen Altdaten von vor der Validierung).
fn is_valid_project(p: &Project) -> bool {
    validate_name(&p.name).is_ok()
        && p.domain == format!("{}.localhost", p.name)
        && validate_project_type(&p.project_type).is_ok()
        && normalize_php_version(&p.project_type, p.php_version.clone()).is_ok()
}

/// Basisverzeichnis der Projektdateien.
pub(crate) fn default_projects_root() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("taurigon").join("projects"))
        .unwrap_or_else(|| PathBuf::from("./taurigon-data/projects"))
}

/// Verzeichnis für generierte Nginx-Configs.
pub(crate) fn default_nginx_conf_dir() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("taurigon").join("nginx").join("conf.d"))
        .unwrap_or_else(|| PathBuf::from("./taurigon-data/nginx/conf.d"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, project_type: &str, php_version: Option<&str>) -> Project {
        Project {
            id: 1,
            name: name.into(),
            domain: format!("{name}.localhost"),
            project_type: project_type.into(),
            php_version: php_version.map(String::from),
            path: format!("/tmp/{name}"),
            created_at: String::new(),
            https: false,
        }
    }

    #[test]
    fn valid_projects_pass() {
        assert!(is_valid_project(&project("shop", "php", Some("8.3"))));
        assert!(is_valid_project(&project("site", "static", None)));
    }

    #[test]
    fn invalid_names_are_rejected() {
        for name in ["../x", "a/b", "A", "", "a.b", "-a"] {
            assert!(
                !is_valid_project(&project(name, "static", None)),
                "{name:?}"
            );
        }
    }

    #[test]
    fn mismatching_domain_is_rejected() {
        let mut p = project("shop", "php", Some("8.3"));
        p.domain = "evil.example.com".into();
        assert!(!is_valid_project(&p));
        p.domain = "shop.localhost; include /etc/passwd".into();
        assert!(!is_valid_project(&p));
    }

    #[test]
    fn invalid_type_or_php_version_is_rejected() {
        assert!(!is_valid_project(&project("shop", "node", None)));
        assert!(!is_valid_project(&project("shop", "php", None)));
        assert!(!is_valid_project(&project("shop", "php", Some("7.4"))));
        assert!(!is_valid_project(&project("shop", "php", Some("../x"))));
    }

    #[test]
    fn needed_php_versions_filters_and_dedups() {
        let projects = [
            project("a", "php", Some("8.3")),
            project("b", "php", Some("8.3")),
            project("c", "php", Some("8.2")),
            project("d", "php", Some("../evil")),
            project("e", "php", None),
            project("f", "static", Some("8.4")),
        ];
        let mut versions = needed_php_versions(&projects);
        versions.sort();
        assert_eq!(versions, ["8.2", "8.3"]);
    }

    // ---- WebManager mit Fake-Engine (Ports, Entfernen) -----------------------

    use crate::engine::{container_logs, ContainerStatus};
    use crate::system::inspector::ContainerEngineKind;
    use std::collections::HashMap;
    use std::net::TcpListener;
    use std::sync::Mutex;

    /// Fake-Engine mit Zustand pro Container; zeichnet alle Aufrufe auf.
    #[derive(Default)]
    struct FakeEngine {
        states: Mutex<HashMap<String, ContainerState>>,
        calls: Mutex<Vec<String>>,
        /// Host-Ports der per `run_container` erzeugten Container.
        run_ports: Mutex<Vec<u16>>,
        /// Simuliert einen Fehler beim Entfernen.
        fail_remove: bool,
        /// Container ohne Taurigon-Label.
        unmanaged: Vec<String>,
        /// Veröffentlichte Container-Ports je Container (fehlt = unbekannt).
        published: Mutex<HashMap<String, Vec<u16>>>,
        /// Image je Container (fehlt = unbekannt).
        images: Mutex<HashMap<String, String>>,
        /// Simuliert: Image noch nicht vorhanden.
        image_missing: bool,
        /// Simuliert einen Fehler beim Bauen.
        fail_build: bool,
    }

    impl FakeEngine {
        fn with(name: &str, state: ContainerState) -> Self {
            let e = Self::default();
            e.states.lock().unwrap().insert(name.into(), state);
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
        fn set_published(&self, name: &str, ports: &[u16]) {
            self.published
                .lock()
                .unwrap()
                .insert(name.into(), ports.to_vec());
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
        async fn published_container_ports(&self, name: &str) -> EngineResult<Option<Vec<u16>>> {
            assert_ne!(self.state(name), ContainerState::NotFound, "{name}");
            Ok(self.published.lock().unwrap().get(name).cloned())
        }
        async fn run_container(&self, spec: &ContainerSpec) -> EngineResult<String> {
            self.log(format!("run {}", spec.name));
            self.set_published(
                &spec.name,
                &spec.ports.iter().map(|p| p.container).collect::<Vec<_>>(),
            );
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
            // Nach einem Bau ist das Image da.
            Ok(!self.image_missing || self.calls().iter().any(|c| c.starts_with("build ")))
        }
        async fn container_image(&self, name: &str) -> EngineResult<Option<String>> {
            Ok(self.images.lock().unwrap().get(name).cloned())
        }
        async fn build_image(
            &self,
            image: &str,
            _containerfile: &str,
            _build_args: &[(&str, &str)],
        ) -> EngineResult<()> {
            self.log(format!("build {image}"));
            if self.fail_build {
                return Err(EngineError::Io("boom".into()));
            }
            Ok(())
        }
        async fn pull_image(&self, image: &str) -> EngineResult<()> {
            self.log(format!("pull {image}"));
            Ok(())
        }
        async fn exec(&self, name: &str, _cmd: &[&str]) -> EngineResult<String> {
            self.log(format!("exec {name}"));
            Ok(String::new())
        }
        async fn logs(&self, name: &str, tail: u32) -> EngineResult<String> {
            Ok(format!("logs {name} {tail}"))
        }
    }

    /// WebManager mit Test-Verzeichnissen (die Tests schreiben keine Dateien).
    fn manager(engine: &FakeEngine) -> WebManager<'_> {
        WebManager {
            engine,
            projects_root: PathBuf::from("/tmp/taurigon-test/www"),
            nginx_conf_dir: PathBuf::from("/tmp/taurigon-test/conf.d"),
            certs_dir: PathBuf::from("/tmp/taurigon-test/certs"),
            ca_dir: PathBuf::from("/tmp/taurigon-test/ca"),
        }
    }

    /// Belegt einen freien Port auf 127.0.0.1 (solange der Listener lebt).
    fn occupy() -> (TcpListener, u16) {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        (l, port)
    }

    /// Ein (sehr wahrscheinlich) freier Port.
    fn free_port() -> u16 {
        occupy().1
    }

    /// Proxy-Ports mit gegebenem HTTP-Port und freiem HTTPS-Port.
    fn with_http(http: u16) -> ProxyPorts {
        ProxyPorts {
            http,
            https: free_port(),
        }
    }

    /// Zwei (sehr wahrscheinlich) freie Proxy-Ports.
    fn free_ports() -> ProxyPorts {
        let (_a, http) = occupy();
        let (_b, https) = occupy();
        ProxyPorts { http, https }
    }

    #[tokio::test]
    async fn stopped_proxy_on_occupied_port_is_not_started() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Stopped);
        let (_guard, port) = occupy();
        match manager(&engine).ensure_proxy(with_http(port)).await {
            Err(EngineError::PortInUse(msg)) => {
                assert!(msg.contains(&port.to_string()), "{msg}");
                assert!(msg.contains("Nginx-Proxy"), "{msg}");
            }
            other => panic!("unerwartet: {other:?}"),
        }
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
        assert_eq!(engine.state(PROXY_NAME), ContainerState::Stopped);
    }

    #[tokio::test]
    async fn missing_proxy_on_occupied_port_is_not_created() {
        let engine = FakeEngine::default();
        let (_guard, port) = occupy();
        let err = manager(&engine)
            .ensure_proxy(with_http(port))
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::PortInUse(_)), "{err:?}");
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn running_proxy_holding_its_own_port_is_left_alone() {
        // Der eigene, laufende Container belegt den Port – das darf kein
        // „Port belegt“ auslösen.
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let (_guard, port) = occupy();
        manager(&engine)
            .ensure_proxy(with_http(port))
            .await
            .unwrap();
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn new_proxy_is_created_with_effective_port() {
        let engine = FakeEngine::default();
        let ports = free_ports();
        assert_ne!(ports.http, catalog::PROXY_HTTP_PORT);
        manager(&engine).ensure_proxy(ports).await.unwrap();
        assert_eq!(*engine.run_ports.lock().unwrap(), [ports.http, ports.https]);
    }

    #[test]
    fn proxy_spec_publishes_https_and_mounts_certs_read_only() {
        let engine = FakeEngine::default();
        let spec = manager(&engine).proxy_spec(ProxyPorts {
            http: 9080,
            https: 9443,
        });
        let ports: Vec<_> = spec.ports.iter().map(|p| (p.host, p.container)).collect();
        assert_eq!(ports, [(9080, 80), (9443, 443)]);
        let certs = spec
            .volumes
            .iter()
            .find(|v| v.target == PROXY_CERTS_DIR)
            .expect("Zertifikats-Mount fehlt");
        assert_eq!(certs.source, "/tmp/taurigon-test/certs");
        assert!(certs.read_only && certs.selinux_relabel && !certs.shared);
        assert_eq!(PROXY_CERTS_DIR, "/etc/nginx/certs");
        // Nur der Zertifikats-Mount ist read-only.
        assert_eq!(spec.volumes.iter().filter(|v| v.read_only).count(), 1);
        // Bindung an 127.0.0.1 inkl. :ro,Z bei SELinux.
        let args = crate::engine::build_run_args(&spec, true);
        assert!(args.contains(&"127.0.0.1:9443:443".to_string()), "{args:?}");
        assert!(
            args.contains(&"/tmp/taurigon-test/certs:/etc/nginx/certs:ro,Z".to_string()),
            "{args:?}"
        );
    }

    #[tokio::test]
    async fn outdated_running_proxy_is_recreated_with_https() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80]);
        let ports = free_ports();
        manager(&engine).ensure_proxy(ports).await.unwrap();
        assert_eq!(
            engine.calls(),
            [
                format!("stop {PROXY_NAME}"),
                format!("remove {PROXY_NAME}"),
                format!("run {PROXY_NAME}")
            ]
        );
        assert_eq!(*engine.run_ports.lock().unwrap(), [ports.http, ports.https]);
    }

    #[tokio::test]
    async fn outdated_stopped_proxy_is_recreated_too() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Stopped);
        engine.set_published(PROXY_NAME, &[80]);
        manager(&engine).ensure_proxy(free_ports()).await.unwrap();
        assert_eq!(
            engine.calls(),
            [format!("remove {PROXY_NAME}"), format!("run {PROXY_NAME}")]
        );
    }

    #[tokio::test]
    async fn current_proxy_with_https_is_left_alone() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80, 443]);
        manager(&engine).ensure_proxy(free_ports()).await.unwrap();
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn outdated_foreign_proxy_is_not_removed() {
        let mut engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.unmanaged.push(PROXY_NAME.into());
        engine.set_published(PROXY_NAME, &[80]);
        let err = manager(&engine)
            .ensure_proxy(free_ports())
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn restart_of_outdated_proxy_recreates_it() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80]);
        let dir = TempDir::new("restart-outdated");
        dir.manager(&engine)
            .restart_component(WebComponent::Proxy, &[], free_ports())
            .await
            .unwrap();
        let calls = engine.calls();
        assert!(
            !calls.contains(&format!("restart {PROXY_NAME}")),
            "{calls:?}"
        );
        assert!(calls.contains(&format!("run {PROXY_NAME}")), "{calls:?}");
    }

    #[tokio::test]
    async fn vhosts_get_https_only_with_cert_and_key() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set(&php_container_name("8.2"), ContainerState::Running);
        let dir = TempDir::new("ssl-vhosts");
        let certs = dir.0.join("certs");
        std::fs::create_dir_all(&certs).unwrap();
        std::fs::write(certs.join("shop.crt.pem"), "c").unwrap();
        std::fs::write(certs.join("shop.key.pem"), "k").unwrap();
        // Nur Zertifikat, kein Schlüssel → kein HTTPS.
        std::fs::write(certs.join("half.crt.pem"), "c").unwrap();
        std::fs::write(certs.join("down.crt.pem"), "c").unwrap();
        std::fs::write(certs.join("down.key.pem"), "k").unwrap();
        let projects = [
            project("shop", "php", Some("8.2")),
            project("half", "static", None),
            project("site", "static", None),
            project("down", "php", Some("8.6")),
        ];

        let m = dir.manager(&engine);
        m.apply_https_change(&projects, free_ports()).await.unwrap();
        let shop = dir.vhost("shop");
        assert!(shop.contains("listen 443 ssl;"), "{shop}");
        assert!(shop.contains("listen 80;"), "{shop}");
        assert!(shop.contains("fastcgi_pass"), "{shop}");
        assert!(!dir.vhost("half").contains("443"));
        assert!(!dir.vhost("site").contains("443"));
        // 503-Platzhalter bekommt HTTPS ebenfalls.
        let down = dir.vhost("down");
        assert!(
            down.contains("return 503") && down.contains("listen 443 ssl;"),
            "{down}"
        );
        // Proxy lief → Reload.
        assert!(engine.calls().contains(&format!("exec {PROXY_NAME}")));

        // Zertifikat weg → HTTPS-Zeilen verschwinden.
        crate::ssl::remove_cert(&certs, "shop").unwrap();
        m.apply_https_change(&projects, free_ports()).await.unwrap();
        assert!(!dir.vhost("shop").contains("443"));
    }

    #[tokio::test]
    async fn apply_https_change_without_proxy_only_writes_vhosts() {
        let engine = FakeEngine::default();
        let dir = TempDir::new("ssl-no-proxy");
        dir.manager(&engine)
            .apply_https_change(&[project("site", "static", None)], free_ports())
            .await
            .unwrap();
        assert!(dir.vhost("site").contains("listen 80;"));
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
        assert_eq!(engine.state(PROXY_NAME), ContainerState::NotFound);
    }

    #[test]
    fn default_vhost_rejects_unknown_https_without_certificate() {
        // HTTP: 404 für unbekannte Domains (unverändert).
        assert!(DEFAULT_VHOST.contains("listen 80 default_server;"));
        // HTTPS: eigener Default-Server, damit unbekannte Domains nicht beim
        // ersten Projekt mit Zertifikat landen.
        let https = &DEFAULT_VHOST[DEFAULT_VHOST
            .find("listen 443")
            .expect("HTTPS-Default-Server fehlt")..];
        assert!(
            https.starts_with("listen 443 ssl default_server;"),
            "{https}"
        );
        assert!(https.contains("ssl_reject_handshake on;"), "{https}");
        // Kein Zertifikat nötig: Nginx muss auch ohne ein einziges
        // Projekt-Zertifikat starten.
        assert!(
            !DEFAULT_VHOST.contains("ssl_certificate"),
            "{DEFAULT_VHOST}"
        );
        assert!(!DEFAULT_VHOST.contains(PROXY_CERTS_DIR), "{DEFAULT_VHOST}");
        // Genau ein Default-Server je Port, Klammern ausgeglichen.
        assert_eq!(DEFAULT_VHOST.matches("default_server").count(), 2);
        assert_eq!(
            DEFAULT_VHOST.matches('{').count(),
            DEFAULT_VHOST.matches('}').count()
        );
    }

    #[tokio::test]
    async fn default_vhost_is_written_without_any_certificate() {
        let engine = FakeEngine::default();
        let dir = TempDir::new("default-no-certs");
        dir.manager(&engine)
            .sync_vhosts(&[], free_ports())
            .await
            .unwrap();
        let conf = std::fs::read_to_string(dir.0.join("conf.d").join("00-default.conf")).unwrap();
        assert_eq!(conf, DEFAULT_VHOST);
        // Zertifikats-Verzeichnis existiert (Mount-Quelle), ist aber leer.
        assert_eq!(std::fs::read_dir(dir.0.join("certs")).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn remove_component_stops_running_container_first() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let was_running = manager(&engine)
            .remove_component(WebComponent::Proxy)
            .await
            .unwrap();
        assert!(was_running);
        assert_eq!(
            engine.calls(),
            [format!("stop {PROXY_NAME}"), format!("remove {PROXY_NAME}")]
        );
        assert_eq!(engine.state(PROXY_NAME), ContainerState::NotFound);
    }

    #[tokio::test]
    async fn remove_component_stopped_and_missing() {
        let php = php_container_name("8.3");
        let engine = FakeEngine::with(&php, ContainerState::Stopped);
        let m = manager(&engine);

        assert!(!m.remove_component(WebComponent::Php("8.3")).await.unwrap());
        assert_eq!(engine.calls(), [format!("remove {php}")]);

        // Nicht (mehr) vorhanden → kein Fehler, kein Engine-Aufruf.
        assert!(!m.remove_component(WebComponent::Php("8.3")).await.unwrap());
        assert!(!m.remove_component(WebComponent::Proxy).await.unwrap());
        assert_eq!(engine.calls().len(), 1);
    }

    #[tokio::test]
    async fn components_report_state_and_proxy_port_only() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set(&php_container_name("8.2"), ContainerState::Stopped);
        let projects = [
            project("a", "php", Some("8.3")),
            project("b", "php", Some("8.3")),
            project("c", "static", None),
        ];
        let ports = ProxyPorts {
            http: 9080,
            https: 9443,
        };
        let list = manager(&engine).components(ports, &projects).await.unwrap();

        // Proxy zählt alle Projekte, PHP-FPM nur PHP-Projekte der Version.
        let counts: Vec<_> = list.iter().map(|c| c.project_count).collect();
        assert_eq!(counts, [3, 0, 2, 0, 0, 0]);
        assert_eq!(list[0].image, PROXY_IMAGE);
        assert_eq!(list[2].image, php_image("8.3"));

        let ids: Vec<_> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["proxy", "php82", "php83", "php84", "php85", "php86"]);
        let states: Vec<_> = list.iter().map(|c| c.state.as_str()).collect();
        assert_eq!(states[..2], ["running", "stopped"]);
        assert!(states[2..].iter().all(|s| *s == "not_found"), "{states:?}");
        assert_eq!(list[0].host_port, Some(9080));
        assert_eq!(list[0].https_port, Some(9443));
        assert!(list[1..].iter().all(|c| c.host_port.is_none()));
        assert!(list[1..].iter().all(|c| c.https_port.is_none()));
    }

    // ---- Einzelne Komponenten starten/stoppen/neu starten ---------------------

    #[tokio::test]
    async fn start_php_component_creates_only_that_container() {
        let engine = FakeEngine::default();
        let php = php_container_name("8.3");
        manager(&engine)
            .start_component(WebComponent::Php("8.3"), &[], free_ports())
            .await
            .unwrap();
        assert_eq!(engine.state(&php), ContainerState::Running);
        assert_eq!(engine.calls(), [format!("run {php}")]);
        assert_eq!(engine.state(PROXY_NAME), ContainerState::NotFound);
    }

    #[tokio::test]
    async fn start_php_component_reloads_running_proxy() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let php = php_container_name("8.4");
        engine.set(&php, ContainerState::Stopped);
        manager(&engine)
            .start_component(WebComponent::Php("8.4"), &[], free_ports())
            .await
            .unwrap();
        assert_eq!(
            engine.calls(),
            [format!("start {php}"), format!("exec {PROXY_NAME}")]
        );
    }

    /// Temporäres Verzeichnis für Tests, die vHost-Dateien prüfen.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("taurigon-test-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// WebManager, der Projekte und vHosts in dieses Verzeichnis legt.
        fn manager<'a>(&self, engine: &'a FakeEngine) -> WebManager<'a> {
            WebManager {
                engine,
                projects_root: self.0.join("www"),
                nginx_conf_dir: self.0.join("conf.d"),
                certs_dir: self.0.join("certs"),
                ca_dir: self.0.join("ca"),
            }
        }

        /// Inhalt der vHost-Datei eines Projekts.
        fn vhost(&self, project: &str) -> String {
            std::fs::read_to_string(self.0.join("conf.d").join(format!("{project}.conf"))).unwrap()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn start_proxy_component_does_not_start_php() {
        let engine = FakeEngine::default();
        let dir = TempDir::new("proxy-only");
        let projects = [project("shop", "php", Some("8.2"))];
        dir.manager(&engine)
            .start_component(WebComponent::Proxy, &projects, free_ports())
            .await
            .unwrap();

        assert_eq!(engine.state(PROXY_NAME), ContainerState::Running);
        assert_eq!(
            engine.state(&php_container_name("8.2")),
            ContainerState::NotFound
        );
        assert_eq!(engine.calls(), [format!("run {PROXY_NAME}")]);

        // Ohne PHP-Container bekommt das Projekt eine 503-Seite, damit Nginx
        // ohne den (nicht auflösbaren) Upstream starten kann.
        let conf = dir.vhost("shop");
        assert!(conf.contains("return 503"), "{conf}");
        assert!(!conf.contains("fastcgi_pass"), "{conf}");
    }

    #[tokio::test]
    async fn starting_php_switches_the_vhost_to_php_and_reloads() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let dir = TempDir::new("php-up");
        let projects = [project("shop", "php", Some("8.2"))];
        let m = dir.manager(&engine);
        m.sync_vhosts(&projects, free_ports()).await.unwrap();
        assert!(dir.vhost("shop").contains("return 503"));

        m.start_component(WebComponent::Php("8.2"), &projects, free_ports())
            .await
            .unwrap();
        let conf = dir.vhost("shop");
        assert!(conf.contains("fastcgi_pass taurigon-php82:9000;"), "{conf}");
        assert!(
            engine.calls().contains(&format!("exec {PROXY_NAME}")),
            "{:?}",
            engine.calls()
        );
    }

    #[tokio::test]
    async fn stopping_php_switches_the_vhost_back_to_503() {
        let php = php_container_name("8.2");
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set(&php, ContainerState::Running);
        let dir = TempDir::new("php-down");
        let projects = [
            project("shop", "php", Some("8.2")),
            project("site", "static", None),
        ];
        let m = dir.manager(&engine);
        m.sync_vhosts(&projects, free_ports()).await.unwrap();
        assert!(dir.vhost("shop").contains("fastcgi_pass"));

        m.stop_component(WebComponent::Php("8.2"), &projects, free_ports())
            .await
            .unwrap();
        assert!(dir.vhost("shop").contains("return 503"));
        // Statische Projekte sind nicht betroffen.
        assert!(dir.vhost("site").contains("try_files $uri $uri/ =404;"));
        assert_eq!(engine.state(&php), ContainerState::Stopped);
    }

    #[tokio::test]
    async fn stop_component_stops_running_and_ignores_missing() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let m = manager(&engine);
        m.stop_component(WebComponent::Proxy, &[], free_ports())
            .await
            .unwrap();
        assert_eq!(engine.calls(), [format!("stop {PROXY_NAME}")]);
        // Bereits gestoppt oder nicht vorhanden: nichts zu tun.
        m.stop_component(WebComponent::Proxy, &[], free_ports())
            .await
            .unwrap();
        m.stop_component(WebComponent::Php("8.3"), &[], free_ports())
            .await
            .unwrap();
        assert_eq!(engine.calls().len(), 1);
    }

    #[tokio::test]
    async fn stop_component_refuses_foreign_container() {
        let mut engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.unmanaged.push(PROXY_NAME.into());
        let err = manager(&engine)
            .stop_component(WebComponent::Proxy, &[], free_ports())
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn restart_component_restarts_running_and_starts_stopped() {
        let php = php_container_name("8.3");
        let engine = FakeEngine::with(&php, ContainerState::Running);
        let m = manager(&engine);
        m.restart_component(WebComponent::Php("8.3"), &[], free_ports())
            .await
            .unwrap();
        assert_eq!(engine.calls(), [format!("restart {php}")]);

        engine.set(&php, ContainerState::Stopped);
        m.restart_component(WebComponent::Php("8.3"), &[], free_ports())
            .await
            .unwrap();
        assert_eq!(engine.calls()[1], format!("start {php}"));
    }

    #[tokio::test]
    async fn container_logs_need_an_existing_managed_container() {
        let engine = FakeEngine::default();
        let err = container_logs(&engine, PROXY_NAME, 50).await.unwrap_err();
        assert!(matches!(err, EngineError::ContainerMissing(_)), "{err:?}");

        let mut engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.unmanaged.push(PROXY_NAME.into());
        let err = container_logs(&engine, PROXY_NAME, 50).await.unwrap_err();
        assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
    }

    #[tokio::test]
    async fn container_logs_clamp_the_requested_lines() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let text = container_logs(&engine, PROXY_NAME, 1_000_000)
            .await
            .unwrap();
        assert_eq!(
            text,
            format!("logs {PROXY_NAME} {}", crate::engine::MAX_LOG_LINES)
        );
    }

    // ---- Fremde Container (ohne Taurigon-Label) -------------------------------

    #[tokio::test]
    async fn foreign_component_is_not_removed() {
        let engine = FakeEngine {
            unmanaged: vec![PROXY_NAME.into()],
            ..FakeEngine::default()
        };
        engine.set(PROXY_NAME, ContainerState::Running);
        let err = manager(&engine)
            .remove_component(WebComponent::Proxy)
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
        assert_eq!(
            err.to_string(),
            "Container „taurigon-proxy“ wurde nicht von Taurigon angelegt und wird nicht verändert."
        );
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
        assert_eq!(engine.state(PROXY_NAME), ContainerState::Running);
    }

    // ---- Proxy-Port-Wechsel inkl. Teilfehler ----------------------------------

    /// WebManager mit eigenem Temp-Verzeichnis (start() schreibt vHosts).
    fn temp_manager(engine: &FakeEngine) -> WebManager<'_> {
        let root = std::env::temp_dir().join("taurigon-test-web");
        WebManager {
            engine,
            projects_root: root.join("www"),
            nginx_conf_dir: root.join("conf.d"),
            certs_dir: root.join("certs"),
            ca_dir: root.join("ca"),
        }
    }

    /// Alte und neue Proxy-Ports: HTTP geändert, HTTPS gleich (alle frei).
    fn two_free_ports() -> (ProxyPorts, ProxyPorts) {
        let (_a, a) = occupy();
        let (_b, b) = occupy();
        let (_c, https) = occupy();
        (ProxyPorts { http: a, https }, ProxyPorts { http: b, https })
    }

    #[tokio::test]
    async fn change_proxy_port_recreates_running_proxy_with_new_port() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let saved = Mutex::new(None);
        temp_manager(&engine)
            .change_proxy_port(&[], old, new, |p| {
                *saved.lock().unwrap() = Some(p);
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(*saved.lock().unwrap(), Some(new));
        assert_eq!(*engine.run_ports.lock().unwrap(), [new.http, new.https]);
        assert_eq!(engine.state(PROXY_NAME), ContainerState::Running);
    }

    #[tokio::test]
    async fn change_proxy_port_save_failure_restarts_with_old_port() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let err = temp_manager(&engine)
            .change_proxy_port(&[], old, new, |_| Err("DB gesperrt".into()))
            .await
            .unwrap_err();
        assert!(err.contains("DB gesperrt"), "{err}");
        assert!(
            err.contains(&format!(
                "Der Port bleibt {}; der Webserver läuft wieder.",
                old.http
            )),
            "{err}"
        );
        assert_eq!(*engine.run_ports.lock().unwrap(), [old.http, old.https]);
        assert_eq!(engine.state(PROXY_NAME), ContainerState::Running);
    }

    #[tokio::test]
    async fn change_proxy_port_remove_failure_keeps_port_and_restarts() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine {
            fail_remove: true,
            ..FakeEngine::default()
        };
        engine.set(PROXY_NAME, ContainerState::Running);
        let saved = Mutex::new(false);
        let err = temp_manager(&engine)
            .change_proxy_port(&[], old, new, |_| {
                *saved.lock().unwrap() = true;
                Ok(())
            })
            .await
            .unwrap_err();
        assert!(
            !*saved.lock().unwrap(),
            "Port darf nicht gespeichert werden"
        );
        assert!(
            err.contains("boom") && err.contains("läuft wieder"),
            "{err}"
        );
        assert!(engine.run_ports.lock().unwrap().is_empty());
        assert_eq!(engine.calls().last(), Some(&format!("start {PROXY_NAME}")));
    }

    #[tokio::test]
    async fn change_proxy_port_reports_stopped_when_restart_fails_too() {
        let (_guard, occupied) = occupy();
        let (_, new) = two_free_ports();
        let old = ProxyPorts {
            http: occupied,
            https: new.https,
        };
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let err = temp_manager(&engine)
            .change_proxy_port(&[], old, new, |_| Err("kaputt".into()))
            .await
            .unwrap_err();
        assert!(
            err.contains(&format!("Der Port bleibt {}", old.http)),
            "{err}"
        );
        assert!(err.contains("ist jetzt gestoppt"), "{err}");
        assert_eq!(engine.state(PROXY_NAME), ContainerState::NotFound);
    }

    #[tokio::test]
    async fn change_proxy_port_without_running_proxy_only_saves() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine::default();
        let saved = Mutex::new(None);
        manager(&engine)
            .change_proxy_port(&[], old, new, |p| {
                *saved.lock().unwrap() = Some(p);
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(*saved.lock().unwrap(), Some(new));
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());

        // Speichern scheitert, Proxy lief nicht → nur Hinweis auf alten Port.
        let err = manager(&engine)
            .change_proxy_port(&[], old, new, |_| Err("kaputt".into()))
            .await
            .unwrap_err();
        assert!(
            err.ends_with(&format!("Der Port bleibt {}.", old.http)),
            "{err}"
        );
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn change_proxy_port_leaves_foreign_proxy_alone() {
        let (old, new) = two_free_ports();
        let engine = FakeEngine {
            unmanaged: vec![PROXY_NAME.into()],
            ..FakeEngine::default()
        };
        engine.set(PROXY_NAME, ContainerState::Stopped);
        let saved = Mutex::new(false);
        let err = temp_manager(&engine)
            .change_proxy_port(&[], old, new, |_| {
                *saved.lock().unwrap() = true;
                Ok(())
            })
            .await
            .unwrap_err();
        assert!(err.contains("nicht von Taurigon angelegt"), "{err}");
        assert!(!*saved.lock().unwrap());
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn change_proxy_https_port_recreates_proxy_and_reports_https_port() {
        let (old, _) = two_free_ports();
        let new = ProxyPorts {
            http: old.http,
            https: free_port(),
        };
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let saved = Mutex::new(None);
        temp_manager(&engine)
            .change_proxy_port(&[], old, new, |p| {
                *saved.lock().unwrap() = Some(p);
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(*saved.lock().unwrap(), Some(new));
        assert_eq!(*engine.run_ports.lock().unwrap(), [new.http, new.https]);

        // Fehlerfall: Meldung nennt den HTTPS-Port.
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let err = temp_manager(&engine)
            .change_proxy_port(&[], old, new, |_| Err("kaputt".into()))
            .await
            .unwrap_err();
        assert!(
            err.contains(&format!("auf {} geändert", new.https))
                && err.contains(&format!("Der Port bleibt {}", old.https)),
            "{err}"
        );
    }

    // ---- HTTPS: Neuerzeugung des Proxys (zusätzliche Abdeckung) ---------------

    #[tokio::test]
    async fn restart_of_outdated_foreign_proxy_is_refused() {
        let mut engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.unmanaged.push(PROXY_NAME.into());
        engine.set_published(PROXY_NAME, &[80]);
        let dir = TempDir::new("restart-foreign-outdated");
        let err = dir
            .manager(&engine)
            .restart_component(WebComponent::Proxy, &[], free_ports())
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
        assert_eq!(engine.state(PROXY_NAME), ContainerState::Running);
    }

    #[tokio::test]
    async fn restart_of_proxy_with_unknown_ports_is_a_plain_restart() {
        // Engine kann die Ports nicht ermitteln (None) → gilt als aktuell.
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let dir = TempDir::new("restart-unknown-ports");
        dir.manager(&engine)
            .restart_component(WebComponent::Proxy, &[], free_ports())
            .await
            .unwrap();
        assert_eq!(engine.calls(), [format!("restart {PROXY_NAME}")]);
    }

    #[tokio::test]
    async fn restart_of_current_proxy_with_https_is_a_plain_restart() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80, 443]);
        let dir = TempDir::new("restart-current");
        dir.manager(&engine)
            .restart_component(WebComponent::Proxy, &[], free_ports())
            .await
            .unwrap();
        assert_eq!(engine.calls(), [format!("restart {PROXY_NAME}")]);
    }

    #[tokio::test]
    async fn apply_https_change_recreates_outdated_running_proxy() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80]);
        let dir = TempDir::new("ssl-outdated");
        let certs = dir.0.join("certs");
        std::fs::create_dir_all(&certs).unwrap();
        std::fs::write(certs.join("site.crt.pem"), "c").unwrap();
        std::fs::write(certs.join("site.key.pem"), "k").unwrap();
        let ports = free_ports();

        dir.manager(&engine)
            .apply_https_change(&[project("site", "static", None)], ports)
            .await
            .unwrap();

        let calls = engine.calls();
        let pos = |c: String| calls.iter().position(|x| *x == c);
        let remove = pos(format!("remove {PROXY_NAME}")).expect("remove fehlt");
        let run = pos(format!("run {PROXY_NAME}")).expect("run fehlt");
        assert!(remove < run, "{calls:?}");
        assert_eq!(*engine.run_ports.lock().unwrap(), [ports.http, ports.https]);
        assert_eq!(engine.state(PROXY_NAME), ContainerState::Running);
        // vHost wurde vor dem Neuerzeugen mit HTTPS geschrieben.
        assert!(dir.vhost("site").contains("listen 443 ssl;"));
    }

    #[tokio::test]
    async fn apply_https_change_never_touches_foreign_proxy() {
        let mut engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.unmanaged.push(PROXY_NAME.into());
        engine.set_published(PROXY_NAME, &[80]);
        let dir = TempDir::new("ssl-foreign");
        let err = dir
            .manager(&engine)
            .apply_https_change(&[project("site", "static", None)], free_ports())
            .await
            .unwrap_err();
        assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
        let calls = engine.calls();
        assert!(
            !calls
                .iter()
                .any(|c| c.starts_with("stop") || c.starts_with("remove") || c.starts_with("run")),
            "{calls:?}"
        );
        assert_eq!(engine.state(PROXY_NAME), ContainerState::Running);
    }

    #[tokio::test]
    async fn stopped_proxy_with_occupied_https_port_is_not_started() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Stopped);
        engine.set_published(PROXY_NAME, &[80, 443]);
        let (_guard, https) = occupy();
        let ports = ProxyPorts {
            http: free_port(),
            https,
        };
        match manager(&engine).ensure_proxy(ports).await {
            Err(EngineError::PortInUse(msg)) => {
                assert!(msg.contains(&https.to_string()), "{msg}");
            }
            other => panic!("PortInUse erwartet, bekam {other:?}"),
        }
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn https_vhost_only_for_project_with_own_cert_files() {
        // „shop“ hat ein Zertifikat, „shop2“ nicht – kein Präfix-Treffer.
        let engine = FakeEngine::default();
        let dir = TempDir::new("ssl-prefix");
        let certs = dir.0.join("certs");
        std::fs::create_dir_all(&certs).unwrap();
        std::fs::write(certs.join("shop.crt.pem"), "c").unwrap();
        std::fs::write(certs.join("shop.key.pem"), "k").unwrap();
        dir.manager(&engine)
            .sync_vhosts(
                &[
                    project("shop", "static", None),
                    project("shop2", "static", None),
                ],
                free_ports(),
            )
            .await
            .unwrap();
        assert!(dir.vhost("shop").contains("listen 443 ssl;"));
        assert!(!dir.vhost("shop2").contains("443"));
    }

    #[tokio::test]
    async fn sync_vhosts_recreates_outdated_running_proxy_instead_of_reload() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80]);
        let dir = TempDir::new("sync-outdated");
        let ports = free_ports();
        dir.manager(&engine)
            .sync_vhosts(&[project("site", "static", None)], ports)
            .await
            .unwrap();
        let calls = engine.calls();
        assert!(!calls.contains(&format!("exec {PROXY_NAME}")), "{calls:?}");
        assert!(calls.contains(&format!("remove {PROXY_NAME}")), "{calls:?}");
        assert!(calls.contains(&format!("run {PROXY_NAME}")), "{calls:?}");
        assert_eq!(*engine.run_ports.lock().unwrap(), [ports.http, ports.https]);
    }

    #[tokio::test]
    async fn reload_recreates_outdated_running_proxy_instead_of_reload() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80]);
        let dir = TempDir::new("reload-outdated");
        let ports = free_ports();
        dir.manager(&engine)
            .reload(&[project("site", "static", None)], ports)
            .await
            .unwrap();
        let calls = engine.calls();
        assert!(!calls.contains(&format!("exec {PROXY_NAME}")), "{calls:?}");
        assert_eq!(
            calls,
            [
                format!("stop {PROXY_NAME}"),
                format!("remove {PROXY_NAME}"),
                format!("run {PROXY_NAME}")
            ]
        );
    }

    #[tokio::test]
    async fn reload_and_sync_keep_current_proxy_and_just_reload() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.set_published(PROXY_NAME, &[80, 443]);
        let dir = TempDir::new("reload-current");
        let m = dir.manager(&engine);
        m.reload(&[], free_ports()).await.unwrap();
        m.sync_vhosts(&[], free_ports()).await.unwrap();
        assert_eq!(
            engine.calls(),
            [format!("exec {PROXY_NAME}"), format!("exec {PROXY_NAME}")]
        );
    }

    #[tokio::test]
    async fn reload_and_sync_never_touch_foreign_outdated_proxy() {
        let mut engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.unmanaged.push(PROXY_NAME.into());
        engine.set_published(PROXY_NAME, &[80]);
        let dir = TempDir::new("reload-foreign");
        let m = dir.manager(&engine);
        for err in [
            m.reload(&[], free_ports()).await.unwrap_err(),
            m.sync_vhosts(&[], free_ports()).await.unwrap_err(),
        ] {
            assert!(matches!(err, EngineError::NotManaged(_)), "{err:?}");
        }
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    /// Laufender PHP-8.6-Container mit dem offiziellen Image.
    fn outdated_php() -> FakeEngine {
        let e = FakeEngine {
            image_missing: true,
            ..FakeEngine::with("taurigon-php86", ContainerState::Running)
        };
        e.images.lock().unwrap().insert(
            "taurigon-php86".into(),
            "docker.io/library/php:8.6-fpm-alpine".into(),
        );
        e
    }

    #[tokio::test]
    async fn outdated_php_is_replaced_only_after_successful_build() {
        let e = outdated_php();
        manager(&e).ensure_php("8.6").await.unwrap();
        assert_eq!(
            e.calls(),
            [
                format!("build {}", php_image("8.6")),
                "stop taurigon-php86".into(),
                "remove taurigon-php86".into(),
                "run taurigon-php86".into(),
            ]
        );

        let e = FakeEngine {
            fail_build: true,
            ..outdated_php()
        };
        assert!(manager(&e).ensure_php("8.6").await.is_err());
        assert_eq!(e.state("taurigon-php86"), ContainerState::Running);
        assert_eq!(e.calls(), [format!("build {}", php_image("8.6"))]);
    }

    #[tokio::test]
    async fn foreign_php_container_is_never_replaced() {
        let e = FakeEngine {
            unmanaged: vec!["taurigon-php86".into()],
            ..outdated_php()
        };
        assert!(manager(&e).ensure_php("8.6").await.is_err());
        assert!(e.calls().is_empty(), "{:?}", e.calls());
    }
}
