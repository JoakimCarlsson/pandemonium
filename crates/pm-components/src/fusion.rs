//! Fusion where it shows: its entry at the top of the model menu and the level slider at its bottom, which set a conversation's `fusion` setting, the model chip of the prompt box while fusion is on, and the line at the start of each turn that follows the plan fusion made for it, leg by leg.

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

/// What each of [`LEVELS`] is called.
pub const LEVEL_NAMES: [&str; 4] = ["Off", "Standard", "High", "Max"];

/// What each of [`LEVELS`] does.
pub const LEVEL_DESCRIPTIONS: [&str; 4] = [
    "The conversation's model answers every message alone",
    "One model per message, picked for how hard it is",
    "One model, a cheap draft checked by a judge, or one critic",
    "As High, with up to three critics, from another model family where there is one",
];

/// What the Fusion entry of the model menu is called.
pub const ENTRY_NAME: &str = "Fusion";

/// What the model menu says under its Fusion entry.
pub const ENTRY_DESCRIPTION: &str = "Picks the models for each message";

/// The name of `level`, a value of the `fusion` setting; the value itself when it is not one of [`LEVELS`].
pub fn level_name(level: &str) -> &str {
    LEVELS
        .iter()
        .position(|known| *known == level)
        .map_or(level, |place| LEVEL_NAMES[place])
}

/// What `level`, a value of the `fusion` setting, does; nothing when it is not one of [`LEVELS`].
pub fn level_description(level: &str) -> Option<&'static str> {
    LEVELS
        .iter()
        .position(|known| *known == level)
        .map(|place| LEVEL_DESCRIPTIONS[place])
}

/// The level fusion stands at for the conversation the prompt is for: its `fusion` setting, or `off` while it has none.
pub(crate) fn fusion_level(state: &WorkspaceState) -> String {
    state
        .settings_now()
        .iter()
        .find(|setting| setting.id == FUSION)
        .map_or_else(|| LEVELS[0].to_owned(), |setting| setting.current.clone())
}

/// Whether the model menu offers Fusion: while the conversation's agent offers the `fusion` setting, and always for new work, which starts with it.
pub(crate) fn fusion_offered(state: &WorkspaceState) -> bool {
    state.open_index().is_none()
        || state
            .settings_now()
            .iter()
            .any(|setting| setting.id == FUSION)
}

/// Whether the model menu shows the effort row: only while fusion is off, since fusion sets the effort of each step itself.
pub(crate) fn shows_effort(state: &WorkspaceState) -> bool {
    fusion_level(state) == LEVELS[0]
}

/// What the model chip says: `main`, the model picked, while `level` is off; `Fusion` at the standard level and `Fusion` with the level's name above it.
pub fn chip_words(main: &str, level: &str) -> String {
    match level {
        "off" => main.to_owned(),
        "standard" => "Fusion".to_owned(),
        other => format!("Fusion {}", level_name(other)),
    }
}

/// What hovering the model chip says while fusion is on at `level`: the level's name and what it does; nothing while it is off.
pub fn chip_tip(level: &str) -> Option<String> {
    (level != "off").then(|| match level_description(level) {
        Some(does) => format!(
            "Fusion {}. {does}. The models used are shown on each answer.",
            level_name(level)
        ),
        None => format!(
            "Fusion {}: each message gets a plan; the models used are shown on each answer.",
            level_name(level)
        ),
    })
}

/// A line of the model menu, in the order the menu shows them.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MenuEntry {
    /// Turns fusion on at the level it was last set to.
    Fusion,
    /// The model at this place among the model setting's values.
    Model(usize),
}

/// Whether the Fusion entry holds every word of `typed`, in any case.
fn entry_matches(typed: &str) -> bool {
    let said = format!("{ENTRY_NAME} {ENTRY_DESCRIPTION}").to_lowercase();
    typed
        .to_lowercase()
        .split_whitespace()
        .all(|word| said.contains(word))
}

/// The lines of the model menu for the models at the places `shown`, those the box leaves: the Fusion entry first while the menu offers it and the box leaves it, then the models.
pub(crate) fn model_entries(state: &WorkspaceState, shown: &[usize]) -> Vec<MenuEntry> {
    let typed = if state.menu_filters() {
        state.menu_filter.text().to_owned()
    } else {
        String::new()
    };
    let fusion = fusion_offered(state) && entry_matches(&typed);
    fusion
        .then_some(MenuEntry::Fusion)
        .into_iter()
        .chain(shown.iter().map(|place| MenuEntry::Model(*place)))
        .collect()
}

/// Whether `entry` of the model menu carries the check mark for `setting`, the model setting, while fusion stands at `level`: the Fusion entry while fusion is on, else the model in use.
pub(crate) fn entry_checked(entry: MenuEntry, setting: &Setting, level: &str) -> bool {
    match entry {
        MenuEntry::Fusion => level != LEVELS[0],
        MenuEntry::Model(place) => {
            level == LEVELS[0]
                && setting
                    .picks
                    .get(place)
                    .is_some_and(|pick| pick.value == setting.current)
        }
    }
}

