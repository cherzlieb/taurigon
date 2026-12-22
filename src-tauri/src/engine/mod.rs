//! # Container-Engine-Abstraktion
//!
//! Kapselt alle Container-Operationen (Netzwerk, Start/Stop, Status) hinter dem
//! [`ContainerEngine`]-Trait. Der Rest der Anwendung arbeitet **nur** gegen
//! diesen Trait und muss nicht wissen, ob darunter Podman oder Docker läuft.
//!
//! ## Warum ein Trait?
//!
//! Podman und Docker haben eine fast identische CLI, aber nicht 100 % gleich.
//! Der Trait definiert die Schnittstelle; die Implementierungen
//! ([`podman::PodmanEngine`], [`docker::DockerEngine`]) füllen die Details.
//!
//! Um Duplikation zu vermeiden, liegt die eigentliche Kommando-Logik in diesem
//! Modul als geteilte Hilfsfunktionen (`cli_*`), parametrisiert über den
//! Binary-Namen. Die beiden Engine-Structs delegieren nur dorthin.

pub mod docker;
pub mod podman;
pub mod progress;

use async_trait::async_trait;
use thiserror::Error;
use tokio::process::Command;

use progress::{Phase, Reporter, Sink};

use crate::system::inspector::{ContainerEngineKind, EngineMode, SystemInfo};

/// Name des gemeinsamen Container-Netzwerks.
///
/// Alle von Taurigon verwalteten Container hängen in diesem Netzwerk und
/// können sich darüber per Container-Namen erreichen (z. B. `php → mariadb`).
pub const NETWORK_NAME: &str = "taurigon-net";

/// Label, mit dem wir *unsere* Container markieren.
///
/// So können wir beim Auflisten gezielt nur Taurigon-Container filtern und
/// fremde Container des Users unangetastet lassen.
pub const MANAGED_LABEL: &str = "taurigon=true";

/// Schlüssel von [`MANAGED_LABEL`] (für die Prüfung per `inspect`).
const MANAGED_LABEL_KEY: &str = "taurigon";

/// Wert von [`MANAGED_LABEL`].
const MANAGED_LABEL_VALUE: &str = "true";

// ============================================================================
//  Fehler-Typen
// ============================================================================

/// Fehler, die bei Engine-Operationen auftreten können.
#[derive(Debug, Error)]
pub enum EngineError {
    /// Die Engine-Binary (podman/docker) wurde nicht im `PATH` gefunden.
    #[error("Container-Engine '{0}' nicht gefunden (ist sie installiert?)")]
    BinaryNotFound(String),

    /// Es ist überhaupt keine Engine verfügbar.
    #[error("Keine Container-Engine verfügbar")]
    NoEngineAvailable,

    /// Ein Kommando lief, endete aber mit einem Fehler-Exit-Code.
    #[error("Kommando fehlgeschlagen: {command}\n{stderr}")]
    CommandFailed {
        /// Das ausgeführte Kommando (für Debugging).
        command: String,
        /// Die Fehlerausgabe (stderr) des Prozesses.
        stderr: String,
    },

    /// Ein I/O-Fehler beim Ausführen des Subprozesses.
    #[error("I/O-Fehler: {0}")]
    Io(String),

    /// Eine Eingabe hat die Validierung nicht bestanden.
    #[error("Ungültige Eingabe: {0}")]
    InvalidInput(String),

    /// Ein benötigter Host-Port ist belegt. Enthält die fertige,
    /// nutzerverständliche Meldung (siehe [`crate::ports::ensure_free`]).
    #[error("{0}")]
    PortInUse(String),

    /// Ein Container mit Taurigon-Namen trägt nicht [`MANAGED_LABEL`] –
    /// er gehört nicht uns und wird daher nicht verändert.
    #[error("Container „{0}“ wurde nicht von Taurigon angelegt und wird nicht verändert.")]
    NotManaged(String),

    /// PHP-Umgebungen einzelner Projekte sind fehlgeschlagen (fertige,
    /// nutzerverständliche Meldung).
    #[error("{0}")]
    PhpEnvFailed(String),

    /// Ein Container existiert nicht (Meldung ist nutzerverständlich).
    #[error("{0}")]
    ContainerMissing(String),
}

/// Bequemer Result-Alias für dieses Modul.
pub type EngineResult<T> = Result<T, EngineError>;

// ============================================================================
//  Spezifikations-Typen (Input für run_container)
// ============================================================================

/// Host-Adresse, an die alle veröffentlichten Ports gebunden werden.
///
/// Taurigon ist ein lokales Dev-Tool und die Dienste laufen mit
/// Standardpasswörtern – sie dürfen daher nur vom eigenen Rechner aus
/// erreichbar sein, nicht aus dem Netzwerk.
pub const PUBLISH_HOST: &str = "127.0.0.1";

/// Ein Port-Mapping: Host-Port → Container-Port (gebunden an [`PUBLISH_HOST`]).
#[derive(Debug, Clone)]
pub struct PortMapping {
    /// Port auf dem Host (im Bereich 8000–8999, siehe Konzept).
    pub host: u16,
    /// Port im Container (z. B. 80 für Nginx).
    pub container: u16,
}

/// Ein Volume-Mount: Host-Pfad → Container-Pfad.
#[derive(Debug, Clone)]
pub struct VolumeMount {
    /// Absoluter Pfad auf dem Host (oder Name eines benannten Volumes).
    pub source: String,
    /// Zielpfad im Container.
    pub target: String,
    /// Ob dieses Volume SELinux-Relabeling (`:Z`) erhalten soll, falls
    /// SELinux enforcing ist. Für DB-Datenverzeichnisse: `true`.
    pub selinux_relabel: bool,
    /// Ob das Volume von mehreren Containern geteilt wird.
    /// `true`  → `:z` (shared), `false` → `:Z` (private).
    pub shared: bool,
    /// Nur lesend einhängen (`:ro`).
    pub read_only: bool,
}

