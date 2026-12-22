//! # Fortschritt bei Image-Download und -Build
//!
//! Liest die Ausgabe von `pull`/`build` zeilenweise und meldet sie als
//! [`ImageProgress`] an eine Senke. Die Engine kennt dabei kein Tauri: die
//! Anwendung hängt ihre Senke beim Start mit [`set_sink`] ein, ohne Senke
//! (Tests) verfallen die Meldungen.

use std::collections::VecDeque;
use std::process::{ExitStatus, Stdio};
use std::sync::OnceLock;
use std::time::Duration;

use serde::Serialize;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::time::Instant;

/// Art des Vorgangs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// Image wird aus der Registry geladen.
    Pull,
    /// Image wird lokal gebaut.
    Build,
}

/// Zustand des Vorgangs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProgressState {
    /// Läuft noch.
    Running,
    /// Erfolgreich beendet.
    Done,
    /// Fehlgeschlagen oder abgebrochen.
    Error,
}

/// Eine Fortschrittsmeldung (Payload des Events `image-progress`).
#[derive(Debug, Clone, Serialize)]
pub struct ImageProgress {
    /// Name des Images.
    pub image: String,
    /// Download oder Build.
    pub phase: Phase,
    /// Zustand.
    pub state: ProgressState,
    /// Ausgabezeile (bereinigt und gekürzt, darf leer sein).
    pub line: String,
    /// Aktueller Bau-Schritt, falls die Zeile einen nennt.
    pub step: Option<u32>,
    /// Anzahl der Bau-Schritte, falls die Zeile sie nennt.
    pub total: Option<u32>,
}

/// Empfänger der Fortschrittsmeldungen.
pub type Sink<'s> = dyn Fn(ImageProgress) + Send + Sync + 's;

static SINK: OnceLock<Box<Sink<'static>>> = OnceLock::new();

/// Hängt die Senke der Anwendung ein (nur der erste Aufruf wirkt).
pub fn set_sink(sink: impl Fn(ImageProgress) + Send + Sync + 'static) {
    let _ = SINK.set(Box::new(sink));
}

/// Leitet eine Meldung an die eingehängte Senke weiter.
pub(crate) fn global_sink(progress: ImageProgress) {
    if let Some(sink) = SINK.get() {
        sink(progress);
    }
}

/// Mindestabstand zwischen zwei `running`-Meldungen. Ein neuer Bau-Schritt
/// wird sofort gemeldet.
const EMIT_INTERVAL: Duration = Duration::from_millis(100);

/// Höchstzahl der Sofortmeldungen bei Schrittwechsel je Vorgang; danach gilt
/// auch für sie [`EMIT_INTERVAL`].
const MAX_STEP_EMITS: u32 = 100;

/// Anweisungen, mit denen eine Schritt-Zeile des Builders weitergeht.
const INSTRUCTIONS: [&str; 19] = [
    "ADD",
    "ARG",
    "CMD",
    "COMMIT",
    "COPY",
    "ENTRYPOINT",
    "ENV",
    "EXPOSE",
    "FROM",
    "HEALTHCHECK",
    "LABEL",
    "MAINTAINER",
    "ONBUILD",
    "RUN",
    "SHELL",
    "STOPSIGNAL",
    "USER",
    "VOLUME",
    "WORKDIR",
];

/// Maximale Zeichenzahl einer gemeldeten Zeile.
const MAX_LINE_CHARS: usize = 300;

/// Maximale Zeichenzahl einer Zeile in der Fehlermeldung.
const MAX_TAIL_CHARS: usize = 2000;

/// Maximale Bytezahl, die je Zeile gepuffert wird.
const MAX_LINE_BYTES: usize = 8 * 1024;

/// Meldet den Verlauf **eines** Vorgangs: `running` zu Beginn und genau ein
/// `done` oder `error` am Ende – auch wenn der Vorgang abgebrochen wird
/// (dann beim Verwerfen).
pub(crate) struct Reporter<'a> {
    sink: &'a Sink<'a>,
    image: String,
    phase: Phase,
    /// Wegen des Mindestabstands zurückgehaltene neueste Zeile.
    pending: Option<ImageProgress>,
    last_emit: Instant,
    last_step: Option<(u32, u32)>,
    /// Bisherige Sofortmeldungen wegen Schrittwechsels.
    step_emits: u32,
    /// Höchste bisher gesehene BuildKit-Stufe `stage-N`.
    last_stage: u32,
    finished: bool,
}

