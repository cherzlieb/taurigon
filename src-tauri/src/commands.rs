//! # Tauri-Commands
//!
//! Die Brücke zwischen Frontend (JavaScript/TypeScript) und Backend (Rust).
//! Enthält nur dünne Wrapper; die Fachlogik liegt in den Modulen.

use tauri::AppHandle;
use tauri::State;

use crate::database::{DatabaseManager, DbKind};
use crate::engine::{create_engine, NETWORK_NAME};
use crate::ports::{self, EffectivePorts, PortTarget};
use crate::projects::model::Project;
use crate::projects::ProjectManager;
use crate::services::catalog::{ServiceInfoDto, ServiceKind};
use crate::services::{ServiceManager, ServiceStatusDto};
use crate::ssl::SslStatusDto;
use crate::state::AppState;
use crate::system::inspector::{ContainerEngineKind, SystemInfoDto};
use crate::system::open::{self, OpenTarget};
use crate::terminal::TerminalManager;
use crate::web::catalog::{php_versions_today, PhpVersionDto, WebComponent};
use crate::web::php_env::{PhpTool, PHP_TOOLS};
use crate::web::{container_of, WebComponentInfo, WebManager};

/// Lädt die effektiven Host-Ports (kurzer, synchroner DB-Zugriff – der
/// Guard wird hier wieder freigegeben, also nie über `.await` gehalten).
fn load_ports(state: &AppState) -> Result<EffectivePorts, String> {
    EffectivePorts::load(&state.db())
}

/// Port-Ziele des Proxys (HTTP + HTTPS).
const PROXY_TARGETS: [PortTarget; 2] = [PortTarget::Proxy, PortTarget::ProxyHttps];

/// Wie [`load_ports`], bricht aber vor einem Start ab, wenn eines der
/// `targets` seinen Port mit einem anderen Taurigon-Ziel teilt (z. B. alter
/// Override auf 8443 nach dem Update, siehe
/// [`EffectivePorts::ensure_no_conflict`]).
fn load_ports_for_start(
    state: &AppState,
    targets: &[PortTarget],
) -> Result<EffectivePorts, String> {
    let ports = load_ports(state)?;
    ports.ensure_no_conflict(targets)?;
    Ok(ports)
}

/// Speichert einen Port-Override (kurzer, synchroner DB-Zugriff).
fn save_port(state: &AppState, target: PortTarget, port: u16) -> Result<(), String> {
    ports::save_override(&state.db(), target, port)
}

// ============================================================================
//  System
// ============================================================================

/// Führt eine (erneute) Systeminspektion durch und liefert das Ergebnis.
#[tauri::command]
pub async fn cmd_inspect_system(state: State<'_, AppState>) -> Result<SystemInfoDto, String> {
    log::debug!("cmd_inspect_system aufgerufen");
    let info = state.refresh_system_info().await;
    Ok(info.into())
}

/// Liefert die gespeicherte Engine-Vorliebe: `"auto"`, `"podman"` oder `"docker"`.
#[tauri::command]
pub fn cmd_get_engine_preference(state: State<'_, AppState>) -> String {
    engine_pref_id(state.engine_preference())
}

/// Speichert die Engine-Vorliebe und inspiziert das System neu.
///
/// Container der jeweils anderen Engine werden nicht übernommen – das
/// Frontend weist darauf hin.
#[tauri::command]
pub async fn cmd_set_engine_preference(
    state: State<'_, AppState>,
    engine: String,
) -> Result<SystemInfoDto, String> {
    let pref = parse_engine_pref(&engine)?;
    // Kein Wechsel mitten in einer Start-/Stopp-Aktion.
    let _ops = state.lock_ops().await;
    state.set_engine_preference(pref)?;
    Ok(state.refresh_system_info().await.into())
}

/// Wandelt die Frontend-Angabe in eine Vorliebe um (`"auto"`/leer = keine).
fn parse_engine_pref(value: &str) -> Result<Option<ContainerEngineKind>, String> {
    match value {
        "" | "auto" => Ok(None),
        other => ContainerEngineKind::parse(other)
            .map(Some)
            .ok_or_else(|| format!("Unbekannte Engine: '{other}'")),
    }
}

/// Gegenstück zu [`parse_engine_pref`].
fn engine_pref_id(pref: Option<ContainerEngineKind>) -> String {
    pref.map_or_else(|| "auto".to_string(), |k| k.to_string())
}

/// Speicherorte der App-Daten (nur zur Anzeige in den Einstellungen).
#[derive(serde::Serialize)]
pub struct AppPathsDto {
    /// Basisverzeichnis der Projektdateien.
    projects: String,
    /// Verzeichnis der generierten Nginx-Configs.
    nginx_conf: String,
    /// SQLite-Datenbankdatei.
    database: String,
}

/// Liefert die Speicherorte der App-Daten.
#[tauri::command]
pub fn cmd_app_paths() -> AppPathsDto {
    let show = |p: std::path::PathBuf| p.to_string_lossy().into_owned();
    AppPathsDto {
        projects: show(crate::projects::default_projects_root()),
        nginx_conf: show(crate::web::default_nginx_conf_dir()),
        database: show(crate::db::db_path()),
    }
}

