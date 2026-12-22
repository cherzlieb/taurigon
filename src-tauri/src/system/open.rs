//! # URLs und Ordner öffnen
//!
//! Öffnet eine Web-URL im Standardbrowser bzw. einen Ordner im Dateimanager
//! über `xdg-open` – ohne Shell, mit Argumentliste.
//!
//! Unter WSL erkennen die xdg-utils die Umgebung selbst und öffnen URLs im
//! Windows-Standardbrowser bzw. Ordner im Windows-Explorer. Taurigon braucht
//! dafür keine eigene Logik; der `PATH` des App-Prozesses ist unverändert
//! (bereinigt wird er nur für Engine-Aufrufe, siehe [`super::path`]).
//!
//! Auf `xdg-open` wird kurz ([`WAIT_TIMEOUT`]) gewartet: Endet es mit Fehler,
//! gibt es eine verständliche Meldung (statt still nichts zu tun). Läuft es
//! nach dem Timeout noch (z. B. ein Browser im Vordergrund), gilt das als
//! Erfolg. Ist unter WSL das Starten von Windows-Programmen kaputt
//! (WSL-Interop), nennt die Meldung die Abhilfe (siehe [`interop_broken`]).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::path::is_wsl;

/// Programm zum Öffnen.
const XDG_OPEN: &str = "xdg-open";

/// So lange wird auf das Ende von `xdg-open` gewartet.
pub(crate) const WAIT_TIMEOUT: Duration = Duration::from_secs(5);

/// Maximale Länge der übernommenen Fehlerausgabe.
const MAX_STDERR: usize = 300;

/// binfmt-Registrierungen, über die WSL Windows-Programme startet (ältere
/// WSL-Versionen: `WSLInterop`, neuere mit systemd: `WSLInterop-late`).
const WSL_INTEROP_BINFMT: [&str; 2] = [
    "/proc/sys/fs/binfmt_misc/WSLInterop",
    "/proc/sys/fs/binfmt_misc/WSLInterop-late",
];

/// Fehlermeldung bei deaktiviertem WSL-Interop.
pub(crate) const ERR_WSL_INTEROP: &str = "Windows-Programme können aus WSL gerade nicht \
     gestartet werden (WSL-Interop ist deaktiviert). Abhilfe: \
     `sudo systemctl restart systemd-binfmt` oder in Windows `wsl --shutdown`.";

/// Adresse des Repositorys, das einzige nicht lokale Ziel.
const REPOSITORY_URL: &str = "https://github.com/cherzlieb/taurigon";

/// Was geöffnet werden soll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OpenTarget {
    /// Eine Web-URL (vorher mit [`validate_url`] geprüft).
    Url(String),
    /// Ein Ordner (Linux-Pfad).
    Folder(PathBuf),
    /// Das Repository ([`REPOSITORY_URL`], fest, daher ohne Prüfung).
    Repository,
}

impl OpenTarget {
    /// Das Argument für `xdg-open`.
    fn arg(&self) -> OsString {
        match self {
            OpenTarget::Url(u) => u.into(),
            OpenTarget::Folder(p) => p.clone().into_os_string(),
            OpenTarget::Repository => REPOSITORY_URL.into(),
        }
    }
}

/// Fehlermeldung für abgelehnte URLs.
const ERR_URL: &str =
    "Nur lokale Projekt-URLs (http/https auf localhost bzw. *.localhost) können geöffnet werden.";

/// Prüft eine URL zum Öffnen im Browser per Allowlist – die App öffnet nur
/// Projekt-URLs:
///
/// - Schema `http://` oder `https://` (klein geschrieben),
/// - Host `localhost`, `<label>.….localhost` (Labels `a-z0-9-`, nicht leer)
///   oder `127.0.0.1`; kein Userinfo (`@`),
/// - optional `:<port>` (nur Ziffern, 1–65535),
/// - Pfad/Query/Fragment nur aus `A-Za-z0-9._~/?#=&%-`, `%` nur mit zwei
///   Hex-Ziffern.
///
/// # Errors
/// Verständliche deutsche Meldung.
pub(crate) fn validate_url(url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .ok_or_else(|| ERR_URL.to_string())?;
    let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(split);
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if !is_allowed_host(host) || !port.is_none_or(is_valid_port) || !is_allowed_tail(tail) {
        return Err(ERR_URL.to_string());
    }
    Ok(())
}

/// `localhost`, `*.localhost` (Labels `a-z0-9-`) oder `127.0.0.1`.
fn is_allowed_host(host: &str) -> bool {
    if host == "localhost" || host == "127.0.0.1" {
        return true;
    }
    host.strip_suffix(".localhost").is_some_and(|labels| {
        labels.split('.').all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    })
}

/// Port: nur Ziffern, 1–65535.
fn is_valid_port(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|p| p > 0)
}

