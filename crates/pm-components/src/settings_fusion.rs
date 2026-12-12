//! The top of the models page: the line saying which model answers what, the group for the main model, and the group of the slots fusion gives roles to.
//!
//! With the conversation's `fusion` setting on, the `fast` slot's model plans each message, the `routine` slot's model writes cheap drafts, and the `review` slot's model judges and critiques them.

use crate::parts::wrapping;
use crate::settings_servers::{boxed, wrapped_note};
use crate::settings_slots::{MAIN, SlotRow, slot_controls, slot_row};
use crate::state::WorkspaceState;
use crate::theme;
use crate::theme::Role;
use pm_harness::SlotInfo;
use rustle::{Alignment, Arrangement, Modifier, TextOverflow};

/// The slot whose model writes the cheap drafts fusion has checked.
pub(crate) const ROUTINE: &str = "routine";

/// The slot whose model judges and critiques drafts under fusion.
pub(crate) const REVIEW: &str = "review";

/// The slot whose model plans each message under fusion.
pub(crate) const FAST: &str = "fast";

/// The slots fusion gives roles to, in the order the page shows them.
pub(crate) const FUSION_SLOTS: [&str; 3] = [ROUTINE, REVIEW, FAST];

/// What the main group says it is for.
const MAIN_NOTE: &str = "The model you talk to; it answers every message, and with Fusion on it takes the hardest work and repairs drafts that fall short.";

/// What the group of fusion roles says it is for.
const ROLES_NOTE: &str = "With Fusion on, each message is planned first: a cheap model drafts, a judge or critics check the draft, and the main model repairs it when needed. A slot left unset uses the main model.";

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

/// The role the slot named `name` plays under fusion, as the page titles its row, and what that role does; nothing for a slot fusion does not use.
pub fn fusion_role(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        ROUTINE => Some((
            "Drafts (cheap model)",
            "Writes a first answer cheaply; a judge decides whether it stands.",
        )),
        REVIEW => Some((
            "Judge & critics",
            "Scores drafts and reports blocking issues; best a model of another provider.",
        )),
        FAST => Some((
            "Planner",
            "Rates each message to pick a plan; also writes summaries and titles.",
        )),
        _ => None,
    }
}

/// The line at the top of the page, from the slots `slots` as the harness told them: the main model, and the models fusion drafts, judges and plans with, each the main one when its slot sets none; nothing while the main model is not known.
pub fn summary(slots: &[SlotInfo]) -> Option<String> {
    let named = |name: &str| slots.iter().find(|slot| slot.name == name);
    let main = named(MAIN)?;
    let main = short_name(main.resolved.as_deref().or(main.model.as_deref())?);
    let role = |name: &str| {
        named(name)
            .and_then(own_model)
            .map_or(main, short_name)
            .to_owned()
    };
    Some(format!(
        "{main} answers your messages. With Fusion on, {} drafts, {} judges and critiques, and {} plans each message.",
        role(ROUTINE),
        role(REVIEW),
        role(FAST)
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

/// Emits the group of fusion roles: each of `rows`, the slots fusion uses with their places, as its row titled by its role, `room` logical pixels across; nothing when there are none.
#[track_caller]
pub(crate) fn fusion_section(state: &WorkspaceState, rows: &[&(usize, SlotRow)], room: f32) {
    if rows.is_empty() {
        return;
    }
    group_title("Fusion roles", ROLES_NOTE, room);
    boxed(|| {
        for (row, slot) in rows {
            rustle::key(*row, || slot_row(state, *row, slot, room));
        }
    });
}

#[cfg(test)]
/// Tests for the line at the top of the page and the roles' names.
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

    /// The line names the main model and the model of each role, the main one for a role whose slot sets none.
    #[test]
    fn the_summary_names_the_roles() {
        let main = slot("main", Some("claude/claude-opus-5-5:high"));
        assert_eq!(
            summary(&[
                main,
                slot("routine", Some("claude/claude-sonnet-5-5")),
                slot("review", Some("codex/gpt-6.2-sol")),
                slot("fast", None),
            ])
            .as_deref(),
            Some(
                "claude-opus-5-5 answers your messages. With Fusion on, claude-sonnet-5-5 drafts, gpt-6.2-sol judges and critiques, and claude-opus-5-5 plans each message."
            )
        );
        assert_eq!(summary(&[]), None);
    }

    /// The slots fusion uses are titled by their roles, and no other slot is.
    #[test]
    fn the_roles_are_named() {
        assert_eq!(
            fusion_role("routine").map(|role| role.0),
            Some("Drafts (cheap model)")
        );
        assert_eq!(
            fusion_role("review").map(|role| role.0),
            Some("Judge & critics")
        );
        assert_eq!(fusion_role("fast").map(|role| role.0), Some("Planner"));
        assert_eq!(fusion_role("plan"), None);
    }
}
