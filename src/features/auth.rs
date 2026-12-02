//! Authentication: users, sessions, and password-reset tokens.

use std::time::{SystemTime, UNIX_EPOCH};

use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::{SaltString, rand_core::OsRng},
};
use sha2::{Digest, Sha256};
use toasty::Model;
use topcoat::{Result, context::Cx};

use crate::db::db;

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A registered user. Only the Argon2 hash of the password is stored.
#[derive(Debug, Model)]
pub struct User {
    #[key]
    #[auto]
    pub id: u64,

    #[unique]
    pub email: String,

    pub password_hash: String,
}

/// A server-side session. The cookie holds the raw token; only its hash is
/// stored so a database leak cannot be used to impersonate users.
#[derive(Debug, Model)]
pub struct Session {
    #[key]
    #[auto]
    pub id: u64,

    #[index]
    pub user_id: u64,

    #[unique]
    pub token_hash: String,

    pub expires_at: i64,
}

/// A single-use password reset token.
#[derive(Debug, Model)]
pub struct PasswordResetToken {
    #[key]
    #[auto]
    pub id: u64,

    #[index]
    pub user_id: u64,

    #[unique]
    pub token_hash: String,

    pub expires_at: i64,

    pub used: bool,
}

impl User {
    pub async fn find_by_email(cx: &Cx, email: &str) -> Result<Option<User>> {
        let mut db = db(cx);
        let user = User::filter_by_email(email.to_owned())
            .first()
            .exec(&mut db)
            .await
            .ok()
            .flatten();
        Ok(user)
    }

    pub async fn create_account(cx: &Cx, email: &str, password: &str) -> Result<User> {
        let password_hash = hash_password(password)?;
        toasty::create!(User {
            email: email.to_owned(),
            password_hash
        })
        .exec(&mut db(cx))
        .await?;
        // Fetch the just-created row.
        User::filter_by_email(email.to_owned())
            .first()
            .exec(&mut db(cx))
            .await?
            .ok_or_else(|| topcoat::Error::msg("user not found"))
    }
}

pub fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| topcoat::Error::msg(e.to_string()))?
        .to_string();
    Ok(hash)
}

pub fn verify_password(hash: &str, password: &str) -> bool {
    let parsed = match PasswordHash::new(hash) {
        Ok(h) => h,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Creates a session for `user_id`, returning the raw token to put in a cookie.
pub async fn create_session(cx: &Cx, user_id: u64) -> Result<String> {
    let raw = uuid::Uuid::new_v4().to_string();
    let token_hash = hash_token(&raw);
    let expires_at = now() + 60 * 60 * 24 * 30;
    toasty::create!(Session {
        user_id,
        token_hash,
        expires_at
    })
    .exec(&mut db(cx))
    .await?;
    Ok(raw)
}

pub async fn user_from_session_token(cx: &Cx, token: &str) -> Result<Option<User>> {
    let token_hash = hash_token(token);
    let mut db = db(cx);
    let session = match Session::filter_by_token_hash(token_hash)
        .first()
        .exec(&mut db)
        .await
    {
        Ok(Some(s)) => s,
        _ => return Ok(None),
    };
    if session.expires_at < now() {
        return Ok(None);
    }
    User::get_by_id(&mut db, &session.user_id)
        .await
        .map(Some)
        .or(Ok(None))
}

pub async fn delete_session(cx: &Cx, token: &str) -> Result<()> {
    let token_hash = hash_token(token);
    Session::filter_by_token_hash(token_hash)
        .delete()
        .exec(&mut db(cx))
        .await?;
    Ok(())
}

pub async fn delete_all_sessions_for_user(cx: &Cx, user_id: u64) -> Result<()> {
    Session::filter_by_user_id(user_id)
        .delete()
        .exec(&mut db(cx))
        .await?;
    Ok(())
}

pub async fn create_password_reset_token(cx: &Cx, user_id: u64) -> Result<String> {
    let raw = uuid::Uuid::new_v4().to_string();
    let token_hash = hash_token(&raw);
    let expires_at = now() + 60 * 60; // 1 hour
    toasty::create!(PasswordResetToken {
        user_id,
        token_hash,
        expires_at,
        used: false
    })
    .exec(&mut db(cx))
    .await?;
    Ok(raw)
}

pub async fn verify_password_reset_token(
    cx: &Cx,
    token: &str,
) -> Result<Option<(PasswordResetToken, User)>> {
    let token_hash = hash_token(token);
    let mut db = db(cx);
    let prt = match PasswordResetToken::filter_by_token_hash(token_hash)
        .first()
        .exec(&mut db)
        .await
    {
        Ok(Some(t)) => t,
        _ => return Ok(None),
    };
    if prt.used || prt.expires_at < now() {
        return Ok(None);
    }
    let user = match User::get_by_id(&mut db, &prt.user_id).await {
        Ok(u) => u,
        Err(_) => return Ok(None),
    };
    Ok(Some((prt, user)))
}

pub async fn consume_password_reset_token(cx: &Cx, token_id: u64) -> Result<()> {
    let mut db = db(cx);
    let mut prt = PasswordResetToken::get_by_id(&mut db, &token_id).await?;
    prt.update().used(true).exec(&mut db).await?;
    Ok(())
}

fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    format!("{:x}", hasher.finalize())
}