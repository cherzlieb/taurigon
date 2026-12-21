//! # Anwendungs-State
//!
//! Zentraler, von Tauri verwalteter Zustand:
//! - Gecachte [`SystemInfo`] (async Mutex, wird lazy befüllt)
//! - SQLite-Verbindung (sync Mutex, da rusqlite synchron ist)
//! - Sperre für Container-Lebenszyklus-Aktionen (async Mutex)

use std::sync::Mutex as StdMutex;
use std::time::Instant;

use rusqlite::Connection;
use tokio::sync::Mutex;

use crate::system::inspector::{inspect_system, SystemInfo};

/// Der globale, von Tauri verwaltete Anwendungszustand.
pub struct AppState {
    /// Zuletzt ermittelte Systeminfo samt Zeitpunkt, an dem die Inspektion
    /// abgeschlossen wurde. `None`, solange noch keine Inspektion lief.
    /// Async Mutex, da er während der Inspektion über `.await` gehalten
    /// wird – so laufen parallele Aufrufe nie doppelt gleichzeitig.
    info: Mutex<Option<(SystemInfo, Instant)>>,
    /// SQLite-Verbindung (sync Mutex – rusqlite-Operationen sind synchron
    /// und werden nie über einen await-Punkt hinweg gehalten).
    db: StdMutex<Connection>,
    /// Serialisiert alle verändernden Container-Lebenszyklus-Aktionen
    /// (Start/Stopp/Entfernen, Port-Wechsel, Web-Stack). Siehe
    /// [`AppState::lock_ops`].
    ops_lock: Mutex<()>,
}

impl AppState {
    /// Erstellt den State (nur DB-Initialisierung). Die Systeminspektion
    /// ist langsam (`podman info`) und erfolgt lazy beim ersten Zugriff,
    /// damit sie den Fensteraufbau nicht blockiert.
    ///
    /// # Panics
    /// Bricht ab, wenn die Datenbank nicht initialisiert werden kann – ohne
    /// sie ist die App nicht sinnvoll nutzbar.
    pub fn new() -> Self {
        let conn =
            crate::db::open_and_migrate().expect("Datenbank konnte nicht initialisiert werden");

        Self {
            info: Mutex::new(None),
            db: StdMutex::new(conn),
            ops_lock: Mutex::new(()),
        }
    }

    /// Sperrt Container-Lebenszyklus-Aktionen für die Dauer des Guards.
    ///
    /// Jeder verändernde Command hält den Guard über seine **gesamte**
    /// Laufzeit (inkl. Lesen der Ports aus der DB), damit z. B. zwei
    /// parallele Port-Wechsel nicht denselben Port speichern oder ein
    /// „Webserver starten“ den Proxy mitten im Port-Wechsel mit dem alten
    /// Port neu anlegt. Lesende Commands (Listen/Status) sperren nicht.
    ///
    /// **Wichtig:** Nicht verschachteln – ein gesperrter Command darf keinen
    /// anderen gesperrten Command aufrufen (der Mutex ist nicht reentrant).
    pub async fn lock_ops(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.ops_lock.lock().await
    }

    /// Liefert eine Kopie der aktuellen Systeminfo. Beim ersten Aufruf
    /// wird die Inspektion durchgeführt (parallele Aufrufer warten darauf).
    pub async fn system_info(&self) -> SystemInfo {
        let mut guard = self.info.lock().await;
        if let Some((info, _)) = guard.as_ref() {
            return info.clone();
        }
        let fresh = run_inspection().await;
        *guard = Some((fresh.clone(), Instant::now()));
        fresh
    }

    /// Führt eine erneute Systeminspektion durch und speichert das Ergebnis.
    ///
    /// Wurde während des Wartens auf den Lock bereits eine Inspektion
    /// abgeschlossen (z. B. die Vorab-Inspektion beim Start oder ein
    /// paralleler Aufruf), wird deren Ergebnis verwendet statt erneut
    /// zu inspizieren.
    pub async fn refresh_system_info(&self) -> SystemInfo {
        let requested = Instant::now();
        let mut guard = self.info.lock().await;
        if let Some((info, finished)) = guard.as_ref() {
            if *finished >= requested {
                return info.clone();
            }
        }
        let fresh = run_inspection().await;
        *guard = Some((fresh.clone(), Instant::now()));
        fresh
    }

    /// Liefert einen gesperrten Zugriff auf die DB-Verbindung.
    ///
    /// **Wichtig:** Den Guard nicht über `.await`-Punkte hinweg halten.
    pub fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().expect("DB-Mutex ist vergiftet")
    }
}

/// Führt [`inspect_system`] in einem Blocking-Thread aus, damit kein
/// async-Worker durch die synchronen Prozessaufrufe blockiert wird.
async fn run_inspection() -> SystemInfo {
    tauri::async_runtime::spawn_blocking(inspect_system)
        .await
        .expect("Systeminspektion ist abgebrochen")
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
