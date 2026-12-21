//! The tools agents call against a page, which are `hermit-agent`'s, driven over the helper's own pages.
//!
//! The window sends [`Request::Tool`](pm_browser::wire::Request::Tool) and
//! waits for [`Event::ToolDone`](pm_browser::wire::Event::ToolDone). The
//! helper keeps one long-lived [`ToolSet`] over [`Pages`], on a small runtime
//! of its own: a call is mapped to the tool's name there, pinned to the page
//! the window named, run for its session and answered. What the pages emit on
//! their DevTools channel is fed to the tools by [`heard`] and [`answered`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use hermit_agent::{Answer, Caller as AgentCaller, HostFeed, Step, ToolOptions, ToolSet};
use pm_browser::wire::{Caller, RecordedStep, ToolResult, WINDOW_SESSION};
use serde_json::{Map, Value, json};
use tokio::runtime::{Builder, Runtime};

use crate::agent_pages::Pages;
use crate::cdp::Outcome;
use crate::control::Reporter;
use crate::dispatch::Dispatcher;

/// The events that make up a page's console.
const CONSOLE_EVENTS: [&str; 3] = [
    "Runtime.consoleAPICalled",
    "Runtime.exceptionThrown",
    "Log.entryAdded",
];

/// The most console events kept for each page.
const MOST_EARLY: usize = 200;

/// The console events of each page, kept for the tools.
static EARLY: LazyLock<Mutex<HashMap<u32, VecDeque<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The most characters of a tool's text that are given back.
const MOST_TEXT: usize = 20_000;

/// What the helper installed for the tools.
struct Agent {
    /// The tools, bound to the helper's pages.
    tools: ToolSet,
    /// Where what the pages emit goes.
    feed: HostFeed,
    /// Runs the tools.
    runtime: Runtime,
    /// Where pictures of agents are saved.
    pictures: PathBuf,
    /// The pages a tool has run on, whose emulation follows the pane.
    touched: Mutex<HashSet<u32>>,
}

/// The tools, once the helper installed them.
static AGENT: OnceLock<Agent> = OnceLock::new();

/// Installs the tools over the helper's pages; later calls change nothing.
///
/// Recordings and saved scripts live in folders of `profile`, pictures in `pictures`.
pub fn install(
    dispatcher: Arc<Dispatcher>,
    reporter: Reporter,
    pictures: PathBuf,
    profile: &std::path::Path,
) {
    let runtime = match Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("pandemonium-browser: the agent tools cannot start: {error}");
            return;
        }
    };
    let options = ToolOptions {
        recordings_dir: Some(profile.join("recordings")),
        recipes_dir: Some(profile.join("recipes")),
        ..ToolOptions::default()
    };
    let (tools, feed) = {
        let _inside = runtime.enter();
        ToolSet::hosted(
            Arc::new(Pages {
                dispatcher,
                reporter,
            }),
            options,
        )
    };
    let _ = AGENT.set(Agent {
        tools,
        feed,
        runtime,
        pictures,
        touched: Mutex::new(HashSet::new()),
    });
}

/// The tool's name in the tools: without the prefix, and the few that are named otherwise.
fn tool_name(tool: &str) -> &str {
    match tool {
        "browser_select_option" => "select",
        "browser_press_key" => "press",
        "browser_get_bounding_box" => "bounding_box",
        "browser_wait" => "wait_for",
        other => other.strip_prefix("browser_").unwrap_or(other),
    }
}

/// The arguments the agent gave as an object, pinned to `page`; anything but an object counts as no arguments.
fn pinned(arguments: &str, page: u32) -> Value {
    let mut given = match serde_json::from_str::<Value>(arguments) {
        Ok(Value::Object(given)) => given,
        _ => Map::new(),
    };
    given.insert("tab".to_string(), json!(page.to_string()));
    Value::Object(given)
}

/// The agent session the window's `caller` names.
fn session_of(caller: &Caller) -> AgentCaller {
    AgentCaller {
        session: caller.session.clone(),
        name: caller.name.clone(),
    }
}

