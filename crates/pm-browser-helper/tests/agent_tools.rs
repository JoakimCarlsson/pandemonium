//! The agent tools, one short run per family, against the real helper binary.

mod support;

use pm_browser::View;
use pm_browser::wire::{Caller, ToolResult};
use serde_json::{Value, json};
use support::{Fixtures, Pages, Session};

/// The page: a button that titles the page, a field, and a link to another page.
const PAGE: &str = "<title>start</title><body>\
<button id='go' onclick=\"document.title='clicked'\">Go</button>\
<input id='name' value=''>\
<a href='/next'>next page</a>\
<script>console.log('hello console'); fetch('/data')</script>";

/// Runs the tool `tool` with `arguments` on `view` as call `call` and waits for its answer.
fn run(view: &View, call: u64, tool: &str, arguments: &Value) -> ToolResult {
    let caller = Caller {
        session: "s".to_string(),
        name: "smoke".to_string(),
    };
    view.tool(call, tool, &arguments.to_string(), &caller);
    let mut answer = None;
    support::wait(tool, || {
        answer = view
            .take_tool_results()
            .into_iter()
            .find(|result| result.call == call);
        answer.is_some()
    });
    answer.expect("answered")
}

/// Starts a session with [`PAGE`] open.
fn open(name: &str) -> (Fixtures, Session, support::Page) {
    let fixtures = Fixtures::serve(Pages::from([
        ("/".to_string(), PAGE.to_string()),
        ("/next".to_string(), "<title>next</title>next".to_string()),
    ]));
    let session = Session::start(name);
    let page = session.open(&fixtures.url("/"));
    page.wait_title("start");
    (fixtures, session, page)
}

/// Reading tools: the snapshot lists the controls, evaluating answers JSON, and the console and the network tell what the page did.
#[test]
fn reading_tools() {
    let (_fixtures, _session, page) = open("agent-read");
    let snapshot = run(&page.view, 1, "browser_snapshot", &json!({}));
    assert!(snapshot.ok, "{}", snapshot.text);
    assert!(snapshot.text.contains("Go"), "{}", snapshot.text);
    let evaluated = run(
        &page.view,
        2,
        "browser_evaluate",
        &json!({"expression": "1 + 1"}),
    );
    assert!(
        evaluated.ok && evaluated.text.contains('2'),
        "{}",
        evaluated.text
    );
    let shot = run(&page.view, 3, "browser_screenshot", &json!({}));
    assert!(shot.ok && shot.image.is_some());
    let fetched = run(
        &page.view,
        5,
        "browser_evaluate",
        &json!({"expression": "fetch('/data').then(r => r.status)"}),
    );
    assert!(fetched.text.contains("200"), "{}", fetched.text);
    let network = run(&page.view, 4, "browser_network", &json!({}));
    assert!(network.text.contains("/data"), "{}", network.text);
    let console = run(&page.view, 6, "browser_console", &json!({}));
    assert!(console.text.contains("hello console"), "{}", console.text);
}

/// Acting tools change the page: a click runs its handler and typing fills a field.
#[test]
fn acting_tools() {
    let (_fixtures, _session, page) = open("agent-act");
    let clicked = run(&page.view, 1, "browser_click", &json!({"selector": "#go"}));
    assert!(clicked.ok, "{}", clicked.text);
    page.wait_title("clicked");
    let typed = run(
        &page.view,
        2,
        "browser_type",
        &json!({"selector": "#name", "text": "pat"}),
    );
    assert!(typed.ok, "{}", typed.text);
    let value = run(
        &page.view,
        3,
        "browser_evaluate",
        &json!({"expression": "document.querySelector('#name').value"}),
    );
    assert!(value.text.contains("pat"), "{}", value.text);
}

/// Navigation tools move the page, and an unknown tool fails.
#[test]
fn navigation_tools() {
    let (fixtures, _session, page) = open("agent-nav");
    let moved = run(
        &page.view,
        1,
        "browser_navigate",
        &json!({"url": fixtures.url("/next")}),
    );
    assert!(moved.ok, "{}", moved.text);
    page.wait_title("next");
    let back = run(&page.view, 2, "browser_back", &json!({}));
    assert!(back.ok, "{}", back.text);
    let unknown = run(&page.view, 3, "browser_nothing", &json!({}));
    assert!(!unknown.ok);
}

