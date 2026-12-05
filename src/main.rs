mod auth;
mod journal;
mod media;
mod settings;
mod ui;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use http::header::{self, HeaderName, HeaderValue};
use sha2::{Digest, Sha256};
use toasty::Db;
use topcoat::metadata::Metadata;
use topcoat::router::response::response_headers;
use topcoat::router::{
    Body, Next, RouterBuilderDiscoverExt, Slot, href, layer, layout, module_router, page, route,
};
use topcoat::{
    Result,
    context::{Cx, context},
    cookie::{CookieLayer, Cookies},
    mail::{FileTransport, Mailer, SmtpTransport},
    router::response::Response,
    session::{self, TokenHash},
    view::{View, ViewExt, view},
};

/// Bump when any file in `assets/` changes. Asset URLs are content-versioned
/// and served with a long immutable cache lifetime.
pub const ASSET_VERSION: &str = "11";

pub fn app_url() -> String {
    std::env::var("APP_URL").unwrap_or_else(|_| "http://127.0.0.1:3000".to_string())
}

pub fn mail_from() -> String {
    std::env::var("MAIL_FROM").unwrap_or_else(|_| "noreply@example.com".to_string())
}

#[tokio::main]
async fn main() {
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:prefill.db".to_string());

    if refuse_demo_database(
        &database_url,
        &app_url(),
        std::env::var("HOST").ok().as_deref(),
        demo_override_enabled(),
    ) {
        panic!(
            "refusing to start with the committed demo database outside local mode; \
             set DATABASE_URL to a real database or set PREFILL_ALLOW_DEMO_DB=1 \
             if you really want to use the demo fixture"
        );
    }

    let mut db = Db::builder()
        .models(toasty::models!(crate::*))
        .connect(&database_url)
        .await
        .unwrap();

    apply_migrations(&mut db, &database_url).await;
    sweep_expired_sessions(&db).await;

    let mailer = build_mailer();
    let media_store = media::MediaStore::from_env();
    eprintln!("media storage: {}", media_store.label());

    topcoat::start(
        module_router!()
            .discover()
            .layer(CookieLayer::new())
            .with(db)
            .with(RateLimiter::default())
            .with(topcoat::session::SessionTokenStore::new(
                AppCookieTokenStore::new(secure_cookies()),
            ))
            .with(mailer)
            .with(media_store)
            .build(),
    )
    .await
    .unwrap();
}

async fn apply_migrations(db: &mut Db, database_url: &str) {
    let migrations = if database_url.starts_with("postgres") {
        toasty::embed_migrations!("migrations/postgres")
    } else {
        toasty::embed_migrations!("migrations/sqlite")
    };

    let Err(error) = migrations.apply(db).await else {
        return;
    };
    let message = error.to_string();
    // Databases created by the old push_schema path already have the initial
    // tables but no migration history. Record the baseline once and apply the
    // additive migrations that follow.
    let baseline_exists = message.contains("already exists")
        && (message.contains("users") || message.contains("relation"));
    if !baseline_exists {
        panic!("migration failed: {error}");
    }

    bootstrap_migration_history(db, database_url).await;
    if let Err(error) = migrations.apply(db).await {
        panic!("migration failed after baselining: {error}");
    }
}

async fn bootstrap_migration_history(db: &mut Db, database_url: &str) {
    let postgres = database_url.starts_with("postgres");
    let create = if postgres {
        "CREATE TABLE IF NOT EXISTS __toasty_migrations (id BIGINT PRIMARY KEY, name TEXT NOT NULL, applied_at TIMESTAMP NOT NULL)"
    } else {
        "CREATE TABLE IF NOT EXISTS __toasty_migrations (id INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at TEXT NOT NULL)"
    };
    toasty::sql::statement(create)
        .exec(db)
        .await
        .expect("create migration history table");

    let insert = if postgres {
        "INSERT INTO __toasty_migrations (id, name, applied_at) VALUES (1, '0000_initial.sql', NOW()) ON CONFLICT (id) DO NOTHING"
    } else {
        "INSERT OR IGNORE INTO __toasty_migrations (id, name, applied_at) VALUES (1, '0000_initial.sql', datetime('now'))"
    };
    toasty::sql::statement(insert)
        .exec(db)
        .await
        .expect("record baseline migration");
}

async fn sweep_expired_sessions(db: &Db) {
    let mut db = db.clone();
    if let Err(error) = Session::filter(Session::fields().expires_at().le(now()))
        .delete()
        .exec(&mut db)
        .await
    {
        eprintln!("session cleanup failed: {error}");
    }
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

    verification_expires: i64,

    reset_token: Option<String>,

    reset_expires: i64,

    vault_salt: Option<String>,

    vault_iterations: i64,

    vault_iv: Option<String>,

    vault_wrapped: Option<String>,
}