/// The step the recording kept, as the window knows it, under the tool name the agent used.
fn step_of(step: Step, tool: Option<&str>) -> RecordedStep {
    RecordedStep {
        folder: step.folder,
        index: step.index,
        tool: tool.map_or(step.tool, str::to_string),
        arguments: step.arguments,
        ok: step.ok,
        text: step.text,
        at: step.at,
        page: step.page.parse().unwrap_or_default(),
        url: step.url,
        picture: step.picture,
        session: step.session,
        session_name: step.session_name,
    }
}

/// Text cut to at most [`MOST_TEXT`] characters, with a mark where it was cut.
fn cut(text: &str) -> String {
    if text.chars().count() <= MOST_TEXT {
        return text.to_string();
    }
    let kept: String = text.chars().take(MOST_TEXT).collect();
    format!("{kept}\n[cut]")
}

/// Saves a picture a tool took for `page` and gives where it went.
fn save_picture(agent: &Agent, page: u32, png: &[u8]) -> Option<String> {
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis();
    std::fs::create_dir_all(&agent.pictures).ok()?;
    let path = agent.pictures.join(format!("agent-{page}-{at}.png"));
    std::fs::write(&path, png).ok()?;
    Some(path.to_string_lossy().into_owned())
}

/// The text of a tool answer without the markers that fence page content, nor the token count after them, nor the blank lines around.
fn unfenced(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    if lines
        .last()
        .is_some_and(|last| last.starts_with("[~") && last.ends_with("tokens]"))
    {
        lines.pop();
    }
    if lines
        .last()
        .is_some_and(|last| last.starts_with("[/UNTRUSTED"))
    {
        lines.pop();
    }
    if lines
        .first()
        .is_some_and(|first| first.starts_with("[UNTRUSTED"))
    {
        lines.remove(0);
    }
    lines.join("\n").trim().to_string()
}

/// The window's answer to call `call` made of `answer`; `window` says the window asked for it itself, which gets the bare text rather than the fenced one.
fn result_of(
    agent: &Agent,
    call: u64,
    page: u32,
    tool: &str,
    window: bool,
    answer: Answer,
) -> ToolResult {
    let text = if window {
        unfenced(&answer.text)
    } else {
        answer.text.clone()
    };
    ToolResult {
        call,
        ok: answer.ok,
        text: cut(&text),
        image: answer.image.and_then(|png| save_picture(agent, page, &png)),
        step: answer.step.map(|step| step_of(step, Some(tool))),
    }
}

/// Runs the tool `tool` with the JSON `arguments` on `page` for the agent session `caller`, and hands the window's answer to `done` when it ends.
pub fn run(
    page: u32,
    call: u64,
    tool: String,
    arguments: String,
    caller: Caller,
    done: impl FnOnce(ToolResult) + Send + 'static,
) {
    let Some(agent) = AGENT.get() else {
        done(crate::tools::failure(
            call,
            "the agent tools are not running",
        ));
        return;
    };
    if let Ok(mut touched) = agent.touched.lock() {
        touched.insert(page);
    }
    let window = caller.session == WINDOW_SESSION;
    agent.runtime.spawn(async move {
        let answer = agent
            .tools
            .run_as(
                &session_of(&caller),
                tool_name(&tool),
                pinned(&arguments, page),
            )
            .await;
        done(result_of(agent, call, page, &tool, window, answer));
    });
}

/// A call the window answered itself, which a recording keeps.
pub struct Recorded {
    /// The caller's number for the call.
    pub call: u64,
    /// The tool.
    pub tool: String,
    /// What the agent gave it, as JSON text.
    pub arguments: String,
    /// Whether it worked.
    pub ok: bool,
    /// What it answered.
    pub text: String,
}

/// Keeps `kept` in the recording of the session `caller`, with a picture of `page`, and hands the step to `done`; nothing is handed over when the session is not recorded.
pub fn record(
    page: u32,
    kept: Recorded,
    caller: &Caller,
    done: impl FnOnce(ToolResult) + Send + 'static,
) {
    let Some(agent) = AGENT.get() else {
        return;
    };
    let caller = session_of(caller);
    agent.runtime.spawn(async move {
        let step = agent
            .tools
            .record_external(
                &caller,
                &page.to_string(),
                &kept.tool,
                &kept.arguments,
                kept.ok,
                &kept.text,
            )
            .await;
        if let Some(step) = step {
            done(ToolResult {
                call: kept.call,
                ok: kept.ok,
                text: kept.text,
                image: None,
                step: Some(step_of(step, None)),
            });
        }
    });
}

