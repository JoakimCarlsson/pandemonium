//! Keeping the model slots the window knows current without the reader asking: those of new work, for the agent about to be spoken to, and those of the open conversation after a slot was changed anywhere, so routing shows on the model chip as it stands.
//!
//! Only one read is asked for at a time; what each answer came through decides what it makes current.

use std::collections::VecDeque;

use crate::state::{Outgoing, WorkspaceState};

/// One request about the slots sent and not answered yet: the session it went through, if any, and whether it changed them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Asked {
    /// The scope of the session whose agent it went through, or nothing when it went to a harness of its own.
    pub through: Option<u64>,
    /// Whether it changed the slots rather than only reading them.
    pub changed: bool,
}

/// What the window knows about how current its slots are.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SlotWatch {
    /// The requests about the slots sent and not answered yet, oldest first.
    pub asked: VecDeque<Asked>,
    /// The provider the slots held for new work were read for, while they were read with no session; nothing until they are, or once a session's answer replaced them.
    pub read_for: Option<Option<String>>,
    /// The scopes of the sessions whose slots may have changed since their agent last told them.
    pub stale: Vec<u64>,
}

impl WorkspaceState {
    /// The scope of the session at `index`, when there is one.
    fn scope_of(&self, index: Option<usize>) -> Option<u64> {
        index
            .and_then(|index| self.sessions.get(index))
            .map(|session| session.scope)
    }

    /// Notes that a request about the slots went through the session at `session`, or to a harness of its own, changing them when `changed`.
    pub(crate) fn slots_asked(&mut self, session: Option<usize>, changed: bool) {
        let through = self.scope_of(session);
        self.settings_page
            .slots
            .watch
            .asked
            .push_back(Asked { through, changed });
    }

    /// Takes in that the oldest request about the slots was answered, `told` when with the slots: what it read is current for new work only when it went to a harness of its own, and a change leaves every other session's slots to be read again.
    pub(crate) fn slots_answered(&mut self, told: bool) {
        let Some(asked) = self.settings_page.slots.watch.asked.pop_front() else {
            return;
        };
        if !told {
            return;
        }
        let provider = self.agent_provider_now();
        let scopes: Vec<u64> = self.sessions.iter().map(|session| session.scope).collect();
        let watch = &mut self.settings_page.slots.watch;
        match asked.through {
            None => watch.read_for = Some(provider),
            Some(_) => watch.read_for = None,
        }
        if asked.changed {
            watch.stale = scopes
                .into_iter()
                .filter(|scope| Some(*scope) != asked.through)
                .collect();
        }
    }

    /// The provider of the agent new work would be started with.
    fn agent_provider_now(&self) -> Option<String> {
        self.slot_provider_of(self.agent)
    }

    /// Asks for the slots when what the window holds may be out of date and no request about them is waiting: those of the open session when a change made elsewhere may have touched them, or, with no session open, those of new work when they were not read for the agent's provider yet.
    pub(crate) fn keep_slots_current(&mut self) {
        let Some(session) = self.slots_wanted() else {
            return;
        };
        if let Some(scope) = self.scope_of(session) {
            self.settings_page
                .slots
                .watch
                .stale
                .retain(|held| *held != scope);
        }
        self.outbox.push(Outgoing::ModelSlots {
            session,
            change: None,
        });
        self.slots_asked(session, false);
    }

    /// The read of the slots the window wants now, by the session it would go through, or nothing when none is wanted or one already waits for an answer.
    fn slots_wanted(&self) -> Option<Option<usize>> {
        let watch = &self.settings_page.slots.watch;
        if !watch.asked.is_empty() {
            return None;
        }
        match self.open_index() {
            Some(index) => {
                let scope = self.scope_of(Some(index))?;
                watch.stale.contains(&scope).then_some(Some(index))
            }
            None => {
                let provider = self.agent_provider_now();
                (watch.read_for.as_ref() != Some(&provider)).then_some(None)
            }
        }
    }

    /// Whether the window wants to read the slots, so its outbox should be taken even while nothing else waits in it.
    pub fn wants_slots(&self) -> bool {
        self.slots_wanted().is_some()
    }

