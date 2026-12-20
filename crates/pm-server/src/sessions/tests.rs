//! Tests of loading the sessions kept on disk, from the layouts earlier versions wrote.

use super::*;

/// The number the session of these tests goes by, which no real session has.
const NUMBER: u64 = 4_000_000_601;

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

/// The session of these tests as `load_one` holds it: its title, how many turns its log tells and whether it is closed.
fn loaded() -> (String, usize, bool) {
    let (_, meta, log) = load_one(NUMBER).expect("the session was loaded");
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
    save_meta(NUMBER, &meta);
    assert_eq!(loaded(), ("Old title".to_owned(), 1, true));
    assert!(has_history(NUMBER));
    assert_eq!(loaded(), ("Old title".to_owned(), 1, true));
    pm_harness::rename_saved(HISTORY, &history_folder(NUMBER).expect("folder"), "New").unwrap();
    assert_eq!(loaded(), ("New".to_owned(), 1, true));
}

/// Branching a session gives the new one the same turns through the harness and leaves the original as it was, and branching one that has no saved history does nothing and does not fail.
#[test]
fn branching_copies_the_saved_history_and_leaves_the_original() {
    const SOURCE: u64 = 4_000_000_602;
    const BRANCH: u64 = 4_000_000_603;
    const EMPTY: u64 = 4_000_000_604;
    const ABSENT: u64 = 4_000_000_605;
    let remove = || {
        for number in [SOURCE, BRANCH, EMPTY, ABSENT] {
            if let Some(folder) = folder(number) {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
    };
    remove();
    let imported = pm_harness::Imported {
        title: Some("Source".to_owned()),
        settings: Vec::new(),
        offered: Vec::new(),
        commands: Vec::new(),
        window: None,
        turns: vec![pm_harness::ImportedTurn {
            id: "t1".to_owned(),
            prompt: "fix it".to_owned(),
            files: Vec::new(),
            said: "done".to_owned(),
            end: None,
        }],
    };
    let source = history_folder(SOURCE).expect("folder");
    pm_harness::import_saved(HISTORY, &source, &imported).unwrap();

    branch_history(SOURCE, BRANCH);
    branch_history(EMPTY, ABSENT);

    let read = |number: u64| {
        pm_harness::saved_conversation(HISTORY, &history_folder(number).expect("folder")).unwrap()
    };
    let (original, branch) = (read(SOURCE), read(BRANCH));
    assert_eq!(original.turns.len(), 1);
    assert_eq!(branch.turns.len(), original.turns.len());
    assert_eq!(branch.title, original.title);
    assert!(!has_history(ABSENT));
    remove();
}
