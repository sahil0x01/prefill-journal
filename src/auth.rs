use std::sync::LazyLock;
use std::time::Duration;

use serde::Deserialize;
use topcoat::metadata::Metadata;
use topcoat::{
    Result,
    context::{Cx, context},
    mail::{Mail, Mailbox, send},
    router::{
        content::Form,
        error::{SeeOther, see_other},
        href, page, route,
    },
    view::{BoxView, View, ViewExt, view},
};

use crate::{
    RateLimiter, User, app_url, begin_session, current_user, db, end_session, end_user_sessions,
    hash_password, hash_token, mail_from, new_token, now, rate_key, ui, verify_password,
};

const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 128;
const EMAIL_MAX: usize = 254;
const VERIFICATION_TTL_SECONDS: i64 = 24 * 60 * 60;
const RESET_TTL_SECONDS: i64 = 60 * 60;
const VAULT_ITERATIONS_MIN: i64 = 100_000;
const VAULT_ITERATIONS_MAX: i64 = 2_000_000;

static DUMMY_PASSWORD_HASH: LazyLock<String> =
    LazyLock::new(|| hash_password("prefill-journal-dummy-password"));

#[derive(Deserialize)]
struct LoginForm {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct RegisterForm {
    email: String,
    password: String,
    confirm_password: String,
    vault_salt: Option<String>,
    vault_iterations: Option<i64>,
    vault_iv: Option<String>,
    vault_wrapped: Option<String>,
}

#[derive(Deserialize)]
struct ForgotForm {
    email: String,
}

#[derive(Deserialize)]
struct ResetForm {
    token: String,
    password: String,
    confirm_password: String,
}

#[derive(Deserialize)]
struct ResendForm {
    email: String,
}

#[topcoat::router::query_params(error = bad_request)]
struct LoginQuery {
    error: Option<String>,
    registered: Option<i64>,
    reset: Option<i64>,
}

#[topcoat::router::query_params(error = bad_request)]
struct RegisterQuery {
    error: Option<String>,
}

#[topcoat::router::query_params(error = bad_request)]
struct VerifyQuery {
    token: Option<String>,
}

#[topcoat::router::query_params(error = bad_request)]
struct ResetQuery {
    token: Option<String>,
    error: Option<String>,
}

#[topcoat::router::query_params(error = bad_request)]
struct ForgotQuery {
    sent: Option<i64>,
}

#[topcoat::router::query_params(error = bad_request)]
struct ResendQuery {
    sent: Option<i64>,
    error: Option<String>,
}

pub(crate) fn normalize_email(raw: &str) -> String {
    raw.trim().to_lowercase()
}

fn valid_email(email: &str) -> bool {
    if email.is_empty()
        || email.len() > EMAIL_MAX
        || email
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return false;
    }

    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };

    !local.is_empty()
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

pub(crate) fn valid_password(password: &str) -> bool {
    (PASSWORD_MIN..=PASSWORD_MAX).contains(&password.len())
}

fn safe_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 64
        && token
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

fn base64_field(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len())
        && value.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '/' | '=')
        })
}

pub(crate) fn valid_vault_setup(
    salt: Option<&str>,
    iterations: Option<i64>,
    iv: Option<&str>,
    wrapped: Option<&str>,
) -> bool {
    let (Some(salt), Some(iterations), Some(iv), Some(wrapped)) = (salt, iterations, iv, wrapped)
    else {
        return false;
    };
    base64_field(salt, 20, 64)
        && (VAULT_ITERATIONS_MIN..=VAULT_ITERATIONS_MAX).contains(&iterations)
        && base64_field(iv, 12, 32)
        && base64_field(wrapped, 40, 128)
}

fn allow(cx: &Cx, action: &str, limit: usize, window_seconds: i64) -> bool {
    context::<RateLimiter>(cx).allow(&rate_key(cx, action), limit, window_seconds)
}

fn allow_email(cx: &Cx, action: &str, email: &str, limit: usize, window_seconds: i64) -> bool {
    context::<RateLimiter>(cx).allow(&format!("{action}:email:{email}"), limit, window_seconds)
}