/// Stellt das gemeinsame Container-Netzwerk sicher.
#[tauri::command]
pub async fn cmd_ensure_network(state: State<'_, AppState>) -> Result<String, String> {
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    engine.ensure_network().await.map_err(|e| e.to_string())?;
    Ok(format!(
        "Netzwerk '{}' ist bereit (Engine: {})",
        NETWORK_NAME,
        engine.kind()
    ))
}

// ============================================================================
//  Dienste
// ============================================================================

/// Liefert die Liste aller verfügbaren Dienste (Metadaten inkl. effektivem
/// Host-Port).
#[tauri::command]
pub fn cmd_list_services(state: State<'_, AppState>) -> Result<Vec<ServiceInfoDto>, String> {
    let ports = load_ports(&state)?;
    Ok(ServiceKind::ALL
        .into_iter()
        .map(|kind| ServiceInfoDto::new(kind, ports.service(kind)))
        .collect())
}

/// Liefert den Laufzeitstatus aller Dienste.
#[tauri::command]
pub async fn cmd_service_status_all(
    state: State<'_, AppState>,
) -> Result<Vec<ServiceStatusDto>, String> {
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let manager = ServiceManager::new(engine.as_ref(), load_ports(&state)?);
    manager.status_all().await.map_err(|e| e.to_string())
}

/// Startet einen Dienst.
#[tauri::command]
pub async fn cmd_start_service(
    state: State<'_, AppState>,
    service_id: String,
) -> Result<(), String> {
    let kind = ServiceKind::from_id(&service_id)
        .ok_or_else(|| format!("Unbekannter Dienst: {service_id}"))?;
    let _ops = state.lock_ops().await;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let ports = load_ports_for_start(&state, &[PortTarget::Service(kind)])?;
    let manager = ServiceManager::new(engine.as_ref(), ports);
    manager.start(kind).await.map_err(|e| e.to_string())
}

/// Stoppt einen Dienst.
#[tauri::command]
pub async fn cmd_stop_service(
    state: State<'_, AppState>,
    service_id: String,
) -> Result<(), String> {
    let kind = ServiceKind::from_id(&service_id)
        .ok_or_else(|| format!("Unbekannter Dienst: {service_id}"))?;
    let _ops = state.lock_ops().await;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let manager = ServiceManager::new(engine.as_ref(), load_ports(&state)?);
    manager.stop(kind).await.map_err(|e| e.to_string())
}

/// Startet einen Dienst neu.
#[tauri::command]
pub async fn cmd_restart_service(
    state: State<'_, AppState>,
    service_id: String,
) -> Result<(), String> {
    let kind = ServiceKind::from_id(&service_id)
        .ok_or_else(|| format!("Unbekannter Dienst: {service_id}"))?;
    let _ops = state.lock_ops().await;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let ports = load_ports_for_start(&state, &[PortTarget::Service(kind)])?;
    let manager = ServiceManager::new(engine.as_ref(), ports);
    manager.restart(kind).await.map_err(|e| e.to_string())
}

/// Entfernt den Container eines Dienstes (optional mit Daten).
#[tauri::command]
pub async fn cmd_remove_service(
    state: State<'_, AppState>,
    service_id: String,
    delete_data: bool,
) -> Result<(), String> {
    let kind = ServiceKind::from_id(&service_id)
        .ok_or_else(|| format!("Unbekannter Dienst: {service_id}"))?;
    let _ops = state.lock_ops().await;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let manager = ServiceManager::new(engine.as_ref(), load_ports(&state)?);
    if delete_data {
        manager
            .remove_with_data(kind)
            .await
            .map_err(|e| e.to_string())
    } else {
        manager.remove(kind).await.map_err(|e| e.to_string())
    }
}

/// Ändert den Host-Port eines Dienstes.
///
/// Ablauf: Port prüfen → Container sauber stoppen/entfernen (Daten bleiben)
/// → Port speichern → lief der Dienst vorher, mit neuem Port neu erzeugen und
/// starten (siehe [`ServiceManager::change_port`], inkl. Wiederherstellung
/// bei Teilfehlern). Gleicher Port wie bisher: nichts zu tun.
///
/// Prüfung und Speichern laufen unter der Lebenszyklus-Sperre, damit zwei
/// parallele Wechsel nicht denselben Port vergeben.
///
/// # Arguments
/// * `service_id` - "mariadb" | "postgres" | "redis".
/// * `port`       - Gewünschter Port (1024–65535).
#[tauri::command]
pub async fn cmd_set_service_port(
    state: State<'_, AppState>,
    service_id: String,
    port: i64,
) -> Result<(), String> {
    let kind = ServiceKind::from_id(&service_id)
        .ok_or_else(|| format!("Unbekannter Dienst: {service_id}"))?;
    let target = PortTarget::Service(kind);
    let _ops = state.lock_ops().await;

    let current = load_ports(&state)?;
    let port = ports::validate_port(target, port, &current, ports::is_port_free)?;
    if port == current.get(target) {
        return Ok(());
    }

    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;

    ServiceManager::new(engine.as_ref(), current)
        .change_port(kind, port, |p| save_port(&state, target, p))
        .await
}

