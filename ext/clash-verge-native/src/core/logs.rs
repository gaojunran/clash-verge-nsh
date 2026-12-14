//! P2-C/P3: what the core says.
//!
//! Two sinks, as upstream has (`src-tauri/src/core/manager/state.rs:290`): the ring the
//! shell reads with `coreLogs()`, and `<home>/logs/sidecar/sidecar_latest.log`, which
//! outlives the process and the app for whoever has to read it afterwards.
//!
//! P3 turns each mihomo logrus line into a `LogEntry` (time, level, msg, kind) and keeps
//! the newest 1000 (upstream's `MAX_LOG_NUM`); the file still holds the core's raw lines.

use std::{
    collections::VecDeque,
    fs::{File, OpenOptions},
    io::Write as _,
    sync::{Mutex, OnceLock},
};

use super::LogEntry;
use crate::store::dirs::Paths;

const CAPACITY: usize = 1000;

#[derive(Default)]
struct LogBuffer {
    entries: VecDeque<LogEntry>,
}

impl LogBuffer {
    fn clear(&mut self) {
        self.entries.clear();
    }

    fn push(&mut self, entry: LogEntry) {
        self.entries.push_back(entry);
        while self.entries.len() > CAPACITY {
            self.entries.pop_front();
        }
    }

    fn list(&self) -> Vec<LogEntry> {
        self.entries.iter().cloned().collect()
    }
}

static RING: OnceLock<Mutex<LogBuffer>> = OnceLock::new();
static SIDECAR: Mutex<Option<File>> = Mutex::new(None);

fn ring() -> &'static Mutex<LogBuffer> {
    RING.get_or_init(|| Mutex::new(LogBuffer::default()))
}

/// Opens this run's log file and empties the ring: what the shell shows is the core that
/// is running, not the one before it.
pub fn prepare(paths: &Paths) -> Result<(), String> {
    ring()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clear();
    let path = paths.logs.join("sidecar").join("sidecar_latest.log");
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    *SIDECAR.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(file);
    Ok(())
}

/// One line the core wrote: parsed into the structured ring, and kept raw in the file.
pub fn append(line: String) {
    if line.trim().is_empty() {
        return;
    }
    ring()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .push(parse(&line));
    let mut file = SIDECAR.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(file) = file.as_mut() {
        // `File` writes through to the OS: no buffer to flush, so a crash keeps the line.
        let _ = writeln!(file, "{line}");
    }
}

/// The structured ring, oldest first.
pub fn entries() -> Vec<LogEntry> {
    ring()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .list()
}

/// Parses one logrus `key=value` line; anything else is kept whole with no level.
pub fn parse(line: &str) -> LogEntry {
    match fields(line) {
        Some((time, level, Some(msg))) => LogEntry {
            time: time.unwrap_or_default(),
            level: normalize_level(level.as_deref()),
            kind: classify(&msg).to_owned(),
            msg,
        },
        _ => LogEntry {
            time: String::new(),
            level: "unknown".into(),
            kind: classify(line).to_owned(),
            msg: line.to_owned(),
        },
    }
}

/// Classifies a message by its mihomo log shape. The rules live in one place because
/// mihomo's wording can change between releases; known shapes were captured from a real
/// core (`tests/fixtures/core.log`).
pub fn classify(msg: &str) -> &'static str {
    let trimmed = msg.trim_start();
    if trimmed.starts_with("[TCP]")
        || trimmed.starts_with("[UDP]")
        || (msg.contains(" --> ") && (msg.contains(" match ") || msg.contains(" using ")))
    {
        return "connection";
    }
    if trimmed.starts_with("[Rule]") {
        return "rule";
    }
    if trimmed.starts_with("[DNS]") {
        return "dns";
    }
    let lower = msg.to_ascii_lowercase();
    if lower.contains("listening at")
        || lower.contains("initial configuration")
        || lower.contains("configuration complete")
        || lower.contains("geodata")
        || lower.contains("geosite")
        || lower.contains("restful api")
        || lower.contains("sniffer")
        || lower.contains("shutting down")
    {
        return "core";
    }
    if lower.contains("provider")
        || lower.contains("proxy")
        || lower.contains("healthcheck")
        || lower.contains("health check")
        || lower.contains("dial ")
        || lower.contains("tunnel")
    {
        return "proxy";
    }
    if lower.contains("config")
        || lower.contains("start initial")
        || lower.contains("mihomo")
        || lower.contains("load")
    {
        return "core";
    }
    "other"
}