async fn deliver(cx: &Cx, mail: Mail, label: &str) -> Result<()> {
    let mut last_error = None;
    for attempt in 1..=3 {
        match send(cx, mail.clone()).await {
            Ok(_receipt) => return Ok(()),
            Err(error) => {
                // Never log the recipient address or message body: they contain
                // personal data and single-use tokens.
                eprintln!("mail delivery failed ({label}, attempt {attempt}/3): {error}");
                last_error = Some(error);
                if attempt < 3 {
                    tokio::time::sleep(Duration::from_millis(250 * attempt as u64)).await;
                }
            }
        }
    }
    Err(last_error.expect("at least one delivery attempt"))
}

fn auth_tabs<'a>(cx: &'a Cx, active: &str) -> BoxView<'a> {
    let login_class = if active == "login" {
        "auth-tab auth-tab--active"
    } else {
        "auth-tab"
    };
    let register_class = if active == "register" {
        "auth-tab auth-tab--active"
    } else {
        "auth-tab"
    };
    let recover_class = if active == "recover" {
        "auth-tab auth-tab--active"
    } else {
        "auth-tab"
    };
    let login_current = (active == "login").then_some("page");
    let register_current = (active == "register").then_some("page");
    let recover_current = (active == "recover").then_some("page");

    view! {
        <nav class="auth-tabs" aria-label="Account access">
            <a class=(login_class) href=(href!(crate::auth::login_page)) aria-current=(login_current)>"Sign in"</a>
            <a class=(register_class) href=(href!(crate::auth::register_page)) aria-current=(register_current)>"Register"</a>
            <a class=(recover_class) href=(href!(crate::auth::forgot_page)) aria-current=(recover_current)>"Recover"</a>
        </nav>
    }
    .boxed()
}

async fn send_verification_email(cx: &Cx, email: &str, token: &str) -> Result<()> {
    let link = format!("{}/verify?token={}", app_url(), token);
    let body = format!(
        "Welcome to Prefill Journal.\n\nVerify your email by opening this link:\n{link}\n\nThe link expires in 24 hours. If you did not create this account, you can ignore this message.\n"
    );
    let mail = Mail::builder()
        .from(mail_from().parse::<Mailbox>()?)
        .to([Mailbox::new(email)?])
        .subject("Verify your Prefill Journal account")
        .text(body)
        .build()?;
    deliver(cx, mail, "verification").await?;
    Ok(())
}

async fn send_account_exists_email(cx: &Cx, email: &str) -> Result<()> {
    let body = format!(
        "Someone tried to create a Prefill Journal account with this email address.\n\nIf it was you, log in or reset your password at {}/login.\n\nIf it was not you, you can ignore this message.\n",
        app_url()
    );
    let mail = Mail::builder()
        .from(mail_from().parse::<Mailbox>()?)
        .to([Mailbox::new(email)?])
        .subject("A Prefill Journal account already exists")
        .text(body)
        .build()?;
    deliver(cx, mail, "account-exists").await?;
    Ok(())
}

async fn send_reset_email(cx: &Cx, email: &str, token: &str) -> Result<()> {
    let link = format!("{}/reset?token={}", app_url(), token);
    let body = format!(
        "Reset your Prefill Journal password by opening this link:\n{link}\n\nThe link expires in one hour. If you did not request a reset, you can ignore this message.\n"
    );
    let mail = Mail::builder()
        .from(mail_from().parse::<Mailbox>()?)
        .to([Mailbox::new(email)?])
        .subject("Reset your Prefill Journal password")
        .text(body)
        .build()?;
    deliver(cx, mail, "password-reset").await?;
    Ok(())
}

