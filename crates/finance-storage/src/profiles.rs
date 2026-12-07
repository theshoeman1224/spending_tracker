//! Import profiles saved from the import wizard.

use chrono::Utc;
use finance_core::{ColumnMapping, Id, ImportProfile};
use rusqlite::params;

use crate::db::Database;
use crate::error::{StorageError, StorageResult};

impl Database {
    pub fn list_user_profiles(&self) -> StorageResult<Vec<ImportProfile>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, name, institution, signature_json, mapping_json
             FROM import_profiles ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, Id>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        rows.map(|row| {
            let (id, name, institution, signature, mapping) = row?;
            Ok(ImportProfile {
                id: format!("user:{id}"),
                name,
                institution,
                signature: serde_json::from_str(&signature)?,
                mapping: serde_json::from_str(&mapping)?,
            })
        })
        .collect()
    }

    /// Create a profile, or replace the one with the same name.
    pub fn save_user_profile(
        &mut self,
        name: &str,
        institution: Option<&str>,
        signature: &[String],
        mapping: &ColumnMapping,
    ) -> StorageResult<ImportProfile> {
        let name = name.trim();
        if name.is_empty() {
            return Err(StorageError::invalid("Enter a name for the layout."));
        }
        if signature.is_empty() {
            return Err(StorageError::invalid_fix(
                "This file has no header row, so its layout can't be recognized later.",
                "Untick “Save this layout” and import the file as it is.",
            ));
        }
        self.conn().execute(
            "INSERT INTO import_profiles (name, institution, signature_json, mapping_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(name) DO UPDATE SET institution = excluded.institution,
                 signature_json = excluded.signature_json, mapping_json = excluded.mapping_json",
            params![
                name,
                institution.map(str::trim).filter(|s| !s.is_empty()),
                serde_json::to_string(signature)?,
                serde_json::to_string(mapping)?,
                Utc::now(),
            ],
        )?;
        self.list_user_profiles()?
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .ok_or(StorageError::Bug(
                "import layout missing right after saving".into(),
            ))
    }

    /// `id` is the numeric part of `user:<id>`.
    pub fn delete_user_profile(&mut self, id: Id) -> StorageResult<()> {
        if self
            .conn()
            .execute("DELETE FROM import_profiles WHERE id = ?1", [id])?
            == 0
        {
            return Err(StorageError::NotFound {
                entity: "import profile",
                id,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_core::AmountSpec;

    fn mapping(negate: bool) -> ColumnMapping {
        ColumnMapping {
            date: "Posted On".into(),
            description: "Payee".into(),
            amount: AmountSpec::Single {
                column: "Amt".into(),
                negate,
            },
            external_id: None,
            category: None,
            date_format: Some("%Y-%m-%d".into()),
        }
    }

    #[test]
    fn save_replace_list_delete() {
        let mut db = Database::open_in_memory().unwrap();
        let sig = vec!["Posted On".to_string(), "Payee".into(), "Amt".into()];
        let p = db
            .save_user_profile(" My CU ", Some("Credit Union"), &sig, &mapping(false))
            .unwrap();
        assert!(p.id.starts_with("user:"));
        assert_eq!(p.name, "My CU");

        let p2 = db
            .save_user_profile("my cu", None, &sig, &mapping(true))
            .unwrap();
        assert_eq!(p2.id, p.id, "same name (case-insensitive) replaces");
        assert_eq!(p2.mapping, mapping(true));
        assert_eq!(db.list_user_profiles().unwrap().len(), 1);

        assert!(matches!(
            db.save_user_profile("x", None, &[], &mapping(false)),
            Err(StorageError::Invalid { .. })
        ));
        assert!(matches!(
            db.save_user_profile(" ", None, &sig, &mapping(false)),
            Err(StorageError::Invalid { .. })
        ));

        let id: Id = p.id.trim_start_matches("user:").parse().unwrap();
        db.delete_user_profile(id).unwrap();
        assert!(db.list_user_profiles().unwrap().is_empty());
        assert!(matches!(
            db.delete_user_profile(id),
            Err(StorageError::NotFound { .. })
        ));
    }
}
