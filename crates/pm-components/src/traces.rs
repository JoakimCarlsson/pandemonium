//! The traces page: what the agent's harness recorded of every session, to see how and why the
//! agents are used. It shows the insights over every session, the sessions that keep a trace,
//! and for the one picked, its turns as waterfalls of the model requests and tool calls they
//! made; the traces can be exported as one file of JSON lines and deleted.

use pm_protocol::{InsightsReport, TraceSession, TraceSpan};
use rustle::{Alignment, Arrangement, Modifier, TextFieldState, TextOverflow, phosphor};

use crate::areas::SidebarEvent;
use crate::button::{self, Button, Variant};
use crate::insights::Insights;
use crate::parts::{glyph, line};
use crate::state::{Outgoing, Page, WorkspaceState};
use crate::target::Target;
use crate::theme::{self, Frame, Indicated, Radius, Role};

/// How many turns of a session the waterfall shows, the latest ones.
const TURNS_SHOWN: usize = 30;

/// How wide the page's column is at most, in logical pixels.
const COLUMN: f32 = 960.0;

/// How wide the names of the waterfall's rows are, in logical pixels.
const LABEL: f32 = 240.0;

/// What the traces page knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Traces {
    /// The sessions that keep a trace, the last active first.
    sessions: Vec<TraceSession>,
    /// Whether the list of sessions is on its way.
    waiting: bool,
    /// Why the traces could not be read, when they could not.
    trouble: Option<String>,
    /// The session picked, by number.
    chosen: Option<u64>,
    /// The spans of the session picked, once they came.
    spans: Vec<TraceSpan>,
    /// The insights over every session.
    insights: Insights,
    /// What the last export or deletion came to, to say under the heading.
    notice: Option<String>,
    /// Which deletion waits for a second press to be sure: every trace when true, the picked session's otherwise.
    confirming: Option<bool>,
}

impl WorkspaceState {
    /// Shows the traces page and asks for what it shows.
    pub(crate) fn traces_opened(&mut self) {
        self.page = Page::Traces;
        self.ask_traces();
    }

    /// Asks the server again for the sessions with traces, the insights over them, and the
    /// spans of the session picked.
    pub(crate) fn ask_traces(&mut self) {
        self.traces.waiting = true;
        self.traces.insights.waiting = true;
        self.traces.confirming = None;
        self.outbox.push(Outgoing::TraceSessions);
        self.outbox.push(Outgoing::AllInsights);
        if let Some(session) = self.traces.chosen {
            self.outbox.push(Outgoing::TraceSpans { session });
        }
    }

    /// The state after the server said which sessions keep a trace, with `answer` or why it could not.
    pub fn with_trace_sessions(mut self, answer: Result<Vec<TraceSession>, String>) -> Self {
        self.traces.waiting = false;
        match answer {
            Ok(sessions) => {
                self.traces.trouble = None;
                if self
                    .traces
                    .chosen
                    .is_some_and(|chosen| !sessions.iter().any(|held| held.session == chosen))
                {
                    self.traces.chosen = None;
                    self.traces.spans.clear();
                }
                self.traces.sessions = sessions;
            }
            Err(trouble) => self.traces.trouble = Some(trouble),
        }
        self
    }

    /// The state after the server sent the spans of session `session`.
    pub fn with_trace_spans(mut self, session: u64, spans: Vec<TraceSpan>) -> Self {
        if self.traces.chosen == Some(session) {
            self.traces.spans = spans;
        }
        self
    }

    /// The state after the server said how every session went, with `report` or why it could not.
    pub fn with_all_insights(mut self, report: Result<InsightsReport, String>) -> Self {
        self.traces.insights.waiting = false;
        match report {
            Ok(report) => {
                self.traces.insights.trouble = None;
                self.traces.insights.report = report;
            }
            Err(trouble) => self.traces.insights.trouble = Some(trouble),
        }
        self
    }

    /// The state after traces were exported to `path`, or why they could not be.
    pub fn with_traces_exported(mut self, path: Result<String, String>) -> Self {
        self.traces.notice = Some(match path {
            Ok(path) => format!("Exported to {path}"),
            Err(trouble) => format!("Could not export: {trouble}"),
        });
        self
    }

    /// The state after traces were deleted, or why they could not be: the list is asked for again.
    pub fn with_traces_deleted(mut self, answer: Result<(), String>) -> Self {
        self.traces.notice = Some(match answer {
            Ok(()) => "Deleted.".to_owned(),
            Err(trouble) => format!("Could not delete: {trouble}"),
        });
        self.ask_traces();
        self
    }