// ============================================================================
//  Projekte
// ============================================================================

/// Listet alle Projekte.
#[tauri::command]
pub fn cmd_list_projects(state: State<'_, AppState>) -> Result<Vec<Project>, String> {
    let conn = state.db();
    let manager = ProjectManager::new(&conn);
    manager.list()
}

/// Legt ein neues Projekt an.
///
/// Es wird automatisch ein Zertifikat der lokalen CA erzeugt (best effort: ein Fehler wird nur geloggt, das Projekt
/// entsteht trotzdem). Die vHosts schreibt danach `cmd_reload_web`.
///
/// Läuft unter der Lebenszyklus-Sperre (Zertifikats-Dateien werden auch von
/// HTTPS an/aus und Projekt-Löschen verändert). Die Sperre ist nicht
/// reentrant – hier wird kein anderer gesperrter Command aufgerufen.
///
/// # Arguments
/// * `name`         - Projektname (wird normalisiert/validiert).
/// * `project_type` - "php" oder "static".
/// * `php_version`  - z. B. "8.3" (nur bei PHP).
#[tauri::command]
pub async fn cmd_create_project(
    state: State<'_, AppState>,
    name: String,
    project_type: String,
    php_version: Option<String>,
) -> Result<Project, String> {
    let _ops = state.lock_ops().await;
    let mut project = {
        let conn = state.db();
        ProjectManager::new(&conn).create(&name, &project_type, php_version)?
    };

    let dir = crate::ssl::default_certs_dir();
    match crate::ssl::ensure_ready()
        .and_then(|ca| crate::ssl::create_cert(&ca, &dir, &project.name))
    {
        Ok(()) => project.https = crate::ssl::has_cert(&dir, &project.name),
        Err(e) => log::warn!(
            "Zertifikat für '{}' konnte nicht erzeugt werden: {e}",
            project.name
        ),
    }
    Ok(project)
}

/// Löscht ein Projekt (optional inkl. Dateien) und räumt den vHost auf.
#[tauri::command]
pub async fn cmd_delete_project(
    state: State<'_, AppState>,
    id: i64,
    delete_files: bool,
) -> Result<(), String> {
    // Fasst den Web-Stack an (vHost + Reload) → Lebenszyklus-Sperre.
    let _ops = state.lock_ops().await;

    // Namen für vHost-Cleanup ermitteln, dann löschen (synchroner DB-Block).
    let name = {
        let conn = state.db();
        let manager = ProjectManager::new(&conn);
        let projects = manager.list()?;
        let name = projects.iter().find(|p| p.id == id).map(|p| p.name.clone());
        manager.delete(id, delete_files)?;
        name
    };

    // vHost + Zertifikat entfernen, Reload (falls Web läuft).
    if let Some(name) = name {
        if let Err(e) = crate::ssl::remove_cert(&crate::ssl::default_certs_dir(), &name) {
            log::warn!("Zertifikat von '{name}' konnte nicht entfernt werden: {e}");
        }
        let remaining = {
            let conn = state.db();
            ProjectManager::new(&conn).list()?
        };
        let info = state.system_info().await;
        let engine = create_engine(&info).map_err(|e| e.to_string())?;
        let web = WebManager::new(engine.as_ref());
        let _ = web.remove_vhost(&name, &remaining).await;
        if let Err(e) = web.remove_php(&name).await {
            log::warn!("PHP-Container von '{name}' nicht entfernt: {e}");
        }
    }

    Ok(())
}

/// Ändert die PHP-Version eines Projekts und lädt die Web-Konfiguration neu.
///
/// Läuft der Proxy, wird bei Bedarf der PHP-FPM-Container der neuen Version
/// angelegt/gestartet und Nginx neu geladen; sonst greift die Änderung beim
/// nächsten Start des Web-Stacks.
///
/// # Arguments
/// * `id`          - Projekt-ID.
/// * `php_version` - Neue Version, z. B. "8.4" (Allowlist-geprüft).
#[tauri::command]
pub async fn cmd_update_project_php(
    state: State<'_, AppState>,
    id: i64,
    php_version: String,
) -> Result<(), String> {
    // Berührt vHost + PHP-FPM-Container → Lebenszyklus-Sperre.
    let _ops = state.lock_ops().await;
    let projects = {
        let conn = state.db();
        let manager = ProjectManager::new(&conn);
        manager.set_php_version(id, &php_version)?;
        manager.list()?
    };
    let proxy_ports = load_ports_for_start(&state, &PROXY_TARGETS)
        .map_err(|e| format!("Die Version wurde gespeichert, die Web-Konfiguration konnte aber nicht neu geladen werden: {e}"))?
        .proxy_ports();
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    WebManager::new(engine.as_ref())
        .reload(&projects, proxy_ports, None)
        .await
        .map_err(|e| format!("Die Version wurde gespeichert, die Web-Konfiguration konnte aber nicht neu geladen werden: {e}"))
}

