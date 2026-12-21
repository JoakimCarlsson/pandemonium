//! What the pane around a page learns: full screen, muting, a failed load, a crash and a reload that skips the cache,
//! against the real helper binary.

mod support;

use pm_browser::chrome::{PageAction, PageReport};
use support::{Fixtures, Pages, Session};

/// A page that goes full screen when it is clicked.
const FULLSCREEN: &str = "<title>fs</title><body style='margin:0'>\
<button style='width:300px;height:200px' onclick='document.documentElement.requestFullscreen()'>full</button>";

/// A page titled with the time it was loaded.
const STAMP: &str = "<script>document.title=String(performance.timeOrigin)</script>";

/// Full screen is reported and left on request, and muting is reported.
#[test]
fn fullscreen_and_mute() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), FULLSCREEN.to_string())]));
    let session = Session::start("fullscreen");
    let mut page = session.open(&fixtures.url("/"));
    page.wait_title("fs");
    page.click(50, 50);
    page.report("full screen", |report| {
        matches!(report, PageReport::Fullscreen { on: true })
    });
    page.view.act(PageAction::LeaveFullscreen);
    page.report("full screen left", |report| {
        matches!(report, PageReport::Fullscreen { on: false })
    });
    page.view.act(PageAction::Mute { muted: true });
    page.report("muted", |report| {
        matches!(report, PageReport::Audio { muted: true, .. })
    });
}

/// A load that fails, a reload that skips the cache and a renderer that crashes are all reported.
#[test]
fn failures_and_reloads() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), STAMP.to_string())]));
    let session = Session::start("failures");
    let page = session.open(&fixtures.url("/"));
    support::wait("a title", || !page.view.title().is_empty());
    let first = page.view.title();
    std::thread::sleep(std::time::Duration::from_millis(50));
    page.view.hard_reload();
    support::wait("a new load", || {
        let title = page.view.title();
        !title.is_empty() && title != first
    });
    page.view.load("http://127.0.0.1:1/");
    support::wait("a load failure", || page.view.lifecycle().failure.is_some());
    page.view.load("chrome://crash");
    support::wait("a crash", || page.view.lifecycle().crashed.is_some());
}
