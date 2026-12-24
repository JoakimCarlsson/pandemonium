//! What a session's conversation becomes as its agent speaks.

use std::time::Instant;

use pm_harness::{Event, Kind as ToolKind, Tool, ToolState};

use crate::draft::Draft;
use crate::sample::{Message, Queued, Session, Shell, Side, Status, Step, Thought, ToolUse};

impl Session {
    /// Takes in what the agent did.
    ///
    /// A thought goes on while its chunks come one after another; the start of a new block of the reply, or anything else the agent does, ends it, so the next chunk of thought starts a new one. An empty chunk of speech or thought is ignored, so it cannot cut a thought short.
    pub fn hear(&mut self, event: Event) {
        if matches!(&event, Event::Said(text) | Event::Thought(text) if text.is_empty()) {
            return;
        }
        if !matches!(event, Event::Thought(_)) {
            self.stop_thinking();
        }
        if matches!(
            &event,
            Event::Said(_)
                | Event::Finished(_)
                | Event::Failed(_)
                | Event::SignedOut { .. }
                | Event::Restored { .. }
                | Event::Undone { .. }
        ) {
            self.updates += 1;
        }
        match event {
            Event::Container(step) => self.container = Some(step),
            Event::Settings(settings) => {
                self.container = None;
                self.settings = crate::slot_picks::with_slot_picks(settings, &self.slots);
            }
            Event::Slots(slots) => {
                self.settings =
                    crate::slot_picks::with_slot_picks(std::mem::take(&mut self.settings), &slots);
                self.slots = slots;
            }
            Event::ModelFallback {
                slot,
                from,
                to,
                reason,
            } => self.beside(Message::note(Side::Fallback { slot, from, to }, &reason)),
            Event::Routed { .. } => {}
            Event::Fusion {
                pattern,
                legs,
                rule,
                level,
                sticky,
            } => self.fusion(Side::Fusion {
                pattern,
                legs,
                rule,
                level,
                sticky,
            }),
            Event::Commands(commands) => self.commands = commands,
            Event::Used(usage) => self.context = Some(usage),
            Event::Spent(spent) => self.spent = Some(spent),
            Event::Limits(allowance) => self.limits = Some(allowance.0),
            Event::Goal(goal) => {
                self.goal = (goal.state != pm_harness::GoalState::Cleared).then_some(goal);
            }
            Event::Started(_) => {}
            Event::Said(text) => self.say(&text),
            Event::Thought(text) => self.think(text),
            Event::Tool(tool) => self.use_tool(tool),
            Event::Background(background) => self.background(background),
            Event::Subagent(subagent) => self.subagent(&subagent),
            Event::Halted => self.halted(),
            Event::Plan(plan) => self.plan(plan),
            Event::Ask(question) => self.ask = Some(question),
            Event::Inquire(inquiry) => self.inquiry = Some(Draft::new(inquiry)),
            Event::Settled(ticket) => {
                if self.ask.as_ref().is_some_and(|open| open.ticket == ticket) {
                    self.ask = None;
                }
                if self
                    .inquiry
                    .as_ref()
                    .is_some_and(|open| open.inquiry.ticket == ticket)
                {
                    self.inquiry = None;
                }
            }
            Event::Show(exhibit) => {
                let reply = self.reply();
                let at = reply.steps.len();
                reply.exhibits.push((at, exhibit));
            }
            Event::Answered(answers) => {
                self.inquiry = None;
                let reply = self.reply();
                let at = reply.steps.len();
                reply.answers.push((at, answers));
            }
            Event::SignedOut { reason, account } => {
                self.forget_stops();
                self.turn_started = None;
                self.finish(None);
                self.harness_gone();
                self.signed_out = Some((reason, account));
            }
            Event::SignedIn => self.signed_out = None,
            Event::Finished(error) => self.finish(error),
            Event::Failed(reason) => {
                self.forget_stops();
                self.container = None;
                self.finish(Some(reason));
                self.harness_gone();
            }
            Event::Titled(title) => self.title = title,
            Event::Prompted {
                text,
                files,
                checkpoint,
                ..
            } => self.prompted(text, files, checkpoint),
            Event::Queued { id, text, files } => {
                match self.queued.iter_mut().find(|waiting| waiting.id == id) {
                    Some(waiting) => {
                        waiting.text = text;
                        waiting.files = files;
                    }
                    None => self.queued.push(Queued { id, text, files }),
                }
            }
            Event::Unqueued(id) => self.queued.retain(|waiting| waiting.id != id),
            Event::Trust(request) => self.trust = Some(request),
            Event::Trusted { ticket, .. } => {
                if self
                    .trust
                    .as_ref()
                    .is_some_and(|open| open.ticket == ticket)
                {
                    self.trust = None;
                }
            }
            Event::Rewound { turn } => self.rewound(turn),
            Event::Restored { turn, files } => self.files_restored(turn, files.len()),
            Event::Undone { turn, files } => self.turn_undone(turn, files.len()),
            Event::ToolSignIn(address) => self.sign_in_wanted(&address),
            Event::Aside {
                question,
                answer,
                failed,
            } => self.beside(Message::note(Side::Aside { question, failed }, &answer)),
            Event::HandedOff { prompt, .. } => self.handed_off(&prompt),
        }
    }

    /// Puts `note` beside the conversation: before the reply being written, if any, so that the reply stays whole.
    fn beside(&mut self, note: Message) {
        match self.writing() {
            true => self.messages.insert(self.messages.len() - 1, note),
            false => self.messages.push(note),
        }
    }

