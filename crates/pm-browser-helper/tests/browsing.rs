//! Zoom, find, hovering, copy and paste, composing text and a frame of another site, against the real helper binary.

mod support;

use pm_browser::chrome::PageReport;
use pm_browser::{EditAction, ZoomAction};
use support::{Fixtures, Page, Pages, Session};

/// The page: a titled link, a field that titles the page with its value, text to find and a frame of another site.
const PAGE: &str = "<title>a</title><body style='margin:0;font:20px sans-serif'>\
<a href='/next' title='tip' style='position:absolute;left:10px;top:10px'>link link link</a>\
<input value='hello' style='position:absolute;left:10px;top:60px;width:200px' oninput=\"document.title='in:'+this.value\">\
<p style='position:absolute;left:10px;top:110px;margin:0'>needle one needle two</p>\
<iframe src='http://localhost:{port}/frame' style='position:absolute;left:10px;top:180px;width:200px;height:100px;border:0'></iframe>\
<script>addEventListener('message',e=>document.title='frame:'+e.data)</script>";

/// The frame: one button that tells the page around it.
const FRAME: &str = "<body style='margin:0'><button style='width:200px;height:100px' onclick=\"parent.postMessage('hit','*')\">in frame</button>";

/// Starts a session with [`PAGE`] open.
fn open(name: &str) -> (Fixtures, Session, Page) {
    let fixtures = Fixtures::serve(Pages::from([
        ("/".to_string(), PAGE.to_string()),
        ("/frame".to_string(), FRAME.to_string()),
        ("/next".to_string(), "<title>next</title>".to_string()),
    ]));
    let session = Session::start(name);
    let page = session.open(&fixtures.url("/"));
    (fixtures, session, page)
}

/// Zooming reports the factor, and a search reports its matches.
#[test]
fn zoom_and_find() {
    let (_fixtures, _session, page) = open("zoom-find");
    page.wait_title("a");
    page.view.zoom(ZoomAction::In);
    support::wait("a larger zoom", || {
        page.view.take_zoom().is_some_and(|factor| factor > 1.0)
    });
    page.view.zoom(ZoomAction::Reset);
    support::wait("zoom back to 1", || {
        page.view
            .take_zoom()
            .is_some_and(|factor| (factor - 1.0).abs() < 0.01)
    });
    page.view.find("needle", true, false);
    support::wait("two matches", || {
        page.view
            .take_found()
            .is_some_and(|(active, total)| active == 1 && total == 2)
    });
    page.view.stop_find();
}

/// Hovering a link reports it, its tooltip and the hand; clicking it goes there.
#[test]
fn hover_reports_and_navigation() {
    let (_fixtures, _session, mut page) = open("hover");
    page.wait_title("a");
    page.view
        .pointer_moved(20, 20, pm_browser::Modifiers(0), false);
    page.report(
        "the hovered link",
        |report| matches!(report, PageReport::HoveredLink { url } if url.ends_with("/next")),
    );
    page.report(
        "the tooltip",
        |report| matches!(report, PageReport::Tooltip { text, .. } if text == "tip"),
    );
    support::wait("the hand", || {
        page.view.cursor() == pm_browser::Cursor::Hand
    });
    page.click(20, 20);
    page.wait_title("next");
}

/// Copying reports the marked text, pasting replaces it and composing puts the caret somewhere.
#[test]
fn clipboard_and_composition() {
    let (_fixtures, _session, page) = open("clipboard");
    page.wait_title("a");
    page.click(100, 70);
    page.view.edit(EditAction::SelectAll);
    std::thread::sleep(std::time::Duration::from_millis(300));
    page.view.edit(EditAction::Copy);
    support::wait("the copied text", || {
        page.view
            .take_copied()
            .iter()
            .any(|copied| copied.text == "hello")
    });
    page.view.paste_text("world");
    page.wait_title("in:world");
    page.view.compose_text("ab");
    support::wait("a caret", || page.view.caret().is_some());
    page.view.compose_text("");
}

/// A click in a frame of another site reaches the frame's button.
#[test]
fn click_reaches_a_frame_of_another_site() {
    let (_fixtures, _session, page) = open("frame");
    page.wait_title("a");
    support::wait("the frame to paint", || {
        page.view
            .pointer_moved(50, 200, pm_browser::Modifiers(0), false);
        std::thread::sleep(std::time::Duration::from_millis(200));
        page.click(50, 200);
        page.view.title() == "frame:hit"
    });
}
