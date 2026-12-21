//! # Web-Layer
//!
//! Der [`WebManager`] verwaltet die Web-Infrastruktur:
//! - Nginx-Reverse-Proxy (Standard-Port 8080, änderbar)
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
    is_supported_php_version, php_container_name, php_image, WebComponent, PHP_VERSIONS,
    PROXY_IMAGE, PROXY_NAME,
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
    /// Effektiver Host-Port – nur beim Proxy gesetzt.
    pub host_port: Option<u16>,
    /// Container-Image der Komponente.
    pub image: String,
    /// Anzahl Projekte, die die Komponente nutzen: beim Proxy alle Projekte,
    /// bei PHP-FPM die PHP-Projekte dieser Version.
    pub project_count: usize,
}

/// Default-Server, der unbekannte Domains sauber ablehnt (statt auf den
/// ersten Projekt-vHost zurückzufallen).
const DEFAULT_VHOST: &str = r#"server {
    listen 80 default_server;
    server_name _;
    return 404 "Taurigon: Keine Website fuer diese Domain.\n";
    default_type text/plain;
}
"#;

/// Verwaltet die Web-Infrastruktur über eine Container-Engine.
pub struct WebManager<'a> {
    engine: &'a dyn ContainerEngine,
    /// Host-Verzeichnis mit den Projektdateien.
    projects_root: PathBuf,
    /// Host-Verzeichnis für generierte Nginx-Configs.
    nginx_conf_dir: PathBuf,
}

impl<'a> WebManager<'a> {
    /// Erstellt einen WebManager mit Standard-Verzeichnissen.
    pub fn new(engine: &'a dyn ContainerEngine) -> Self {
        Self {
            engine,
            projects_root: default_projects_root(),
            nginx_conf_dir: default_nginx_conf_dir(),
        }
    }

    /// Startet die Web-Umgebung für die gegebenen Projekte.
    ///
    /// Idempotent: Bereits laufende Container werden nicht neu gestartet.
    ///
    /// # Arguments
    /// * `projects`   - Alle Projekte (für vHosts und PHP-Versionen).
    /// * `proxy_port` - Effektiver Host-Port des Proxys.
    pub async fn start(&self, projects: &[Project], proxy_port: u16) -> EngineResult<()> {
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
        self.ensure_proxy(proxy_port).await?;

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
    /// * `proxy_port` - Effektiver Host-Port des Proxys (für die Anzeige).
    /// * `projects`   - Alle Projekte (für die Nutzungs-Anzahl je Komponente).
    pub async fn components(
        &self,
        proxy_port: u16,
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
                host_port: (component == WebComponent::Proxy).then_some(proxy_port),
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
    /// * `projects`   - Alle Projekte.
    /// * `proxy_port` - Effektiver Host-Port des Proxys.
    pub async fn start_component(
        &self,
        component: WebComponent,
        projects: &[Project],
        proxy_port: u16,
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
                self.ensure_proxy(proxy_port).await?;
                if was_running {
                    self.reload_proxy_if_running().await;
                }
                Ok(())
            }
            WebComponent::Php(version) => {
                self.ensure_php(version).await?;
                self.sync_vhosts(projects).await
            }
        }
    }

