//! # Kindprozesse mit Timeout
//!
//! Kleine Helfer, um Hilfsprogramme (`wslpath`, `certutil.exe`, `xdg-open`)
//! ohne Shell zu starten, ohne den aufrufenden Thread unbegrenzt zu
//! blockieren.
//!
//! Ausgaben werden in einem eigenen Drain-Thread bis EOF gelesen ([`drain`]).
//! So blockiert das Warten nie, auch wenn ein Enkelprozess die Pipe erbt
//! und offen hält. Die Pipe bleibt bis EOF geöffnet (kein SIGPIPE für noch
//! laufende Prozesse).

use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// Wartezeit auf den Drain-Thread, nachdem der Prozess beendet ist. Hält
/// ein Enkelprozess die Pipe offen, wird danach ohne (vollständige) Ausgabe
/// weitergemacht.
pub(crate) const DRAIN_GRACE: Duration = Duration::from_millis(500);

/// Abfrageintervall für `try_wait`.
const POLL: Duration = Duration::from_millis(50);

/// Liest `reader` in einem eigenen Thread bis EOF und schickt danach die
/// ersten `limit` Bytes (verlustfrei als UTF-8 interpretiert) über den
/// Channel. Der Rest wird gelesen und verworfen.
pub(crate) fn drain<R: Read + Send + 'static>(mut reader: R, limit: usize) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = limit.saturating_sub(kept.len());
                    kept.extend_from_slice(&buf[..n.min(room)]);
                }
            }
        }
        // Empfänger kann schon weg sein (Timeout) – kein Fehler.
        let _ = tx.send(String::from_utf8_lossy(&kept).into_owned());
    });
    rx
}

/// Ergebnis von [`run_captured`].
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Prozess beendet.
    Exited {
        /// Exit-Code (`None` bei Ende per Signal).
        code: Option<i32>,
        /// Anfang von stdout (siehe [`drain`]).
        stdout: String,
    },
    /// Prozess konnte nicht gestartet werden.
    SpawnFailed(String),
    /// Zeitlimit überschritten; der Prozess wurde beendet.
    TimedOut,
}

/// Startet `program args…` (stdin/stderr: `/dev/null`), liest stdout und
/// wartet höchstens `timeout`. Danach wird der Prozess beendet.
///
/// # Arguments
/// * `stdout_limit` - Maximal übernommene Bytes von stdout.
pub(crate) fn run_captured(
    program: &Path,
    args: &[OsString],
    timeout: Duration,
    stdout_limit: usize,
) -> Outcome {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return Outcome::SpawnFailed(e.to_string()),
    };
    let stdout = child.stdout.take().map(|out| drain(out, stdout_limit));

    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = stdout
                    .and_then(|rx| rx.recv_timeout(DRAIN_GRACE).ok())
                    .unwrap_or_default();
                return Outcome::Exited {
                    code: status.code(),
                    stdout,
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Outcome::TimedOut;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str, timeout: Duration) -> Outcome {
        run_captured(
            Path::new("/bin/sh"),
            &["-c".into(), script.into()],
            timeout,
            16,
        )
    }

    #[test]
    fn captures_stdout_and_exit_code() {
        assert_eq!(
            sh("printf hallo; exit 3", Duration::from_secs(5)),
            Outcome::Exited {
                code: Some(3),
                stdout: "hallo".into()
            }
        );
    }

    #[test]
    fn stdout_is_limited_but_fully_drained() {
        // 100 kB Ausgabe: würde ohne Drain die Pipe füllen und blockieren.
        let out = sh(
            "head -c 100000 /dev/zero | tr '\\0' x; exit 0",
            Duration::from_secs(5),
        );
        assert_eq!(
            out,
            Outcome::Exited {
                code: Some(0),
                stdout: "x".repeat(16)
            }
        );
    }

    #[test]
    fn timeout_kills_the_process() {
        let start = Instant::now();
        assert_eq!(sh("sleep 5", Duration::from_millis(100)), Outcome::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn grandchild_holding_the_pipe_does_not_block() {
        // Der Enkel erbt stdout und hält es 3 s offen.
        let start = Instant::now();
        let out = sh("sleep 3 & exit 0", Duration::from_secs(5));
        assert!(
            matches!(out, Outcome::Exited { code: Some(0), .. }),
            "{out:?}"
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn missing_program_is_reported() {
        assert!(matches!(
            run_captured(
                Path::new("/nonexistent/taurigon-test"),
                &[],
                Duration::from_secs(1),
                16
            ),
            Outcome::SpawnFailed(_)
        ));
    }

    #[test]
    fn drain_keeps_only_the_limit() {
        let rx = drain(std::io::Cursor::new(b"abcdef".to_vec()), 3);
        assert_eq!(rx.recv_timeout(Duration::from_secs(1)).unwrap(), "abc");
    }
}
