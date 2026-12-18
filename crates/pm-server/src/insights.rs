//! How the sessions of a project went, worked out from their logs: what the agents did,
//! which commands keep failing, where an agent went round in circles, which instructions the
//! reader keeps typing again and which errors end turns, each with what to ask an agent so it
//! is fixed for good. Nothing here asks a model; every figure comes from the logs and the usage
//! ledger.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use pm_harness::{Event, Kind, ToolState};
use pm_protocol::{Finding, FindingSession, InsightsReport, KindTally, SessionCost};

/// How many times a command must fail, over every session, to be a finding.
const FAILING_TIMES: u32 = 3;

/// How many times in one turn the same command or the edits of one file must fail to count as going round in circles.
const RETRY_TIMES: u32 = 3;

/// How many sessions an instruction must be typed in to count as repeated.
const PROMPT_SESSIONS: usize = 3;

/// How long an instruction must be, in characters, to count; shorter ones are nudges such as "continue".
const PROMPT_LENGTH: usize = 24;

/// How many times a turn must end with the same error to be a finding.
const ERROR_TIMES: u32 = 2;

/// How many characters of evidence a finding quotes at most.
const QUOTE: usize = 200;

/// How many of the costliest sessions a report names.
const COSTLY: usize = 5;

/// How many sessions a finding names at most.
const NAMED: usize = 5;

/// One session as the analysis sees it.
pub(crate) struct Seen<'a> {
    /// Its number on the server.
    pub(crate) number: u64,
    /// What it is called.
    pub(crate) title: &'a str,
    /// What its agent did, in order.
    pub(crate) log: &'a [(u64, Event)],
}

/// One use of a tool, as the last of the events about it left it.
#[derive(Default)]
struct Use {
    /// What kind of tool it is.
    kind: Option<Kind>,
    /// How it ended.
    state: Option<ToolState>,
    /// The file, command or query it worked on.
    target: Option<String>,
    /// What it printed.
    output: Option<String>,
    /// Whether it was a subagent's.
    nested: bool,
}

/// One turn of a session: the reader's words and the tools the agent used in it, in order.
#[derive(Default)]
struct Turn {
    /// What the reader wrote, when the log still holds it.
    prompt: Option<String>,
    /// The tools used, in the order they started.
    uses: Vec<Use>,
    /// Why the turn failed, when it ended with an error.
    error: Option<String>,
}

/// The turns of `log`, each with the final state of every tool used in it.
fn turns(log: &[(u64, Event)]) -> Vec<Turn> {
    let mut turns: Vec<Turn> = vec![Turn::default()];
    let mut places: HashMap<String, (usize, usize)> = HashMap::new();
    for (_, event) in log {
        match event {
            Event::Prompted { text, .. } => turns.push(Turn {
                prompt: (!text.trim().is_empty()).then(|| text.clone()),
                ..Turn::default()
            }),
            Event::Tool(tool) => {
                let at = turns.len() - 1;
                let (turn, index) = *places.entry(tool.id.clone()).or_insert_with(|| {
                    turns[at].uses.push(Use::default());
                    (at, turns[at].uses.len() - 1)
                });
                let held = &mut turns[turn].uses[index];
                held.kind = tool.kind.or(held.kind);
                held.state = tool.state.or(held.state);
                if tool.target.is_some() {
                    held.target.clone_from(&tool.target);
                }
                if tool.output.is_some() {
                    held.output.clone_from(&tool.output);
                }
                held.nested |= tool.parent.is_some();
            }
            Event::Finished(Some(reason)) => {
                if let Some(turn) = turns.last_mut() {
                    turn.error = Some(reason.clone());
                }
            }
            _ => {}
        }
    }
    turns.retain(|turn| turn.prompt.is_some() || !turn.uses.is_empty() || turn.error.is_some());
    turns
}