/// Neustart-Verhalten eines Containers.
///
/// Aktuell wird nur `UnlessStopped` genutzt; weitere Policies (`no`,
/// `always`, `on-failure`) bei Bedarf hier ergänzen.
#[derive(Debug, Clone, Copy)]
pub enum RestartPolicy {
    /// Neu starten, außer der User hat manuell gestoppt.
    UnlessStopped,
}

impl RestartPolicy {
    /// Wandelt die Policy in das CLI-Argument um.
    fn as_arg(&self) -> &'static str {
        match self {
            RestartPolicy::UnlessStopped => "unless-stopped",
        }
    }
}

/// Vollständige Spezifikation eines zu startenden Containers.
///
/// Wird typischerweise über die Builder-Methoden zusammengesetzt:
/// ```no_run
/// # use taurigon::engine::{ContainerSpec, PortMapping};
/// let spec = ContainerSpec::new("taurigon-redis", "docker.io/library/redis:7")
///     .with_port(8379, 6379)
///     .with_restart(taurigon::engine::RestartPolicy::UnlessStopped);
/// ```
#[derive(Debug, Clone)]
pub struct ContainerSpec {
    /// Eindeutiger Container-Name (z. B. "taurigon-mariadb").
    pub name: String,
    /// Vollständiger Image-Name inkl. Registry (z. B. "docker.io/library/nginx:alpine").
    pub image: String,
    /// Port-Mappings.
    pub ports: Vec<PortMapping>,
    /// Volume-Mounts.
    pub volumes: Vec<VolumeMount>,
    /// Umgebungsvariablen als (Key, Value)-Paare.
    pub env: Vec<(String, String)>,
    /// Neustart-Verhalten.
    pub restart: RestartPolicy,
    /// Netzwerk, in das der Container gehängt wird (Default: [`NETWORK_NAME`]).
    pub network: String,
    /// Benutzer-Zuordnung (`--userns`), `None` = Standard der Engine.
    pub userns: Option<String>,
}

impl ContainerSpec {
    /// Erstellt eine Spezifikation mit sinnvollen Defaults.
    ///
    /// # Arguments
    /// * `name`  - Eindeutiger Container-Name.
    /// * `image` - Vollständiger Image-Name.
    pub fn new(name: impl Into<String>, image: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            image: image.into(),
            ports: Vec::new(),
            volumes: Vec::new(),
            env: Vec::new(),
            restart: RestartPolicy::UnlessStopped,
            network: NETWORK_NAME.to_string(),
            userns: None,
        }
    }

    /// Setzt die Benutzer-Zuordnung (Builder-Stil).
    pub fn with_userns(mut self, userns: Option<String>) -> Self {
        self.userns = userns;
        self
    }

    /// Fügt ein Port-Mapping hinzu (Builder-Stil).
    pub fn with_port(mut self, host: u16, container: u16) -> Self {
        self.ports.push(PortMapping { host, container });
        self
    }

    /// Fügt ein privates Volume-Mount hinzu (Builder-Stil).
    ///
    /// Bei aktivem SELinux erhält es `:Z` (nur für diesen Container).
    pub fn with_volume(
        mut self,
        source: impl Into<String>,
        target: impl Into<String>,
        selinux_relabel: bool,
    ) -> Self {
        self.volumes.push(VolumeMount {
            source: source.into(),
            target: target.into(),
            selinux_relabel,
            shared: false,
            read_only: false,
        });
        self
    }

    /// Fügt ein geteiltes Volume-Mount hinzu (Builder-Stil).
    ///
    /// Bei aktivem SELinux erhält es `:z` (mehrere Container dürfen zugreifen).
    /// Nötig für Verzeichnisse, die z. B. Proxy **und** PHP-FPM mounten.
    pub fn with_shared_volume(
        mut self,
        source: impl Into<String>,
        target: impl Into<String>,
    ) -> Self {
        self.volumes.push(VolumeMount {
            source: source.into(),
            target: target.into(),
            selinux_relabel: true,
            shared: true,
            read_only: false,
        });
        self
    }

    /// Fügt ein privates, nur lesbares Volume-Mount hinzu (Builder-Stil).
    ///
    /// Wird mit `:ro` eingehängt; bei aktivem SELinux zusätzlich `:Z` (wie
    /// [`Self::with_volume`] mit Relabel), also `:ro,Z`.
    pub fn with_readonly_volume(
        mut self,
        source: impl Into<String>,
        target: impl Into<String>,
    ) -> Self {
        self.volumes.push(VolumeMount {
            source: source.into(),
            target: target.into(),
            selinux_relabel: true,
            shared: false,
            read_only: true,
        });
        self
    }

    /// Fügt eine Umgebungsvariable hinzu (Builder-Stil).
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Setzt die Restart-Policy (Builder-Stil).
    pub fn with_restart(mut self, policy: RestartPolicy) -> Self {
        self.restart = policy;
        self
    }
}

// ============================================================================
//  Status-Typen (Output von container_status)
// ============================================================================

/// Der Laufzeitzustand eines Containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerState {
    /// Container läuft.
    Running,
    /// Container existiert, ist aber gestoppt.
    Stopped,
    /// Container existiert nicht.
    NotFound,
}

/// Statusinformation zu einem Container.
#[derive(Debug, Clone)]
pub struct ContainerStatus {
    /// Laufzeitzustand.
    pub state: ContainerState,
}

// ============================================================================
//  Der zentrale Trait
// ============================================================================

/// Einheitliche Schnittstelle für Container-Engines (Podman/Docker).
///
/// Alle Methoden sind `async`, weil sie Subprozesse aufrufen und die UI nicht
/// blockieren dürfen. Der Trait ist objekt-sicher (`Box<dyn ContainerEngine>`)
/// dank `async_trait`.
#[async_trait]
pub trait ContainerEngine: Send + Sync {
    /// Liefert, um welche Engine es sich handelt.
    fn kind(&self) -> ContainerEngineKind;

    /// Stellt sicher, dass das gemeinsame Netzwerk existiert (legt es an, falls nicht).
    async fn ensure_network(&self) -> EngineResult<()>;

