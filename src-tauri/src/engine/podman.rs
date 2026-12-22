//! # Podman-Engine
//!
//! Implementierung des [`ContainerEngine`]-Traits für Podman.
//!
//! Podman ist die **bevorzugte** Engine, weil es rootless standardmäßig
//! sicherer ist. Die eigentliche Kommando-Logik liegt in den geteilten
//! `cli_*`-Funktionen im Elternmodul; diese Struct delegiert nur dorthin.

use async_trait::async_trait;

use super::{
    cli_build_image, cli_container_image, cli_container_is_managed, cli_container_status,
    cli_ensure_network, cli_exec, cli_image_exists, cli_logs, cli_published_container_ports,
    cli_run_container, run_cli_unit, ContainerEngine, ContainerSpec, ContainerStatus, EngineResult,
};
use crate::system::inspector::ContainerEngineKind;

/// Container-Engine auf Basis der `podman`-CLI.
pub struct PodmanEngine {
    /// Ob SELinux enforcing ist (steuert das `:Z`-Volume-Flag).
    selinux_enforcing: bool,
    /// Läuft Podman ohne root?
    rootless: bool,
}

impl PodmanEngine {
    /// Der Name des Binaries im `PATH`.
    const BINARY: &'static str = "podman";

    /// Erstellt eine neue Podman-Engine.
    ///
    /// # Arguments
    /// * `selinux_enforcing` - Aus der Systeminspektion; steuert `:Z`.
    pub fn new(selinux_enforcing: bool, rootless: bool) -> Self {
        Self {
            selinux_enforcing,
            rootless,
        }
    }
}

#[async_trait]
impl ContainerEngine for PodmanEngine {
    fn kind(&self) -> ContainerEngineKind {
        ContainerEngineKind::Podman
    }

    async fn ensure_network(&self) -> EngineResult<()> {
        cli_ensure_network(Self::BINARY).await
    }

    async fn run_container(&self, spec: &ContainerSpec) -> EngineResult<String> {
        cli_run_container(Self::BINARY, spec, self.selinux_enforcing).await
    }

    async fn start_container(&self, name: &str) -> EngineResult<()> {
        run_cli_unit(Self::BINARY, vec!["start".into(), name.into()]).await
    }

    async fn stop_container(&self, name: &str) -> EngineResult<()> {
        run_cli_unit(Self::BINARY, vec!["stop".into(), name.into()]).await
    }

    async fn restart_container(&self, name: &str) -> EngineResult<()> {
        run_cli_unit(Self::BINARY, vec!["restart".into(), name.into()]).await
    }

    async fn remove_container(&self, name: &str, force: bool) -> EngineResult<()> {
        let mut args = vec!["rm".into()];
        if force {
            args.push("-f".into());
        }
        args.push(name.into());
        run_cli_unit(Self::BINARY, args).await
    }

    async fn container_status(&self, name: &str) -> EngineResult<ContainerStatus> {
        cli_container_status(Self::BINARY, name).await
    }

    async fn container_is_managed(&self, name: &str) -> EngineResult<bool> {
        cli_container_is_managed(Self::BINARY, name).await
    }

    async fn published_container_ports(&self, name: &str) -> EngineResult<Option<Vec<u16>>> {
        cli_published_container_ports(Self::BINARY, name).await
    }

    async fn container_image(&self, name: &str) -> EngineResult<Option<String>> {
        cli_container_image(Self::BINARY, name).await
    }

    async fn build_image(
        &self,
        image: &str,
        containerfile: &str,
        build_args: &[(&str, &str)],
    ) -> EngineResult<()> {
        cli_build_image(Self::BINARY, image, containerfile, build_args).await
    }

    fn web_userns(&self) -> Option<String> {
        self.rootless.then(|| "keep-id:uid=82,gid=82".to_string())
    }

    async fn remove_image(&self, image: &str) -> EngineResult<()> {
        run_cli_unit(Self::BINARY, vec!["rmi".into(), image.into()]).await
    }

    async fn image_exists(&self, image: &str) -> EngineResult<bool> {
        cli_image_exists(Self::BINARY, image).await
    }

    async fn pull_image(&self, image: &str) -> EngineResult<()> {
        run_cli_unit(Self::BINARY, vec!["pull".into(), image.into()]).await
    }

    async fn exec(&self, name: &str, cmd: &[&str]) -> EngineResult<String> {
        cli_exec(Self::BINARY, name, cmd).await
    }

    async fn logs(&self, name: &str, tail: u32) -> EngineResult<String> {
        cli_logs(Self::BINARY, name, tail).await
    }
}
