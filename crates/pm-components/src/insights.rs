//! How the sessions of a project went, on its overview: what the agents did, what keeps going
//! wrong, and for each finding a button that starts a session asking an agent to fix it for
//! good.

use pm_protocol::{Finding, InsightsReport};
use rustle::{Alignment, Arrangement, Modifier, TextFieldState, TextOverflow, phosphor};

use crate::areas::SidebarEvent;
use crate::button::{self, Variant};
use crate::parts::{glyph, line};
use crate::state::{Outgoing, WorkspaceState};
use crate::target::Target;
use crate::theme::{self, Frame, Radius, Role};

/// What the overview knows of how the sessions of one project went.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Insights {
    /// The project they were asked for, by position, and nothing before the first ask.
    pub(crate) asked: Option<usize>,
    /// Whether the server has yet to answer.
    pub(crate) waiting: bool,
    /// Why they could not be worked out, when they could not.
    pub(crate) trouble: Option<String>,
    /// What was found.
    pub(crate) report: InsightsReport,
}

impl WorkspaceState {
    /// Asks the machine of the project at `project` how its sessions went.
    pub(crate) fn ask_insights(&mut self, project: usize) {
        let Some(held) = self.projects.get(project) else {
            return;
        };
        let ask = Outgoing::Insights {
            project,
            host: held.host(),
            directory: held.directory().to_string_lossy().into_owned(),
        };
        if self.insights.asked != Some(project) {
            self.insights = Insights::default();
        }
        self.insights.asked = Some(project);
        self.insights.waiting = true;
        self.outbox.push(ask);
    }

    /// The state after the machine of the project at `project` said how its sessions went,
    /// with `report` or with why it could not.
    pub fn with_insights(mut self, project: usize, report: Result<InsightsReport, String>) -> Self {
        if self.insights.asked != Some(project) {
            return self;
        }
        self.insights.waiting = false;
        match report {
            Ok(report) => {
                self.insights.trouble = None;
                self.insights.report = report;
            }
            Err(trouble) => self.insights.trouble = Some(trouble),
        }
        self
    }

    /// Starts work in the project the insights are about with the prompt of the finding at
    /// `index` written in the prompt box, ready to send or change.
    pub(crate) fn fix_finding(&mut self, index: usize) {
        let Some(project) = self.insights.asked else {
            return;
        };
        let Some(finding) = self.insights.report.findings.get(index) else {
            return;
        };
        let prompt = finding.prompt.clone();
        self.start_in(project, None);
        self.prompt = TextFieldState::new(prompt);
    }
}

/// What a sum in millionths of a US dollar reads as.
fn dollars(micros: u64) -> String {
    crate::spend::dollars(micros)
}

/// Emits one figure of the summary: the number big, what it counts small under it.
fn figure(value: String, label: &str) {
    rustle::column_arranged(
        Modifier::new(),
        Arrangement::SpacedBy(theme::sp(0.5)),
        Alignment::Start,
        || {
            rustle::basic_text(
                Modifier::new(),
                value,
                theme::strong(18, Role::Text),
                TextOverflow::Ellipsis,
            );
            line(label, 11, 1.4, Role::Subtle);
        },
    );
}

/// The role a kind of tool is shown in, as the steps of a conversation show it.
fn kind_tone(kind: &str) -> Role {
    match kind {
        "read" => Role::SyntaxFunction,
        "edit" => Role::Warning,
        "search" => Role::SyntaxType,
        "execute" => Role::SyntaxKeyword,
        _ => Role::Accent,
    }
}

/// Emits a bar of the tools used, a stretch of each kind as long as its share, and under it a
/// key naming each kind with its count and how many failed.
fn kinds(report: &InsightsReport) {
    let total = report
        .kinds
        .iter()
        .map(|kind| kind.calls)
        .sum::<u32>()
        .max(1) as f32;
    rustle::column_arranged(
        Modifier::new().fill_max_width(),
        Arrangement::SpacedBy(theme::sp(2)),
        Alignment::Start,
        || {
            rustle::row_arranged(
                Modifier::new()
                    .fill_max_width()
                    .height(6.0)
                    .clip_rounded(Radius::Full.px()),
                Arrangement::SpacedBy(2.0),
                Alignment::Center,
                || {
                    for kind in &report.kinds {
                        rustle::spacer(
                            Modifier::new()
                                .weight((kind.calls as f32 / total).max(0.01))
                                .height(6.0)
                                .background(theme::color(kind_tone(&kind.kind))),
                        );
                    }
                },
            );
            rustle::flow_row_with(
                Modifier::new().fill_max_width(),
                rustle::FlowOptions::new(theme::sp(4), theme::sp(1)),
                || {
                    for kind in &report.kinds {
                        rustle::row_arranged(
                            Modifier::new(),
                            Arrangement::SpacedBy(theme::sp(1.5)),
                            Alignment::Center,
                            || {
                                rustle::spacer(
                                    Modifier::new()
                                        .size(theme::sp(2), theme::sp(2))
                                        .background_rounded(
                                            theme::color(kind_tone(&kind.kind)),
                                            Radius::Sm.px(),
                                        ),
                                );
                                let failed = if kind.failed > 0 {
                                    format!(" · {} failed", kind.failed)
                                } else {
                                    String::new()
                                };
                                line(
                                    format!("{} {}{failed}", kind.kind, kind.calls),
                                    12,
                                    1.4,
                                    Role::Muted,
                                );
                            },
                        );
                    }
                },
            );
        },
    );
}