    /// Startet einen neuen Container gemäß Spezifikation.
    ///
    /// # Returns
    /// Die Container-ID bei Erfolg.
    async fn run_container(&self, spec: &ContainerSpec) -> EngineResult<String>;

    /// Startet einen bereits existierenden, gestoppten Container.
    async fn start_container(&self, name: &str) -> EngineResult<()>;

    /// Stoppt einen laufenden Container.
    async fn stop_container(&self, name: &str) -> EngineResult<()>;

    /// Startet einen Container neu.
    async fn restart_container(&self, name: &str) -> EngineResult<()>;

    /// Entfernt einen Container.
    ///
    /// # Arguments
    /// * `force` - Wenn `true`, wird ein laufender Container zwangsweise entfernt.
    async fn remove_container(&self, name: &str, force: bool) -> EngineResult<()>;

    /// Fragt den Status eines Containers ab.
    async fn container_status(&self, name: &str) -> EngineResult<ContainerStatus>;

    /// Prüft, ob ein **existierender** Container [`MANAGED_LABEL`] trägt,
    /// also von Taurigon angelegt wurde.
    ///
    /// # Errors
    /// Engine-Fehler, wenn der Container nicht inspiziert werden kann (z. B.
    /// weil er nicht existiert – vorher [`Self::container_status`] prüfen).
    async fn container_is_managed(&self, name: &str) -> EngineResult<bool>;

    /// Liefert die Container-Ports, die ein **existierender** Container auf
    /// dem Host veröffentlicht (z. B. `[80, 443]`).
    ///
    /// Standardmäßig `None` (= unbekannt, nicht unterstützt); Podman und
    /// Docker überschreiben das.
    ///
    /// # Errors
    /// Engine-Fehler, wenn der Container nicht inspiziert werden kann.
    async fn published_container_ports(&self, _name: &str) -> EngineResult<Option<Vec<u16>>> {
        Ok(None)
    }

    /// Liefert das Image, aus dem ein **existierender** Container erzeugt
    /// wurde. Standardmäßig `None` (= unbekannt).
    ///
    /// # Errors
    /// Engine-Fehler, wenn der Container nicht inspiziert werden kann.
    async fn container_image(&self, _name: &str) -> EngineResult<Option<String>> {
        Ok(None)
    }

    /// Baut ein Image lokal. Standardmäßig nicht unterstützt.
    ///
    /// # Arguments
    /// * `image`         - Name des neuen Images.
    /// * `containerfile` - Inhalt der Bauanleitung.
    /// * `build_args`    - Werte für `ARG`.
    async fn build_image(
        &self,
        _image: &str,
        _containerfile: &str,
        _build_args: &[(&str, &str)],
    ) -> EngineResult<()> {
        Err(EngineError::Io(
            "Images bauen wird von dieser Engine nicht unterstützt".into(),
        ))
    }

    /// Benutzer-Zuordnung, mit der `www-data` (UID 82) im Container dem
    /// eigenen Benutzer entspricht – damit PHP in Projektordner schreiben
    /// kann, ohne root zu sein. `None`, wenn die Engine das nicht kann.
    fn web_userns(&self) -> Option<String> {
        None
    }

    /// Entfernt ein Image. Standardmäßig ohne Wirkung.
    ///
    /// # Errors
    /// Engine-Fehler, z. B. wenn das Image noch benutzt wird.
    async fn remove_image(&self, _image: &str) -> EngineResult<()> {
        Ok(())
    }

    /// Prüft, ob ein Image lokal vorhanden ist.
    async fn image_exists(&self, image: &str) -> EngineResult<bool>;

    /// Lädt ein Image aus der Registry.
    async fn pull_image(&self, image: &str) -> EngineResult<()>;

    /// Führt einen Befehl **in** einem laufenden Container aus.
    ///
    /// # Arguments
    /// * `name` - Container-Name.
    /// * `cmd`  - Kommando + Argumente (z. B. `["nginx", "-s", "reload"]`).
    async fn exec(&self, name: &str, cmd: &[&str]) -> EngineResult<String>;

    /// Liefert die letzten `tail` Log-Zeilen eines Containers (stdout und
    /// stderr zeitlich zusammengeführt, mit Zeitstempel).
    ///
    /// Standardmäßig nicht unterstützt; Podman und Docker überschreiben das.
    ///
    /// # Arguments
    /// * `name` - Container-Name.
    /// * `tail` - Anzahl der letzten Zeilen.
    async fn logs(&self, _name: &str, _tail: u32) -> EngineResult<String> {
        Err(EngineError::Io(
            "Logs werden von dieser Engine nicht unterstützt".into(),
        ))
    }
}

// ============================================================================
//  Factory
// ============================================================================

/// Erzeugt die passende Engine-Implementierung anhand der Systeminfo.
///
/// # Arguments
/// * `info` - Ergebnis der Systeminspektion.
///
/// # Returns
/// Eine boxed Engine, oder [`EngineError::NoEngineAvailable`], wenn weder
/// Podman noch Docker gefunden wurde.
pub fn create_engine(info: &SystemInfo) -> EngineResult<Box<dyn ContainerEngine>> {
    match &info.engine {
        Some(detected) => match detected.kind {
            ContainerEngineKind::Podman => Ok(Box::new(podman::PodmanEngine::new(
                info.selinux_enforcing,
                detected.mode == EngineMode::Rootless,
            ))),
            ContainerEngineKind::Docker => {
                Ok(Box::new(docker::DockerEngine::new(info.selinux_enforcing)))
            }
        },
        None => Err(EngineError::NoEngineAvailable),
    }
}

/// Bricht ab, wenn ein (existierender) Container nicht von Taurigon angelegt
/// wurde – fremde Container mit gleichem Namen werden nie gestoppt oder
/// entfernt.
///
/// # Errors
/// [`EngineError::NotManaged`] mit verständlicher Meldung, oder ein
/// Engine-Fehler, wenn die Prüfung selbst scheitert.
pub async fn ensure_managed(engine: &dyn ContainerEngine, name: &str) -> EngineResult<()> {
    if engine.container_is_managed(name).await? {
        Ok(())
    } else {
        Err(EngineError::NotManaged(name.to_string()))
    }
}