/// Aktiviert HTTPS für ein Projekt: erzeugt das Zertifikat, schreibt
/// die vHosts neu und lädt den Proxy neu, falls er läuft (ein alter Proxy
/// ohne HTTPS-Mapping wird dabei neu erzeugt).
///
/// # Arguments
/// * `name` - Projektname (validiert).
///
/// # Returns
/// Das aktualisierte Projekt (`https = true`).
///
/// # Errors
/// Verständliche deutsche Meldung, z. B. wenn die lokale CA defekt ist.
#[tauri::command]
pub async fn cmd_project_enable_https(
    state: State<'_, AppState>,
    name: String,
) -> Result<Project, String> {
    find_project(&state, &name)?;
    let ca = crate::ssl::ensure_ready()?;

    // Zertifikat + vHosts + Proxy → Lebenszyklus-Sperre.
    let _ops = state.lock_ops().await;
    crate::ssl::create_cert(&ca, &crate::ssl::default_certs_dir(), &name)?;
    apply_https_change(&state, "Das Zertifikat wurde erstellt").await?;
    find_project(&state, &name)
}

/// Deaktiviert HTTPS für ein Projekt: löscht Zertifikat und Schlüssel,
/// schreibt die vHosts neu und lädt den Proxy neu, falls er läuft.
///
/// # Arguments
/// * `name` - Projektname (validiert).
///
/// # Returns
/// Das aktualisierte Projekt (`https = false`).
#[tauri::command]
pub async fn cmd_project_disable_https(
    state: State<'_, AppState>,
    name: String,
) -> Result<Project, String> {
    find_project(&state, &name)?;
    let _ops = state.lock_ops().await;
    // Erst löschen, dann vHosts schreiben: sie prüfen, ob die Dateien da sind.
    crate::ssl::remove_cert(&crate::ssl::default_certs_dir(), &name)?;
    apply_https_change(&state, "Das Zertifikat wurde entfernt").await?;
    find_project(&state, &name)
}

/// Sucht ein Projekt per Name (kurzer, synchroner DB-Zugriff).
fn find_project(state: &AppState, name: &str) -> Result<Project, String> {
    let conn = state.db();
    ProjectManager::new(&conn).find_by_name(name)
}

/// Übernimmt eine Zertifikatsänderung in den Web-Stack (vHosts schreiben,
/// Proxy neu laden, falls er läuft). Ohne Container-Engine kann kein Proxy
/// laufen – dann gibt es nichts neu zu laden (die vHosts entstehen beim
/// nächsten Start). Der Aufrufer hält die Lebenszyklus-Sperre.
///
/// # Arguments
/// * `done` - Was bereits erledigt ist (Anfang der Fehlermeldung).
async fn apply_https_change(state: &AppState, done: &str) -> Result<(), String> {
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    let proxy_ports = load_ports_for_start(state, &PROXY_TARGETS)
        .map_err(|e| {
            format!("{done}, die Web-Konfiguration konnte aber nicht neu geladen werden: {e}")
        })?
        .proxy_ports();
    let info = state.system_info().await;
    let engine = match create_engine(&info) {
        Ok(engine) => engine,
        Err(e) => {
            log::info!("Keine Container-Engine, Proxy wird nicht neu geladen: {e}");
            return Ok(());
        }
    };
    WebManager::new(engine.as_ref())
        .apply_https_change(&projects, proxy_ports)
        .await
        .map_err(|e| {
            format!("{done}, die Web-Konfiguration konnte aber nicht neu geladen werden: {e}")
        })
}

/// Liefert den Status der lokalen CA (legt sie beim ersten Mal an).
///
/// Unter WSL wird zusätzlich geprüft, ob die CA im Windows-Trust-Store steht
/// (`certutil.exe`, zwischengespeichert). `refresh = true` erzwingt eine
/// neue Prüfung (z. B. nach manuellem Eintragen der CA);
/// ohne Argument wird der Zwischenspeicher genutzt.
#[tauri::command]
pub async fn cmd_ssl_status(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<SslStatusDto, String> {
    let distro = state.system_info().await.distro;
    Ok(crate::ssl::status(distro, refresh.unwrap_or(false)).await)
}

/// Trägt die CA ohne Root in die NSS-Datenbanken (Chrome/Firefox unter
/// Linux) ein.
///
/// # Returns
/// Den neu geprüften SSL-Status.
///
/// # Errors
/// Verständliche deutsche Meldung, z. B. wenn `certutil` fehlt.
#[tauri::command]
pub async fn cmd_install_nss_ca(state: State<'_, AppState>) -> Result<SslStatusDto, String> {
    crate::ssl::install_nss_ca().await?;
    cmd_ssl_status(state, None).await
}

/// Trägt die CA unter WSL in den Windows-Trust-Store des aktuellen
/// Windows-Benutzers ein (`certutil.exe -user -addstore Root <Pfad>`, direkt
/// ohne Shell). Windows zeigt dazu einen Bestätigungsdialog; gewartet wird
/// bis zu 120 s.
///
/// # Returns
/// Den neu geprüften SSL-Status.
///
/// # Errors
/// Verständliche deutsche Meldung, z. B. wenn der Dialog abgebrochen wurde
/// oder die CA nicht vertrauenswürdig ist (siehe
/// `windows_ca_blocked_reason`).
#[tauri::command]
pub async fn cmd_install_windows_ca(state: State<'_, AppState>) -> Result<SslStatusDto, String> {
    crate::ssl::install_windows_ca().await?;
    cmd_ssl_status(state, Some(true)).await
}

/// Öffnet das Verzeichnis eines Projekts im Dateimanager (via `xdg-open`,
/// siehe [`crate::system::open`]; unter WSL öffnen die xdg-utils den
/// Windows-Explorer).
///
/// Der Pfad kommt aus der Projektdatenbank, nicht vom Frontend – so lässt
/// sich darüber kein beliebiger Pfad öffnen.
#[tauri::command]
pub async fn cmd_open_project_folder(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    let path = {
        let conn = state.db();
        ProjectManager::new(&conn)
            .list()?
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.path)
            .ok_or_else(|| "Das Projekt wurde nicht gefunden.".to_string())?
    };
    if !std::path::Path::new(&path).is_dir() {
        return Err(format!("Das Projektverzeichnis existiert nicht: {path}"));
    }
    open::open(OpenTarget::Folder(path.into())).await
}