/// The name a kind of tool goes by in a report.
fn kind_name(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::Read) => "read",
        Some(Kind::Edit) => "edit",
        Some(Kind::Search) => "search",
        Some(Kind::Execute) => "execute",
        Some(Kind::Fetch) => "fetch",
        _ => "other",
    }
}

/// `target` without the note the agent's harness adds after it in brackets, such as why an
/// edit was turned down, so the same file or command is one target however it went.
fn bare_target(target: &str) -> &str {
    target.split(" [").next().unwrap_or(target).trim()
}

/// The program and first word of a command line, which tell runs of the same command apart
/// from runs of others: setting variables, changing folder and `&&` before it left out, so
/// `cd crates && CARGO_TARGET_DIR=build cargo test -p x` is `cargo test`.
fn command_key(command: &str) -> Option<String> {
    let last = command.rsplit("&&").next().unwrap_or(command);
    let words: Vec<&str> = last
        .split_whitespace()
        .skip_while(|word| word.contains('=') && !word.starts_with('-'))
        .collect();
    let program = *words.first()?;
    if program == "cd" {
        return None;
    }
    let program = program.rsplit('/').next().unwrap_or(program);
    match words.get(1).filter(|word| !word.starts_with('-')) {
        Some(sub) => Some(format!("{program} {sub}")),
        None => Some(program.to_owned()),
    }
}

/// `text` on one line, cut to [`QUOTE`] characters.
fn quoted(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(QUOTE) {
        Some((cut, _)) => format!("{}…", &flat[..cut]),
        None => flat,
    }
}

/// The line of `output` that says best why a command failed: the first that speaks of an
/// error, else its last line.
fn error_line(output: &str) -> String {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let said = lines
        .iter()
        .find(|line| {
            let lower = line.to_lowercase();
            lower.contains("error") || lower.contains("failed") || lower.contains("not found")
        })
        .or(lines.last());
    said.map(|line| quoted(line)).unwrap_or_default()
}