#[page("/login", with(Metadata::new().title("Log in — Prefill Journal")))]
pub async fn login_page(cx: &Cx) -> Result<impl View> {
    let query = topcoat::router::query_params::<LoginQuery>(cx).ok();
    let registered = query.as_ref().and_then(|query| query.registered).is_some();
    let password_reset = query.as_ref().and_then(|query| query.reset).is_some();
    let error = match query.as_ref().and_then(|query| query.error.as_deref()) {
        Some("mail") => {
            "Your account exists, but the verification email could not be sent. Try resending it from the link below."
        }
        Some("verify") => "That account still needs email verification. Resend the link below.",
        Some("rate") => "Too many attempts. Wait a few minutes and try again.",
        Some(_) => "That email and password do not match a verified account.",
        None => "",
    };
    let notice = if registered {
        "If that email can be registered, check your inbox to verify the account, then log in."
    } else if password_reset {
        "Password updated. Log in with your new password. Your encrypted journal still uses your vault passphrase."
    } else {
        ""
    };

    Ok(view! {
        <div class="auth-layout">
            <div class="auth-stack">
                <section class="auth-card">
                    (auth_tabs(cx, "login"))
                    <div class="auth-card__body">
                        <div class="auth-head">
                            <span class="eyebrow">"Welcome back"</span>
                            <h1>"Log in"</h1>
                            <p>"Pick up where you left off. Your words are waiting."</p>
                        </div>
                        if !notice.is_empty() {
                            (ui::flash(cx, notice, false))
                        }
                        if !error.is_empty() {
                            (ui::flash(cx, error, true))
                        }
                        <form class="auth-form" method="post" action=(href!(crate::auth::login))>
                            <div class="field">
                                <label class="field__label" for="login-email">"Email address"</label>
                                <div class="input-wrap">
                                    (ui::icon("mail"))
                                    <input class="input input--icon" id="login-email" type="email" name="email" placeholder="you@domain.com" autocomplete="email" maxlength=(EMAIL_MAX.to_string()) required="">
                                </div>
                            </div>
                            <div class="field">
                                <div class="field__row">
                                    <label class="field__label" for="login-password">"Account password"</label>
                                    <a class="field__link" href=(href!(crate::auth::forgot_page))>"Forgot password?"</a>
                                </div>
                                <div class="input-wrap">
                                    (ui::icon("lock"))
                                    <input class="input input--icon" id="login-password" type="password" name="password" placeholder="Your password" autocomplete="current-password" maxlength=(PASSWORD_MAX.to_string()) required="">
                                </div>
                            </div>
                            <button class="btn btn--primary btn--block" type="submit">"Log in" (ui::icon("arrow-right"))</button>
                        </form>
                        <div class="auth-alt">
                            <p>"New here? " <a href=(href!(crate::auth::register_page))>"Create an account"</a>"."</p>
                            <p><a href=(href!(crate::auth::resend_page))>"Need a new verification email?"</a></p>
                        </div>
                    </div>
                </section>
                <p class="auth-foot">"A quiet place to write · AGPL-3.0"</p>
            </div>
        </div>
    })
}

