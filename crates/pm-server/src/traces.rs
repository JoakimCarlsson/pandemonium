//! The traces the agent's harness keeps beside each session's history, as the client looks
//! through them: which sessions have one, the spans of one, all of them as one file to take
//! elsewhere, and deleting them.

use omc_trace::Span;
use pm_protocol::{Response, TraceSession, TraceSpan};

use crate::core::Core;
use crate::insights::{held, trace_file};

/// What the list of traces says of session `number`, called `title`, working on `repository`,
/// whose trace holds `spans` in a file `bytes` long.
fn summary(
    number: u64,
    title: String,
    repository: String,
    spans: &[Span],
    bytes: u64,
) -> TraceSession {
    let priced: Vec<f64> = spans
        .iter()
        .filter_map(|span| span.amount("crab.cost.usd"))
        .collect();
    TraceSession {
        session: number,
        title,
        repository,
        turns: spans
            .iter()
            .filter(|span| span.operation() == "invoke_agent")
            .count() as u32,
        spans: spans.len() as u32,
        failed: spans.iter().filter(|span| span.failed()).count() as u32,
        cost: (!priced.is_empty())
            .then(|| (priced.iter().sum::<f64>() * 1_000_000.0).round() as u64),
        started: spans
            .iter()
            .map(|span| span.start_time_unix_nano)
            .min()
            .unwrap_or_default()
            / 1_000_000,
        ended: spans
            .iter()
            .map(|span| span.end_time_unix_nano)
            .max()
            .unwrap_or_default()
            / 1_000_000,
        bytes,
    }
}

/// `span` in the protocol's terms.
fn told(span: Span) -> TraceSpan {
    TraceSpan {
        operation: span.operation().to_owned(),
        failed: span.failed(),
        attributes: serde_json::Value::Object(span.attributes).to_string(),
        trace_id: span.trace_id,
        span_id: span.span_id,
        parent: span.parent_span_id,
        name: span.name,
        start: span.start_time_unix_nano,
        end: span.end_time_unix_nano,
        message: span.status_message,
    }
}

/// The answer to a `trace_sessions` request: every session that keeps a trace, the last active first.
pub(crate) fn sessions(core: &Core) -> Response {
    let mut sessions: Vec<TraceSession> = held(core, None)
        .into_iter()
        .filter_map(|(number, title, repository)| {
            let file = trace_file(number)?;
            let bytes = std::fs::metadata(&file).ok()?.len();
            let spans = omc_trace::read(&file);
            (!spans.is_empty()).then(|| summary(number, title, repository, &spans, bytes))
        })
        .collect();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.ended));
    Response::TraceSessions { sessions }
}

/// The answer to a `trace_spans` request for session `session`: its spans, none when it keeps no trace.
pub(crate) fn spans(session: u64) -> Response {
    let spans = trace_file(session)
        .map(|file| omc_trace::read(&file))
        .unwrap_or_default();
    Response::TraceSpans {
        session,
        spans: spans.into_iter().map(told).collect(),
    }
}

/// The sessions `sessions` names, or every session the server holds when it names none.
fn chosen(core: &Core, sessions: &[u64]) -> Vec<u64> {
    if sessions.is_empty() {
        held(core, None)
            .into_iter()
            .map(|(number, _, _)| number)
            .collect()
    } else {
        sessions.to_vec()
    }
}

/// The answer to an `export_traces` request: the spans of the sessions named, or of every
/// session, one a line, each with the number of its session as `session`.
pub(crate) fn export(core: &Core, sessions: &[u64]) -> Response {
    let mut text = String::new();
    for number in chosen(core, sessions) {
        let Some(file) = trace_file(number) else {
            continue;
        };
        for span in omc_trace::read(&file) {
            let mut line = serde_json::to_value(&span).unwrap_or_default();
            if let Some(object) = line.as_object_mut() {
                object.insert("session".into(), number.into());
            }
            text.push_str(&line.to_string());
            text.push('\n');
        }
    }
    Response::ExportedTraces { text }
}

/// The answer to a `rate_turn` request: writes what the reader thought of the reply to their
/// turn `turn` of session `session`, `good` or not with `note`, to the session's trace, as the
/// harness writes its own outcomes, whether or not its agent is running.
pub(crate) fn rate(
    core: &Core,
    session: u64,
    turn: u64,
    good: bool,
    note: Option<&str>,
) -> Response {
    let saved = core.sessions.lock().ok().and_then(|sessions| {
        sessions.get(&session).and_then(|held| {
            crate::conversation::turns(&held.log)
                .get(turn as usize)
                .map(|asked| asked.saved.clone())
        })
    });
    let (Some(saved), Some(folder)) = (saved, crate::sessions::history_folder(session)) else {
        return crate::handler::failed(format!("session {session} has no turn {}", turn + 1));
    };
    let trace = omc_trace::Trace::new();
    trace.attach(Some(
        &folder.join(format!("{}.jsonl", crate::sessions::HISTORY)),
    ));
    trace.feedback(&saved, good, note);
    Response::Done
}

/// The answer to a `delete_traces` request: deletes the trace files of the sessions named, or
/// of every session, and leaves their histories.
pub(crate) fn delete(core: &Core, sessions: &[u64]) -> Response {
    for number in chosen(core, sessions) {
        if let Some(file) = trace_file(number)
            && file.exists()
            && let Err(error) = std::fs::remove_file(&file)
        {
            return crate::handler::failed(format!(
                "cannot delete the trace of session {number}: {error}"
            ));
        }
    }
    Response::Done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The summary counts turns, spans, failures and cost, and spans the time from the first start to the last end.
    #[test]
    fn sums_up_a_trace() {
        let span = |operation: &str, start: u64, end: u64, cost: Option<f64>, failed: bool| {
            let mut attributes = serde_json::Map::new();
            attributes.insert("gen_ai.operation.name".into(), operation.into());
            if let Some(cost) = cost {
                attributes.insert("crab.cost.usd".into(), cost.into());
            }
            Span {
                name: operation.into(),
                start_time_unix_nano: start * 1_000_000,
                end_time_unix_nano: end * 1_000_000,
                status: if failed {
                    omc_trace::Status::Error
                } else {
                    omc_trace::Status::Ok
                },
                attributes,
                ..Span::default()
            }
        };
        let spans = [
            span("chat", 10, 20, Some(0.5), false),
            span("execute_tool", 21, 22, None, true),
            span("invoke_agent", 5, 30, None, false),
        ];
        let summary = summary(3, "Three".into(), "/work".into(), &spans, 99);
        assert_eq!((summary.turns, summary.spans, summary.failed), (1, 3, 1));
        assert_eq!(summary.cost, Some(500_000));
        assert_eq!((summary.started, summary.ended, summary.bytes), (5, 30, 99));
        let told = told(spans[1].clone());
        assert!(told.failed);
        assert_eq!(told.operation, "execute_tool");
    }
}
