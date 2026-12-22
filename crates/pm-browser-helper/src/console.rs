//! What each page wrote to its console, kept for the reader to add to a prompt.
//!
//! The helper asks the engine to report the console of a page through the
//! DevTools protocol once the page exists. Messages of the helper's own
//! scripts, which answer through the console, are not kept. Everything here
//! runs on the engine's UI thread.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::{cdp, scripts};

/// The most lines kept for a page.
const KEPT: usize = 500;

/// The most lines a capture of the console holds.
pub const MOST_LINES: usize = 200;

/// The most characters of one line a capture of the console holds.
pub const LONGEST_LINE: usize = 1000;

/// The most frames of a call stack a line keeps.
const MOST_FRAMES: usize = 12;

/// The time now, in milliseconds since the epoch.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}

/// A whole number from a protocol value that may be written as a fraction.
fn whole(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|number| number as i64))
}

/// A call stack of the protocol as lines: one `at function (address:line:column)` to a line, at most twelve, or empty.
fn stack_text(trace: &Value) -> String {
    let Some(frames) = trace.get("callFrames").and_then(Value::as_array) else {
        return String::new();
    };
    frames
        .iter()
        .take(MOST_FRAMES)
        .map(|frame| {
            let name = frame
                .get("functionName")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or("(anonymous)");
            let url = frame
                .get("url")
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
                .unwrap_or("<anonymous>");
            let line = whole(frame.get("lineNumber")).unwrap_or(0) + 1;
            let column = whole(frame.get("columnNumber")).unwrap_or(0) + 1;
            format!("at {name} ({url}:{line}:{column})")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where a protocol call stack or location points, as `address:line:column`; empty without an address, and only the address without a line. Lines and columns count from 0.
fn source_text(url: &str, line: Option<i64>, column: Option<i64>) -> String {
    if url.is_empty() {
        return String::new();
    }
    match line {
        None => url.to_string(),
        Some(line) => format!("{url}:{}:{}", line + 1, column.unwrap_or(0) + 1),
    }
}

/// One line of a console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// Its number, counting up from 1 for the page and never reused; zero until the console keeps it.
    pub seq: u64,
    /// When it was written, in milliseconds since the epoch.
    pub at_ms: u64,
    /// How serious it is: `error`, `warning`, `info`, `log` or `debug`.
    pub level: String,
    /// What it says.
    pub text: String,
    /// Where it came from, as `address:line`, or nothing.
    pub source: String,
    /// Where it came from, as `address:line:column`, or nothing.
    pub place: String,
    /// The call stack, one frame to a line, for uncaught exceptions, errors and traces; empty otherwise.
    pub stack: String,
    /// Whether it is an exception nothing caught.
    pub uncaught: bool,
}

impl Line {
    /// A line of `level` that says `text` and came from `source`, without a place, a stack or a number.
    fn new(level: &str, text: String, source: String) -> Self {
        Self {
            seq: 0,
            at_ms: 0,
            level: level.to_string(),
            text,
            source,
            place: String::new(),
            stack: String::new(),
            uncaught: false,
        }
    }
}

thread_local! {
    /// The lines of every page's console, oldest first.
    static LINES: RefCell<HashMap<u32, VecDeque<Line>>> = RefCell::new(HashMap::new());
    /// The number the last line of every page's console got.
    static SEQUENCE: RefCell<HashMap<u32, u64>> = RefCell::new(HashMap::new());
}

/// The level of a console message of the protocol's `type`.
fn level_of(kind: &str) -> &'static str {
    match kind {
        "error" | "assert" => "error",
        "warning" | "warn" => "warning",
        "info" => "info",
        "debug" | "verbose" | "trace" => "debug",
        _ => "log",
    }
}

/// What a console argument of the protocol says: its string, its value as JSON, or its description.
fn said(argument: &Value) -> String {
    match argument.get("value") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => argument
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        Some(other) => other.to_string(),
    }
}