fn normalize_level(raw: Option<&str>) -> String {
    let level = raw.unwrap_or_default().to_ascii_lowercase();
    match level.as_str() {
        "" => "unknown".into(),
        "warn" => "warning".into(),
        "err" => "error".into(),
        "inf" => "info".into(),
        "dbg" => "debug".into(),
        "panic" => "fatal".into(),
        _ => level,
    }
}

/// Reads the `time`, `level` and `msg` fields of a logrus line. Returns `None` when
/// the line is not a sequence of `key=value` fields (a raw stderr line), so the caller
/// can preserve it whole.
fn fields(line: &str) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut time = None;
    let mut level = None;
    let mut msg = None;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && bytes[i] != b' ' {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' || key_start == i {
            return None;
        }
        let key = &line[key_start..i];
        i += 1;

        let value = if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let mut text = String::new();
            let mut closed = false;
            while i < bytes.len() {
                match bytes[i] {
                    b'"' => {
                        i += 1;
                        closed = true;
                        break;
                    }
                    b'\\' => {
                        i += 1;
                        i = unescape(bytes, i, &mut text)?;
                    }
                    _ => {
                        let ch = line[i..].chars().next()?;
                        text.push(ch);
                        i += ch.len_utf8();
                    }
                }
            }
            if !closed || (i < bytes.len() && bytes[i] != b' ') {
                return None;
            }
            text
        } else {
            let value_start = i;
            while i < bytes.len() && bytes[i] != b' ' {
                i += 1;
            }
            line[value_start..i].to_owned()
        };

        match key {
            "time" => time = Some(value),
            "level" => level = Some(value),
            "msg" => msg = Some(value),
            _ => {}
        }
    }

    Some((time, level, msg))
}

