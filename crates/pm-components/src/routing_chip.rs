//! Routing where the model is picked: the model chip of the prompt box, which says when each message is checked first and sent to the main or the routine model, and the toggle at the top of the model menu that turns that on and off for the conversation through its `routing` setting.

use crate::areas::ComposerEvent;
use crate::checkbox::{self, Checkbox};
use crate::settings_routing::{ROUTINE, own_model, short_name};
use crate::state::WorkspaceState;
use crate::target::Target;
use crate::theme;
use crate::theme::Role;
use crate::{Button, button};
use pm_harness::{Pick, Setting, SlotInfo};
use rustle::{Alignment, Arrangement, Modifier};

/// The id and category of the conversation setting that turns routing on and off.
pub const ROUTING: &str = "routing";

/// What the toggle at the top of the model menu is called.
pub const TOGGLE_NAME: &str = "Auto-pick model per message";

/// What the toggle says while it cannot be used, as no routine model is set.
pub const NO_ROUTINE: &str = "Set a routine model in Settings → Models to use this";

/// What the toggle says while it is off.
pub const OFF_NOTE: &str = "Every message goes to the model you pick below.";

/// The slots the conversation the prompt is for sees, with the provider to read them for: the open session's as its agent told them, already resolved for its provider, else those read for new work, for the provider of the agent about to be spoken to.
fn slots_now(state: &WorkspaceState) -> (&[SlotInfo], Option<Option<String>>) {
    match state.open() {
        Some(session) if !session.slots.is_empty() => (&session.slots, None),
        _ => (
            &state.settings_page.slots.slots,
            Some(state.slot_provider_of(state.agent)),
        ),
    }
}

/// The model `slot` sets for `provider`: its own as the harness resolved it when there is no provider to read it for, else that provider's assignment, or the one for every provider.
fn model_for(slot: &SlotInfo, provider: Option<Option<String>>) -> Option<String> {
    match provider {
        None => own_model(slot).map(str::to_owned),
        Some(provider) => provider
            .and_then(|provider| {
                slot.providers
                    .iter()
                    .find(|held| held.provider == provider)
                    .and_then(|held| held.model.clone())
            })
            .or_else(|| slot.model.clone()),
    }
}

/// The model routine requests of the conversation the prompt is for would go to: the routine slot's for its provider, when it sets one.
pub(crate) fn routine_model(state: &WorkspaceState) -> Option<String> {
    let (slots, provider) = slots_now(state);
    let slot = slots.iter().find(|slot| slot.name == ROUTINE)?;
    model_for(slot, provider)
}

/// Whether each message of the conversation the prompt is for is checked first and sent to the main or the routine model: a routine model is set and the conversation's `routing` setting is not off.
pub(crate) fn routing_on(state: &WorkspaceState) -> bool {
    routine_model(state).is_some()
        && state
            .settings_now()
            .iter()
            .find(|setting| setting.id == ROUTING)
            .is_none_or(|setting| setting.current != "off")
}

/// The name `model`, a selector, is shown by: the name the model menu `models` gives it when it lists it, else the model without its provider and effort.
fn shown_name(model: &str, models: &Setting) -> String {
    let bare = short_name(model);
    models
        .picks
        .iter()
        .find(|pick| pick.value == bare || pick.value == model)
        .map_or_else(
            || bare.to_owned(),
            |pick| pick.name.replace(" (recommended)", ""),
        )
}

/// The routine model as the model menu `models` names it, when one is set.
fn routine_name(state: &WorkspaceState, models: &Setting) -> Option<String> {
    routine_model(state).map(|model| shown_name(&model, models))
}

/// What the model chip says: `main`, the model picked, while routing is off, and only `Auto` while it is on, whatever `routine` is.
pub fn chip_words(main: &str, routine: Option<&str>) -> String {
    match routine {
        Some(_) => "Auto".to_owned(),
        None => main.to_owned(),
    }
}