#[page("/register", with(Metadata::new().title("Create an account — Prefill Journal")))]
pub async fn register_page(cx: &Cx) -> Result<impl View> {
    let error = match topcoat::router::query_params::<RegisterQuery>(cx)
        .ok()
        .and_then(|query| query.error.clone())
        .as_deref()
    {
        Some("exists") => "An account with that email already exists.",
        Some("invalid_email") => "Enter a valid email address.",
        Some("short_password") => "Choose a password with at least 8 characters.",
        Some("match") => "The two passwords do not match.",
        Some("encryption") => {
            "Encryption setup is required. Enable JavaScript, choose a vault passphrase, and try again."
        }
        Some("rate") => "Too many sign-up attempts. Wait a few minutes and try again.",
        Some(_) => "Check the form and try again.",
        None => "",
    };

    Ok(view! {
        <div class="auth-layout">
            <div class="auth-stack">
                <section class="auth-card">
                    (auth_tabs(cx, "register"))
                    <div class="auth-card__body">
                        <div class="auth-head">
                            <span class="eyebrow">"New journal"</span>
                            <h1>"Create your account"</h1>
                            <p>"One account, a private place for your words."</p>
                        </div>
                        if !error.is_empty() {
                            (ui::flash(cx, error, true))
                        }
                        <form class="auth-form" id="register-form" method="post" action=(href!(crate::auth::register))>
                            <div class="field">
                                <label class="field__label" for="register-email">"Email address"</label>
                                <div class="input-wrap">
                                    (ui::icon("mail"))
                                    <input class="input input--icon" id="register-email" type="email" name="email" placeholder="you@domain.com" autocomplete="email" maxlength=(EMAIL_MAX.to_string()) required="">
                                </div>
                                <span class="field__hint">"We will send one verification link."</span>
                            </div>
                            <div class="field">
                                <label class="field__label" for="register-password">"Account password"</label>
                                <div class="input-wrap">
                                    (ui::icon("lock"))
                                    <input class="input input--icon" id="register-password" type="password" name="password" placeholder="At least 8 characters" autocomplete="new-password" minlength=(PASSWORD_MIN.to_string()) maxlength=(PASSWORD_MAX.to_string()) required="">
                                </div>
                            </div>
                            <div class="field">
                                <label class="field__label" for="register-confirm">"Confirm account password"</label>
                                <div class="input-wrap">
                                    (ui::icon("lock"))
                                    <input class="input input--icon" id="register-confirm" type="password" name="confirm_password" placeholder="Repeat your account password" autocomplete="new-password" minlength=(PASSWORD_MIN.to_string()) maxlength=(PASSWORD_MAX.to_string()) required="">
                                </div>
                            </div>
                            <div class="encryption-setup" data-encryption-setup="">
                                <span class="eyebrow">"End-to-end encryption"</span>
                                <p class="encryption-setup__copy">"Your entries are encrypted in this browser with a vault passphrase. The server only stores ciphertext. Choose a passphrase different from your account password, and keep it safe: it cannot be recovered."</p>
                                <div class="field">
                                    <label class="field__label" for="vault-passphrase">"Vault passphrase"</label>
                                    <div class="input-wrap">
                                        (ui::icon("key"))
                                        <input class="input input--icon" id="vault-passphrase" type="password" placeholder="At least 8 characters" autocomplete="new-password" minlength=(8.to_string()) maxlength=(256.to_string()) required="">
                                    </div>
                                </div>
                                <div class="field">
                                    <label class="field__label" for="vault-confirm">"Confirm vault passphrase"</label>
                                    <div class="input-wrap">
                                        (ui::icon("key"))
                                        <input class="input input--icon" id="vault-confirm" type="password" placeholder="Repeat your vault passphrase" autocomplete="new-password" minlength=(8.to_string()) maxlength=(256.to_string()) required="">
                                    </div>
                                </div>
                                <p class="field__hint">"PBKDF2-SHA256 · AES-256-GCM · the passphrase never reaches the server"</p>
                                <p class="encryption-setup__error" data-encryption-error="" hidden=""></p>
                                <input type="hidden" name="vault_salt" data-vault-salt="">
                                <input type="hidden" name="vault_iterations" data-vault-iterations="">
                                <input type="hidden" name="vault_iv" data-vault-iv="">
                                <input type="hidden" name="vault_wrapped" data-vault-wrapped="">
                            </div>
                            <button class="btn btn--primary btn--block" type="submit">"Create encrypted account" (ui::icon("arrow-right"))</button>
                        </form>
                        <div class="auth-alt">
                            <p>"Already have an account? " <a href=(href!(crate::auth::login_page))>"Log in"</a>"."</p>
                        </div>
                    </div>
                </section>
                <p class="auth-foot">"A quiet place to write · AGPL-3.0"</p>
            </div>
        </div>
    })
}

#[route(POST "/login")]
pub async fn login(cx: &Cx, Form(form): Form<LoginForm>) -> Result<SeeOther> {
    if !allow(cx, "login", 10, 15 * 60) {
        return Ok(see_other("/login?error=rate"));
    }
    let email = normalize_email(&form.email);
    if !allow_email(cx, "login-email", &email, 8, 15 * 60) {
        return Ok(see_other("/login?error=rate"));
    }

    let mut db = db(cx);
    let user = User::filter(User::fields().email().eq(email.clone()))
        .first()
        .exec(&mut db)
        .await?;

    // Always run the password hash, even for an unknown email, so response
    // timing does not reveal whether the account exists.
    let password_hash = user.as_ref().map_or(DUMMY_PASSWORD_HASH.as_str(), |user| {
        user.password_hash.as_str()
    });
    let password_ok = verify_password(&form.password, password_hash);

    if let Some(user) = user
        && password_ok
    {
        if !user.verified {
            return Ok(see_other("/login?error=verify"));
        }
        context::<RateLimiter>(cx).clear(&rate_key(cx, "login"));
        context::<RateLimiter>(cx).clear(&format!("login-email:email:{email}"));
        // Rotate the session on login so a pre-set cookie cannot be fixed
        // to the authenticated account.
        begin_session(cx, user.id).await?;
        return Ok(see_other("/"));
    }
    Ok(see_other("/login?error=credentials"))
}