impl User {
    pub fn vault_configured(&self) -> bool {
        self.vault_iterations > 0
            && self.vault_salt.is_some()
            && self.vault_iv.is_some()
            && self.vault_wrapped.is_some()
    }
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

    encrypted: bool,
}

#[derive(Debug, toasty::Model)]
#[table = "media"]
pub(crate) struct Media {
    #[key]
    #[auto]
    id: u64,

    #[index]
    user_id: u64,

    #[index]
    entry_id: Option<u64>,

    #[unique]
    object_key: String,

    kind: String,

    mime: String,

    name: String,

    size_bytes: i64,

    created_at: i64,

    ready: bool,
}

#[derive(Debug, toasty::Model)]
pub(crate) struct Session {
    #[key]
    token_hash: String,

    #[index]
    user_id: u64,

    created_at: i64,

    expires_at: i64,
}

pub fn db(cx: &Cx) -> Db {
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

pub const SESSION_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;

/// Small in-process fixed-window limiter for authentication endpoints.
///
/// A single instance is enough for the default single-process deployment. A
/// future multi-replica deployment should move this to a shared store.
#[derive(Clone, Default)]
pub struct RateLimiter {
    hits: Arc<Mutex<HashMap<String, Vec<i64>>>>,
}

impl RateLimiter {
    /// Records a hit and returns false when the key has reached `limit` hits
    /// inside `window_seconds`.
    pub fn allow(&self, key: &str, limit: usize, window_seconds: i64) -> bool {
        let now = now();
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let entries = hits.entry(key.to_owned()).or_default();
        entries.retain(|hit| *hit > now - window_seconds);
        if entries.len() >= limit {
            return false;
        }
        entries.push(now);
        true
    }

    pub fn clear(&self, key: &str) {
        self.hits
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key);
    }
}

pub fn rate_key(cx: &Cx, action: &str) -> String {
    let address = topcoat::router::request::remote_addr(cx)
        .map(|address| address.ip().to_string())
        .unwrap_or_else(|| "unknown".to_owned());
    format!("{action}:{address}")
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn hash_token(token: &str) -> String {
    hex_encode(Sha256::digest(token.as_bytes()).as_slice())
}

fn session_token_hash(hash: &TokenHash) -> String {
    hex_encode(&hash[..])
}

/// Rotates the browser token and records the new session in the database.
pub(crate) async fn begin_session(cx: &Cx, user_id: u64) -> Result<()> {
    if let Some(previous) = session::stop(cx).await? {
        let mut db = db(cx);
        Session::filter(
            Session::fields()
                .token_hash()
                .eq(session_token_hash(&previous)),
        )
        .delete()
        .exec(&mut db)
        .await?;
    }
    let session = session::start(cx).await?;
    let mut db = db(cx);
    toasty::create!(Session {
        token_hash: session_token_hash(&session.token_hash),
        user_id,
        created_at: now(),
        expires_at: now() + SESSION_TTL_SECONDS,
    })
    .exec(&mut db)
    .await?;
    Ok(())
}

pub(crate) async fn end_session(cx: &Cx) -> Result<()> {
    if let Some(hash) = session::stop(cx).await? {
        let mut db = db(cx);
        Session::filter(Session::fields().token_hash().eq(session_token_hash(&hash)))
            .delete()
            .exec(&mut db)
            .await?;
    }
    Ok(())
}

pub(crate) async fn end_user_sessions(cx: &Cx, user_id: u64) -> Result<()> {
    let mut db = db(cx);
    Session::filter(Session::fields().user_id().eq(user_id))
        .delete()
        .exec(&mut db)
        .await?;
    Ok(())
}

fn secure_cookies_for(app_url: &str, insecure: Option<&str>) -> bool {
    if app_url.trim().to_ascii_lowercase().starts_with("https://") {
        return true;
    }
    matches!(
        insecure.map(str::trim),
        Some("0" | "false" | "FALSE" | "no" | "NO")
    )
}

pub fn secure_cookies() -> bool {
    secure_cookies_for(
        &app_url(),
        std::env::var("PREFILL_INSECURE_COOKIES").ok().as_deref(),
    )
}

fn demo_override_enabled() -> bool {
    matches!(
        std::env::var("PREFILL_ALLOW_DEMO_DB").ok().as_deref(),
        Some("1" | "true" | "TRUE" | "yes" | "YES")
    )
}

fn is_demo_database(database_url: &str) -> bool {
    let Some(path) = database_url.strip_prefix("sqlite:") else {
        return false;
    };
    let path = path.split('?').next().unwrap_or(path);
    path.rsplit('/').next().unwrap_or(path) == "prefill.db"
}

fn authority_host(authority: &str) -> &str {
    match authority.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    }
}

