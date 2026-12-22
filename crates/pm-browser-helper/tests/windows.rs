//! New windows: a popup that keeps its opener once the window adopts it, and a link that asks for a tab,
//! against the real helper binary.

mod support;

use support::{Fixtures, Pages, Session};

/// A page that opens a popup with features and a tab, naming what happened in its title.
const OPENER: &str = "<title>o</title><body style='margin:0'>\
<button style='width:400px;height:100px' onclick=\"window.w=window.open('/child','c','width=300,height=200')\">p</button>\
<button style='width:400px;height:100px' onclick=\"window.open('/tab','_blank')\">t</button>";

/// The popup's page, which tells its opener it is there and titles itself with whether the opener is reachable.
const CHILD: &str = "<script>document.title='opener:'+(window.opener&&window.opener.document?'yes':'no');\
window.opener.document.title='child-ready'</script>";

/// A popup is held and reported, adopted as a page of its own with its opener intact, and a link asking for a tab is
/// handed to the window as an address.
#[test]
fn popups_keep_their_opener() {
    let fixtures = Fixtures::serve(Pages::from([
        ("/".to_string(), OPENER.to_string()),
        ("/child".to_string(), CHILD.to_string()),
    ]));
    let session = Session::start("popups");
    let page = session.open(&fixtures.url("/"));
    page.wait_title("o");
    page.click(50, 50);
    let mut popups = Vec::new();
    support::wait("a popup", || {
        popups.extend(page.view.take_popups());
        !popups.is_empty()
    });
    let popup = page.view.adopt_popup(popups[0].popup, 300, 200, 1.0);
    support::wait("the popup's page", || popup.painted());
    support::wait("the opener to be told", || {
        page.view.title() == "child-ready"
    });
    support::wait("the popup's title", || popup.title() == "opener:yes");
    page.click(50, 150);
    let mut opened = Vec::new();
    support::wait("a tab request", || {
        opened.extend(page.view.take_opened());
        !opened.is_empty()
    });
    assert!(opened[0].0.ends_with("/tab"), "{}", opened[0].0);
}
