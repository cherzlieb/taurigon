//! # Services-Modul
//!
//! Der [`ServiceManager`] verbindet den [`crate::engine`]-Layer mit dem
//! [`catalog`]: Er startet, stoppt und überwacht die vordefinierten Dienste
//! (MariaDB, PostgreSQL, Redis).
//!
//! ## Ablauf beim Starten (Ansatz A – synchron)
//! 1. Netzwerk sicherstellen
//! 2. Image lokal vorhanden? Falls nein → pullen
//! 3. Persistenz-Verzeichnis anlegen
//! 4. Container-Status prüfen:
//!    - läuft bereits → nichts tun
//!    - existiert, gestoppt → `start`
//!    - existiert nicht → `run` (neu erstellen)

pub mod catalog;

use std::path::PathBuf;

use serde::Serialize;

use crate::engine::{ensure_managed, ContainerEngine, ContainerState, EngineResult};
use crate::ports::{self, EffectivePorts, PortTarget};
use catalog::ServiceKind;

/// Laufzeitstatus eines Dienstes – wird ans Frontend geliefert.
#[derive(Debug, Serialize)]
pub struct ServiceStatusDto {
    /// Dienst-Kennung (z. B. "mariadb").
    pub id: String,
    /// "running" | "stopped" | "not_found"
    pub state: String,
    /// Effektiver Host-Port des Dienstes.
    pub host_port: u16,
}

/// Verwaltet die vordefinierten Dienste über eine Container-Engine.
///
/// Hält eine Referenz auf die (boxed) Engine, das Datenwurzel-Verzeichnis
/// für Persistenz und die effektiven Host-Ports.
pub struct ServiceManager<'a> {
    /// Die zu verwendende Container-Engine (Podman/Docker).
    engine: &'a dyn ContainerEngine,
    /// Basisverzeichnis für persistente Daten.
    data_root: PathBuf,
    /// Effektive Host-Ports (Standard oder Nutzer-Override).
    ports: EffectivePorts,
}

impl<'a> ServiceManager<'a> {
    /// Erstellt einen ServiceManager.
    ///
    /// # Arguments
    /// * `engine` - Referenz auf die aktive Container-Engine.
    /// * `ports`  - Effektive Host-Ports (siehe [`EffectivePorts::load`]).
    pub fn new(engine: &'a dyn ContainerEngine, ports: EffectivePorts) -> Self {
        Self {
            engine,
            data_root: default_data_root(),
            ports,
        }
    }

    /// Ersetzt das Datenwurzel-Verzeichnis (nur Tests: nichts im echten
    /// Datenverzeichnis anlegen).
    #[cfg(test)]
    pub(crate) fn with_data_root(mut self, data_root: PathBuf) -> Self {
        self.data_root = data_root;
        self
    }

    /// Prüft vor dem Start, ob der Host-Port des Dienstes frei ist.
    fn ensure_port_free(&self, kind: ServiceKind) -> EngineResult<()> {
        ports::ensure_free(kind.display_name(), self.ports.service(kind))
    }

    /// Startet einen Dienst (Ansatz A: pullt Image bei Bedarf synchron).
    ///
    /// Idempotent: Ein bereits laufender Dienst führt zu keinem Fehler.
    ///
    /// # Arguments
    /// * `kind` - Welcher Dienst gestartet werden soll.
    ///
    /// # Errors
    /// Gibt Engine-Fehler weiter (z. B. Pull fehlgeschlagen, Port belegt).
    pub async fn start(&self, kind: ServiceKind) -> EngineResult<()> {
        // 1. Netzwerk sicherstellen.
        self.engine.ensure_network().await?;

        let name = kind.container_name();

        // 2. Aktuellen Status prüfen.
        let status = self.engine.container_status(&name).await?;

        match status.state {
            // Läuft schon → nichts zu tun.
            ContainerState::Running => Ok(()),

            // Existiert, ist gestoppt → einfach starten.
            ContainerState::Stopped => {
                self.ensure_port_free(kind)?;
                self.engine.start_container(&name).await
            }

            // Existiert nicht → neu erstellen.
            ContainerState::NotFound => {
                // Port vor dem (evtl. langsamen) Pull prüfen.
                self.ensure_port_free(kind)?;

                // 2a. Image vorhanden? Sonst pullen.
                let image = kind.image();
                if !self.engine.image_exists(image).await? {
                    log::info!("Pulle Image {image} …");
                    self.engine.pull_image(image).await?;
                }

                // 2b. Persistenz-Verzeichnis anlegen.
                let volume_dir = self.data_root.join(kind.id());
                if let Err(e) = std::fs::create_dir_all(&volume_dir) {
                    log::warn!("Konnte Volume-Verzeichnis nicht anlegen: {e}");
                }

                // 2c. Container erstellen und starten.
                let spec = kind.build_spec(&self.data_root, self.ports.service(kind));
                self.engine.run_container(&spec).await.map(|_id| ())
            }
        }
    }