fn is_loopback_host(host: Option<&str>) -> bool {
    match host.map(str::trim) {
        None | Some("") => true,
        Some("0.0.0.0" | "::" | "[::]") => false,
        Some(host) => matches!(
            authority_host(host).to_ascii_lowercase().as_str(),
            "localhost" | "127.0.0.1" | "::1"
        ),
    }
}

fn is_loopback_url(url: &str) -> bool {
    origin_authority(url).is_some_and(|authority| is_loopback_host(Some(authority)))
}

fn refuse_demo_database(
    database_url: &str,
    app_url: &str,
    host: Option<&str>,
    allow_demo: bool,
) -> bool {
    is_demo_database(database_url)
        && !allow_demo
        && (!is_loopback_url(app_url) || !is_loopback_host(host))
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
    let mut db = db(cx);
    let mut sessions = Session::filter(
        Session::fields()
            .token_hash()
            .eq(session_token_hash(&token_hash)),
    )
    .exec(&mut db)
    .await?;
    let Some(session) = sessions.pop() else {
        return Ok(None);
    };
    if session.expires_at <= now() {
        session.delete().exec(&mut db).await?;
        return Ok(None);
    }
    match User::get_by_id(&mut db, session.user_id).await {
        Ok(user) => Ok(Some(user)),
        Err(error) if error.is_record_not_found() => Ok(None),
        Err(error) => Err(error.into()),
    }
}

const APP_CSS_HREF: &str = "/assets/app.css?v=11";

const SECURITY_HEADERS: [(&str, &str); 6] = [
    ("cross-origin-opener-policy", "same-origin"),
    ("cross-origin-resource-policy", "same-origin"),
    (
        "permissions-policy",
        "camera=(), geolocation=(), microphone=()",
    ),
    ("referrer-policy", "same-origin"),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
];

/// Add security headers to every response, and reject cross-site form posts.
///
/// The session cookie is SameSite=Lax, and this origin check is a second lock
/// on the same door for state-changing requests.
#[layer]
async fn security(cx: &Cx, body: Body, next: Next<'_>) -> Result<Response> {
    let headers = response_headers(cx);
    for (name, value) in SECURITY_HEADERS {
        headers.append(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    headers.append(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_str(&content_security_policy(cx)).expect("CSP is valid ASCII"),
    );

    if matches!(
        topcoat::router::request::method(cx),
        &http::Method::POST | &http::Method::PUT | &http::Method::PATCH | &http::Method::DELETE
    ) && !same_origin(cx)
    {
        return Err(topcoat::router::error::forbidden().into());
    }

    next.run(cx, body).await
}

fn content_security_policy(cx: &Cx) -> String {
    let mut connect = "'self'".to_owned();
    if let Some(origin) = media::store(cx).connect_origin() {
        connect.push(' ');
        connect.push_str(&origin);
    }
    format!(
        "default-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; \
         img-src 'self' data: blob:; media-src 'self' blob:; font-src 'self'; \
         style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src {connect}"
    )
}

fn origin_authority(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty()).then_some(authority)
}

fn same_origin(cx: &Cx) -> bool {
    let headers = topcoat::router::request::headers(cx);
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok());
    let app_authority = origin_authority(&app_url()).map(str::to_owned);
    let allowed = |authority: &str| {
        host.is_some_and(|host| host.eq_ignore_ascii_case(authority))
            || app_authority
                .as_deref()
                .is_some_and(|app| app.eq_ignore_ascii_case(authority))
    };

    if let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    {
        return origin_authority(origin).is_some_and(allowed);
    }

    if let Some(referer) = headers
        .get(header::REFERER)
        .and_then(|value| value.to_str().ok())
    {
        return origin_authority(referer).is_some_and(allowed);
    }

    false
}

/// The month currently selected in the journal URL, if it is a valid key.
fn requested_month(cx: &Cx) -> Option<String> {
    topcoat::router::request::uri(cx)
        .query()?
        .split('&')
        .find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (name == "month" && ui::valid_month(value)).then(|| value.to_owned())
        })
}

#[layout("/", with(Metadata::new()
    .title("Prefill Journal")
    .description("A quiet, open-source journal with rich text, search and email auth.")
    .theme_color("#0E0E11")))]