/// `words` with case and spacing evened out, so the same instruction typed twice matches.
fn even(words: &str) -> String {
    words
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// How pressing a finding seen `times` times over `sessions` sessions is.
fn severity(times: u32, sessions: usize) -> u8 {
    match (times, sessions) {
        (times, sessions) if times >= 10 || sessions >= 5 => 3,
        (times, sessions) if times >= 5 || sessions >= 3 => 2,
        _ => 1,
    }
}

/// How many times something was seen in each session, by session number.
type Counts = BTreeMap<u64, u32>;

/// The sessions of `counts` named for a finding, the most affected first.
fn named(counts: &Counts, titles: &HashMap<u64, &str>) -> Vec<FindingSession> {
    let mut sessions: Vec<FindingSession> = counts
        .iter()
        .map(|(number, count)| FindingSession {
            session: *number,
            title: titles.get(number).copied().unwrap_or_default().to_owned(),
            count: *count,
        })
        .collect();
    sessions.sort_by(|a, b| b.count.cmp(&a.count).then(b.session.cmp(&a.session)));
    sessions.truncate(NAMED);
    sessions
}

/// Works out how `sessions` went; `costs` holds what each cost, by number, when known.
pub(crate) fn analyse(sessions: &[Seen<'_>], costs: &HashMap<u64, u64>) -> InsightsReport {
    let titles: HashMap<u64, &str> = sessions
        .iter()
        .map(|seen| (seen.number, seen.title))
        .collect();
    let mut report = InsightsReport {
        sessions: sessions.len() as u32,
        ..InsightsReport::default()
    };
    let mut kinds: BTreeMap<&'static str, (u32, u32)> = BTreeMap::new();
    let mut failing: BTreeMap<String, (Counts, String)> = BTreeMap::new();
    let mut retries: BTreeMap<String, Counts> = BTreeMap::new();
    let mut prompts: BTreeMap<String, (Counts, String)> = BTreeMap::new();
    let mut errors: BTreeMap<String, Counts> = BTreeMap::new();
    let mut costly = Vec::new();
    for seen in sessions {
        let turns = turns(seen.log);
        let prompted = turns.iter().filter(|turn| turn.prompt.is_some()).count() as u32;
        report.turns += prompted;
        if let Some(cost) = costs.get(&seen.number).filter(|cost| **cost > 0) {
            costly.push(SessionCost {
                session: seen.number,
                title: seen.title.to_owned(),
                cost: *cost,
                turns: prompted,
            });
        }
        for turn in &turns {
            if let Some(prompt) = &turn.prompt
                && prompt.chars().count() >= PROMPT_LENGTH
            {
                let entry = prompts.entry(even(prompt)).or_default();
                *entry.0.entry(seen.number).or_default() += 1;
                entry.1.clone_from(prompt);
            }
            if let Some(error) = &turn.error {
                *errors
                    .entry(quoted(error.lines().next().unwrap_or(error)))
                    .or_default()
                    .entry(seen.number)
                    .or_default() += 1;
            }
            let mut repeated: HashMap<(&'static str, &str), u32> = HashMap::new();
            for used in &turn.uses {
                let failed = used.state == Some(ToolState::Failed);
                report.tools += 1;
                report.failed += u32::from(failed);
                let tally = kinds.entry(kind_name(used.kind)).or_default();
                tally.0 += 1;
                tally.1 += u32::from(failed);
                let target = bare_target(used.target.as_deref().unwrap_or_default());
                let refused = used
                    .output
                    .as_deref()
                    .is_some_and(|output| output.trim_start().starts_with("Not run"));
                if matches!(used.kind, Some(Kind::Execute))
                    && failed
                    && !refused
                    && let Some(key) = command_key(target)
                {
                    let entry = failing.entry(key).or_default();
                    *entry.0.entry(seen.number).or_default() += 1;
                    if let Some(output) = &used.output {
                        entry.1 = error_line(output);
                    }
                }
                if matches!(used.kind, Some(Kind::Execute | Kind::Edit))
                    && failed
                    && !used.nested
                    && !target.is_empty()
                {
                    *repeated.entry((kind_name(used.kind), target)).or_default() += 1;
                }
            }
            for ((kind, target), times) in repeated {
                if times >= RETRY_TIMES {
                    let what = match kind {
                        "execute" => command_key(target).unwrap_or_else(|| quoted(target)),
                        _ => quoted(target),
                    };
                    *retries
                        .entry(format!("{kind}:{what}"))
                        .or_default()
                        .entry(seen.number)
                        .or_default() += 1;
                }
            }
        }
    }
    let mut findings = Vec::new();
    for (key, (counts, last)) in failing {
        let times: u32 = counts.values().sum();
        if times < FAILING_TIMES && counts.len() < 2 {
            continue;
        }
        findings.push(Finding {
            kind: "failing_command".to_owned(),
            severity: severity(times, counts.len()),
            title: format!(
                "`{key}` failed {times} times in {} session{}",
                counts.len(),
                if counts.len() == 1 { "" } else { "s" }
            ),
            detail: last.clone(),
            sessions: named(&counts, &titles),
            prompt: format!(
                "Agents in this project keep failing to run `{key}` ({times} failures across {} sessions). The last failure said: {last}\n\nFind out why it fails here. Fix the cause if it is in the project; otherwise write down in AGENTS.md how to run it so it works, so later sessions get it right the first time.",
                counts.len()
            ),
        });
    }
    for (key, counts) in retries {
        let (kind, what) = key.split_once(':').unwrap_or(("", key.as_str()));
        let step = if kind == "edit" {
            format!("Edits of `{what}`")
        } else {
            format!("`{what}`")
        };
        let times = counts.len();
        findings.push(Finding {
            kind: "retries".to_owned(),
            severity: severity(counts.values().sum(), times),
            title: format!(
                "{step} failed {RETRY_TIMES} or more times in one turn, in {times} session{}",
                if times == 1 { "" } else { "s" }
            ),
            detail: "Failing at one step again and again usually means the agent is missing a fact about the project.".to_owned(),
            sessions: named(&counts, &titles),
            prompt: format!(
                "In earlier sessions, {} kept failing within a single turn before the agent got past it. Look at why that step is hard to get right in this project, and add what an agent needs to know to AGENTS.md, or fix what makes it fragile.",
                step.to_lowercase()
            ),
        });
    }
    for (_, (counts, words)) in prompts {
        if counts.len() < PROMPT_SESSIONS {
            continue;
        }
        let quote = quoted(&words);
        findings.push(Finding {
            kind: "repeated_prompt".to_owned(),
            severity: severity(counts.values().sum(), counts.len()),
            title: format!("You typed the same instruction in {} sessions", counts.len()),
            detail: quote.clone(),
            sessions: named(&counts, &titles),
            prompt: format!(
                "I keep giving agents this same instruction in new sessions:\n\n{words}\n\nMake it part of the project so I never have to say it again: a rule in AGENTS.md if it is a standing rule, or a skill if it is a procedure. Show me what you wrote."
            ),
        });
    }
    for (error, counts) in errors {
        let times: u32 = counts.values().sum();
        if times < ERROR_TIMES {
            continue;
        }
        findings.push(Finding {
            kind: "turn_errors".to_owned(),
            severity: severity(times, counts.len()),
            title: format!("{times} turns ended with the same error"),
            detail: error.clone(),
            sessions: named(&counts, &titles),
            prompt: format!(
                "Turns in this project keep ending with this error: {error}\n\nFind what causes it and fix it, or tell me what I need to change in my setup."
            ),
        });
    }
    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| b.sessions.len().cmp(&a.sessions.len()))
    });
    report.findings = findings;
    let mut kinds: Vec<KindTally> = kinds
        .into_iter()
        .map(|(kind, (calls, failed))| KindTally {
            kind: kind.to_owned(),
            calls,
            failed,
        })
        .collect();
    kinds.sort_by_key(|kind| std::cmp::Reverse(kind.calls));
    report.kinds = kinds;
    report.cost = (!costly.is_empty()).then(|| costly.iter().map(|session| session.cost).sum());
    costly.sort_by_key(|session| std::cmp::Reverse(session.cost));
    costly.truncate(COSTLY);
    report.costly = costly;
    report
}