    /// Picks the session of the bad turn at `index` of the quality report, when it keeps a trace.
    pub(crate) fn pick_bad_turn(&mut self, index: usize) {
        let Some(session) = self
            .traces
            .insights
            .report
            .quality
            .bad_turns
            .get(index)
            .map(|turn| turn.session)
        else {
            return;
        };
        if let Some(row) = self
            .traces
            .sessions
            .iter()
            .position(|held| held.session == session)
        {
            self.pick_trace(row);
        }
    }

    /// Picks the session at `row` of the list and asks for its spans.
    pub(crate) fn pick_trace(&mut self, row: usize) {
        let Some(session) = self.traces.sessions.get(row).map(|held| held.session) else {
            return;
        };
        self.traces.confirming = None;
        if self.traces.chosen != Some(session) {
            self.traces.spans.clear();
        }
        self.traces.chosen = Some(session);
        self.outbox.push(Outgoing::TraceSpans { session });
    }

    /// The sessions an action on `all` traces or the picked session's applies to: none, which the server reads as every one, for all.
    fn trace_scope(&self, all: bool) -> Option<Vec<u64>> {
        if all {
            Some(Vec::new())
        } else {
            self.traces.chosen.map(|session| vec![session])
        }
    }

    /// Exports every trace, or the picked session's.
    pub(crate) fn export_traces(&mut self, all: bool) {
        if let Some(sessions) = self.trace_scope(all) {
            self.traces.notice = Some("Exporting…".to_owned());
            self.outbox.push(Outgoing::ExportTraces { sessions });
        }
    }

    /// Deletes every trace, or the picked session's, on the second press; the first asks to be sure.
    pub(crate) fn delete_traces(&mut self, all: bool) {
        if self.traces.confirming != Some(all) {
            self.traces.confirming = Some(all);
            return;
        }
        self.traces.confirming = None;
        if let Some(sessions) = self.trace_scope(all) {
            if !all {
                self.traces.chosen = None;
                self.traces.spans.clear();
            }
            self.outbox.push(Outgoing::DeleteTraces { sessions });
        }
    }

    /// Starts a chat with the prompt of the finding at `index` of the insights over every
    /// session written in the prompt box, ready to send or change.
    pub(crate) fn fix_global_finding(&mut self, index: usize) {
        let Some(finding) = self.traces.insights.report.findings.get(index) else {
            return;
        };
        let prompt = finding.prompt.clone();
        self.start_chat();
        self.prompt = TextFieldState::new(prompt);
    }
}

/// A duration in milliseconds as it reads: `850ms`, `4.2s` or `3m 10s`.
fn took(millis: u64) -> String {
    match millis {
        0..1_000 => format!("{millis}ms"),
        1_000..60_000 => format!("{:.1}s", millis as f32 / 1000.0),
        _ => format!("{}m {}s", millis / 60_000, millis % 60_000 / 1000),
    }
}

/// A size in bytes as it reads.
fn size(bytes: u64) -> String {
    match bytes {
        0..1_024 => format!("{bytes} B"),
        1_024..1_048_576 => format!("{:.1} KB", bytes as f32 / 1024.0),
        _ => format!("{:.1} MB", bytes as f32 / 1_048_576.0),
    }
}

/// The role a span of `operation` is drawn in.
fn tone(operation: &str, failed: bool) -> Role {
    if failed {
        return Role::Danger;
    }
    match operation {
        "chat" => Role::Accent,
        "execute_tool" => Role::SyntaxKeyword,
        "compact" => Role::Warning,
        "permission" => Role::SyntaxType,
        _ => Role::Subtle,
    }
}

/// Emits a small button labelled `label` with `icon` that hands the workspace `target`.
fn action(label: &str, icon: rustle::Icon, target: Target, danger: bool) {
    button::small_button(
        label,
        target,
        if danger {
            Variant::Destructive
        } else {
            Variant::Outline
        },
    )
    .with_icon(icon)
    .build();
}

