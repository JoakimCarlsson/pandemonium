//! What a page asks of the reader in the pane: JavaScript dialogs, a right click's menu and files dropped on it,
//! against the real helper binary.

mod support;

use pm_browser::chrome::{DialogKind, PageAction, PageReport};
use pm_browser::{Button, Modifiers};
use support::{Fixtures, Pages, Session};

/// A page whose buttons open a confirm and a prompt and put the answers in the title.
const DIALOGS: &str = "<title>d</title><body style='margin:0'>\
<button style='width:400px;height:100px' onclick=\"document.title='c:'+confirm('sure?')\">c</button>\
<button style='width:400px;height:100px' onclick=\"document.title='p:'+prompt('name?','x')\">p</button>";

/// A page with a link, and a drop zone that names the files dropped on it in the title.
const TARGETS: &str = "<title>t</title><body style='margin:0'>\
<a href='/next' style='display:block;width:400px;height:100px'>link</a>\
<div id=z style='width:400px;height:150px;background:#ccc'></div>\
<script>z.ondragover=e=>e.preventDefault();\
z.ondrop=e=>{e.preventDefault();document.title='drop:'+e.dataTransfer.files[0].name}</script>";

/// A confirm and a prompt are reported, take the reader's answer and are reported closed.
#[test]
fn dialogs_are_reported_and_answered() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), DIALOGS.to_string())]));
    let session = Session::start("dialogs");
    let mut page = session.open(&fixtures.url("/"));
    page.wait_title("d");
    page.click(50, 50);
    let PageReport::Dialog(dialog) =
        page.report("a confirm", |r| matches!(r, PageReport::Dialog(_)))
    else {
        unreachable!()
    };
    assert_eq!(dialog.kind, DialogKind::Confirm);
    assert_eq!(dialog.message, "sure?");
    page.view.act(PageAction::AnswerDialog {
        id: dialog.id,
        accept: true,
        text: String::new(),
    });
    page.report("closed", |r| matches!(r, PageReport::DialogClosed { .. }));
    page.wait_title("c:true");
    page.click(50, 150);
    let PageReport::Dialog(dialog) =
        page.report("a prompt", |r| matches!(r, PageReport::Dialog(_)))
    else {
        unreachable!()
    };
    assert_eq!(dialog.kind, DialogKind::Prompt);
    assert_eq!(dialog.default_text, "x");
    page.view.act(PageAction::AnswerDialog {
        id: dialog.id,
        accept: true,
        text: "ada".to_string(),
    });
    page.wait_title("p:ada");
}

/// A right click reports what is under it, and files dropped on a page reach its drop zone.
#[test]
fn context_menu_and_dropped_files() {
    let fixtures = Fixtures::serve(Pages::from([("/".to_string(), TARGETS.to_string())]));
    let session = Session::start("targets");
    let mut page = session.open(&fixtures.url("/"));
    page.wait_title("t");
    page.view.pointer_moved(50, 50, Modifiers(0), false);
    page.view
        .pointer_button(50, 50, Button::Right, true, 1, Modifiers(0));
    page.view
        .pointer_button(50, 50, Button::Right, false, 1, Modifiers(0));
    let PageReport::ContextMenu(menu) =
        page.report("a menu", |r| matches!(r, PageReport::ContextMenu(_)))
    else {
        unreachable!()
    };
    assert!(menu.link_url.ends_with("/next"), "{}", menu.link_url);
    let file = session.root.join("dropped.txt");
    std::fs::write(&file, "hello").expect("a file to drop");
    page.view.act(PageAction::DropFiles {
        x: 50,
        y: 200,
        paths: vec![file.to_string_lossy().into_owned()],
    });
    page.wait_title("drop:dropped.txt");
}
