use serde::Deserialize;
use topcoat::{
    Result,
    context::Cx,
    cookie::Cookies,
    router::{
        content::Form,
        error::see_other,
        page,
    },
    view::{View, view},
};

use crate::components::{
    button::button,
    card::{card, card_content, card_description, card_header, card_title},
    input::input,
};
use crate::db::db;
use crate::features::auth;

#[derive(Deserialize)]
struct SignupForm {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct LoginForm {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct ForgotForm {
    email: String,
}

#[derive(Deserialize)]
struct ResetForm {
    token: String,
    password: String,
}

#[page("/signup")]
async fn signup_page(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <main class="mx-auto max-w-md px-4 py-16">
            card(
                card_header(
                    card_title("Create account")
                    card_description("Your journal stays end-to-end encrypted.")
                )
                card_content(
                    <form method="post" action="/signup" class="space-y-4">
                        <label class="block">
                            <span class="text-sm">"Email"</span>
                            input(attrs: topcoat::view::attributes! { type="email" name="email" required="" })
                        </label>
                        <label class="block">
                            <span class="text-sm">"Password"</span>
                            input(attrs: topcoat::view::attributes! { type="password" name="password" required="" })
                        </label>
                        button(attrs: topcoat::view::attributes! { type="submit" }, "Sign up")
                    </form>
                    <p class="mt-4 text-sm"><a href="/login">"Already have an account?"</a></p>
                )
            )
        </main>
    })
}

#[page(POST "/signup")]
async fn signup_submit(cx: &Cx, Form(input): Form<SignupForm>) -> Result<impl View> {
    match auth::User::create_account(cx, input.email.trim(), &input.password).await {
        Ok(user) => {
            let token = auth::create_session(cx, user.id).await?;
            set_session_cookie(cx, &token);
            Err(see_other("/").into())
        }
        Err(_) => Ok(view! {
            <main class="mx-auto max-w-md px-4 py-16">
                card(
                    card_header(card_title("Sign up failed"))
                    card_content(<p>"Could not create account. Email may already be in use."</p>)
                )
            </main>
        }),
    }
}

#[page("/login")]
async fn login_page(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <main class="mx-auto max-w-md px-4 py-16">
            card(
                card_header(
                    card_title("Log in")
                )
                card_content(
                    <form method="post" action="/login" class="space-y-4">
                        <label class="block">
                            <span class="text-sm">"Email"</span>
                            input(attrs: topcoat::view::attributes! { type="email" name="email" required="" })
                        </label>
                        <label class="block">
                            <span class="text-sm">"Password"</span>
                            input(attrs: topcoat::view::attributes! { type="password" name="password" required="" })
                        </label>
                        button(attrs: topcoat::view::attributes! { type="submit" }, "Log in")
                    </form>
                    <p class="mt-4 text-sm"><a href="/forgot">"Forgot password?"</a></p>
                    <p class="mt-2 text-sm"><a href="/signup">"Create account"</a></p>
                )
            )
        </main>
    })
}

#[page(POST "/login")]
async fn login_submit(cx: &Cx, Form(input): Form<LoginForm>) -> Result<impl View> {
    let user = auth::User::find_by_email(cx, input.email.trim()).await?;
    match user {
        Some(user) if auth::verify_password(&user.password_hash, &input.password) => {
            let token = auth::create_session(cx, user.id).await?;
            set_session_cookie(cx, &token);
            Err(see_other("/journal").into())
        }
        _ => Ok(view! {
            <main class="mx-auto max-w-md px-4 py-16">
                card(
                    card_header(card_title("Login failed"))
                    card_content(<p>"Invalid email or password."</p>)
                )
            </main>
        }),
    }
}

#[page(POST "/logout")]
async fn logout(cx: &Cx) -> Result<()> {
    if let Some(token) = session_token(cx) {
        let _ = auth::delete_session(cx, &token).await;
    }
    clear_session_cookie(cx);
    Err(see_other("/").into())
}

#[page("/forgot")]
async fn forgot_page(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <main class="mx-auto max-w-md px-4 py-16">
            card(
                card_header(card_title("Forgot password"))
                card_content(
                    <form method="post" action="/forgot" class="space-y-4">
                        <label class="block">
                            <span class="text-sm">"Email"</span>
                            input(attrs: topcoat::view::attributes! { type="email" name="email" required="" })
                        </label>
                        button(attrs: topcoat::view::attributes! { type="submit" }, "Send reset link")
                    </form>
                )
            )
        </main>
    })
}

