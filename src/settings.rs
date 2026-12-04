use serde::Deserialize;
use topcoat::metadata::Metadata;
use topcoat::{
    Result,
    context::{Cx, context},
    router::{
        content::Form,
        error::{SeeOther, see_other},
        href, page, route,
    },
    view::{View, ViewExt, view},
};

use crate::{Entry, SessionStore, User, current_user, db, hash_password, ui, verify_password};

#[derive(Deserialize)]
struct PasswordForm {
    current_password: String,
    new_password: String,
    confirm_password: String,
}

#[topcoat::router::query_params(error = bad_request)]
struct SettingsQuery {
    saved: Option<i64>,
    error: Option<String>,
}

#[page("/settings", with(Metadata::new().title("Settings — Prefill Journal")))]
pub async fn settings(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };

    let query = topcoat::router::query_params::<SettingsQuery>(cx)?;
    let saved = query.saved.is_some();
    let error = match query.error.as_deref() {
        Some("current") => "Your current password is not correct.",
        Some("short") => "Choose a new password with at least 8 characters.",
        Some("match") => "The new passwords do not match.",
        Some(_) => "Check the form and try again.",
        None => "",
    };

    let mut db = db(cx);
    let entries = Entry::filter(Entry::fields().user_id().eq(user.id))
        .exec(&mut db)
        .await?;
    let stats = ui::stats(&entries);
    let name = ui::display_name(&user.email);
    let count_label = format!(
        "{} {} · {} words",
        stats.entries,
        if stats.entries == 1 {
            "entry"
        } else {
            "entries"
        },
        stats.words
    );

    Ok(view! {
        <section class="page-head">
            <div class="page-head__copy">
                <span class="eyebrow">"Your account"</span>
                <h1>"Settings"</h1>
                <p>(format!("Signed in as {name}. Your words stay with you."))</p>
            </div>
            <a class="btn" href=(href!(crate::journal::journal))>"Back to journal"</a>
        </section>
        if saved {
            (ui::flash(cx, "Password updated.", false))
        }
        <div class="settings-grid">
            <section class="panel">
                <h2>"Account"</h2>
                <dl class="account-list">
                    <dt>"Email"</dt>
                    <dd>(user.email.clone())</dd>
                    <dt>"Status"</dt>
                    <dd>"Verified"</dd>
                    <dt>"Entries"</dt>
                    <dd>(count_label)</dd>
                    <dt>"Days"</dt>
                    <dd>(format!("{} {}", stats.days, if stats.days == 1 { "day written" } else { "days written" }))</dd>
                </dl>
                <a class="btn btn--primary" href=(href!(crate::journal::export))>"Export journal (.json)"</a>
                <p class="small muted mt-1">"A complete copy of your entries, formatted for backup or moving elsewhere."</p>
            </section>
            <section class="panel">
                <h2>"Change password"</h2>
                if !error.is_empty() {
                    (ui::flash(cx, error, true))
                }
                <form method="post" action=(href!(crate::settings::change_password))>
                    <div class="field">
                        <label for="current-password">"Current password"</label>
                        <input class="input" id="current-password" type="password" name="current_password" autocomplete="current-password" maxlength="128" required="">
                    </div>
                    <div class="field">
                        <label for="new-password">"New password"</label>
                        <input class="input" id="new-password" type="password" name="new_password" autocomplete="new-password" minlength="8" maxlength="128" required="">
                        <span class="field__hint">"At least 8 characters."</span>
                    </div>
                    <div class="field">
                        <label for="confirm-password">"Confirm new password"</label>
                        <input class="input" id="confirm-password" type="password" name="confirm_password" autocomplete="new-password" minlength="8" maxlength="128" required="">
                    </div>
                    <button class="btn btn--primary" type="submit">"Update password"</button>
                </form>
            </section>
        </div>
    }
    .boxed())
}

#[route(POST "/settings/password")]
pub async fn change_password(cx: &Cx, Form(form): Form<PasswordForm>) -> Result<SeeOther> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };

    let mut db = db(cx);
    let mut user = match User::get_by_id(&mut db, user.id).await {
        Ok(user) => user,
        Err(error) if error.is_record_not_found() => return Ok(see_other("/login")),
        Err(error) => return Err(error.into()),
    };

    if !verify_password(&form.current_password, &user.password_hash) {
        return Ok(see_other("/settings?error=current"));
    }
    if !crate::auth::valid_password(&form.new_password) {
        return Ok(see_other("/settings?error=short"));
    }
    if form.new_password != form.confirm_password {
        return Ok(see_other("/settings?error=match"));
    }

    let password_hash = hash_password(&form.new_password);
    toasty::update!(user { password_hash })
        .exec(&mut db)
        .await?;

    // Invalidate every session for this account, then issue a fresh one for
    // the browser that just changed the password.
    if let Some(old_hash) = topcoat::session::stop(cx).await? {
        context::<SessionStore>(cx).remove(&old_hash);
    }
    context::<SessionStore>(cx).remove_user(user.id);
    let session = topcoat::session::start(cx).await?;
    context::<SessionStore>(cx).insert(session.token_hash, user.id);

    Ok(see_other("/settings?saved=1"))
}