#[route(POST "/register")]
pub async fn register(cx: &Cx, Form(form): Form<RegisterForm>) -> Result<SeeOther> {
    if !allow(cx, "register", 5, 60 * 60) {
        return Ok(see_other("/register?error=rate"));
    }
    let email = normalize_email(&form.email);
    if !valid_email(&email) {
        return Ok(see_other("/register?error=invalid_email"));
    }
    if !valid_password(&form.password) {
        return Ok(see_other("/register?error=short_password"));
    }
    if form.password != form.confirm_password {
        return Ok(see_other("/register?error=match"));
    }
    if !valid_vault_setup(
        form.vault_salt.as_deref(),
        form.vault_iterations,
        form.vault_iv.as_deref(),
        form.vault_wrapped.as_deref(),
    ) {
        return Ok(see_other("/register?error=encryption"));
    }
    if !allow_email(cx, "register-email", &email, 3, 60 * 60) {
        return Ok(see_other("/register?error=rate"));
    }

    // Hash once up front so the existing-account branch costs roughly the same
    // as the new-account branch.
    let password_hash = hash_password(&form.password);
    let mut db = db(cx);
    let exists = User::filter(User::fields().email().eq(email.clone()))
        .first()
        .exec(&mut db)
        .await?
        .is_some();
    if exists {
        let _ = send_account_exists_email(cx, &email).await;
        return Ok(see_other("/login?registered=1"));
    }

    let token = new_token();
    toasty::create!(User {
        email: email.clone(),
        password_hash,
        verified: false,
        verification_token: Some(hash_token(&token)),
        verification_expires: now() + VERIFICATION_TTL_SECONDS,
        reset_token: None,
        reset_expires: 0,
        vault_salt: form.vault_salt,
        vault_iterations: form.vault_iterations.unwrap_or(0),
        vault_iv: form.vault_iv,
        vault_wrapped: form.vault_wrapped,
    })
    .exec(&mut db)
    .await?;

    if send_verification_email(cx, &email, &token).await.is_err() {
        return Ok(see_other("/login?error=mail"));
    }

    Ok(see_other("/login?registered=1"))
}

#[route(POST "/logout")]
pub async fn logout(cx: &Cx) -> Result<SeeOther> {
    end_session(cx).await?;
    Ok(see_other("/"))
}

#[page("/verify", with(Metadata::new().title("Verify email — Prefill Journal")))]
pub async fn verify(cx: &Cx) -> Result<impl View> {
    let token = topcoat::router::query_params::<VerifyQuery>(cx)
        .ok()
        .and_then(|query| query.token.clone())
        .filter(|token| safe_token(token))
        .unwrap_or_default();

    let mut success = false;
    if !token.is_empty() {
        let mut db = db(cx);
        let user = User::filter(
            User::fields()
                .verification_token()
                .eq(Some(hash_token(&token))),
        )
        .first()
        .exec(&mut db)
        .await?;
        if let Some(mut user) = user.filter(|user| user.verification_expires > now()) {
            let verified = true;
            let verification_token: Option<String> = None;
            let verification_expires = 0i64;
            toasty::update!(user {
                verified,
                verification_token,
                verification_expires
            })
            .exec(&mut db)
            .await?;
            success = true;
        }
    }

    let signed_in = current_user(cx).await?.is_some();
    let destination = if signed_in { "/" } else { "/login" };
    let destination_label = if signed_in {
        "Go to your journal"
    } else {
        "Log in"
    };

    Ok(view! {
        if success {
            <section class="status-card">
                <div class="status-card__mark" aria-hidden="true">(ui::icon("check"))</div>
                <span class="eyebrow">"Account ready"</span>
                <h1>"Email verified"</h1>
                <p>"Your journal is open. The next page is yours to fill."</p>
                <a class="btn btn--primary" href=(destination)>(destination_label)</a>
            </section>
        } else {
            <section class="status-card">
                <div class="status-card__mark status-card__mark--error" aria-hidden="true">(ui::icon("alert"))</div>
                <span class="eyebrow">"Link unavailable"</span>
                <h1>"Verification failed"</h1>
                <p>"This link is invalid or has already been used."</p>
                <div class="form-actions">
                    <a class="btn btn--primary" href=(href!(crate::auth::resend_page))>"Send a new link"</a>
                    <a class="btn" href=(href!(crate::auth::login_page))>"Back to log in"</a>
                </div>
            </section>
        }
    })
}