/// What hovering the model chip says while routing is on: where hard messages go, `main`, and routine ones, `routine`; nothing while it is off.
pub fn chip_tip(main: &str, routine: Option<&str>) -> Option<String> {
    routine.map(|routine| {
        format!("Auto: each message is checked first — hard → {main}, routine → {routine}")
    })
}

/// The routine model the model chip names beside `main`, from `models`, the setting the chip shows, while routing is on.
pub(crate) fn chip_routine(state: &WorkspaceState, models: &Setting) -> Option<String> {
    routing_on(state)
        .then(|| routine_name(state, models))
        .flatten()
}

/// What the line under the toggle says: while on, where hard and routine messages go, `main` and `routine`; while off, that every message goes to the model picked.
pub fn toggle_note(main: &str, routine: Option<&str>) -> String {
    match routine {
        Some(routine) => {
            format!("Each message is checked first: hard → {main}, routine → {routine}.")
        }
        None => OFF_NOTE.to_owned(),
    }
}

/// What the model menu is titled: the list is the model for hard requests while routing is on.
pub fn menu_title(on: bool) -> &'static str {
    if on {
        "Model for hard requests"
    } else {
        "Select a model"
    }
}

/// The `routing` setting as an agent offers it, standing at `current`, for a conversation whose agent has not told it yet.
fn routing_setting(current: &str) -> Setting {
    let pick = |value: &str, name: &str| Pick {
        value: value.to_owned(),
        name: name.to_owned(),
        description: String::new(),
    };
    Setting {
        id: ROUTING.to_owned(),
        category: ROUTING.to_owned(),
        name: TOGGLE_NAME.to_owned(),
        current: current.to_owned(),
        picks: vec![pick("on", "On"), pick("off", "Off")],
    }
}

impl WorkspaceState {
    /// Turns routing on or off for the conversation the prompt is for, when a routine model is set: at once for an open session, and for new work when it starts, remembered for the agent's next conversations as other choices are.
    pub(crate) fn toggle_routing(&mut self) {
        if routine_model(self).is_none() {
            return;
        }
        let value = if routing_on(self) { "off" } else { "on" };
        let held = match self.open_index() {
            Some(session) => self
                .sessions
                .get_mut(session)
                .map(|session| &mut session.settings),
            None => self.agent_settings.get_mut(self.agent),
        };
        if let Some(held) = held
            && !held.iter().any(|setting| setting.id == ROUTING)
        {
            held.push(routing_setting("on"));
        }
        self.change(ROUTING, value);
    }
}

/// Emits the toggle at the top of the model menu `models`, with the line under it saying where messages go; turned off, with the button that opens the models page, while no routine model is set.
#[track_caller]
pub(crate) fn routing_row(state: &WorkspaceState, models: &Setting) {
    let routine = routine_name(state, models);
    let on = routing_on(state);
    let main = models
        .current_name()
        .unwrap_or(&models.current)
        .replace(" (recommended)", "");
    rustle::column_arranged(
        Modifier::new()
            .fill_max_width()
            .padding_xy(theme::sp(2.5), theme::sp(1.5)),
        Arrangement::SpacedBy(theme::sp(1)),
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
                        || crate::parts::line(TOGGLE_NAME, 13, 1.4, Role::Text),
                    );
                    let dimmed = if routine.is_some() { 1.0 } else { 0.4 };
                    rustle::column_arranged(
                        Modifier::new().alpha(dimmed),
                        Arrangement::Start,
                        Alignment::Start,
                        || {
                            Checkbox::new(on, Target::Composer(ComposerEvent::RoutingToggle))
                                .variant(checkbox::Variant::Switch)
                                .build();
                        },
                    );
                },
            );
            match &routine {
                Some(routine) => crate::parts::wrapping(
                    Modifier::new().fill_max_width(),
                    toggle_note(&main, on.then_some(routine.as_str())),
                    12,
                    1.4,
                    if on { Role::Warning } else { Role::Muted },
                ),
                None => {
                    crate::parts::wrapping(
                        Modifier::new().fill_max_width(),
                        NO_ROUTINE,
                        12,
                        1.4,
                        Role::Muted,
                    );
                    Button::new(
                        "Open Settings → Models",
                        Target::Composer(ComposerEvent::RoutingPick),
                    )
                    .variant(button::Variant::Link)
                    .size(crate::size::Size::Xs)
                    .build();
                }
            }
        },
    );
}

