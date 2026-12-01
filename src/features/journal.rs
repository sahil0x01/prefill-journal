//! Encrypted journal entries. The server stores only ciphertext.

use topcoat::{Result, context::Cx};
use uuid::Uuid;

use crate::db;
use crate::features::user;

#[derive(Debug, Clone)]
pub struct JournalEntry {
    pub id: Uuid,
    pub user_id: Uuid,
    pub title: String,
    pub ciphertext: String,
    pub iv: String,
    pub salt: String,
    pub created_at: String,
}

impl JournalEntry {
    pub async fn list_for_user(cx: &Cx, user_id: Uuid) -> Result<Vec<JournalEntry>> {
        let pool = db::pool(cx);
        let rows: Vec<(Uuid, Uuid, String, String, String, String, chrono::DateTime<chrono::Utc>)> =
            sqlx::query_as(
                "SELECT id, user_id, title, ciphertext, iv, salt, created_at FROM journal_entries WHERE user_id = $1 ORDER BY created_at DESC",
            )
            .bind(user_id)
            .fetch_all(&pool)
            .await
            .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;

        Ok(rows
            .into_iter()
            .map(
                |(id, user_id, title, ciphertext, iv, salt, created_at)| JournalEntry {
                    id,
                    user_id,
                    title,
                    ciphertext,
                    iv,
                    salt,
                    created_at: created_at.timestamp().to_string(),
                },
            )
            .collect())
    }

    pub async fn create_entry(
        cx: &Cx,
        user_id: Uuid,
        title: &str,
        ciphertext: &str,
        iv: &str,
        salt: &str,
    ) -> Result<JournalEntry> {
        let pool = db::pool(cx);
        let row: (Uuid, Uuid, String, String, String, String, chrono::DateTime<chrono::Utc>) =
            sqlx::query_as(
                "INSERT INTO journal_entries (user_id, title, ciphertext, iv, salt) VALUES ($1, $2, $3, $4, $5) RETURNING id, user_id, title, ciphertext, iv, salt, created_at",
            )
            .bind(user_id)
            .bind(title)
            .bind(ciphertext)
            .bind(iv)
            .bind(salt)
            .fetch_one(&pool)
            .await
            .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;

        Ok(JournalEntry {
            id: row.0,
            user_id: row.1,
            title: row.2,
            ciphertext: row.3,
            iv: row.4,
            salt: row.5,
            created_at: row.6.timestamp().to_string(),
        })
    }

    pub async fn delete_entry(cx: &Cx, user_id: Uuid, id: Uuid) -> Result<()> {
        let pool = db::pool(cx);
        sqlx::query("DELETE FROM journal_entries WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user_id)
            .execute(&pool)
            .await
            .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;
        Ok(())
    }
}

// helper to get current user id from feature
pub async fn current_user_id(cx: &Cx) -> Result<Option<Uuid>> {
    Ok(user::current_user(cx).await?.map(|u| u.id))
}