/// Emits the lines of the model menu for `setting`, the model setting, whose models at the places `shown` the box leaves: the Fusion entry and the models, the one in use checked.
#[track_caller]
pub(crate) fn model_rows(state: &WorkspaceState, setting: &Setting, shown: &[usize]) {
    let level = fusion_level(state);
    for entry in model_entries(state, shown) {
        rustle::key(entry, || {
            let on = entry_checked(entry, setting, &level);
            match entry {
                MenuEntry::Fusion => crate::popover::row(
                    ENTRY_NAME,
                    ENTRY_DESCRIPTION,
                    on,
                    Target::Composer(ComposerEvent::FusionEntry),
                ),
                MenuEntry::Model(place) => {
                    if let Some(pick) = setting.picks.get(place) {
                        crate::popover::row(
                            &pick.name,
                            &pick.description,
                            on,
                            Target::Composer(ComposerEvent::MenuPick(place)),
                        );
                    }
                }
            }
        });
    }
}

/// The place among [`LEVELS`] of the stop of the level slider at `stop`: the slider's stops are the levels above off.
pub fn slider_level(stop: usize) -> usize {
    stop + 1
}

/// Emits the line at the bottom of the model menu that sets fusion's level while fusion is on: its name with the level in use, and a track with a stop for Standard, High and Max.
#[track_caller]
pub(crate) fn level_row(state: &WorkspaceState) {
    let level = fusion_level(state);
    let current = LEVELS[1..].iter().position(|known| *known == level);
    crate::composer::labelled(
        "Fusion level",
        level_name(&level),
        || {
            crate::Stepper::new(
                LEVELS.len() - 1,
                Target::Composer(ComposerEvent::Fusion(slider_level(0))),
            )
            .current(current)
            .build()
        },
        true,
    );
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
            .zip(LEVEL_DESCRIPTIONS)
            .map(|((value, name), description)| Pick {
                value: (*value).to_owned(),
                name: name.to_owned(),
                description: description.to_owned(),
            })
            .collect(),
    }
}

impl WorkspaceState {
    /// Sets fusion to the level at `index` of [`LEVELS`] for the conversation the prompt is for: at once for an open session, and for new work when it starts, remembered for the agent's next conversations as other choices are. A level above off is also kept as the one picking Fusion turns it on at.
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
        if index > 0 {
            self.fusion_last = Some((*value).to_owned());
        }
        self.change(FUSION, value);
    }

    /// Turns fusion on from the Fusion entry of the model menu, at the level it stands at or was last set to, standard when it never was, and closes the menu.
    pub(crate) fn pick_fusion_entry(&mut self) {
        let level = fusion_level(self);
        let wanted = if level == LEVELS[0] {
            self.fusion_last
                .clone()
                .unwrap_or_else(|| LEVELS[1].to_owned())
        } else {
            level
        };
        let index = LEVELS
            .iter()
            .position(|known| *known == wanted)
            .unwrap_or(1);
        self.pick_fusion(index);
        self.picker = None;
    }

    /// Turns fusion off for the conversation the prompt is for when it is on, as picking a model does, keeping its level as the one picking Fusion turns it on at.
    pub(crate) fn fusion_off(&mut self) {
        let level = fusion_level(self);
        if level != LEVELS[0] {
            self.fusion_last = Some(level);
            self.change(FUSION, LEVELS[0]);
        }
    }

    /// The first line of the open model menu, among the models at the places `shown`, as Enter in its box picks it.
    pub(crate) fn first_model_entry(&self, shown: &[usize]) -> Option<MenuEntry> {
        model_entries(self, shown).into_iter().next()
    }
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

