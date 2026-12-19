//! How the sessions of a project went, as the agent's harness works it out from the traces it
//! keeps beside each session's history: this server finds the sessions of the project, reads
//! their traces and tells the client the report in the protocol's terms.

use std::path::{Path, PathBuf};

use omc_trace::insights::{Conversation, Report, analyse};
use pm_protocol::{
    BadTurn, FailureClass, Finding, FindingSession, InsightsReport, KindTally, QualityCounts,
    QualityGroup, Response, SessionCost, SlowCall, TurnQuality,
};

/// The file the harness keeps the trace of session `number` in.
pub(crate) fn trace_file(number: u64) -> Option<PathBuf> {
    crate::sessions::history_folder(number).map(|folder| {
        omc_trace::spans_path(&folder.join(format!("{}.jsonl", crate::sessions::HISTORY)))
    })
}

/// The folder `path` names, without a slash at its end, so two spellings of one folder match.
fn folder_key(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('/').to_owned()
}

/// A sum in US dollars, in millionths of one.
fn micros(dollars: f64) -> u64 {
    (dollars * 1_000_000.0).round().max(0.0) as u64
}

/// `report` in the protocol's terms.
fn told(report: Report) -> InsightsReport {
    InsightsReport {
        sessions: report.sessions,
        turns: report.turns,
        tools: report.tools,
        failed: report.failed_tools,
        cost: report.cost_usd.map(micros),
        kinds: report
            .kinds
            .into_iter()
            .map(|kind| KindTally {
                kind: kind.kind,
                calls: kind.calls,
                failed: kind.failed,
                millis: kind.millis,
            })
            .collect(),
        findings: report
            .findings
            .into_iter()
            .map(|finding| Finding {
                kind: finding.kind,
                severity: finding.severity,
                title: finding.title,
                detail: finding.detail,
                sessions: finding
                    .sessions
                    .into_iter()
                    .map(|seen| FindingSession {
                        session: seen.session,
                        title: seen.title,
                        count: seen.count,
                    })
                    .collect(),
                prompt: finding.prompt,
            })
            .collect(),
        costly: report
            .costly
            .into_iter()
            .map(|session| SessionCost {
                session: session.session,
                title: session.title,
                cost: micros(session.cost_usd),
                turns: session.turns,
            })
            .collect(),
        failed_turns: report.failed_turns,
        requests: report.requests,
        failed_requests: report.failed_requests,
        model_millis: report.model_millis,
        tool_millis: report.tool_millis,
        compactions: report.compactions,
        permission_asks: report.permission_asks,
        permission_denied: report.permission_denied,
        reverted_turns: report.reverted_turns,
        test_runs: report.test_runs,
        test_failures: report.test_failures,
        slowest: report
            .slowest
            .into_iter()
            .map(|call| SlowCall {
                tool: call.tool,
                target: call.target,
                millis: call.millis,
                session: call.session,
            })
            .collect(),
        quality: told_quality(report.quality),
    }
}

/// `counts` in the protocol's terms.
fn told_counts(counts: omc_trace::quality::Counts) -> QualityCounts {
    QualityCounts {
        turns: counts.turns,
        accepted: counts.accepted,
        failed: counts.failed,
        corrected: counts.corrected,
        reverted: counts.reverted,
        retried: counts.retried,
        rated_good: counts.rated_good,
        rated_bad: counts.rated_bad,
        tool_calls: counts.tool_calls,
        failed_tools: counts.failed_tools,
        cost: micros(counts.cost_usd),
        millis: counts.millis,
    }
}

/// `quality` in the protocol's terms.
fn told_quality(quality: omc_trace::quality::Quality) -> TurnQuality {
    TurnQuality {
        turns: told_counts(quality.turns),
        groups: quality
            .groups
            .into_iter()
            .map(|group| QualityGroup {
                dimension: group.dimension,
                value: group.value,
                counts: told_counts(group.counts),
            })
            .collect(),
        failure_classes: quality
            .failure_classes
            .into_iter()
            .map(|class| FailureClass {
                class: class.class,
                turns: class.turns,
                sessions: class.sessions,
            })
            .collect(),
        bad_turns: quality
            .bad_turns
            .into_iter()
            .map(|turn| BadTurn {
                session: turn.session,
                title: turn.title,
                turn: turn.turn,
                prompt: turn.prompt,
                why: turn.why,
                note: turn.note,
                correction: turn.correction,
                reply: turn.reply,
                ended: turn.ended,
                cost: micros(turn.cost_usd),
            })
            .collect(),
    }
}

/// The sessions this server holds, by number, each with its title and project folder, in the
/// project in `folder` only when one is given, in the order of their numbers.
pub(crate) fn held(core: &crate::core::Core, folder: Option<&Path>) -> Vec<(u64, String, String)> {
    let wanted = folder.map(folder_key);
    let mut held: Vec<(u64, String, String)> = core
        .sessions
        .lock()
        .map(|sessions| {
            sessions
                .iter()
                .filter(|(_, session)| {
                    wanted.as_ref().is_none_or(|wanted| {
                        folder_key(&crate::handler::place(&session.meta.repository)) == *wanted
                    })
                })
                .map(|(number, session)| {
                    (
                        *number,
                        session.meta.title.clone(),
                        session.meta.repository.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    held.sort();
    held
}

/// The answer to an `insights` request: the report on the sessions this server holds that kept
/// a trace, of the project in `folder` when one is given and of every project otherwise.
pub(crate) fn answer(core: &crate::core::Core, folder: Option<&Path>) -> Response {
    let traced: Vec<(u64, String, Vec<omc_trace::Span>)> = held(core, folder)
        .into_iter()
        .filter_map(|(number, title, _)| {
            let spans = omc_trace::read(&trace_file(number)?);
            (!spans.is_empty()).then_some((number, title, spans))
        })
        .collect();
    let conversations: Vec<Conversation<'_>> = traced
        .iter()
        .map(|(number, title, spans)| Conversation {
            number: *number,
            title,
            spans,
        })
        .collect();
    Response::Insights {
        report: told(analyse(&conversations)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dollars become millionths, and the harness's report keeps its figures in the protocol's.
    #[test]
    fn tells_the_report_in_the_protocols_terms() {
        assert_eq!(micros(2.5), 2_500_000);
        let report = Report {
            sessions: 2,
            turns: 5,
            failed_tools: 3,
            reverted_turns: 1,
            cost_usd: Some(0.25),
            costly: vec![omc_trace::insights::Costly {
                session: 7,
                title: "Seven".into(),
                cost_usd: 0.2,
                turns: 3,
            }],
            ..Report::default()
        };
        let told = told(report);
        assert_eq!((told.sessions, told.turns, told.failed), (2, 5, 3));
        assert_eq!(told.reverted_turns, 1);
        assert_eq!(told.cost, Some(250_000));
        assert_eq!(told.costly[0].cost, 200_000);
    }
}
