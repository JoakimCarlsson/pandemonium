//! What a page takes from or asks of the reader's machine: downloads, permissions and the pages it may not leave for,
//! against the real helper binary.

mod support;

use pm_browser::Notice;
use pm_browser::chrome::{DownloadProgress, PageAction, PageReport};
use support::{Fixtures, Pages, Session};

/// A file served as an attachment.
const FILE: &str = "#headers\nContent-Disposition: attachment; filename=\"note.txt\"\nContent-Type: text/plain\n\nhello download";

/// A page that asks for notifications when clicked and then goes to places it may not.
const ASKS: &str = "<title>a</title><body style='margin:0'>\
<button style='width:400px;height:100px' onclick=\"Notification.requestPermission().then(p=>document.title='n:'+p)\">n</button>\
<button style='width:400px;height:100px' onclick=\"location.href='mailto:a@b.test'\">m</button>";

/// A page with a link to the attachment.
const LINKS: &str = "<title>l</title><body style='margin:0'><a href='/file' style='display:block;width:400px;height:100px'>get</a>";

/// A download is saved under its own name in the Downloads folder and reported from start to finish, and the reader may
/// ask for a link to be saved too.
#[test]
fn downloads_are_saved_and_reported() {
    let fixtures = Fixtures::serve(Pages::from([
        ("/".to_string(), LINKS.to_string()),
        ("/file".to_string(), FILE.to_string()),
    ]));
    let session = Session::start("downloads");
    let mut page = session.open(&fixtures.url("/"));
    page.wait_title("l");
    page.click(50, 50);
    page.report(
        "a finished download",
        |r| matches!(r, PageReport::Download(item) if item.progress == DownloadProgress::Finished),
    );
    let saved = session.root.join("downloads").join("note.txt");
    assert_eq!(
        std::fs::read_to_string(&saved).expect("the file"),
        "hello download"
    );
    page.view.act(PageAction::Save {
        url: fixtures.url("/file"),
    });
    page.report(
        "a second download",
        |r| matches!(r, PageReport::Download(item) if item.progress == DownloadProgress::Finished),
    );
    assert!(session.root.join("downloads").join("note (1).txt").exists());
}

/// A permission is asked about and takes the reader's answer, and a page may not send itself to a mail address.
#[test]
fn permissions_and_navigation_rules() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), ASKS.to_string())]));
    let session = Session::start("permissions");
    let page = session.open(&fixtures.url("/"));
    page.wait_title("a");
    page.click(50, 150);
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert_eq!(page.view.address(), fixtures.url("/"));
    page.click(50, 50);
    let mut asked = None;
    support::wait("a permission question", || {
        asked = page
            .view
            .take_notices()
            .into_iter()
            .find_map(|notice| match notice {
                Notice::Permission { id, .. } => Some(id),
                _ => None,
            });
        asked.is_some()
    });
    page.view.answer_permission(asked.expect("asked"), false);
    page.wait_title("n:denied");
}