/// Obergrenze für angeforderte Log-Zeilen (schützt vor riesigen Antworten).
pub const MAX_LOG_LINES: u32 = 1000;

/// Liefert die letzten Log-Zeilen eines Taurigon-Containers.
///
/// # Errors
/// - [`EngineError::ContainerMissing`], wenn der Container nicht erstellt ist.
/// - [`EngineError::NotManaged`] bei fremdem Container gleichen Namens.
pub async fn container_logs(
    engine: &dyn ContainerEngine,
    name: &str,
    tail: u32,
) -> EngineResult<String> {
    if engine.container_status(name).await?.state == ContainerState::NotFound {
        return Err(EngineError::ContainerMissing(
            "Der Container ist noch nicht erstellt – es gibt keine Logs.".into(),
        ));
    }
    ensure_managed(engine, name).await?;
    engine.logs(name, tail.clamp(1, MAX_LOG_LINES)).await
}

// ============================================================================
//  Geteilte CLI-Logik (von Podman- und Docker-Engine genutzt)
// ============================================================================
//
//  Diese Funktionen enthalten die eigentliche Arbeit. Sie sind über den
//  `binary`-Parameter engine-agnostisch. Die beiden Engine-Structs delegieren
//  nur hierher – so gibt es keine doppelte Logik.

/// Erzeugt ein Kommando für die Engine-Binary – unter WSL mit bereinigtem
/// `PATH` (siehe [`crate::system::path`]), sonst unverändert.
fn engine_command(binary: &str) -> Command {
    let mut cmd = Command::new(binary);
    if let Some(path) = crate::system::path::engine_path() {
        cmd.env("PATH", path);
    }
    cmd
}