/// Emits the row of `held` at `row` of the list, marked when it is the session picked.
#[track_caller]
fn session_row(row: usize, held: &TraceSession, picked: bool, now: u64) {
    let id = Target::Sidebar(SidebarEvent::TraceSession(row));
    let own = Modifier::new()
        .fill_max_width()
        .height(theme::sp(10))
        .indicated(
            theme::InteractionTones::new()
                .hover(Role::SurfaceHover)
                .radius(Radius::Md),
            theme::Focused::Control(crate::focus::is_focused(id)),
        );
    let own = if picked {
        own.background_rounded(theme::color(Role::SurfaceHover), Radius::Md.px())
    } else {
        own
    };
    rustle::row_arranged(
        crate::events::pressed(own, id).padding_xy(theme::sp(3), 0.0),
        Arrangement::SpacedBy(theme::sp(4)),
        Alignment::Center,
        || {
            rustle::column_arranged(
                Modifier::new().weight(1.0),
                Arrangement::Start,
                Alignment::Start,
                || {
                    rustle::basic_text(
                        Modifier::new().fill_max_width(),
                        if held.title.is_empty() {
                            format!("Session {}", held.session)
                        } else {
                            held.title.clone()
                        },
                        theme::line(13, Role::Text),
                        TextOverflow::Ellipsis,
                    );
                    rustle::basic_text(
                        Modifier::new().fill_max_width(),
                        held.repository.clone(),
                        theme::line(11, Role::Subtle),
                        TextOverflow::Ellipsis,
                    );
                },
            );
            line(format!("{} turns", held.turns), 12, 1.4, Role::Muted);
            line(
                format!("{} spans", held.spans),
                12,
                1.4,
                if held.failed > 0 {
                    Role::Muted
                } else {
                    Role::Subtle
                },
            );
            if held.failed > 0 {
                line(format!("{} failed", held.failed), 12, 1.4, Role::Danger);
            }
            if let Some(cost) = held.cost {
                line(crate::spend::dollars(cost), 12, 1.4, Role::Muted);
            }
            line(size(held.bytes), 12, 1.4, Role::Subtle);
            line(crate::age::label(held.ended, now), 12, 1.4, Role::Subtle);
        },
    );
}

/// What a span is called on its row: the tool and what it worked on, the model, or its name.
fn label(span: &TraceSpan) -> String {
    let attributes: serde_json::Value = serde_json::from_str(&span.attributes).unwrap_or_default();
    let text = |key: &str| attributes.get(key).and_then(serde_json::Value::as_str);
    match span.operation.as_str() {
        "execute_tool" => match text("crab.tool.target") {
            Some(target) => format!("{} {target}", text("gen_ai.tool.name").unwrap_or("tool")),
            None => text("gen_ai.tool.name").unwrap_or("tool").to_owned(),
        },
        "chat" => {
            let tokens = attributes
                .get("gen_ai.usage.output_tokens")
                .and_then(serde_json::Value::as_u64)
                .map(|tokens| format!(" · {tokens} out"))
                .unwrap_or_default();
            format!(
                "{}{tokens}",
                text("gen_ai.request.model").unwrap_or("model")
            )
        }
        "permission" => format!(
            "asked: {} → {}",
            text("crab.permission.tool").unwrap_or("?"),
            text("crab.permission.decision").unwrap_or("?")
        ),
        _ => span.name.clone(),
    }
}

/// Emits one row of a waterfall: `span`'s label, and its bar placed in the turn running from
/// `start` to `end`, in its colour.
fn waterfall_row(span: &TraceSpan, start: u64, end: u64) {
    let whole = end.saturating_sub(start).max(1) as f32;
    let from = span.start.saturating_sub(start) as f32 / whole;
    let width = (span.end.saturating_sub(span.start) as f32 / whole).max(0.004);
    let millis = span.end.saturating_sub(span.start) / 1_000_000;
    rustle::row_arranged(
        Modifier::new().fill_max_width().height(theme::sp(6)),
        Arrangement::SpacedBy(theme::sp(2)),
        Alignment::Center,
        || {
            rustle::basic_text(
                Modifier::new().width(LABEL),
                label(span),
                theme::mono_style(11, 1.4).color(theme::color(if span.failed {
                    Role::Danger
                } else {
                    Role::Muted
                })),
                TextOverflow::Ellipsis,
            );
            rustle::row_arranged(
                Modifier::new().weight(1.0).height(theme::sp(3)),
                Arrangement::Start,
                Alignment::Center,
                || {
                    if from > 0.0 {
                        rustle::spacer(Modifier::new().weight(from.min(0.999)));
                    }
                    rustle::spacer(
                        Modifier::new()
                            .weight(width.min(1.0))
                            .height(theme::sp(3))
                            .background_rounded(
                                theme::color(tone(&span.operation, span.failed)),
                                Radius::Sm.px(),
                            ),
                    );
                    let rest = 1.0 - from - width;
                    if rest > 0.0 {
                        rustle::spacer(Modifier::new().weight(rest));
                    }
                },
            );
            rustle::basic_text(
                Modifier::new().width(theme::sp(14)),
                took(millis),
                theme::line(11, Role::Subtle),
                TextOverflow::Ellipsis,
            );
        },
    );
}