// ============================================================================
//  Editor
// ============================================================================

/// Öffnet einen Pfad im konfigurierten Editor.
///
/// Der `editor_command` ist ein Template: enthält er `{path}`, wird dieser
/// ersetzt; andernfalls wird der Pfad angehängt.
///
/// # Beispiele
/// - `"code {path}"`        → `code /pfad/zum/projekt`
/// - `"code"`               → `code /pfad/zum/projekt`
/// - `"kitty nvim {path}"`  → Terminal-Editor in kitty
///
/// # Hinweis
/// GUI-Editoren (code, subl, zed …) starten direkt. Terminal-Editoren
/// (vim/nano) benötigen einen Terminal-Wrapper (z. B. `kitty nvim {path}`)
/// oder später das integrierte Terminal.
#[tauri::command]
pub fn cmd_open_in_editor(path: String, editor_command: String) -> Result<(), String> {
    let cmd = editor_command.trim();
    if cmd.is_empty() {
        return Err("Kein Editor konfiguriert (siehe Einstellungen).".into());
    }

    let full = if cmd.contains("{path}") {
        cmd.replace("{path}", &path)
    } else {
        format!("{cmd} {path}")
    };

    let mut parts = full.split_whitespace();
    let program = parts.next().ok_or("Ungültiger Editor-Befehl")?;
    let args: Vec<&str> = parts.collect();

    std::process::Command::new(program)
        .args(&args)
        .spawn()
        .map_err(|e| format!("Editor konnte nicht gestartet werden: {e}"))?;

    Ok(())
}

// ============================================================================
//  Web-Layer (Proxy + PHP-FPM)
// ============================================================================

/// Startet die Web-Umgebung (Proxy + benötigte PHP-FPM + vHosts).
#[tauri::command]
pub async fn cmd_start_web(state: State<'_, AppState>) -> Result<(), String> {
    let _ops = state.lock_ops().await;

    // Projekte holen (kurzer, synchroner DB-Zugriff).
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };

    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let proxy_ports = load_ports_for_start(&state, &PROXY_TARGETS)?.proxy_ports();
    let web = WebManager::new(engine.as_ref());
    web.start(&projects, proxy_ports)
        .await
        .map_err(|e| e.to_string())
}

/// Stoppt die Web-Umgebung (Proxy + alle PHP-FPM).
#[tauri::command]
pub async fn cmd_stop_web(state: State<'_, AppState>) -> Result<(), String> {
    let _ops = state.lock_ops().await;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let web = WebManager::new(engine.as_ref());
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    web.stop(&projects).await.map_err(|e| e.to_string())
}

/// Liefert, ob der Web-Proxy läuft.
#[tauri::command]
pub async fn cmd_web_status(state: State<'_, AppState>) -> Result<bool, String> {
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let web = WebManager::new(engine.as_ref());
    web.is_running().await.map_err(|e| e.to_string())
}

/// Lädt die vHost-Konfiguration neu (nach Projekt-Änderungen).
#[tauri::command]
pub async fn cmd_reload_web(
    state: State<'_, AppState>,
    created: Option<String>,
) -> Result<(), String> {
    // Kann PHP-FPM-Container anlegen → Lebenszyklus-Sperre.
    let _ops = state.lock_ops().await;
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    let proxy_ports = load_ports_for_start(&state, &PROXY_TARGETS)?.proxy_ports();
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let web = WebManager::new(engine.as_ref());
    web.reload(&projects, proxy_ports, created.as_deref())
        .await
        .map_err(|e| e.to_string())
}

/// Liefert die je Projekt ankreuzbaren Tools der PHP-Umgebung.
#[tauri::command]
pub fn cmd_php_tools() -> Vec<PhpTool> {
    PHP_TOOLS.to_vec()
}

