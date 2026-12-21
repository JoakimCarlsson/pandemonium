//! Keeping and filling in logins, sealed by a primary password, against the real helper binary: a login sent from a
//! form is offered, kept under a new primary password, and filled in again from the suggestion under a login field.

mod support;

use pm_browser::chrome::{PageAction, PageReport};
use support::{Fixtures, Pages, Session, wait};

/// A page that sends a login form of its own by itself a moment after it loads.
const LOGIN: &str = "<title>login</title><form id=f action='/done' method=get>\
<input id=u name=u type=text autocomplete=username><input id=p name=p type=password>\
<button>go</button></form>\
<script>setTimeout(()=>{u.value='ada';p.value='correct-pass';f.requestSubmit()},800)</script>";

/// A page with a login form whose fields are at known places, and which names what was filled into it in its title.
const FORM: &str = "<title>form</title><body style='margin:0'>\
<input id=u type=text autocomplete=username style='position:absolute;left:0;top:0;width:200px;height:30px'>\
<input id=p type=password style='position:absolute;left:0;top:50px;width:200px;height:30px'>\
<script>p.onchange=()=>{document.title=u.value+':'+p.value}</script>";

/// The reader keeps a login under a new primary password, which is checked for length, and the login is filled in again.
#[test]
fn a_login_is_kept_under_a_primary_password_and_filled_in() {
    let fixtures = Fixtures::serve(Pages::from([
        ("/login".to_string(), LOGIN.to_string()),
        ("/form".to_string(), FORM.to_string()),
    ]));
    let session = Session::start("passwords");
    assert!(session.engine.passwords());
    session.engine.set_privacy(false, true);
    let mut page = session.open(&fixtures.url("/login"));
    page.view.focus(true);
    let PageReport::OfferPassword(offer) = page.report("an offer", |report| {
        matches!(report, PageReport::OfferPassword(_))
    }) else {
        unreachable!()
    };
    assert_eq!(offer.origin, format!("http://127.0.0.1:{}", fixtures.port));
    assert_eq!(offer.username, "ada");
    assert!(!offer.update);
    page.view.act(PageAction::AnswerPassword {
        id: offer.id,
        save: true,
        never: false,
    });
    let PageReport::PrimaryPassword(ask) = page.report("a question for a primary password", |r| {
        matches!(r, PageReport::PrimaryPassword(_))
    }) else {
        unreachable!()
    };
    assert!(ask.create);
    page.view.act(PageAction::PrimaryPassword {
        password: Some("short".to_string()),
    });
    let PageReport::PrimaryPassword(again) = page.report(
        "the same question with a problem",
        |r| matches!(r, PageReport::PrimaryPassword(ask) if !ask.problem.is_empty()),
    ) else {
        unreachable!()
    };
    assert!(again.problem.contains("at least 8"), "{}", again.problem);
    page.view.act(PageAction::PrimaryPassword {
        password: Some("a long primary password".to_string()),
    });
    page.report("the question closed", |r| {
        matches!(r, PageReport::PrimaryPasswordClosed)
    });
    let kept = session.profile().join("passwords-primary.json");
    wait("the vault file", || kept.exists());
    let text = std::fs::read_to_string(&kept).expect("the vault");
    assert!(!text.contains("ada") && !text.contains("correct-pass"));
    let lock = std::fs::read_to_string(session.profile().join("passwords-primary.key.json"))
        .expect("the primary password's file");
    assert!(!lock.contains("a long primary password"));

    page.view.load(&fixtures.url("/form"));
    page.wait_title("form");
    page.click(50, 15);
    let PageReport::LoginField(field) =
        page.report("a login field", |r| matches!(r, PageReport::LoginField(_)))
    else {
        unreachable!()
    };
    assert_eq!(field.usernames, vec!["ada".to_string()]);
    assert_eq!(
        (field.x, field.y, field.width, field.height),
        (0, 0, 200, 30)
    );
    page.view.act(PageAction::FillLogin {
        username: "ada".to_string(),
    });
    page.wait_title("ada:correct-pass");
}

/// With saving off, a login sent from a form is not offered.
#[test]
fn nothing_is_offered_while_saving_is_off() {
    let fixtures = Fixtures::serve(Pages::from([("/login".to_string(), LOGIN.to_string())]));
    let session = Session::start("passwords-off");
    session.engine.set_privacy(false, false);
    let page = session.open(&fixtures.url("/login"));
    wait("the login to be sent", || {
        fixtures.hits().iter().any(|path| path.starts_with("/done"))
    });
    std::thread::sleep(std::time::Duration::from_secs(1));
    let offered = page
        .view
        .take_reports()
        .iter()
        .any(|report| matches!(report, PageReport::OfferPassword(_)));
    assert!(!offered);
}