async fn root(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    let user = current_user(cx).await?;
    let path = topcoat::router::request::uri(cx).path().to_owned();
    let guest_path = matches!(
        path.as_str(),
        "/login" | "/register" | "/forgot" | "/reset" | "/verify" | "/verify/resend"
    );
    let signed_in = user.is_some();
    let app_shell = signed_in && !guest_path;
    let journal_active = path == "/journal"
        || path.starts_with("/journal/view")
        || path.starts_with("/journal/delete");
    let today_active = path == "/journal/new" || path == "/journal/edit";
    let settings_active = path.starts_with("/settings");
    let active_month = requested_month(cx);
    let offset_minutes = ui::tz_offset(cx);

    let (email, name, initial, entry_count, month_groups, settings_stats) = if app_shell {
        let user = user.as_ref().expect("app shell implies a signed-in user");
        let mut db = db(cx);
        let meta: Vec<(i64, bool)> = Entry::filter(Entry::fields().user_id().eq(user.id))
            .select((Entry::fields().created_at(), Entry::fields().encrypted()))
            .exec(&mut db)
            .await?;
        let name = ui::display_name(&user.email);
        let initial = name
            .chars()
            .next()
            .map(|character| character.to_uppercase().to_string())
            .unwrap_or_else(|| "?".to_owned());
        let month_buckets = ui::month_buckets_from_dates(
            meta.iter().map(|(created_at, _)| *created_at),
            offset_minutes,
        );
        (
            user.email.clone(),
            name,
            initial,
            meta.len(),
            ui::month_groups_from_buckets(month_buckets),
            ui::stats_from_meta(&meta, offset_minutes),
        )
    } else {
        (
            String::new(),
            String::new(),
            String::new(),
            0,
            Vec::new(),
            ui::Stats {
                entries: 0,
                words: Some(0),
                days: 0,
            },
        )
    };
    let entry_count_label = format!(
        "{entry_count} {}",
        if entry_count == 1 { "entry" } else { "entries" }
    );

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                topcoat::metadata::tags()
                <meta name="color-scheme" content="dark light">
                <link rel="stylesheet" href=(APP_CSS_HREF)>
                <link rel="icon" href=(format!("/assets/logo.svg?v={ASSET_VERSION}")) type="image/svg+xml" sizes="any">
                <script src=(format!("/assets/preferences.js?v={ASSET_VERSION}"))></script>
                <script src=(format!("/assets/vault.js?v={ASSET_VERSION}")) defer=""></script>
                <script src=(format!("/assets/auth.js?v={ASSET_VERSION}")) defer=""></script>
                if app_shell {
                    <script src=(format!("/assets/media.js?v={ASSET_VERSION}")) defer=""></script>
                    <script src=(format!("/assets/journal.js?v={ASSET_VERSION}")) defer=""></script>
                    <script src=(format!("/assets/settings.js?v={ASSET_VERSION}")) defer=""></script>
                }
            </head>
            <body data-signed-in=(if app_shell { "true" } else { "false" }) data-media-enabled=(if media::enabled(cx) { "true" } else { "false" }) data-media-max=(media::max_bytes(cx).to_string())>
                <a class="skip-link" href="#main">"Skip to content"</a>
                if app_shell {
                    <div class="app-shell">
                        <aside class="rail">
                            <div class="rail__top">
                                <div class="rail__brand">
                                    <a class="brand" href=(href!(home)) aria-label="Prefill Journal home">
                                        <img class="brand__mark" src=(format!("/assets/logo.svg?v={ASSET_VERSION}")) width="20" height="20" alt="">
                                        <span class="brand__copy">
                                            <span class="brand__name">"journal"</span>
                                            <span class="brand__sub">"by prefill"</span>
                                        </span>
                                    </a>
                                    <form method="post" action=(href!(crate::auth::logout)) class="rail__logout">
                                        <button class="icon-button" type="submit" title="Sign out" aria-label="Sign out">(ui::icon("logout"))</button>
                                    </form>
                                </div>
                                <div class="rail__action">
                                    <a class="btn btn--primary btn--block" href=(href!(crate::journal::new_entry))>(ui::icon("pen")) "Today's entry"</a>
                                </div>
                                <nav class="rail__nav" aria-label="Primary">
                                    <a class=(if journal_active { "rail-link rail-link--active" } else { "rail-link" }) href=(href!(crate::journal::journal)) aria-current=(journal_active.then_some("page"))>
                                        <span class="rail-link__label">(ui::icon("timeline")) "Timeline"</span>
                                        <span class="rail-link__count">(entry_count.to_string())</span>
                                    </a>
                                    <a class=(if today_active { "rail-link rail-link--active" } else { "rail-link" }) href=(href!(crate::journal::new_entry)) aria-current=(today_active.then_some("page"))>
                                        <span class="rail-link__label">(ui::icon("today")) "Today"</span>
                                        <span class="rail-dot" aria-hidden="true"></span>
                                    </a>
                                    <a class=(if settings_active { "rail-link rail-link--active" } else { "rail-link" }) href=(href!(crate::settings::settings)) aria-current=(settings_active.then_some("page")) data-open-settings="">
                                        <span class="rail-link__label">(ui::icon("gear")) "Settings"</span>
                                    </a>
                                </nav>
                                <div class="rail__months">
                                    <div class="rail__months-head"><span>"Jump to month"</span><span>(entry_count_label.clone())</span></div>
                                    if month_groups.is_empty() {
                                        <p class="rail-empty">"No entries yet."</p>
                                    } else {
                                        for (year, months) in &month_groups {
                                            <div class="rail__year">(year.to_string())</div>
                                            for month in months {
                                                <a class=(if active_month.as_deref() == Some(month.key.as_str()) { "rail-month rail-month--active" } else { "rail-month" }) href=(format!("/journal?month={}", month.key))>
                                                    <span>(month.label.clone())</span>
                                                    <span class="rail-month__count">(month.count.to_string())</span>
                                                </a>
                                            }
                                        }
                                    }
                                </div>
                            </div>
                            <div class="rail__bottom">
                                <div class="status-pill"><span class="dot"></span>"Session active"</div>
                                <div class="rail-user">
                                    <span class="avatar" aria-hidden="true">(initial)</span>
                                    <span class="rail-user__copy">
                                        <span class="rail-user__name">(name)</span>
                                        <span class="rail-user__email" title=(email.clone())>(email)</span>
                                    </span>
                                </div>
                                <span class="rail__license">"Open source, AGPL-3.0"</span>
                            </div>
                        </aside>
                        <div class="workspace">
                            <main id="main" class="workspace__main">(slot)</main>
                            <noscript>
                                <div class="content">
                                    <div class="content__inner">
                                        (ui::flash(cx, "Your journal is end-to-end encrypted. Enable JavaScript to unlock and read it.", true))
                                    </div>
                                </div>
                            </noscript>
                        </div>
                    </div>
                    // Rendered once per signed-in page. The /settings page shows the same
                    // panel inline instead of duplicating every form in a dialog.
                    if path != "/settings" {
                        <dialog class="modal modal--settings" id="settings-dialog" data-settings-dialog="" aria-labelledby="settings-dialog-title">
                            <div class="modal__panel modal__panel--settings">
                                <div class="modal__head">
                                    <h2 id="settings-dialog-title">"Settings"</h2>
                                    <button class="icon-button" type="button" data-settings-close="" aria-label="Close settings">(ui::icon("close"))</button>
                                </div>
                                (crate::settings::panel(cx, user.as_ref().expect("app shell user"), settings_stats))
                            </div>
                        </dialog>
                    }
                    <dialog class="modal modal--vault" id="vault-dialog" data-vault-dialog="" aria-labelledby="vault-dialog-title">
                        <div class="modal__panel">
                            <div class="modal__head">
                                <h2 id="vault-dialog-title" data-vault-title="">"Unlock your journal"</h2>
                            </div>
                            <p class="muted" data-vault-copy="">"Your entries are ciphertext on the server. Enter your vault passphrase to derive the key in this browser."</p>
                            <p class="flash flash--error" data-vault-error="" hidden=""></p>
                            <div class="vault-loading" data-vault-loading="">"Checking this browser's vault…"</div>
                            <form class="auth-form" data-vault-unlock="" hidden="">
                                <div class="field">
                                    <label class="field__label" for="vault-unlock-passphrase">"Vault passphrase"</label>
                                    <input class="input" id="vault-unlock-passphrase" type="password" autocomplete="current-password" maxlength="256" data-vault-passphrase="" required="">
                                </div>
                                <button class="btn btn--primary btn--block" type="submit">"Unlock journal"</button>
                            </form>
                            <form class="auth-form" data-vault-setup="" hidden="">
                                <p class="small muted">"This account has no vault yet. Choose a vault passphrase different from your login password. The server stores only the wrapped key. If you lose this passphrase, the entries cannot be recovered."</p>
                                <div class="field">
                                    <label class="field__label" for="vault-setup-passphrase">"New vault passphrase"</label>
                                    <input class="input" id="vault-setup-passphrase" type="password" autocomplete="new-password" minlength="8" maxlength="256" data-vault-setup-passphrase="" required="">
                                </div>
                                <div class="field">
                                    <label class="field__label" for="vault-setup-confirm">"Confirm vault passphrase"</label>
                                    <input class="input" id="vault-setup-confirm" type="password" autocomplete="new-password" minlength="8" maxlength="256" data-vault-setup-confirm="" required="">
                                </div>
                                <button class="btn btn--primary btn--block" type="submit">"Set up encryption"</button>
                            </form>
                            <div class="modal__foot">
                                <span class="mono muted">"AES-256-GCM and PBKDF2-SHA256"</span>
                                <form method="post" action=(href!(crate::auth::logout))>
                                    <button class="btn btn--ghost btn--small" type="submit">"Sign out"</button>
                                </form>
                            </div>
                        </div>
                    </dialog>
                } else {
                    <div class="guest-shell">
                        <header class="guest-header">
                            <a class="brand" href=(href!(home)) aria-label="Prefill Journal home">
                                <img class="brand__mark" src=(format!("/assets/logo.svg?v={ASSET_VERSION}")) width="24" height="24" alt="">
                                <span class="brand__copy">
                                    <span class="brand__name">"journal"</span>
                                    <span class="brand__sub">"by prefill"</span>
                                </span>
                            </a>
                            <nav class="guest-nav" aria-label="Main navigation">
                                <span class="status-pill status-pill--wide"><span class="dot"></span>"Open source, AGPL-3.0"</span>
                                if signed_in {
                                    <a class="btn btn--small" href=(href!(crate::journal::journal))>"Open journal"</a>
                                } else {
                                    <a class="btn btn--ghost btn--small" href=(href!(crate::auth::login_page))>"Log in"</a>
                                    <a class="btn btn--primary btn--small" href=(href!(crate::auth::register_page))>"Start writing"</a>
                                }
                            </nav>
                        </header>
                        <main id="main" class="guest-main">(slot)</main>
                        <footer class="guest-footer">
                            <span>"Prefill Journal, AGPL-3.0"</span>
                            <span>"Rust, Topcoat and Tiptap"</span>
                        </footer>
                    </div>
                }
            </body>
        </html>
    })
}