/// Führt ein Engine-Kommando aus und liefert stdout zurück.
///
/// # Arguments
/// * `binary` - "podman" oder "docker".
/// * `args`   - Argumentliste.
///
/// # Errors
/// - [`EngineError::BinaryNotFound`] wenn das Binary fehlt.
/// - [`EngineError::CommandFailed`] bei Exit-Code ≠ 0.
/// - [`EngineError::Io`] bei sonstigen Prozessfehlern.
pub(crate) async fn run_cli(binary: &str, args: Vec<String>) -> EngineResult<String> {
    let output = engine_command(binary)
        .args(&args)
        .output()
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                EngineError::BinaryNotFound(binary.to_string())
            } else {
                EngineError::Io(e.to_string())
            }
        })?;

    if !output.status.success() {
        return Err(EngineError::CommandFailed {
            command: format!("{binary} {}", redact_args(&args)),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Gibt die Argumentliste für Fehlermeldungen aus, ohne Werte von
/// Umgebungsvariablen (`-e KEY=VALUE` / `--env KEY=VALUE` / `--env=KEY=VALUE`
/// → `KEY=***`) – dort stehen z. B. Datenbank-Passwörter.
///
/// Nur bei `run`/`create`: bei `exec` gehört `-e` nach dem Container-Namen
/// zum Kommando im Container (z. B. `mariadb -e SQL`); dessen Fehler werden
/// gesondert behandelt (siehe [`crate::database`]).
fn redact_args(args: &[String]) -> String {
    let redact_env = matches!(
        args.first().map(String::as_str),
        Some("run") | Some("create")
    );
    if !redact_env {
        return args.join(" ");
    }

    let mask = |kv: &str| match kv.split_once('=') {
        Some((key, _)) => format!("{key}=***"),
        // Ohne `=` übernimmt die Engine den Wert vom Host – nichts zu maskieren.
        None => kv.to_string(),
    };

    let mut out = Vec::with_capacity(args.len());
    let mut next_is_env = false;
    for arg in args {
        if next_is_env {
            out.push(mask(arg));
            next_is_env = false;
        } else if arg == "-e" || arg == "--env" {
            out.push(arg.clone());
            next_is_env = true;
        } else if let Some(kv) = arg.strip_prefix("--env=") {
            out.push(format!("--env={}", mask(kv)));
        } else {
            out.push(arg.clone());
        }
    }
    out.join(" ")
}

/// Führt ein Kommando aus, ignoriert aber stdout und meldet nur Erfolg/Fehler.
pub(crate) async fn run_cli_unit(binary: &str, args: Vec<String>) -> EngineResult<()> {
    run_cli(binary, args).await.map(|_| ())
}

/// Stellt das gemeinsame Netzwerk sicher (geteilte Implementierung).
///
/// Prüft via `network inspect` (funktioniert bei Podman **und** Docker) und
/// legt das Netzwerk mit `network create` an, falls es fehlt.
pub(crate) async fn cli_ensure_network(binary: &str) -> EngineResult<()> {
    // Existiert das Netzwerk bereits? inspect liefert Exit 0 wenn ja.
    let exists = run_cli(
        binary,
        vec!["network".into(), "inspect".into(), NETWORK_NAME.into()],
    )
    .await
    .is_ok();

    if exists {
        return Ok(());
    }

    // Anlegen.
    run_cli_unit(
        binary,
        vec!["network".into(), "create".into(), NETWORK_NAME.into()],
    )
    .await
}

/// Baut die Argumentliste für `run -d ...` aus einer [`ContainerSpec`].
///
/// # Arguments
/// * `spec`              - Die Container-Spezifikation.
/// * `selinux_enforcing` - Wenn `true`, wird bei relabel-Volumes `:Z` angehängt.
pub(crate) fn build_run_args(spec: &ContainerSpec, selinux_enforcing: bool) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "run".into(),
        "-d".into(),
        "--name".into(),
        spec.name.clone(),
        "--label".into(),
        MANAGED_LABEL.into(),
        "--network".into(),
        spec.network.clone(),
        "--restart".into(),
        spec.restart.as_arg().into(),
    ];

    if let Some(userns) = &spec.userns {
        args.push(format!("--userns={userns}"));
    }

    for p in &spec.ports {
        // ip:hostPort:containerPort – identische Syntax bei Podman und Docker.
        args.push("-p".into());
        args.push(format!("{PUBLISH_HOST}:{}:{}", p.host, p.container));
    }

    for v in &spec.volumes {
        // Optionen: `ro` und SELinux-Relabel `z` (shared) bzw. `Z` (private),
        // kombiniert als `:ro,Z`.
        let mut opts: Vec<&str> = Vec::new();
        if v.read_only {
            opts.push("ro");
        }
        if selinux_enforcing && v.selinux_relabel {
            opts.push(if v.shared { "z" } else { "Z" });
        }
        let suffix = if opts.is_empty() {
            String::new()
        } else {
            format!(":{}", opts.join(","))
        };
        args.push("-v".into());
        args.push(format!("{}:{}{}", v.source, v.target, suffix));
    }

    for (k, val) in &spec.env {
        args.push("-e".into());
        args.push(format!("{k}={val}"));
    }

    // Image kommt nach den Optionen.
    args.push(spec.image.clone());

    args
}

/// Startet einen Container (geteilte Implementierung).
pub(crate) async fn cli_run_container(
    binary: &str,
    spec: &ContainerSpec,
    selinux_enforcing: bool,
) -> EngineResult<String> {
    let args = build_run_args(spec, selinux_enforcing);
    let id = run_cli(binary, args).await?;
    Ok(id.trim().to_string())
}

/// Fragt den Container-Status via `inspect` ab (geteilte Implementierung).
///
/// Nutzt `{{.State.Status}}` – identisch bei Podman und Docker. Schlägt der
/// inspect fehl (Container existiert nicht), wird [`ContainerState::NotFound`]
/// zurückgegeben statt eines Fehlers.
pub(crate) async fn cli_container_status(
    binary: &str,
    name: &str,
) -> EngineResult<ContainerStatus> {
    let result = run_cli(
        binary,
        vec![
            "inspect".into(),
            "--format".into(),
            "{{.State.Status}}".into(),
            name.into(),
        ],
    )
    .await;

    let state = match result {
        Ok(out) => parse_state(out.trim()),
        // inspect scheitert → Container existiert nicht.
        Err(_) => ContainerState::NotFound,
    };

    Ok(ContainerStatus { state })
}

/// Prüft per `container inspect`, ob ein Container [`MANAGED_LABEL`] trägt
/// (geteilte Implementierung, ohne Shell).
///
/// `index` auf eine fehlende Map-Position liefert bei Podman und Docker eine
/// leere Ausgabe → nicht verwaltet.
pub(crate) async fn cli_container_is_managed(binary: &str, name: &str) -> EngineResult<bool> {
    let out = run_cli(binary, managed_label_args(name)).await?;
    Ok(out.trim() == MANAGED_LABEL_VALUE)
}

/// Argumente für [`cli_container_is_managed`].
fn managed_label_args(name: &str) -> Vec<String> {
    vec![
        "container".into(),
        "inspect".into(),
        "--format".into(),
        format!("{{{{index .Config.Labels \"{MANAGED_LABEL_KEY}\"}}}}"),
        name.into(),
    ]
}

/// Liest die veröffentlichten Container-Ports per `container inspect`
/// (geteilte Implementierung, ohne Shell).
pub(crate) async fn cli_published_container_ports(
    binary: &str,
    name: &str,
) -> EngineResult<Option<Vec<u16>>> {
    let out = run_cli(binary, published_ports_args(name)).await?;
    Ok(Some(parse_published_ports(&out)))
}

/// Argumente für [`cli_published_container_ports`]: gibt die Schlüssel von
/// `HostConfig.PortBindings` aus (z. B. `80/tcp 443/tcp `) – identisch bei
/// Podman und Docker.
fn published_ports_args(name: &str) -> Vec<String> {
    vec![
        "container".into(),
        "inspect".into(),
        "--format".into(),
        "{{range $p, $b := .HostConfig.PortBindings}}{{$p}} {{end}}".into(),
        name.into(),
    ]
}

/// Parst die Ausgabe von [`published_ports_args`] (`80/tcp 443/tcp`) zu
/// Container-Ports; Unlesbares wird übersprungen.
fn parse_published_ports(raw: &str) -> Vec<u16> {
    raw.split_whitespace()
        .filter_map(|p| p.split('/').next()?.parse().ok())
        .collect()
}

/// Übersetzt den rohen State-String der Engine in [`ContainerState`].
fn parse_state(raw: &str) -> ContainerState {
    match raw {
        "running" => ContainerState::Running,
        // created, exited, paused, stopped, dead ...
        _ => ContainerState::Stopped,
    }
}

/// Prüft, ob ein Image lokal existiert (geteilte Implementierung).
pub(crate) async fn cli_image_exists(binary: &str, image: &str) -> EngineResult<bool> {
    let ok = run_cli(binary, vec!["image".into(), "inspect".into(), image.into()])
        .await
        .is_ok();
    Ok(ok)
}

/// Liest das Image eines Containers (geteilte Implementierung).
pub(crate) async fn cli_container_image(binary: &str, name: &str) -> EngineResult<Option<String>> {
    let args = [
        "container",
        "inspect",
        "--format",
        "{{.Config.Image}}",
        name,
    ];
    let out = run_cli(binary, args.map(String::from).to_vec()).await?;
    let image = out.trim();
    Ok((!image.is_empty()).then(|| image.to_string()))
}

/// Zeilen der Bau-Ausgabe, die in eine Fehlermeldung übernommen werden.
const BUILD_LOG_TAIL: usize = 15;

/// Zeilen der Download-Ausgabe, die in eine Fehlermeldung übernommen werden.
const PULL_LOG_TAIL: usize = 50;

/// Argumente für [`cli_build_image`]. Der Kontext enthält nur die
/// Bauanleitung.
fn build_image_args(image: &str, context: &str, build_args: &[(&str, &str)]) -> Vec<String> {
    let mut args = vec!["build".to_string(), "-t".into(), image.into()];
    for (key, value) in build_args {
        args.push("--build-arg".into());
        args.push(format!("{key}={value}"));
    }
    args.extend([
        "-f".into(),
        format!("{context}/Containerfile"),
        context.into(),
    ]);
    args
}

/// Führt `pull`/`build` aus und meldet die Ausgabe an den `reporter`.
async fn run_cli_streaming(
    binary: &str,
    args: &[String],
    reporter: &mut Reporter<'_>,
    tail: usize,
) -> EngineResult<()> {
    let mut cmd = engine_command(binary);
    cmd.args(args);
    let (status, stderr) = progress::run_streaming(cmd, reporter, tail)
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                EngineError::BinaryNotFound(binary.to_string())
            } else {
                EngineError::Io(e.to_string())
            }
        })?;
    if status.success() {
        return Ok(());
    }
    Err(EngineError::CommandFailed {
        command: format!("{binary} {}", args.join(" ")),
        stderr: stderr.trim().to_string(),
    })
}

