//! Cutting a session's log into pages from its end, so that a client can show the newest of a long conversation at once and ask for what came before as the reader scrolls back.

use std::collections::{BTreeSet, HashMap, HashSet};

use pm_harness::{Event, SubagentState, Tool};

/// A stretch of a log that can be told by itself.
pub(crate) struct Page {
    /// The events in order: first those from before `start` that the ones after it build on, then every one from `start` on.
    pub(crate) events: Vec<(u64, Event)>,
    /// The number of the event the page starts at, or nothing when nothing the conversation shows came before.
    pub(crate) start: Option<u64>,
    /// How many of the reader's turns came before the page.
    pub(crate) turns: u64,
    /// Whether the agent was on a turn where the page starts.
    pub(crate) working: bool,
}

/// What one item of a conversation is, as far as telling where the next one starts takes.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Item {
    /// A prompt of the reader.
    Prompt,
    /// Something the agent said.
    Said,
    /// Something the agent thought.
    Thought,
    /// The plan of a turn.
    Plan,
    /// A tool call or a note.
    Other,
}

/// A tool call as the log tells of it.
struct Call<'log> {
    /// The call at the top of the conversation it was made under, itself when it is one.
    root: &'log str,
    /// Where the log first tells of it.
    first: usize,
}

/// The items a conversation shows after a log, and its tool calls. What a rewind dropped is in neither.
#[derive(Default)]
struct Outline<'log> {
    /// Where in the log each item starts, in order.
    items: Vec<(usize, Item)>,
    /// The tool calls, by id.
    calls: HashMap<&'log str, Call<'log>>,
}

impl<'log> Outline<'log> {
    /// The outline of `log`.
    fn of(log: &'log [(u64, Event)]) -> Self {
        let mut outline = Self::default();
        for (place, (_, event)) in log.iter().enumerate() {
            outline.take(place, event);
        }
        outline
    }

    /// Takes in `event`, which is at `place` in the log.
    fn take(&mut self, place: usize, event: &'log Event) {
        let last = self.items.last().map(|(_, item)| *item);
        let item = match event {
            Event::Prompted { .. } => Some(Item::Prompt),
            Event::Said(text) if !text.is_empty() && last != Some(Item::Said) => Some(Item::Said),
            Event::Thought(text) if !text.is_empty() && last != Some(Item::Thought) => {
                Some(Item::Thought)
            }
            Event::Tool(tool) => self.call(place, tool).then_some(Item::Other),
            Event::Plan(_) => (!self.planned()).then_some(Item::Plan),
            Event::Finished(Some(_))
            | Event::Failed(_)
            | Event::SignedOut { .. }
            | Event::Restored { .. }
            | Event::Undone { .. }
            | Event::Aside { .. }
            | Event::HandedOff { .. }
            | Event::ModelFallback { .. }
            | Event::ToolSignIn(_)
            | Event::Show(_) => Some(Item::Other),
            Event::Rewound { turn } => {
                self.rewind(*turn);
                None
            }
            _ => None,
        };
        self.items.extend(item.map(|item| (place, item)));
    }

    /// Notes the call `tool` tells of at `place`, and returns whether it is a new one at the top of the conversation.
    fn call(&mut self, place: usize, tool: &'log Tool) -> bool {
        let id = tool.id.as_str();
        if self.calls.contains_key(id) {
            return false;
        }
        let root = tool.parent.as_deref().map_or(id, |parent| {
            self.calls.get(parent).map_or(parent, |call| call.root)
        });
        self.calls.insert(id, Call { root, first: place });
        root == id
    }

    /// Whether the turn under way has a plan.
    fn planned(&self) -> bool {
        self.items
            .iter()
            .rev()
            .find(|(_, item)| matches!(item, Item::Plan | Item::Prompt))
            .is_some_and(|(_, item)| *item == Item::Plan)
    }

    /// Drops the reader's turn `turn`, counted from nought, and all after it.
    fn rewind(&mut self, turn: u64) {
        let dropped = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, (_, item))| *item == Item::Prompt)
            .nth(turn as usize)
            .map(|(index, (place, _))| (index, *place));
        if let Some((index, place)) = dropped {
            self.items.truncate(index);
            self.calls.retain(|_, call| call.first < place);
        }
    }
}