/// Speichert die PHP-Umgebung eines Projekts, baut das Image und ersetzt den
/// Container, falls der Webserver läuft.
///
/// # Arguments
/// * `name`  - Projektname.
/// * `tools` - Kennungen aus [`PHP_TOOLS`].
/// * `extra` - Eigene Containerfile-Zeilen (ohne `FROM`).
///
/// # Returns
/// Das aktualisierte Projekt.
///
/// # Errors
/// Ungültige Eingabe oder Bau-Fehler. Bei einem Bau-Fehler ist die Eingabe
/// gespeichert und der bisherige Container läuft weiter.
#[tauri::command]
pub async fn cmd_set_project_php_env(
    state: State<'_, AppState>,
    name: String,
    tools: Vec<String>,
    extra: String,
) -> Result<Project, String> {
    let _ops = state.lock_ops().await;
    let projects = {
        let conn = state.db();
        let manager = ProjectManager::new(&conn);
        manager.set_php_env(&name, &tools, &extra)?;
        manager.list()?
    };
    let proxy_ports = load_ports_for_start(&state, &PROXY_TARGETS)?.proxy_ports();
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    WebManager::new(engine.as_ref())
        .apply_php_env(&name, &projects, proxy_ports)
        .await
        .map_err(|e| format!("Gespeichert, aber nicht gebaut: {e}"))?;
    find_project(&state, &name)
}

/// Liefert den Befehl für eine Shell im PHP-Container eines Projekts (das
/// Frontend führt ihn im Terminal-Dock aus).
///
/// # Errors
/// Projekt unbekannt oder Container läuft nicht.
#[tauri::command]
pub async fn cmd_project_shell_command(
    state: State<'_, AppState>,
    name: String,
) -> Result<String, String> {
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    WebManager::new(engine.as_ref())
        .shell_command(&name, &projects)
        .await
        .map_err(|e| e.to_string())
}

/// Öffnet eine URL im Standardbrowser (via `xdg-open`, siehe
/// [`crate::system::open`]; unter WSL öffnen die xdg-utils den
/// Windows-Standardbrowser).
///
/// Nur Web-URLs ([`open::validate_url`]): verhindert, dass lokale Dateien
/// oder andere Schemata (file:, Desktop-Dateien …) geöffnet werden oder
/// `-…` als Option gelesen wird. Scheitert das Öffnen, kommt eine
/// verständliche Meldung (statt still nichts zu tun).
#[tauri::command]
pub async fn cmd_open_url(url: String) -> Result<(), String> {
    open::validate_url(&url)?;
    open::open(OpenTarget::Url(url)).await
}

/// Öffnet das Repository im Browser. Die Adresse steht fest, damit
/// [`cmd_open_url`] auf lokale Ziele beschränkt bleiben kann.
#[tauri::command]
pub async fn cmd_open_repository() -> Result<(), String> {
    open::open(OpenTarget::Url(REPOSITORY_URL.to_string())).await
}

const REPOSITORY_URL: &str = "https://github.com/cherzlieb/taurigon";

/// Liefert den effektiven Proxy-HTTP-Port (für die URL-Konstruktion im
/// Frontend).
#[tauri::command]
pub fn cmd_proxy_port(state: State<'_, AppState>) -> Result<u16, String> {
    Ok(load_ports(&state)?.proxy())
}

/// Liefert den effektiven HTTPS-Port des Proxys (für `https://`-URLs im
/// Frontend).
#[tauri::command]
pub fn cmd_proxy_https_port(state: State<'_, AppState>) -> Result<u16, String> {
    Ok(load_ports(&state)?.proxy_https())
}

/// Ändert den Host-Port des Nginx-Proxys (HTTP).
///
/// Ablauf: Port prüfen → Proxy-Container entfernen → Port speichern → lief
/// der Proxy vorher, Web-Umgebung mit neuem Port erneut starten (siehe
/// [`WebManager::change_proxy_port`], inkl. Wiederherstellung bei
/// Teilfehlern). Gleicher Port wie bisher: nichts zu tun.
///
/// Läuft komplett unter der Lebenszyklus-Sperre, damit z. B. ein paralleles
/// „Webserver starten“ den Proxy nicht mit dem alten Port neu anlegt.
///
/// # Arguments
/// * `port` - Gewünschter Port (1024–65535).
#[tauri::command]
pub async fn cmd_set_proxy_port(state: State<'_, AppState>, port: i64) -> Result<(), String> {
    set_proxy_port(&state, PortTarget::Proxy, port).await
}

/// Ändert den HTTPS-Host-Port des Nginx-Proxys (Schlüssel `proxy_https`),
/// Ablauf wie [`cmd_set_proxy_port`].
///
/// # Arguments
/// * `port` - Gewünschter Port (1024–65535).
#[tauri::command]
pub async fn cmd_set_proxy_https_port(state: State<'_, AppState>, port: i64) -> Result<(), String> {
    set_proxy_port(&state, PortTarget::ProxyHttps, port).await
}

/// Gemeinsamer Ablauf für [`cmd_set_proxy_port`] und
/// [`cmd_set_proxy_https_port`].
async fn set_proxy_port(state: &AppState, target: PortTarget, port: i64) -> Result<(), String> {
    let _ops = state.lock_ops().await;

    let current = load_ports(state)?;
    let port = ports::validate_port(target, port, &current, ports::is_port_free)?;
    if port == current.get(target) {
        return Ok(());
    }

    // Projekte für den Neustart vorab holen (kurzer, synchroner DB-Zugriff).
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };

    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let old = current.proxy_ports();
    let new = current.with(target, port).proxy_ports();
    WebManager::new(engine.as_ref())
        .change_proxy_port(&projects, old, new, |_| save_port(state, target, port))
        .await
}

