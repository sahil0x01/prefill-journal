use serde::Deserialize;
use topcoat::{
    Result,
    context::{Cx, context},
    mail::{Mail, Mailbox, send},
    router::{
        content::Form,
        error::{SeeOther, see_other},
        href, page, route,
    },
    view::{View, view},
};

use crate::{
    SessionStore, User, app_url, db, hash_password, new_token, now, verify_password,
};

#[derive(Deserialize)]
struct LoginForm {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct RegisterForm {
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

#[topcoat::router::query_params(error = bad_request)]
struct LoginQuery {
    error: Option<i64>,
}

#[topcoat::router::query_params(error = bad_request)]
struct VerifyQuery {
    token: Option<String>,
}

#[topcoat::router::query_params(error = bad_request)]
struct ResetQuery {
    token: Option<String>,
    error: Option<i64>,
}

#[topcoat::router::query_params(error = bad_request)]
struct ForgotQuery {
    sent: Option<i64>,
}

#[page("/login")]
pub async fn login_page(cx: &Cx) -> Result<impl View> {
    let failed = topcoat::router::query_params::<LoginQuery>(cx)
        .ok()
        .and_then(|q| q.error)
        .is_some();
    Ok(view! {
        <h1>"Log in"</h1>
        if failed {
            <p style="color: red">"Invalid email, password, or unverified account."</p>
        }
        <form method="post" action=(href!(crate::auth::login))>
            <p><input type="email" name="email" placeholder="Email" required=""></p>
            <p><input type="password" name="password" placeholder="Password" required=""></p>
            <p><button type="submit">"Log in"</button></p>
        </form>
        <p><a href=(href!(crate::auth::forgot_page))>"Forgot password?"</a></p>
        <p><a href=(href!(crate::auth::register_page))>"Create an account"</a></p>
    })
}

#[page("/register")]
pub async fn register_page(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <h1>"Register"</h1>
        <form method="post" action=(href!(crate::auth::register))>
            <p><input type="email" name="email" placeholder="Email" required=""></p>
            <p><input type="password" name="password" placeholder="Password (min 8)" required=""></p>
            <p><button type="submit">"Register"</button></p>
        </form>
        <p><a href=(href!(crate::auth::login_page))>"Already have an account?"</a></p>
    })
}

#[route(POST "/login")]
pub async fn login(cx: &Cx, Form(form): Form<LoginForm>) -> Result<SeeOther> {
    let email = form.email.trim().to_lowercase();
    let mut db = db(cx);
    let user = User::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .find(|u| u.email == email);

    if let Some(user) = user {
        if user.verified && verify_password(&form.password, &user.password_hash) {
            let session = topcoat::session::start(cx).await?;
            context::<SessionStore>(cx).insert(session.token_hash, user.id);
            return Ok(see_other("/"));
        }
    }
    Ok(see_other("/login?error=1"))
}

#[route(POST "/register")]
pub async fn register(cx: &Cx, Form(form): Form<RegisterForm>) -> Result<SeeOther> {
    let email = form.email.trim().to_lowercase();
    let password = form.password;
    if email.is_empty() || password.len() < 8 {
        return Ok(see_other("/register"));
    }

    let mut db = db(cx);
    let exists = User::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .any(|u| u.email == email);
    if exists {
        return Ok(see_other("/register"));
    }

    let token = new_token();
    toasty::create!(User {
        email: email.clone(),
        password_hash: hash_password(&password),
        verified: false,
        verification_token: Some(token.clone()),
        reset_token: None,
        reset_expires: 0,
    })
    .exec(&mut db)
    .await?;

    let link = format!("{}/verify?token={}", app_url(), token);
    let body = format!(
        "Welcome to Prefill Journal!\n\nVerify your email by opening this link:\n{}\n",
        link
    );
    let mail = Mail::builder()
        .from(Mailbox::new("noreply@example.com")?)
        .to([Mailbox::new(&email)?])
        .subject("Verify your Prefill Journal account")
        .text(body)
        .build()?;
    let _ = send(cx, mail).await;

    Ok(see_other("/login"))
}

#[route(POST "/logout")]
pub async fn logout(cx: &Cx) -> Result<SeeOther> {
    if let Some(hash) = topcoat::session::stop(cx).await? {
        context::<SessionStore>(cx).remove(&hash);
    }
    Ok(see_other("/"))
}