#[page("/verify/resend", with(Metadata::new().title("Resend verification — Prefill Journal")))]
pub async fn resend_page(cx: &Cx) -> Result<impl View> {
    let query = topcoat::router::query_params::<ResendQuery>(cx).ok();
    let sent = query.as_ref().and_then(|query| query.sent).is_some();
    let error = query
        .as_ref()
        .and_then(|query| query.error.as_deref())
        .is_some();

    Ok(view! {
        <div class="auth-layout">
            <div class="auth-stack">
                <section class="auth-card">
                    (auth_tabs(cx, "recover"))
                    <div class="auth-card__body">
                        <div class="auth-head">
                            <span class="eyebrow">"Verification"</span>
                            <h1>"Resend the link"</h1>
                            <p>"Enter the email you registered with. If the account is waiting for verification, we will send a fresh link."</p>
                        </div>
                        if sent {
                            (ui::flash(cx, "If the account is unverified, a new verification email is on its way.", false))
                        }
                        if error {
                            (ui::flash(cx, "The email could not be sent right now. Please try again.", true))
                        }
                        <form class="auth-form" method="post" action=(href!(crate::auth::resend_verification))>
                            <div class="field">
                                <label class="field__label" for="resend-email">"Email address"</label>
                                <div class="input-wrap">
                                    (ui::icon("mail"))
                                    <input class="input input--icon" id="resend-email" type="email" name="email" placeholder="you@domain.com" autocomplete="email" maxlength=(EMAIL_MAX.to_string()) required="">
                                </div>
                            </div>
                            <button class="btn btn--primary btn--block" type="submit">"Send verification link"</button>
                        </form>
                        <div class="auth-alt">
                            <p><a href=(href!(crate::auth::login_page))>"Back to log in"</a></p>
                        </div>
                    </div>
                </section>
                <p class="auth-foot">"A quiet place to write · AGPL-3.0"</p>
            </div>
        </div>
    })
}

#[route(POST "/verify/resend")]
pub async fn resend_verification(cx: &Cx, Form(form): Form<ResendForm>) -> Result<SeeOther> {
    if !allow(cx, "resend", 5, 60 * 60) {
        return Ok(see_other("/verify/resend?error=rate"));
    }
    let email = normalize_email(&form.email);
    if !valid_email(&email) {
        return Ok(see_other("/verify/resend?sent=1"));
    }
    if !allow_email(cx, "resend-email", &email, 3, 60 * 60) {
        return Ok(see_other("/verify/resend?sent=1"));
    }

    let mut db = db(cx);
    let user = User::filter(User::fields().email().eq(email.clone()))
        .first()
        .exec(&mut db)
        .await?;
    if let Some(mut user) = user.filter(|user| !user.verified) {
        let token = new_token();
        let verification_token = Some(hash_token(&token));
        let verification_expires = now() + VERIFICATION_TTL_SECONDS;
        toasty::update!(user {
            verification_token,
            verification_expires
        })
        .exec(&mut db)
        .await?;

        if send_verification_email(cx, &email, &token).await.is_err() {
            return Ok(see_other("/verify/resend?error=mail"));
        }
    }

    Ok(see_other("/verify/resend?sent=1"))
}

#[page("/forgot", with(Metadata::new().title("Forgot password — Prefill Journal")))]
pub async fn forgot_page(cx: &Cx) -> Result<impl View> {
    let sent = topcoat::router::query_params::<ForgotQuery>(cx)
        .ok()
        .and_then(|query| query.sent)
        .is_some();

    Ok(view! {
        <div class="auth-layout">
            <div class="auth-stack">
                <section class="auth-card">
                    (auth_tabs(cx, "recover"))
                    <div class="auth-card__body">
                        <div class="auth-head">
                            <span class="eyebrow">"Recovery"</span>
                            <h1>"Forgot password"</h1>
                            <p>"We will email you a one-hour link to choose a new password."</p>
                        </div>
                        if sent {
                            (ui::flash(cx, "If that email exists, a reset link has been sent. Check your inbox.", false))
                        }
                        <form class="auth-form" method="post" action=(href!(crate::auth::forgot))>
                            <div class="field">
                                <label class="field__label" for="forgot-email">"Email address"</label>
                                <div class="input-wrap">
                                    (ui::icon("mail"))
                                    <input class="input input--icon" id="forgot-email" type="email" name="email" placeholder="you@domain.com" autocomplete="email" maxlength=(EMAIL_MAX.to_string()) required="">
                                </div>
                            </div>
                            <button class="btn btn--primary btn--block" type="submit">"Send reset link"</button>
                        </form>
                        <div class="auth-alt">
                            <p><a href=(href!(crate::auth::login_page))>"Back to log in"</a></p>
                        </div>
                    </div>
                </section>
                <p class="auth-foot">"A quiet place to write · AGPL-3.0"</p>
            </div>
        </div>
    })
}

