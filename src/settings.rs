use serde::Deserialize;
use topcoat::metadata::Metadata;
use topcoat::{
    Result,
    context::{Cx, context},
    router::{
        content::{Form, Json},
        error::{SeeOther, bad_request, forbidden, see_other, unauthorized},
        href, page,
        response::{IntoResponse, Response},
        route,
    },
    view::{BoxView, View, ViewExt, view},
};

use crate::{
    Entry, RateLimiter, Session, User, begin_session, current_user, db, end_session,
    end_user_sessions, hash_password, rate_key, ui, verify_password,
};

#[derive(Deserialize)]
struct PasswordForm {
    current_password: String,
    new_password: String,
    confirm_password: String,
}

#[derive(Deserialize)]
struct DeleteAccountForm {
    email: String,
    password: String,
    confirm: String,
}

#[derive(Deserialize)]
struct VaultSetup {
    salt: String,
    iterations: i64,
    iv: String,
    wrapped: String,
}

#[topcoat::router::query_params(error = bad_request)]
struct SettingsQuery {
    saved: Option<i64>,
    deleted: Option<i64>,
    error: Option<String>,
}

pub fn panel<'a>(cx: &'a Cx, user: &User, stats: ui::Stats) -> BoxView<'a> {
    let name = ui::display_name(&user.email);
    let email = user.email.clone();
    let count_label = match stats.words {
        Some(words) => format!(
            "{} {}, {words} words",
            stats.entries,
            if stats.entries == 1 {
                "entry"
            } else {
                "entries"
            }
        ),
        None => format!(
            "{} {}, encrypted",
            stats.entries,
            if stats.entries == 1 {
                "entry"
            } else {
                "entries"
            }
        ),
    };
    let vault_configured = user.vault_configured();
    let vault_label = if vault_configured {
        "Vault configured"
    } else {
        "Vault not set up"
    };
    let vault_tag_class = if vault_configured {
        "tag tag--success"
    } else {
        "tag tag--warning"
    };

    view! {
        <div class="settings" data-settings="">
            <nav class="settings-tabs" aria-label="Settings sections" role="tablist">
                <button class="settings-tab settings-tab--active" type="button" role="tab" aria-selected="true" data-settings-tab="appearance">"Appearance"</button>
                <button class="settings-tab" type="button" role="tab" aria-selected="false" data-settings-tab="data">"Data"</button>
                <button class="settings-tab" type="button" role="tab" aria-selected="false" data-settings-tab="security">"Security"</button>
                <button class="settings-tab" type="button" role="tab" aria-selected="false" data-settings-tab="account">"Account"</button>
            </nav>

            <section class="settings-panel" role="tabpanel" data-settings-panel="appearance">
                <div class="panel__head">
                    <h2>"Appearance"</h2>
                    <span class="mono muted">"Saved in this browser"</span>
                </div>
                <div class="pref-block">
                    <span class="field__label">"Theme"</span>
                    <div class="pref-grid" role="group" aria-label="Theme">
                        <button class="pref-card pref-card--active" type="button" data-pref-theme="midnight">
                            <span class="pref-swatch pref-swatch--midnight" aria-hidden="true"></span>
                            <span>"Midnight"</span>
                            <span class="pref-card__hint">"Charcoal and yellow"</span>
                        </button>
                        <button class="pref-card" type="button" data-pref-theme="paper">
                            <span class="pref-swatch pref-swatch--paper" aria-hidden="true"></span>
                            <span>"Paper"</span>
                            <span class="pref-card__hint">"Warm light"</span>
                        </button>
                        <button class="pref-card" type="button" data-pref-theme="contrast">
                            <span class="pref-swatch pref-swatch--contrast" aria-hidden="true"></span>
                            <span>"High contrast"</span>
                            <span class="pref-card__hint">"Black and yellow"</span>
                        </button>
                    </div>
                </div>
                <div class="pref-row">
                    <label class="field">
                        <span class="field__label">"Typeface"</span>
                        <select class="input" data-pref-font="">
                            <option value="instrument">"Instrument Sans"</option>
                            <option value="mono">"Spline Sans Mono"</option>
                            <option value="system">"System sans"</option>
                        </select>
                    </label>
                    <label class="field">
                        <span class="field__label">"Text size"</span>
                        <select class="input" data-pref-size="">
                            <option value="compact">"Compact"</option>
                            <option value="regular">"Regular"</option>
                            <option value="large">"Large"</option>
                        </select>
                    </label>
                    <label class="field">
                        <span class="field__label">"Time zone"</span>
                        <select class="input" data-pref-timezone="">
                            <option value="auto">"Auto (this browser)"</option>
                            <option value="utc">"UTC"</option>
                        </select>
                    </label>
                </div>
                <p class="small muted">"Display preferences apply to this browser only. Dates and the journal window follow the selected time zone."</p>
            </section>

            <section class="settings-panel" role="tabpanel" data-settings-panel="data" hidden="">
                <div class="panel__head">
                    <h2>"Data"</h2>
                    <span class="mono muted">(count_label.clone())</span>
                </div>
                <p class="small muted">"Exports are decrypted in this browser, then written straight to your downloads. Nothing leaves this device unencrypted."</p>
                <div class="export-grid">
                    <button class="export-card" type="button" data-export="md">
                        (ui::icon("download"))
                        <span class="export-card__title">"Markdown"</span>
                        <span class="export-card__hint">"Readable notes (.md)"</span>
                    </button>
                    <button class="export-card" type="button" data-export="html">
                        (ui::icon("download"))
                        <span class="export-card__title">"HTML"</span>
                        <span class="export-card__hint">"Formatted archive (.html)"</span>
                    </button>
                    <button class="export-card" type="button" data-export="json">
                        (ui::icon("download"))
                        <span class="export-card__title">"JSON"</span>
                        <span class="export-card__hint">"Full backup (.json)"</span>
                    </button>
                    <button class="export-card" type="button" data-export="pdf">
                        (ui::icon("download"))
                        <span class="export-card__title">"PDF"</span>
                        <span class="export-card__hint">"Print dialog (.pdf)"</span>
                    </button>
                </div>
                <p class="small muted" data-export-status="" hidden=""></p>
            </section>

            <section class="settings-panel" role="tabpanel" data-settings-panel="security" hidden="">
                <div class="panel__head">
                    <h2>"Encryption"</h2>
                    <span class=(vault_tag_class) data-vault-status="">(vault_label)</span>
                </div>
                <p class="small muted">"Entries are encrypted with AES-256-GCM in this browser. The vault passphrase is never sent to the server. If you lose it, the entries cannot be recovered."</p>
                <div class="panel__section">
                    <h3>"This session"</h3>
                    <p class="small muted">"The vault key lives in this tab's session storage. Closing the tab locks it again."</p>
                    <button class="btn" type="button" data-vault-lock="">"Lock journal now"</button>
                </div>
                <div class="panel__section">
                    <h3>"Change vault passphrase"</h3>
                    <p class="small muted">"Rewraps the same journal key. Your entries are not re-encrypted, and your login password stays unchanged."</p>
                    <form class="auth-form" data-vault-rewrap="" novalidate="">
                        <div class="field">
                            <label class="field__label" for="vault-new">"New vault passphrase"</label>
                            <input class="input" id="vault-new" type="password" autocomplete="new-password" minlength="8" maxlength="256" data-vault-new-passphrase="">
                        </div>
                        <div class="field">
                            <label class="field__label" for="vault-new-confirm">"Confirm new vault passphrase"</label>
                            <input class="input" id="vault-new-confirm" type="password" autocomplete="new-password" minlength="8" maxlength="256" data-vault-new-confirm="">
                        </div>
                        <p class="flash flash--error" data-vault-rewrap-error="" hidden=""></p>
                        <p class="flash flash--success" data-vault-rewrap-success="" hidden=""></p>
                        <button class="btn btn--primary" type="submit">"Change vault passphrase"</button>
                    </form>
                </div>
                <div class="panel__section">
                    <h3>"Login password"</h3>
                    <p class="small muted">"Your login password and vault passphrase are separate. Resetting your login password never decrypts your entries."</p>
                </div>
            </section>

            <section class="settings-panel" role="tabpanel" data-settings-panel="account" hidden="">
                <div class="panel__head">
                    <h2>"Account"</h2>
                    <span class="tag tag--success">"Verified"</span>
                </div>
                <dl class="account-list">
                    <dt>"Email"</dt>
                    <dd>(email.clone())</dd>
                    <dt>"Signed in as"</dt>
                    <dd>(name)</dd>
                    <dt>"Journal"</dt>
                    <dd>(count_label.clone())</dd>
                    <dt>"Days"</dt>
                    <dd>(format!("{} {}", stats.days, if stats.days == 1 { "day written" } else { "days written" }))</dd>
                </dl>
                <div class="panel__section">
                    <h3>"Change login password"</h3>
                    <form class="auth-form" method="post" action=(href!(crate::settings::change_password))>
                        <div class="field">
                            <label class="field__label" for="current-password">"Current password"</label>
                            <input class="input" id="current-password" type="password" name="current_password" autocomplete="current-password" maxlength="128" required="">
                        </div>
                        <div class="field">
                            <label class="field__label" for="new-password">"New password"</label>
                            <input class="input" id="new-password" type="password" name="new_password" autocomplete="new-password" minlength="8" maxlength="128" required="">
                        </div>
                        <div class="field">
                            <label class="field__label" for="confirm-password">"Confirm new password"</label>
                            <input class="input" id="confirm-password" type="password" name="confirm_password" autocomplete="new-password" minlength="8" maxlength="128" required="">
                        </div>
                        <button class="btn btn--primary" type="submit">"Update login password"</button>
                    </form>
                    <p class="small muted">"Changing your login password signs out every other session. It does not change your vault passphrase."</p>
                </div>
                <div class="panel__section danger-zone">
                    <h3>"Delete account"</h3>
                    <p class="small muted">"Permanently deletes your account, every encrypted entry, and every session. This cannot be undone."</p>
                    <form class="auth-form" method="post" action=(href!(crate::settings::delete_account)) data-delete-account="">
                        <div class="field">
                            <label class="field__label" for="delete-email">"Confirm your email"</label>
                            <input class="input" id="delete-email" type="email" name="email" autocomplete="off" required="">
                        </div>
                        <div class="field">
                            <label class="field__label" for="delete-password">"Login password"</label>
                            <input class="input" id="delete-password" type="password" name="password" autocomplete="current-password" required="">
                        </div>
                        <div class="field">
                            <label class="field__label" for="delete-confirm">"Type DELETE to confirm"</label>
                            <input class="input" id="delete-confirm" type="text" name="confirm" autocomplete="off" pattern="DELETE" required="">
                        </div>
                        <button class="btn btn--danger" type="submit">"Delete account and all data"</button>
                    </form>
                </div>
            </section>
        </div>
    }
    .boxed()
}

