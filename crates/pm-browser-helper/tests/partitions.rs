//! Pages in separate profiles keep their cookies apart, and clearing data reaches only the profile of its page, against the
//! real helper binary.

mod support;

use pm_browser::View;
use support::{Fixtures, Pages, Session, wait};

/// A page that sets a cookie.
const SET: &str =
    "<title>a</title><script>document.cookie='k=v; max-age=3600'; document.title='set'</script>";

/// A page titled with the cookies it can read.
const READ: &str = "<title>a</title><script>document.title='cookie:'+document.cookie</script>";

/// Opens `url` in the profile `partition` and waits for its first picture.
fn open_in(session: &Session, url: &str, partition: Option<&str>) -> View {
    let view = View::open_in(&session.engine, url, (400, 300, 1.0), partition).expect("opens");
    wait("the first picture", || view.painted());
    view
}

/// Waits until the page is titled `title`.
fn titled(view: &View, title: &str) {
    wait(&format!("the title {title}"), || view.title() == title);
}

/// A cookie is seen only in its profile; a profile kept in memory is empty again once its last page closed; clearing the
/// data of one page leaves the other profiles alone.
#[test]
fn profiles_keep_their_cookies_apart() {
    let fixtures = Fixtures::serve(Pages::from([
        ("/set".to_string(), SET.to_string()),
        ("/read".to_string(), READ.to_string()),
    ]));
    let session = Session::start("partitions");
    assert!(session.engine.partitions());
    let one = open_in(&session, &fixtures.url("/set"), Some("persist:one"));
    titled(&one, "set");
    let two = open_in(&session, &fixtures.url("/set"), Some("persist:two"));
    titled(&two, "set");
    let shared = open_in(&session, &fixtures.url("/read"), None);
    titled(&shared, "cookie:");
    let again = open_in(&session, &fixtures.url("/read"), Some("persist:one"));
    titled(&again, "cookie:k=v");

    let private = open_in(&session, &fixtures.url("/set"), Some("private"));
    titled(&private, "set");
    let beside = open_in(&session, &fixtures.url("/read"), Some("private"));
    titled(&beside, "cookie:k=v");
    drop(private);
    drop(beside);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let fresh = open_in(&session, &fixtures.url("/read"), Some("private"));
    titled(&fresh, "cookie:");

    again.clear_data();
    wait("the data of the first profile to go", || {
        again.title() == "cookie:"
    });
    let other = open_in(&session, &fixtures.url("/read"), Some("persist:two"));
    titled(&other, "cookie:k=v");
}
