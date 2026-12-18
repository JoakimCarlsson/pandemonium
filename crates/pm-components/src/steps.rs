//! What an agent did on the way to a reply: the steps it took, its plan and its questions.

use crate::areas::ChatEvent;
use crate::button;
use crate::events;
use crate::icons;
use crate::parts;
use crate::target::Target;
use crate::theme;
use crate::theme::Frame;
use pm_harness::{
    Diff, Kind as ToolKind, Merge, Permission, PlanStep, Progress, ToolState, Verdict, Worktree,
};
use rustle::TextOverflow;
use rustle::phosphor;
use rustle::{Alignment, BoxAlignment, row_arranged};
use rustle::{Arrangement, Modifier};

use crate::Button;
use crate::Tile;
use crate::button::Variant;
use crate::diff::diff_line;
use crate::diff_syntax::DiffColours;
use crate::file_icon::{file_icon, file_language};
use crate::icons::spinner;
use crate::parts::{clipped, glyph, line};
use crate::sample::{DiffLine, Kind, Step, ToolUse};
use crate::size::Size;

use crate::theme::{Radius, Role};
use crate::{CodeBox, Tally};

/// How many unchanged lines an edit shows around what changed.
const CONTEXT: usize = 2;

/// How tall the detail of a step is at most, in logical pixels.
const DETAIL_HEIGHT: f32 = 280.0;

