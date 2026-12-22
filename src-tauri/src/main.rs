//! # Taurigon – Anwendungs-Einstiegspunkt

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod database;
mod db;
mod engine;
mod ports;
mod projects;
mod services;
mod ssl;
mod state;
mod system;
mod terminal;
mod web;

use state::AppState;
use tauri::{Emitter, Manager};
use terminal::TerminalManager;

/// Anwendungs-Einstiegspunkt.
fn main() {
    // GTK Dark Mode für Linux erzwingen, falls noch nicht gesetzt
    #[cfg(target_os = "linux")]
    std::env::set_var("GTK_THEME", "Adwaita:dark");

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    log::info!("Taurigon startet …");

    tauri::Builder::default()
        .manage(AppState::new())
        .manage(TerminalManager::default())
        .setup(|app| {
            // Fortschritt von Image-Download/-Build ans Frontend melden.
            let handle = app.handle().clone();
            engine::progress::set_sink(move |progress| {
                if let Err(e) = handle.emit("image-progress", progress) {
                    log::warn!("Fortschritt nicht gesendet: {e}");
                }
            });

            // Systeminspektion im Hintergrund vorab anstoßen, ohne den
            // Fensteraufbau zu blockieren.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                handle.state::<AppState>().system_info().await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::cmd_inspect_system,
            commands::cmd_get_engine_preference,
            commands::cmd_set_engine_preference,
            commands::cmd_app_paths,
            commands::cmd_available_shells,
            commands::cmd_ensure_network,
            commands::cmd_list_services,
            commands::cmd_service_status_all,
            commands::cmd_start_service,
            commands::cmd_stop_service,
            commands::cmd_restart_service,
            commands::cmd_remove_service,
            commands::cmd_set_service_port,
            commands::cmd_list_projects,
            commands::cmd_create_project,
            commands::cmd_delete_project,
            commands::cmd_update_project_php,
            commands::cmd_open_project_folder,
            commands::cmd_open_in_editor,
            commands::cmd_start_web,
            commands::cmd_stop_web,
            commands::cmd_web_status,
            commands::cmd_reload_web,
            commands::cmd_open_url,
            commands::cmd_open_repository,
            commands::cmd_proxy_port,
            commands::cmd_set_proxy_port,
            commands::cmd_proxy_https_port,
            commands::cmd_set_proxy_https_port,
            commands::cmd_ssl_status,
            commands::cmd_install_windows_ca,
            commands::cmd_install_nss_ca,
            commands::cmd_php_tools,
            commands::cmd_set_project_php_env,
            commands::cmd_project_shell_command,
            commands::cmd_project_enable_https,
            commands::cmd_project_disable_https,
            commands::cmd_list_web_components,
            commands::cmd_remove_web_component,
            commands::cmd_start_web_component,
            commands::cmd_stop_web_component,
            commands::cmd_restart_web_component,
            commands::cmd_container_logs,
            commands::cmd_php_versions,
            commands::cmd_terminal_open,
            commands::cmd_terminal_write,
            commands::cmd_terminal_resize,
            commands::cmd_terminal_close,
            commands::cmd_db_available,
            commands::cmd_db_list,
            commands::cmd_db_create,
            commands::cmd_db_drop,
            commands::cmd_db_create_user,
        ])
        .run(tauri::generate_context!())
        .expect("Fataler Fehler beim Starten von Taurigon");
}
