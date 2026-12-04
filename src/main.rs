mod auth;
mod journal;
mod settings;
mod ui;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use http::header::{self, HeaderName, HeaderValue};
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

    pub fn remove_user(&self, user_id: u64) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, stored_user_id| *stored_user_id != user_id);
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
    match User::get_by_id(&mut db, user_id).await {
        Ok(user) => Ok(Some(user)),
        Err(error) if error.is_record_not_found() => Ok(None),
        Err(error) => Err(error.into()),
    }
}

const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; img-src 'self' data:; font-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'";

// Bump the version when app.css changes so browsers do not reuse a cached stylesheet.
const APP_CSS_HREF: &str = "/assets/app.css?v=2";

const SECURITY_HEADERS: [(&str, &str); 7] = [
    ("content-security-policy", CONTENT_SECURITY_POLICY),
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

    if topcoat::router::request::method(cx) == http::Method::POST && !same_origin(cx) {
        return Err(topcoat::router::error::forbidden().into());
    }

    next.run(cx, body).await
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

#[layout("/", with(Metadata::new()
    .title("Prefill Journal")
    .description("A quiet, open-source journal with rich text, search and email auth.")
    .theme_color("#3d6b4f")))]
async fn root(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    let user = current_user(cx).await?;
    let signed_in = user.is_some();
    let email = user.map(|user| user.email).unwrap_or_default();
    let path = topcoat::router::request::uri(cx).path().to_owned();
    let journal_active = path.starts_with("/journal") && path != "/journal/new";
    let settings_active = path.starts_with("/settings");

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                topcoat::metadata::tags()
                <meta name="color-scheme" content="light">
                <link rel="stylesheet" href=(APP_CSS_HREF)>
                <link rel="icon" href="/assets/logo.svg" type="image/svg+xml">
            </head>
            <body>
                <a class="skip-link" href="#main">"Skip to content"</a>
                <header class="site-header">
                    <div class="wrap site-header__inner">
                        <a class="brand" href=(href!(home)) aria-label="Prefill Journal home">
                            <img class="brand__mark" src="/assets/logo.svg" width="38" height="38" alt="">
                            <span class="brand__copy">
                                <span class="brand__name">"PREFILL"</span>
                                <span class="brand__sub">"JOURNAL"</span>
                            </span>
                        </a>
                        <nav class="site-nav" aria-label="Main navigation">
                            if signed_in {
                                <a class="nav-link" href=(href!(crate::journal::journal)) aria-current=(journal_active.then_some("page"))>"Journal"</a>
                                <a class="nav-link" href=(href!(crate::journal::new_entry))>"Write"</a>
                                <a class="nav-link" href=(href!(crate::settings::settings)) aria-current=(settings_active.then_some("page"))>"Settings"</a>
                                <span class="user-chip" title=(email.clone())>(email.clone())</span>
                                <form method="post" action=(href!(crate::auth::logout)) class="inline-form">
                                    <button class="nav-button" type="submit">"Log out"</button>
                                </form>
                            } else {
                                <a class="nav-link" href=(href!(crate::auth::login_page))>"Log in"</a>
                                <a class="btn btn--small btn--primary" href=(href!(crate::auth::register_page))>"Create account"</a>
                            }
                        </nav>
                    </div>
                </header>
                <main id="main" class="site-main">
                    <div class="wrap">
                        (slot)
                    </div>
                </main>
                <footer class="site-footer">
                    <div class="wrap site-footer__inner">
                        <p>
                            <span class="footer-squares" aria-hidden="true"><span></span><span></span><span></span></span>
                            "Prefill Journal · AGPL-3.0"
                        </p>
                        <p>
                            "Built with Rust, Topcoat and Tiptap. "
                            <a href="https://github.com/sahil0x01/prefill-journal" rel="noreferrer">"Source"</a>
                        </p>
                    </div>
                </footer>
            </body>
        </html>
    })
}