    /// Shows fusion's plan of the turn under way, `plan`, a [`Side::Fusion`]: in place of the plan the turn showed already, since its prompt, else as a new note beside the conversation.
    fn fusion(&mut self, plan: Side) {
        let since = self
            .messages
            .iter()
            .rposition(|message| message.from_user)
            .map_or(0, |prompt| prompt + 1);
        let shown = self.messages[since..]
            .iter_mut()
            .rev()
            .find(|message| matches!(message.side, Some(Side::Fusion { .. })));
        match shown {
            Some(shown) => shown.side = Some(plan),
            None => self.beside(Message::note(plan, "")),
        }
    }

    /// Marks where the conversation was handed over to a new one, which starts with `prompt`: the reply that wrote the prompt ends, with the calls it still showed running settled unless they go on past the turn, and the new turn's reply follows the mark.
    fn handed_off(&mut self, prompt: &str) {
        let carried = self.carried_on();
        if let Some(last) = self
            .messages
            .last_mut()
            .filter(|last| !last.from_user && last.duration.is_none())
        {
            last.duration = Some(String::new());
            for step in &mut last.steps {
                if let Step::Tool(tool) = step
                    && tool.state == ToolState::Running
                    && !carried.contains(&tool.id)
                {
                    settle(tool, ToolState::Done);
                }
            }
        }
        self.messages.push(Message::note(Side::HandedOff, prompt));
    }

    /// Forgets the commands left running and fails every call still shown running, in every reply, as the harness that ran them is gone: it failed, its account needs signing in again, or the conversation was taken back, which starts it afresh.
    fn harness_gone(&mut self) {
        self.shells.clear();
        for tool in self.tools_mut() {
            if tool.state == ToolState::Running {
                settle(tool, ToolState::Failed);
            }
        }
    }

    /// Takes in a command or task left running starting, or ending; an ending settles the call that started it, whether the call is known from the command held or only from the ending itself.
    fn background(&mut self, background: pm_harness::Background) {
        let known = self.shells.iter().position(|held| held.id == background.id);
        if background.running {
            if known.is_none() {
                self.shells.push(Shell {
                    id: background.id,
                    label: background.label,
                    call: background.call,
                    started: Instant::now(),
                });
            }
            return;
        }
        let call = known
            .map(|at| self.shells.remove(at))
            .and_then(|shell| shell.call)
            .or(background.call);
        for tool in self.tools_mut() {
            let started_it = tool.id == background.id || call.as_deref() == Some(&tool.id);
            if started_it && tool.state == ToolState::Running {
                settle(tool, ToolState::Done);
            }
        }
    }

    /// Takes in a subagent starting, which gives the call that shows it the id it is stopped by, or ending, which takes that id away.
    ///
    /// The call is the one the subagent's events are filed under: the `task` call that started it, or, when that call started several, its step of the call, which the harness numbers as the id does after its last `/`.
    ///
    /// A subagent in the background, such as a long-lived one an `agent_spawn` call started, keeps its call at work after the call itself returned, so it stays listed among the subagents until it ends; its ending ends the call and what the call was still doing.
    ///
    /// The model the subagent says it runs as is kept on the call, for its row to show.
    fn subagent(&mut self, subagent: &pm_harness::Subagent) {
        let own = subagent.id.rsplit(':').next().unwrap_or(&subagent.id);
        let shown = match own.rsplit_once('/') {
            Some((_, place)) => format!("{}:{place}", subagent.call),
            None => subagent.call.clone(),
        };
        let running = subagent.state == pm_harness::SubagentState::Running;
        let runs_as = runs_as(subagent);
        let cost = subagent.spent.as_ref().and_then(|spent| spent.cost);
        let mut settled = None;
        for tool in self.tools_mut().filter(|tool| tool.id == shown) {
            if runs_as.is_some() {
                tool.runs_as.clone_from(&runs_as);
            }
            if cost.is_some() {
                tool.cost = cost;
            }
            if !running && tool.outlasts_the_turn() && tool.state == ToolState::Running {
                settle(tool, ToolState::Done);
                settled = Some(tool.id.clone());
            }
            tool.stop = running.then(|| crate::sample::Stop {
                id: subagent.id.clone(),
                background: subagent.background,
                asked: false,
            });
        }
        if let Some(id) = settled {
            self.settle_beneath(&id, ToolState::Done);
        }
    }

    /// Forgets how every subagent is stopped, as the agent that ran them is gone: it failed, its account needs signing in again, or the conversation was taken back, which starts the agent afresh.
    fn forget_stops(&mut self) {
        for tool in self.tools_mut() {
            tool.stop = None;
        }
    }

    /// The calls of the subagents their agent said run in the background, and of everything nested beneath them however deep: they go on when the turn that started them is stopped or fails.
    fn outlasting(&self) -> Vec<String> {
        let agents: Vec<String> = self
            .subagents()
            .into_iter()
            .filter(|(_, _, tool)| tool.is_working_agent() && tool.outlasts_the_turn())
            .map(|(_, _, tool)| tool.id.clone())
            .collect();
        self.with_descendants(agents)
    }

    /// The calls `roots` together with every call nested beneath them, however deep: a call whose parent is in the set joins it, until no call joins.
    fn with_descendants(&self, roots: Vec<String>) -> Vec<String> {
        let calls: Vec<&ToolUse> = self
            .messages
            .iter()
            .flat_map(|message| message.steps.iter())
            .filter_map(|step| match step {
                Step::Tool(tool) => Some(tool),
                _ => None,
            })
            .collect();
        let mut found = roots;
        loop {
            let joining: Vec<String> = calls
                .iter()
                .filter(|tool| !found.contains(&tool.id))
                .filter(|tool| {
                    tool.parent
                        .as_ref()
                        .is_some_and(|parent| found.contains(parent))
                })
                .map(|tool| tool.id.clone())
                .collect();
            if joining.is_empty() {
                return found;
            }
            found.extend(joining);
        }
    }

