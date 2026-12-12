//! The top of the models page: the line saying which model answers what, the group for the main model, and the group of the slots fusion gives roles to.
//!
//! With the conversation's `fusion` setting on, the `fast` slot's model plans each message, the `routine` slot's model writes cheap drafts, and the `review` slot's model judges and critiques them.

use crate::parts::wrapping;
use crate::settings_servers::{boxed, wrapped_note};
use crate::settings_slots::{MAIN, SlotRow, slot_row};
use crate::state::WorkspaceState;
use crate::theme;
use crate::theme::Role;
use pm_harness::{SlotInfo, SlotSource};
use rustle::{Alignment, Arrangement, Modifier, TextOverflow};

/// The slot whose model writes the cheap drafts fusion has checked.
pub(crate) const ROUTINE: &str = "routine";

/// The slot whose model judges and critiques drafts under fusion.
pub(crate) const REVIEW: &str = "review";

/// The slot whose model plans each message under fusion.
pub(crate) const FAST: &str = "fast";

/// The slots fusion gives roles to, in the order the page shows them.
pub(crate) const FUSION_SLOTS: [&str; 3] = [ROUTINE, REVIEW, FAST];

/// What the group of fusion roles says it is for.
const ROLES_NOTE: &str = "With Fusion on, each message is planned first: a cheap model drafts, a judge or critics check the draft, and the main model repairs it when needed. A role you leave unset uses the recommended model.";

/// The name a model is shown by in a sentence: `selector` without its provider and its effort.
pub fn short_name(selector: &str) -> &str {
    let bare = crate::settings_slots::split_effort(selector).0;
    bare.rsplit_once('/').map_or(bare, |(_, name)| name)
}

/// The model in use for the slot of `row` when it is its own, set or recommended, rather than main's; nothing when it falls to main or the harness did not say.
pub(crate) fn own_model(row: &SlotRow) -> Option<&str> {
    row.source
        .filter(|source| *source != SlotSource::Main)
        .and(row.resolved.as_deref().or(row.model.as_deref()))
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
            "Scores drafts and reports blocking issues.",
        )),
        FAST => Some((
            "Planner",
            "Rates each message to pick a plan; also writes summaries and titles.",
        )),
        _ => None,
    }
}

/// The line at the top of the page, from `rows`, the slots as the page shows them for the provider viewed, and `slots`, as the harness told them: the main model, and the models fusion drafts, judges and plans with, each the main one when its slot falls to main; nothing while the main model is not known.
pub fn summary(slots: &[SlotInfo], rows: &[SlotRow]) -> Option<String> {
    let row = |name: &str| rows.iter().find(|row| row.name == name);
    let told = slots.iter().find(|slot| slot.name == MAIN);
    let main = row(MAIN)
        .and_then(|main| main.resolved.as_deref().or(main.model.as_deref()))
        .or_else(|| told.and_then(|main| main.resolved.as_deref().or(main.model.as_deref())))?;
    let main = short_name(main);
    let role = |name: &str| {
        row(name)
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
    if let Some(said) = summary(&state.settings_page.slots.slots, &state.slot_rows()) {
        wrapping(
            Modifier::new().width_in(0.0, room),
            said,
            14,
            1.5,
            Role::Text,
        );
    }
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

    /// A row as the page shows it: `model` in use from `source`, set of its own when `own`.
    fn row(name: &str, model: &str, source: SlotSource, own: bool) -> SlotRow {
        SlotRow {
            name: name.to_owned(),
            model: own.then(|| model.to_owned()),
            source: Some(source),
            resolved: Some(model.to_owned()),
            ..SlotRow::default()
        }
    }

    /// The line names the main model and the model of each role, the main one for a role that falls to main.
    #[test]
    fn the_summary_names_the_roles() {
        assert_eq!(
            summary(
                &[],
                &[
                    row(
                        "main",
                        "claude/claude-opus-5-5:high",
                        SlotSource::User,
                        true
                    ),
                    row(
                        "routine",
                        "claude/claude-sonnet-5-5",
                        SlotSource::User,
                        true
                    ),
                    row("review", "codex/gpt-6.2-sol", SlotSource::Project, true),
                    row("fast", "claude/claude-opus-5-5", SlotSource::Main, false),
                ]
            )
            .as_deref(),
            Some(
                "claude-opus-5-5 answers your messages. With Fusion on, claude-sonnet-5-5 drafts, gpt-6.2-sol judges and critiques, and claude-opus-5-5 plans each message."
            )
        );
        assert_eq!(summary(&[], &[]), None);
    }

    /// With no conversation open the line names the models recommended for the provider viewed, which are in use, and takes the main model from the any-provider slot when the provider's row does not say it.
    #[test]
    fn the_summary_names_recommended_models() {
        let main = SlotInfo {
            name: "main".to_owned(),
            model: Some("claude/claude-fable-5-2".to_owned()),
            backups: Vec::new(),
            resolved: None,
            source: SlotSource::User,
            inherited: false,
            recommended: None,
            providers: Vec::new(),
        };
        let unsaid = SlotRow {
            name: "main".to_owned(),
            ..SlotRow::default()
        };
        assert_eq!(
            summary(
                &[main],
                &[
                    unsaid,
                    row(
                        "routine",
                        "claude/claude-sonnet-5-5",
                        SlotSource::Recommended,
                        false
                    ),
                    row(
                        "review",
                        "codex/gpt-6.2-sol",
                        SlotSource::Recommended,
                        false
                    ),
                    row("fast", "claude/claude-haiku-5-5", SlotSource::User, true),
                ]
            )
            .as_deref(),
            Some(
                "claude-fable-5-2 answers your messages. With Fusion on, claude-sonnet-5-5 drafts, gpt-6.2-sol judges and critiques, and claude-haiku-5-5 plans each message."
            )
        );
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
        assert_eq!(fusion_role("vision"), None);
    }
}