/// The words of `leg` before its mark: its role and its model without the provider, the effort it thinks at in brackets when it has one, then its note when it has one.
fn leg_text(leg: &FusionLeg) -> String {
    let model = short_name(&leg.model);
    let mut words = match role_name(&leg.role) {
        Some(role) => format!("{role} {model}"),
        None => model.to_owned(),
    };
    if let Some(effort) = leg.effort.as_deref().filter(|effort| !effort.is_empty()) {
        words.push_str(&format!(" ({effort})"));
    }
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

/// The pieces that end the progress line: `rule` and the id of the rule the plan came from, when the harness told it, then `kept` when the plan is the previous prompt's.
pub fn plan_tail(rule: Option<&str>, sticky: bool) -> Vec<String> {
    rule.filter(|rule| !rule.is_empty())
        .map(|rule| format!("rule {rule}"))
        .into_iter()
        .chain(sticky.then(|| "kept".to_owned()))
        .collect()
}

/// The progress line of a plan of `pattern` with `legs` as text: the pattern's name, then each leg, then the rule it came from and whether it was kept, separated by dots.
pub fn progress_words(
    pattern: &str,
    legs: &[FusionLeg],
    rule: Option<&str>,
    sticky: bool,
) -> String {
    std::iter::once(pattern_name(pattern))
        .chain(legs.iter().map(leg_words))
        .chain(plan_tail(rule, sticky))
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

/// Emits the progress line at the start of a turn that fusion planned as `pattern` with `legs`: a mark, the pattern's name, then each leg as it stands, then, subtly, `rule`, the rule the plan came from, and `kept` when `sticky`, wrapping when the line is too long.
#[track_caller]
pub fn fusion_progress(pattern: &str, legs: &[FusionLeg], rule: Option<&str>, sticky: bool) {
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
            for (place, piece) in plan_tail(rule, sticky).into_iter().enumerate() {
                rustle::key(("tail", place), || {
                    separator();
                    rustle::basic_text(
                        Modifier::new(),
                        piece,
                        theme::line(12, Role::Subtle),
                        TextOverflow::Clip,
                    );
                });
            }
        },
    );
}