/// Where a call stack starts, as `address:line`, or nothing without one.
fn first_frame(trace: &Value) -> String {
    let frame = trace.pointer("/callFrames/0");
    let url = frame
        .and_then(|frame| frame.get("url"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let line = frame
        .and_then(|frame| frame.get("lineNumber"))
        .and_then(Value::as_u64)
        .map_or(0, |line| line + 1);
    if url.is_empty() {
        String::new()
    } else {
        format!("{url}:{line}")
    }
}

/// Text as one line: runs of white space become one space, and what is longer than `most` characters is cut and ends in an ellipsis.
#[must_use]
pub fn one_line(text: &str, most: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() > most {
        let kept: String = joined.chars().take(most).collect();
        format!("{kept}\u{2026}")
    } else {
        joined
    }
}

/// How a capture of the console writes `line`: `[level] text (source)`, on one line and cut short.
#[must_use]
pub fn written(line: &Line) -> String {
    let source = if line.source.is_empty() {
        String::new()
    } else {
        format!(" ({})", line.source)
    };
    one_line(
        &format!("[{}] {}{source}", line.level, line.text),
        LONGEST_LINE,
    )
}

/// Keeps `line` for `page`, numbered and timed, forgetting the oldest when there are too many; the helper's own answers are not kept.
fn keep(page: u32, mut line: Line) {
    if scripts::parse(&line.text).is_some() {
        return;
    }
    line.seq = SEQUENCE.with(|sequence| {
        let mut sequence = sequence.borrow_mut();
        let last = sequence.entry(page).or_insert(0);
        *last += 1;
        *last
    });
    line.at_ms = now_ms();
    LINES.with(|lines| {
        let mut lines = lines.borrow_mut();
        let kept = lines.entry(page).or_default();
        kept.push_back(line);
        while kept.len() > KEPT {
            kept.pop_front();
        }
    });
}

/// Where the first frame of a call stack is, as `address:line:column`, or nothing.
fn first_place(trace: &Value) -> String {
    let frame = trace.pointer("/callFrames/0");
    let url = frame
        .and_then(|frame| frame.get("url"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let number = |name: &str| {
        frame
            .and_then(|frame| frame.get(name))
            .and_then(Value::as_i64)
    };
    source_text(url, number("lineNumber"), number("columnNumber"))
}

/// Asks the engine to report the console of `page`.
pub fn enable(page: u32) {
    cdp::fire(page, "Runtime.enable", &json!({}));
    cdp::fire(page, "Log.enable", &json!({}));
}

/// Notes an event of `page`'s protocol when it is a console message, an uncaught exception or a log entry.
pub fn heard(page: u32, method: &str, params: &Value) {
    match method {
        "Runtime.consoleAPICalled" => {
            let kind = params.get("type").and_then(Value::as_str).unwrap_or("log");
            let text = params
                .get("args")
                .and_then(Value::as_array)
                .map(|arguments| arguments.iter().map(said).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            let trace = params.get("stackTrace").unwrap_or(&Value::Null);
            let level = level_of(kind);
            let mut line = Line::new(level, text, first_frame(trace));
            line.place = first_place(trace);
            if level == "error" || kind == "trace" {
                line.stack = stack_text(trace);
            }
            keep(page, line);
        }
        "Runtime.exceptionThrown" => {
            let details = params.get("exceptionDetails").unwrap_or(&Value::Null);
            let description = details
                .pointer("/exception/description")
                .or_else(|| details.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("an exception");
            let mut parts = description.split('\n');
            let head = parts.next().unwrap_or_default();
            let trace = details.get("stackTrace").unwrap_or(&Value::Null);
            let traced = stack_text(trace);
            let stack = if traced.is_empty() {
                parts
                    .map(str::trim)
                    .filter(|frame| !frame.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                traced
            };
            let url = details
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let number = |name: &str| details.get(name).and_then(Value::as_i64);
            let line_number = number("lineNumber");
            let mut place = source_text(url, line_number, number("columnNumber"));
            if place.is_empty() {
                place = first_place(trace);
            }
            let source = if url.is_empty() {
                String::new()
            } else {
                format!("{url}:{}", line_number.map_or(0, |line| line + 1))
            };
            let text = match head.strip_prefix("Uncaught") {
                Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
                _ => head,
            };
            let mut line = Line::new("error", text.to_string(), source);
            line.place = place;
            line.stack = stack;
            line.uncaught = true;
            keep(page, line);
        }
        "Log.entryAdded" => {
            let entry = params.get("entry").unwrap_or(&Value::Null);
            let level = entry.get("level").and_then(Value::as_str).unwrap_or("info");
            let url = entry.get("url").and_then(Value::as_str).unwrap_or_default();
            let trace = entry.get("stackTrace").unwrap_or(&Value::Null);
            let mut place = source_text(url, entry.get("lineNumber").and_then(Value::as_i64), None);
            if place.is_empty() {
                place = first_place(trace);
            }
            let text = entry
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let mut line = Line::new(level_of(level), text, url.to_string());
            line.place = place;
            line.stack = stack_text(trace);
            keep(page, line);
        }
        _ => {}
    }
}

/// The latest `most` lines of the console of `page`, oldest first, as a capture writes them.
#[must_use]
pub fn recent(page: u32, most: usize) -> Vec<String> {
    LINES.with(|lines| {
        let lines = lines.borrow();
        let Some(kept) = lines.get(&page) else {
            return Vec::new();
        };
        let skip = kept.len().saturating_sub(most);
        kept.iter().skip(skip).map(written).collect()
    })
}

/// Forgets the console of `page`, which closed.
pub fn forget(page: u32) {
    LINES.with(|lines| lines.borrow_mut().remove(&page));
    SEQUENCE.with(|sequence| sequence.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Levels follow the protocol's names, and an unknown kind is a plain log line.
    #[test]
    fn levels_are_named() {
        assert_eq!(level_of("warning"), "warning");
        assert_eq!(level_of("assert"), "error");
        assert_eq!(level_of("trace"), "debug");
        assert_eq!(level_of("dir"), "log");
    }

    /// A console call is kept with its arguments joined, and written with its level and place.
    #[test]
    fn calls_are_kept_and_written() {
        let params = json!({
            "type": "error",
            "args": [{"type": "string", "value": "boom"}, {"type": "number", "value": 7}],
            "stackTrace": {"callFrames": [{"url": "http://a.test/x.js", "lineNumber": 2}]},
        });
        heard(900, "Runtime.consoleAPICalled", &params);
        assert_eq!(
            recent(900, 10),
            vec!["[error] boom 7 (http://a.test/x.js:3)".to_string()]
        );
        forget(900);
        assert!(recent(900, 10).is_empty());
    }

    /// Long text is put on one line and cut with an ellipsis.
    #[test]
    fn lines_are_cut() {
        assert_eq!(one_line("a \n  b", 10), "a b");
        assert_eq!(one_line("abcdef", 3), "abc\u{2026}");
    }

    /// Uncaught exceptions are marked and keep their stack, and every line a page writes is kept in order.
    #[test]
    fn exceptions_and_entries_are_kept() {
        let thrown = json!({"exceptionDetails": {
            "text": "Uncaught",
            "exception": {"description": "Uncaught Error: bad\n    at f (a.js:1:1)"},
        }});
        heard(901, "Runtime.exceptionThrown", &thrown);
        heard(
            901,
            "Log.entryAdded",
            &json!({"entry": {"level": "warning", "text": "careful"}}),
        );
        let kept = recent(901, 10);
        assert_eq!(kept.len(), 2);
        assert!(kept[0].contains("Error: bad"), "{}", kept[0]);
        assert!(kept[1].contains("careful"), "{}", kept[1]);
        forget(901);
    }
}