impl<'a> Reporter<'a> {
    /// Beginnt einen Vorgang und meldet sofort `running`.
    pub(crate) fn start(image: &str, phase: Phase, sink: &'a Sink<'a>) -> Self {
        let reporter = Self {
            sink,
            image: image.to_string(),
            phase,
            pending: None,
            last_emit: Instant::now(),
            last_step: None,
            step_emits: 0,
            last_stage: 0,
            finished: false,
        };
        (reporter.sink)(reporter.event(ProgressState::Running, String::new(), None));
        reporter
    }

    fn event(&self, state: ProgressState, line: String, step: Option<(u32, u32)>) -> ImageProgress {
        ImageProgress {
            image: self.image.clone(),
            phase: self.phase,
            state,
            line,
            step: step.map(|s| s.0),
            total: step.map(|s| s.1),
        }
    }

    /// Verarbeitet eine bereinigte Ausgabezeile.
    fn line(&mut self, line: &str) {
        let step = match self.phase {
            Phase::Build => self.step_of(line),
            Phase::Pull => None,
        };
        let event = self.event(ProgressState::Running, truncate(line, MAX_LINE_CHARS), step);
        let mut immediate = false;
        if step.is_some() && step != self.last_step {
            self.last_step = step;
            immediate = self.step_emits < MAX_STEP_EMITS;
            self.step_emits += 1;
        }
        self.pending = Some(event);
        if immediate || self.last_emit.elapsed() >= EMIT_INTERVAL {
            self.flush();
        }
    }

    /// Schritt einer Zeile, soweit er zum Fortschritt des Ergebnis-Images
    /// gehört. BuildKit baut Stufen parallel: benannte Stufen (Hilfsstufen
    /// wie `composer`) und ältere `stage-N` zählen nicht.
    fn step_of(&mut self, line: &str) -> Option<(u32, u32)> {
        let (stage, step) = parse_step(line)?;
        if let Some(stage) = stage {
            let number = stage.strip_prefix("stage-")?.parse().ok()?;
            if number < self.last_stage {
                return None;
            }
            self.last_stage = number;
        }
        Some(step)
    }

    /// Wann eine zurückgehaltene Zeile fällig ist.
    fn deadline(&self) -> Option<Instant> {
        self.pending
            .as_ref()
            .map(|_| self.last_emit + EMIT_INTERVAL)
    }

    fn flush(&mut self) {
        if let Some(event) = self.pending.take() {
            self.last_emit = Instant::now();
            (self.sink)(event);
        }
    }

    /// Schließt den Vorgang ab. `error` ist die Zeile für den Fehlerfall.
    pub(crate) fn finish(mut self, error: Option<&str>) {
        self.flush();
        self.finished = true;
        let (state, line) = match error {
            None => (ProgressState::Done, String::new()),
            Some(line) => (ProgressState::Error, truncate(line, MAX_LINE_CHARS)),
        };
        (self.sink)(self.event(state, line, None));
    }
}

impl Drop for Reporter<'_> {
    fn drop(&mut self) {
        if !self.finished {
            (self.sink)(self.event(ProgressState::Error, "Abgebrochen".into(), None));
        }
    }
}

/// Zerlegt einen Byte-Strom an `\n` und `\r` in bereinigte, nicht leere
/// Zeilen. Überlange Zeilen werden abgeschnitten.
///
/// Jede Zeile geht an `on_line` (Live-Anzeige). In `finals` landen nur die
/// bleibenden Zeilen: per `\r` überschriebene Zwischenstände fehlen dort.
#[derive(Default)]
struct LineSplitter {
    buf: Vec<u8>,
    /// Mit `\r` beendete Zeile, die noch überschrieben werden kann.
    overwritable: Option<String>,
    finals: Vec<String>,
}

impl LineSplitter {
    fn push(&mut self, chunk: &[u8], mut on_line: impl FnMut(&str)) {
        for &byte in chunk {
            if byte == b'\n' || byte == b'\r' {
                self.terminate(byte == b'\n', &mut on_line);
            } else if self.buf.len() < MAX_LINE_BYTES {
                self.buf.push(byte);
            }
        }
    }