/// Pfad/Query/Fragment: nur `A-Za-z0-9._~/?#=&%-`, `%` + zwei Hex-Ziffern.
fn is_allowed_tail(tail: &str) -> bool {
    let bytes = tail.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            let hex = |j: usize| bytes.get(j).is_some_and(u8::is_ascii_hexdigit);
            if !(hex(i + 1) && hex(i + 2)) {
                return false;
            }
            i += 3;
            continue;
        }
        if !(b.is_ascii_alphanumeric() || b"._~/?#=&-".contains(&b)) {
            return false;
        }
        i += 1;
    }
    true
}

/// Öffnet eine (geprüfte) URL bzw. einen Ordner per `xdg-open`, ohne den
/// aufrufenden (async) Thread zu blockieren.
///
/// # Errors
/// Verständliche deutsche Meldung, wenn das Öffnen scheitert.
pub(crate) async fn open(target: OpenTarget) -> Result<(), String> {
    tokio::task::spawn_blocking(move || open_blocking(target))
        .await
        .map_err(|e| format!("Öffnen fehlgeschlagen: {e}"))?
}

/// Blockierende Variante von [`open`].
fn open_blocking(target: OpenTarget) -> Result<(), String> {
    if let OpenTarget::Url(url) = &target {
        validate_url(url)?;
    }
    log::info!("Öffne {target:?} mit {XDG_OPEN}");
    run_with_timeout(OsStr::new(XDG_OPEN), &[target.arg()], WAIT_TIMEOUT).map_err(|e| {
        let interop_registered = WSL_INTEROP_BINFMT.iter().any(|p| Path::new(p).exists());
        failure_message(&target, e, is_wsl(), interop_registered)
    })
}

/// Fehler beim Ausführen des Öffnen-Programms.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RunError {
    /// Programm konnte nicht gestartet werden (z. B. nicht installiert).
    Spawn(String),
    /// Programm endete mit Fehler.
    Failed {
        /// Exit-Code (falls vorhanden).
        code: Option<i32>,
        /// Gekürzte Fehlerausgabe.
        stderr: String,
    },
}

/// Startet `program args…` und wartet höchstens `timeout` auf das Ende.
///
/// Läuft der Prozess danach noch, gilt das als Erfolg; er wird in einem
/// Hintergrund-Thread eingesammelt (keine Zombies).
///
/// stderr liest ein eigener Drain-Thread bis EOF ([`super::process::drain`]):
/// Das Warten blockiert so nie (auch wenn ein Enkelprozess, z. B. der
/// Browser, stderr erbt), und die Pipe bleibt offen, solange er läuft (kein
/// SIGPIPE).
pub(crate) fn run_with_timeout(
    program: &OsStr,
    args: &[OsString],
    timeout: Duration,
) -> Result<(), RunError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RunError::Spawn(e.to_string()))?;
    let stderr_rx = child
        .stderr
        .take()
        .map(|pipe| super::process::drain(pipe, MAX_STDERR * 4));

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let stderr = stderr_rx
                    .and_then(|rx| rx.recv_timeout(super::process::DRAIN_GRACE).ok())
                    .unwrap_or_default();
                let stderr: String = stderr.trim().chars().take(MAX_STDERR).collect();
                return Err(RunError::Failed {
                    code: status.code(),
                    stderr,
                });
            }
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                // Läuft noch → Erfolg. Der Drain-Thread liest stderr weiter
                // bis EOF (Pipe bleibt offen); Prozess später einsammeln.
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            Err(e) => return Err(RunError::Spawn(e.to_string())),
        }
    }
}

/// Diagnose: Scheitert das Öffnen, weil WSL keine Windows-Programme starten
/// kann? (reine Funktion)
///
/// Zutreffend, wenn unter WSL die binfmt-Registrierung für Windows-Programme
/// fehlt, oder wenn die Fehlerausgabe „Exec format error“ enthält (so
/// scheitert der Start einer `.exe` ohne Interop).
///
/// # Arguments
/// * `is_wsl`             - Läuft die App unter WSL?
/// * `interop_registered` - `WSLInterop`/`WSLInterop-late` in binfmt_misc vorhanden.
/// * `stderr`             - Fehlerausgabe bzw. Startfehler des Öffnen-Programms.
pub(crate) fn interop_broken(is_wsl: bool, interop_registered: bool, stderr: &str) -> bool {
    (is_wsl && !interop_registered) || stderr.contains("Exec format error")
}

