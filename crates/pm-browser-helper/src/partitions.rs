//! The profiles pages live in, as the window names them in `Open`.
//!
//! The shared profile is the one every page uses unless the window names
//! another. A name that starts with `persist:` is kept on disk under the
//! helper's profile folder, such as the profile of one project; any other
//! name is kept in memory only and is emptied when its last page closes.

use std::path::{Path, PathBuf};

use hermit_engine::embed::Profile;
use sha2::{Digest, Sha256};

/// What the name of a profile kept on disk starts with.
const KEPT: &str = "persist:";

/// The folder, inside the helper's profile folder, that holds the profiles kept on disk.
pub const FOLDER: &str = "partitions";

/// The most characters of a profile's name the name of its folder repeats.
const READABLE: usize = 40;

/// The name of the folder of the kept profile `name`: its name with what a file name cannot hold replaced, and a short digest of the whole name so that two names never share a folder.
fn folder_name(name: &str) -> String {
    let readable: String = name
        .trim_start_matches(KEPT)
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '-' || letter == '_' {
                letter
            } else {
                '_'
            }
        })
        .take(READABLE)
        .collect();
    let digest = Sha256::digest(name.as_bytes());
    format!(
        "{readable}-{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

/// The profile the window's `partition` names, with a kept one stored under `root`; `None` for the shared profile, which is no partition or an empty one.
#[must_use]
pub fn profile_of(partition: Option<&str>, root: &Path) -> Option<Profile> {
    let name = partition?.trim();
    if name.is_empty() {
        return None;
    }
    let path: Option<PathBuf> = name.starts_with(KEPT).then(|| root.join(folder_name(name)));
    Some(Profile {
        key: name.to_string(),
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No name is the shared profile, a `persist:` name is kept in its own folder and any other name in memory.
    #[test]
    fn names_are_shared_kept_or_in_memory() {
        let root = Path::new("/profile/partitions");
        assert_eq!(profile_of(None, root), None);
        assert_eq!(profile_of(Some(" "), root), None);
        let memory = profile_of(Some("private"), root).expect("a profile");
        assert_eq!(memory.path, None);
        let kept = profile_of(Some("persist:project/1"), root).expect("a profile");
        let folder = kept.path.expect("kept on disk");
        assert!(folder.starts_with(root));
        let other = profile_of(Some("persist:project_1"), root).expect("a profile");
        assert_ne!(Some(folder), other.path);
    }
}