#[route(POST "/forgot")]
pub async fn forgot(cx: &Cx, Form(form): Form<ForgotForm>) -> Result<SeeOther> {
    if !allow(cx, "forgot", 5, 60 * 60) {
        return Ok(see_other("/forgot?sent=1"));
    }
    let email = normalize_email(&form.email);
    if valid_email(&email) && allow_email(cx, "forgot-email", &email, 3, 60 * 60) {
        let mut db = db(cx);
        let user = User::filter(User::fields().email().eq(email.clone()))
            .first()
            .exec(&mut db)
            .await?;
        if let Some(mut user) = user {
            let token = new_token();
            let reset_token = Some(hash_token(&token));
            let reset_expires = now() + RESET_TTL_SECONDS;
            toasty::update!(user {
                reset_token,
                reset_expires
            })
            .exec(&mut db)
            .await?;
            // Delivery failures are logged with retry; the public response
            // stays generic so it cannot reveal whether the address exists.
            let _ = send_reset_email(cx, &email, &token).await;
        }
    }
    Ok(see_other("/forgot?sent=1"))
}

#[page("/reset", with(Metadata::new().title("Reset password — Prefill Journal")))]
pub async fn reset_page(cx: &Cx) -> Result<impl View> {
    let query = topcoat::router::query_params::<ResetQuery>(cx).ok();
    let token = query
        .as_ref()
        .and_then(|query| query.token.clone())
        .filter(|token| safe_token(token))
        .unwrap_or_default();
    let error = match query.as_ref().and_then(|query| query.error.as_deref()) {
        Some("invalid") => "This reset link is invalid or has expired.",
        Some("short") => "Choose a password with at least 8 characters.",
        Some("match") => "The two passwords do not match.",
        Some(_) => "Check the form and try again.",
        None => "",
    };

    if token.is_empty() {
        return Ok(view! {
            <section class="status-card">
                <div class="status-card__mark status-card__mark--error" aria-hidden="true">(ui::icon("alert"))</div>
                <span class="eyebrow">"Link unavailable"</span>
                <h1>"Reset link missing"</h1>
                <p>"Request a fresh password reset link to continue."</p>
                <a class="btn btn--primary" href=(href!(crate::auth::forgot_page))>"Request a new link"</a>
            </section>
        }.boxed());
    }

    Ok(view! {
        <div class="auth-layout">
            <div class="auth-stack">
                <section class="auth-card">
                    (auth_tabs(cx, "recover"))
                    <div class="auth-card__body">
                        <div class="auth-head">
                            <span class="eyebrow">"Recovery"</span>
                            <h1>"Choose a new password"</h1>
                            <p>"The reset link works once and expires after one hour."</p>
                        </div>
                        if !error.is_empty() {
                            (ui::flash(cx, error, true))
                        }
                        <form class="auth-form" method="post" action=(href!(crate::auth::reset))>
                            <input type="hidden" name="token" value=(token)>
                            <div class="field">
                                <label class="field__label" for="reset-password">"New password"</label>
                                <div class="input-wrap">
                                    (ui::icon("lock"))
                                    <input class="input input--icon" id="reset-password" type="password" name="password" placeholder="At least 8 characters" autocomplete="new-password" minlength=(PASSWORD_MIN.to_string()) maxlength=(PASSWORD_MAX.to_string()) required="">
                                </div>
                            </div>
                            <div class="field">
                                <label class="field__label" for="reset-confirm">"Confirm new password"</label>
                                <div class="input-wrap">
                                    (ui::icon("lock"))
                                    <input class="input input--icon" id="reset-confirm" type="password" name="confirm_password" placeholder="Repeat your new password" autocomplete="new-password" minlength=(PASSWORD_MIN.to_string()) maxlength=(PASSWORD_MAX.to_string()) required="">
                                </div>
                            </div>
                            <button class="btn btn--primary btn--block" type="submit">"Reset password"</button>
                        </form>
                        <div class="auth-alt">
                            <p><a href=(href!(crate::auth::login_page))>"Back to log in"</a></p>
                        </div>
                    </div>
                </section>
                <p class="auth-foot">"A quiet place to write · AGPL-3.0"</p>
            </div>
        </div>
    }.boxed())
}

