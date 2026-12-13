//! The top of the models page: the line saying which model answers what, the group for the main model, and the group of the slots that pin fusion's roles.
//!
//! With the conversation's `fusion` setting on, the `fast` slot's model plans each message and staffs it from the provider's pool of models; the conversation's model takes the hardest work and repairs drafts. Setting the `routine` slot pins the drafter, and setting the `review` slot pins the judge and the first critic; left unset, or set to the model recommended for them, they pin nothing.

use crate::parts::wrapping;
use crate::settings_servers::{boxed, wrapped_note};
use crate::settings_slots::{MAIN, SlotRow, slot_row};
use crate::state::WorkspaceState;
use crate::theme;
use crate::theme::Role;
use pm_harness::{SlotInfo, SlotSource};
use rustle::{Alignment, Arrangement, Modifier, TextOverflow};

/// The slot that, when set, pins the model fusion drafts with.
pub(crate) const ROUTINE: &str = "routine";

/// The slot that, when set, pins the model fusion judges and first critiques with.
pub(crate) const REVIEW: &str = "review";

/// The slot whose model plans each message under fusion.
pub(crate) const FAST: &str = "fast";

/// The slots fusion gives roles to, in the order the page shows them.
pub(crate) const FUSION_SLOTS: [&str; 3] = [ROUTINE, REVIEW, FAST];

/// What the picker of a role fusion staffs from the pool says while its slot pins nothing.
pub(crate) const FROM_POOL: &str = "Chosen per message from the pool";

/// What the group of fusion roles says it is for.
const ROLES_NOTE: &str = "With Fusion on, the planner rates each message and staffs it from the provider's models: Standard gives it to one model, High adds a cheap draft checked by a judge or one critic, and Max up to three critics. The conversation's model takes the hardest work and repairs drafts. Set Drafts or Judge & critics to pin that role to one model.";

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

/// The role the slot named `name` plays under fusion, as the page titles its row, and what that role does while the slot pins nothing; nothing for a slot fusion does not use.
pub fn fusion_role(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        ROUTINE => Some((
            "Drafts (cheap model)",
            "Writes a first answer cheaply for a judge to check. Fusion picks the drafter for each message from the provider's models; set a model to pin it.",
        )),
        REVIEW => Some((
            "Judge & critics",
            "Scores drafts and reports blocking issues. Fusion picks the judge and critics for each message from the provider's models; set a model to pin the judge and first critic. Also reviews plans and finished goals.",
        )),
        FAST => Some((
            "Planner",
            "Rates each message to pick a plan; also writes summaries and titles.",
        )),
        _ => None,
    }
}

/// What the row of the slot named `name` says while its own model pins its fusion role; nothing for a slot whose role is not pinned this way.
pub fn pinned_note(name: &str) -> Option<&'static str> {
    match name {
        ROUTINE => Some("Pins Fusion's drafter: every draft is written by this model."),
        REVIEW => Some(
            "Pins Fusion's judge and first critic to this model; other critics still come from the provider's models. Also reviews plans and finished goals.",
        ),
        _ => None,
    }
}

/// Whether the slot named `name` is one whose fusion role is staffed from the pool unless the slot pins it.
pub(crate) fn staffed_from_pool(name: &str) -> bool {
    name == ROUTINE || name == REVIEW
}

/// The model `row` pins its fusion role to: its own model when it has one other than the one recommended for it; nothing when it pins nothing.
pub(crate) fn pinned_model(row: &SlotRow) -> Option<&str> {
    let bare = |model: &str| crate::settings_slots::split_effort(model).0.to_owned();
    row.model.as_deref().filter(|own| {
        row.recommended
            .as_deref()
            .is_none_or(|recommended| bare(own) != bare(recommended))
    })
}

