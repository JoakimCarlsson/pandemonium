//! The system's keychain, which holds the key that seals saved logins.
//!
//! One random key is kept in the keychain under the name of this helper: the
//! Keychain on macOS, the Credential Manager on Windows and the Secret Service
//! on other systems. A system without one, such as a desktop with no keyring,
//! gives an error, and the logins are sealed by a primary password instead.

use keyring::Entry;

use super::seal::{self, Key};

/// The environment variable that, set to `off`, keeps the helper from using the keychain, so the primary password seals the logins.
pub const VARIABLE: &str = "PANDEMONIUM_BROWSER_KEYCHAIN";

/// The service the key is kept under.
const SERVICE: &str = "pandemonium-browser";

/// The name of the key.
const NAME: &str = "saved-logins-key";

/// Whether `setting`, the value of [`VARIABLE`], keeps the keychain from being used.
#[must_use]
pub fn declined(setting: Option<&str>) -> bool {
    setting.is_some_and(|value| value.trim().eq_ignore_ascii_case("off"))
}

/// The key that seals saved logins, made and kept in the keychain the first time.
///
/// Blocks while the keychain answers, so it must not run on the engine's UI
/// thread.
///
/// # Errors
///
/// Fails with why when the keychain is declined, not there, locked beyond
/// opening, or holds something that is not a key.
pub fn vault_key() -> Result<Key, String> {
    if declined(std::env::var(VARIABLE).ok().as_deref()) {
        return Err(format!("{VARIABLE} is off"));
    }
    let entry = Entry::new(SERVICE, NAME).map_err(|error| error.to_string())?;
    match entry.get_secret() {
        Ok(secret) => Key::try_from(secret.as_slice())
            .map_err(|_| "the keychain holds a key of the wrong size".to_string()),
        Err(keyring::Error::NoEntry) => {
            let key: Key = seal::random();
            entry.set_secret(&key).map_err(|error| error.to_string())?;
            Ok(key)
        }
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only `off`, in any case, declines the keychain.
    #[test]
    fn only_off_declines() {
        assert!(declined(Some("off")));
        assert!(declined(Some(" OFF ")));
        assert!(!declined(Some("on")));
        assert!(!declined(None));
    }
}