/// The folder `path` names, without a slash at its end, so two spellings of one folder match.
fn folder_key(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('/').to_owned()
}

/// The answer to an `insights` request for the project in `folder`: how the sessions the
/// server holds of it went.
pub(crate) fn answer(core: &crate::core::Core, folder: &Path) -> pm_protocol::Response {
    let wanted = folder_key(folder);
    let costs: HashMap<u64, u64> = crate::ledger::asked(core, 366)
        .sessions
        .into_iter()
        .filter_map(|session| session.totals.cost.map(|cost| (session.session, cost)))
        .collect();
    let report = core
        .sessions
        .lock()
        .map(|sessions| {
            let mut numbers: Vec<&u64> = sessions
                .iter()
                .filter(|(_, session)| {
                    folder_key(&crate::handler::place(&session.meta.repository)) == wanted
                })
                .map(|(number, _)| number)
                .collect();
            numbers.sort();
            let seen: Vec<Seen<'_>> = numbers
                .into_iter()
                .map(|number| {
                    let session = &sessions[number];
                    Seen {
                        number: *number,
                        title: &session.meta.title,
                        log: &session.log,
                    }
                })
                .collect();
            analyse(&seen, &costs)
        })
        .unwrap_or_default();
    pm_protocol::Response::Insights { report }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pm_harness::Tool;

    /// A tool event: one use of a tool of `kind` on `target`, ending as `state`, printing `output`.
    fn tool(id: &str, kind: Kind, target: &str, state: ToolState, output: Option<&str>) -> Event {
        Event::Tool(Tool {
            id: id.to_owned(),
            title: None,
            kind: Some(kind),
            state: Some(state),
            target: Some(target.to_owned()),
            diff: None,
            output: output.map(str::to_owned),
            parent: None,
            agent: None,
            worktree: None,
        })
    }

    /// The reader handing the agent a turn with `text`.
    fn prompted(text: &str) -> Event {
        Event::Prompted {
            text: text.to_owned(),
            files: Vec::new(),
            checkpoint: false,
            turn: 0,
            saved: None,
        }
    }

    /// `events` numbered from one, as a session's log holds them.
    fn log(events: Vec<Event>) -> Vec<(u64, Event)> {
        events
            .into_iter()
            .enumerate()
            .map(|(at, event)| (at as u64 + 1, event))
            .collect()
    }

    /// The key of a command leaves out the folder change and the variables set before it.
    #[test]
    fn commands_are_known_by_program_and_verb() {
        assert_eq!(
            command_key("cd crates && CARGO_TARGET_DIR=build cargo test -p x").as_deref(),
            Some("cargo test")
        );
        assert_eq!(command_key("/usr/bin/make -j4").as_deref(), Some("make"));
        assert_eq!(command_key("cd somewhere"), None);
    }

    /// A command failing across sessions, an edit made again and again in one turn, the same
    /// instruction typed in three sessions and the same error ending two turns are each found,
    /// and the totals count every turn and tool.
    #[test]
    fn finds_what_keeps_going_wrong() {
        let rule = "Always run make lint before you say you are done with a change";
        let first = log(vec![
            prompted(rule),
            tool(
                "a",
                Kind::Execute,
                "cargo test -p core",
                ToolState::Failed,
                Some("Compiling\nerror: linker `cc` not found\n"),
            ),
            tool(
                "b",
                Kind::Edit,
                "src/lib.rs [will be rejected: stale]",
                ToolState::Failed,
                None,
            ),
            tool("c", Kind::Edit, "src/lib.rs", ToolState::Failed, None),
            tool("d", Kind::Edit, "src/lib.rs", ToolState::Failed, None),
            Event::Finished(Some("the model is overloaded".to_owned())),
        ]);
        let second = log(vec![
            prompted(rule),
            tool(
                "a",
                Kind::Execute,
                "CARGO_TARGET_DIR=build cargo test",
                ToolState::Failed,
                Some("error: linker `cc` not found"),
            ),
            Event::Finished(Some("the model is overloaded".to_owned())),
        ]);
        let third = log(vec![
            prompted(&rule.to_uppercase()),
            tool("a", Kind::Read, "README.md", ToolState::Done, None),
        ]);
        let sessions = [
            Seen {
                number: 1,
                title: "One",
                log: &first,
            },
            Seen {
                number: 2,
                title: "Two",
                log: &second,
            },
            Seen {
                number: 3,
                title: "Three",
                log: &third,
            },
        ];
        let costs = HashMap::from([(1, 2_000_000), (2, 500_000)]);
        let report = analyse(&sessions, &costs);
        assert_eq!(
            (report.sessions, report.turns, report.tools, report.failed),
            (3, 3, 6, 5)
        );
        assert_eq!(report.cost, Some(2_500_000));
        assert_eq!(report.costly[0].session, 1);
        let kinds: Vec<&str> = report
            .findings
            .iter()
            .map(|finding| finding.kind.as_str())
            .collect();
        for kind in [
            "failing_command",
            "retries",
            "repeated_prompt",
            "turn_errors",
        ] {
            assert!(kinds.contains(&kind), "{kind} missing from {kinds:?}");
        }
        let failing = report
            .findings
            .iter()
            .find(|finding| finding.kind == "failing_command")
            .unwrap();
        assert_eq!(failing.title, "`cargo test` failed 2 times in 2 sessions");
        assert_eq!(failing.detail, "error: linker `cc` not found");
        let retries = report
            .findings
            .iter()
            .find(|finding| finding.kind == "retries")
            .unwrap();
        assert!(retries.title.contains("`src/lib.rs`"), "{}", retries.title);
    }
}