    /// Stoppt einen laufenden Dienst.
    ///
    /// Idempotent: Ist der Dienst nicht vorhanden/schon gestoppt, wird kein
    /// harter Fehler erzeugt.
    pub async fn stop(&self, kind: ServiceKind) -> EngineResult<()> {
        let name = kind.container_name();
        let status = self.engine.container_status(&name).await?;

        match status.state {
            ContainerState::Running => self.engine.stop_container(&name).await,
            // Bereits gestoppt oder nicht vorhanden → nichts zu tun.
            _ => Ok(()),
        }
    }

    /// Startet einen Dienst neu.
    pub async fn restart(&self, kind: ServiceKind) -> EngineResult<()> {
        let name = kind.container_name();
        // Ein gestoppter Container wird dabei gestartet → Port vorher prüfen.
        if self.engine.container_status(&name).await?.state == ContainerState::Stopped {
            self.ensure_port_free(kind)?;
        }
        self.engine.restart_container(&name).await
    }

    /// Stoppt (sauber) und entfernt den Container eines Dienstes, z. B. um
    /// ihn mit geändertem Port neu zu erzeugen.
    ///
    /// Die persistenten Daten (Volume-Verzeichnis) bleiben erhalten. Ein
    /// Container ohne Taurigon-Label wird nicht angefasst (Fehler).
    ///
    /// # Returns
    /// `true`, wenn der Container vorher lief.
    pub async fn take_down(&self, kind: ServiceKind) -> EngineResult<bool> {
        let name = kind.container_name();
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

    /// Ändert den Host-Port eines Dienstes: Container sauber stoppen und
    /// entfernen (Daten bleiben), Port speichern, und – lief der Dienst
    /// vorher – mit neuem Port neu erzeugen und starten.
    ///
    /// Scheitert das Entfernen oder Speichern, bleibt der bisherige Port; ein
    /// vorher laufender Dienst wird dann (best effort) mit dem alten Port
    /// wieder gestartet. Die Fehlermeldung nennt den Endzustand.
    ///
    /// Der Port muss vorher geprüft sein ([`ports::validate_port`]); der
    /// Aufrufer hält die Lebenszyklus-Sperre.
    ///
    /// # Arguments
    /// * `kind`     - Betroffener Dienst.
    /// * `new_port` - Neuer, geprüfter Host-Port.
    /// * `save`     - Speichert den Port-Override (synchron, kurz).
    ///
    /// # Errors
    /// Verständliche deutsche Fehlermeldung inkl. Endzustand.
    pub async fn change_port(
        &self,
        kind: ServiceKind,
        new_port: u16,
        save: impl FnOnce(u16) -> Result<(), String>,
    ) -> Result<(), String> {
        let label = kind.display_name();
        let container = kind.container_name();
        let old_port = self.ports.service(kind);

        let state = self
            .engine
            .container_status(&container)
            .await
            .map_err(|e| e.to_string())?
            .state;
        // Fremde Container gar nicht erst anfassen (nichts wiederherzustellen).
        if state != ContainerState::NotFound {
            ensure_managed(self.engine, &container)
                .await
                .map_err(|e| e.to_string())?;
        }
        let was_running = state == ContainerState::Running;

        let changed = match self.take_down(kind).await {
            Ok(_) => save(new_port),
            Err(e) => Err(e.to_string()),
        };

        if let Err(e) = changed {
            let outcome = if !was_running {
                format!("Der Port bleibt {old_port}.")
            } else {
                match self.start(kind).await {
                    Ok(()) => format!("Der Port bleibt {old_port}; {label} läuft wieder."),
                    Err(e2) => format!(
                        "Der Port bleibt {old_port}; {label} konnte nicht wieder gestartet \
                         werden ({e2}) und ist jetzt gestoppt."
                    ),
                }
            };
            return Err(format!(
                "Der Port von {label} konnte nicht auf {new_port} geändert werden: {e}\n{outcome}"
            ));
        }

        if was_running {
            let moved = ServiceManager {
                engine: self.engine,
                data_root: self.data_root.clone(),
                ports: self.ports.clone().with(PortTarget::Service(kind), new_port),
            };
            moved.start(kind).await.map_err(|e| {
                format!(
                    "Port {new_port} wurde gespeichert, aber {label} konnte nicht neu gestartet \
                     werden und ist jetzt gestoppt: {e}"
                )
            })?;
        }

        Ok(())
    }

    /// Entfernt den Container eines Dienstes.
    ///
    /// Die persistenten Daten (Volume-Verzeichnis) bleiben erhalten, sodass ein
    /// erneuter Start den vorherigen Zustand wiederherstellt.
    ///
    /// # Arguments
    /// * `kind` - Welcher Dienst entfernt werden soll.
    ///
    /// Idempotent: Ein nicht existierender Container erzeugt keinen Fehler.
    /// Ein Container ohne Taurigon-Label wird nicht angefasst (Fehler).
    pub async fn remove(&self, kind: ServiceKind) -> EngineResult<()> {
        let name = kind.container_name();
        let status = self.engine.container_status(&name).await?;

        // Nur entfernen, wenn er überhaupt existiert.
        if status.state == ContainerState::NotFound {
            return Ok(());
        }
        ensure_managed(self.engine, &name).await?;

        // force=true: entfernt auch einen laufenden Container in einem Schritt.
        self.engine.remove_container(&name, true).await
    }

    /// Entfernt Container **und** die persistenten Daten eines Dienstes.
    ///
    /// Achtung: Löscht das Volume-Verzeichnis unwiderruflich!
    ///
    /// # Arguments
    /// * `kind` - Welcher Dienst vollständig entfernt werden soll.
    pub async fn remove_with_data(&self, kind: ServiceKind) -> EngineResult<()> {
        // Erst Container weg.
        self.remove(kind).await?;

        // Dann Datenverzeichnis löschen.
        let volume_dir = self.data_root.join(kind.id());
        if volume_dir.exists() {
            if let Err(e) = std::fs::remove_dir_all(&volume_dir) {
                log::warn!("Konnte Datenverzeichnis nicht löschen: {e}");
            }
        }

        Ok(())
    }

    /// Ermittelt den Status eines einzelnen Dienstes.
    pub async fn status(&self, kind: ServiceKind) -> EngineResult<ServiceStatusDto> {
        let name = kind.container_name();
        let status = self.engine.container_status(&name).await?;
        Ok(ServiceStatusDto {
            id: kind.id().to_string(),
            state: state_to_str(status.state).to_string(),
            host_port: self.ports.service(kind),
        })
    }

    /// Ermittelt den Status **aller** bekannten Dienste.
    ///
    /// Praktisch für das Dashboard, das alle Dienst-Kacheln auf einmal füllt.
    pub async fn status_all(&self) -> EngineResult<Vec<ServiceStatusDto>> {
        let mut result = Vec::with_capacity(ServiceKind::ALL.len());
        for kind in ServiceKind::ALL {
            result.push(self.status(kind).await?);
        }
        Ok(result)
    }
}

/// Übersetzt [`ContainerState`] in die Frontend-Stringrepräsentation.
///
/// Wird auch für die Web-Komponenten genutzt, damit alle Status-Strings
/// identisch sind.
pub(crate) fn state_to_str(state: ContainerState) -> &'static str {
    match state {
        ContainerState::Running => "running",
        ContainerState::Stopped => "stopped",
        ContainerState::NotFound => "not_found",
    }
}

/// Liefert das Datenwurzel-Verzeichnis: `<data_dir>/taurigon/volumes`.
///
/// Fällt bei nicht ermittelbarem Home-Verzeichnis auf `./taurigon-data` zurück.
fn default_data_root() -> PathBuf {
    dirs::data_dir()
        .map(|d| d.join("taurigon").join("volumes"))
        .unwrap_or_else(|| PathBuf::from("./taurigon-data/volumes"))
}