/// `path` without the folder `root` it is under.
fn relative<'a>(path: &'a str, root: &str) -> &'a str {
    path.strip_prefix(root)
        .map(|rest| rest.trim_start_matches('/'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(path)
}

/// The lines an edit comes to, with a little of what stayed the same around them.
fn changed_lines(diff: &Diff) -> Vec<DiffLine> {
    let old: Vec<&str> = diff.old.as_deref().unwrap_or_default().lines().collect();
    let new: Vec<&str> = diff.new.lines().collect();
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = old[head..]
        .iter()
        .rev()
        .zip(new[head..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let line = |kind, text: &str| DiffLine {
        kind,
        text: text.to_owned(),
    };
    let mut lines = Vec::new();
    for context in &old[head.saturating_sub(CONTEXT)..head] {
        lines.push(line(Kind::Context, context));
    }
    for removed in &old[head..old.len() - tail] {
        lines.push(line(Kind::Remove, removed));
    }
    for added in &new[head..new.len() - tail] {
        lines.push(line(Kind::Add, added));
    }
    for context in old[old.len() - tail..].iter().take(CONTEXT) {
        lines.push(line(Kind::Context, context));
    }
    lines
}

/// What the header of a step's card says and does.
struct Heading<'a> {
    /// The role its mark is tinted with, by the kind of step.
    tone: Role,
    /// What was done.
    verb: &'a str,
    /// What it was done to, when anything.
    target: Option<&'a str>,
    /// What a press on it hands the workspace to fold its body out or in, when it folds.
    id: Option<Target>,
    /// Whether its body is folded out.
    open: bool,
    /// Whether it is still under way, which a shimmer over its words shows.
    live: bool,
}

/// The role a tool of `kind` is tinted with, so the kinds of steps tell apart at a glance.
pub(crate) fn kind_tone(kind: ToolKind) -> Role {
    match kind {
        ToolKind::Read => Role::SyntaxFunction,
        ToolKind::Edit => Role::Warning,
        ToolKind::Search => Role::SyntaxType,
        ToolKind::Execute => Role::SyntaxKeyword,
        ToolKind::Fetch | ToolKind::Other => Role::Accent,
    }
}

/// The colour of `tone` at `alpha` out of 255.
pub(crate) fn tinted(tone: Role, alpha: u8) -> rustle::Color {
    rustle::Color {
        a: alpha,
        ..theme::color(tone)
    }
}

/// Emits one step as a card: a header with its mark (`mark` emits it) on a chip tinted by
/// its kind, what was done and to what, and what came of it (`detail` emits it); under it,
/// while it is open, `body` folding out and in.
#[track_caller]
fn step_card(
    heading: Heading<'_>,
    mark: impl FnOnce(),
    detail: impl FnOnce(),
    body: impl FnOnce(),
) {
    let Heading {
        tone,
        verb,
        target,
        id,
        open,
        live,
    } = heading;
    rustle::column_arranged(
        Modifier::new().fill_max_width().panel(Radius::Lg).clip(),
        Arrangement::Start,
        Alignment::Start,
        || {
            let own = events::pressable(
                Modifier::new()
                    .fill_max_width()
                    .height_in(theme::sp(9), f32::INFINITY),
                id,
            )
            .padding_xy(theme::sp(2), 0.0);
            rustle::row_arranged(
                own,
                Arrangement::SpacedBy(theme::sp(2.5)),
                Alignment::Center,
                || {
                    rustle::row_arranged(
                        Modifier::new()
                            .size(theme::sp(6), theme::sp(6))
                            .background_rounded(tinted(tone, 40), Radius::Md.px()),
                        Arrangement::Center,
                        Alignment::Center,
                        mark,
                    );
                    let words = if live {
                        crate::motion::shimmer(theme::color(Role::Surface))
                    } else {
                        Modifier::new()
                    };
                    rustle::row_arranged(words, Arrangement::Start, Alignment::Center, || {
                        line(verb, 13, 1.4, Role::Muted)
                    });
                    if let Some(target) = target {
                        clipped_mono(target, verb == "Ran");
                    } else {
                        rustle::spacer(Modifier::new().weight(1.0));
                    }
                    detail();
                    if id.is_some() {
                        glyph(icons::chevron(open), 3.5, Role::Subtle);
                    }
                },
            );
            rustle::animated_visibility(open, || {
                rustle::column_arranged(
                    Modifier::new().fill_max_width().padding_each(
                        theme::sp(2),
                        0.0,
                        theme::sp(2),
                        theme::sp(2),
                    ),
                    Arrangement::Start,
                    Alignment::Start,
                    body,
                );
            });
        },
    );
}

/// Emits the dot that says how a tool got on: the accent while it runs, then green or red.
fn status_dot(state: ToolState) {
    let tone = match state {
        ToolState::Running => Role::Accent,
        ToolState::Done => Role::Success,
        ToolState::Failed => Role::Danger,
    };
    rustle::spacer(
        Modifier::new()
            .size(theme::sp(1.5), theme::sp(1.5))
            .background_rounded(theme::color(tone), Radius::Full.px()),
    );
}

/// Emits a box that takes the room left in its row and cuts a line of code short at its edge, on a chip when `chip` is set.
fn clipped_mono(content: &str, chip: bool) {
    let code = theme::code(12, Role::Text);
    rustle::row_arranged(
        Modifier::new().weight(1.0),
        Arrangement::Start,
        Alignment::Start,
        || {
            let holder = Modifier::new().clip();
            let holder = if chip {
                Modifier::new()
                    .background_rounded(theme::color(Role::Surface), Radius::Md.px())
                    .clip()
                    .padding_xy(theme::sp(1.5), 0.0)
            } else {
                holder
            };
            rustle::row_arranged(holder, Arrangement::Start, Alignment::Start, || {
                rustle::basic_text(Modifier::new(), content, code, TextOverflow::Ellipsis)
            });
        },
    );
}

/// Emits the mark of how a tool got on: a turning ring, or the glyph that is its kind.
fn tool_mark(tool: &ToolUse) {
    let tone = kind_tone(tool.kind);
    match tool.state {
        ToolState::Running => spinner(3.5, tone),
        ToolState::Failed => glyph(phosphor::X, 3.5, Role::Danger),
        ToolState::Done => match tool.kind {
            ToolKind::Read | ToolKind::Edit => {
                let path = tool
                    .target
                    .as_deref()
                    .or(tool.diff.as_ref().map(|diff| diff.path.as_str()))
                    .unwrap_or_default();
                file_icon(path, 4.0);
            }
            ToolKind::Search => glyph(phosphor::MAGNIFYING_GLASS, 3.5, tone),
            ToolKind::Execute => glyph(phosphor::TERMINAL, 3.5, tone),
            ToolKind::Fetch | ToolKind::Other => glyph(phosphor::CHECK, 3.5, tone),
        },
    }
}

/// The printed output of `tool` worth showing under its line, when it has some.
fn tool_output(tool: &ToolUse) -> Option<&str> {
    tool.output.as_deref().filter(|output| !output.is_empty())
}

/// Whether `tool` has a detail to fold out under its line: what an edit changed, or what it printed.
fn has_detail(tool: &ToolUse) -> bool {
    tool.diff.is_some() || tool_output(tool).is_some()
}

/// Emits the detail under a tool's line, when it has some.
fn tool_detail(tool: &ToolUse) {
    if let Some(diff) = &tool.diff {
        let lines = changed_lines(diff);
        let colours = DiffColours::of(&lines, file_language(&diff.path).as_deref());
        detail_box(|| {
            for (at, line) in lines.iter().enumerate() {
                diff_line(line.kind, &line.text, colours.line(at));
            }
        });
        return;
    }
    let Some(output) = tool_output(tool) else {
        return;
    };
    detail_box(move || {
        for printed in output
            .lines()
            .filter(|printed| !printed.starts_with("```"))
            .take(40)
        {
            rustle::row_arranged(
                Modifier::new().padding_xy(theme::sp(3.5), 0.0),
                Arrangement::Start,
                Alignment::Start,
                || {
                    rustle::basic_text(
                        Modifier::new(),
                        printed.replace('\t', "    "),
                        theme::mono_style(12, 1.6).color(theme::color(Role::Muted)),
                        TextOverflow::Ellipsis,
                    );
                },
            );
        }
    });
}

/// Emits the box of code the detail of a step folds out in, as wide as the steps and at most [`DETAIL_HEIGHT`] tall, holding what `content` emits.
#[track_caller]
fn detail_box(content: impl FnOnce()) {
    CodeBox::new(content)
        .modifier(Modifier::new().fill_max_width())
        .max_height(DETAIL_HEIGHT)
        .build();
}

/// Emits one tool of the steps as a card, folding out its detail only when it has a step `id` to fold it by.
#[track_caller]
fn tool_line(tool: &ToolUse, root: &str, id: Option<Target>, open: bool) {
    let target = tool.target.as_deref().map(|target| relative(target, root));
    let (verb, shown) = match tool.kind {
        ToolKind::Read => ("Read", target),
        ToolKind::Search => ("Searched for", target),
        ToolKind::Edit => (
            "Edited",
            target.or(tool.diff.as_ref().map(|diff| relative(&diff.path, root))),
        ),
        ToolKind::Execute => ("Ran", target),
        ToolKind::Fetch | ToolKind::Other => (tool.title.as_str(), None),
    };
    let detail = || {
        match tool.kind {
            ToolKind::Edit => {
                if let Some(diff) = &tool.diff {
                    let changes = changed_lines(diff);
                    let count = |wanted| changes.iter().filter(|line| line.kind == wanted).count();
                    Tally::new(count(Kind::Add), count(Kind::Remove))
                        .size(11)
                        .build();
                }
            }
            ToolKind::Execute => match (tool.seconds, tool.state) {
                (Some(seconds), state) => {
                    let (word, tone) = if state == ToolState::Failed {
                        ("failed", Role::Danger)
                    } else {
                        ("passed", Role::Success)
                    };
                    line(format!("{word} · {}", elapsed(seconds)), 11, 1.4, tone);
                }
                (None, ToolState::Running) => line(
                    format!("running · {}", elapsed(tool.started.elapsed().as_secs())),
                    11,
                    1.4,
                    Role::Muted,
                ),
                (None, _) => {}
            },
            _ => {
                if let Some(seconds) = tool.seconds.filter(|seconds| *seconds > 0) {
                    line(elapsed(seconds), 11, 1.4, Role::Subtle);
                }
            }
        }
        status_dot(tool.state);
    };
    let expandable = id.is_some() && has_detail(tool);
    step_card(
        Heading {
            tone: kind_tone(tool.kind),
            verb,
            target: shown,
            id: id.filter(|_| expandable),
            open: open && expandable,
            live: tool.state == ToolState::Running,
        },
        || tool_mark(tool),
        detail,
        || tool_detail(tool),
    );
}

/// How long something has gone on, in words: `42s` or `3m 05s`.
pub fn elapsed(seconds: u64) -> String {
    if seconds >= 60 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

/// Emits the mark of how a subagent is getting on: a turning ring, a dot once it is done, or a cross.
fn agent_mark(state: ToolState) {
    rustle::row_arranged(
        Modifier::new().size(theme::sp(4), theme::sp(4)),
        Arrangement::Start,
        Alignment::Center,
        || match state {
            ToolState::Running => spinner(3.5, Role::Muted),
            ToolState::Done => rustle::spacer(
                Modifier::new()
                    .size(theme::sp(1.5), theme::sp(1.5))
                    .background_rounded(theme::color(Role::Subtle), Radius::Full.px()),
            ),
            ToolState::Failed => glyph(phosphor::X, 3.5, Role::Danger),
        },
    );
}

/// Emits the chip of a subagent working in a git worktree of its own: that it does, while it works, and what became of its changes once it ended.
fn worktree_chip(worktree: &Worktree) {
    let (words, role) = match &worktree.merge {
        None => ("worktree".to_owned(), Role::Muted),
        Some(Merge::Applied { files }) if files.len() == 1 => {
            ("applied 1 file".to_owned(), Role::Success)
        }
        Some(Merge::Applied { files }) => (format!("applied {} files", files.len()), Role::Success),
        Some(Merge::Unchanged) => ("no changes".to_owned(), Role::Subtle),
        Some(Merge::Conflicted { .. }) => ("conflict".to_owned(), Role::Danger),
        Some(Merge::Held { .. }) => ("not applied".to_owned(), Role::Warning),
    };
    rustle::row_arranged(
        chip_box(),
        Arrangement::SpacedBy(theme::sp(1)),
        Alignment::Center,
        || {
            glyph(phosphor::GIT_FORK, 3.0, role);
            rustle::basic_text(
                Modifier::new(),
                words,
                theme::text_style(12, 1.4).color(theme::color(role)),
                TextOverflow::Ellipsis,
            );
        },
    );
}

/// The modifier of a small chip on a subagent's row: a rounded quiet fill, inset at its ends.
fn chip_box() -> Modifier {
    Modifier::new()
        .background_rounded(theme::color(Role::SurfaceHover), Radius::Md.px())
        .padding_xy(theme::sp(1.5), 0.0)
}

/// Emits `words` small and muted on a chip: the kind of a subagent, or the model it runs as.
#[track_caller]
fn quiet_text(words: String) {
    let kind = theme::text_style(12, 1.4).color(theme::color(Role::Muted));
    rustle::row_arranged(chip_box(), Arrangement::Start, Alignment::Start, || {
        rustle::basic_text(Modifier::new(), words, kind, TextOverflow::Ellipsis)
    });
}

/// Emits what a subagent has cost so far, `micros` millionths of a US dollar, as a muted amount cut short when the row runs out of room.
fn cost_label(micros: u64) {
    rustle::basic_text(
        Modifier::new().clip(),
        crate::spend::dollars(micros),
        theme::line(12, Role::Subtle),
        TextOverflow::Ellipsis,
    );
}

/// The steps of `all` that are the work of the subagent `parent`.
fn beneath<'a>(all: &'a [Step], parent: &str) -> Vec<&'a ToolUse> {
    all.iter()
        .filter_map(|step| match step {
            Step::Tool(tool) if tool.parent.as_deref() == Some(parent) => Some(tool),
            _ => None,
        })
        .collect()
}

/// Whether the step at `position` of `all` is a tool of a subagent that the steps hold, which its card shows.
pub fn is_inside_card(all: &[Step], position: usize) -> bool {
    let Step::Tool(tool) = &all[position] else {
        return false;
    };
    tool.parent.as_deref().is_some_and(|parent| {
        all.iter()
            .any(|step| matches!(step, Step::Tool(held) if held.id == parent && held.is_subagent()))
    })
}

/// Emits the card of subagents, a live tree: how many there are and how many are at work, then a row for each that says what it is doing now and folds out the tools it used, with a button that stops it while it is at work and can be stopped.
///
/// `at` are the positions in `all`, the steps of the reply at `message`, of the tools that start them.
#[track_caller]
pub fn subagents(
    all: &[Step],
    at: &[usize],
    message: usize,
    opened: &dyn Fn(usize) -> bool,
    root: &str,
) {
    let agents: Vec<(usize, &ToolUse)> = at
        .iter()
        .filter_map(|position| match &all[*position] {
            Step::Tool(tool) => Some((*position, tool)),
            _ => None,
        })
        .collect();
    let working = agents
        .iter()
        .filter(|(_, tool)| tool.is_working_agent())
        .count();
    let title = match (agents.len(), working) {
        (1, 0) => "1 subagent".to_owned(),
        (count, 0) => format!("{count} subagents"),
        (1, _) => "1 subagent · running".to_owned(),
        (count, working) => format!("{count} subagents · {working} running"),
    };
    rustle::column_arranged(
        Modifier::new().fill_max_width().panel(Radius::Lg).clip(),
        Arrangement::Start,
        Alignment::Start,
        || {
            parts::bar(10, 3.5, 2.5, || {
                glyph(phosphor::GIT_FORK, 4.0, Role::Muted);
                line(title, 13, 1.4, Role::Text);
            });
            for (position, tool) in agents {
                rustle::key(position, || {
                    agent_row(all, message, opened, root, position, tool)
                });
            }
        },
    );
}

/// Emits the row of the subagent started by `tool`, at `position` of `all`, the steps of the reply at `message`, folded out to the tools it used while `opened` says so.
#[track_caller]
fn agent_row(
    all: &[Step],
    message: usize,
    opened: &dyn Fn(usize) -> bool,
    root: &str,
    position: usize,
    tool: &ToolUse,
) {
    let used = beneath(all, &tool.id);
    let open = opened(position);
    let id = Target::Chat(ChatEvent::Step { message, position });
    let described = tool.target.as_deref().unwrap_or(&tool.title);
    let running = tool.state == ToolState::Running;
    let now_using = used
        .iter()
        .rev()
        .find(|used| used.state == ToolState::Running)
        .or(used.last())
        .filter(|_| running)
        .map(|using| doing(using, root));
    rustle::column_arranged(
        Modifier::new().fill_max_width(),
        Arrangement::Start,
        Alignment::Start,
        || {
            let shimmering = if running {
                crate::motion::shimmer(theme::color(Role::Surface))
            } else {
                Modifier::new()
            };
            Tile::new(id)
                .height(10.0)
                .gap(2.5)
                .radius(Radius::Xs)
                .inner(Modifier::new().padding_xy(theme::sp(3.5), 0.0))
                .modifier(Modifier::new().fill_max_width().chain(shimmering))
                .build_with(|| {
                    agent_mark(tool.state);
                    if tool.agent.as_deref() != Some("agent") {
                        quiet_text(tool.agent.clone().unwrap_or_default());
                    }
                    if let Some(worktree) = tool.worktree.as_deref() {
                        worktree_chip(worktree);
                    }
                    clipped(described, 13, Role::Text);
                    if let Some(runs_as) = tool.runs_as.clone() {
                        quiet_text(runs_as);
                    }
                    if let Some(cost) = tool.cost {
                        cost_label(cost);
                    }
                    line(
                        match used.len() {
                            1 => "1 tool".to_owned(),
                            count => format!("{count} tools"),
                        },
                        12,
                        1.4,
                        Role::Subtle,
                    );
                    if tool.stoppable().is_some() {
                        Button::icon(
                            phosphor::STOP,
                            Target::Chat(ChatEvent::SubagentStop { message, position }),
                        )
                        .size(Size::Xs)
                        .tooltip("Stop this subagent")
                        .build();
                    }
                    glyph(icons::chevron(open), 3.5, Role::Subtle);
                });
            if let Some(using) = now_using {
                rustle::row_arranged(
                    Modifier::new().fill_max_width().padding_each(
                        theme::sp(10),
                        0.0,
                        theme::sp(3.5),
                        theme::sp(1.5),
                    ),
                    Arrangement::SpacedBy(theme::sp(1.5)),
                    Alignment::Center,
                    || {
                        glyph(phosphor::ARROW_ELBOW_DOWN_RIGHT, 3.0, Role::Subtle);
                        clipped(&using, 12, Role::Subtle);
                    },
                );
            }
            rustle::animated_visibility(open && !used.is_empty(), || {
                rustle::stack_with(
                    Modifier::new()
                        .fill_max_width()
                        .padding_each(theme::sp(5.5), 0.0, 0.0, 0.0),
                    || {
                        rustle::vertical_divider(
                            Modifier::new()
                                .match_parent_size()
                                .wrap_content_width(BoxAlignment::CenterStart, false),
                            1.0,
                            theme::color(Role::Border),
                        );
                        rustle::column_arranged(
                            Modifier::new().fill_max_width().padding_each(
                                theme::sp(4.5),
                                0.0,
                                theme::sp(3.5),
                                theme::sp(2),
                            ),
                            Arrangement::SpacedBy(theme::sp(1)),
                            Alignment::Start,
                            || {
                                for tool in &used {
                                    tool_line(tool, root, None, false);
                                }
                            },
                        );
                    },
                );
            });
        },
    );
}

/// What `tool` is doing, in a few words, with its target shown relative to `root`: `Reading src/lib.rs`.
fn doing(tool: &ToolUse, root: &str) -> String {
    let target = tool.target.as_deref().map(|target| relative(target, root));
    let verb = match tool.kind {
        ToolKind::Read => "Reading",
        ToolKind::Search => "Searching for",
        ToolKind::Edit => "Editing",
        ToolKind::Execute => "Running",
        ToolKind::Fetch | ToolKind::Other => return tool.title.clone(),
    };
    match target {
        Some(target) => format!("{verb} {target}"),
        None => verb.to_owned(),
    }
}

/// Emits the mark in front of a plan step: a filled check when done, a spinner while under way, an empty ring when not begun.
fn plan_mark(progress: Progress) {
    match progress {
        Progress::Done => row_arranged(
            Modifier::new()
                .size(theme::sp(4), theme::sp(4))
                .background_rounded(theme::color(Role::Success), Radius::Full.px()),
            Arrangement::Center,
            Alignment::Center,
            || glyph(phosphor::CHECK, 3.0, Role::OnSuccess),
        ),
        Progress::Doing => spinner(4.0, Role::Muted),
        Progress::Pending => rustle::spacer(
            Modifier::new()
                .size(theme::sp(4), theme::sp(4))
                .border(1.0, theme::color(Role::Subtle), Radius::Full.px())
                .padding(1.0),
        ),
    }
}

/// Emits the agent's plan as a card: a header saying how far it has got over a checklist that strikes through what is done.
#[track_caller]
pub fn plan(items: &[PlanStep]) {
    let done = items
        .iter()
        .filter(|item| item.progress == Progress::Done)
        .count();
    let finished = done == items.len();
    rustle::column_arranged(
        Modifier::new().fill_max_width().panel(Radius::Xl).clip(),
        Arrangement::Start,
        Alignment::Start,
        || {
            parts::bar(12, 4, 3, || {
                glyph(
                    phosphor::CHECK_CIRCLE,
                    4.5,
                    if finished { Role::Success } else { Role::Muted },
                );
                line(
                    format!("Plan · {done} of {} done", items.len()),
                    14,
                    1.4,
                    Role::Text,
                );
            });
            rustle::column_arranged(
                Modifier::new()
                    .fill_max_width()
                    .padding_xy(theme::sp(4), theme::sp(3.5)),
                Arrangement::SpacedBy(theme::sp(3)),
                Alignment::Start,
                || {
                    for item in items {
                        let (tone, struck) = match item.progress {
                            Progress::Done => (Role::Subtle, true),
                            Progress::Doing => (Role::Text, false),
                            Progress::Pending => (Role::Muted, false),
                        };
                        let kind = theme::line(13, tone);
                        let kind = if struck { kind.strikethrough() } else { kind };
                        rustle::row_arranged(
                            Modifier::new().fill_max_width(),
                            Arrangement::SpacedBy(theme::sp(3)),
                            Alignment::Center,
                            || {
                                rustle::row_arranged(
                                    Modifier::new().size(theme::sp(4), theme::sp(4)),
                                    Arrangement::Start,
                                    Alignment::Center,
                                    || plan_mark(item.progress),
                                );
                                rustle::basic_text(
                                    Modifier::new().weight(1.0).clip(),
                                    &item.text,
                                    kind,
                                    TextOverflow::Ellipsis,
                                );
                            },
                        );
                    }
                },
            );
        },
    );
}

/// Emits the steps of the reply at `message`, held in `all`, from position `range.start` to `range.end`: one line each, the plan as a card and the subagents together in one.
#[track_caller]
pub fn steps(
    all: &[Step],
    range: std::ops::Range<usize>,
    message: usize,
    opened: impl Fn(usize) -> bool,
    root: &str,
) {
    rustle::stack_with(Modifier::new(), || {
        rustle::vertical_divider(
            Modifier::new()
                .match_parent_size()
                .wrap_content_width(BoxAlignment::CenterStart, false),
            1.0,
            theme::color(Role::Border),
        );
        rustle::column_arranged(
            Modifier::new()
                .padding_each(1.0, 0.0, 0.0, 0.0)
                .padding_each(theme::sp(4), 0.0, 0.0, 0.0),
            Arrangement::SpacedBy(theme::sp(1)),
            Alignment::Start,
            || {
                let mut agents: Vec<usize> = Vec::new();
                let flush = |agents: &mut Vec<usize>| {
                    if let Some(&first) = agents.first() {
                        rustle::key(("agents", first), || {
                            subagents(all, agents, message, &opened, root)
                        });
                        agents.clear();
                    }
                };
                for position in range {
                    if is_inside_card(all, position) {
                        continue;
                    }
                    let id = Target::Chat(ChatEvent::Step { message, position });
                    let open = opened(position);
                    match &all[position] {
                        Step::Tool(tool) if tool.is_subagent() => agents.push(position),
                        Step::Tool(tool) => {
                            flush(&mut agents);
                            rustle::key(position, || tool_line(tool, root, Some(id), open));
                        }
                        Step::Plan(items) => {
                            flush(&mut agents);
                            rustle::key(position, || plan(items));
                        }
                        Step::Thought(thought) => {
                            flush(&mut agents);
                            let words = match thought.seconds {
                                Some(seconds) => format!("Thought for {seconds}s"),
                                None => "Thinking…".to_owned(),
                            };
                            rustle::key(position, || {
                                step_card(
                                    Heading {
                                        tone: Role::Accent,
                                        verb: &words,
                                        target: None,
                                        id: Some(id),
                                        open,
                                        live: thought.seconds.is_none(),
                                    },
                                    || glyph(phosphor::SPARKLE, 3.5, Role::Accent),
                                    || {},
                                    || {
                                        rustle::basic_text(
                                            Modifier::new(),
                                            thought.text.clone(),
                                            theme::text_style(12, 1.6)
                                                .italic()
                                                .color(theme::color(Role::Subtle))
                                                .wrap(rustle::TextWrap::Word),
                                            TextOverflow::Clip,
                                        );
                                    },
                                );
                            });
                        }
                    }
                }
                flush(&mut agents);
            },
        );
    });
}

/// What the card around a command and the command's own padding take from the card's width, in logical pixels.
const COMMAND_INSET: f32 = 64.0;

/// What the card's padding and border take from the card's width, in logical pixels.
const CARD_INSET: f32 = 34.0;

/// Emits the card that asks whether the agent may go ahead, `width` logical pixels wide: what it wants to do, its command broken to fit, and a button for each answer.
#[track_caller]
pub fn question(ask: &Permission, width: f32) {
    let title = theme::text_style(13, 1.4).color(theme::color(Role::Text));
    rustle::column_arranged(
        Modifier::new()
            .panel(Radius::Xl)
            .padding_xy(theme::sp(4), theme::sp(3)),
        Arrangement::SpacedBy(theme::sp(2.5)),
        Alignment::Start,
        || {
            line("Needs your approval", 12, 1.4, Role::Muted);
            rustle::column_arranged(
                Modifier::new(),
                Arrangement::Start,
                Alignment::Start,
                || {
                    for piece in rustle::wrap_at_spaces(&ask.title, &title, width - CARD_INSET) {
                        rustle::basic_text(
                            Modifier::new(),
                            &ask.title[piece.start..piece.end],
                            title,
                            TextOverflow::Ellipsis,
                        );
                    }
                },
            );
            if let Some(command) = &ask.command {
                let kind = theme::mono_style(12, 1.6).color(theme::color(Role::Text));
                let shown = format!("$ {command}").replace('\t', "    ");
                let room = width - COMMAND_INSET;
                rustle::column_arranged(
                    Modifier::new()
                        .fill_max_width()
                        .background_rounded(theme::color(Role::Background), Radius::Lg.px())
                        .padding_xy(theme::sp(3), theme::sp(2)),
                    Arrangement::Start,
                    Alignment::Start,
                    || {
                        for piece in rustle::wrap_at_spaces(&shown, &kind, room) {
                            rustle::basic_text(
                                Modifier::new(),
                                &shown[piece.start..piece.end],
                                kind,
                                TextOverflow::Ellipsis,
                            );
                        }
                    },
                );
            }
            answers(ask, width - CARD_INSET);
        },
    );
}

/// Emits a button for each answer on offer, the refusal first and the boldest last, gathered at the end of the line and wrapping when they do not fit one line.
#[track_caller]
fn answers(ask: &Permission, width: f32) {
    let order = |verdict: &Verdict| match verdict {
        Verdict::Reject => 0,
        Verdict::Allow => 1,
        Verdict::Always => 2,
    };
    let mut choices: Vec<(usize, &pm_harness::Choice)> = ask.choices.iter().enumerate().collect();
    choices.sort_by_key(|(_, choice)| order(&choice.verdict));
    rustle::flow_row_with(
        Modifier::new().fill_max_width(),
        rustle::FlowOptions::new(theme::sp(2), theme::sp(2))
            .arrangement(Arrangement::End)
            .item_alignment(Alignment::Center),
        || {
            for (index, choice) in choices {
                button::small_button(
                    &choice.name,
                    Target::Chat(ChatEvent::Choice(index)),
                    variant_of(&choice.verdict),
                )
                .wrapped(width)
                .build();
            }
        },
    );
}

/// The look of the button that answers with `verdict`: quiet for a refusal, outlined for once and filled for the boldest, which goes ahead without asking again.
pub(crate) fn variant_of(verdict: &Verdict) -> Variant {
    match verdict {
        Verdict::Reject => Variant::Ghost,
        Verdict::Allow => Variant::Outline,
        Verdict::Always => Variant::Default,
    }
}
