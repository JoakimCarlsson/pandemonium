//! The primary password that seals saved logins where the system's keychain cannot.
//!
//! The password is never kept. A key is derived from it with scrypt and a salt
//! kept in a file beside a verifier, a known text sealed with the key, so a
//! typed password can be checked without keeping anything that opens the
//! logins. The key is held only while the logins are unlocked. Deriving is slow
//! by design, so it is a function of its own that callers run off the UI
//! thread; everything else here is quick and needs no engine.

use std::fs;
use std::io;
use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use scrypt::Params;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use super::seal::{self, Key};
use super::vault::write_private;

/// The text the verifier seals.
const VERIFIED: &str = "pandemonium saved logins";

/// The fewest characters a new primary password has.
pub const SHORTEST: usize = 8;

/// The length of the salt, in bytes.
const SALT: usize = 16;

/// The cost of scrypt: the rounds as a power of two, the block size and the lanes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cost {
    /// The base-two logarithm of the rounds.
    pub log_n: u8,
    /// The block size.
    pub r: u32,
    /// The lanes.
    pub p: u32,
}

impl Cost {
    /// The cost of a new primary password: 2^15 rounds, blocks of 8, one lane, about 32 MiB of memory.
    pub const STANDARD: Self = Self {
        log_n: 15,
        r: 8,
        p: 1,
    };
}

/// What deriving the key of a primary password needs.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The salt.
    pub salt: Vec<u8>,
    /// The cost of scrypt.
    pub cost: Cost,
}

/// Derives the key of `password`, as typed, with `setup`.
///
/// # Errors
///
/// Fails when scrypt refuses the cost.
pub fn derive(password: &str, setup: &Setup) -> Result<Key, String> {
    let params = Params::new(setup.cost.log_n, setup.cost.r, setup.cost.p)
        .map_err(|error| error.to_string())?;
    let mut key = [0_u8; 32];
    let normal: String = password.nfc().collect();
    scrypt::scrypt(normal.as_bytes(), &setup.salt, &params, &mut key)
        .map_err(|error| error.to_string())?;
    Ok(key)
}

/// The primary password's file as it is read.
#[derive(Clone, Debug)]
struct Kept {
    /// What the key derives from.
    setup: Setup,
    /// [`VERIFIED`] sealed with the key.
    verifier: Vec<u8>,
}

/// The primary password kept in one file, and the key while the logins are unlocked.
pub struct PrimaryLock {
    /// Where the salt and verifier are kept.
    file: PathBuf,
    /// The key, while unlocked.
    key: Option<Key>,
    /// What the file holds, once a primary password is set.
    kept: Option<Kept>,
}

impl PrimaryLock {
    /// The lock whose salt and verifier are kept in `file`, which is read when there is one.
    #[must_use]
    pub fn new(file: PathBuf) -> Self {
        let kept = Self::read(&file);
        Self {
            file,
            key: None,
            kept,
        }
    }

    /// What the file holds, when it is of the right shape.
    fn read(file: &PathBuf) -> Option<Kept> {
        let kept: Value = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
        let number = |name: &str| kept.get(name).and_then(Value::as_u64).filter(|n| *n > 0);
        let rounds = number("N")?;
        if !rounds.is_power_of_two() {
            return None;
        }
        let cost = Cost {
            log_n: u8::try_from(rounds.trailing_zeros()).ok()?,
            r: u32::try_from(number("r")?).ok()?,
            p: u32::try_from(number("p")?).ok()?,
        };
        let salt = STANDARD.decode(kept.get("salt")?.as_str()?).ok()?;
        let verifier = STANDARD.decode(kept.get("verifier")?.as_str()?).ok()?;
        Some(Kept {
            setup: Setup { salt, cost },
            verifier,
        })
    }

    /// Whether a primary password is set.
    #[must_use]
    pub fn is_set(&self) -> bool {
        self.kept.is_some()
    }

    /// The key, while the logins are unlocked.
    #[must_use]
    pub fn key(&self) -> Option<&Key> {
        self.key.as_ref()
    }