    /// Ends every call that was running, as the turn was stopped; the subagents running in the background and what they are doing go on, as the harness keeps them.
    fn halted(&mut self) {
        let kept = self.outlasting();
        for tool in self.tools_mut() {
            if tool.state == ToolState::Running && !kept.contains(&tool.id) {
                settle(tool, ToolState::Failed);
            }
        }
    }

    /// Every tool of every reply.
    fn tools_mut(&mut self) -> impl Iterator<Item = &mut ToolUse> {
        self.messages
            .iter_mut()
            .flat_map(|message| message.steps.iter_mut())
            .filter_map(|step| match step {
                Step::Tool(tool) => Some(tool),
                _ => None,
            })
    }

    /// Ends the tools beneath the subagent `id`, however deeply nested, which has ended in `state`, that are still running.
    fn settle_beneath(&mut self, id: &str, state: ToolState) {
        let beneath = self.with_descendants(vec![id.to_owned()]);
        for tool in self.tools_mut() {
            if tool.id != id && beneath.contains(&tool.id) && tool.state == ToolState::Running {
                settle(tool, state);
            }
        }
    }

    /// Drops the reader's turn `turn`, counted from nought, and everything after it; the harness is started afresh, so nothing it ran is still running.
    fn rewound(&mut self, turn: u64) {
        let at = self
            .messages
            .iter()
            .enumerate()
            .filter(|(_, message)| message.from_user)
            .nth(turn as usize)
            .map(|(index, _)| index);
        if let Some(at) = at {
            self.messages.truncate(at);
        }
        self.forget_stops();
        self.harness_gone();
        self.ask = None;
        self.inquiry = None;
        self.echoes = 0;
        self.turn_started = None;
        self.status = Status::Idle;
    }

    /// Says that `count` files were put back as they were before the reader's turn `turn`, counted from nought.
    fn files_restored(&mut self, turn: u64, count: usize) {
        let files = if count == 1 { "file" } else { "files" };
        self.note(&format!(
            "Restored {count} {files} to how they were before turn {}.",
            turn + 1
        ));
    }

    /// Says that what the reader's turn `turn`, counted from nought, changed was taken back out of `count` files.
    fn turn_undone(&mut self, turn: u64, count: usize) {
        let files = if count == 1 { "file" } else { "files" };
        self.note(&format!(
            "Undid what turn {} changed in {count} {files}.",
            turn + 1
        ));
    }

    /// Adds `text` as a finished reply of its own, between turns.
    fn note(&mut self, text: &str) {
        let mut note = Message::reply(text);
        note.duration = Some(String::new());
        self.messages.push(note);
    }

    /// Says that a tool server the agent uses wants the reader to sign in at `address`, which opens in their browser: in the reply being written, as a paragraph of its own, or as a note of its own between turns.
    fn sign_in_wanted(&mut self, address: &str) {
        let notice = format!(
            "A tool server asks you to sign in. Its sign-in page opens in your browser; if it did not, open {address}"
        );
        if self.writing() {
            self.say_apart(&notice);
        } else {
            self.note(&notice);
        }
    }

    /// Adds the turn a reader handed the agent, unless this window handed it and already shows it, and notes whether its files were kept.
    fn prompted(&mut self, text: String, files: Vec<String>, checkpoint: bool) {
        if self.echoes > 0 {
            self.echoes -= 1;
            if let Some(shown) = self.messages.iter_mut().rev().find(|held| held.from_user) {
                shown.checkpoint = checkpoint;
            }
            return;
        }
        let mut message = Message::user(&text);
        message.attachments = files;
        message.checkpoint = checkpoint;
        self.messages.push(message);
        self.status = Status::Working;
        self.turn_started = Some(Instant::now());
    }

    /// Notes how long the agent's latest thought went on, once it moves on to something else.
    fn stop_thinking(&mut self) {
        let thought = self
            .messages
            .last_mut()
            .and_then(|reply| reply.steps.last_mut())
            .and_then(|step| match step {
                Step::Thought(thought) if thought.seconds.is_none() => Some(thought),
                _ => None,
            });
        if let Some(thought) = thought {
            thought.seconds = Some(thought.started.elapsed().as_secs());
        }
    }

    /// Whether the agent is writing a reply: the last message is the agent's and its turn goes on.
    fn writing(&self) -> bool {
        self.messages
            .last()
            .is_some_and(|last| !last.from_user && last.duration.is_none())
    }

    /// The reply the agent is writing: the last message while it is the agent's and its turn goes on.
    fn reply(&mut self) -> &mut Message {
        if !self.writing() {
            self.messages.push(Message::reply(""));
        }
        self.messages.last_mut().expect("a reply was just pushed")
    }

    /// Adds `text` to the reply being written as a paragraph of its own, unless the reply is empty.
    fn say_apart(&mut self, text: &str) {
        let separator = if self.reply().text.is_empty() {
            ""
        } else {
            "\n\n"
        };
        self.say(&format!("{separator}{text}"));
    }

    /// Adds `text` to the reply being written, in a paragraph of its own when a step came
    /// between, and records where in the reply's text the piece it extends or starts lies.
    fn say(&mut self, text: &str) {
        let reply = self.reply();
        if !reply.text.is_empty() && reply.steps.len() > reply.said_after {
            reply.text.push_str("\n\n");
        }
        let start = reply.text.len();
        reply.text.push_str(text);
        let end = reply.text.len();
        let before = reply.steps.len();
        match reply.said.last_mut() {
            Some((at, piece)) if *at == before && piece.end == start => piece.end = end,
            _ => reply.said.push((before, start..end)),
        }
        reply.said_after = before;
    }

    /// Adds `text` to what the agent is thinking, or starts a thought.
    fn think(&mut self, text: String) {
        let reply = self.reply();
        match reply.steps.last_mut() {
            Some(Step::Thought(held)) if held.seconds.is_none() => held.text.push_str(&text),
            _ => reply.steps.push(Step::Thought(Thought {
                text,
                started: Instant::now(),
                seconds: None,
            })),
        }
    }

