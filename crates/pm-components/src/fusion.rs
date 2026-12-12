//! Fusion where it shows: the selector at the top of the model menu that sets a conversation's `fusion` setting, the model chip of the prompt box while fusion is on, and the line at the start of each turn that follows the plan fusion made for it, leg by leg.

use crate::areas::ComposerEvent;
use crate::parts::glyph;
use crate::settings_fusion::short_name;
use crate::state::WorkspaceState;
use crate::target::Target;
use crate::theme;
use crate::theme::Role;
use pm_harness::{FusionLeg, Pick, Setting};
use rustle::{Alignment, Arrangement, Modifier, TextOverflow, phosphor};

/// The id and category of the conversation setting that sets fusion's level.
pub const FUSION: &str = "fusion";

/// The values of the `fusion` setting, from off to the most thorough.
pub const LEVELS: [&str; 4] = ["off", "standard", "high", "max"];

/// What the selector calls each of [`LEVELS`].
pub const LEVEL_NAMES: [&str; 4] = ["Off", "Standard", "High", "Max"];

/// What the line under the selector says while fusion is off.
pub const OFF_NOTE: &str = "Every message goes to the model you pick below.";

/// What the line under the selector says while fusion is on.
pub const ON_NOTE: &str = "Each message gets a plan: one model, a cheaper draft checked by a judge, or a draft reviewed by critics. Standard is cheapest, Max most thorough.";

/// The name of `level`, a value of the `fusion` setting, as the selector shows it; the value itself when it is not one of [`LEVELS`].
pub fn level_name(level: &str) -> &str {
    LEVELS
        .iter()
        .position(|known| *known == level)
        .map_or(level, |place| LEVEL_NAMES[place])
}

/// The level fusion stands at for the conversation the prompt is for: its `fusion` setting, or `off` while it has none.
pub(crate) fn fusion_level(state: &WorkspaceState) -> String {
    state
        .settings_now()
        .iter()
        .find(|setting| setting.id == FUSION)
        .map_or_else(|| LEVELS[0].to_owned(), |setting| setting.current.clone())
}

/// What the model chip says: `main`, the model picked, while `level` is off; `Fusion` at the standard level and `Fusion` with the level's name above it.
pub fn chip_words(main: &str, level: &str) -> String {
    match level {
        "off" => main.to_owned(),
        "standard" => "Fusion".to_owned(),
        other => format!("Fusion {}", level_name(other)),
    }
}

/// What hovering the model chip says while fusion is on at `level`; nothing while it is off.
pub fn chip_tip(level: &str) -> Option<String> {
    (level != "off").then(|| {
        format!(
            "Fusion {}: each message gets a plan; the models used are shown on each answer.",
            level_name(level)
        )
    })
}

/// What the line under the selector says for `level`.
pub fn fusion_note(level: &str) -> &'static str {
    if level == "off" { OFF_NOTE } else { ON_NOTE }
}

/// The `fusion` setting as an agent offers it, standing at `current`, for a conversation whose agent has not told it yet.
fn fusion_setting(current: &str) -> Setting {
    Setting {
        id: FUSION.to_owned(),
        category: FUSION.to_owned(),
        name: "Fusion".to_owned(),
        current: current.to_owned(),
        picks: LEVELS
            .iter()
            .zip(LEVEL_NAMES)
            .map(|(value, name)| Pick {
                value: (*value).to_owned(),
                name: name.to_owned(),
                description: String::new(),
            })
            .collect(),
    }
}

impl WorkspaceState {
    /// Sets fusion to the level at `index` of [`LEVELS`] for the conversation the prompt is for: at once for an open session, and for new work when it starts, remembered for the agent's next conversations as other choices are.
    pub(crate) fn pick_fusion(&mut self, index: usize) {
        let Some(value) = LEVELS.get(index) else {
            return;
        };
        let held = match self.open_index() {
            Some(session) => self
                .sessions
                .get_mut(session)
                .map(|session| &mut session.settings),
            None => self.agent_settings.get_mut(self.agent),
        };
        if let Some(held) = held
            && !held.iter().any(|setting| setting.id == FUSION)
        {
            held.push(fusion_setting(LEVELS[0]));
        }
        self.change(FUSION, value);
    }
}

