//! The conversation of a session as the harness saved it, read, named and deleted without an agent running.

use std::path::Path;

use omc_wire::{Conversation, Imported, SavedConversation};

/// The conversation saved under `id` in `folder`: its name, the choices made about it and its turns, oldest first; an empty one when nothing was saved.
///
/// # Errors
///
/// Fails with the reason when the saved conversation cannot be read.
pub fn saved_conversation(id: &str, folder: &Path) -> Result<Conversation, String> {
    omc_session::history(id, Some(folder.to_path_buf()))
}

/// What the harness holds about the conversation saved under `id` in `folder` without replaying it: its name, where it was opened, when it changed, how many turns it has and whether an agent has it open; nothing when no such conversation is saved.
///
/// # Errors
///
/// Fails with the reason when the folder cannot be read.
pub fn saved_summary(id: &str, folder: &Path) -> Result<Option<SavedConversation>, String> {
    Ok(
        omc_session::conversations(Some(folder.to_path_buf()), None)?
            .into_iter()
            .find(|saved| saved.id == id),
    )
}

/// Names the conversation saved under `id` in `folder` `title`, for a conversation no agent has open.
///
/// # Errors
///
/// Fails with the reason when the name cannot be written, as when an agent has the conversation open.
pub fn rename_saved(id: &str, folder: &Path, title: &str) -> Result<(), String> {
    omc_session::rename(id, Some(folder.to_path_buf()), title)
}

/// Hands the harness the conversation `imported`, which a client kept itself, to save under `id` in `folder` as its own.
///
/// # Errors
///
/// Fails with the reason when the harness refuses, as when it already holds a history for `id`.
pub fn import_saved(id: &str, folder: &Path, imported: &Imported) -> Result<(), String> {
    omc_session::import(id, Some(folder.to_path_buf()), imported)
}

/// Copies the conversation saved under `id` in `folder`, whole or, when `before` names a turn, up to before it, to the new conversation `copy` in `copy_folder`, which is made when missing. The copy has what `id` has, except what `id` cost, its plans, its trace spans and its kept files, which stay with `id`; it works while an agent has `id` open.
///
/// # Errors
///
/// Fails with the reason when nothing is saved under `id`, when `id` is `copy` in the same folder, when `before` names no turn, or when `copy` is saved already, is open or cannot be written.
pub fn fork_saved(
    id: &str,
    folder: &Path,
    copy: &str,
    copy_folder: &Path,
    before: Option<&str>,
) -> Result<(), String> {
    omc_session::fork_into(
        id,
        Some(folder.to_path_buf()),
        copy,
        Some(copy_folder.to_path_buf()),
        before,
    )
}

/// Deletes the conversation saved under `id` in `folder` with everything the harness keeps for it; nothing happens when none is saved.
///
/// # Errors
///
/// Fails with the reason when the harness refuses, as when an agent has the conversation open, or when a file cannot be removed.
pub fn delete_saved(id: &str, folder: &Path) -> Result<(), String> {
    omc_session::delete(id, Some(folder.to_path_buf()))
}

#[cfg(test)]
/// Tests that read, write and delete saved conversations.
mod tests {
    use super::{delete_saved, rename_saved, saved_conversation, saved_summary};

    /// Nothing saved reads as an empty conversation.
    #[test]
    fn an_empty_history_reads_as_empty() {
        let folder =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/history-live");
        let saved = saved_conversation("nothing-here", &folder).unwrap();
        assert!(saved.turns.is_empty() && saved.title.is_none());
    }

    /// A conversation named while no agent has it open comes back with its name.
    #[test]
    fn a_saved_conversation_can_be_named() {
        let folder = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/history-live-rename");
        let _ = std::fs::remove_dir_all(&folder);
        rename_saved("named", &folder, "Fix the thing").unwrap();
        let saved = saved_conversation("named", &folder).unwrap();
        assert_eq!(saved.title.as_deref(), Some("Fix the thing"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A saved conversation has a summary that names it until it is deleted, and one never saved has none.
    #[test]
    fn a_saved_conversation_is_summarised_until_it_is_deleted() {
        let folder = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/history-live-summary");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(saved_summary("kept", &folder).unwrap().is_none());
        rename_saved("kept", &folder, "Keep me").unwrap();
        let summary = saved_summary("kept", &folder).unwrap().unwrap();
        assert_eq!(summary.title.as_deref(), Some("Keep me"));
        assert!(!summary.open);
        assert!(saved_summary("other", &folder).unwrap().is_none());
        delete_saved("kept", &folder).unwrap();
        assert!(saved_summary("kept", &folder).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A forked conversation is its own copy in another folder, with the source untouched, and forking what is not saved fails.
    #[test]
    fn a_saved_conversation_can_be_forked_into_another_folder() {
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/history-live-fork");
        let _ = std::fs::remove_dir_all(&base);
        let (from, to) = (base.join("from"), base.join("to"));
        assert!(super::fork_saved("history", &from, "history", &to, None).is_err());
        rename_saved("history", &from, "Original").unwrap();
        super::fork_saved("history", &from, "history", &to, None).unwrap();
        rename_saved("history", &to, "Copy").unwrap();
        assert_eq!(
            saved_conversation("history", &from)
                .unwrap()
                .title
                .as_deref(),
            Some("Original")
        );
        assert_eq!(
            saved_conversation("history", &to).unwrap().title.as_deref(),
            Some("Copy")
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