/// The line at the top of the page, from `rows`, the slots as the page shows them for the provider viewed, `slots`, as the harness told them, and `provider`, the name of the provider viewed, nothing for all of them: the main model, the planner and the models the drafts and the judge are pinned to; nothing while the main model is not known.
pub fn summary(slots: &[SlotInfo], rows: &[SlotRow], provider: Option<&str>) -> Option<String> {
    let row = |name: &str| rows.iter().find(|row| row.name == name);
    let told = slots.iter().find(|slot| slot.name == MAIN);
    let main = row(MAIN)
        .and_then(|main| main.resolved.as_deref().or(main.model.as_deref()))
        .or_else(|| told.and_then(|main| main.resolved.as_deref().or(main.model.as_deref())))?;
    let main = short_name(main);
    let planner = row(FAST).and_then(own_model).map_or(main, short_name);
    let pool = provider.map_or_else(
        || "each provider's models".to_owned(),
        |provider| format!("{provider}'s models"),
    );
    let mut said = format!(
        "{main} answers your messages. With Fusion on, {planner} plans each message and staffs it from {pool}: Standard uses one model per message, High and Max add drafts, a judge and critics, and {main} takes the hardest work and repairs drafts."
    );
    if let Some(drafter) = row(ROUTINE).and_then(pinned_model) {
        said.push_str(&format!(" Drafts are pinned to {}.", short_name(drafter)));
    }
    if let Some(judge) = row(REVIEW).and_then(pinned_model) {
        said.push_str(&format!(
            " The judge and first critic are pinned to {}.",
            short_name(judge)
        ));
    }
    Some(said)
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
    let provider = state
        .slot_provider()
        .map(|provider| state.provider_name(&provider));
    if let Some(said) = summary(
        &state.settings_page.slots.slots,
        &state.slot_rows(),
        provider.as_deref(),
    ) {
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

    /// The line names the main model and the planner, the main one when the planner falls to main, and the models the drafts and the judge are pinned to.
    #[test]
    fn the_summary_names_the_roles() {
        let mut judge = row("review", "codex/gpt-6.2-sol", SlotSource::Project, true);
        judge.recommended = Some("claude/claude-opus-5-5".to_owned());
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
                    judge,
                    row("fast", "claude/claude-opus-5-5", SlotSource::Main, false),
                ],
                Some("Claude"),
            )
            .as_deref(),
            Some(
                "claude-opus-5-5 answers your messages. With Fusion on, claude-opus-5-5 plans each message and staffs it from Claude's models: Standard uses one model per message, High and Max add drafts, a judge and critics, and claude-opus-5-5 takes the hardest work and repairs drafts. Drafts are pinned to claude-sonnet-5-5. The judge and first critic are pinned to gpt-6.2-sol."
            )
        );
        assert_eq!(summary(&[], &[], None), None);
    }

    /// With no conversation open the line takes the main model from the any-provider slot when the provider's row does not say it, and roles left to their recommended models pin nothing.
    #[test]
    fn the_summary_leaves_recommended_roles_to_the_pool() {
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
        let mut drafts = row(
            "routine",
            "claude/claude-sonnet-5-5",
            SlotSource::User,
            true,
        );
        drafts.recommended = Some("claude/claude-sonnet-5-5".to_owned());
        assert_eq!(
            summary(
                &[main],
                &[
                    unsaid,
                    drafts,
                    row(
                        "review",
                        "claude/claude-opus-5-5",
                        SlotSource::Recommended,
                        false
                    ),
                    row("fast", "claude/claude-haiku-5-5", SlotSource::User, true),
                ],
                Some("Claude"),
            )
            .as_deref(),
            Some(
                "claude-fable-5-2 answers your messages. With Fusion on, claude-haiku-5-5 plans each message and staffs it from Claude's models: Standard uses one model per message, High and Max add drafts, a judge and critics, and claude-fable-5-2 takes the hardest work and repairs drafts."
            )
        );
    }

    /// The slots fusion uses are titled by their roles, and no other slot is; only the drafts and the judge are staffed from the pool and can be pinned.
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
        assert!(staffed_from_pool("routine") && staffed_from_pool("review"));
        assert!(!staffed_from_pool("fast"));
        assert!(pinned_note("fast").is_none());
    }
}
