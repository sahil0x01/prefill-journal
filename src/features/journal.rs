//! Encrypted journal entries. The server stores only ciphertext.

use topcoat::{Result, context::Cx};

use crate::db::db;

#[derive(Debug, toasty::Model)]
pub struct JournalEntry {
    #[key]
    #[auto]
    pub id: u64,

    /// Encrypted title (base64).
    pub title: String,

    /// Encrypted body (base64).
    pub ciphertext: String,

    /// Base64 IV.
    pub iv: String,

    /// Base64 salt for key derivation.
    pub salt: String,

    pub created_at: String,
}

impl JournalEntry {
    pub async fn list_all(cx: &Cx) -> Result<Vec<JournalEntry>> {
        let entries = JournalEntry::all()
            .order_by(JournalEntry::fields().id().desc())
            .exec(&mut db(cx))
            .await?;
        Ok(entries)
    }

    pub async fn create_entry(
        cx: &Cx,
        title: &str,
        ciphertext: &str,
        iv: &str,
        salt: &str,
    ) -> Result<JournalEntry> {
        let created_at = format!("{}", std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0));
        let entry = toasty::create!(JournalEntry {
            title: title.to_owned(),
            ciphertext: ciphertext.to_owned(),
            iv: iv.to_owned(),
            salt: salt.to_owned(),
            created_at,
        })
        .exec(&mut db(cx))
        .await?;
        Ok(entry)
    }

    pub async fn delete_entry(cx: &Cx, id: u64) -> Result<()> {
        JournalEntry::filter_by_id(id).delete().exec(&mut db(cx)).await?;
        Ok(())
    }
}
