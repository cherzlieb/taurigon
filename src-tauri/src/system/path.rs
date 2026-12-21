//! # PATH für Container-Engine-Aufrufe
//!
//! Unter WSL hängt Windows seine `PATH`-Einträge (`/mnt/c/...`) an den Linux-
//! `PATH` an – oft 50 und mehr Verzeichnisse auf einem langsamen
//! Netzwerk-Dateisystem. Podman sucht beim Start nacheinander neun OCI-
//! Runtimes (krun, runc, kata, …) im `PATH`; jede erfolglose Suche läuft über
//! all diese Verzeichnisse. Ergebnis: **2–4 Sekunden pro Podman-Aufruf**
//! (statt ~0,03 s), und Taurigon ruft Podman für jeden Status einzeln auf.
//!
//! Für die Engine-Prozesse wird deshalb ein bereinigter `PATH` ohne
//! `/mnt/…`-Einträge verwendet. Das Verzeichnis, in dem `podman` bzw. `docker`
//! liegt, bleibt erhalten (z. B. Docker Desktop unter `/mnt/c/...`). Auf
//! normalem Linux ändert sich nichts.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Entfernt alle Einträge unter `/mnt` aus einer `PATH`-Liste, außer
/// `keep(verzeichnis)` liefert `true`. Die Reihenfolge bleibt erhalten.
///
/// # Arguments
/// * `path` - Ursprünglicher `PATH`-Wert.
/// * `keep` - Entscheidet für ein `/mnt`-Verzeichnis, ob es bleiben muss.
pub(crate) fn filter_windows_mounts(path: &OsStr, keep: impl Fn(&Path) -> bool) -> OsString {
    let kept: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|dir| !dir.starts_with("/mnt") || keep(dir))
        .collect();
    std::env::join_paths(kept).unwrap_or_else(|_| path.to_os_string())
}

/// Sucht ein ausführbares Programm in einer `PATH`-Liste.
///
/// Windows-Einträge unter `/mnt` (WSL) werden übersprungen – dort liegen
/// keine nutzbaren Linux-Programme, und die Suche wäre langsam. Relative
/// Einträge (z. B. `.`) werden ignoriert.
pub(crate) fn find_in_path(path: &OsStr, program: &str) -> Option<PathBuf> {
    let cleaned = filter_windows_mounts(path, |_| false);
    std::env::split_paths(&cleaned)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(program))
        .find(|candidate| is_executable(candidate))
}

/// Sucht ein Programm im `PATH` des App-Prozesses (siehe [`find_in_path`]).
pub(crate) fn find_program(program: &str) -> Option<PathBuf> {
    find_in_path(&std::env::var_os("PATH")?, program)
}

/// Datei existiert und ist ausführbar.
pub(crate) fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Läuft die App unter WSL?
pub(crate) fn is_wsl() -> bool {
    std::env::var_os("WSL_DISTRO_NAME").is_some()
        || std::env::var_os("WSL_INTEROP").is_some()
        || Path::new("/proc/sys/fs/binfmt_misc/WSLInterop").exists()
}

/// Bereinigter `PATH` für Engine-Prozesse.
///
/// # Returns
/// `Some(path)`, wenn unter WSL `/mnt`-Einträge entfernt wurden (wird einmal
/// berechnet und gemerkt); sonst `None` – dann bleibt der `PATH` unverändert.
pub(crate) fn engine_path() -> Option<&'static OsString> {
    static PATH: OnceLock<Option<OsString>> = OnceLock::new();
    PATH.get_or_init(|| {
        if !is_wsl() {
            return None;
        }
        let path = std::env::var_os("PATH")?;
        let cleaned = filter_windows_mounts(&path, |dir| {
            dir.join("podman").is_file() || dir.join("docker").is_file()
        });
        (cleaned != path).then_some(cleaned)
    })
    .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filtered(path: &str, keep: impl Fn(&Path) -> bool) -> String {
        filter_windows_mounts(OsStr::new(path), keep)
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn windows_mounts_are_removed_and_order_is_kept() {
        let path =
            "/usr/bin:/mnt/c/Windows/system32:/home/u/.cargo/bin:/mnt/c/Program Files/Git/cmd:/bin";
        assert_eq!(
            filtered(path, |_| false),
            "/usr/bin:/home/u/.cargo/bin:/bin"
        );
    }

    #[test]
    fn mount_with_the_engine_binary_is_kept() {
        let path = "/usr/bin:/mnt/c/Docker/bin:/mnt/c/Windows";
        assert_eq!(
            filtered(path, |d| d == Path::new("/mnt/c/Docker/bin")),
            "/usr/bin:/mnt/c/Docker/bin"
        );
    }

    #[test]
    fn path_without_mounts_is_unchanged() {
        let path = "/usr/local/bin:/usr/bin:/bin";
        assert_eq!(filtered(path, |_| false), path);
    }

    #[test]
    fn similar_prefix_is_not_a_mount() {
        // „/mntx“ ist kein Unterverzeichnis von „/mnt“.
        assert_eq!(filtered("/mntx/bin:/mnt/c/x", |_| false), "/mntx/bin");
    }
}
