mod auth;
mod journal;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use toasty::Db;
use topcoat::cookie::Cookies;
use topcoat::router::RouterBuilderDiscoverExt;
use topcoat::{
    Result,
    context::{Cx, context},
    cookie::CookieLayer,
    mail::{FileTransport, Mailer, SmtpTransport},
    router::{Slot, href, layout, module_router, page, route},
    session::{self, TokenHash},
    view::{View, view},
};

pub fn app_url() -> String {
    std::env::var("APP_URL").unwrap_or_else(|_| "http://127.0.0.1:3000".to_string())
}

#[tokio::main]
async fn main() {
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:prefill.db".to_string());

    let db = Db::builder()
        .models(toasty::models!(crate::*))
        .connect(&database_url)
        .await
        .unwrap();

    if let Err(err) = db.push_schema().await {
        // Allow restarting against a database whose schema is already present.
        // Toasty's push_schema is not idempotent, so a second boot would
        // otherwise fail with "table already exists".
        if !err.to_string().contains("already exists") {
            panic!("push_schema failed: {err}");
        }
    }

    let mailer = build_mailer();

    topcoat::start(
        module_router!()
            .discover()
            .layer(CookieLayer::new())
            .with(db)
            .with(SessionStore::default())
            .with(topcoat::session::SessionTokenStore::new(
                AppCookieTokenStore::new(std::env::var("PREFILL_INSECURE_COOKIES").is_err()),
            ))
            .with(mailer)
            .build(),
    )
    .await
    .unwrap();
}

fn build_mailer() -> Mailer {
    if let Some(key) = std::env::var("RESEND_API_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
    {
        let host = std::env::var("SMTP_HOST").unwrap_or_else(|_| "smtp.resend.com".to_string());
        let port: u16 = std::env::var("SMTP_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(587);
        let username = std::env::var("SMTP_USERNAME").unwrap_or_else(|_| "resend".to_string());
        let transport = SmtpTransport::starttls(&host)
            .unwrap()
            .port(port)
            .credentials(username, key)
            .build();
        Mailer::new(transport)
    } else {
        let outbox = std::env::var("MAIL_OUTBOX").unwrap_or_else(|_| "outbox".to_string());
        Mailer::new(FileTransport::new(outbox))
    }
}

#[derive(Debug, toasty::Model)]
pub(crate) struct User {
    #[key]
    #[auto]
    id: u64,

    #[unique]
    email: String,

    password_hash: String,

    verified: bool,

    verification_token: Option<String>,

    reset_token: Option<String>,

    reset_expires: i64,
}

#[derive(Debug, toasty::Model)]
pub(crate) struct Entry {
    #[key]
    #[auto]
    id: u64,

    user_id: u64,

    title: String,

    content: String,

    created_at: i64,
}

fn db(cx: &Cx) -> Db {
    context::<Db>(cx).clone()
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn new_token() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn hash_password(password: &str) -> String {
    use argon2::{
        Argon2, PasswordHasher,
        password_hash::{SaltString, rand_core::OsRng},
    };
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .unwrap()
        .to_string()
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    use argon2::{Argon2, PasswordVerifier, password_hash::PasswordHash};
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

#[derive(Clone, Default)]
pub struct SessionStore {
    sessions: Arc<Mutex<HashMap<TokenHash, u64>>>,
}

impl SessionStore {
    pub fn insert(&self, hash: TokenHash, user_id: u64) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(hash, user_id);
    }

    pub fn get(&self, hash: &TokenHash) -> Option<u64> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(hash)
            .copied()
    }

    pub fn remove(&self, hash: &TokenHash) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(hash);
    }
}

#[derive(Clone)]
pub struct AppCookieTokenStore {
    secure: bool,
}

impl AppCookieTokenStore {
    pub fn new(secure: bool) -> Self {
        Self { secure }
    }
}

impl topcoat::session::TokenStore for AppCookieTokenStore {
    fn read<'a>(
        &'a self,
        cx: &'a Cx,
    ) -> topcoat::session::TokenStoreFuture<'a, Option<topcoat::session::Token>> {
        let secure = self.secure;
        Box::pin(async move {
            let name = if secure { "__Host-session" } else { "session" };
            let Some(cookie) = topcoat::cookie::cookies(cx).get(name) else {
                return Ok(None);
            };
            Ok(topcoat::session::Token::decode(cookie.value_trimmed()).ok())
        })
    }

    fn write<'a>(
        &'a self,
        cx: &'a Cx,
        token: topcoat::session::Token,
        max_age: std::time::Duration,
    ) -> topcoat::session::TokenStoreFuture<'a, ()> {
        let secure = self.secure;
        Box::pin(async move {
            let max_age = topcoat::cookie::time::Duration::try_from(max_age)?;
            let name = if secure { "__Host-session" } else { "session" };
            if secure {
                topcoat::cookie::cookies(cx)
                    .override_max_age(max_age)
                    .override_http_only(true)
                    .override_same_site(topcoat::cookie::SameSite::Lax)
                    .override_path("/")
                    .override_secure(true)
                    .override_prefix_host()
                    .add(topcoat::cookie::Cookie::new(name, token.encode()));
            } else {
                topcoat::cookie::cookies(cx)
                    .override_max_age(max_age)
                    .override_http_only(true)
                    .override_same_site(topcoat::cookie::SameSite::Lax)
                    .override_path("/")
                    .override_secure(false)
                    .add(topcoat::cookie::Cookie::new(name, token.encode()));
            }
            Ok(())
        })
    }

    fn delete<'a>(&'a self, cx: &'a Cx) -> topcoat::session::TokenStoreFuture<'a, ()> {
        let secure = self.secure;
        Box::pin(async move {
            let name = if secure { "__Host-session" } else { "session" };
            if secure {
                topcoat::cookie::cookies(cx)
                    .override_secure(true)
                    .remove(topcoat::cookie::Cookie::new(name, ""));
            } else {
                topcoat::cookie::cookies(cx)
                    .override_secure(false)
                    .remove(topcoat::cookie::Cookie::new(name, ""));
            }
            Ok(())
        })
    }
}