/// Meldet das Ende eines Vorgangs (`done` bzw. `error` mit der letzten
/// Fehlerzeile).
fn finish_progress(reporter: Reporter<'_>, result: &EngineResult<()>) {
    let error = result.as_ref().err().map(|e| match e {
        EngineError::CommandFailed { stderr, .. } if !stderr.is_empty() => error_line(stderr),
        other => other.to_string(),
    });
    reporter.finish(error.as_deref());
}

/// Die aussagekräftigste Zeile einer Fehlerausgabe: die letzte, die mit
/// „Error“ beginnt (Podman und Docker fassen so zusammen), sonst die letzte.
fn error_line(output: &str) -> String {
    let is_error = |line: &&str| {
        line.get(..5)
            .is_some_and(|start| start.eq_ignore_ascii_case("error"))
    };
    let line = output.lines().rev().find(is_error);
    line.or_else(|| output.lines().last())
        .unwrap_or_default()
        .to_string()
}

/// Lädt ein Image (geteilte Implementierung) mit Fortschrittsmeldungen.
pub(crate) async fn cli_pull_image(binary: &str, image: &str) -> EngineResult<()> {
    pull_image_with(binary, image, &progress::global_sink).await
}

async fn pull_image_with(binary: &str, image: &str, sink: &Sink<'_>) -> EngineResult<()> {
    let mut reporter = Reporter::start(image, Phase::Pull, sink);
    let args = ["pull".to_string(), image.to_string()];
    let result = run_cli_streaming(binary, &args, &mut reporter, PULL_LOG_TAIL).await;
    finish_progress(reporter, &result);
    result
}

/// Baut ein Image (geteilte Implementierung) mit Fortschrittsmeldungen. Das
/// Kontext-Verzeichnis liegt im Datenverzeichnis des Benutzers, nicht im
/// gemeinsamen `/tmp`.
pub(crate) async fn cli_build_image(
    binary: &str,
    image: &str,
    containerfile: &str,
    build_args: &[(&str, &str)],
) -> EngineResult<()> {
    let mut reporter = Reporter::start(image, Phase::Build, &progress::global_sink);
    let result = async {
        let io = |e: std::io::Error| EngineError::Io(e.to_string());
        let context = dirs::data_dir()
            .ok_or_else(|| EngineError::Io("Kein Datenverzeichnis".into()))?
            .join("taurigon")
            .join("build");
        std::fs::create_dir_all(&context).map_err(io)?;
        std::fs::write(context.join("Containerfile"), containerfile).map_err(io)?;

        let args = build_image_args(image, &context.to_string_lossy(), build_args);
        run_cli_streaming(binary, &args, &mut reporter, BUILD_LOG_TAIL).await
    }
    .await;
    finish_progress(reporter, &result);
    result
}

/// Führt einen Befehl in einem laufenden Container aus (geteilte Impl).
pub(crate) async fn cli_exec(binary: &str, name: &str, cmd: &[&str]) -> EngineResult<String> {
    let mut args = vec!["exec".to_string(), name.to_string()];
    for c in cmd {
        args.push((*c).to_string());
    }
    run_cli(binary, args).await
}