    /// The position of the reply holding the tool called `id`, searching the latest first.
    fn reply_of(&self, id: &str) -> Option<usize> {
        self.messages.iter().rposition(|message| {
            message
                .steps
                .iter()
                .any(|step| matches!(step, Step::Tool(held) if held.id == id))
        })
    }

    /// Records what the agent said about a tool: a new step, or more about one it has.
    ///
    /// A tool of a subagent that goes on after the turn ended joins the reply of its subagent, not a reply of its own. A call that started a subagent in the background stays at work when the call returns, until the subagent ends.
    fn use_tool(&mut self, tool: Tool) {
        let id = tool.id.clone();
        let carrying = self
            .shells
            .iter()
            .any(|shell| shell.call.as_deref() == Some(id.as_str()));
        let at = self.reply_of(&id).or_else(|| {
            tool.parent
                .as_deref()
                .and_then(|parent| self.reply_of(parent))
        });
        let reply = match at {
            Some(at) => &mut self.messages[at],
            None => self.reply(),
        };
        let held = reply
            .steps
            .iter_mut()
            .filter_map(|step| match step {
                Step::Tool(held) => Some(held),
                _ => None,
            })
            .find(|held| held.id == tool.id);
        let mut ended = None;
        match held {
            Some(held) => {
                if let Some(title) = tool.title {
                    held.title = title;
                }
                if let Some(kind) = tool.kind {
                    held.kind = kind;
                }
                let outlives_call = held.outlasts_the_turn() && held.is_working_agent();
                if let Some(state) = tool.state.filter(|_| !carrying && !outlives_call) {
                    if held.state == ToolState::Running && state != ToolState::Running {
                        settle(held, state);
                        ended = Some(state);
                    }
                    held.state = state;
                }
                held.parent = tool.parent.or(held.parent.take());
                held.agent = tool.agent.or(held.agent.take());
                held.worktree = tool.worktree.or(held.worktree.take());
                held.target = tool.target.or(held.target.take());
                held.diff = tool.diff.or(held.diff.take());
                held.output = tool.output.or(held.output.take());
            }
            None => reply.steps.push(Step::Tool(ToolUse {
                id: tool.id,
                title: tool.title.unwrap_or_else(|| "Working".to_owned()),
                kind: tool.kind.unwrap_or(ToolKind::Other),
                state: tool.state.unwrap_or(ToolState::Running),
                target: tool.target,
                diff: tool.diff,
                output: tool.output,
                started: Instant::now(),
                seconds: None,
                parent: tool.parent,
                agent: tool.agent,
                worktree: tool.worktree,
                stop: None,
                runs_as: None,
                cost: None,
            })),
        }
        if let Some(state) = ended {
            self.settle_beneath(&id, state);
        }
    }

    /// Replaces the plan the reply keeps, or starts one.
    fn plan(&mut self, plan: Vec<pm_harness::PlanStep>) {
        let reply = self.reply();
        match reply
            .steps
            .iter_mut()
            .find(|step| matches!(step, Step::Plan(_)))
        {
            Some(held) => *held = Step::Plan(plan),
            None => reply.steps.push(Step::Plan(plan)),
        }
    }

    /// The calls that go on running when the turn ends: the commands left running and the calls that started them, and the subagents their agent said run in the background with what those are doing. A subagent never said to run in the background, such as one whose ending was not kept, ends with its turn.
    fn carried_on(&self) -> Vec<String> {
        let mut carried = self.outlasting();
        carried.extend(self.shell_calls());
        carried
    }

    /// The commands left running and the calls that started them.
    fn shell_calls(&self) -> Vec<String> {
        self.shells
            .iter()
            .flat_map(|shell| std::iter::once(shell.id.clone()).chain(shell.call.clone()))
            .collect()
    }

    /// Ends the turn that was running, saying what went wrong where something did.
    ///
    /// Every call still shown running, in any reply, ends with the turn, except those [`Session::carried_on`] says go on past it.
    fn finish(&mut self, error: Option<String>) {
        let ended = if error.is_some() {
            ToolState::Failed
        } else {
            ToolState::Done
        };
        let took = self
            .turn_started
            .take()
            .map(|started| worked(started.elapsed().as_secs()));
        if let Some(reason) = &error {
            self.say_apart(&format!("Something went wrong: {reason}"));
        }
        let carried = self.carried_on();
        for tool in self.tools_mut() {
            if tool.state == ToolState::Running && !carried.contains(&tool.id) {
                settle(tool, ended);
            }
        }
        if let Some(reply) = self
            .messages
            .last_mut()
            .filter(|last| !last.from_user && last.duration.is_none())
        {
            reply.duration = Some(took.unwrap_or_default());
        }
        self.ask = None;
        self.inquiry = None;
        self.latest_error = error.is_some();
        self.status = Status::Idle;
    }
}

/// Ends `tool`, which was running, in `state`, noting how long it ran.
fn settle(tool: &mut ToolUse, state: ToolState) {
    tool.state = state;
    tool.seconds = Some(tool.started.elapsed().as_secs());
}

/// What `subagent` says it runs as, for its row: the model it asks, or nothing when it does not say.
fn runs_as(subagent: &pm_harness::Subagent) -> Option<String> {
    subagent.model.clone()
}