    /// Gibt am Ende des Stroms eine angefangene Zeile aus.
    fn end(&mut self, on_line: impl FnMut(&str)) {
        self.terminate(false, on_line);
        self.finals.extend(self.overwritable.take());
    }

    fn terminate(&mut self, newline: bool, mut on_line: impl FnMut(&str)) {
        let line = clean_line(&String::from_utf8_lossy(&self.buf));
        self.buf.clear();
        if !line.is_empty() {
            on_line(&line);
            self.overwritable = Some(line);
        }
        // `\r\n` ist ein gewöhnliches Zeilenende.
        if newline {
            self.finals.extend(self.overwritable.take());
        }
    }
}

/// Übernimmt die bleibenden Zeilen in das auf `max` Zeilen begrenzte Ende.
fn keep_tail(tail: &mut VecDeque<String>, finals: &mut Vec<String>, max: usize) {
    for line in finals.drain(..) {
        tail.push_back(truncate(&line, MAX_TAIL_CHARS));
        if tail.len() > max {
            tail.pop_front();
        }
    }
}

/// Entfernt ANSI-Sequenzen, Steuerzeichen und Leerraum am Ende.
fn clean_line(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: endet mit einem Zeichen zwischen `@` und `~`.
                Some('[') => {
                    chars.by_ref().find(|c| ('@'..='~').contains(c));
                }
                // OSC, DCS u. ä.: enden mit BEL oder `ESC \`.
                Some(']' | 'P' | '^' | '_') => skip_osc(&mut chars),
                // Mit Zwischenzeichen, z. B. `ESC ( B`: bis zum Schlusszeichen.
                Some(' '..='/') => {
                    chars.by_ref().find(|c| !(' '..='/').contains(c));
                }
                // Zwei Zeichen, z. B. `ESC 7`.
                _ => {}
            },
            '\t' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// Überliest den Rest einer OSC-Sequenz.
fn skip_osc(chars: &mut std::str::Chars<'_>) {
    if chars.find(|&c| c == '\u{7}' || c == '\u{1b}') == Some('\u{1b}') {
        chars.next();
    }
}

fn truncate(line: &str, max: usize) -> String {
    match line.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_string(),
    }
}

/// Liest `Schritt/Gesamt` (und bei BuildKit den Stufennamen) aus einer
/// Schritt-Zeile des Builders, die am Zeilenanfang stehen muss: Podman
/// (`STEP 3/9: RUN …`), Docker BuildKit (`#7 [2/9] …`, `#7 [stage-1 2/9] …`)
/// und der klassische Docker-Builder (`Step 2/9 : RUN …`).
///
/// Bei Podman-Mehrstufenbuilds (`[1/2] STEP …`) zählt nur die letzte Stufe,
/// sonst spränge der Balken auf 100 % und wieder zurück.
fn parse_step(line: &str) -> Option<(Option<&str>, (u32, u32))> {
    if let Some(buildkit) = line.strip_prefix('#') {
        let (id, tail) = buildkit.split_once(" [")?;
        id.parse::<u32>().ok()?;
        let (inside, _) = tail.split_once(']')?;
        let (stage, fraction) = match inside.rsplit_once(' ') {
            Some((stage, fraction)) => (Some(stage.trim()), fraction),
            None => (None, inside),
        };
        return Some((stage, parse_fraction(fraction)?));
    }

    let mut rest = line;
    if let Some(prefixed) = rest.strip_prefix('[') {
        let (stage, tail) = prefixed.split_once("] ")?;
        let (current, stages) = parse_fraction(stage)?;
        if current != stages {
            return None;
        }
        rest = tail;
    }
    let (fraction, instruction) = match rest.strip_prefix("STEP ") {
        Some(podman) => podman.split_once(": ")?,
        None => rest.strip_prefix("Step ")?.split_once(" : ")?,
    };
    let word = instruction.split_whitespace().next()?;
    INSTRUCTIONS
        .iter()
        .any(|i| i.eq_ignore_ascii_case(word))
        .then_some(())?;
    Some((None, parse_fraction(fraction)?))
}

