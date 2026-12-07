//! Key/value preferences stored as JSON.

use rusqlite::{params, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};

use crate::{Database, StorageResult};

impl Database {
    /// The stored value, or `None` if never set.
    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> StorageResult<Option<T>> {
        let raw: Option<String> = self
            .conn()
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> StorageResult<()> {
        let json = serde_json::to_string(value)?;
        self.conn().execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, json, chrono::Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_overwrites() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.get_setting::<Vec<String>>("terms").unwrap(), None);
        db.set_setting("terms", &vec!["a".to_string()]).unwrap();
        db.set_setting("terms", &vec!["b".to_string(), "c".to_string()])
            .unwrap();
        assert_eq!(
            db.get_setting::<Vec<String>>("terms").unwrap(),
            Some(vec!["b".to_string(), "c".to_string()])
        );
    }
}