/// What an event left standing until a later one ends it.
#[derive(Eq, PartialEq)]
enum Standing<'log> {
    /// What can be changed about the agent.
    Settings,
    /// The step the dev container is on.
    Container,
    /// The request to trust the project.
    Trust,
    /// The prompt waiting under this number.
    Queued(u64),
    /// The question or form waiting under this ticket.
    Asked(u64),
    /// The command or call that goes on beyond its turn.
    Running(&'log str),
}

/// How a conversation stands after a log.
#[derive(Default)]
struct State<'log> {
    /// What stands, each with the place in the log of the event that says so.
    standing: Vec<(Standing<'log>, usize)>,
    /// How many of the reader's turns there are.
    turns: u64,
    /// Whether the agent is on a turn.
    working: bool,
}

impl<'log> State<'log> {
    /// How the conversation stands after `log`.
    fn after(log: &'log [(u64, Event)]) -> Self {
        let mut state = Self::default();
        for (place, (_, event)) in log.iter().enumerate() {
            state.take(place, event);
        }
        state
    }

    /// Takes in `event`, which is at `place` in the log.
    fn take(&mut self, place: usize, event: &'log Event) {
        match event {
            Event::Settings(_) => self.set(Standing::Settings, place, true),
            Event::Container(_) => self.set(Standing::Container, place, true),
            Event::Trust(_) => self.set(Standing::Trust, place, true),
            Event::Trusted { .. } => self.set(Standing::Trust, place, false),
            Event::Queued { id, .. } => self.set(Standing::Queued(*id), place, true),
            Event::Unqueued(id) => self.set(Standing::Queued(*id), place, false),
            Event::Ask(asked) => self.set(Standing::Asked(asked.ticket), place, true),
            Event::Inquire(asked) => self.set(Standing::Asked(asked.ticket), place, true),
            Event::Settled(ticket) => self.set(Standing::Asked(*ticket), place, false),
            Event::Background(task) => self.set(Standing::Running(&task.id), place, task.running),
            Event::Subagent(agent) if agent.background => self.set(
                Standing::Running(&agent.call),
                place,
                agent.state == SubagentState::Running,
            ),
            Event::Prompted { .. } => {
                self.set(Standing::Container, place, false);
                self.turns += 1;
                self.working = true;
            }
            Event::Finished(_) => self.end_turn(false),
            Event::Failed(_) | Event::SignedOut { .. } => self.end_turn(true),
            Event::Rewound { turn } => {
                self.end_turn(true);
                self.turns = self.turns.min(*turn);
            }
            _ => {}
        }
    }

    /// Notes that the event at `place` says `what` stands, or that it does not any more.
    fn set(&mut self, what: Standing<'log>, place: usize, stands: bool) {
        self.standing.retain(|(held, _)| *held != what);
        if stands {
            self.standing.push((what, place));
        }
    }

    /// Ends the turn under way, and what runs in the background as well when `all` ends.
    fn end_turn(&mut self, all: bool) {
        self.working = false;
        self.standing.retain(|(held, _)| match held {
            Standing::Container | Standing::Asked(_) => false,
            Standing::Running(_) => !all,
            _ => true,
        });
    }
}

/// The page of `log` that holds the last `items` items of the conversation, at least one, out of those before the event numbered `before`, or out of all when that is nothing.
pub(crate) fn page(log: &[(u64, Event)], before: Option<u64>, items: usize) -> Page {
    let end = before.map_or(log.len(), |before| {
        log.partition_point(|(seq, _)| *seq < before)
    });
    let log = &log[..end];
    let outline = Outline::of(log);
    let first = outline.items.len().saturating_sub(items.max(1));
    if first == 0 {
        return Page {
            events: log.to_vec(),
            start: None,
            turns: 0,
            working: false,
        };
    }
    let cut = outline.items[first].0;
    let state = State::after(&log[..cut]);
    let mut places: BTreeSet<usize> = state.standing.iter().map(|(_, place)| *place).collect();
    places.extend(calls_told_of(&outline, log, cut));
    places.extend(cut..log.len());
    Page {
        events: places.into_iter().map(|place| log[place].clone()).collect(),
        start: Some(log[cut].0),
        turns: state.turns,
        working: state.working,
    }
}