pub(crate) async fn current_user(cx: &Cx) -> Result<Option<User>> {
    let Some(token_hash) = session::token_hash(cx).await? else {
        return Ok(None);
    };
    let Some(user_id) = context::<SessionStore>(cx).get(&token_hash) else {
        return Ok(None);
    };
    let mut db = db(cx);
    Ok(User::get_by_id(&mut db, user_id).await.ok())
}

#[layout]
async fn root(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    let user = current_user(cx).await?;
    Ok(view! {
        <!DOCTYPE html>
        <html>
            <head>
                <title>"Prefill Journal"</title>
                topcoat::dev::script()
            </head>
            <body>
                <nav style="display:flex; gap:1rem; padding:1rem; border-bottom:1px solid #ccc;">
                    <a href=(href!(home))><strong>"Prefill Journal"</strong></a>
                    if let Some(u) = &user {
                        <a href=(href!(crate::journal::journal))>"Journal"</a>
                        <span>(u.email.clone())</span>
                        <form method="post" action=(href!(crate::auth::logout)) style="display:inline">
                            <button type="submit">"Log out"</button>
                        </form>
                    } else {
                        <a href=(href!(crate::auth::login_page))>"Log in"</a>
                        <a href=(href!(crate::auth::register_page))>"Register"</a>
                    }
                </nav>
                <main style="padding:1rem;">(slot)</main>
            </body>
        </html>
    })
}

#[page]
async fn home(cx: &Cx) -> Result<impl View> {
    let user = current_user(cx).await?;
    Ok(view! {
        <h1>"Prefill Journal"</h1>
        if let Some(u) = user {
            <p>"Welcome, "(u.email)"."</p>
            <p>"Your journal is coming soon."</p>
        } else {
            <p>"An open source, end-to-end encrypted journaling web app."</p>
            <p>
                <a href=(href!(crate::auth::login_page))>"Log in"</a>
                " or "
                <a href=(href!(crate::auth::register_page))>"create an account"</a>
                "."
            </p>
        }
    })
}

#[route(GET "/assets/tiptap.js")]
pub async fn tiptap_js(
    cx: &Cx,
) -> Result<topcoat::router::response::Response<topcoat::router::Body>> {
    let mut response = topcoat::router::response::Response::new(topcoat::router::Body::from(
        include_str!("../assets/tiptap.js"),
    ));
    response.headers_mut().insert(
        "content-type",
        http::HeaderValue::from_static("text/javascript; charset=utf-8"),
    );
    Ok(response)
}

#[route(GET "/health")]
pub async fn health(
    cx: &Cx,
) -> Result<topcoat::router::response::Response<topcoat::router::Body>> {
    let mut db = db(cx);
    User::all().exec(&mut db).await?;
    let mut response =
        topcoat::router::response::Response::new(topcoat::router::Body::from("ok"));
    response.headers_mut().insert(
        "content-type",
        http::HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    Ok(response)
}