#[cfg(test)]
/// Tests for what the chip, the model menu and the progress line say, and what the menu sends.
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
            effort: None,
        }
    }

    /// Every setting sent since the last look, by session, setting and value.
    fn sent(state: &mut WorkspaceState) -> Vec<(usize, String, String)> {
        state
            .take_outbox()
            .into_iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::Set {
                    session,
                    setting,
                    value,
                } => Some((session, setting, value)),
                _ => None,
            })
            .collect()
    }

    /// The `fusion` settings sent since the last look, by session and value.
    fn sets(state: &mut WorkspaceState) -> Vec<(usize, String)> {
        sent(state)
            .into_iter()
            .filter(|(_, setting, _)| setting == FUSION)
            .map(|(session, _, value)| (session, value))
            .collect()
    }

    /// The model setting of the conversation the prompt is for, with its place among the settings.
    fn model(state: &WorkspaceState) -> (usize, Setting) {
        state
            .settings_now()
            .iter()
            .enumerate()
            .find(|(_, setting)| setting.category == "model")
            .map(|(place, setting)| (place, setting.clone()))
            .expect("a model setting")
    }

    /// `state` with its model menu open.
    fn opened(state: WorkspaceState) -> WorkspaceState {
        let (place, _) = model(&state);
        let chip = WorkspaceState::chips(state.settings_now())
            .iter()
            .position(|held| *held == place)
            .expect("a model chip");
        state.handle(Event::pressing(Target::Composer(
            ComposerEvent::SettingChip(chip),
        )))
    }

    /// The model setting of the tests: three models, the second in use.
    fn models() -> Setting {
        Setting {
            id: "model".to_owned(),
            category: "model".to_owned(),
            name: "Model".to_owned(),
            current: "opus".to_owned(),
            picks: ["sonnet", "opus", "haiku"]
                .into_iter()
                .map(|value| Pick {
                    value: value.to_owned(),
                    name: value.to_owned(),
                    description: String::new(),
                })
                .collect(),
        }
    }

    /// The sample's first conversation, open, with its agent offering the models of [`models`] and `fusion` at `level` when there is one, and nothing sent yet.
    fn offering(level: Option<&str>) -> WorkspaceState {
        let mut state = WorkspaceState::sample();
        state.page = Page::Session(0);
        if let Some(session) = state.sessions.get_mut(0) {
            session.settings = std::iter::once(models())
                .chain(level.map(fusion_setting))
                .collect();
        }
        state.take_outbox();
        state
    }

    /// The sample's first conversation, open, with its agent offering `fusion` at `level`, and nothing sent yet.
    fn conversation(level: &str) -> WorkspaceState {
        offering(Some(level))
    }

    /// The model menu's lines, by what they say, with the checked one marked.
    fn lines(state: &WorkspaceState) -> Vec<String> {
        let (_, setting) = model(state);
        let level = fusion_level(state);
        let shown: Vec<usize> = (0..setting.picks.len()).collect();
        model_entries(state, &shown)
            .into_iter()
            .map(|entry| {
                let words = match entry {
                    MenuEntry::Fusion => ENTRY_NAME.to_owned(),
                    MenuEntry::Model(place) => setting.picks[place].value.clone(),
                };
                if entry_checked(entry, &setting, &level) {
                    format!("{words} ✓")
                } else {
                    words
                }
            })
            .collect()
    }

    /// The chip names the model while fusion is off, and only `Fusion` with any level above standard while it is on; its hover says what fusion does.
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
                "Fusion High. One model, a cheap draft checked by a judge, or one critic. The models used are shown on each answer."
            )
        );
    }

    /// The model menu lists the Fusion entry first, then the models, and checks the model in use and shows the effort row while fusion is off.
    #[test]
    fn the_menu_lists_fusion_first() {
        let state = opened(conversation("off"));
        assert_eq!(lines(&state), ["Fusion", "sonnet", "opus ✓", "haiku"]);
        assert!(shows_effort(&state));
    }

    /// While fusion is on the Fusion entry alone is checked, and the bottom row is the level slider instead of the effort.
    #[test]
    fn fusion_is_checked_while_it_is_on() {
        let state = opened(conversation("high"));
        assert_eq!(lines(&state), ["Fusion ✓", "sonnet", "opus", "haiku"]);
        assert!(!shows_effort(&state));
    }

    /// A conversation whose agent does not offer fusion lists its models alone.
    #[test]
    fn no_fusion_without_the_setting() {
        let state = opened(offering(None));
        assert_eq!(lines(&state), ["sonnet", "opus ✓", "haiku"]);
    }

    /// Picking Fusion turns it on at Standard the first time, closes the menu and checks the entry.
    #[test]
    fn picking_fusion_turns_it_on_at_standard() {
        let mut state = opened(conversation("off")).handle(Event::pressing(Target::Composer(
            ComposerEvent::FusionEntry,
        )));
        assert_eq!(sets(&mut state), [(0, "standard".to_owned())]);
        assert_eq!(state.picker, None);
        let state = opened(state);
        assert_eq!(lines(&state)[0], "Fusion ✓");
    }

    /// The level slider's stops are Standard, High and Max, each sending its level at once and keeping the menu open.
    #[test]
    fn the_slider_sets_the_level() {
        let mut state = opened(conversation("standard"));
        for (stop, level) in ["standard", "high", "max"].into_iter().enumerate() {
            state = state.handle(Event::pressing(Target::Composer(ComposerEvent::Fusion(
                slider_level(stop),
            ))));
            assert_eq!(sets(&mut state), [(0, level.to_owned())]);
            assert_eq!(fusion_level(&state), level);
        }
        assert!(state.picker.is_some());
    }

    /// Picking a model while fusion is on turns fusion off and sets the model, which is then the one checked; picking Fusion again comes back at the level it had.
    #[test]
    fn picking_a_model_turns_fusion_off() {
        let mut state = opened(conversation("max")).handle(Event::pressing(Target::Composer(
            ComposerEvent::MenuPick(2),
        )));
        assert_eq!(
            sent(&mut state),
            [
                (0, FUSION.to_owned(), "off".to_owned()),
                (0, "model".to_owned(), "haiku".to_owned())
            ]
        );
        let state = opened(state);
        assert_eq!(lines(&state), ["Fusion", "sonnet", "opus", "haiku ✓"]);
        let mut state = state.handle(Event::pressing(Target::Composer(
            ComposerEvent::FusionEntry,
        )));
        assert_eq!(sets(&mut state), [(0, "max".to_owned())]);
    }

    /// For new work a Fusion entry sends nothing, but the choice is kept and started with.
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

    /// The progress line names the pattern and each leg with its model, its effort, its note and its mark, then the rule the plan came from and whether it was kept.
    #[test]
    fn the_progress_line_follows_the_legs() {
        let judge = FusionLeg {
            effort: Some("high".to_owned()),
            ..leg("judge", "codex/gpt-6.2-sol", "done", Some("score 2/5"))
        };
        assert_eq!(
            progress_words(
                "cascade",
                &[
                    leg("drafter", "claude/claude-sonnet-5-5", "done", None),
                    judge,
                    leg("repairer", "claude-opus-5-5", "running", None),
                ],
                Some("high.codegen-cascade"),
                false,
            ),
            "Cascade · Draft claude-sonnet-5-5 ✓ · Judge gpt-6.2-sol (high) 2/5 · Repair claude-opus-5-5 … · rule high.codegen-cascade"
        );
        assert_eq!(
            progress_words(
                "single",
                &[leg("solver", "claude-sonnet-5-5", "running", None)],
                None,
                false,
            ),
            "Single · claude-sonnet-5-5 …"
        );
        assert_eq!(
            progress_words(
                "single",
                &[leg("solver", "claude-sonnet-5-5", "done", None)],
                Some("standard.mid"),
                true,
            ),
            "Single · claude-sonnet-5-5 ✓ · rule standard.mid · kept"
        );
        assert_eq!(
            progress_words(
                "critique",
                &[
                    leg("critic", "gpt-6.2-sol", "failed", None),
                    leg("reviser", "claude-opus-5-5", "skipped", None),
                    leg("repairer", "claude-opus-5-5", "pending", None),
                ],
                None,
                true,
            ),
            "Critique · Critic gpt-6.2-sol failed · Revise claude-opus-5-5 skipped · Repair claude-opus-5-5 · kept"
        );
    }
}