/// Emits the selector at the top of the model menu: its name, the four levels side by side with the one in use marked, and the line under them saying what the level does.
#[track_caller]
pub(crate) fn fusion_row(state: &WorkspaceState) {
    let level = fusion_level(state);
    let picked = LEVELS.iter().position(|known| *known == level).unwrap_or(0);
    rustle::column_arranged(
        Modifier::new()
            .fill_max_width()
            .padding_xy(theme::sp(2.5), theme::sp(1.5)),
        Arrangement::SpacedBy(theme::sp(1.5)),
        Alignment::Start,
        || {
            rustle::row_arranged(
                Modifier::new().fill_max_width(),
                Arrangement::SpacedBy(theme::sp(3)),
                Alignment::Center,
                || {
                    rustle::column_arranged(
                        Modifier::new().weight(1.0),
                        Arrangement::Start,
                        Alignment::Start,
                        || crate::parts::line("Fusion", 13, 1.4, Role::Text),
                    );
                    crate::settings_row::choices(&LEVEL_NAMES, picked, |index| {
                        Some(Target::Composer(ComposerEvent::Fusion(index)))
                    });
                },
            );
            crate::parts::wrapping(
                Modifier::new().fill_max_width(),
                fusion_note(&level),
                12,
                1.4,
                if picked == 0 {
                    Role::Muted
                } else {
                    Role::Warning
                },
            );
        },
    );
}

/// How a leg of a fusion plan stands, as the progress line marks it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegLook {
    /// Not started yet: muted.
    Pending,
    /// Under way: in the accent colour, followed by an ellipsis.
    Running,
    /// Finished: followed by a check, or by its note when it has one.
    Done,
    /// Not needed, as a repair after a draft that stood: struck through in words.
    Skipped,
    /// Gave up: marked in the danger colour.
    Failed,
}

/// How `state`, a leg's state as the harness tells it, looks on the progress line; an unknown state looks pending.
pub fn leg_look(state: &str) -> LegLook {
    match state {
        "running" => LegLook::Running,
        "done" => LegLook::Done,
        "skipped" => LegLook::Skipped,
        "failed" => LegLook::Failed,
        _ => LegLook::Pending,
    }
}

/// The name `pattern`, a plan's pattern as the harness tells it, is shown by.
pub fn pattern_name(pattern: &str) -> String {
    match pattern {
        "single" => "Single".to_owned(),
        "cascade" => "Cascade".to_owned(),
        "critique" => "Critique".to_owned(),
        other => other.to_owned(),
    }
}

/// The word `role`, a leg's role as the harness tells it, is shown by; nothing for the solver, which a single plan names by its model alone.
pub fn role_name(role: &str) -> Option<&str> {
    match role {
        "solver" => None,
        "drafter" => Some("Draft"),
        "judge" => Some("Judge"),
        "critic" => Some("Critic"),
        "repairer" => Some("Repair"),
        "reviser" => Some("Revise"),
        other => Some(other),
    }
}

/// What a leg's note says on the line: the note without a leading `score `, so a judge reads `2/5`.
fn note_words(note: &str) -> &str {
    note.strip_prefix("score ").unwrap_or(note)
}

/// The words of `leg` before its mark: its role and its model without the provider, then its note when it has one.
fn leg_text(leg: &FusionLeg) -> String {
    let model = short_name(&leg.model);
    let mut words = match role_name(&leg.role) {
        Some(role) => format!("{role} {model}"),
        None => model.to_owned(),
    };
    if let Some(note) = leg.note.as_deref().filter(|note| !note.is_empty()) {
        words.push(' ');
        words.push_str(note_words(note));
    }
    words
}

