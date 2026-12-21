//! The logins the reader chose to keep, by origin, and the origins never to offer for, in one file.
//!
//! Each login is sealed whole, user name and password together, with a key the
//! caller gives; only the origin is written in the clear, so the file alone
//! gives nothing away. It is written whole beside itself and renamed into
//! place, readable by its owner alone. Nothing here needs the engine.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use url::Url;

use super::seal::{self, Key};

/// A login opened from the file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Login {
    /// The user name, or an empty string.
    pub username: String,
    /// The password.
    pub password: String,
}

/// What keeping a login would do.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Comparison {
    /// No login is kept for the user name.
    New,
    /// The user name is kept with another password.
    Update,
    /// The login is kept as it is.
    Same,
}

/// One kept login as the file holds it.
#[derive(Clone, Debug)]
struct Kept {
    /// The origin it is for, such as `https://example.com`.
    origin: String,
    /// The user name and password, sealed.
    sealed: Vec<u8>,
    /// When it was kept, in milliseconds since the epoch.
    saved: u64,
}

/// The origin of a web address, the key logins are kept under; empty when the address is not an `http` or `https` one.
#[must_use]
pub fn origin_of(address: &str) -> String {
    match Url::parse(address) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => url.origin().ascii_serialization(),
        _ => String::new(),
    }
}

/// Writes `bytes` to `file` whole, readable by its owner alone: into a file beside it that is then renamed over it.
///
/// # Errors
///
/// Fails when the folder cannot be made or the file cannot be written or renamed.
pub fn write_private(file: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    match fs::remove_file(&part) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut open = options.open(&part)?;
    open.write_all(bytes)?;
    open.sync_all()?;
    drop(open);
    fs::rename(&part, file)
}

/// The logins kept in one file.
pub struct Vault {
    /// Where the logins are kept.
    file: PathBuf,
    /// The logins, as the file holds them.
    logins: Vec<Kept>,
    /// The origins never to offer for.
    never: BTreeSet<String>,
}

impl Vault {
    /// The vault kept in `file`; a missing or broken file is an empty vault.
    #[must_use]
    pub fn new(file: PathBuf) -> Self {
        let (logins, never) = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .map(|kept| (Self::kept_logins(&kept), Self::kept_origins(&kept)))
            .unwrap_or_default();
        Self {
            file,
            logins,
            never,
        }
    }

