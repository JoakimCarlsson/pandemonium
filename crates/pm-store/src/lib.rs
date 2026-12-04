//! Persistence for what the reader has set up: the projects they added and the choices they made for each agent.

use std::fs;
use std::io;
use std::path::PathBuf;

/// The release channel this build was made for, as `PANDEMONIUM_CHANNEL` said when it was built.
const CHANNEL: Option<&str> = option_env!("PANDEMONIUM_CHANNEL");

/// The name this build goes by to the desktop and the file system: the launcher entry, the window class and the data folder. The preview and local installs have their own, so that they install and keep their data beside the stable app and never replace it.
pub fn app_name() -> &'static str {
    match CHANNEL {
        Some("preview") => "pandemonium-preview",
        Some("local") => "pandemonium-local",
        _ => "pandemonium",
    }
}

/// The folder the app keeps its data in, under the desktop's data directory.
fn directory() -> Option<PathBuf> {
    data_root().map(|data| data.join(app_name()))
}

/// The file the app's crash log is kept in, in its data folder.
pub fn crash_file() -> Option<PathBuf> {
    directory().map(|directory| directory.join("crashes.json"))
}

/// The folder files the reader asked for are saved in, such as a bug report: the desktop's downloads folder, else the home folder.
#[cfg(not(any(test, feature = "scratch-folders")))]
pub fn downloads_folder() -> Option<PathBuf> {
    dirs::download_dir().or_else(dirs::home_dir)
}

/// The stand-in for the downloads folder in tests, so that they never write into the reader's own.
#[cfg(any(test, feature = "scratch-folders"))]
pub fn downloads_folder() -> Option<PathBuf> {
    Some(scratch_root().join("downloads"))
}

/// The desktop's data directory, which the app's data folder is made in.
#[cfg(not(any(test, feature = "scratch-folders")))]
fn data_root() -> Option<PathBuf> {
    dirs::data_dir()
}

/// The desktop's cache directory, which the app's cache folder is made in.
#[cfg(not(any(test, feature = "scratch-folders")))]
fn cache_root() -> Option<PathBuf> {
    dirs::cache_dir()
}

/// The stand-in for the desktop's data directory in tests, so that they never read or write the reader's own data.
#[cfg(any(test, feature = "scratch-folders"))]
fn data_root() -> Option<PathBuf> {
    Some(scratch_root().join("data"))
}

/// The stand-in for the desktop's cache directory in tests, so that they never read or write the reader's own cache.
#[cfg(any(test, feature = "scratch-folders"))]
fn cache_root() -> Option<PathBuf> {
    Some(scratch_root().join("cache"))
}

/// The folder of this test process under the workspace's git-ignored `build/` directory, in which it keeps the folders it uses in place of the desktop's, apart from those of every other process.
#[cfg(any(test, feature = "scratch-folders"))]
fn scratch_root() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../build/test-folders"
    ))
    .join(std::process::id().to_string())
}

/// The file the project list is kept in.
fn file() -> Option<PathBuf> {
    directory().map(|directory| directory.join("projects"))
}

/// The paths of the projects saved by [`save_projects`], oldest first, or
/// nothing when none was ever saved: the app has not been set up yet.
pub fn load_projects() -> Option<Vec<String>> {
    let contents = fs::read_to_string(file()?).ok()?;
    Some(
        contents
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect(),
    )
}

/// Saves `paths` as the projects to open with next time, one per line.
pub fn save_projects(paths: &[String]) -> io::Result<()> {
    let (Some(directory), Some(file)) = (directory(), file()) else {
        return Err(io::Error::other("the desktop has no data directory"));
    };
    fs::create_dir_all(directory)?;
    let mut contents = paths.join("\n");
    contents.push('\n');
    fs::write(file, contents)
}

/// The file the choices made for each agent are kept in.
fn choices_file() -> Option<PathBuf> {
    directory().map(|directory| directory.join("choices"))
}

/// A setting of an agent the reader chose a value for: the agent, the setting and the value, each as the agent names it.
pub type Choice = (String, String, String);

/// The choices saved by [`save_choices`], or none when none was ever saved.
pub fn load_choices() -> Vec<Choice> {
    let Some(contents) = choices_file().and_then(|file| fs::read_to_string(file).ok()) else {
        return Vec::new();
    };
    contents
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            Some((
                parts.next()?.to_owned(),
                parts.next()?.to_owned(),
                parts.next()?.to_owned(),
            ))
        })
        .collect()
}

/// Saves `choices` to be chosen again next time, one per line.
pub fn save_choices(choices: &[Choice]) -> io::Result<()> {
    let (Some(directory), Some(file)) = (directory(), choices_file()) else {
        return Err(io::Error::other("the desktop has no data directory"));
    };
    fs::create_dir_all(directory)?;
    let mut contents = String::new();
    for (agent, setting, value) in choices {
        contents.push_str(&format!("{agent}\t{setting}\t{value}\n"));
    }
    fs::write(file, contents)
}