/// Listet alle Web-Komponenten (Proxy + PHP-FPM) mit Status.
#[tauri::command]
pub async fn cmd_list_web_components(
    state: State<'_, AppState>,
) -> Result<Vec<WebComponentInfo>, String> {
    let proxy_ports = load_ports(&state)?.proxy_ports();
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let web = WebManager::new(engine.as_ref());
    web.components(proxy_ports, &projects)
        .await
        .map_err(|e| e.to_string())
}

/// Parst die Kennung einer Web-Komponente.
fn parse_web_component(id: &str) -> Result<WebComponent, String> {
    WebComponent::from_id(id).ok_or_else(|| format!("Unbekannte Web-Komponente: {id}"))
}

/// Startet eine einzelne Web-Komponente (legt den Container bei Bedarf an).
///
/// # Arguments
/// * `id` - "proxy" oder "php-<projekt>", siehe [`WebComponent::from_id`].
#[tauri::command]
pub async fn cmd_start_web_component(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let component = parse_web_component(&id)?;
    let _ops = state.lock_ops().await;
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    let proxy_ports = load_ports_for_start(&state, &PROXY_TARGETS)?.proxy_ports();
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    WebManager::new(engine.as_ref())
        .start_component(component, &projects, proxy_ports)
        .await
        .map_err(|e| e.to_string())
}

/// Stoppt eine einzelne Web-Komponente (Container bleibt erhalten).
#[tauri::command]
pub async fn cmd_stop_web_component(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let component = parse_web_component(&id)?;
    let _ops = state.lock_ops().await;
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    // Stoppen nicht an Port-Kollisionen scheitern lassen (ungeprüft laden).
    let proxy_ports = load_ports(&state)?.proxy_ports();
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    WebManager::new(engine.as_ref())
        .stop_component(component, &projects, proxy_ports)
        .await
        .map_err(|e| e.to_string())
}

/// Startet eine einzelne Web-Komponente neu (oder startet sie, falls sie
/// nicht läuft).
#[tauri::command]
pub async fn cmd_restart_web_component(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let component = parse_web_component(&id)?;
    let _ops = state.lock_ops().await;
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    let proxy_ports = load_ports_for_start(&state, &PROXY_TARGETS)?.proxy_ports();
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    WebManager::new(engine.as_ref())
        .restart_component(component, &projects, proxy_ports)
        .await
        .map_err(|e| e.to_string())
}

/// Liefert die letzten Log-Zeilen eines Containers.
///
/// # Arguments
/// * `id`   - Dienst-Kennung ("mariadb", "postgres", "redis") oder Web-Komponente
///   ("proxy", "php83", …). Beliebige Container-Namen sind nicht möglich.
/// * `tail` - Anzahl der letzten Zeilen (begrenzt auf
///   [`crate::engine::MAX_LOG_LINES`]).
#[tauri::command]
pub async fn cmd_container_logs(
    state: State<'_, AppState>,
    id: String,
    tail: u32,
) -> Result<String, String> {
    let name = if let Some(kind) = ServiceKind::from_id(&id) {
        kind.container_name()
    } else {
        let component = parse_web_component(&id)?;
        let projects = {
            let conn = state.db();
            ProjectManager::new(&conn).list()?
        };
        container_of(&component, &projects).map_err(|e| e.to_string())?
    };
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    crate::engine::container_logs(engine.as_ref(), &name, tail)
        .await
        .map_err(|e| e.to_string())
}

/// Liefert die angebotenen PHP-Versionen (neueste zuerst) mit
/// Standard-Kennzeichnung, Support-Ende und Veraltet-Status.
#[tauri::command]
pub fn cmd_php_versions() -> Vec<PhpVersionDto> {
    php_versions_today()
}

/// Entfernt den Container einer Web-Komponente (Konfiguration und
/// Projektdateien bleiben erhalten). Nicht vorhanden → kein Fehler.
///
/// # Arguments
/// * `id` - "proxy" oder "php-<projekt>", siehe [`WebComponent::from_id`].
#[tauri::command]
pub async fn cmd_remove_web_component(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    let component =
        WebComponent::from_id(&id).ok_or_else(|| format!("Unbekannte Web-Komponente: {id}"))?;
    let _ops = state.lock_ops().await;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let web = WebManager::new(engine.as_ref());
    let is_php = matches!(component, WebComponent::Php(_));
    let projects = {
        let conn = state.db();
        ProjectManager::new(&conn).list()?
    };
    web.remove_component(component, &projects)
        .await
        .map_err(|e| e.to_string())?;
    // Ohne PHP-FPM zeigen dessen Projekte eine 503-Seite (best effort).
    if is_php {
        let proxy_ports = load_ports(&state)?.proxy_ports();
        let _ = web.sync_vhosts(&projects, proxy_ports).await;
    }
    Ok(())
}

