//! What the reader takes from a page into a prompt or reads beside it, against the real helper binary: picking an
//! element, pictures and the console, reader view, printing and developer tools.

mod support;

use pm_browser::chrome::{PageAction, PageReport};
use pm_browser::{Button, Capture, CaptureKind, Modifiers};
use support::{Fixtures, Pages, Session, wait};

/// A page with a button to pick and a line that writes to the console when the button is clicked.
const PICKABLE: &str = "<title>p</title><body style='margin:0;height:900px'>\
<button id='go' class='big' style='position:absolute;left:20px;top:20px;width:200px;height:60px' \
onclick=\"console.error('boom', 7)\">Go now</button>";

/// An article long enough for the reader algorithm to take.
fn article() -> String {
    let paragraph = "<p>The reader view takes the article out of the page and leaves the menus behind, \
which needs many sentences of real prose, with commas, clauses and a little length, so that the score of the \
paragraph rises above what a menu or a footer would ever reach.</p>";
    format!(
        "<title>Tab title</title><body><nav><a href='/'>home</a> <a href='/b'>b</a></nav>\
<article><h1>Headline here</h1>{}</article><footer>footer links</footer>",
        paragraph.repeat(8)
    )
}

/// The first capture of `page`, waiting for one to arrive.
fn next_capture(page: &support::Page) -> Capture {
    let mut found = None;
    wait("a capture", || {
        found = page.view.take_captures().into_iter().next();
        found.is_some()
    });
    found.expect("a capture")
}

/// The width and height of the PNG in `bytes`.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    let at =
        |from: usize| u32::from_be_bytes(bytes[from..from + 4].try_into().expect("four bytes"));
    assert_eq!(&bytes[1..4], b"PNG");
    (at(16), at(20))
}

/// An element is picked with a click and told with its selector, attributes and look; a screenshot, a picture of the
/// whole page, a dragged area and the console come back as captures.
#[test]
fn picking_and_capturing() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), PICKABLE.to_string())]));
    let session = Session::start("inspection-pick");
    let page = session.open(&fixtures.url("/"));
    page.wait_title("p");
    page.view.pick(true);
    let mut picked = None;
    wait("a picked element", || {
        page.click(60, 40);
        std::thread::sleep(std::time::Duration::from_millis(200));
        picked = page.view.take_pick();
        picked.is_some()
    });
    let element = picked.flatten().expect("an element");
    assert_eq!(element.tag, "button");
    assert!(
        element.selector.contains("button#go"),
        "{}",
        element.selector
    );
    assert!(
        element
            .attributes
            .iter()
            .any(|(name, value)| name == "id" && value == "go")
    );
    assert_eq!(element.text, "Go now");
    assert!(!element.styles.is_empty());
    assert!((element.width - 200.0).abs() < 1.0);

    page.view.capture(CaptureKind::Screenshot);
    let shot = next_capture(&page);
    assert!(shot.error.is_empty(), "{}", shot.error);
    let bytes = std::fs::read(&shot.pictures[0].path).expect("the picture");
    assert_eq!(png_size(&bytes), (400, 300));

    page.view.capture(CaptureKind::FullPage);
    let whole = next_capture(&page);
    assert!(whole.error.is_empty(), "{}", whole.error);
    let bytes = std::fs::read(&whole.pictures[0].path).expect("the picture");
    assert_eq!(png_size(&bytes).1, 900);

    page.view.pick_area(true);
    let mut area = None;
    wait("an area", || {
        page.view.pointer_moved(100, 100, Modifiers(0), false);
        page.view
            .pointer_button(100, 100, Button::Left, true, 1, Modifiers(0));
        page.view.pointer_moved(180, 160, Modifiers(0), true);
        page.view
            .pointer_button(180, 160, Button::Left, false, 1, Modifiers(0));
        std::thread::sleep(std::time::Duration::from_millis(300));
        area = page.view.take_captures().into_iter().next();
        area.is_some()
    });
    let area = area.expect("an area capture");
    assert!(area.error.is_empty(), "{}", area.error);
    let bytes = std::fs::read(&area.pictures[0].path).expect("the picture");
    assert_eq!(png_size(&bytes), (80, 60));

    page.click(60, 40);
    wait("a console line", || {
        page.view.capture(CaptureKind::Console);
        let lines = next_capture(&page).lines;
        std::thread::sleep(std::time::Duration::from_millis(100));
        lines.iter().any(|line| line.starts_with("[error] boom 7"))
    });
}

/// A page with an article is reported readable and gives its article; printing it makes a PDF in the Downloads folder.
#[test]
fn reader_view_and_printing() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), article())]));
    let session = Session::start("inspection-reader");
    let mut page = session.open(&fixtures.url("/"));
    page.report("a readable page", |r| {
        matches!(r, PageReport::Readable { readable: true })
    });
    page.view.act(PageAction::ReadArticle);
    let PageReport::Article(found) =
        page.report("the article", |r| matches!(r, PageReport::Article(_)))
    else {
        unreachable!("matched above");
    };
    assert!(found.error.is_empty(), "{}", found.error);
    assert!(found.html.contains("takes the article out of the page"));
    assert!(!found.html.contains("footer links"));
    assert_eq!(found.url, fixtures.url("/"));

    page.view.act(PageAction::Print);
    let PageReport::Printed { path, error } = page.report("a printed file", |r| {
        matches!(r, PageReport::Printed { .. })
    }) else {
        unreachable!("matched above");
    };
    assert!(error.is_empty(), "{error}");
    let bytes = std::fs::read(&path).expect("the PDF");
    assert!(bytes.starts_with(b"%PDF"));
    assert!(path.starts_with(session.root.join("downloads").to_str().expect("a path")));
}

/// The developer tools open as a page of their own that paints, and an element can be shown in them.
#[test]
fn developer_tools_are_a_page() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), PICKABLE.to_string())]));
    let session = Session::start("inspection-tools");
    let page = session.open(&fixtures.url("/"));
    page.wait_title("p");
    let tools = page.view.open_devtools(600, 400, 1.0);
    wait("the tools' first picture", || tools.painted());
    wait("the tools' title", || tools.title().starts_with("DevTools"));
    page.view.act(PageAction::InspectAt { x: 60, y: 40 });
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(tools.painted());
}