    /// Schreibt die vHosts passend zu den laufenden PHP-FPM-Containern neu
    /// und lädt Nginx neu, falls der Proxy läuft (Reload best effort).
    ///
    /// Nötig nach jedem Start/Stopp/Neustart eines einzelnen PHP-FPM, damit
    /// die Projekte auf die richtige Konfiguration (PHP oder 503) zeigen.
    pub async fn sync_vhosts(&self, projects: &[Project]) -> EngineResult<()> {
        self.ensure_dirs();
        let running = self.running_php_versions().await?;
        self.write_all_vhosts(projects, Some(&running))?;
        self.reload_proxy_if_running().await;
        Ok(())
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
    pub async fn stop_component(
        &self,
        component: WebComponent,
        projects: &[Project],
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
                self.sync_vhosts(projects).await?;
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
        proxy_port: u16,
    ) -> EngineResult<()> {
        let name = component.container_name();
        let state = self.engine.container_status(&name).await?.state;
        if state != ContainerState::Running {
            return self.start_component(component, projects, proxy_port).await;
        }

        ensure_managed(self.engine, &name).await?;
        if component == WebComponent::Proxy {
            // Frische vHosts, falls sich seit dem letzten Start etwas geändert hat.
            self.ensure_dirs();
            self.write_all_vhosts(projects, Some(&self.running_php_versions().await?))?;
        }
        self.engine.restart_container(&name).await?;
        if component != WebComponent::Proxy {
            // Die Container-IP kann sich geändert haben → Nginx neu laden.
            self.sync_vhosts(projects).await?;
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

    /// Ändert den Host-Port des Proxys: Proxy-Container entfernen, Port
    /// speichern, und – lief der Proxy vorher – die Web-Umgebung mit neuem
    /// Port erneut starten.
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
    /// * `old_port` - Bisheriger effektiver Proxy-Port.
    /// * `new_port` - Neuer, geprüfter Proxy-Port.
    /// * `save`     - Speichert den Port-Override (synchron, kurz).
    ///
    /// # Errors
    /// Verständliche deutsche Fehlermeldung inkl. Endzustand.
    pub async fn change_proxy_port(
        &self,
        projects: &[Project],
        old_port: u16,
        new_port: u16,
        save: impl FnOnce(u16) -> Result<(), String>,
    ) -> Result<(), String> {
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
            Ok(_) => save(new_port),
            Err(e) => Err(e.to_string()),
        };

        if let Err(e) = changed {
            let outcome = if !was_running {
                format!("Der Port bleibt {old_port}.")
            } else {
                match self.start(projects, old_port).await {
                    Ok(()) => format!("Der Port bleibt {old_port}; der Webserver läuft wieder."),
                    Err(e2) => format!(
                        "Der Port bleibt {old_port}; der Webserver konnte nicht wieder \
                         gestartet werden ({e2}) und ist jetzt gestoppt."
                    ),
                }
            };
            return Err(format!(
                "Der Port des Nginx-Proxys konnte nicht auf {new_port} geändert werden: {e}\n{outcome}"
            ));
        }

        if was_running {
            self.start(projects, new_port).await.map_err(|e| {
                format!(
                    "Port {new_port} wurde gespeichert, aber der Webserver konnte nicht neu \
                     gestartet werden und ist jetzt gestoppt: {e}"
                )
            })?;
        }

        Ok(())
    }

    /// Lädt die vHost-Konfiguration neu (ohne Container-Neustart).
    ///
    /// Schreibt alle vHosts neu, stellt benötigte PHP-FPM-Container sicher
    /// und führt `nginx -s reload` aus – aber **nur**, wenn der Proxy läuft.
    /// Läuft er nicht, passiert nichts (die Configs sind aber geschrieben).
    ///
    /// # Arguments
    /// * `projects` - Aktuelle Projektliste.
    pub async fn reload(&self, projects: &[Project]) -> EngineResult<()> {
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

    /// Stellt den Nginx-Proxy sicher.
    ///
    /// # Arguments
    /// * `port` - Effektiver Host-Port des Proxys.
    async fn ensure_proxy(&self, port: u16) -> EngineResult<()> {
        let conf = self.nginx_conf_dir.to_string_lossy().to_string();
        let www = self.projects_root.to_string_lossy().to_string();

        let spec = ContainerSpec::new(PROXY_NAME, PROXY_IMAGE)
            .with_port(port, 80)
            // conf.d: nur der Proxy nutzt es → privat (:Z).
            .with_volume(conf, "/etc/nginx/conf.d", true)
            // Projektdateien: Proxy + PHP-FPM → geteilt (:z).
            .with_shared_volume(www, "/var/www")
            .with_restart(RestartPolicy::UnlessStopped);

        self.ensure_running(&spec, &WebComponent::Proxy.display_name())
            .await
    }

    /// Stellt einen PHP-FPM-Container für eine Version sicher.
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
            let config = match php_down {
                Some((_, version)) => vhost::generate_php_unavailable(&project.domain, version),
                None => vhost::generate(
                    &project.name,
                    &project.domain,
                    &project.project_type,
                    project.php_version.as_deref(),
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

    #[tokio::test]
    async fn stopped_proxy_on_occupied_port_is_not_started() {
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Stopped);
        let (_guard, port) = occupy();
        match manager(&engine).ensure_proxy(port).await {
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
        let err = manager(&engine).ensure_proxy(port).await.unwrap_err();
        assert!(matches!(err, EngineError::PortInUse(_)), "{err:?}");
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn running_proxy_holding_its_own_port_is_left_alone() {
        // Der eigene, laufende Container belegt den Port – das darf kein
        // „Port belegt“ auslösen.
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let (_guard, port) = occupy();
        manager(&engine).ensure_proxy(port).await.unwrap();
        assert!(engine.calls().is_empty(), "{:?}", engine.calls());
    }

    #[tokio::test]
    async fn new_proxy_is_created_with_effective_port() {
        let engine = FakeEngine::default();
        let port = free_port();
        assert_ne!(port, catalog::PROXY_HTTP_PORT);
        manager(&engine).ensure_proxy(port).await.unwrap();
        assert_eq!(*engine.run_ports.lock().unwrap(), [port]);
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
        let list = manager(&engine).components(9080, &projects).await.unwrap();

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
        assert!(list[1..].iter().all(|c| c.host_port.is_none()));
    }

    // ---- Einzelne Komponenten starten/stoppen/neu starten ---------------------

    #[tokio::test]
    async fn start_php_component_creates_only_that_container() {
        let engine = FakeEngine::default();
        let php = php_container_name("8.3");
        manager(&engine)
            .start_component(WebComponent::Php("8.3"), &[], free_port())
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
            .start_component(WebComponent::Php("8.4"), &[], free_port())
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
            .start_component(WebComponent::Proxy, &projects, free_port())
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
        m.sync_vhosts(&projects).await.unwrap();
        assert!(dir.vhost("shop").contains("return 503"));

        m.start_component(WebComponent::Php("8.2"), &projects, free_port())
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
        m.sync_vhosts(&projects).await.unwrap();
        assert!(dir.vhost("shop").contains("fastcgi_pass"));

        m.stop_component(WebComponent::Php("8.2"), &projects)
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
        m.stop_component(WebComponent::Proxy, &[]).await.unwrap();
        assert_eq!(engine.calls(), [format!("stop {PROXY_NAME}")]);
        // Bereits gestoppt oder nicht vorhanden: nichts zu tun.
        m.stop_component(WebComponent::Proxy, &[]).await.unwrap();
        m.stop_component(WebComponent::Php("8.3"), &[])
            .await
            .unwrap();
        assert_eq!(engine.calls().len(), 1);
    }

    #[tokio::test]
    async fn stop_component_refuses_foreign_container() {
        let mut engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        engine.unmanaged.push(PROXY_NAME.into());
        let err = manager(&engine)
            .stop_component(WebComponent::Proxy, &[])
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
        m.restart_component(WebComponent::Php("8.3"), &[], free_port())
            .await
            .unwrap();
        assert_eq!(engine.calls(), [format!("restart {php}")]);

        engine.set(&php, ContainerState::Stopped);
        m.restart_component(WebComponent::Php("8.3"), &[], free_port())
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
        }
    }

    /// Zwei verschiedene, (sehr wahrscheinlich) freie Ports.
    fn two_free_ports() -> (u16, u16) {
        let (_a, a) = occupy();
        let (_b, b) = occupy();
        (a, b)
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
        assert_eq!(*engine.run_ports.lock().unwrap(), [new]);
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
                "Der Port bleibt {old}; der Webserver läuft wieder."
            )),
            "{err}"
        );
        assert_eq!(*engine.run_ports.lock().unwrap(), [old]);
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
        let (_guard, old) = occupy();
        let (_, new) = two_free_ports();
        let engine = FakeEngine::with(PROXY_NAME, ContainerState::Running);
        let err = temp_manager(&engine)
            .change_proxy_port(&[], old, new, |_| Err("kaputt".into()))
            .await
            .unwrap_err();
        assert!(err.contains(&format!("Der Port bleibt {old}")), "{err}");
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
        assert!(err.ends_with(&format!("Der Port bleibt {old}.")), "{err}");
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
}
