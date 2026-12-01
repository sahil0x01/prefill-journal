//! Users and sessions.

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use argon2::Argon2;
use sqlx::PgPool;
use topcoat::{Result, context::Cx, session};
use uuid::Uuid;

use crate::db;

#[derive(Clone, Debug)]
pub struct User {
    pub id: Uuid,
    pub email: String,
}

pub async fn create_user(cx: &Cx, email: &str, password: &str) -> Result<User> {
    let pool = db::pool(cx);
    let hash = Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|e| <topcoat::Error as From<argon2::password_hash::Error>>::from(e))?
        .to_string();

    let row = sqlx::query_as::<_, (Uuid, String)>(
        "INSERT INTO users (email, password_hash) VALUES ($1, $2) RETURNING id, email",
    )
    .bind(email)
    .bind(hash)
    .fetch_one(&pool)
    .await
    .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;

    Ok(User {
        id: row.0,
        email: row.1,
    })
}

pub async fn verify_user(cx: &Cx, email: &str, password: &str) -> Result<Option<User>> {
    let pool = db::pool(cx);
    let row: Option<(Uuid, String, String)> =
        sqlx::query_as("SELECT id, email, password_hash FROM users WHERE email = $1")
            .bind(email)
            .fetch_optional(&pool)
            .await
            .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;

    let Some((id, email, hash)) = row else {
        return Ok(None);
    };

    let parsed = PasswordHash::new(&hash).map_err(|e| <topcoat::Error as From<argon2::password_hash::phc::Error>>::from(e))?;
    if Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
    {
        Ok(Some(User { id, email }))
    } else {
        Ok(None)
    }
}

pub async fn start_session(cx: &Cx, user_id: Uuid) -> Result<()> {
    let pool = db::pool(cx);
    let session = session::start(cx).await?;
    let hash_bytes: Vec<u8> = session.token_hash.as_ref().to_vec(); // placeholder
    let expires = chrono::DateTime::<chrono::Utc>::from(session.expires_at);
    sqlx::query("INSERT INTO sessions (user_id, token_hash, expires_at) VALUES ($1, $2, $3)")
        .bind(user_id)
        .bind(hash_bytes)
        .bind(expires)
        .execute(&pool)
        .await
        .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;
    Ok(())
}

pub async fn current_user(cx: &Cx) -> Result<Option<User>> {
    let pool = db::pool(cx);
    let Some(hash) = session::token_hash(cx).await? else {
        return Ok(None);
    };
    let hash_bytes: Vec<u8> = hash.as_ref().to_vec(); // placeholder
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT u.id, u.email FROM users u JOIN sessions s ON s.user_id = u.id WHERE s.token_hash = $1 AND s.expires_at > now()",
    )
    .bind(hash_bytes)
    .fetch_optional(&pool)
    .await
    .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;
    Ok(row.map(|(id, email)| User { id, email }))
}

pub async fn end_session(cx: &Cx) -> Result<()> {
    let pool = db::pool(cx);
    if let Some(hash) = session::stop(cx).await? {
        let hash_bytes: Vec<u8> = hash.as_ref().to_vec(); // placeholder
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(hash_bytes)
            .execute(&pool)
            .await
            .map_err(|e| <topcoat::Error as From<sqlx::Error>>::from(e))?;
    }
    Ok(())
}