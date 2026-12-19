//! Tests of loading the sessions kept on disk, from the layouts earlier versions wrote.

use super::*;

/// The number the session of these tests goes by, which no real session has.
const NUMBER: u64 = 4_000_000_401;

/// Removes what a test left of the session numbered `NUMBER` in the app's data folder when it goes out of scope, even when the test fails.
struct Forget;

impl Drop for Forget {
    /// Removes the folder of the session numbered `NUMBER`.
    fn drop(&mut self) {
        if let Some(folder) = folder(NUMBER) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The session of these tests as `load_all` holds it: its title, how many turns its log tells and whether it is closed.
fn loaded() -> (String, usize, bool) {
    let (_, meta, log) = load_all()
        .into_iter()
        .find(|(number, _, _)| *number == NUMBER)
        .expect("the session was loaded");
    (
        meta.title,
        crate::conversation::turns(&log).len(),
        meta.closed,
    )
}

/// A session written before the harness kept conversations, which holds its one turn in its own log, is handed to the harness when it loads and then loads from the harness's file to the same title, turns and closed state; a name the harness is given later is the title.
#[test]
fn a_session_loads_the_same_from_its_log_and_from_the_harness() {
    let _forget = Forget;
    let meta = Meta {
        agent: pm_harness::agents()[0].id.to_owned(),
        title: "Old title".to_owned(),
        closed: true,
        updated: 5,
        ..Meta::default()
    };
    save_meta(NUMBER, &meta);
    let events = [
        Event::Prompted {
            text: "fix it".to_owned(),
            files: Vec::new(),
            checkpoint: false,
            turn: 1,
            saved: None,
        },
        Event::Said("done".to_owned()),
        Event::Finished(None),
    ];
    for (seq, event) in (1..).zip(&events) {
        append(NUMBER, seq, event);
    }
    assert!(!has_history(NUMBER));
    assert_eq!(loaded(), ("Old title".to_owned(), 1, true));
    assert!(has_history(NUMBER));
    assert_eq!(loaded(), ("Old title".to_owned(), 1, true));
    pm_harness::rename_saved(HISTORY, &history_folder(NUMBER).expect("folder"), "New").unwrap();
    assert_eq!(loaded(), ("New".to_owned(), 1, true));
}