/// Verständliche Meldung zu einem gescheiterten Öffnen.
fn failure_message(
    target: &OpenTarget,
    err: RunError,
    is_wsl: bool,
    interop_registered: bool,
) -> String {
    let detail = match &err {
        RunError::Spawn(e) => e.as_str(),
        RunError::Failed { stderr, .. } => stderr.as_str(),
    };
    if interop_broken(is_wsl, interop_registered, detail) {
        return ERR_WSL_INTEROP.to_string();
    }
    let base = match target {
        OpenTarget::Url(_) | OpenTarget::Repository => {
            "Kein Browser gefunden – bitte einen Browser installieren oder die \
             Umgebungsvariable BROWSER setzen."
        }
        OpenTarget::Folder(_) => {
            "Kein Dateimanager gefunden – der Ordner konnte nicht geöffnet werden."
        }
    };
    match err {
        RunError::Spawn(e) => format!("{base} ({XDG_OPEN} konnte nicht gestartet werden: {e})"),
        RunError::Failed { stderr, .. } if !stderr.is_empty() => {
            format!("{base} ({XDG_OPEN}: {stderr})")
        }
        RunError::Failed { code, .. } => {
            let code = code.map_or_else(|| "?".to_string(), |c| c.to_string());
            format!("{base} ({XDG_OPEN} endete mit Exit-Code {code})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(u: &str) -> OpenTarget {
        OpenTarget::Url(u.into())
    }

    fn failed(stderr: &str) -> RunError {
        RunError::Failed {
            code: Some(3),
            stderr: stderr.into(),
        }
    }

    #[test]
    fn target_is_passed_as_single_argument() {
        assert_eq!(
            url("http://a.localhost:8080/?x=1&y=2").arg(),
            OsString::from("http://a.localhost:8080/?x=1&y=2")
        );
        assert_eq!(
            OpenTarget::Folder("/home/u/my projects/shop".into()).arg(),
            OsString::from("/home/u/my projects/shop")
        );
    }

    #[test]
    fn repository_is_fixed_and_not_openable_as_url() {
        assert_eq!(
            OpenTarget::Repository.arg(),
            OsString::from("https://github.com/cherzlieb/taurigon")
        );
        assert!(validate_url(REPOSITORY_URL).is_err());
    }

    #[test]
    fn url_allowlist() {
        for ok in [
            "http://shop.localhost:8080",
            "https://shop.localhost:8443/pfad?a=1&b=2",
            "http://localhost",
            "http://localhost:8080/",
            "https://127.0.0.1:8443/x",
            "http://my-shop.localhost",
            "http://a.b-2.localhost:1/",
            "http://shop.localhost:65535/a_b~c.d/e?f=g#h",
            "http://shop.localhost/%2Fx%a0",
            "http://shop.localhost?x",
            "http://shop.localhost#top",
        ] {
            assert_eq!(validate_url(ok), Ok(()), "{ok:?}");
        }
        for bad in [
            "",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ftp://x",
            "-http://x",
            "--help",
            "HTTP://x",
            " http://x",
            "http://x y",
            "http://x\ty",
            "http://x\n",
            "http://x\r\nfoo",
            "http://x\u{0}",
            "http://x\u{7f}",
            "http://x\u{a0}",
            // Fremde Hosts.
            "http://example.com",
            "http://localhost.example.com",
            "http://shop.localhost.evil",
            "http://127.0.0.2",
            "http://[::1]:8080",
            "http://0.0.0.0",
            "http://LOCALHOST",
            "http://Shop.localhost",
            "http://.localhost",
            "http://a..localhost",
            "http://shop_x.localhost",
            "http://",
            "https://:8080",
            // Userinfo.
            "http://user@shop.localhost",
            "http://evil.com@localhost",
            "http://shop.localhost@evil.com",
            // Port.
            "http://shop.localhost:",
            "http://shop.localhost:0",
            "http://shop.localhost:65536",
            "http://shop.localhost:80a",
            "http://shop.localhost:+80",
            "http://shop.localhost:80:81",
            // Pfad/Query/Fragment.
            "http://shop.localhost/a b",
            "http://shop.localhost/a'b",
            "http://shop.localhost/a\"b",
            "http://shop.localhost/<script>",
            "http://shop.localhost/a;b",
            "http://shop.localhost/$(id)",
            "http://shop.localhost/a`b",
            "http://shop.localhost/a\\b",
            "http://shop.localhost/%",
            "http://shop.localhost/%2",
            "http://shop.localhost/%zz",
            "http://shop.localhost/ä",
            "http://shop.localhost/a+b",
        ] {
            assert!(validate_url(bad).is_err(), "{bad:?}");
        }
        assert_eq!(validate_url("http://example.com").unwrap_err(), ERR_URL);
    }

    #[test]
    fn stderr_of_lingering_grandchild_does_not_block() {
        // Der Enkel erbt stderr und hält es offen; der Fehler kommt trotzdem
        // zügig zurück.
        let start = Instant::now();
        let err = run_sh("echo kaputt >&2; sleep 3 & exit 2", WAIT_TIMEOUT).unwrap_err();
        assert!(
            matches!(err, RunError::Failed { code: Some(2), .. }),
            "{err:?}"
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    /// Startet `/bin/sh -c <script>` (statt xdg-open).
    fn run_sh(script: &str, timeout: Duration) -> Result<(), RunError> {
        run_with_timeout(
            OsStr::new("/bin/sh"),
            &["-c".into(), script.into()],
            timeout,
        )
    }

    #[test]
    fn successful_exit_is_ok() {
        assert_eq!(run_sh("exit 0", WAIT_TIMEOUT), Ok(()));
    }

    #[test]
    fn failing_exit_is_reported_with_stderr() {
        let err = run_sh("echo 'no method available' >&2; exit 3", WAIT_TIMEOUT).unwrap_err();
        assert_eq!(err, failed("no method available"));
        let msg = failure_message(&url("http://x"), err, false, false);
        assert!(msg.starts_with("Kein Browser gefunden"), "{msg}");
        assert!(msg.contains("BROWSER"), "{msg}");
        assert!(msg.contains("xdg-open: no method available"), "{msg}");
    }

    #[test]
    fn nonzero_exit_is_an_error() {
        assert!(matches!(
            run_sh("exit 1", WAIT_TIMEOUT),
            Err(RunError::Failed { code: Some(1), .. })
        ));
    }

    #[test]
    fn still_running_after_timeout_counts_as_success() {
        let start = Instant::now();
        assert_eq!(run_sh("sleep 2", Duration::from_millis(100)), Ok(()));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn missing_program_is_reported() {
        let err = run_with_timeout(
            OsStr::new("/nonexistent/taurigon-open-test"),
            &[],
            WAIT_TIMEOUT,
        )
        .unwrap_err();
        assert!(matches!(err, RunError::Spawn(_)), "{err:?}");
        let msg = failure_message(&OpenTarget::Folder("/x".into()), err, false, false);
        assert!(msg.starts_with("Kein Dateimanager gefunden"), "{msg}");
        assert!(msg.contains("konnte nicht gestartet werden"), "{msg}");
    }

    #[test]
    fn failure_without_stderr_names_exit_code() {
        let err = RunError::Failed {
            code: Some(4),
            stderr: String::new(),
        };
        let msg = failure_message(&url("http://x"), err, false, false);
        assert!(msg.contains("Exit-Code 4"), "{msg}");
    }

    // ---- Diagnose WSL-Interop ------------------------------------------------

    #[test]
    fn interop_diagnosis() {
        // WSL ohne binfmt-Registrierung.
        assert!(interop_broken(true, false, ""));
        assert!(interop_broken(true, false, "no method available"));
        // Typische Fehlerausgabe, auch wenn die Registrierung „da“ ist.
        let exec = "/usr/bin/xdg-open: line 1: /mnt/c/Windows/explorer.exe: \
                    cannot execute binary file: Exec format error";
        assert!(interop_broken(true, true, exec));
        assert!(interop_broken(
            false,
            true,
            "Exec format error (os error 8)"
        ));
        // Alles in Ordnung bzw. normales Linux.
        assert!(!interop_broken(true, true, "no method available"));
        assert!(!interop_broken(false, false, ""));
        assert!(!interop_broken(false, true, "no method available"));
    }

    #[test]
    fn interop_problem_replaces_browser_message() {
        for (is_wsl, registered, err) in [
            (true, false, failed("")),
            (true, true, failed("explorer.exe: Exec format error")),
            (
                true,
                true,
                RunError::Spawn("Exec format error (os error 8)".into()),
            ),
        ] {
            for target in [url("http://x"), OpenTarget::Folder("/x".into())] {
                let msg = failure_message(&target, err_clone(&err), is_wsl, registered);
                assert_eq!(msg, ERR_WSL_INTEROP);
            }
        }
        assert!(ERR_WSL_INTEROP.starts_with("Windows-Programme können aus WSL"));
        assert!(ERR_WSL_INTEROP.contains("sudo systemctl restart systemd-binfmt"));
        assert!(ERR_WSL_INTEROP.contains("wsl --shutdown"));
        assert!(!ERR_WSL_INTEROP.contains("  "), "{ERR_WSL_INTEROP}");

        // Ohne Interop-Problem bleibt es bei der Browser-Meldung.
        let msg = failure_message(&url("http://x"), failed("kaputt"), true, true);
        assert!(msg.starts_with("Kein Browser gefunden"), "{msg}");
    }

    fn err_clone(e: &RunError) -> RunError {
        match e {
            RunError::Spawn(s) => RunError::Spawn(s.clone()),
            RunError::Failed { code, stderr } => RunError::Failed {
                code: *code,
                stderr: stderr.clone(),
            },
        }
    }
}