    /// The state with every slot it holds treated as possibly out of date, as when the window comes back into focus or a turn ends: they may have been changed in another window or by hand, so they are read again at the next chance.
    pub fn with_slots_unsure(mut self) -> Self {
        self.slots_unsure();
        self
    }

    /// Treats every slot the window holds as possibly out of date, as [`Self::with_slots_unsure`] does.
    pub(crate) fn slots_unsure(&mut self) {
        let scopes: Vec<u64> = self.sessions.iter().map(|session| session.scope).collect();
        let watch = &mut self.settings_page.slots.watch;
        watch.read_for = None;
        watch.stale = scopes;
    }
}

#[cfg(test)]
/// Tests that the slots are read for new work and for an open conversation as they change, never twice at once.
mod tests {
    use super::*;
    use crate::state::Page;
    use pm_harness::{SlotBook, SlotChange, SlotInfo, SlotScope, SlotSource};

    /// The reads of the slots in `sent`, by the session each goes through.
    fn reads(sent: &[Outgoing]) -> Vec<Option<usize>> {
        sent.iter()
            .filter_map(|outgoing| match outgoing {
                Outgoing::ModelSlots {
                    session,
                    change: None,
                } => Some(*session),
                _ => None,
            })
            .collect()
    }

    /// Slots with `routine` set to Sonnet from the user's file.
    fn routed() -> SlotBook {
        SlotBook {
            slots: vec![SlotInfo {
                name: "routine".to_owned(),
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

    /// The sample window on the page that starts work, with nothing sent yet.
    fn starting() -> WorkspaceState {
        let mut state = WorkspaceState::sample();
        state.page = Page::New(0);
        state.outbox.clear();
        state
    }

    /// New work reads the slots once without the settings being opened, not again while the read waits or once it came, and knows routing from the answer.
    #[test]
    fn new_work_reads_the_slots_once() {
        let mut state = starting();
        assert_eq!(reads(&state.take_outbox()), [None]);
        assert!(reads(&state.take_outbox()).is_empty());
        let mut state = state.with_model_slots(routed());
        assert!(reads(&state.take_outbox()).is_empty());
        assert!(crate::routing_chip::routine_model(&state).is_some());
    }

    /// A change made with no session open leaves an open conversation's slots to be read again through its agent once it is shown, and only once.
    #[test]
    fn a_change_elsewhere_reaches_an_open_conversation() {
        let mut state = starting();
        state.take_outbox();
        let mut state = state.with_model_slots(SlotBook::default());
        state.change_slots(SlotChange::Clear {
            name: "routine".to_owned(),
            scope: SlotScope::User,
            provider: None,
        });
        state.take_outbox();
        let mut state = state.with_model_slots(SlotBook::default());
        state.page = Page::Session(0);
        assert_eq!(reads(&state.take_outbox()), [Some(0)]);
        let mut state = state.with_model_slots(routed());
        assert!(reads(&state.take_outbox()).is_empty());
    }

    /// Coming back into focus reads the slots of new work again, once, and the window then wants its outbox taken though nothing else waits in it.
    #[test]
    fn focus_reads_the_slots_again() {
        let mut state = starting();
        state.take_outbox();
        let state = state.with_model_slots(routed());
        assert!(!state.wants_slots());
        let mut state = state.with_slots_unsure();
        assert!(state.wants_slots());
        assert_eq!(reads(&state.take_outbox()), [None]);
        assert!(!state.wants_slots());
        assert!(reads(&state.take_outbox()).is_empty());
    }

    /// A turn ending reads the open conversation's slots again through its agent, once.
    #[test]
    fn a_finished_turn_reads_the_slots_again() {
        let mut state = starting();
        state.page = Page::Session(0);
        state.take_outbox();
        assert!(reads(&state.take_outbox()).is_empty());
        let mut state = state.heard(0, pm_harness::Event::Finished(None));
        assert_eq!(reads(&state.take_outbox()), [Some(0)]);
        let mut state = state.heard(0, pm_harness::Event::Finished(None));
        assert!(reads(&state.take_outbox()).is_empty());
    }
}