/// The escape sequences Go's `strconv.Quote` emits inside a logrus quoted value.
fn unescape(bytes: &[u8], i: usize, out: &mut String) -> Option<usize> {
    let escape = *bytes.get(i)?;
    match escape {
        b'a' => {
            out.push('\u{7}');
            Some(i + 1)
        }
        b'b' => {
            out.push('\u{8}');
            Some(i + 1)
        }
        b'f' => {
            out.push('\u{c}');
            Some(i + 1)
        }
        b'n' => {
            out.push('\n');
            Some(i + 1)
        }
        b'r' => {
            out.push('\r');
            Some(i + 1)
        }
        b't' => {
            out.push('\t');
            Some(i + 1)
        }
        b'v' => {
            out.push('\u{b}');
            Some(i + 1)
        }
        b'\\' => {
            out.push('\\');
            Some(i + 1)
        }
        b'"' => {
            out.push('"');
            Some(i + 1)
        }
        b'\'' => {
            out.push('\'');
            Some(i + 1)
        }
        b'x' => {
            let end = i + 3;
            let code =
                u32::from_str_radix(std::str::from_utf8(bytes.get(i + 1..end)?).ok()?, 16).ok()?;
            out.push(char::from_u32(code)?);
            Some(end)
        }
        b'u' => {
            let end = i + 5;
            let code =
                u32::from_str_radix(std::str::from_utf8(bytes.get(i + 1..end)?).ok()?, 16).ok()?;
            out.push(char::from_u32(code)?);
            Some(end)
        }
        b'U' => {
            let end = i + 9;
            let code =
                u32::from_str_radix(std::str::from_utf8(bytes.get(i + 1..end)?).ok()?, 16).ok()?;
            out.push(char::from_u32(code)?);
            Some(end)
        }
        b'0'..=b'7' => {
            let end = i + 3;
            let code =
                u32::from_str_radix(std::str::from_utf8(bytes.get(i..end)?).ok()?, 8).ok()?;
            out.push(char::from_u32(code)?);
            Some(end)
        }
        other => {
            // A lone escape is still a character logrus could have quoted; keep it
            // rather than dropping the rest of the line.
            out.push(char::from(other));
            Some(i + 1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{append, classify, entries, parse, prepare};
    use crate::store::dirs::Paths;

    // The ring and the file are the process's, so one test covers both behaviours.
    #[test]
    fn structured_lines_reach_the_ring_and_the_file_until_the_next_run() {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let paths = Paths::at(tmp.path());
        prepare(&paths).expect("the log file opens");

        append("start".into());
        append("  ".into());
        let logged = entries();
        assert_eq!(logged.len(), 1, "a blank line is noise");
        assert_eq!(logged[0].msg, "start");
        assert_eq!(logged[0].level, "unknown");
        let file = std::fs::read_to_string(paths.logs.join("sidecar").join("sidecar_latest.log"))
            .expect("the log file is readable");
        assert_eq!(file, "start\n", "the file holds the core's own lines");

        let mut buffer = super::LogBuffer::default();
        for index in 0..1005 {
            buffer.push(parse(&format!(
                "time=\"2026-12-15T00:00:00Z\" level=info msg=\"line {index}\""
            )));
        }
        let logged = buffer.list();
        assert_eq!(logged.len(), 1000, "the ring keeps the newest 1000");
        assert_eq!(logged[0].msg, "line 5");
        assert_eq!(logged[999].msg, "line 1004");

        append("after".into());
        assert!(entries().iter().any(|entry| entry.msg == "after"));
        prepare(&paths).expect("the log file opens again");
        assert!(
            entries().is_empty(),
            "the shell shows the core that runs now"
        );
        let file = std::fs::read_to_string(paths.logs.join("sidecar").join("sidecar_latest.log"))
            .expect("the log file is readable");
        assert!(
            file.is_empty(),
            "the file is this run's, not the last one's"
        );
    }

    #[test]
    fn a_real_capture_parses_into_time_level_msg_and_kind() {
        let fixture = include_str!("../../tests/fixtures/core.log");
        let lines: Vec<_> = fixture.lines().map(parse).collect();

        let first = &lines[0];
        assert_eq!(first.time, "2026-12-15T00:12:53.677373096+08:00");
        assert_eq!(first.level, "info");
        assert_eq!(first.msg, "Start initial configuration in progress");
        assert_eq!(first.kind, "core");

        let rule = lines
            .iter()
            .find(|entry| entry.msg == "[Rule] use default rules")
            .expect("the capture has a rule line");
        assert_eq!(rule.level, "debug");
        assert_eq!(rule.kind, "rule");

        let connection = lines
            .iter()
            .find(|entry| entry.msg.starts_with("[TCP]"))
            .expect("the capture has a connection line");
        assert_eq!(connection.level, "info");
        assert_eq!(connection.kind, "connection");
        assert!(connection.msg.contains(" --> "));

        let shutdown = lines
            .iter()
            .find(|entry| entry.msg == "Mihomo shutting down")
            .expect("the capture has a warning line");
        assert_eq!(shutdown.level, "warning");
        assert_eq!(shutdown.kind, "core");
    }

    #[test]
    fn quoted_escapes_bare_values_and_non_logrus_lines_are_handled() {
        let escaped = parse(
            r#"time="2026-12-15T00:00:00Z" level=WARN msg="a \"quote\", a \\ slash and a\nnewline" error="extra field""#,
        );
        assert_eq!(escaped.time, "2026-12-15T00:00:00Z");
        assert_eq!(escaped.level, "warning");
        assert_eq!(escaped.msg, "a \"quote\", a \\ slash and a\nnewline");

        let bare = parse("level=debug msg=hello time=2026-12-15T00:00:01Z");
        assert_eq!(bare.time, "2026-12-15T00:00:01Z");
        assert_eq!(bare.level, "debug");
        assert_eq!(bare.msg, "hello");

        let empty = parse(r#"time="2026-12-15T00:00:00Z" level=info msg="""#);
        assert_eq!(empty.msg, "");
        assert_eq!(empty.level, "info");

        let raw = parse("plain stderr line without logrus fields");
        assert_eq!(raw.time, "");
        assert_eq!(raw.level, "unknown");
        assert_eq!(raw.msg, "plain stderr line without logrus fields");

        let broken = parse(r#"time="2026-12-15T00:00:00Z" level=info msg="unterminated"#);
        assert_eq!(broken.time, "");
        assert_eq!(broken.level, "unknown");
        assert_eq!(
            broken.msg,
            r#"time="2026-12-15T00:00:00Z" level=info msg="unterminated"#
        );
    }

    #[test]
    fn classification_separates_connection_rule_dns_proxy_and_core() {
        assert_eq!(
            classify("[TCP] 127.0.0.1:43200 --> 127.0.0.1:18081 match Match using DIRECT"),
            "connection"
        );
        assert_eq!(
            classify("[UDP] 127.0.0.1:53 --> 8.8.8.8:53 match Match using DIRECT"),
            "connection"
        );
        assert_eq!(classify("[Rule] use default rules"), "rule");
        assert_eq!(classify("[DNS] resolve example.com"), "dns");
        assert_eq!(
            classify("Start initial compatible provider Select"),
            "proxy"
        );
        assert_eq!(classify("dial proxy node-a error"), "proxy");
        assert_eq!(classify("Geodata Loader mode: memconservative"), "core");
        assert_eq!(
            classify("Mixed(http+socks) proxy listening at: 127.0.0.1:41937"),
            "core"
        );
        assert_eq!(classify("Mihomo shutting down"), "core");
        assert_eq!(classify("Auth success from 127.0.0.1:43200 -> "), "other");
    }
}