// ============================================================================
//  Terminal
// ============================================================================

/// Öffnet eine Terminal-Session.
///
/// * `cwd` leer → Home-Verzeichnis, sonst ein existierendes Verzeichnis.
/// * `shell` leer → `$SHELL` (Fallback `/bin/bash`); andernfalls muss sie
///   in [`cmd_available_shells`] vorkommen.
#[tauri::command]
pub fn cmd_terminal_open(
    app: AppHandle,
    terminal: State<'_, TerminalManager>,
    session_id: String,
    cwd: String,
    shell: Option<String>,
) -> Result<(), String> {
    let shell = crate::terminal::resolve_shell(shell.as_deref())?;
    let cwd = crate::terminal::resolve_cwd(&cwd)?;
    log::info!("cmd_terminal_open: shell={shell}, cwd={cwd}");
    terminal.open(app, session_id, &cwd, &shell)
}

/// Liefert die auf diesem System nutzbaren Shells.
#[tauri::command]
pub fn cmd_available_shells() -> Vec<String> {
    crate::terminal::available_shells()
}

/// Sendet Eingabedaten an eine Terminal-Session.
#[tauri::command]
pub fn cmd_terminal_write(
    terminal: State<'_, TerminalManager>,
    session_id: String,
    data: String,
) -> Result<(), String> {
    terminal.write(&session_id, &data)
}

/// Passt die Größe einer Terminal-Session an.
#[tauri::command]
pub fn cmd_terminal_resize(
    terminal: State<'_, TerminalManager>,
    session_id: String,
    rows: u16,
    cols: u16,
) -> Result<(), String> {
    terminal.resize(&session_id, rows, cols)
}

/// Schließt eine Terminal-Session.
#[tauri::command]
pub fn cmd_terminal_close(
    terminal: State<'_, TerminalManager>,
    session_id: String,
) -> Result<(), String> {
    terminal.close(&session_id)
}

// ============================================================================
//  Datenbanken
// ============================================================================

/// Prüft, ob ein DB-Dienst läuft.
#[tauri::command]
pub async fn cmd_db_available(state: State<'_, AppState>, kind: String) -> Result<bool, String> {
    let db_kind = DbKind::from_id(&kind).ok_or_else(|| format!("Unbekannt: {kind}"))?;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let mgr = DatabaseManager::new(engine.as_ref());
    mgr.is_available(db_kind).await.map_err(|e| e.to_string())
}

/// Listet die Benutzer-Datenbanken eines Dienstes.
#[tauri::command]
pub async fn cmd_db_list(
    state: State<'_, AppState>,
    kind: String,
) -> Result<Vec<crate::database::DatabaseInfo>, String> {
    let db_kind = DbKind::from_id(&kind).ok_or_else(|| format!("Unbekannt: {kind}"))?;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let mgr = DatabaseManager::new(engine.as_ref());
    mgr.list(db_kind).await.map_err(|e| e.to_string())
}

/// Legt eine neue Datenbank an.
#[tauri::command]
pub async fn cmd_db_create(
    state: State<'_, AppState>,
    kind: String,
    name: String,
) -> Result<(), String> {
    let db_kind = DbKind::from_id(&kind).ok_or_else(|| format!("Unbekannt: {kind}"))?;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let mgr = DatabaseManager::new(engine.as_ref());
    mgr.create_database(db_kind, &name)
        .await
        .map_err(|e| e.to_string())
}

/// Löscht eine Datenbank.
#[tauri::command]
pub async fn cmd_db_drop(
    state: State<'_, AppState>,
    kind: String,
    name: String,
) -> Result<(), String> {
    let db_kind = DbKind::from_id(&kind).ok_or_else(|| format!("Unbekannt: {kind}"))?;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let mgr = DatabaseManager::new(engine.as_ref());
    mgr.drop_database(db_kind, &name)
        .await
        .map_err(|e| e.to_string())
}

/// Legt einen Benutzer an und gewährt Rechte auf eine Datenbank.
#[tauri::command]
pub async fn cmd_db_create_user(
    state: State<'_, AppState>,
    kind: String,
    database: String,
    user: String,
    password: String,
) -> Result<(), String> {
    let db_kind = DbKind::from_id(&kind).ok_or_else(|| format!("Unbekannt: {kind}"))?;
    let info = state.system_info().await;
    let engine = create_engine(&info).map_err(|e| e.to_string())?;
    let mgr = DatabaseManager::new(engine.as_ref());
    mgr.create_user(db_kind, &database, &user, &password)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_preference_roundtrip() {
        assert_eq!(parse_engine_pref("auto").unwrap(), None);
        assert_eq!(parse_engine_pref("").unwrap(), None);
        assert_eq!(
            parse_engine_pref("docker").unwrap(),
            Some(ContainerEngineKind::Docker)
        );
        assert_eq!(engine_pref_id(None), "auto");
        assert_eq!(engine_pref_id(Some(ContainerEngineKind::Podman)), "podman");
    }

    #[test]
    fn engine_preference_rejects_unknown() {
        assert!(parse_engine_pref("lxc").is_err());
        assert!(parse_engine_pref("Docker; rm").is_err());
    }
}