#[page("/", with(Metadata::new().title("Prefill Journal — a quiet place to write")))]
async fn home(cx: &Cx) -> Result<impl View> {
    let user = current_user(cx).await?;
    let Some(user) = user else {
        return Ok(view! {
            <section class="hero-panel">
                <div class="hero-copy">
                    <span class="eyebrow">"AGPL-3.0 · open source"</span>
                    <h1>"A quiet place to write."</h1>
                    <p class="lede">"Prefill Journal is a rich-text journal that keeps the tools simple and the words yours. Write, search and revisit your days."</p>
                    <div class="hero-actions">
                        <a class="btn btn--primary" href=(href!(crate::auth::register_page))>"Start writing"</a>
                        <a class="btn" href=(href!(crate::auth::login_page))>"I have an account"</a>
                    </div>
                    <ul class="hero-facts">
                        <li>"Rich text"</li>
                        <li>"Email verified"</li>
                        <li>"Self-hostable"</li>
                    </ul>
                </div>
                <div class="hero-art" aria-hidden="true">
                    <div class="pixel-sun"></div>
                    <div class="journal-preview">
                        <div class="journal-preview__bar">
                            <span class="journal-preview__dots"><span></span><span></span><span></span></span>
                            <span class="journal-preview__label">"Field note // 001"</span>
                        </div>
                        <p class="journal-preview__title">"Today I walked"</p>
                        <p class="journal-preview__date">"Dec 04, 2026"</p>
                        <div class="journal-preview__line"></div>
                        <div class="journal-preview__line"></div>
                        <div class="journal-preview__line journal-preview__line--short"></div>
                        <div class="journal-preview__footer">
                            <span class="journal-preview__chip"></span>
                            <span class="journal-preview__chip"></span>
                            <span class="journal-preview__chip"></span>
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
                    <h2>"Private by default"</h2>
                    <p>"Email verification and per-account ownership checks. Only you can open, edit or delete your entries."</p>
                </article>
                <article class="feature-card">
                    <h2>"Yours to keep"</h2>
                    <p>"Open source under AGPL-3.0, Postgres-ready and exportable. Run it on your own machine when you want."</p>
                </article>
            </section>
        }.boxed());
    };

    let mut db = db(cx);
    let mut entries = Entry::filter(Entry::fields().user_id().eq(user.id))
        .exec(&mut db)
        .await?;
    ui::newest_first(&mut entries);
    let stats = ui::stats(&entries);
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
    let recent = entries
        .iter()
        .take(3)
        .map(|entry| (entry.id, entry.title.clone(), entry.created_at))
        .collect::<Vec<_>>();
    let name = ui::display_name(&user.email);
    let prompt = ui::writing_prompt();

    Ok(view! {
        <section class="page-head">
            <div class="page-head__copy">
                <span class="eyebrow">"Your journal"</span>
                <h1>(format!("Good to see you, {name}."))</h1>
                <p>"A blank page is waiting whenever you are."</p>
            </div>
            <a class="btn btn--primary" href=(href!(crate::journal::new_entry))>"Write an entry"</a>
        </section>
        <div class="stat-grid" aria-label="Journal stats">
            <div class="stat">
                <span class="stat__value">(stats.entries.to_string())</span>
                <span class="stat__label">(entries_label)</span>
            </div>
            <div class="stat">
                <span class="stat__value">(stats.words.to_string())</span>
                <span class="stat__label">"words"</span>
            </div>
            <div class="stat">
                <span class="stat__value">(stats.days.to_string())</span>
                <span class="stat__label">(days_label)</span>
            </div>
        </div>
        <div class="dashboard-grid">
            <section class="panel">
                <div class="page-head">
                    <h2>"Recent entries"</h2>
                    <a href=(href!(crate::journal::journal))>"See all"</a>
                </div>
                if recent.is_empty() {
                    <div class="empty-state">
                        <div class="empty-state__mark" aria-hidden="true"></div>
                        <h2>"Your first page is blank"</h2>
                        <p>"Start with a sentence, a list, or a thought you do not want to lose."</p>
                        <a class="btn btn--primary" href=(href!(crate::journal::new_entry))>"Write your first entry"</a>
                    </div>
                } else {
                    <ul class="recent-list">
                        for (id, title, created_at) in recent {
                            <li>
                                <a href=(format!("/journal/view?id={id}"))>(title)</a>
                                <time datetime=(ui::iso_date(created_at))>(ui::entry_date(created_at))</time>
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
    }.boxed())
}

fn asset_response(bytes: &'static [u8], content_type: &'static str) -> Response {
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    response
}

#[route(GET "/assets/app.css")]
pub async fn app_css(cx: &Cx) -> Result<Response> {
    let _ = cx;
    let mut response = asset_response(
        include_bytes!("../assets/app.css"),
        "text/css; charset=utf-8",
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-cache"),
    );
    Ok(response)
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

#[route(GET "/assets/fonts/inter-latin-wght-normal.woff2")]
pub async fn inter_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/inter-latin-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/space-grotesk-latin-wght-normal.woff2")]
pub async fn space_grotesk_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/space-grotesk-latin-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/jetbrains-mono-latin-wght-normal.woff2")]
pub async fn jetbrains_mono_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/jetbrains-mono-latin-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/inter-latin-ext-wght-normal.woff2")]
pub async fn inter_latin_ext_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/inter-latin-ext-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/space-grotesk-latin-ext-wght-normal.woff2")]
pub async fn space_grotesk_latin_ext_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/space-grotesk-latin-ext-wght-normal.woff2"),
        "font/woff2",
    ))
}

#[route(GET "/assets/fonts/jetbrains-mono-latin-ext-wght-normal.woff2")]
pub async fn jetbrains_mono_latin_ext_font(cx: &Cx) -> Result<Response> {
    let _ = cx;
    Ok(asset_response(
        include_bytes!("../assets/fonts/jetbrains-mono-latin-ext-wght-normal.woff2"),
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
    use super::origin_authority;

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
}