/// The mark after a leg's words: `…` while it runs, `✓` once done without a note, `skipped` or `failed`, and nothing while it waits or once done with a note.
fn leg_mark(leg: &FusionLeg) -> Option<&'static str> {
    match leg_look(&leg.state) {
        LegLook::Pending => None,
        LegLook::Running => Some("…"),
        LegLook::Done if leg.note.as_deref().is_some_and(|note| !note.is_empty()) => None,
        LegLook::Done => Some("✓"),
        LegLook::Skipped => Some("skipped"),
        LegLook::Failed => Some("failed"),
    }
}

/// The words of `leg` on the progress line, its mark included.
pub fn leg_words(leg: &FusionLeg) -> String {
    match leg_mark(leg) {
        Some(mark) => format!("{} {mark}", leg_text(leg)),
        None => leg_text(leg),
    }
}

/// The progress line of a plan of `pattern` with `legs` as text: the pattern's name, then each leg, separated by dots.
pub fn progress_words(pattern: &str, legs: &[FusionLeg]) -> String {
    std::iter::once(pattern_name(pattern))
        .chain(legs.iter().map(leg_words))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Emits the dot between two pieces of the progress line.
#[track_caller]
fn separator() {
    rustle::basic_text(
        Modifier::new(),
        "·",
        theme::line(12, Role::Subtle),
        TextOverflow::Clip,
    );
}

/// Emits one leg of the progress line: its words in the colour its state gives, and its mark as an icon or a word.
#[track_caller]
fn leg_piece(leg: &FusionLeg) {
    let look = leg_look(&leg.state);
    let role = match look {
        LegLook::Pending | LegLook::Skipped => Role::Subtle,
        LegLook::Running => Role::Accent,
        LegLook::Done => Role::Muted,
        LegLook::Failed => Role::Danger,
    };
    rustle::row_arranged(
        Modifier::new(),
        Arrangement::SpacedBy(theme::sp(1)),
        Alignment::Center,
        || {
            rustle::basic_text(
                Modifier::new(),
                leg_text(leg),
                theme::line(12, role),
                TextOverflow::Clip,
            );
            match (look, leg_mark(leg)) {
                (LegLook::Done, Some(_)) => glyph(phosphor::CHECK, 3.0, Role::Success),
                (LegLook::Failed, _) => glyph(phosphor::X, 3.0, Role::Danger),
                (_, Some(mark)) => rustle::basic_text(
                    Modifier::new(),
                    mark,
                    theme::line(12, role),
                    TextOverflow::Clip,
                ),
                (_, None) => {}
            }
        },
    );
}

/// Emits the progress line at the start of a turn that fusion planned as `pattern` with `legs`: a mark, the pattern's name, then each leg as it stands, wrapping when the line is too long.
#[track_caller]
pub fn fusion_progress(pattern: &str, legs: &[FusionLeg]) {
    let name = pattern_name(pattern);
    rustle::flow_row_with(
        Modifier::new().padding_xy(theme::sp(1), theme::sp(0.5)),
        rustle::FlowOptions::new(theme::sp(1.5), theme::sp(1)).item_alignment(Alignment::Center),
        || {
            glyph(phosphor::GIT_FORK, 3.5, Role::Warning);
            rustle::basic_text(
                Modifier::new(),
                name,
                theme::strong(12, Role::Muted),
                TextOverflow::Clip,
            );
            for (place, leg) in legs.iter().enumerate() {
                rustle::key(place, || {
                    separator();
                    leg_piece(leg);
                });
            }
        },
    );
}

#[cfg(test)]
/// Tests for what the chip, the selector and the progress line say, and what the selector sends.
mod tests {
    use super::*;
    use crate::events::Event;
    use crate::state::{Outgoing, Page};

    /// A leg playing `role` on `model`, standing at `state`, with `note`.
    fn leg(role: &str, model: &str, state: &str, note: Option<&str>) -> FusionLeg {
        FusionLeg {
            role: role.to_owned(),
            model: model.to_owned(),
            state: state.to_owned(),
            note: note.map(str::to_owned),
        }
    }

    /// The `fusion` settings sent since the last look, by session and value.
    fn sets(state: &mut WorkspaceState) -> Vec<(usize, String)> {
        state
            .take_outbox()
            .into_iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::Set {
                    session,
                    setting,
                    value,
                } if setting == FUSION => Some((session, value)),
                _ => None,
            })
            .collect()
    }

    /// The chip names the model while fusion is off, and only `Fusion` with any level above standard while it is on; its hover and the line under the selector say what fusion does.
    #[test]
    fn the_words_say_what_fusion_does() {
        assert_eq!(chip_words("Opus 5.5", "off"), "Opus 5.5");
        assert_eq!(chip_words("Opus 5.5", "standard"), "Fusion");
        assert_eq!(chip_words("Opus 5.5", "high"), "Fusion High");
        assert_eq!(chip_words("Opus 5.5", "max"), "Fusion Max");
        assert_eq!(chip_tip("off"), None);
        assert_eq!(
            chip_tip("high").as_deref(),
            Some(
                "Fusion High: each message gets a plan; the models used are shown on each answer."
            )
        );
        assert_eq!(fusion_note("off"), OFF_NOTE);
        assert_eq!(fusion_note("max"), ON_NOTE);
    }

    /// In an open conversation the selector sends the `fusion` setting at once.
    #[test]
    fn the_selector_sets_fusion_for_the_conversation() {
        let mut state = WorkspaceState::sample();
        state.page = Page::Session(0);
        state.take_outbox();
        assert_eq!(fusion_level(&state), "off");
        let mut state = state.handle(Event::Composer(ComposerEvent::Fusion(2)));
        assert_eq!(sets(&mut state), [(0, "high".to_owned())]);
        assert_eq!(fusion_level(&state), "high");
        let mut state = state.handle(Event::Composer(ComposerEvent::Fusion(0)));
        assert_eq!(sets(&mut state), [(0, "off".to_owned())]);
    }

    /// For new work the selector sends nothing, but the choice is kept and started with.
    #[test]
    fn new_work_remembers_the_choice() {
        let mut state = WorkspaceState::sample();
        state.page = Page::New(0);
        state.take_outbox();
        let mut state = state.handle(Event::Composer(ComposerEvent::Fusion(3)));
        assert!(sets(&mut state).is_empty());
        assert_eq!(fusion_level(&state), "max");
        assert!(
            state
                .settings_changed()
                .contains(&(FUSION.to_owned(), "max".to_owned()))
        );
    }

    /// The progress line names the pattern and each leg with its model, its note and its mark.
    #[test]
    fn the_progress_line_follows_the_legs() {
        assert_eq!(
            progress_words(
                "cascade",
                &[
                    leg("drafter", "claude/claude-sonnet-5-5", "done", None),
                    leg("judge", "codex/gpt-6.2-sol", "done", Some("score 2/5")),
                    leg("repairer", "claude-opus-5-5", "running", None),
                ]
            ),
            "Cascade · Draft claude-sonnet-5-5 ✓ · Judge gpt-6.2-sol 2/5 · Repair claude-opus-5-5 …"
        );
        assert_eq!(
            progress_words(
                "single",
                &[leg("solver", "claude-sonnet-5-5", "running", None)]
            ),
            "Single · claude-sonnet-5-5 …"
        );
        assert_eq!(
            progress_words(
                "single",
                &[leg("solver", "claude-sonnet-5-5", "done", None)]
            ),
            "Single · claude-sonnet-5-5 ✓"
        );
        assert_eq!(
            progress_words(
                "critique",
                &[
                    leg("critic", "gpt-6.2-sol", "failed", None),
                    leg("reviser", "claude-opus-5-5", "skipped", None),
                    leg("repairer", "claude-opus-5-5", "pending", None),
                ]
            ),
            "Critique · Critic gpt-6.2-sol failed · Revise claude-opus-5-5 skipped · Repair claude-opus-5-5"
        );
    }
}