    /// What a typed password must be derived with to unlock, when a primary password is set.
    #[must_use]
    pub fn unlock_setup(&self) -> Option<Setup> {
        self.kept.as_ref().map(|kept| kept.setup.clone())
    }

    /// Unlocks with `key`, derived from what the reader typed; returns whether it opens the verifier.
    pub fn finish_unlock(&mut self, key: Key) -> bool {
        let Some(kept) = &self.kept else {
            return false;
        };
        if seal::open(&key, &kept.verifier).as_deref() != Ok(VERIFIED) {
            return false;
        }
        self.key = Some(key);
        true
    }

    /// The setup for a new primary password, a fresh salt with the standard cost.
    ///
    /// # Errors
    ///
    /// Fails with what to tell the reader when one is set already or `password` is too short.
    pub fn begin_create(&self, password: &str) -> Result<Setup, String> {
        if self.kept.is_some() {
            return Err("A primary password is set already.".to_string());
        }
        if password.chars().count() < SHORTEST {
            return Err(format!("Use at least {SHORTEST} characters."));
        }
        Ok(Setup {
            salt: seal::random::<SALT>().to_vec(),
            cost: Cost::STANDARD,
        })
    }

    /// Sets the primary password whose key, derived with `setup`, is `key`: writes the file and unlocks.
    ///
    /// # Errors
    ///
    /// Fails when the file cannot be written; nothing is set then.
    pub fn finish_create(&mut self, setup: Setup, key: Key) -> io::Result<()> {
        let verifier = seal::seal(&key, VERIFIED);
        let rounds = 1_u64 << setup.cost.log_n;
        let whole = json!({
            "version": 1,
            "salt": STANDARD.encode(&setup.salt),
            "N": rounds,
            "r": setup.cost.r,
            "p": setup.cost.p,
            "verifier": STANDARD.encode(&verifier),
        });
        write_private(&self.file, whole.to_string().as_bytes())?;
        self.kept = Some(Kept { setup, verifier });
        self.key = Some(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// A cost low enough for a test to run quickly.
    const CHEAP: Cost = Cost {
        log_n: 4,
        r: 8,
        p: 1,
    };

    /// A lock kept in a file under the repository's ignored `build/` that no other test shares.
    fn lock(name: &str) -> PrimaryLock {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../build/pm-browser-helper-tests")
            .join(format!("primary-{name}"));
        let _ = fs::remove_dir_all(&folder);
        PrimaryLock::new(folder.join("primary.key.json"))
    }

    /// A primary password is set once, is at least eight characters, and opens again after a restart only with the same password.
    #[test]
    fn a_password_is_set_then_unlocks() {
        let mut first = lock("set");
        assert!(first.begin_create("short").is_err());
        let mut setup = first.begin_create("correct horse").unwrap();
        setup.cost = CHEAP;
        let key = derive("correct horse", &setup).unwrap();
        first.finish_create(setup, key).unwrap();
        assert!(first.key().is_some() && first.is_set());
        assert!(first.begin_create("another one").is_err());
        let file = first.file.clone();
        let mut again = PrimaryLock::new(file.clone());
        assert!(again.is_set() && again.key().is_none());
        let setup = again.unlock_setup().unwrap();
        assert!(!again.finish_unlock(derive("wrong horse", &setup).unwrap()));
        assert!(again.key().is_none());
        assert!(again.finish_unlock(derive("correct horse", &setup).unwrap()));
        assert_eq!(again.key(), Some(&key));
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("correct horse"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = fs::remove_dir_all(file.parent().unwrap());
    }

    /// A file of the wrong shape is no primary password.
    #[test]
    fn a_broken_file_is_no_password() {
        let first = lock("broken");
        fs::create_dir_all(first.file.parent().unwrap()).unwrap();
        fs::write(&first.file, r#"{"salt": 3}"#).unwrap();
        assert!(!PrimaryLock::new(first.file.clone()).is_set());
        let _ = fs::remove_dir_all(first.file.parent().unwrap());
    }
}
