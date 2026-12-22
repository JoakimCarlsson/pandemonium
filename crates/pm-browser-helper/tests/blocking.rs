//! Ads and trackers are blocked on the open web and counted, and the reader can let a site through, against the real
//! helper binary. The site and the tracker are names the engine is told to find on this machine, since blocking leaves
//! this machine's own addresses alone.

mod support;

use std::time::Duration;

use pm_browser::chrome::{PageAction, PageReport};
use support::{Fixtures, Pages, Session, wait};

/// The engine's rule that sends every name ending in `.test` to this machine.
const RESOLVE: &str = "host-resolver-rules=MAP *.test 127.0.0.1";

/// The filter list: every request for `ads.test` is blocked.
const RULES: &str = "[Adblock Plus 2.0]\n||ads.test^\n";

/// The names of the lists the helper keeps.
const LISTS: [&str; 4] = [
    "easylist",
    "easyprivacy",
    "ublock-filters",
    "ublock-unbreak",
];

/// A page whose button fetches from the tracker and titles the page with how that went.
const PAGE: &str = "<title>site</title><body style='margin:0'>\
<button style='width:400px;height:100px' onclick=\"document.title='asking';fetch('http://ads.test:{port}/ad').then(()=>document.title='fetched',()=>document.title='blocked')\">go</button>";

/// What the tracker answers with, so that a request that gets through is not refused for want of it.
const AD: &str = "#headers\nAccess-Control-Allow-Origin: *\n\nad";

/// A tracker request is blocked and counted; once the reader lets the site through, it is not.
#[test]
fn trackers_are_blocked_until_the_site_is_let_through() {
    let fixtures = Fixtures::serve(Pages::from([
        ("/".to_string(), PAGE.to_string()),
        ("/ad".to_string(), AD.to_string()),
    ]));
    let session = Session::start_with("blocking", RESOLVE);
    let lists = session.profile().join("content-blocking").join("lists");
    std::fs::create_dir_all(&lists).expect("the lists folder");
    for name in LISTS {
        std::fs::write(lists.join(format!("{name}.txt")), RULES).expect("a list");
    }
    session.engine.set_privacy(true, false);
    let mut page = session.open(&format!("http://site.test:{}/", fixtures.port));
    page.wait_title("site");
    wait("the tracker to be blocked", || {
        page.click(50, 50);
        std::thread::sleep(Duration::from_millis(500));
        page.view.title() == "blocked"
    });
    page.report(
        "a count of blocked requests",
        |report| matches!(report, PageReport::Blocking { on: true, blocked } if *blocked >= 1),
    );
    let asked = |fixtures: &Fixtures| fixtures.hits().iter().filter(|path| *path == "/ad").count();
    let before = asked(&fixtures);

    page.view.act(PageAction::SiteBlocking { on: false });
    page.report("blocking off for the site", |report| {
        matches!(report, PageReport::Blocking { on: false, .. })
    });
    page.wait_title("site");
    page.click(50, 50);
    page.wait_title("fetched");
    assert!(asked(&fixtures) > before);
}