#[cfg(test)]
/// Tests for what the chip and the toggle say and what the toggle sends.
mod tests {
    use super::*;
    use crate::areas::ComposerEvent;
    use crate::events::Event;
    use crate::state::{Outgoing, Page};
    use pm_harness::{SlotBook, SlotSource};

    /// Slots with `routine` set to Sonnet for every provider.
    fn routed() -> SlotBook {
        SlotBook {
            slots: vec![SlotInfo {
                name: ROUTINE.to_owned(),
                model: Some("claude/claude-sonnet-5-5".to_owned()),
                backups: Vec::new(),
                resolved: Some("claude/claude-sonnet-5-5".to_owned()),
                source: SlotSource::User,
                inherited: false,
                suggested: None,
                providers: Vec::new(),
            }],
            presets: Vec::new(),
        }
    }

    /// The `routing` settings sent since the last look, by session and value.
    fn sets(state: &mut WorkspaceState) -> Vec<(usize, String)> {
        state
            .take_outbox()
            .into_iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::Set {
                    session,
                    setting,
                    value,
                } if setting == ROUTING => Some((session, value)),
                _ => None,
            })
            .collect()
    }

    /// The chip says only `Auto` while routing is on, and its hover, the note and the title say where messages go; while off they name only the model.
    #[test]
    fn the_words_say_where_messages_go() {
        assert_eq!(chip_words("Opus 5.5", Some("Sonnet 5.5")), "Auto");
        assert_eq!(chip_words("Opus 5.5", None), "Opus 5.5");
        assert_eq!(
            chip_tip("Opus 5.5", Some("Sonnet 5.5")).as_deref(),
            Some("Auto: each message is checked first — hard → Opus 5.5, routine → Sonnet 5.5")
        );
        assert_eq!(chip_tip("Opus 5.5", None), None);
        assert_eq!(
            toggle_note("Opus 5.5", Some("Sonnet 5.5")),
            "Each message is checked first: hard → Opus 5.5, routine → Sonnet 5.5."
        );
        assert_eq!(toggle_note("Opus 5.5", None), OFF_NOTE);
        assert_eq!(menu_title(true), "Model for hard requests");
        assert_eq!(menu_title(false), "Select a model");
    }

    /// In an open conversation the toggle sends the `routing` setting off, then on, and does nothing without a routine model.
    #[test]
    fn the_toggle_sets_routing_for_the_conversation() {
        let mut state = WorkspaceState::sample();
        state.page = Page::Session(0);
        state.sessions[0].slots = Vec::new();
        state.take_outbox();
        let mut state = state.handle(Event::Composer(ComposerEvent::RoutingToggle));
        assert!(sets(&mut state).is_empty());
        state.sessions[0].slots = routed().slots;
        assert!(routing_on(&state));
        let mut state = state.handle(Event::Composer(ComposerEvent::RoutingToggle));
        assert_eq!(sets(&mut state), [(0, "off".to_owned())]);
        assert!(!routing_on(&state));
        let mut state = state.handle(Event::Composer(ComposerEvent::RoutingToggle));
        assert_eq!(sets(&mut state), [(0, "on".to_owned())]);
    }

    /// For new work the toggle sends nothing, but the choice is kept and started with.
    #[test]
    fn new_work_remembers_the_choice() {
        let mut state = WorkspaceState::sample().with_model_slots(routed());
        state.page = Page::New(0);
        state.take_outbox();
        assert!(routing_on(&state));
        let mut state = state.handle(Event::Composer(ComposerEvent::RoutingToggle));
        assert!(sets(&mut state).is_empty());
        assert!(!routing_on(&state));
        assert!(
            state
                .settings_changed()
                .contains(&(ROUTING.to_owned(), "off".to_owned()))
        );
    }
}