#[page("/", with(Metadata::new().title("Prefill Journal — a quiet place to write")))]
async fn home(cx: &Cx) -> Result<impl View> {
    let user = current_user(cx).await?;
    let Some(user) = user else {
        return Ok(view! {
            <section class="hero">
                <div class="hero__copy">
                    <span class="eyebrow">"Open source, AGPL-3.0"</span>
                    <h1 class="hero__title">"A quiet place to write."</h1>
                    <p class="lede">"Prefill Journal is a rich-text journal that keeps the tools simple and the words yours. Write, search and revisit your days."</p>
                    <div class="hero__actions">
                        <a class="btn btn--primary" href=(href!(crate::auth::register_page))>"Start writing" (ui::icon("arrow-right"))</a>
                        <a class="btn" href=(href!(crate::auth::login_page))>"I have an account"</a>
                    </div>
                    <ul class="hero__facts">
                        <li>"Rich text"</li>
                        <li>"Email verified"</li>
                        <li>"Postgres-ready"</li>
                        <li>"Self-hostable"</li>
                    </ul>
                </div>
                <div class="hero__art" aria-hidden="true">
                    <div class="checker hero__checker"></div>
                    <div class="preview-card">
                        <div class="preview-card__head">
                            <span class="tag tag--primary">"Today"</span>
                            <span class="mono muted">"Dec 04, 2026"</span>
                        </div>
                        <p class="preview-card__title">"Morning pages"</p>
                        <div class="preview-lines">
                            <span></span>
                            <span></span>
                            <span></span>
                            <span class="preview-lines__short"></span>
                        </div>
                        <div class="preview-card__foot">
                            <span class="mono muted">"128 words"</span>
                            <span class="mono muted">"Tiptap"</span>
                        </div>
                    </div>
                </div>
            </section>
            <section class="feature-grid" aria-label="Why Prefill Journal">
                <article class="feature-card">
                    <h2>"Rich text, no noise"</h2>
                    <p>"Headings, lists, quotes and code in a focused Tiptap editor. Your formatting stays out of the way."</p>
                </article>
                <article class="feature-card">
                    <h2>"End-to-end encrypted"</h2>
                    <p>"Entries are encrypted with AES-256-GCM in your browser using a vault passphrase the server never sees. Ownership checks still gate every route."</p>
                </article>
                <article class="feature-card">
                    <h2>"Yours to keep"</h2>
                    <p>"Open source under AGPL-3.0, Postgres-ready and exportable. Run it on your own machine when you want."</p>
                </article>
            </section>
        }.boxed());
    };

    let offset_minutes = ui::tz_offset(cx);
    let mut db = db(cx);
    let meta: Vec<(i64, bool)> = Entry::filter(Entry::fields().user_id().eq(user.id))
        .select((Entry::fields().created_at(), Entry::fields().encrypted()))
        .exec(&mut db)
        .await?;
    let stats = ui::stats_from_meta(&meta, offset_minutes);
    let entries_label = if stats.entries == 1 {
        "entry"
    } else {
        "entries"
    };
    let days_label = if stats.days == 1 {
        "day written"
    } else {
        "days written"
    };
    let recent = Entry::filter(Entry::fields().user_id().eq(user.id))
        .order_by(Entry::fields().created_at().desc())
        .limit(3)
        .exec(&mut db)
        .await?
        .into_iter()
        .map(|entry| {
            (
                entry.id,
                entry.title.clone(),
                entry.created_at,
                entry.encrypted,
            )
        })
        .collect::<Vec<_>>();
    let name = ui::display_name(&user.email);
    let prompt = ui::writing_prompt();

    Ok(view! {
        <header class="page-bar">
            <div class="page-bar__inner page-bar__inner--wide">
                <div class="page-bar__title">
                    <span class="tag tag--outline">"Overview"</span>
                    <h1>(ui::today_line(offset_minutes))</h1>
                </div>
                <div class="page-bar__actions">
                    <a class="btn btn--primary btn--small" href=(href!(crate::journal::new_entry))>(ui::icon("pen")) "New entry"</a>
                </div>
            </div>
        </header>
        <div class="content">
            <div class="content__inner content__inner--wide">
                <section class="dash-head">
                    <span class="eyebrow">"Your journal"</span>
                    <h1 class="dash-head__title">(format!("Good to see you, {name}."))</h1>
                    <p class="muted">"A blank page is waiting whenever you are."</p>
                </section>
                <div class="stat-grid" aria-label="Journal stats">
                    <div class="stat stat--accent">
                        <span class="stat__value">(stats.entries.to_string())</span>
                        <span class="stat__label">(entries_label)</span>
                    </div>
                    <div class="stat">
                        <span class="stat__value" data-stat-words="">
                            if let Some(words) = stats.words {
                                (words.to_string())
                            } else {
                                "—"
                            }
                        </span>
                        <span class="stat__label">"words"</span>
                    </div>
                    <div class="stat">
                        <span class="stat__value">(stats.days.to_string())</span>
                        <span class="stat__label">(days_label)</span>
                    </div>
                </div>
                <div class="dash-grid">
                    <section class="panel">
                        <div class="panel__head">
                            <h2>"Recent entries"</h2>
                            <a class="mono" href=(href!(crate::journal::journal))>"View all" (ui::icon("arrow-right"))</a>
                        </div>
                        if recent.is_empty() {
                            <div class="empty-state empty-state--flush">
                                <div class="empty-state__mark" aria-hidden="true"></div>
                                <h2>"Your first page is blank"</h2>
                                <p>"Start with a sentence, a list, or a thought you do not want to lose."</p>
                                <a class="btn btn--primary" href=(href!(crate::journal::new_entry))>"Write your first entry"</a>
                            </div>
                        } else {
                            <ul class="recent-list">
                                for (id, title, created_at, encrypted) in recent {
                                    <li>
                                        <a class="recent-item" href=(format!("/journal/view?id={id}"))>
                                            if encrypted {
                                                <span class="recent-item__title" data-cipher-title=(title)>"Encrypted entry"</span>
                                            } else {
                                                <span class="recent-item__title">(title)</span>
                                            }
                                            <time class="mono muted" datetime=(ui::iso_date(created_at))>(ui::entry_date(created_at, offset_minutes))</time>
                                        </a>
                                    </li>
                                }
                            </ul>
                        }
                    </section>
                    <aside class="panel prompt-card">
                        <span class="eyebrow">"Today's prompt"</span>
                        <h2>"One line is enough"</h2>
                        <p>(prompt)</p>
                        <a class="btn" href=(href!(crate::journal::new_entry))>"Start writing"</a>
                    </aside>
                </div>
            </div>
        </div>
    }.boxed())
}