#[page(POST "/forgot")]
async fn forgot_submit(cx: &Cx, Form(input): Form<ForgotForm>) -> Result<impl View> {
    if let Some(user) = auth::User::find_by_email(cx, input.email.trim()).await? {
        let token = auth::create_password_reset_token(cx, user.id).await?;
        let link = format!("/reset/{}", token);
        // Send email via Resend if configured; otherwise print the link.
        send_reset_email(&input.email, &link).await;
    }
    Ok(view! {
        <main class="mx-auto max-w-md px-4 py-16">
            card(
                card_header(card_title("Check your email"))
                card_content(<p>"If an account exists for that email, a reset link has been sent."</p>)
            )
        </main>
    })
}

#[page("/reset/{token}")]
async fn reset_page(cx: &Cx, token: String) -> Result<impl View> {
    Ok(view! {
        <main class="mx-auto max-w-md px-4 py-16">
            card(
                card_header(card_title("Reset password"))
                card_content(
                    <form method="post" action="/reset" class="space-y-4">
                        <input type="hidden" name="token" value=(token) />
                        <label class="block">
                            <span class="text-sm">"New password"</span>
                            input(attrs: topcoat::view::attributes! { type="password" name="password" required="" })
                        </label>
                        button(attrs: topcoat::view::attributes! { type="submit" }, "Reset password")
                    </form>
                )
            )
        </main>
    })
}

#[page(POST "/reset")]
async fn reset_submit(cx: &Cx, Form(input): Form<ResetForm>) -> Result<impl View> {
    let token = input.token.clone();
    if let Some((prt, user)) = auth::verify_password_reset_token(cx, &token).await? {
        // Update password
        let new_hash = auth::hash_password(&input.password)?;
        let mut db = db(cx);
        let mut u = auth::User::get_by_id(&mut db, &user.id).await?;
        u.update().password_hash(new_hash).exec(&mut db).await?;
        let _ = auth::consume_password_reset_token(cx, prt.id).await;
        let _ = auth::delete_all_sessions_for_user(cx, user.id).await;
        Ok(view! {
            <main class="mx-auto max-w-md px-4 py-16">
                card(
                    card_header(card_title("Password reset"))
                    card_content(<p>"Your password has been reset. You can now log in."</p> <a href="/login">"Log in"</a>)
                )
            </main>
        })
    } else {
        Ok(view! {
            <main class="mx-auto max-w-md px-4 py-16">
                card(
                    card_header(card_title("Invalid or expired link"))
                    card_content(<p>"This reset link is no longer valid."</p>)
                )
            </main>
        })
    }
}

fn session_token(cx: &Cx) -> Option<String> {
    topcoat::cookie::cookies(cx).get("session").map(|c| c.value().to_owned())
}

fn set_session_cookie(cx: &Cx, token: &str) {
    topcoat::cookie::cookies(cx).add(
        topcoat::cookie::Cookie::build(("session", token.to_owned()))
            .path("/")
            .http_only(true)
            .same_site(topcoat::cookie::SameSite::Lax),
    );
}

fn clear_session_cookie(cx: &Cx) {
    topcoat::cookie::cookies(cx).remove(
        topcoat::cookie::Cookie::build(("session", "")).path("/").build(),
    );
}

async fn send_reset_email(email: &str, link: &str) {
    let api_key = std::env::var("RESEND_API_KEY").unwrap_or_default();
    let from = std::env::var("EMAIL_FROM").unwrap_or_else(|_| "onboarding@resend.dev".to_owned());
    if api_key.is_empty() {
        // Dev fallback: print the link.
        eprintln!("Password reset link for {}: {}", email, link);
        return;
    }
    use lettre::{
        AsyncSmtpTransport, AsyncTransport, Tokio1Executor, message::header::ContentType,
        transport::smtp::authentication::Credentials,
    };
    let creds = Credentials::new("resend".to_owned(), api_key);
    let mailer: AsyncSmtpTransport<Tokio1Executor> =
        AsyncSmtpTransport::<Tokio1Executor>::relay("smtp.resend.com")
            .unwrap()
            .credentials(creds)
            .build();
    let email_msg = lettre::Message::builder()
        .from(from.parse().unwrap())
        .to(email.parse().unwrap())
        .subject("Reset your password")
        .header(ContentType::TEXT_PLAIN)
        .body(format!("Reset your password: {}", link))
        .unwrap();
    let _ = mailer.send(email_msg).await;
}

// Helper to get current user from session cookie.
pub async fn current_user(cx: &Cx) -> Result<Option<auth::User>> {
    if let Some(token) = session_token(cx) {
        auth::user_from_session_token(cx, &token).await
    } else {
        Ok(None)
    }
}