    /// The entries of the right shape in what the file holds.
    fn kept_logins(kept: &Value) -> Vec<Kept> {
        let entries = kept.get("logins").and_then(Value::as_array);
        entries
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| {
                let origin = entry.get("origin")?.as_str()?.to_string();
                let sealed = STANDARD.decode(entry.get("sealed")?.as_str()?).ok()?;
                let saved = entry.get("saved").and_then(Value::as_u64).unwrap_or(0);
                Some(Kept {
                    origin,
                    sealed,
                    saved,
                })
            })
            .collect()
    }

    /// The origins in what the file holds that are never to be offered for.
    fn kept_origins(kept: &Value) -> BTreeSet<String> {
        let origins = kept.get("never").and_then(Value::as_array);
        origins
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|origin| origin.as_str().map(ToString::to_string))
            .collect()
    }

    /// Writes the vault to its file whole.
    fn write(&self) -> io::Result<()> {
        let logins: Vec<Value> = self
            .logins
            .iter()
            .map(|kept| {
                json!({
                    "origin": kept.origin,
                    "sealed": STANDARD.encode(&kept.sealed),
                    "saved": kept.saved,
                })
            })
            .collect();
        let whole = json!({ "version": 1, "logins": logins, "never": self.never });
        write_private(&self.file, whole.to_string().as_bytes())
    }

    /// Opens one kept login; nothing when it no longer opens, as after the key changed.
    fn open(key: &Key, kept: &Kept) -> Option<Login> {
        let text = seal::open(key, &kept.sealed).ok()?;
        let opened: Value = serde_json::from_str(&text).ok()?;
        let password = opened.get("password")?.as_str()?.to_string();
        let username = opened
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        Some(Login { username, password })
    }

    /// The logins kept for `origin`, opened with `key`, in the order they were kept; one that no longer opens is left out.
    #[must_use]
    pub fn logins_of(&self, origin: &str, key: &Key) -> Vec<Login> {
        self.logins
            .iter()
            .filter(|kept| kept.origin == origin)
            .filter_map(|kept| Self::open(key, kept))
            .collect()
    }

    /// Whether `origin` has any login kept, without opening them.
    #[must_use]
    pub fn has(&self, origin: &str) -> bool {
        self.logins.iter().any(|kept| kept.origin == origin)
    }

    /// Whether the reader refused offers for `origin` for good.
    #[must_use]
    pub fn refused(&self, origin: &str) -> bool {
        self.never.contains(origin)
    }

    /// What keeping `login` for `origin` would do.
    #[must_use]
    pub fn compare(&self, origin: &str, login: &Login, key: &Key) -> Comparison {
        match self
            .logins_of(origin, key)
            .iter()
            .find(|kept| kept.username == login.username)
        {
            None => Comparison::New,
            Some(kept) if kept.password == login.password => Comparison::Same,
            Some(_) => Comparison::Update,
        }
    }

    /// Keeps `login` for `origin`, in place of one with the same user name, and writes the file; `now` is the time in milliseconds since the epoch.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    pub fn save(&mut self, origin: &str, login: &Login, now: u64, key: &Key) -> io::Result<()> {
        let text = json!({ "username": login.username, "password": login.password }).to_string();
        let sealed = seal::seal(key, &text);
        self.logins.retain(|kept| {
            kept.origin != origin
                || Self::open(key, kept).is_none_or(|opened| opened.username != login.username)
        });
        self.logins.push(Kept {
            origin: origin.to_string(),
            sealed,
            saved: now,
        });
        self.never.remove(origin);
        self.write()
    }

    /// Never offers to keep logins for `origin` again, and writes the file.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written.
    pub fn refuse(&mut self, origin: &str) -> io::Result<()> {
        self.never.insert(origin.to_string());
        self.write()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A login with `username` and `password`.
    fn login(username: &str, password: &str) -> Login {
        Login {
            username: username.to_string(),
            password: password.to_string(),
        }
    }

    /// A scratch file name under the repository's ignored `build/` that no other test shares.
    fn scratch(name: &str) -> PathBuf {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/pm-browser-helper-tests")
            .join(format!("vault-{name}"));
        let _ = fs::remove_dir_all(&folder);
        folder.join("passwords.json")
    }

    /// Only web addresses have an origin.
    #[test]
    fn origins_are_those_of_web_addresses() {
        assert_eq!(origin_of("https://a.test/x?y#z"), "https://a.test");
        assert_eq!(origin_of("http://a.test:8080/"), "http://a.test:8080");
        assert_eq!(origin_of("file:///etc/passwd"), "");
        assert_eq!(origin_of("not an address"), "");
    }

    /// Logins are kept per user name, compared, replaced and read back after a restart.
    #[test]
    fn logins_are_kept_compared_and_reloaded() {
        let file = scratch("kept");
        let key: Key = seal::random();
        let mut vault = Vault::new(file.clone());
        let origin = "https://a.test";
        assert_eq!(
            vault.compare(origin, &login("me", "one"), &key),
            Comparison::New
        );
        vault.save(origin, &login("me", "one"), 1, &key).unwrap();
        vault.save(origin, &login("you", "two"), 2, &key).unwrap();
        assert_eq!(
            vault.compare(origin, &login("me", "one"), &key),
            Comparison::Same
        );
        assert_eq!(
            vault.compare(origin, &login("me", "other"), &key),
            Comparison::Update
        );
        vault.save(origin, &login("me", "other"), 3, &key).unwrap();
        let again = Vault::new(file.clone());
        let logins = again.logins_of(origin, &key);
        assert_eq!(logins, vec![login("you", "two"), login("me", "other")]);
        assert!(again.has(origin));
        assert!(!again.has("https://b.test"));
        assert!(again.logins_of(origin, &seal::random()).is_empty());
        let _ = fs::remove_dir_all(file.parent().unwrap());
    }

    /// The file holds no user name or password in the clear, is readable by its owner alone and leaves no part file.
    #[test]
    fn the_file_gives_nothing_away() {
        let file = scratch("private");
        let key: Key = seal::random();
        let mut vault = Vault::new(file.clone());
        vault
            .save("https://a.test", &login("alice", "s3cret-pass"), 1, &key)
            .unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("alice") && !text.contains("s3cret-pass"));
        assert!(text.contains("https://a.test"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(!file.with_extension("json.part").exists());
        let _ = fs::remove_dir_all(file.parent().unwrap());
    }

    /// A refused origin stays refused until a login is kept for it, and a broken file is an empty vault.
    #[test]
    fn refusals_last_and_broken_files_are_empty() {
        let file = scratch("never");
        let key: Key = seal::random();
        let mut vault = Vault::new(file.clone());
        vault.refuse("https://a.test").unwrap();
        assert!(Vault::new(file.clone()).refused("https://a.test"));
        vault
            .save("https://a.test", &login("me", "x"), 1, &key)
            .unwrap();
        assert!(!vault.refused("https://a.test"));
        fs::write(&file, "{ broken").unwrap();
        let broken = Vault::new(file.clone());
        assert!(!broken.has("https://a.test") && !broken.refused("https://a.test"));
        let _ = fs::remove_dir_all(file.parent().unwrap());
    }
}