/// The role and mark of a finding of `severity`.
fn severity_look(severity: u8) -> (Role, rustle::Icon) {
    match severity {
        3 => (Role::Danger, phosphor::WARNING_OCTAGON),
        2 => (Role::Warning, phosphor::WARNING),
        _ => (Role::Accent, phosphor::LIGHTBULB),
    }
}

/// Emits the card of `finding`: its mark, what was found, the evidence, the sessions it was
/// seen in, and the button that asks an agent to fix it, which hands the workspace `fix`.
#[track_caller]
fn finding_card(fix: Target, finding: &Finding) {
    let (tone, mark) = severity_look(finding.severity);
    rustle::row_arranged(
        Modifier::new()
            .fill_max_width()
            .panel(Radius::Lg)
            .padding(theme::sp(3)),
        Arrangement::SpacedBy(theme::sp(3)),
        Alignment::Start,
        || {
            rustle::row_arranged(
                Modifier::new()
                    .size(theme::sp(7), theme::sp(7))
                    .background_rounded(crate::steps::tinted(tone, 40), Radius::Md.px()),
                Arrangement::Center,
                Alignment::Center,
                || glyph(mark, 4.0, tone),
            );
            rustle::column_arranged(
                Modifier::new().weight(1.0),
                Arrangement::SpacedBy(theme::sp(1)),
                Alignment::Start,
                || {
                    crate::parts::wrapping(Modifier::new(), &finding.title, 13, 1.5, Role::Text);
                    if !finding.detail.is_empty() {
                        rustle::basic_text(
                            Modifier::new().fill_max_width(),
                            finding.detail.clone(),
                            theme::mono_style(12, 1.5)
                                .color(theme::color(Role::Muted))
                                .max_lines(2),
                            TextOverflow::Ellipsis,
                        );
                    }
                    let seen: Vec<String> = finding
                        .sessions
                        .iter()
                        .map(|session| {
                            if session.title.is_empty() {
                                format!("#{}", session.session)
                            } else {
                                session.title.clone()
                            }
                        })
                        .collect();
                    if !seen.is_empty() {
                        rustle::basic_text(
                            Modifier::new().fill_max_width(),
                            format!("Seen in {}", seen.join(", ")),
                            theme::line(11, Role::Subtle),
                            TextOverflow::Ellipsis,
                        );
                    }
                },
            );
            button::small_button("Fix with agent", fix, Variant::Outline)
                .with_icon(phosphor::SPARKLE)
                .build();
        },
    );
}

/// Emits the project overview's insights for `state`.
#[track_caller]
pub fn section(state: &WorkspaceState) {
    shown(
        &state.insights,
        Target::Sidebar(SidebarEvent::InsightsRefresh),
        |index| Target::Sidebar(SidebarEvent::InsightFix(index)),
    );
}