/// Liest die letzten Log-Zeilen eines Containers (geteilte Implementierung).
///
/// `logs` trennt stdout und stderr (nginx schreibt z. B. Fehler auf stderr);
/// mit `--timestamps` lassen sich beide Ströme wieder zeitlich ordnen, siehe
/// [`merge_log_streams`].
pub(crate) async fn cli_logs(binary: &str, name: &str, tail: u32) -> EngineResult<String> {
    let args = [
        "logs".to_string(),
        "--timestamps".to_string(),
        "--tail".to_string(),
        tail.to_string(),
        name.to_string(),
    ];
    let output = engine_command(binary)
        .args(&args)
        .output()
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                EngineError::BinaryNotFound(binary.to_string())
            } else {
                EngineError::Io(e.to_string())
            }
        })?;

    if !output.status.success() {
        return Err(EngineError::CommandFailed {
            command: format!("{binary} {}", args.join(" ")),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(merge_log_streams(&output.stdout, &output.stderr))
}

/// Führt stdout und stderr eines `logs --timestamps`-Aufrufs zu einem Text
/// zusammen, sortiert nach dem Zeitstempel am Zeilenanfang (stabil, d. h.
/// Zeilen mit gleichem Zeitstempel behalten ihre Reihenfolge).
pub(crate) fn merge_log_streams(stdout: &[u8], stderr: &[u8]) -> String {
    let out = String::from_utf8_lossy(stdout);
    let err = String::from_utf8_lossy(stderr);
    let mut lines: Vec<&str> = out.lines().chain(err.lines()).collect();
    lines.sort_by_key(|l| l.split_whitespace().next().unwrap_or("").to_string());
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::catalog::ServiceKind;

    #[test]
    fn build_args_use_only_the_context_directory() {
        assert_eq!(
            build_image_args("localhost/x:1", "/d/build", &[("PHP_VERSION", "8.6")]),
            [
                "build",
                "-t",
                "localhost/x:1",
                "--build-arg",
                "PHP_VERSION=8.6",
                "-f",
                "/d/build/Containerfile",
                "/d/build"
            ]
        );
    }

    #[test]
    fn log_streams_are_merged_by_timestamp() {
        let out = b"2026-01-01T10:00:01Z access 1\n2026-01-01T10:00:03Z access 2\n";
        let err = b"2026-01-01T10:00:02Z error 1\n";
        assert_eq!(
            merge_log_streams(out, err),
            "2026-01-01T10:00:01Z access 1\n\
             2026-01-01T10:00:02Z error 1\n\
             2026-01-01T10:00:03Z access 2\n"
        );
    }

    #[test]
    fn empty_logs_give_empty_text() {
        assert_eq!(merge_log_streams(b"", b""), "");
    }

    /// Liefert alle Werte, die direkt auf das Flag `flag` folgen.
    fn values_of<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
        args.windows(2)
            .filter(|w| w[0] == flag)
            .map(|w| w[1].as_str())
            .collect()
    }

    #[test]
    fn userns_is_passed_only_when_set() {
        let spec = ContainerSpec::new("n", "img");
        assert!(!build_run_args(&spec, false)
            .iter()
            .any(|a| a.starts_with("--userns")));
        let spec = spec.with_userns(Some("keep-id:uid=82,gid=82".into()));
        assert!(
            build_run_args(&spec, false).contains(&"--userns=keep-id:uid=82,gid=82".to_string())
        );
    }

    fn spec_with_volumes() -> ContainerSpec {
        ContainerSpec::new("taurigon-test", "docker.io/library/test:1")
            .with_volume("/data/private", "/var/lib/x", true)
            .with_volume("/data/plain", "/plain", false)
            .with_shared_volume("/data/shared", "/srv")
    }

    #[test]
    fn publish_host_is_loopback() {
        assert_eq!(PUBLISH_HOST, "127.0.0.1");
    }

    #[test]
    fn every_port_is_bound_to_loopback() {
        let spec = ContainerSpec::new("taurigon-x", "img")
            .with_port(8306, 3306)
            .with_port(8432, 5432)
            .with_port(8080, 80);
        let args = build_run_args(&spec, false);
        let ports = values_of(&args, "-p");
        assert_eq!(
            ports,
            [
                "127.0.0.1:8306:3306",
                "127.0.0.1:8432:5432",
                "127.0.0.1:8080:80"
            ]
        );
        for p in ports {
            assert!(p.starts_with("127.0.0.1:"), "{p:?}");
        }
        // Keine Alternativ-Schreibweisen fürs Port-Publishing.
        assert!(!args
            .iter()
            .any(|a| a == "-P" || a.starts_with("--publish") || a.contains("0.0.0.0")));
    }

    #[test]
    fn all_catalog_services_bind_ports_to_loopback() {
        let root = std::path::Path::new("/tmp/taurigon-test");
        for kind in ServiceKind::ALL {
            for selinux in [false, true] {
                let args =
                    build_run_args(&kind.build_spec(root, kind.default_host_port()), selinux);
                let ports = values_of(&args, "-p");
                assert!(!ports.is_empty(), "{kind:?} hat keinen Port");
                for p in ports {
                    assert!(p.starts_with("127.0.0.1:"), "{kind:?}: {p:?}");
                }
            }
        }
    }

    #[test]
    fn no_ports_means_no_publish_flag() {
        let args = build_run_args(&ContainerSpec::new("n", "img"), true);
        assert!(values_of(&args, "-p").is_empty());
        assert!(!args.iter().any(|a| a == "-p"));
    }

    #[test]
    fn base_args_and_image_last() {
        let spec = ContainerSpec::new("taurigon-x", "docker.io/library/x:1")
            .with_port(8000, 80)
            .with_env("K", "V");
        let args = build_run_args(&spec, false);
        assert_eq!(&args[..2], ["run", "-d"]);
        assert_eq!(values_of(&args, "--name"), ["taurigon-x"]);
        assert_eq!(values_of(&args, "--label"), [MANAGED_LABEL]);
        assert_eq!(values_of(&args, "--network"), [NETWORK_NAME]);
        assert_eq!(values_of(&args, "--restart"), ["unless-stopped"]);
        assert_eq!(values_of(&args, "-e"), ["K=V"]);
        assert_eq!(
            args.last().map(String::as_str),
            Some("docker.io/library/x:1")
        );
    }

    #[test]
    fn selinux_enforcing_adds_relabel_suffixes() {
        let args = build_run_args(&spec_with_volumes(), true);
        assert_eq!(
            values_of(&args, "-v"),
            [
                "/data/private:/var/lib/x:Z",
                "/data/plain:/plain",
                "/data/shared:/srv:z"
            ]
        );
    }

    #[test]
    fn readonly_volume_gets_ro_and_private_relabel() {
        let spec =
            ContainerSpec::new("n", "img").with_readonly_volume("/certs", "/etc/nginx/certs");
        assert_eq!(
            values_of(&build_run_args(&spec, true), "-v"),
            ["/certs:/etc/nginx/certs:ro,Z"]
        );
        assert_eq!(
            values_of(&build_run_args(&spec, false), "-v"),
            ["/certs:/etc/nginx/certs:ro"]
        );
    }

    #[test]
    fn published_ports_are_parsed() {
        assert_eq!(parse_published_ports("80/tcp 443/tcp \n"), [80, 443]);
        assert_eq!(parse_published_ports("80/tcp "), [80]);
        assert!(parse_published_ports("").is_empty());
        assert_eq!(parse_published_ports("x/tcp 443/udp"), [443]);
        let args = published_ports_args("taurigon-proxy");
        assert_eq!(&args[..2], ["container", "inspect"]);
        assert_eq!(args.last().map(String::as_str), Some("taurigon-proxy"));
    }

    #[test]
    fn selinux_not_enforcing_adds_no_suffix() {
        let args = build_run_args(&spec_with_volumes(), false);
        assert_eq!(
            values_of(&args, "-v"),
            [
                "/data/private:/var/lib/x",
                "/data/plain:/plain",
                "/data/shared:/srv"
            ]
        );
    }

    #[test]
    fn catalog_db_volumes_get_private_relabel() {
        let root = std::path::Path::new("/tmp/taurigon-test");
        for kind in ServiceKind::ALL {
            let args = build_run_args(&kind.build_spec(root, kind.default_host_port()), true);
            for v in values_of(&args, "-v") {
                assert!(v.ends_with(":Z"), "{kind:?}: {v:?}");
            }
        }
    }

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn redact_masks_env_values_of_run() {
        let spec = ContainerSpec::new("taurigon-mariadb", "img")
            .with_env("MARIADB_ROOT_PASSWORD", "geheim")
            .with_env("URL", "a=b=c");
        let shown = redact_args(&build_run_args(&spec, false));
        assert!(!shown.contains("geheim"), "{shown}");
        assert!(!shown.contains("a=b=c"), "{shown}");
        assert!(shown.contains("-e MARIADB_ROOT_PASSWORD=***"), "{shown}");
        assert!(shown.contains("-e URL=***"), "{shown}");
        // Alles andere bleibt lesbar.
        assert!(shown.contains("--name taurigon-mariadb"), "{shown}");
        assert!(shown.ends_with(" img"), "{shown}");
    }

    #[test]
    fn redact_handles_long_forms_and_passthrough() {
        let shown = redact_args(&strings(&[
            "create",
            "--env",
            "PW=x1",
            "--env=TOKEN=x2",
            "-e",
            "HOME",
            "img",
        ]));
        assert_eq!(shown, "create --env PW=*** --env=TOKEN=*** -e HOME img");
    }

    #[test]
    fn redact_leaves_other_commands_untouched() {
        // Bei exec ist -e Teil des Kommandos im Container.
        let args = strings(&["exec", "c", "mariadb", "-e", "SELECT 1=1"]);
        assert_eq!(redact_args(&args), args.join(" "));
        let args = strings(&["rm", "-f", "taurigon-redis"]);
        assert_eq!(redact_args(&args), "rm -f taurigon-redis");
        assert_eq!(redact_args(&[]), "");
    }

    #[test]
    fn managed_label_parts_match_label() {
        assert_eq!(
            format!("{MANAGED_LABEL_KEY}={MANAGED_LABEL_VALUE}"),
            MANAGED_LABEL
        );
        assert_eq!(
            managed_label_args("taurigon-proxy"),
            [
                "container",
                "inspect",
                "--format",
                "{{index .Config.Labels \"taurigon\"}}",
                "taurigon-proxy"
            ]
        );
    }

    #[test]
    fn parse_state_maps_running_only() {
        assert_eq!(parse_state("running"), ContainerState::Running);
        for raw in ["exited", "created", "paused", "stopped", "dead", ""] {
            assert_eq!(parse_state(raw), ContainerState::Stopped, "{raw:?}");
        }
    }

    /// Führt `script` per `sh` über die Streaming-Logik aus.
    async fn stream(script: &str) -> (EngineResult<()>, Vec<progress::ImageProgress>) {
        let events = std::sync::Mutex::new(Vec::new());
        let sink = |p| events.lock().unwrap().push(p);
        let mut reporter = Reporter::start("img", Phase::Build, &sink);
        let args = ["-c".to_string(), script.to_string()];
        let result = run_cli_streaming("sh", &args, &mut reporter, BUILD_LOG_TAIL).await;
        finish_progress(reporter, &result);
        (result, events.into_inner().unwrap())
    }

    #[tokio::test]
    async fn streaming_reports_steps_and_ends_with_done() {
        use progress::ProgressState::{Done, Running};

        let (result, events) = stream("echo 'STEP 1/2: RUN a'; echo 'STEP 2/2: RUN b'").await;
        assert!(result.is_ok());
        assert_eq!(events.first().unwrap().state, Running);
        assert_eq!(events.last().unwrap().state, Done);
        let steps: Vec<_> = events.iter().filter_map(|e| e.step).collect();
        assert_eq!(steps, [1, 2]);
    }

    #[tokio::test]
    async fn streaming_drains_both_pipes_and_keeps_the_error_tail() {
        use progress::ProgressState::{Error, Running};

        // Weit mehr als ein Pipe-Puffer je Strom.
        let script = "i=0; while [ $i -lt 20000 ]; do echo out$i; echo err$i >&2; \
                      i=$((i+1)); done; exit 1";
        let (result, events) = stream(script).await;
        let Err(EngineError::CommandFailed { stderr, .. }) = result else {
            panic!("Fehler erwartet");
        };
        assert_eq!(stderr.lines().count(), BUILD_LOG_TAIL);
        // Die Reihenfolge zwischen beiden Pipes ist nicht festgelegt.
        assert!(stderr.ends_with("19999"));
        assert!(events.len() < 1000, "gedrosselt: {}", events.len());
        assert_eq!(events.last().unwrap().state, Error);
        assert!(events.last().unwrap().line.ends_with("19999"));
        let running = events.iter().filter(|e| e.state == Running).count();
        assert_eq!(running, events.len() - 1);
    }

    #[test]
    fn error_line_prefers_the_summary_of_the_builder() {
        let podman = "make: *** Error 2\nError: building at STEP x\nnachlauf";
        assert_eq!(error_line(podman), "Error: building at STEP x");
        assert_eq!(error_line("a\nöööö"), "öööö");
    }

    #[tokio::test]
    async fn missing_binary_still_ends_the_operation() {
        use progress::ProgressState::{Error, Running};

        let events = std::sync::Mutex::new(Vec::new());
        let sink = |p: progress::ImageProgress| events.lock().unwrap().push(p.state);
        let result = pull_image_with("taurigon-fehlt", "img", &sink).await;
        assert!(matches!(result, Err(EngineError::BinaryNotFound(_))));
        assert_eq!(*events.lock().unwrap(), [Running, Error]);
    }
}