#[page("/settings", with(Metadata::new().title("Settings — Prefill Journal")))]
pub async fn settings(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let offset_minutes = ui::tz_offset(cx);
    let query = topcoat::router::query_params::<SettingsQuery>(cx)?;
    let saved = query.saved.is_some();
    let deleted = query.deleted.is_some();
    let error = match query.error.as_deref() {
        Some("current") => "Your current password is not correct.",
        Some("short") => "Choose a new password with at least 8 characters.",
        Some("match") => "The new passwords do not match.",
        Some("delete_email") => "The email address does not match this account.",
        Some("delete_password") => "That login password is not correct.",
        Some("delete_confirm") => "Type DELETE exactly to confirm.",
        Some("delete_rate") => "Too many attempts. Wait a few minutes and try again.",
        Some(_) => "Check the form and try again.",
        None => "",
    };

    let mut db = db(cx);
    let meta: Vec<(i64, bool)> = Entry::filter(Entry::fields().user_id().eq(user.id))
        .select((Entry::fields().created_at(), Entry::fields().encrypted()))
        .exec(&mut db)
        .await?;
    let stats = ui::stats_from_meta(&meta, offset_minutes);
    let panel = panel(cx, &user, stats);

    Ok(view! {
        <header class="page-bar">
            <div class="page-bar__inner page-bar__inner--wide">
                <div class="page-bar__title">
                    <span class="tag tag--outline">"Account"</span>
                    <h1>"Settings"</h1>
                </div>
                <div class="page-bar__actions">
                    <a class="btn btn--small" href=(href!(crate::journal::journal))>"Back to journal"</a>
                </div>
            </div>
        </header>
        <div class="content">
            <div class="content__inner content__inner--wide">
                if saved {
                    (ui::flash(cx, "Login password updated. Other sessions were signed out. Your vault passphrase is unchanged.", false))
                }
                if deleted {
                    (ui::flash(cx, "Your account, every encrypted entry and all stored media were deleted.", false))
                }
                if !error.is_empty() {
                    (ui::flash(cx, error, true))
                }
                (panel)
            </div>
        </div>
    }
    .boxed())
}