fn asset_response(bytes: &'static [u8], content_type: &'static str) -> Response {
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    // Every asset URL carries ASSET_VERSION, so a one-year immutable cache is
    // safe. Bump the constant whenever a file changes.
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=31536000, immutable"),
    );
    response
}

#[route(GET "/assets/app.css")]
pub async fn app_css(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/app.css"),
        "text/css; charset=utf-8",
    ))
}

#[route(GET "/assets/preferences.js")]
pub async fn preferences_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/preferences.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/vault.js")]
pub async fn vault_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/vault.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/media.js")]
pub async fn media_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/media.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/auth.js")]
pub async fn auth_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/auth.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/journal.js")]
pub async fn journal_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/journal.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/settings.js")]
pub async fn settings_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/settings.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/editor.js")]
pub async fn editor_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/editor.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/tiptap.js")]
pub async fn tiptap_js(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/tiptap.js"),
        "text/javascript; charset=utf-8",
    ))
}

#[route(GET "/assets/logo.svg")]
pub async fn logo_svg(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/logo.svg"),
        "image/svg+xml",
    ))
}

#[route(GET "/assets/fonts/alatsi-latin-400-normal.woff2")]
pub async fn alatsi_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/alatsi-latin-400-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/alatsi-latin-ext-400-normal.woff2")]
pub async fn alatsi_latin_ext_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/alatsi-latin-ext-400-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/instrument-sans-latin-wght-normal.woff2")]
pub async fn instrument_sans_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/instrument-sans-latin-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/instrument-sans-latin-ext-wght-normal.woff2")]
pub async fn instrument_sans_latin_ext_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/instrument-sans-latin-ext-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/spline-sans-mono-latin-wght-normal.woff2")]
pub async fn spline_sans_mono_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/spline-sans-mono-latin-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/spline-sans-mono-latin-ext-wght-normal.woff2")]
pub async fn spline_sans_mono_latin_ext_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/spline-sans-mono-latin-ext-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/health")]
pub async fn health(cx: &Cx) -> Result<Response> {
    let mut db = db(cx);
    User::all().limit(1).exec(&mut db).await?;
    let mut response = Response::new(Body::from("ok"));
    response.headers_mut().insert(
        "content-type",
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::{
        RateLimiter, is_demo_database, origin_authority, refuse_demo_database, secure_cookies_for,
    };

    #[test]
    fn origin_authority_keeps_the_host_and_port() {
        assert_eq!(
            origin_authority("https://example.com:8443/path?q=1"),
            Some("example.com:8443")
        );
        assert_eq!(
            origin_authority("http://127.0.0.1:3000"),
            Some("127.0.0.1:3000")
        );
    }

    #[test]
    fn origin_authority_rejects_non_http_and_empty_hosts() {
        assert_eq!(origin_authority("null"), None);
        assert_eq!(origin_authority("file:///tmp/page.html"), None);
        assert_eq!(origin_authority("https:///path"), None);
    }

    #[test]
    fn secure_cookies_never_weaken_https() {
        assert!(secure_cookies_for("https://journal.example", Some("1")));
        assert!(secure_cookies_for("HTTPS://journal.example", None));
        assert!(!secure_cookies_for("http://127.0.0.1:3000", None));
        assert!(!secure_cookies_for("http://127.0.0.1:3000", Some("1")));
        assert!(secure_cookies_for("http://127.0.0.1:3000", Some("0")));
    }

    #[test]
    fn demo_database_is_refused_off_localhost() {
        assert!(refuse_demo_database(
            "sqlite:prefill.db",
            "https://journal.example",
            Some("0.0.0.0"),
            false,
        ));
        assert!(refuse_demo_database(
            "sqlite:/srv/data/prefill.db",
            "http://127.0.0.1:3000",
            Some("0.0.0.0"),
            false,
        ));
        assert!(!refuse_demo_database(
            "sqlite:prefill.db",
            "http://127.0.0.1:3000",
            Some("127.0.0.1"),
            false,
        ));
        assert!(!refuse_demo_database(
            "sqlite:prefill.db",
            "https://journal.example",
            Some("0.0.0.0"),
            true,
        ));
        assert!(!refuse_demo_database(
            "postgres://user:pass@db/prefill.db",
            "https://journal.example",
            Some("0.0.0.0"),
            false,
        ));
        assert!(is_demo_database("sqlite:./prefill.db?mode=rwc"));
        assert!(!is_demo_database("sqlite:journal.db"));
    }

    #[test]
    fn rate_limiter_blocks_then_clears() {
        let limiter = RateLimiter::default();
        assert!(limiter.allow("login:127.0.0.1", 2, 60));
        assert!(limiter.allow("login:127.0.0.1", 2, 60));
        assert!(!limiter.allow("login:127.0.0.1", 2, 60));
        assert!(limiter.allow("login:127.0.0.2", 2, 60));
        limiter.clear("login:127.0.0.1");
        assert!(limiter.allow("login:127.0.0.1", 2, 60));
    }
}