/// Emits how the sessions `held` speaks of went: figures, the tools used, what to change and
/// the costliest sessions; its refresh button hands the workspace `refresh`, and the fix button
/// of the finding at a position hands it `fix` of that position.
#[track_caller]
pub(crate) fn shown(held: &Insights, refresh: Target, fix: impl Fn(usize) -> Target) {
    let report = &held.report;
    rustle::column_arranged(
        Modifier::new().fill_max_width(),
        Arrangement::SpacedBy(theme::sp(3)),
        Alignment::Start,
        || {
            rustle::row_arranged(
                Modifier::new().fill_max_width(),
                Arrangement::SpacedBy(theme::sp(2)),
                Alignment::Center,
                || {
                    glyph(phosphor::CHART_LINE_UP, 4.0, Role::Muted);
                    rustle::basic_text(
                        Modifier::new().weight(1.0),
                        "Insights",
                        theme::strong(14, Role::Text),
                        TextOverflow::Ellipsis,
                    );
                    if held.waiting {
                        crate::icons::spinner(3.5, Role::Muted);
                    }
                    button::Button::icon(phosphor::ARROWS_CLOCKWISE, refresh)
                        .tooltip("Look at the sessions again")
                        .build();
                },
            );
            if let Some(trouble) = &held.trouble {
                line(trouble.clone(), 12, 1.4, Role::Danger);
                return;
            }
            if report.sessions == 0 {
                line(
                    if held.waiting {
                        "Reading the sessions…"
                    } else {
                        "No sessions to learn from yet."
                    },
                    13,
                    1.4,
                    Role::Subtle,
                );
                return;
            }
            rustle::flow_row_with(
                Modifier::new().fill_max_width(),
                rustle::FlowOptions::new(theme::sp(8), theme::sp(3)),
                || {
                    let share = |part: u32, whole: u32| {
                        format!("{:.1}%", part as f32 * 100.0 / whole.max(1) as f32)
                    };
                    figure(report.sessions.to_string(), "sessions");
                    figure(report.turns.to_string(), "turns");
                    figure(share(report.failed_turns, report.turns), "turns failed");
                    figure(report.tools.to_string(), "tool calls");
                    figure(share(report.failed, report.tools), "tool calls failed");
                    if let Some(cost) = report.cost {
                        figure(dollars(cost), "spent");
                    }
                    if report.requests > 0 {
                        figure(
                            format!(
                                "{:.1}s",
                                report.model_millis as f32 / 1000.0 / report.requests as f32
                            ),
                            "per model request",
                        );
                    }
                    if report.test_runs > 0 {
                        figure(
                            share(report.test_failures, report.test_runs),
                            "test runs failed",
                        );
                    }
                    figure(report.reverted_turns.to_string(), "turns taken back");
                    figure(report.compactions.to_string(), "compactions");
                    if report.permission_asks > 0 {
                        figure(
                            format!("{}/{}", report.permission_denied, report.permission_asks),
                            "questions refused",
                        );
                    }
                },
            );
            kinds(report);
            if report.findings.is_empty() {
                rustle::row_arranged(
                    Modifier::new(),
                    Arrangement::SpacedBy(theme::sp(2)),
                    Alignment::Center,
                    || {
                        glyph(phosphor::CHECK_CIRCLE, 3.5, Role::Success);
                        line("Nothing keeps going wrong.", 13, 1.4, Role::Muted);
                    },
                );
            }
            for (index, finding) in report.findings.iter().enumerate() {
                rustle::key(("finding", index), || finding_card(fix(index), finding));
            }
            if !report.costly.is_empty() {
                rustle::column_arranged(
                    Modifier::new().fill_max_width(),
                    Arrangement::SpacedBy(theme::sp(1)),
                    Alignment::Start,
                    || {
                        line("Costliest sessions", 12, 1.4, Role::Subtle);
                        for session in &report.costly {
                            rustle::row_arranged(
                                Modifier::new().fill_max_width(),
                                Arrangement::SpacedBy(theme::sp(3)),
                                Alignment::Center,
                                || {
                                    rustle::basic_text(
                                        Modifier::new().weight(1.0),
                                        session.title.clone(),
                                        theme::line(13, Role::Text),
                                        TextOverflow::Ellipsis,
                                    );
                                    line(format!("{} turns", session.turns), 12, 1.4, Role::Subtle);
                                    line(dollars(session.cost), 12, 1.4, Role::Muted);
                                },
                            );
                        }
                    },
                );
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::areas::SidebarEvent;
    use crate::events::Event;
    use crate::state::Page;

    /// Opening a project's overview asks its machine for the insights; an answer for another
    /// project is ignored, and Fix with agent starts work in the project with the finding's
    /// prompt written in the prompt box.
    #[test]
    fn a_finding_starts_work_that_fixes_it() {
        let mut state = WorkspaceState::new(&[])
            .with_project("/work/app")
            .with_project("/work/site");
        state.take_outbox();
        let mut state = state.handle(Event::pressing(Target::Sidebar(SidebarEvent::Project(1))));
        assert!(state.take_outbox().iter().any(|asked| matches!(
            asked,
            Outgoing::Insights { project: 1, directory, .. } if directory == "/work/site"
        )));
        let report = InsightsReport {
            sessions: 2,
            findings: vec![Finding {
                title: "`make` failed 3 times".to_owned(),
                prompt: "Make `make` work.".to_owned(),
                ..Finding::default()
            }],
            ..InsightsReport::default()
        };
        let state = state.with_insights(0, Ok(InsightsReport::default()));
        assert_eq!(state.insights.report.sessions, 0);
        let state = state.with_insights(1, Ok(report));
        let state = state.handle(Event::pressing(Target::Sidebar(SidebarEvent::InsightFix(
            0,
        ))));
        assert_eq!(state.page, Page::New(1));
        assert_eq!(state.prompt.text(), "Make `make` work.");
    }
}