#[route(POST "/settings/password")]
pub async fn change_password(cx: &Cx, Form(form): Form<PasswordForm>) -> Result<SeeOther> {
    let Some(current) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };

    let mut db = db(cx);
    let mut user = match User::get_by_id(&mut db, current.id).await {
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
    end_user_sessions(cx, user.id).await?;
    begin_session(cx, user.id).await?;

    Ok(see_other("/settings?saved=1"))
}

#[route(POST "/settings/delete-account")]
pub async fn delete_account(cx: &Cx, Form(form): Form<DeleteAccountForm>) -> Result<SeeOther> {
    let Some(current) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };
    let key = rate_key(cx, "delete-account");
    if !context::<RateLimiter>(cx).allow(&key, 5, 60 * 60) {
        return Ok(see_other("/settings?error=delete_rate"));
    }

    let mut db = db(cx);
    let user = match User::get_by_id(&mut db, current.id).await {
        Ok(user) => user,
        Err(error) if error.is_record_not_found() => return Ok(see_other("/login")),
        Err(error) => return Err(error.into()),
    };
    if crate::auth::normalize_email(&form.email) != user.email {
        return Ok(see_other("/settings?error=delete_email"));
    }
    if !verify_password(&form.password, &user.password_hash) {
        return Ok(see_other("/settings?error=delete_password"));
    }
    if form.confirm != "DELETE" {
        return Ok(see_other("/settings?error=delete_confirm"));
    }

    crate::media::delete_for_user(cx, user.id).await?;

    let mut tx = db.transaction().await?;
    Entry::filter(Entry::fields().user_id().eq(user.id))
        .delete()
        .exec(&mut tx)
        .await?;
    Session::filter(Session::fields().user_id().eq(user.id))
        .delete()
        .exec(&mut tx)
        .await?;
    user.delete().exec(&mut tx).await?;
    tx.commit().await?;

    end_session(cx).await?;
    Ok(see_other("/login?deleted=1"))
}