/// The places before `cut` of the events that tell of the calls the events of `log` from `cut` on say more about: all of a call at the top of the conversation, and the first of each call made under it.
fn calls_told_of(outline: &Outline<'_>, log: &[(u64, Event)], cut: usize) -> Vec<usize> {
    let root = |id: &str| outline.calls.get(id).map(|call| call.root);
    let roots: HashSet<&str> = log[cut..]
        .iter()
        .filter_map(|(_, event)| match event {
            Event::Tool(tool) => root(&tool.id),
            Event::Background(task) => root(task.call.as_deref().unwrap_or(&task.id)),
            Event::Subagent(agent) => root(&agent.call),
            _ => None,
        })
        .collect();
    log[..cut]
        .iter()
        .enumerate()
        .filter_map(|(place, (_, event))| {
            let Event::Tool(tool) = event else {
                return None;
            };
            let call = outline.calls.get(tool.id.as_str())?;
            let told = roots.contains(call.root)
                && (place == call.first || (place > call.first && call.root == tool.id));
            told.then_some(place)
        })
        .collect()
}

#[cfg(test)]
/// Tests of where pages are cut and what they carry.
mod tests {
    use super::*;

    /// The log of the events `told` spells as they are on the wire, numbered from one.
    fn log(told: &[serde_json::Value]) -> Vec<(u64, Event)> {
        (1..)
            .zip(told)
            .map(|(seq, event)| (seq, serde_json::from_value(event.clone()).unwrap()))
            .collect()
    }

    /// A prompt.
    fn prompt() -> serde_json::Value {
        serde_json::json!({ "Prompted": { "text": "go", "files": [] } })
    }

    /// What is said of the call `id`, made under `parent` when there is one.
    fn tool(id: &str, parent: Option<&str>) -> serde_json::Value {
        serde_json::json!({ "Tool": { "id": id, "parent": parent } })
    }

    /// The numbers of the events of `page`.
    fn numbers(page: &Page) -> Vec<u64> {
        page.events.iter().map(|(seq, _)| *seq).collect()
    }

    /// Pages follow each other back to the start, a reply streamed in pieces is one item and is not cut, and the last page says nothing came before.
    #[test]
    fn pages_lead_back_to_the_start() {
        let log = log(&[
            prompt(),
            serde_json::json!({ "Said": "a" }),
            serde_json::json!({ "Said": "b" }),
            serde_json::json!({ "Finished": null }),
            prompt(),
            serde_json::json!({ "Said": "c" }),
        ]);
        let newest = page(&log, None, 2);
        assert_eq!(numbers(&newest), [5, 6]);
        assert_eq!(
            (newest.start, newest.turns, newest.working),
            (Some(5), 1, false)
        );
        let middle = page(&log, newest.start, 1);
        assert_eq!(numbers(&middle), [2, 3, 4]);
        assert_eq!(
            (middle.start, middle.turns, middle.working),
            (Some(2), 1, true)
        );
        let oldest = page(&log, middle.start, 5);
        assert_eq!(numbers(&oldest), [1]);
        assert_eq!(oldest.start, None);
    }

    /// A page brings along what still stands from before it and the calls it says more about, and leaves out what ended.
    #[test]
    fn a_page_carries_what_it_builds_on() {
        let log = log(&[
            serde_json::json!({ "Settings": [] }),
            prompt(),
            serde_json::json!({ "Settings": [] }),
            tool("done", None),
            tool("agent", None),
            tool("nested", Some("agent")),
            tool("nested", None),
            serde_json::json!({ "Queued": { "id": 1, "text": "later", "files": [] } }),
            serde_json::json!({ "Queued": { "id": 2, "text": "never", "files": [] } }),
            serde_json::json!({ "Unqueued": 2 }),
            serde_json::json!({ "Said": "meanwhile" }),
            tool("nested", None),
        ]);
        let newest = page(&log, None, 1);
        assert_eq!(numbers(&newest), [3, 5, 6, 8, 11, 12]);
        assert!(newest.working);
    }

    /// What a rewind dropped does not count as items, and the turns before a page are those left.
    #[test]
    fn a_rewind_drops_items() {
        let log = log(&[
            prompt(),
            prompt(),
            tool("a", None),
            serde_json::json!({ "Rewound": { "turn": 1 } }),
            prompt(),
            tool("a", None),
        ]);
        let newest = page(&log, None, 1);
        assert_eq!(numbers(&newest), [6]);
        assert_eq!(newest.turns, 2);
        assert_eq!(page(&log, None, 3).start, None);
    }
}