/// The page of the pointer tests: a box that titles the page when hovered and a pair of boxes that title it when a drag ends on the second.
const POINTER_PAGE: &str = "<title>pointer</title><body style='margin:0'>\
<div id='hover' style='width:100px;height:60px' onmouseover=\"document.title='hovered'\">hover</div>\
<div id='from' style='width:100px;height:60px;background:#ccc' onmousedown=\"window.down=1\">from</div>\
<div id='to' style='width:100px;height:60px;background:#999' onmouseup=\"if(window.down){document.title='dragged'}\">to</div>";

/// Starts a session with [`POINTER_PAGE`] open.
fn open_pointer(name: &str) -> (Fixtures, Session, support::Page) {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), POINTER_PAGE.to_string())]));
    let session = Session::start(name);
    let page = session.open(&fixtures.url("/"));
    page.wait_title("pointer");
    (fixtures, session, page)
}

/// Hovering reaches the page's handlers, and dragging presses at one end and lets go at the other.
#[test]
fn hover_and_drag_tools() {
    let (_fixtures, _session, page) = open_pointer("agent-pointer");
    let hovered = run(
        &page.view,
        1,
        "browser_hover",
        &json!({"selector": "#hover"}),
    );
    assert!(hovered.ok, "{}", hovered.text);
    page.wait_title("hovered");
    let dragged = run(
        &page.view,
        2,
        "browser_drag",
        &json!({"from": {"selector": "#from"}, "to": {"selector": "#to"}}),
    );
    assert!(dragged.ok, "{}", dragged.text);
    page.wait_title("dragged");
}

/// A protocol command goes to the page and its result comes back.
#[test]
fn cdp_tool() {
    let (_fixtures, _session, page) = open("agent-cdp");
    let answered = run(
        &page.view,
        1,
        "browser_cdp",
        &json!({"method": "Runtime.evaluate", "params": {"expression": "6 * 7"}}),
    );
    assert!(
        answered.ok && answered.text.contains("42"),
        "{}",
        answered.text
    );
}

/// A script runs in one call and gives back what it returns.
#[test]
fn script_tool() {
    let (_fixtures, _session, page) = open("agent-script");
    let ran = run(
        &page.view,
        1,
        "browser_run",
        &json!({"script": "check('sum', 1 + 1 === 2); return await page.title();"}),
    );
    assert!(ran.ok, "{}", ran.text);
    assert!(ran.text.contains("start"), "{}", ran.text);
}

/// A recording keeps the steps of the session and its summary is given on stop.
#[test]
fn record_tool() {
    let (_fixtures, session, page) = open("agent-record");
    let folder = session.root.join("recording");
    let started = run(
        &page.view,
        1,
        "browser_record",
        &json!({"action": "start", "folder": folder.to_string_lossy()}),
    );
    assert!(started.ok, "{}", started.text);
    let clicked = run(&page.view, 2, "browser_click", &json!({"selector": "#go"}));
    assert!(clicked.step.is_some(), "{}", clicked.text);
    let stopped = run(&page.view, 3, "browser_record", &json!({"action": "stop"}));
    assert!(
        stopped.ok && stopped.text.contains("click"),
        "{}",
        stopped.text
    );
    assert!(folder.join("steps.json").exists());
}

/// Emulating a size changes what the page sees, and a reset restores it.
#[test]
fn emulate_tool() {
    let (_fixtures, _session, page) = open("agent-emulate");
    let emulated = run(
        &page.view,
        1,
        "browser_emulate",
        &json!({"width": 321, "height": 480}),
    );
    assert!(emulated.ok, "{}", emulated.text);
    let width = run(
        &page.view,
        2,
        "browser_evaluate",
        &json!({"expression": "window.innerWidth"}),
    );
    assert!(width.text.contains("321"), "{}", width.text);
    let reset = run(&page.view, 3, "browser_emulate", &json!({"reset": true}));
    assert!(reset.ok, "{}", reset.text);
}

/// With the origins restricted, a tool cannot take a page to another origin.
#[test]
fn origin_restriction() {
    let (_fixtures, session, page) = open("agent-origins");
    session.engine.set_agent_origins(true, &[]);
    let refused = run(
        &page.view,
        1,
        "browser_navigate",
        &json!({"url": "http://example.com/"}),
    );
    assert!(!refused.ok, "{}", refused.text);
    session.engine.set_agent_origins(false, &[]);
}