#[page("/verify")]
pub async fn verify(cx: &Cx) -> Result<impl View> {
    let token = topcoat::router::query_params::<VerifyQuery>(cx)
        .ok()
        .and_then(|q| q.token.clone())
        .unwrap_or_default();

    let mut success = false;
    if !token.is_empty() {
        let mut db = db(cx);
        let users = User::all().exec(&mut db).await?;
        if let Some(mut user) = users
            .into_iter()
            .find(|u| u.verification_token.as_deref() == Some(&token))
        {
            let verified = true;
            let verification_token: Option<String> = None;
            toasty::update!(user {
                verified,
                verification_token
            })
            .exec(&mut db)
            .await?;
            success = true;
        }
    }

    Ok(view! {
        if success {
            <h1>"Email verified"</h1>
            <p>"Your account is now active."</p>
            <p><a href=(href!(crate::auth::login_page))>"Log in"</a></p>
        } else {
            <h1>"Verification failed"</h1>
            <p>"This link is invalid or has already been used."</p>
        }
    })
}

#[page("/forgot")]
pub async fn forgot_page(cx: &Cx) -> Result<impl View> {
    let sent = topcoat::router::query_params::<ForgotQuery>(cx)
        .ok()
        .and_then(|q| q.sent)
        .is_some();
    Ok(view! {
        <h1>"Forgot password"</h1>
        if sent {
            <p>"If that email exists, a reset link has been sent."</p>
        }
        <form method="post" action=(href!(crate::auth::forgot))>
            <p><input type="email" name="email" placeholder="Email" required=""></p>
            <p><button type="submit">"Send reset link"</button></p>
        </form>
        <p><a href=(href!(crate::auth::login_page))>"Back to log in"</a></p>
    })
}

#[route(POST "/forgot")]
pub async fn forgot(cx: &Cx, Form(form): Form<ForgotForm>) -> Result<SeeOther> {
    let email = form.email.trim().to_lowercase();
    let mut db = db(cx);
    let users = User::all().exec(&mut db).await?;
    if let Some(mut user) = users.into_iter().find(|u| u.email == email) {
        let token = new_token();
        let expires = now() + 3600;
        let reset_token = Some(token.clone());
        let reset_expires = expires;
        toasty::update!(user {
            reset_token,
            reset_expires
        })
        .exec(&mut db)
        .await?;

        let link = format!("{}/reset?token={}", app_url(), token);
        let body = format!(
            "Reset your Prefill Journal password by opening this link:\n{}\n",
            link
        );
        let mail = Mail::builder()
            .from(Mailbox::new("noreply@example.com")?)
            .to([Mailbox::new(&email)?])
            .subject("Reset your Prefill Journal password")
            .text(body)
            .build()?;
        let _ = send(cx, mail).await;
    }
    Ok(see_other("/forgot?sent=1"))
}

#[page("/reset")]
pub async fn reset_page(cx: &Cx) -> Result<impl View> {
    let token = topcoat::router::query_params::<ResetQuery>(cx)
        .ok()
        .and_then(|q| q.token.clone())
        .unwrap_or_default();
    let failed = topcoat::router::query_params::<ResetQuery>(cx)
        .ok()
        .and_then(|q| q.error)
        .is_some();
    Ok(view! {
        <h1>"Reset password"</h1>
        if failed {
            <p style="color: red">"Invalid or expired reset link."</p>
        }
        <form method="post" action=(href!(crate::auth::reset))>
            <input type="hidden" name="token" value=(token)>
            <p><input type="password" name="password" placeholder="New password (min 8)" required=""></p>
            <p><button type="submit">"Reset password"</button></p>
        </form>
    })
}

#[route(POST "/reset")]
pub async fn reset(cx: &Cx, Form(form): Form<ResetForm>) -> Result<SeeOther> {
    if form.password.len() < 8 {
        return Ok(see_other("/reset?error=1"));
    }
    let mut db = db(cx);
    let users = User::all().exec(&mut db).await?;
    if let Some(mut user) = users
        .into_iter()
        .find(|u| u.reset_token.as_deref() == Some(&form.token))
    {
        if user.reset_expires > now() {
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
            return Ok(see_other("/login"));
        }
    }
    Ok(see_other("/reset?error=1"))
}
