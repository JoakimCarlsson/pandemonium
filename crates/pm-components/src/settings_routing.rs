//! The top of the models page: the line saying which model answers what, and the groups for the main model and for routing.
//!
//! While the `routine` slot sets a model, a small model rates each prompt, and a prompt rated routine is answered by the routine model instead of the main one.

use crate::parts::wrapping;
use crate::settings_servers::{boxed, wrapped_note};
use crate::settings_slots::{MAIN, SlotRow, slot_controls, slot_row};
use crate::state::WorkspaceState;
use crate::theme;
use crate::theme::Role;
use pm_harness::SlotInfo;
use rustle::{Alignment, Arrangement, Modifier, TextOverflow};

/// The slot whose model answers prompts rated routine.
pub(crate) const ROUTINE: &str = "routine";

/// The slot whose model rates prompts when it sets one.
const FAST: &str = "fast";

/// What the main group says it is for.
const MAIN_NOTE: &str =
    "The model you talk to; it answers every request unless routing sends it to the routine model.";

/// The name a model is shown by in a sentence: `selector` without its provider and its effort.
pub fn short_name(selector: &str) -> &str {
    let bare = crate::settings_slots::split_effort(selector).0;
    bare.rsplit_once('/').map_or(bare, |(_, name)| name)
}

/// The model `slot` sets of its own, as the harness resolved it, when it does not inherit one.
pub(crate) fn own_model(slot: &SlotInfo) -> Option<&str> {
    (!slot.inherited)
        .then_some(slot.resolved.as_deref().or(slot.model.as_deref()))
        .flatten()
}

/// The line at the top of the page, from the slots `slots` as the harness told them: who handles hard and routine requests and who rates them while routing is on, or that the main model does all the work; nothing while the main model is not known.
pub fn summary(slots: &[SlotInfo]) -> Option<String> {
    let named = |name: &str| slots.iter().find(|slot| slot.name == name);
    let main = named(MAIN)?;
    let main = short_name(main.resolved.as_deref().or(main.model.as_deref())?);
    let Some(routine) = named(ROUTINE).and_then(own_model) else {
        return Some(format!("{main} does all the work."));
    };
    let rater = named(FAST).and_then(own_model).unwrap_or(routine);
    Some(format!(
        "{main} handles hard requests; {} handles routine ones, rated by {}.",
        short_name(routine),
        short_name(rater)
    ))
}

/// Emits the title of a group of the page and, under it, what the group is for, `room` logical pixels across.
#[track_caller]
fn group_title(title: &str, note: &str, room: f32) {
    rustle::column_arranged(
        Modifier::new(),
        Arrangement::SpacedBy(theme::sp(1)),
        Alignment::Start,
        || {
            rustle::basic_text(
                Modifier::new(),
                title,
                theme::strong(15, Role::Text),
                TextOverflow::Ellipsis,
            );
            wrapped_note(note, room);
        },
    );
}

/// Emits the line at the top of the page saying which model answers what, `room` logical pixels across, once the main model is known.
#[track_caller]
pub(crate) fn summary_line(state: &WorkspaceState, room: f32) {
    if let Some(said) = summary(&state.settings_page.slots.slots) {
        wrapping(
            Modifier::new().width_in(0.0, room),
            said,
            14,
            1.5,
            Role::Text,
        );
    }
}

/// Emits the main group: the `main` slot at `row`, with its model, effort and backups, `room` logical pixels across.
#[track_caller]
pub(crate) fn main_section(state: &WorkspaceState, row: usize, slot: &SlotRow, room: f32) {
    group_title("Main", MAIN_NOTE, room);
    boxed(|| {
        rustle::column_arranged(
            Modifier::new().padding(theme::sp(3)),
            Arrangement::SpacedBy(theme::sp(2)),
            Alignment::Start,
            || slot_controls(state, row, slot, room - 26.0),
        );
    });
}

/// Emits the routing group: the `routine` slot at `row` as its row, saying what it is for, `room` logical pixels across.
#[track_caller]
pub(crate) fn routing_section(state: &WorkspaceState, row: usize, slot: &SlotRow, room: f32) {
    rustle::basic_text(
        Modifier::new(),
        "Routing",
        theme::strong(15, Role::Text),
        TextOverflow::Ellipsis,
    );
    boxed(|| slot_row(state, row, slot, room));
}

#[cfg(test)]
/// Tests for the line at the top of the page.
mod tests {
    use super::*;

    /// A slot as the harness tells it: set to `model`, or inheriting the main model when there is none.
    fn slot(name: &str, model: Option<&str>) -> SlotInfo {
        SlotInfo {
            name: name.to_owned(),
            model: model.map(str::to_owned),
            backups: Vec::new(),
            resolved: Some(model.unwrap_or("claude/claude-opus-5-5").to_owned()),
            source: pm_harness::SlotSource::User,
            inherited: model.is_none(),
            suggested: None,
            providers: Vec::new(),
        }
    }

    /// Without a routine model the main one does all the work; with one, the line names who rates, the fast model when it is set and else the routine one.
    #[test]
    fn the_summary_says_who_answers() {
        let main = slot("main", Some("claude/claude-opus-5-5:high"));
        assert_eq!(
            summary(&[main.clone(), slot("routine", None)]).as_deref(),
            Some("claude-opus-5-5 does all the work.")
        );
        let routine = slot("routine", Some("claude/claude-sonnet-5-5"));
        assert_eq!(
            summary(&[main.clone(), slot("fast", None), routine.clone()]).as_deref(),
            Some(
                "claude-opus-5-5 handles hard requests; claude-sonnet-5-5 handles routine ones, rated by claude-sonnet-5-5."
            )
        );
        assert_eq!(
            summary(&[main, slot("fast", Some("claude/claude-haiku-5-5")), routine]).as_deref(),
            Some(
                "claude-opus-5-5 handles hard requests; claude-sonnet-5-5 handles routine ones, rated by claude-haiku-5-5."
            )
        );
        assert_eq!(summary(&[]), None);
    }
}