/// Emits the turns of the session picked, the latest last, each as its prompt and outcome over
/// a waterfall of the requests and calls made in it.
fn waterfalls(spans: &[TraceSpan]) {
    let turns: Vec<&TraceSpan> = spans
        .iter()
        .filter(|span| span.operation == "invoke_agent")
        .collect();
    let shown = &turns[turns.len().saturating_sub(TURNS_SHOWN)..];
    if shown.is_empty() {
        line("No turns recorded.", 13, 1.4, Role::Subtle);
        return;
    }
    for turn in shown {
        let attributes: serde_json::Value =
            serde_json::from_str(&turn.attributes).unwrap_or_default();
        let prompt = attributes
            .get("crab.prompt.text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("(no prompt)")
            .to_owned();
        let outcome = attributes
            .get("crab.turn.outcome")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let taken_back = spans.iter().any(|span| {
            span.operation == "turn_outcome"
                && span.attributes.contains(&format!(
                    "\"crab.turn.id\":{}",
                    attributes
                        .get("crab.turn.id")
                        .map(ToString::to_string)
                        .unwrap_or_default()
                ))
        });
        let children: Vec<&TraceSpan> = spans
            .iter()
            .filter(|span| span.trace_id == turn.trace_id && span.span_id != turn.span_id)
            .collect();
        rustle::key(turn.span_id.as_str(), || {
            rustle::column_arranged(
                Modifier::new()
                    .fill_max_width()
                    .panel(Radius::Lg)
                    .padding(theme::sp(3)),
                Arrangement::SpacedBy(theme::sp(1)),
                Alignment::Start,
                || {
                    rustle::row_arranged(
                        Modifier::new().fill_max_width(),
                        Arrangement::SpacedBy(theme::sp(2)),
                        Alignment::Center,
                        || {
                            glyph(
                                if turn.failed {
                                    phosphor::WARNING_CIRCLE
                                } else {
                                    phosphor::CHAT_CIRCLE
                                },
                                3.5,
                                if turn.failed {
                                    Role::Danger
                                } else {
                                    Role::Muted
                                },
                            );
                            rustle::basic_text(
                                Modifier::new().weight(1.0),
                                prompt.lines().next().unwrap_or_default().to_owned(),
                                theme::line(13, Role::Text),
                                TextOverflow::Ellipsis,
                            );
                            if taken_back {
                                line("taken back", 11, 1.4, Role::Warning);
                            }
                            line(
                                format!(
                                    "{outcome} · {} · {} steps",
                                    took(turn.end.saturating_sub(turn.start) / 1_000_000),
                                    children.len()
                                ),
                                11,
                                1.4,
                                Role::Subtle,
                            );
                        },
                    );
                    if let Some(message) = &turn.message {
                        rustle::basic_text(
                            Modifier::new().fill_max_width(),
                            message.clone(),
                            theme::line(12, Role::Danger).max_lines(2),
                            TextOverflow::Ellipsis,
                        );
                    }
                    for child in &children {
                        rustle::key(child.span_id.as_str(), || {
                            waterfall_row(child, turn.start, turn.end)
                        });
                    }
                },
            );
        });
    }
}

/// A share of `part` in `whole` as a percentage.
fn percent(part: u32, whole: u32) -> String {
    format!("{:.0}%", part as f32 * 100.0 / whole.max(1) as f32)
}

/// What a failure class or outcome is called on the page.
fn class_name(class: &str) -> String {
    match class {
        "looped" => "went round in circles".to_owned(),
        "tests_failing" => "tests still failing".to_owned(),
        "edit_failures" => "edits failed".to_owned(),
        "context_overflow" => "ran out of context".to_owned(),
        "provider_error" => "provider error".to_owned(),
        "output_limit" => "hit the output limit".to_owned(),
        "turn_error" => "turn failed".to_owned(),
        "stopped_by_reader" => "stopped".to_owned(),
        "signed_out" => "signed out".to_owned(),
        "corrected" => "corrected by you".to_owned(),
        "reverted" => "taken back".to_owned(),
        "retried" => "run again".to_owned(),
        "rated_bad" => "rated bad".to_owned(),
        other => other.replace('_', " "),
    }
}

/// Emits one row of a quality table: the value, how many turns, a bar of the share accepted,
/// and what a turn cost and how many tool calls failed in one on average.
fn quality_row(value: &str, counts: &pm_protocol::QualityCounts) {
    let turns = counts.turns.max(1);
    let accepted = counts.accepted as f32 / turns as f32;
    rustle::row_arranged(
        Modifier::new().fill_max_width().height(theme::sp(7)),
        Arrangement::SpacedBy(theme::sp(3)),
        Alignment::Center,
        || {
            rustle::basic_text(
                Modifier::new().width(LABEL),
                value.to_owned(),
                theme::line(13, Role::Text),
                TextOverflow::Ellipsis,
            );
            rustle::basic_text(
                Modifier::new().width(theme::sp(16)),
                format!("{} turns", counts.turns),
                theme::line(12, Role::Subtle),
                TextOverflow::Ellipsis,
            );
            rustle::row_arranged(
                Modifier::new()
                    .weight(1.0)
                    .height(theme::sp(2))
                    .clip_rounded(Radius::Full.px())
                    .background(theme::color(Role::SurfaceHover)),
                Arrangement::Start,
                Alignment::Center,
                || {
                    if accepted > 0.0 {
                        rustle::spacer(
                            Modifier::new()
                                .weight(accepted.max(0.001))
                                .height(theme::sp(2))
                                .background(theme::color(Role::Success)),
                        );
                    }
                    if accepted < 1.0 {
                        rustle::spacer(Modifier::new().weight((1.0 - accepted).max(0.001)));
                    }
                },
            );
            rustle::basic_text(
                Modifier::new().width(theme::sp(12)),
                percent(counts.accepted, counts.turns),
                theme::strong(12, Role::Text),
                TextOverflow::Ellipsis,
            );
            rustle::basic_text(
                Modifier::new().width(theme::sp(18)),
                format!(
                    "{} / turn",
                    crate::spend::dollars(counts.cost / u64::from(turns))
                ),
                theme::line(12, Role::Muted),
                TextOverflow::Ellipsis,
            );
            rustle::basic_text(
                Modifier::new().width(theme::sp(30)),
                format!(
                    "{:.1} failed calls a turn",
                    counts.failed_tools as f32 / turns as f32
                ),
                theme::line(12, Role::Muted),
                TextOverflow::Ellipsis,
            );
        },
    );
}

/// Emits how good crab's turns were: the share the reader accepted and how the rest went
/// wrong, the same by crab's version, model, mode, effort and project, the kinds of failure,
/// and the latest turns that went wrong, each opening its session's trace.
fn quality(quality: &pm_protocol::TurnQuality) {
    let all = &quality.turns;
    if all.turns == 0 {
        return;
    }
    rustle::column_arranged(
        Modifier::new().fill_max_width(),
        Arrangement::SpacedBy(theme::sp(4)),
        Alignment::Start,
        || {
            rustle::row_arranged(
                Modifier::new().fill_max_width(),
                Arrangement::SpacedBy(theme::sp(2)),
                Alignment::Center,
                || {
                    glyph(phosphor::SEAL_CHECK, 4.0, Role::Muted);
                    rustle::basic_text(
                        Modifier::new().weight(1.0),
                        "How crab did",
                        theme::strong(14, Role::Text),
                        TextOverflow::Ellipsis,
                    );
                },
            );
            rustle::flow_row_with(
                Modifier::new().fill_max_width(),
                rustle::FlowOptions::new(theme::sp(8), theme::sp(3)),
                || {
                    let figure = |value: String, label: &str, tone: Role| {
                        rustle::column_arranged(
                            Modifier::new(),
                            Arrangement::SpacedBy(theme::sp(0.5)),
                            Alignment::Start,
                            || {
                                rustle::basic_text(
                                    Modifier::new(),
                                    value,
                                    theme::strong(18, tone),
                                    TextOverflow::Ellipsis,
                                );
                                line(label, 11, 1.4, Role::Subtle);
                            },
                        );
                    };
                    figure(
                        percent(all.accepted, all.turns),
                        "turns accepted",
                        Role::Success,
                    );
                    figure(all.turns.to_string(), "turns judged", Role::Text);
                    figure(all.corrected.to_string(), "corrected by you", Role::Text);
                    figure(all.reverted.to_string(), "taken back", Role::Text);
                    figure(all.retried.to_string(), "run again", Role::Text);
                    figure(all.failed.to_string(), "failed", Role::Text);
                    figure(
                        format!("{} / {}", all.rated_good, all.rated_bad),
                        "rated good / bad",
                        Role::Text,
                    );
                },
            );
            for (dimension, title) in [
                ("version", "By crab version"),
                ("model", "By model"),
                ("mode", "By mode"),
                ("effort", "By effort"),
                ("project", "By project"),
            ] {
                let rows: Vec<&pm_protocol::QualityGroup> = quality
                    .groups
                    .iter()
                    .filter(|group| group.dimension == dimension)
                    .collect();
                if rows.is_empty() {
                    continue;
                }
                rustle::key(dimension, || {
                    rustle::column_arranged(
                        Modifier::new().fill_max_width(),
                        Arrangement::Start,
                        Alignment::Start,
                        || {
                            line(title, 12, 1.4, Role::Subtle);
                            for group in rows.iter().take(8) {
                                rustle::key(group.value.as_str(), || {
                                    quality_row(&group.value, &group.counts)
                                });
                            }
                        },
                    );
                });
            }
            if !quality.failure_classes.is_empty() {
                rustle::column_arranged(
                    Modifier::new().fill_max_width(),
                    Arrangement::SpacedBy(theme::sp(2)),
                    Alignment::Start,
                    || {
                        line("How turns went wrong", 12, 1.4, Role::Subtle);
                        rustle::flow_row_with(
                            Modifier::new().fill_max_width(),
                            rustle::FlowOptions::new(theme::sp(2), theme::sp(2)),
                            || {
                                for class in &quality.failure_classes {
                                    rustle::row_arranged(
                                        Modifier::new()
                                            .panel(Radius::Full)
                                            .padding_xy(theme::sp(3), theme::sp(1)),
                                        Arrangement::SpacedBy(theme::sp(1.5)),
                                        Alignment::Center,
                                        || {
                                            line(class_name(&class.class), 12, 1.4, Role::Text);
                                            line(
                                                format!(
                                                    "{} turns · {} sessions",
                                                    class.turns, class.sessions
                                                ),
                                                11,
                                                1.4,
                                                Role::Subtle,
                                            );
                                        },
                                    );
                                }
                            },
                        );
                    },
                );
            }
            if !quality.bad_turns.is_empty() {
                rustle::column_arranged(
                    Modifier::new().fill_max_width(),
                    Arrangement::SpacedBy(theme::sp(1)),
                    Alignment::Start,
                    || {
                        line("Latest turns that went wrong", 12, 1.4, Role::Subtle);
                        for (index, turn) in quality.bad_turns.iter().enumerate().take(10) {
                            rustle::key(("bad", index), || bad_turn_row(index, turn));
                        }
                    },
                );
            }
        },
    );
}

/// Emits the row of the bad turn at `index`: why it went wrong, its prompt and its session; a
/// press opens the session's trace.
#[track_caller]
fn bad_turn_row(index: usize, turn: &pm_protocol::BadTurn) {
    let id = Target::Sidebar(SidebarEvent::TraceBadTurn(index));
    let own = Modifier::new().fill_max_width().indicated(
        theme::InteractionTones::new()
            .hover(Role::SurfaceHover)
            .radius(Radius::Md),
        theme::Focused::Control(crate::focus::is_focused(id)),
    );
    rustle::row_arranged(
        crate::events::pressed(own, id).padding_xy(theme::sp(3), theme::sp(1.5)),
        Arrangement::SpacedBy(theme::sp(3)),
        Alignment::Center,
        || {
            rustle::column_arranged(
                Modifier::new().weight(1.0),
                Arrangement::Start,
                Alignment::Start,
                || {
                    rustle::basic_text(
                        Modifier::new().fill_max_width(),
                        turn.prompt.lines().next().unwrap_or_default().to_owned(),
                        theme::line(13, Role::Text),
                        TextOverflow::Ellipsis,
                    );
                    let mut said = turn.title.clone();
                    if let Some(note) = &turn.note {
                        said = format!("{said} · \u{201c}{note}\u{201d}");
                    }
                    rustle::basic_text(
                        Modifier::new().fill_max_width(),
                        said,
                        theme::line(11, Role::Subtle),
                        TextOverflow::Ellipsis,
                    );
                    if let Some(reply) = &turn.reply {
                        rustle::basic_text(
                            Modifier::new().fill_max_width(),
                            format!(
                                "Agent: {}",
                                reply.split_whitespace().collect::<Vec<_>>().join(" ")
                            ),
                            theme::line(12, Role::Muted).max_lines(2),
                            TextOverflow::Ellipsis,
                        );
                    }
                    if let Some(said) = &turn.correction {
                        rustle::basic_text(
                            Modifier::new().fill_max_width(),
                            format!(
                                "You: {}",
                                said.split_whitespace().collect::<Vec<_>>().join(" ")
                            ),
                            theme::line(12, Role::Warning).max_lines(2),
                            TextOverflow::Ellipsis,
                        );
                    }
                },
            );
            for why in &turn.why {
                line(class_name(why), 11, 1.4, Role::Warning);
            }
        },
    );
}

/// Emits the traces page for `state`.
#[track_caller]
pub fn page(state: &WorkspaceState) {
    let traces = &state.traces;
    let now = crate::age::now();
    let picked = traces
        .chosen
        .and_then(|chosen| traces.sessions.iter().find(|held| held.session == chosen));
    rustle::column_arranged(
        Modifier::new()
            .fill_max_size()
            .vertical_scroll(&state.traces_scroll),
        Arrangement::Start,
        Alignment::Center,
        || {
            rustle::column_arranged(
                Modifier::new()
                    .fill_max_width()
                    .width_in(0.0, COLUMN)
                    .padding_xy(theme::sp(6), theme::sp(6)),
                Arrangement::SpacedBy(theme::sp(6)),
                Alignment::Start,
                || {
                    rustle::row_arranged(
                        Modifier::new().fill_max_width(),
                        Arrangement::SpacedBy(theme::sp(2)),
                        Alignment::Center,
                        || {
                            rustle::column_arranged(
                                Modifier::new().weight(1.0),
                                Arrangement::Start,
                                Alignment::Start,
                                || {
                                    rustle::basic_text(
                                        Modifier::new(),
                                        "Traces",
                                        theme::strong(20, Role::Text),
                                        TextOverflow::Ellipsis,
                                    );
                                    line(
                                        "What crab recorded of every session: each turn, model request and tool call.",
                                        12,
                                        1.5,
                                        Role::Subtle,
                                    );
                                },
                            );
                            action(
                                "Export all",
                                phosphor::DOWNLOAD_SIMPLE,
                                Target::Sidebar(SidebarEvent::TraceExport(true)),
                                false,
                            );
                            action(
                                if traces.confirming == Some(true) {
                                    "Delete every trace?"
                                } else {
                                    "Delete all"
                                },
                                phosphor::TRASH,
                                Target::Sidebar(SidebarEvent::TraceDelete(true)),
                                true,
                            );
                            Button::icon(
                                phosphor::ARROWS_CLOCKWISE,
                                Target::Sidebar(SidebarEvent::TracesRefresh),
                            )
                            .tooltip("Read the traces again")
                            .build();
                        },
                    );
                    if let Some(notice) = &traces.notice {
                        line(notice.clone(), 12, 1.4, Role::Muted);
                    }
                    if let Some(trouble) = &traces.trouble {
                        line(trouble.clone(), 12, 1.4, Role::Danger);
                    }
                    quality(&traces.insights.report.quality);
                    crate::insights::shown(
                        &traces.insights,
                        Target::Sidebar(SidebarEvent::TracesRefresh),
                        |index| Target::Sidebar(SidebarEvent::TraceInsightFix(index)),
                    );
                    rustle::column_arranged(
                        Modifier::new().fill_max_width(),
                        Arrangement::SpacedBy(theme::sp(1)),
                        Alignment::Start,
                        || {
                            line(
                                match (traces.waiting, traces.sessions.len()) {
                                    (true, 0) => "Reading the traces…".to_owned(),
                                    (_, 0) => "No session has a trace yet.".to_owned(),
                                    (_, 1) => "1 session".to_owned(),
                                    (_, count) => format!("{count} sessions"),
                                },
                                12,
                                1.4,
                                Role::Subtle,
                            );
                            for (row, held) in traces.sessions.iter().enumerate() {
                                rustle::key(held.session, || {
                                    session_row(row, held, traces.chosen == Some(held.session), now)
                                });
                            }
                        },
                    );
                    if let Some(held) = picked {
                        rustle::column_arranged(
                            Modifier::new().fill_max_width(),
                            Arrangement::SpacedBy(theme::sp(2)),
                            Alignment::Start,
                            || {
                                rustle::row_arranged(
                                    Modifier::new().fill_max_width(),
                                    Arrangement::SpacedBy(theme::sp(2)),
                                    Alignment::Center,
                                    || {
                                        rustle::basic_text(
                                            Modifier::new().weight(1.0),
                                            held.title.clone(),
                                            theme::strong(15, Role::Text),
                                            TextOverflow::Ellipsis,
                                        );
                                        action(
                                            "Export",
                                            phosphor::DOWNLOAD_SIMPLE,
                                            Target::Sidebar(SidebarEvent::TraceExport(false)),
                                            false,
                                        );
                                        action(
                                            if traces.confirming == Some(false) {
                                                "Delete this trace?"
                                            } else {
                                                "Delete"
                                            },
                                            phosphor::TRASH,
                                            Target::Sidebar(SidebarEvent::TraceDelete(false)),
                                            true,
                                        );
                                    },
                                );
                                waterfalls(&traces.spans);
                            },
                        );
                    }
                },
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Event;

    /// A session with a trace, numbered `session`.
    fn held(session: u64) -> TraceSession {
        TraceSession {
            session,
            title: format!("Session {session}"),
            ..TraceSession::default()
        }
    }

    /// Rating a reply sends its turn's rating once, the reply shows it, a prompt cannot be
    /// rated, and rating it the other way sends that.
    #[test]
    fn rates_a_reply_once() {
        use crate::areas::ChatEvent;
        use crate::sample::Message;
        let mut state = WorkspaceState::sample();
        state.page = Page::Session(0);
        state.sessions[0].status = crate::sample::Status::Idle;
        state.sessions[0].messages = vec![
            Message::user("first"),
            Message::reply("one"),
            Message::user("second"),
            Message::reply("two"),
        ];
        let rate = |state: WorkspaceState, index: usize, good: bool| {
            let mut state =
                state.handle(Event::pressing(Target::Chat(ChatEvent::Rate(index, good))));
            let sent: Vec<Outgoing> = state
                .take_outbox()
                .into_iter()
                .filter(|asked| matches!(asked, Outgoing::RateTurn { .. }))
                .collect();
            (state, sent)
        };
        let (state, sent) = rate(state, 3, true);
        assert_eq!(
            sent,
            vec![Outgoing::RateTurn {
                session: 0,
                turn: 1,
                good: true
            }]
        );
        assert_eq!(state.sessions[0].messages[3].rated, Some(true));
        let (state, sent) = rate(state, 3, true);
        assert!(sent.is_empty());
        let (state, sent) = rate(state, 2, false);
        assert!(sent.is_empty());
        let (_, sent) = rate(state, 1, false);
        assert_eq!(
            sent,
            vec![Outgoing::RateTurn {
                session: 0,
                turn: 0,
                good: false
            }]
        );
    }

    /// Opening the page asks for the traces and the insights; picking a session asks for its
    /// spans; export asks for the picked one or all; deleting needs a second press, and a
    /// press elsewhere in between starts over.
    #[test]
    fn exports_and_deletes_with_a_second_press() {
        let press = |state: WorkspaceState, event: SidebarEvent| {
            state.handle(Event::pressing(Target::Sidebar(event)))
        };
        let mut state = press(WorkspaceState::new(&[]), SidebarEvent::Traces);
        assert_eq!(state.page, Page::Traces);
        let asked = state.take_outbox();
        assert!(asked.contains(&Outgoing::TraceSessions) && asked.contains(&Outgoing::AllInsights));
        let state = state.with_trace_sessions(Ok(vec![held(7), held(9)]));
        let mut state = press(state, SidebarEvent::TraceSession(1));
        assert!(
            state
                .take_outbox()
                .contains(&Outgoing::TraceSpans { session: 9 })
        );
        let mut state = press(state, SidebarEvent::TraceExport(false));
        assert!(
            state
                .take_outbox()
                .contains(&Outgoing::ExportTraces { sessions: vec![9] })
        );
        let mut state = press(state, SidebarEvent::TraceDelete(true));
        assert!(state.take_outbox().is_empty());
        let mut state = press(state, SidebarEvent::TraceDelete(false));
        assert!(state.take_outbox().is_empty());
        let mut state = press(state, SidebarEvent::TraceDelete(false));
        assert!(
            state
                .take_outbox()
                .contains(&Outgoing::DeleteTraces { sessions: vec![9] })
        );
        assert_eq!(state.traces.chosen, None);
        let mut state = press(state, SidebarEvent::TraceDelete(true));
        let mut state = press(std::mem::take(&mut state), SidebarEvent::TraceDelete(true));
        assert!(state.take_outbox().contains(&Outgoing::DeleteTraces {
            sessions: Vec::new()
        }));
    }
}
