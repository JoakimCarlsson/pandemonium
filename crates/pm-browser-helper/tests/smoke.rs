//! The helper paints a page and takes a click and keys, against the real helper binary.

mod support;

use support::{Fixtures, Pages, Session};

/// The page: a button that retitles it and a field that titles it with what was typed.
const PAGE: &str = "<title>start</title><body style='margin:0'>\
<button style='position:absolute;left:10px;top:10px;width:100px;height:40px' onclick=\"document.title='clicked'\">go</button>\
<input autofocus style='position:absolute;left:10px;top:70px;width:200px' oninput=\"document.title='typed:'+this.value\">";

/// The page paints, a click reaches its button and keys reach its field.
#[test]
fn paints_and_takes_a_click_and_keys() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), PAGE.to_string())]));
    let session = Session::start("smoke");
    let page = session.open(&fixtures.url("/"));
    support::wait("a white picture", || {
        page.view
            .frame()
            .is_some_and(|frame| frame.pixels.contains(&255))
    });
    page.click(50, 30);
    page.wait_title("clicked");
    page.click(100, 80);
    page.type_text("hi");
    page.wait_title("typed:hi");
}