/// How long a turn took, in words: `Worked for 4m 12s`.
fn worked(seconds: u64) -> String {
    if seconds >= 60 {
        format!("Worked for {}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("Worked for {seconds}s")
    }
}

#[cfg(test)]
/// Tests for a session that needs its account signed in again.
mod tests {
    use super::*;

    /// A call that starts a subagent of the kind `agent`, under `id`, nested in `parent` when it has one.
    fn spawned(id: &str, parent: Option<&str>, agent: &str) -> Event {
        Event::Tool(pm_harness::Tool {
            id: id.to_owned(),
            title: Some(id.to_owned()),
            kind: None,
            state: Some(ToolState::Running),
            target: None,
            diff: None,
            output: None,
            parent: parent.map(str::to_owned),
            agent: Some(agent.to_owned()),
            worktree: None,
            terminal: None,
        })
    }

    /// The subagent `id` of the call `call` standing as `state` says.
    fn announced(id: &str, call: &str, state: pm_harness::SubagentState) -> Event {
        Event::Subagent(pm_harness::Subagent {
            id: id.to_owned(),
            call: call.to_owned(),
            agent: "scout".to_owned(),
            label: "Look".to_owned(),
            model: None,
            background: false,
            state,
            spent: None,
        })
    }

    /// The id each call's subagent can be stopped by now, by the call's id.
    fn stops(session: &Session) -> Vec<(&str, &str)> {
        session
            .subagents()
            .into_iter()
            .filter_map(|(_, _, tool)| Some((tool.id.as_str(), tool.stoppable()?)))
            .collect()
    }

    /// A call `id` the agent made itself, nested in `parent` when it has one, standing as `state` says.
    fn called(id: &str, parent: Option<&str>, state: ToolState) -> Event {
        Event::Tool(pm_harness::Tool {
            id: id.to_owned(),
            title: Some(id.to_owned()),
            kind: None,
            state: Some(state),
            target: None,
            diff: None,
            output: None,
            parent: parent.map(str::to_owned),
            agent: None,
            worktree: None,
            terminal: None,
        })
    }

    /// The command `id`, started by the call `call` when there is one, starting or ending.
    fn command(id: &str, call: Option<&str>, running: bool) -> Event {
        Event::Background(pm_harness::Background {
            id: id.to_owned(),
            label: "cargo watch".to_owned(),
            running,
            call: call.map(str::to_owned),
        })
    }

    /// The ids of the calls still shown running, in every reply.
    fn running(session: &Session) -> Vec<String> {
        session
            .messages
            .iter()
            .flat_map(|message| message.steps.iter())
            .filter_map(|step| match step {
                Step::Tool(tool) if tool.state == ToolState::Running => Some(tool.id.clone()),
                _ => None,
            })
            .collect()
    }

    /// A session whose turn ended with a command left running and a background subagent at work, which both stay running.
    fn left_working() -> Session {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(called("s1", None, ToolState::Running));
        session.hear(command("s1", Some("s1"), true));
        session.hear(spawned("back", None, "scout"));
        session.hear(Event::Subagent(pm_harness::Subagent {
            id: "back".to_owned(),
            call: "back".to_owned(),
            agent: "scout".to_owned(),
            label: "Look".to_owned(),
            model: None,
            background: true,
            state: pm_harness::SubagentState::Running,
            spent: None,
        }));
        session.hear(Event::Finished(None));
        assert!(session.background_running());
        assert_eq!(running(&session), ["s1", "back"]);
        session
    }

    /// The harness failing, its account needing signing in again or the conversation being taken back leaves no command or call shown running, as the harness that ran them is gone.
    #[test]
    fn work_left_running_ends_when_the_harness_is_gone() {
        let gone = [
            Event::Failed("gone".to_owned()),
            Event::SignedOut {
                reason: "expired".to_owned(),
                account: None,
            },
            Event::Rewound { turn: 1 },
        ];
        for event in gone {
            let mut session = left_working();
            session.hear(event);
            assert!(session.shells.is_empty());
            assert!(running(&session).is_empty());
            assert!(!session.background_running());
        }
    }

    /// A subagent its agent never said runs in the background, as in a turn replayed from history where subagents' endings were not kept, ends with its turn, and so does what it was doing.
    #[test]
    fn a_foreground_subagent_ends_with_its_turn() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(spawned("t1", None, "task"));
        session.hear(spawned("t1:g", Some("t1"), "scout"));
        session.hear(Event::Finished(None));
        assert!(running(&session).is_empty());
        assert!(!session.background_running());
    }

    /// A turn ending settles the calls of every reply, such as a late call filed under a call of an earlier turn, and a hand-over settles the calls of the reply it ends.
    #[test]
    fn ending_a_turn_settles_calls_of_earlier_replies() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(called("a", None, ToolState::Running));
        session.hear(called("a", None, ToolState::Done));
        session.hear(Event::Finished(None));
        session.hear(Event::Prompted {
            text: "Go on".to_owned(),
            files: Vec::new(),
            checkpoint: false,
            turn: 1,
            saved: None,
        });
        session.hear(Event::Said("On it".to_owned()));
        session.hear(called("a:late", Some("a"), ToolState::Running));
        assert_eq!(running(&session), ["a:late"]);
        session.hear(Event::Finished(None));
        assert!(running(&session).is_empty());

        session.hear(called("b", None, ToolState::Running));
        session.hear(Event::HandedOff {
            prompt: "Carry on".to_owned(),
            turn: "handoff-1".to_owned(),
        });
        assert!(running(&session).is_empty());
    }

    /// The end of a command the session never heard start still settles the call it names.
    #[test]
    fn an_unknown_command_ending_settles_its_call() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(called("s1", None, ToolState::Running));
        session.hear(command("job-7", Some("s1"), false));
        assert!(running(&session).is_empty());
    }

    /// What a background subagent's own foreground subagent is doing, two levels down, goes on past the end of the turn and a stop, and ends when the background subagent ends.
    #[test]
    fn work_nested_deep_in_a_background_subagent_outlasts_the_turn() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(spawned("back", None, "scout"));
        session.hear(Event::Subagent(pm_harness::Subagent {
            id: "back".to_owned(),
            call: "back".to_owned(),
            agent: "scout".to_owned(),
            label: "Look".to_owned(),
            model: None,
            background: true,
            state: pm_harness::SubagentState::Running,
            spent: None,
        }));
        session.hear(spawned("back:t", Some("back"), "task"));
        session.hear(called("back:t:g", Some("back:t"), ToolState::Running));
        session.hear(Event::Halted);
        session.hear(Event::Finished(None));
        assert_eq!(running(&session), ["back", "back:t", "back:t:g"]);

        session.hear(Event::Subagent(pm_harness::Subagent {
            id: "back".to_owned(),
            call: "back".to_owned(),
            agent: "scout".to_owned(),
            label: "Look".to_owned(),
            model: None,
            background: true,
            state: pm_harness::SubagentState::Finished,
            spent: None,
        }));
        assert!(running(&session).is_empty());
    }

    /// A subagent shows the model it asks on its row, and one that does not say shows nothing; what it showed stays once it has ended.
    #[test]
    fn a_subagent_shows_its_model() {
        use pm_harness::SubagentState::{Finished, Running};
        let told = |id: &str, model: Option<&str>, state| {
            Event::Subagent(pm_harness::Subagent {
                id: id.to_owned(),
                call: id.to_owned(),
                agent: "task".to_owned(),
                label: "Look".to_owned(),
                model: model.map(str::to_owned),
                background: false,
                state,
                spent: None,
            })
        };
        let mut session = Session::started("Test", 0, "Hello");
        for id in ["t1", "t2"] {
            session.hear(spawned(id, None, "task"));
        }
        session.hear(told("t1", Some("claude-haiku-4-5"), Running));
        session.hear(told("t2", None, Running));
        session.hear(told("t1", None, Finished));
        let shown: Vec<Option<&str>> = session
            .subagents()
            .into_iter()
            .map(|(_, _, tool)| tool.runs_as.as_deref())
            .collect();
        assert_eq!(shown, [Some("claude-haiku-4-5"), None]);
    }
    #[test]
    fn a_subagent_shows_its_running_cost() {
        use pm_harness::SubagentState::{Finished, Running};
        let told = |id: &str, cost: Option<Option<u64>>, state| {
            Event::Subagent(pm_harness::Subagent {
                id: id.to_owned(),
                call: id.to_owned(),
                agent: "task".to_owned(),
                label: "Look".to_owned(),
                model: None,
                background: false,
                state,
                spent: cost.map(|cost| pm_harness::SubagentSpend {
                    requests: 1,
                    cost,
                    ..pm_harness::SubagentSpend::default()
                }),
            })
        };
        let costs = |session: &Session| -> Vec<Option<u64>> {
            session
                .subagents()
                .into_iter()
                .map(|(_, _, tool)| tool.cost)
                .collect()
        };
        let mut session = Session::started("Test", 0, "Hello");
        for id in ["t1", "t2"] {
            session.hear(spawned(id, None, "task"));
        }
        session.hear(told("t1", None, Running));
        session.hear(told("t2", None, Running));
        assert_eq!(costs(&session), [None, None]);
        session.hear(told("t1", Some(Some(12_000)), Running));
        session.hear(told("t2", Some(None), Running));
        assert_eq!(costs(&session), [Some(12_000), None]);
        session.hear(told("t1", Some(Some(30_500)), Running));
        session.hear(told("t1", None, Running));
        assert_eq!(costs(&session), [Some(30_500), None]);
        session.hear(told("t1", Some(Some(41_000)), Finished));
        assert_eq!(costs(&session), [Some(41_000), None]);
    }

    /// A subagent that starts gives the call showing it the id it is stopped by, whether it is the call's only one, one of several or started by another subagent; ending takes the id away, and so does the agent going.
    #[test]
    fn a_running_subagent_can_be_stopped_by_its_id() {
        use pm_harness::SubagentState::{Running, Stopped};
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(spawned("t1", None, "scout"));
        session.hear(spawned("t2", None, "task"));
        session.hear(spawned("t2:1", Some("t2"), "scout"));
        session.hear(spawned("t2:2", Some("t2"), "scout"));
        session.hear(spawned("t2:2:s1", Some("t2:2"), "scout"));
        session.hear(announced("t1", "t1", Running));
        session.hear(announced("t2/1", "t2", Running));
        session.hear(announced("t2/2", "t2", Running));
        session.hear(announced("t2/2:s1", "t2:2:s1", Running));
        assert_eq!(
            stops(&session),
            [
                ("t1", "t1"),
                ("t2:1", "t2/1"),
                ("t2:2", "t2/2"),
                ("t2:2:s1", "t2/2:s1")
            ]
        );

        session.hear(announced("t2/1", "t2", Stopped));
        assert!(!stops(&session).iter().any(|(tool, _)| *tool == "t2:1"));

        session.hear(Event::Failed("gone".to_owned()));
        assert!(stops(&session).is_empty());
    }

    /// Stopping the turn ends the subagents of the foreground and leaves one running in the background at work, with its button.
    #[test]
    fn a_background_subagent_outlasts_a_stopped_turn() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(spawned("front", None, "scout"));
        session.hear(spawned("back", None, "scout"));
        session.hear(spawned("back:g", Some("back"), "scout"));
        session.hear(announced(
            "front",
            "front",
            pm_harness::SubagentState::Running,
        ));
        session.hear(Event::Subagent(pm_harness::Subagent {
            id: "back".to_owned(),
            call: "back".to_owned(),
            agent: "scout".to_owned(),
            label: "Look".to_owned(),
            model: None,
            background: true,
            state: pm_harness::SubagentState::Running,
            spent: None,
        }));

        session.hear(Event::Halted);
        session.hear(announced(
            "front",
            "front",
            pm_harness::SubagentState::Stopped,
        ));
        session.hear(Event::Finished(None));

        assert_eq!(stops(&session), [("back", "back")]);
        let running: Vec<&str> = session
            .subagents()
            .into_iter()
            .filter(|(_, _, tool)| tool.is_working_agent())
            .map(|(_, _, tool)| tool.id.as_str())
            .collect();
        assert!(running.contains(&"back") && running.contains(&"back:g"));
        assert!(!running.contains(&"front"));

        session.hear(Event::Rewound { turn: 0 });
        assert!(stops(&session).is_empty());
    }

    /// The chunks of one thinking block make one thought, and a new thinking block starts another.
    #[test]
    fn each_thinking_block_is_one_thought() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(Event::Started(pm_harness::Part::Thinking));
        session.hear(Event::Thought("The".to_owned()));
        session.hear(Event::Thought(" user".to_owned()));
        session.hear(Event::Started(pm_harness::Part::Thinking));
        session.hear(Event::Thought("Then".to_owned()));
        session.hear(Event::Started(pm_harness::Part::Text));
        session.hear(Event::Said("Hey!".to_owned()));
        let reply = session.messages.last().unwrap();
        let thoughts: Vec<&str> = reply
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Thought(thought) => Some(thought.text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(thoughts, ["The user", "Then"]);
        assert_eq!(reply.text, "Hey!");
    }

    /// Empty speech streamed between chunks of thought leaves the thought whole, as one step.
    #[test]
    fn empty_speech_does_not_split_a_thought() {
        let mut session = Session::started("Test", 0, "Hello");
        for chunk in ["The", " user", " says hello."] {
            session.hear(Event::Thought(chunk.to_owned()));
            session.hear(Event::Said(String::new()));
        }
        let reply = session.messages.last().unwrap();
        assert_eq!(reply.steps.len(), 1);
        assert!(reply.said.is_empty());
        assert!(
            matches!(&reply.steps[0], Step::Thought(thought) if thought.text == "The user says hello.")
        );
    }

    /// A tool server's sign-in page shows in the conversation with its address: as a note of its own between turns, and as a paragraph of the reply while the agent is writing one, which goes on in the same reply and ends normally.
    #[test]
    fn a_tool_sign_in_shows_its_address() {
        let address = "http://127.0.0.1:4567/authorize?state=x";
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(Event::Finished(None));
        let before = session.messages.len();
        session.hear(Event::ToolSignIn(address.to_owned()));
        assert_eq!(session.messages.len(), before + 1);
        let note = session.messages.last().unwrap();
        assert!(
            note.text.contains(address) && note.duration.is_some(),
            "{}",
            note.text
        );
        session.hear(Event::Prompted {
            text: "Go on".to_owned(),
            files: Vec::new(),
            checkpoint: false,
            turn: 1,
            saved: None,
        });
        session.hear(Event::Said("Working on it.".to_owned()));
        session.hear(Event::ToolSignIn(address.to_owned()));
        session.hear(Event::Said(" Done.".to_owned()));
        session.hear(Event::Finished(None));
        let reply = session.messages.last().unwrap();
        assert!(
            reply
                .text
                .starts_with("Working on it.\n\nA tool server asks you to sign in."),
            "{}",
            reply.text
        );
        assert!(reply.text.ends_with("Done."), "{}", reply.text);
        assert!(reply.duration.is_some());
        assert_eq!(session.status, Status::Idle);
    }

    /// Authentication failures stay out of the transcript and clear after login.
    #[test]
    fn signed_out_session_can_resume() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(Event::Prompted {
            text: "Hello".to_owned(),
            files: Vec::new(),
            checkpoint: false,
            turn: 0,
            saved: None,
        });
        let before = session.messages.len();
        session.hear(Event::SignedOut {
            reason: "OAuth session expired".to_owned(),
            account: Some("work@example.com".to_owned()),
        });
        assert_eq!(session.messages.len(), before);
        assert_eq!(
            session.signed_out.as_ref().unwrap().1.as_deref(),
            Some("work@example.com")
        );
        assert_ne!(session.status, Status::Working);
        session.hear(Event::SignedIn);
        assert!(session.signed_out.is_none());
        session.hear(Event::Prompted {
            text: "Hello again".to_owned(),
            files: Vec::new(),
            checkpoint: false,
            turn: 0,
            saved: None,
        });
        assert_eq!(session.status, Status::Working);
        session.hear(Event::Said("Reply".to_owned()));
        session.hear(Event::Finished(None));
        assert_eq!(session.messages.last().unwrap().text, "Reply");
        session.hear(Event::Finished(Some("Other error".to_owned())));
        assert!(
            session
                .messages
                .last()
                .unwrap()
                .text
                .contains("Something went wrong: Other error")
        );
    }

    /// The calls a script of the agent made are steps of their own, not subagents, while a call that starts a subagent still is one.
    #[test]
    fn script_calls_are_not_subagents() {
        let tool = |id: &str, parent: Option<&str>, agent: Option<&str>| {
            Event::Tool(pm_harness::Tool {
                id: id.to_owned(),
                title: Some(id.to_owned()),
                kind: None,
                state: Some(ToolState::Running),
                target: None,
                diff: None,
                output: None,
                parent: parent.map(str::to_owned),
                agent: agent.map(str::to_owned),
                worktree: None,
                terminal: None,
            })
        };
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(tool("s1", None, None));
        session.hear(tool("s1:1", Some("s1"), Some(crate::sample::SCRIPT_AGENT)));
        session.hear(tool("s1:2", Some("s1"), Some(crate::sample::SCRIPT_AGENT)));
        session.hear(tool("t1", None, Some("task")));
        let agents: Vec<&str> = session
            .subagents()
            .into_iter()
            .map(|(_, _, tool)| tool.id.as_str())
            .collect();
        assert_eq!(agents, ["t1"]);
    }

    /// A long-lived subagent an `agent_spawn` call started stays at work, with its button, after the call returns and its turn ends, and the call ends when the subagent is stopped.
    #[test]
    fn a_long_lived_subagent_stays_listed_until_stopped() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(spawned("s1", None, "tester"));
        let long_lived = |state| {
            Event::Subagent(pm_harness::Subagent {
                id: "s1".to_owned(),
                call: "s1".to_owned(),
                agent: "tester".to_owned(),
                label: "Test every change".to_owned(),
                model: None,
                background: true,
                state,
                spent: None,
            })
        };
        session.hear(long_lived(pm_harness::SubagentState::Running));
        session.hear(spawned("s1:r", Some("s1"), "tester"));
        session.hear(Event::Tool(pm_harness::Tool {
            id: "s1".to_owned(),
            title: None,
            kind: None,
            state: Some(ToolState::Done),
            target: None,
            diff: None,
            output: Some("tester".to_owned()),
            parent: None,
            agent: None,
            worktree: None,
            terminal: None,
        }));
        session.hear(Event::Finished(None));
        assert_eq!(stops(&session), [("s1", "s1")]);

        session.hear(long_lived(pm_harness::SubagentState::Stopped));
        assert!(stops(&session).is_empty());
        assert!(
            session
                .subagents()
                .into_iter()
                .all(|(_, _, tool)| tool.state == ToolState::Done)
        );
    }

    /// A move to a backup model and the rating of a prompt are noted beside the reply being written, which stays whole, and the slots the agent tells are offered in its model picker as `@name`.
    #[test]
    fn fallbacks_and_slots_are_heard() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(Event::Settings(vec![pm_harness::Setting {
            id: "model".to_owned(),
            category: "model".to_owned(),
            name: "Model".to_owned(),
            current: "opus".to_owned(),
            picks: Vec::new(),
        }]));
        session.hear(Event::Said("Working".to_owned()));
        session.hear(Event::ModelFallback {
            slot: "main".to_owned(),
            from: "opus".to_owned(),
            to: "openai/gpt-5".to_owned(),
            reason: "529 overloaded".to_owned(),
        });
        session.hear(Event::Said(" on".to_owned()));
        let last = session.messages.len() - 1;
        assert_eq!(session.messages[last].text, "Working on");
        assert_eq!(
            session.messages[last - 1].side,
            Some(Side::Fallback {
                slot: "main".to_owned(),
                from: "opus".to_owned(),
                to: "openai/gpt-5".to_owned(),
            })
        );
        let leg = |state: &str| pm_harness::FusionLeg {
            role: "solver".to_owned(),
            model: "claude-sonnet-5-5".to_owned(),
            state: state.to_owned(),
            note: None,
            effort: Some("medium".to_owned()),
        };
        let before = session.messages.len();
        session.hear(Event::Fusion {
            pattern: "single".to_owned(),
            legs: vec![leg("running")],
            rule: Some("standard.mid".to_owned()),
            level: Some("standard".to_owned()),
            sticky: false,
        });
        session.hear(Event::Fusion {
            pattern: "single".to_owned(),
            legs: vec![leg("done")],
            rule: Some("standard.mid".to_owned()),
            level: Some("standard".to_owned()),
            sticky: false,
        });
        assert_eq!(session.messages.len(), before + 1);
        let planned = session.messages.len() - 2;
        assert_eq!(
            session.messages[planned].side,
            Some(Side::Fusion {
                pattern: "single".to_owned(),
                legs: vec![leg("done")],
                rule: Some("standard.mid".to_owned()),
                level: Some("standard".to_owned()),
                sticky: false,
            })
        );
        session.hear(Event::Slots(vec![pm_harness::SlotInfo {
            name: "fast".to_owned(),
            model: Some("claude/haiku".to_owned()),
            backups: Vec::new(),
            resolved: Some("claude/haiku".to_owned()),
            source: pm_harness::SlotSource::User,
            inherited: false,
            recommended: None,
            providers: Vec::new(),
        }]));
        assert_eq!(session.settings[0].picks[0].value, "@fast");
        assert_eq!(
            session.settings[0].picks[0].description,
            "Uses claude/haiku"
        );
    }

    /// An answer on the side is noted beside the conversation, before the reply being written so that the reply stays whole, and a hand-over ends the reply that wrote it and marks where the new conversation's reply follows.
    #[test]
    fn asides_and_hand_overs_are_noted_beside_the_conversation() {
        let mut session = Session::started("Test", 0, "Hello");
        session.hear(Event::Said("Working on".to_owned()));
        session.hear(Event::Aside {
            question: "why?".to_owned(),
            answer: "because".to_owned(),
            failed: false,
        });
        session.hear(Event::Said(" it".to_owned()));
        let last = session.messages.len() - 1;
        assert_eq!(session.messages[last].text, "Working on it");
        assert_eq!(
            session.messages[last - 1].side,
            Some(Side::Aside {
                question: "why?".to_owned(),
                failed: false,
            })
        );
        assert_eq!(session.messages[last - 1].text, "because");

        session.hear(Event::HandedOff {
            prompt: "Carry on with the parser".to_owned(),
            turn: "handoff-1".to_owned(),
        });
        session.hear(Event::Said("On it".to_owned()));
        session.hear(Event::Finished(None));
        let last = session.messages.len() - 1;
        assert_eq!(session.messages[last].text, "On it");
        assert_eq!(session.messages[last - 1].side, Some(Side::HandedOff));
        assert_eq!(session.messages[last - 1].text, "Carry on with the parser");
        assert_eq!(session.messages[last - 2].text, "Working on it");
        assert!(session.messages[last - 2].duration.is_some());
        assert_eq!(session.status, Status::Idle);
    }
}