#[route(POST "/reset")]
pub async fn reset(cx: &Cx, Form(form): Form<ResetForm>) -> Result<SeeOther> {
    if !allow(cx, "reset", 10, 60 * 60) {
        return Ok(see_other("/reset?error=invalid"));
    }
    let token = form.token;
    let token_suffix = if safe_token(&token) {
        format!("&token={token}")
    } else {
        String::new()
    };

    if !safe_token(&token) {
        return Ok(see_other("/reset?error=invalid"));
    }
    if !valid_password(&form.password) {
        return Ok(see_other(format!("/reset?error=short{token_suffix}")));
    }
    if form.password != form.confirm_password {
        return Ok(see_other(format!("/reset?error=match{token_suffix}")));
    }

    let mut db = db(cx);
    let user = User::filter(User::fields().reset_token().eq(Some(hash_token(&token))))
        .first()
        .exec(&mut db)
        .await?;
    if let Some(mut user) = user.filter(|user| user.reset_expires > now()) {
        let password_hash = hash_password(&form.password);
        let reset_token: Option<String> = None;
        let reset_expires = 0i64;
        toasty::update!(user {
            password_hash,
            reset_token,
            reset_expires
        })
        .exec(&mut db)
        .await?;
        end_user_sessions(cx, user.id).await?;
        end_session(cx).await?;
        return Ok(see_other("/login?reset=1"));
    }
    Ok(see_other("/reset?error=invalid"))
}

#[cfg(test)]
mod tests {
    use super::{
        hash_token, normalize_email, safe_token, valid_email, valid_password, valid_vault_setup,
    };

    #[test]
    fn emails_are_trimmed_and_lowercased() {
        assert_eq!(normalize_email("  Ada@Example.COM "), "ada@example.com");
    }

    #[test]
    fn only_plausible_emails_pass() {
        assert!(valid_email("ada@example.com"));
        assert!(valid_email("ada+journal@example.co.uk"));
        assert!(!valid_email("ada@example"));
        assert!(!valid_email("@example.com"));
        assert!(!valid_email("ada @example.com"));
        assert!(!valid_email("ada@.com"));
        assert!(!valid_email(&format!("a@{}", "x".repeat(300))));
    }

    #[test]
    fn passwords_have_a_bounded_length() {
        assert!(!valid_password("short"));
        assert!(valid_password("eightchr"));
        assert!(!valid_password(&"x".repeat(129)));
    }

    #[test]
    fn reset_tokens_are_url_safe() {
        assert!(safe_token("0d40b9b5-4e1c-4f2f-9d2c-4610f4e1cf11"));
        assert!(!safe_token("token&next=https://example.com"));
        assert!(!safe_token(""));
    }

    #[test]
    fn vault_setup_requires_a_bounded_wrapped_key() {
        let salt = "AAAAAAAAAAAAAAAAAAAAAA==";
        let iv = "AAAAAAAAAAAAAAAA";
        let wrapped = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        assert!(valid_vault_setup(
            Some(salt),
            Some(310_000),
            Some(iv),
            Some(wrapped)
        ));
        assert!(!valid_vault_setup(
            None,
            Some(310_000),
            Some(iv),
            Some(wrapped)
        ));
        assert!(!valid_vault_setup(
            Some(salt),
            Some(1_000),
            Some(iv),
            Some(wrapped)
        ));
        assert!(!valid_vault_setup(
            Some(salt),
            Some(310_000),
            Some("short"),
            Some(wrapped)
        ));
        assert!(!valid_vault_setup(
            Some(salt),
            Some(310_000),
            Some(iv),
            Some("plain")
        ));
    }

    #[test]
    fn tokens_are_hashed_not_stored_verbatim() {
        let token = "0d40b9b5-4e1c-4f2f-9d2c-4610f4e1cf11";
        let hash = hash_token(token);
        assert_eq!(hash, hash_token(token));
        assert_ne!(hash, token);
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|character| character.is_ascii_hexdigit()));
    }
}
