//! Sealed documents run their scripts and reach nothing, and render to a picture, against the real helper binary.

mod support;

use std::path::Path;
use std::time::Duration;

use pm_browser::View;
use support::{Fixtures, Pages, Session, wait};

/// A document that runs a script, asks the server for a file, a frame and a page to go to, and says what became of them.
const DOCUMENT: &str = "<title>doc</title><body style='margin:0;background:#c00'>\
<script>document.title='ran';\
fetch('http://127.0.0.1:{port}/leak',{mode:'no-cors'}).then(()=>document.title+=' leaked',()=>document.title+=' denied');\
setTimeout(()=>{location.href='http://127.0.0.1:{port}/away'},50);</script>\
<iframe src='http://127.0.0.1:{port}/frame'></iframe>";

/// A page that asks for a page to be rendered; its colour shows in the picture.
const PICTURE: &str = "<body style='margin:0;background:#00c'><p>hi</p>";

/// The width and height a PNG file says it has.
fn png_size(path: &Path) -> (u32, u32) {
    let bytes = std::fs::read(path).expect("the picture");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
    (side(16), side(20))
}

/// A sealed page runs its script but reaches nothing and stays on its document, and a render writes a picture of the
/// size the viewport and scale give, and is answered again at once when the file is there.
#[test]
fn sealed_pages_run_and_reach_nothing() {
    let fixtures = Fixtures::serve(Pages::new());
    let session = Session::start("sealed");
    assert!(session.engine.sealed_pages());
    let html = DOCUMENT.replace("{port}", &fixtures.port.to_string());
    let view = View::open_html(&session.engine, &html, "named", (400, 300, 1.0)).expect("opens");
    wait("the first picture", || view.painted());
    wait("the script to finish", || view.title() == "ran denied");
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(view.title(), "ran denied");
    assert!(fixtures.hits().is_empty(), "reached {:?}", fixtures.hits());

    let path = session.root.join("pictures").join("blue.png");
    session
        .engine
        .render_html(7, PICTURE, (200, 100, 2.0), &path);
    let mut rendered = Vec::new();
    wait("the render", || {
        rendered.extend(session.engine.take_rendered());
        !rendered.is_empty()
    });
    assert_eq!(rendered[0].ticket, 7);
    assert_eq!(
        rendered[0].outcome.as_deref().map(Path::new),
        Ok(path.as_path())
    );
    assert_eq!(png_size(&path), (400, 200));
    session
        .engine
        .render_html(8, PICTURE, (200, 100, 2.0), &path);
    wait("the second answer", || {
        rendered.extend(session.engine.take_rendered());
        rendered.len() == 2
    });
    assert_eq!(rendered[1].ticket, 8);
}
