//! The SQLCipher database key lives in the OS keychain (Secret Service on Linux,
//! Keychain on macOS, Credential Manager on Windows), never on disk next to the DB.

use std::fmt::Write as _;

use thiserror::Error;

const SERVICE: &str = "spending-tracker";
const USER: &str = "database-key";

/// Set this to use a key without the keychain (headless use, recovery, CI).
pub const KEY_ENV_VAR: &str = "SPENDING_TRACKER_DB_KEY";

#[derive(Debug, Error)]
pub enum KeyError {
    #[error(
        "the database exists but its key is missing from the OS keychain \
         (service \"{SERVICE}\", user \"{USER}\"). Restore the key from your backup, or set \
         {KEY_ENV_VAR}. A new key will not be generated because it could not open the existing data."
    )]
    Missing,
    #[error(
        "OS keychain error: {0}. Is a Secret Service provider (GNOME Keyring / KWallet) running?"
    )]
    Keychain(#[from] keyring::Error),
    #[error("the keychain accepted the new key but did not return it; refusing to create a database that could not be reopened")]
    NotPersisted,
    #[error("could not generate a random key: {0}")]
    Random(String),
}

/// Fetch the database key, generating and storing one only when no database exists yet.
pub fn database_key(db_exists: bool) -> Result<String, KeyError> {
    if let Ok(key) = std::env::var(KEY_ENV_VAR) {
        if !key.is_empty() {
            return Ok(key);
        }
    }

    let entry = keyring::Entry::new(SERVICE, USER)?;
    match entry.get_password() {
        Ok(key) => Ok(key),
        Err(keyring::Error::NoEntry) if !db_exists => {
            let key = generate_key()?;
            entry.set_password(&key)?;
            // Some backends accept writes they don't keep; check before data depends on it.
            match entry.get_password() {
                Ok(stored) if stored == key => Ok(key),
                _ => Err(KeyError::NotPersisted),
            }
        }
        Err(keyring::Error::NoEntry) => Err(KeyError::Missing),
        Err(e) => Err(e.into()),
    }
}

/// 256 random bits, hex-encoded.
fn generate_key() -> Result<String, KeyError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| KeyError::Random(e.to_string()))?;
    let mut hex = String::with_capacity(64);
    for b in bytes {
        write!(hex, "{b:02x}").expect("writing to a String cannot fail");
    }
    Ok(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_keys_are_hex_and_unique() {
        let a = generate_key().unwrap();
        let b = generate_key().unwrap();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }
}