#[route(GET "/api/vault")]
pub async fn api_vault(cx: &Cx) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return Err(unauthorized().into());
    };
    let response = Json(serde_json::json!({
        "configured": user.vault_configured(),
        "salt": user.vault_salt,
        "iterations": user.vault_iterations,
        "iv": user.vault_iv,
        "wrapped": user.vault_wrapped,
    }));
    let mut response = response.into_response(cx)?;
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        http::header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

#[route(POST "/api/vault/setup")]
pub async fn api_vault_setup(cx: &Cx, Json(body): Json<VaultSetup>) -> Result<Response> {
    let Some(current) = current_user(cx).await? else {
        return Err(unauthorized().into());
    };
    if current.vault_configured() {
        return Err(forbidden().into());
    }
    if !crate::auth::valid_vault_setup(
        Some(&body.salt),
        Some(body.iterations),
        Some(&body.iv),
        Some(&body.wrapped),
    ) {
        return Err(bad_request("invalid vault setup").into());
    }
    let mut db = db(cx);
    let mut user = User::get_by_id(&mut db, current.id).await?;
    toasty::update!(user {
        vault_salt: Some(body.salt),
        vault_iterations: body.iterations,
        vault_iv: Some(body.iv),
        vault_wrapped: Some(body.wrapped),
    })
    .exec(&mut db)
    .await?;
    Json(serde_json::json!({ "configured": true })).into_response(cx)
}

#[route(POST "/api/vault/rewrap")]
pub async fn api_vault_rewrap(cx: &Cx, Json(body): Json<VaultSetup>) -> Result<Response> {
    let Some(current) = current_user(cx).await? else {
        return Err(unauthorized().into());
    };
    if !current.vault_configured() {
        return Err(forbidden().into());
    }
    if !crate::auth::valid_vault_setup(
        Some(&body.salt),
        Some(body.iterations),
        Some(&body.iv),
        Some(&body.wrapped),
    ) {
        return Err(bad_request("invalid vault setup").into());
    }
    if !context::<RateLimiter>(cx).allow(&rate_key(cx, "vault-rewrap"), 10, 60 * 60) {
        return Err(bad_request("too many vault changes").into());
    }
    let mut db = db(cx);
    let mut user = User::get_by_id(&mut db, current.id).await?;
    toasty::update!(user {
        vault_salt: Some(body.salt),
        vault_iterations: body.iterations,
        vault_iv: Some(body.iv),
        vault_wrapped: Some(body.wrapped),
    })
    .exec(&mut db)
    .await?;
    Json(serde_json::json!({ "rewrapped": true })).into_response(cx)
}