/// Hands a DevTools message of `page`, an event named `method`, to the tools; console events are also kept for the tools to be told when they start listening.
pub fn heard(page: u32, method: &str, message: &[u8]) {
    let (Some(agent), Ok(text)) = (AGENT.get(), std::str::from_utf8(message)) else {
        return;
    };
    if CONSOLE_EVENTS.contains(&method) {
        let mut early = EARLY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let kept = early.entry(page).or_default();
        if kept.len() == MOST_EARLY {
            kept.pop_front();
        }
        kept.push_back(text.to_string());
    }
    agent.feed.page_message(&page.to_string(), text);
}

/// Hands the tools the answer to their command `command`, of the method `method`, for `page`; when they turned the console on, they are told what it wrote before.
pub fn answered(page: &str, command: u64, method: &str, outcome: &Outcome) {
    let Some(agent) = AGENT.get() else {
        return;
    };
    let message = match outcome {
        Ok(result) => json!({ "id": command, "result": result }),
        Err(text) => json!({ "id": command, "error": { "code": -32000, "message": text } }),
    };
    agent.feed.page_message(page, &message.to_string());
    if method == "Runtime.enable" {
        let early = EARLY
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&page.parse().unwrap_or_default())
            .cloned()
            .unwrap_or_default();
        for text in early {
            agent.feed.page_message(page, &text);
        }
    }
}

/// Lets the tools attach to `page`, which was just created, so what it logs and requests is kept from the start.
pub fn opened(page: u32) {
    if let Some(agent) = AGENT.get() {
        agent.runtime.spawn(async move {
            let _ = agent.tools.browser().page(Some(&page.to_string())).await;
        });
    }
}

/// Forgets `page`, which closed.
pub fn closed(page: u32) {
    let Some(agent) = AGENT.get() else {
        return;
    };
    let id = page.to_string();
    agent.tools.forget_page(&id);
    EARLY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(&page);
    agent.feed.page_closed(&id);
    if let Ok(mut touched) = agent.touched.lock() {
        touched.remove(&page);
    }
}

/// Sends what the tools emulate on `page` to it again after the pane was resized, which drops the size.
pub fn resized(page: u32) {
    let Some(agent) = AGENT.get() else {
        return;
    };
    let known = agent
        .touched
        .lock()
        .is_ok_and(|touched| touched.contains(&page));
    if known {
        agent.runtime.spawn(async move {
            agent.tools.reapply_emulation(&page.to_string()).await;
        });
    }
}

/// Checks an address `page` is about to navigate to against the origins agents may go to; gives the refusal, or nothing when it may go on.
#[must_use]
pub fn guard(page: u32, url: &str, subframe: bool) -> Option<String> {
    AGENT
        .get()?
        .tools
        .guard_navigation(&page.to_string(), url, subframe)
}

/// Whether a tool of an agent runs on `page` now.
#[must_use]
pub fn busy(page: u32) -> bool {
    AGENT
        .get()
        .is_some_and(|agent| agent.tools.busy(&page.to_string()))
}

/// Sets which origins agents may take a page to.
pub fn set_origins(restrict: bool, origins: Vec<String>) {
    if let Some(agent) = AGENT.get() {
        agent.tools.set_origins(restrict, origins);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tools that are named otherwise are mapped and the rest lose the prefix.
    #[test]
    fn names_map() {
        assert_eq!(tool_name("browser_select_option"), "select");
        assert_eq!(tool_name("browser_press_key"), "press");
        assert_eq!(tool_name("browser_get_bounding_box"), "bounding_box");
        assert_eq!(tool_name("browser_wait"), "wait_for");
        assert_eq!(tool_name("browser_click"), "click");
    }

    /// Arguments that are not an object count as none, and the page is pinned over any tab given.
    #[test]
    fn arguments_are_pinned() {
        assert_eq!(pinned("nonsense", 4), json!({"tab": "4"}));
        assert_eq!(
            pinned("{\"tab\": 9, \"a\": 1}", 4),
            json!({"tab": "4", "a": 1})
        );
    }
}