/// The text saved under `name` by [`save_text`], if any.
pub fn load_text(name: &str) -> Option<String> {
    fs::read_to_string(directory()?.join(name)).ok()
}

/// Saves `text` under `name`, replacing what was saved there.
pub fn save_text(name: &str, text: &str) -> io::Result<()> {
    let Some(directory) = directory() else {
        return Err(io::Error::other("the desktop has no data directory"));
    };
    fs::create_dir_all(&directory)?;
    fs::write(directory.join(name), text)
}

/// Saves `text` under `name` so that only the reader can read it, replacing what was saved there and taking away what others could read of a file saved there before.
pub fn save_private(name: &str, text: &str) -> io::Result<()> {
    use std::io::Write;
    let Some(directory) = directory() else {
        return Err(io::Error::other("the desktop has no data directory"));
    };
    fs::create_dir_all(&directory)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(directory.join(name))?;
    #[cfg(unix)]
    file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    file.write_all(text.as_bytes())
}

/// Makes the folder at `path`, and the ones above it, so that only the reader can open the ones made.
pub fn create_private_directory(path: &std::path::Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

/// Opens the file at `path` for writing, making it when it is not there so that only the reader can read it, and adding to its end when `append` is set and emptying it otherwise.
pub fn open_private(path: &std::path::Path, append: bool) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true);
    if append {
        options.append(true);
    } else {
        options.truncate(true);
    }
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// The folder the app keeps its data in.
pub fn data_directory() -> Option<PathBuf> {
    directory()
}

/// The folder the app keeps what can be fetched again in, under the desktop's cache directory.
pub fn cache_directory() -> Option<PathBuf> {
    cache_root().map(|cache| cache.join(app_name()))
}

/// A named login of an agent kept apart from the others: the agent, the folder name it is kept under and what it is called.
pub type Account = (String, String, String);

/// The accounts saved by [`save_accounts`], for each agent the one in use, if any, and the agents whose default account was removed.
pub fn load_accounts() -> (Vec<Account>, Vec<(String, String)>, Vec<String>) {
    let mut accounts = Vec::new();
    let mut selected = Vec::new();
    let mut removed = Vec::new();
    let Some(contents) = load_text("account-list") else {
        return (accounts, selected, removed);
    };
    for line in contents.lines() {
        let mut parts = line.split('\t');
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some("account"), Some(agent), Some(id), Some(name)) => {
                accounts.push((agent.to_owned(), id.to_owned(), name.to_owned()));
            }
            (Some("selected"), Some(agent), Some(id), _) => {
                selected.push((agent.to_owned(), id.to_owned()));
            }
            (Some("removed-default"), Some(agent), _, _) => removed.push(agent.to_owned()),
            _ => {}
        }
    }
    (accounts, selected, removed)
}

/// Saves `accounts`, the `selected` one of each agent and the agents whose default account was `removed`, makes sure each account has a private folder, and deletes the folder of one that is no longer listed.
///
/// # Errors
///
/// Fails when an account's folder cannot be made or the list cannot be written.
pub fn save_accounts(
    accounts: &[Account],
    selected: &[(String, String)],
    removed: &[String],
) -> io::Result<()> {
    forget_unlisted_accounts(accounts);
    let mut contents = String::new();
    for (agent, id, name) in accounts {
        account_directory(agent, id)?;
        contents.push_str(&format!("account\t{agent}\t{id}\t{name}\n"));
    }
    for (agent, id) in selected {
        contents.push_str(&format!("selected\t{agent}\t{id}\n"));
    }
    for agent in removed {
        contents.push_str(&format!("removed-default\t{agent}\n"));
    }
    save_text("account-list", &contents)
}

/// The folder an account keeps its login in, created private to the reader when it is not there yet.
pub fn account_directory(agent: &str, id: &str) -> io::Result<PathBuf> {
    let safe = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    if !safe(agent) || !safe(id) {
        return Err(io::Error::other(
            "the account name is not a safe folder name",
        ));
    }
    let Some(directory) = directory() else {
        return Err(io::Error::other("the desktop has no data directory"));
    };
    let folder = directory.join("accounts").join(agent).join(id);
    if !folder.exists() {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&folder)?;
    }
    Ok(folder)
}

/// Deletes the login folders under the data directory of accounts that are not in `accounts`.
fn forget_unlisted_accounts(accounts: &[Account]) {
    let Some(root) = directory().map(|directory| directory.join("accounts")) else {
        return;
    };
    let Ok(agents) = fs::read_dir(&root) else {
        return;
    };
    for agent in agents.flatten() {
        let Ok(held) = fs::read_dir(agent.path()) else {
            continue;
        };
        for account in held.flatten() {
            let listed = accounts.iter().any(|(owner, id, _)| {
                agent.file_name() == owner.as_str() && account.file_name() == id.as_str()
            });
            if !listed {
                let _ = fs::remove_dir_all(account.path());
            }
        }
    }
}
