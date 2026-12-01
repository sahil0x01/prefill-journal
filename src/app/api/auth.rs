use serde::Deserialize;

use topcoat::{
    Result,
    context::Cx,
    router::{
        content::Form,
        error::{SeeOther, see_other},
        href,
        route,
    },
};

use crate::features::user;

#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
}

#[route(POST "/api/auth/signup")]
pub async fn signup(cx: &Cx, Form(input): Form<Credentials>) -> Result<SeeOther> {
    let email = input.email.trim().to_owned();
    let password = input.password;
    if email.is_empty() || password.len() < 8 {
        return Err(topcoat::router::error::unauthorized().into());
    }
    let user = user::create_user(cx, &email, &password).await?;
    user::start_session(cx, user.id).await?;
    Ok(see_other(href!(crate::app::journal::page).resolve(cx)))
}

#[route(POST "/api/auth/login")]
pub async fn login(cx: &Cx, Form(input): Form<Credentials>) -> Result<SeeOther> {
    let email = input.email.trim().to_owned();
    let password = input.password;
    let Some(user) = user::verify_user(cx, &email, &password).await? else {
        return Err(topcoat::router::error::unauthorized().into());
    };
    user::start_session(cx, user.id).await?;
    Ok(see_other(href!(crate::app::journal::page).resolve(cx)))
}

#[route(POST "/api/auth/logout")]
pub async fn logout(cx: &Cx) -> Result<SeeOther> {
    user::end_session(cx).await?;
    Ok(see_other(href!(crate::app::home).resolve(cx)))
}