/// `n/m` mit `n <= m` und `m > 0`.
fn parse_fraction(text: &str) -> Option<(u32, u32)> {
    let (step, total) = text.split_once('/')?;
    let (step, total) = (step.parse().ok()?, total.parse().ok()?);
    (total > 0 && step <= total).then_some((step, total))
}

/// Führt `cmd` aus, leert stdout und stderr gleichzeitig und meldet jede
/// Zeile an den `reporter`.
///
/// # Returns
/// Exit-Status und die letzten `tail` bleibenden Zeilen: beim Build aus stdout
/// und stderr in Ankunftsreihenfolge (Fehler aus `RUN` stehen auf stdout),
/// beim Download nur aus stderr.
pub(crate) async fn run_streaming(
    mut cmd: Command,
    reporter: &mut Reporter<'_>,
    tail: usize,
) -> std::io::Result<(ExitStatus, String)> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdout = child.stdout.take().expect("stdout ist eine Pipe");
    let mut stderr = child.stderr.take().expect("stderr ist eine Pipe");

    let mut out_buf = vec![0; 4096];
    let mut err_buf = vec![0; 4096];
    let mut out_lines = LineSplitter::default();
    let mut err_lines = LineSplitter::default();
    let mut kept = VecDeque::new();
    let keep_stdout = reporter.phase == Phase::Build;
    let (mut out_open, mut err_open) = (true, true);

    while out_open || err_open {
        let deadline = reporter.deadline();
        tokio::select! {
            read = stdout.read(&mut out_buf), if out_open => {
                match read {
                    Ok(n) if n > 0 => out_lines.push(&out_buf[..n], |l| reporter.line(l)),
                    _ => {
                        out_lines.end(|l| reporter.line(l));
                        out_open = false;
                    }
                }
                if keep_stdout {
                    keep_tail(&mut kept, &mut out_lines.finals, tail);
                } else {
                    out_lines.finals.clear();
                }
            },
            read = stderr.read(&mut err_buf), if err_open => {
                match read {
                    Ok(n) if n > 0 => err_lines.push(&err_buf[..n], |l| reporter.line(l)),
                    _ => {
                        err_lines.end(|l| reporter.line(l));
                        err_open = false;
                    }
                }
                keep_tail(&mut kept, &mut err_lines.finals, tail);
            },
            _ = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now)),
                if deadline.is_some() => reporter.flush(),
        }
    }

    let status = child.wait().await?;
    Ok((status, Vec::from(kept).join("\n")))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn steps_are_read_from_build_lines() {
        for (line, expected) in [
            ("STEP 3/9: RUN apk add git", Some((None, (3, 9)))),
            ("[2/2] STEP 1/4: FROM alpine", Some((None, (1, 4)))),
            ("Step 2/9 : ARG PHP_VERSION", Some((None, (2, 9)))),
            ("#7 [2/9] RUN apk add git", Some((None, (2, 9)))),
            (
                "#12 [stage-1 10/11] COPY . .",
                Some((Some("stage-1"), (10, 11))),
            ),
            ("#1 [internal] load build definition", None),
            ("#7 0.512 fetch [1/3] index", None),
            ("Copying blob sha256:1234", None),
            ("STEP a/b:", None),
        ] {
            assert_eq!(parse_step(line), expected, "{line}");
        }
    }

    #[test]
    fn output_of_run_commands_is_not_a_step() {
        for line in [
            "Step 1/3: migrating",
            "Step 1/3 : migrating",
            "STEP 1/3: migrating",
            "  STEP 1/3: RUN x",
            "STEP 4/3: RUN x",
            "STEP 0/0: RUN x",
            "#7 [4/3] RUN x",
        ] {
            assert_eq!(parse_step(line), None, "{line}");
        }
    }

    /// Gemeldete Schritte zu den Build-Zeilen.
    fn steps(input: &[&str]) -> Vec<(u32, u32)> {
        let events = Mutex::new(Vec::new());
        let sink = |p: ImageProgress| events.lock().unwrap().push(p);
        let mut reporter = Reporter::start("x", Phase::Build, &sink);
        for line in input {
            reporter.line(line);
            reporter.flush();
        }
        reporter.finish(None);
        let events = events.into_inner().unwrap();
        events.iter().filter_map(|e| e.step.zip(e.total)).collect()
    }

    #[test]
    fn only_the_final_stage_counts() {
        let podman = [
            "[1/2] STEP 1/1: FROM composer AS composer",
            "[2/2] STEP 1/3: FROM php",
            "[2/2] STEP 2/3: RUN x",
        ];
        assert_eq!(steps(&podman), [(1, 3), (2, 3)]);
        let buildkit = [
            "#5 [composer 1/1] FROM composer",
            "#6 [stage-1 1/4] FROM php",
            "#7 [stage-0 2/2] RUN y",
            "#8 [stage-1 2/4] RUN x",
        ];
        assert_eq!(steps(&buildkit), [(1, 4), (2, 4)]);
    }

    #[test]
    fn immediate_step_messages_are_capped() {
        let events = Mutex::new(0);
        let sink = |_: ImageProgress| *events.lock().unwrap() += 1;
        let mut reporter = Reporter::start("x", Phase::Build, &sink);
        let start = Instant::now();
        for i in 1..=1000 {
            reporter.line(&format!("STEP {i}/1000: RUN x"));
        }
        let intervals = start.elapsed().as_millis() / EMIT_INTERVAL.as_millis();
        let count = *events.lock().unwrap();
        assert!(
            count <= 1 + MAX_STEP_EMITS as u128 + intervals,
            "{count} Meldungen"
        );
    }

    #[test]
    fn escape_sequences_are_removed_completely() {
        assert_eq!(
            clean_line("\x1b(Ba\x1b)0b\x1b7c\x1bP1;2\x1b\\d\x1b[0m\x1b(B"),
            "abcd"
        );
    }

    #[test]
    fn overwritten_states_do_not_fill_the_tail() {
        let mut splitter = LineSplitter::default();
        let mut live = 0;
        splitter.push(b"error: x\r\n1%\r2%\r3%\r\x1b[Kdone\n50%\r\n9%\r", |_| {
            live += 1
        });
        splitter.end(|_| live += 1);
        assert_eq!(splitter.finals, ["error: x", "done", "50%", "9%"]);
        assert_eq!(live, 7);
    }

    #[tokio::test]
    async fn build_tail_contains_both_streams_in_arrival_order() {
        let script = "echo 'make: *** Error 2'; sleep 0.2; echo 'Error: building' >&2; exit 1";
        let (_, tail) = run_script(script, 5).await;
        assert_eq!(tail, "make: *** Error 2\nError: building");
    }

    #[test]
    fn lines_are_split_and_cleaned() {
        let mut splitter = LineSplitter::default();
        let mut lines = Vec::new();
        splitter.push(b"\x1b[32ma\x1b[0m\r\n10%\r50", |l| {
            lines.push(l.to_string())
        });
        splitter.push(b"%\n\x1b]0;title\x07b\tc  \nrest", |l| {
            lines.push(l.to_string())
        });
        splitter.end(|l| lines.push(l.to_string()));
        assert_eq!(lines, ["a", "10%", "50%", "b c", "rest"]);
    }

    #[test]
    fn long_lines_are_limited() {
        let mut splitter = LineSplitter::default();
        splitter.push(&vec![b'x'; MAX_LINE_BYTES * 3], |_| {});
        assert_eq!(splitter.buf.len(), MAX_LINE_BYTES);
        assert_eq!(truncate("äöü", 2), "äö…");
        assert_eq!(truncate("äö", 2), "äö");
    }

    #[test]
    fn dropped_reporter_ends_with_error() {
        let events = Mutex::new(Vec::new());
        let sink = |p: ImageProgress| events.lock().unwrap().push(p.state);
        drop(Reporter::start("x", Phase::Pull, &sink));
        assert_eq!(
            *events.lock().unwrap(),
            [ProgressState::Running, ProgressState::Error]
        );
    }

    #[test]
    fn payload_matches_the_frontend_contract() {
        let event = ImageProgress {
            image: "x".into(),
            phase: Phase::Build,
            state: ProgressState::Running,
            line: String::new(),
            step: Some(1),
            total: None,
        };
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "image": "x", "phase": "build", "state": "running",
                "line": "", "step": 1, "total": null
            })
        );
    }

    /// Führt `script` per `sh` aus und liefert Meldungen und stderr-Ende.
    async fn run_script(script: &str, tail: usize) -> (Vec<ImageProgress>, String) {
        let events = Mutex::new(Vec::new());
        let sink = |p: ImageProgress| events.lock().unwrap().push(p);
        let mut reporter = Reporter::start("x", Phase::Build, &sink);
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        let (status, stderr) = run_streaming(cmd, &mut reporter, tail).await.unwrap();
        reporter.finish((!status.success()).then_some("kaputt"));
        (events.into_inner().unwrap(), stderr)
    }

    fn lines(events: &[ImageProgress]) -> Vec<&str> {
        events
            .iter()
            .map(|e| e.line.as_str())
            .filter(|l| !l.is_empty())
            .collect()
    }

    #[test]
    fn held_back_line_is_sent_before_done_and_nothing_follows() {
        let events = Mutex::new(Vec::new());
        let sink = |p: ImageProgress| events.lock().unwrap().push((p.state, p.line));
        let mut reporter = Reporter::start("x", Phase::Pull, &sink);
        reporter.line("zurückgehalten");
        reporter.finish(None);
        assert_eq!(
            *events.lock().unwrap(),
            [
                (ProgressState::Running, String::new()),
                (ProgressState::Running, "zurückgehalten".to_string()),
                (ProgressState::Done, String::new()),
            ]
        );
    }

    #[tokio::test]
    async fn held_back_line_is_sent_while_the_process_is_silent() {
        let events = Mutex::new(Vec::new());
        let sink = |p: ImageProgress| events.lock().unwrap().push((Instant::now(), p.line));
        let mut reporter = Reporter::start("x", Phase::Pull, &sink);
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo a; sleep 1"]);
        run_streaming(cmd, &mut reporter, 1).await.unwrap();
        let end = Instant::now();
        let events = events.lock().unwrap();
        let (at, _) = events.iter().find(|(_, l)| l == "a").expect("Zeile fehlt");
        assert!(end - *at > Duration::from_millis(500));
    }

    #[tokio::test]
    async fn cancelled_operation_ends_with_exactly_one_error() {
        let events = Mutex::new(Vec::new());
        let sink = |p: ImageProgress| events.lock().unwrap().push(p.state);
        let operation = async {
            let mut reporter = Reporter::start("x", Phase::Pull, &sink);
            let mut cmd = Command::new("sh");
            // `exec`, damit beim Abbruch kein Enkelprozess übrig bleibt.
            cmd.args(["-c", "echo a; exec sleep 2"]).kill_on_drop(true);
            let _ = run_streaming(cmd, &mut reporter, 1).await;
            reporter.finish(None);
        };
        let timed_out = tokio::time::timeout(Duration::from_millis(400), operation)
            .await
            .is_err();
        assert!(timed_out);
        let events = events.into_inner().unwrap();
        let (last, before) = events.split_last().unwrap();
        assert_eq!(*last, ProgressState::Error);
        assert!(before.iter().all(|s| *s == ProgressState::Running));
    }

    #[tokio::test]
    async fn invalid_utf8_and_unterminated_lines_are_kept() {
        let (events, stderr) = run_script("printf 'a\\377b' >&2; exit 1", 5).await;
        assert_eq!(stderr, "a\u{fffd}b");
        assert_eq!(lines(&events), ["a\u{fffd}b", "kaputt"]);
    }

    #[tokio::test]
    async fn huge_line_without_newline_is_bounded() {
        let script = "head -c 5000000 /dev/zero | tr '\\0' x >&2";
        let (events, stderr) = run_script(script, 5).await;
        assert_eq!(stderr.chars().count(), MAX_TAIL_CHARS + 1);
        assert!(events
            .iter()
            .all(|e| e.line.chars().count() <= MAX_LINE_CHARS + 1));
        assert_eq!(events.last().unwrap().state, ProgressState::Done);
    }

    #[test]
    fn characters_split_across_chunks_survive() {
        let mut splitter = LineSplitter::default();
        let mut lines = Vec::new();
        let text = "Größe\r\n".as_bytes();
        for byte in text {
            splitter.push(std::slice::from_ref(byte), |l| lines.push(l.to_string()));
        }
        assert_eq!(lines, ["Größe"]);
    }
}
