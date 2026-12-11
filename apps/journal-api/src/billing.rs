//! Paid plans, through Polar (merchant of record). Polar's hosted checkout takes the payment and
//! its customer portal handles card, plan changes and cancelling, so no card detail reaches this
//! server. What the server does: start a checkout, open the portal, and listen to Polar's webhook
//! to move the user between rows of the `plans` table. Storage limits keep reading `users.plan_id`.
//!
//! Billing is off until `POLAR_ACCESS_TOKEN` and `POLAR_WEBHOOK_SECRET` are set; the endpoints then
//! answer `501 billing_unavailable` and the app says paid plans aren't open yet.
//!
//! Products are created in Polar (one per plan and interval) and named here:
//! `POLAR_PRODUCT_PLUS_MONTHLY`, `POLAR_PRODUCT_PLUS_YEARLY`, `POLAR_PRODUCT_PRO_MONTHLY`,
//! `POLAR_PRODUCT_PRO_YEARLY`. `POLAR_SERVER=sandbox` uses Polar's isolated test environment.

use std::collections::HashMap;

use axum::{body::Bytes, extract::State, http::{HeaderMap, StatusCode}, Json};
use base64::{engine::general_purpose::STANDARD, Engine};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use uuid::Uuid;

use crate::{
    auth,
    util::{ct_eq, ApiError, Done},
    AppState,
};

/// Refuse webhook deliveries whose timestamp is further than this from now, to blunt replays.
const TOLERANCE_SECS: i64 = 300;

pub struct Billing {
    token: String,
    webhook_secret: String,
    api: &'static str,
    /// (plan id, "month" | "year") -> Polar product id
    products: HashMap<(&'static str, &'static str), String>,
    http: reqwest::Client,
}

impl Billing {
    /// None when Polar isn't configured. Half a configuration is an error, so a typo fails at boot.
    pub fn from_env() -> anyhow::Result<Option<Self>> {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let (Some(token), Some(webhook_secret)) = (get("POLAR_ACCESS_TOKEN"), get("POLAR_WEBHOOK_SECRET")) else {
            anyhow::ensure!(
                get("POLAR_ACCESS_TOKEN").is_none() && get("POLAR_WEBHOOK_SECRET").is_none(),
                "POLAR_ACCESS_TOKEN and POLAR_WEBHOOK_SECRET must be set together"
            );
            tracing::info!("billing is off (no Polar token)");
            return Ok(None);
        };
        let api = match get("POLAR_SERVER").as_deref() {
            None | Some("production") => "https://api.polar.sh/v1",
            Some("sandbox") => "https://sandbox-api.polar.sh/v1",
            Some(other) => anyhow::bail!("POLAR_SERVER must be `production` or `sandbox`, got {other:?}"),
        };
        let mut products = HashMap::new();
        for (plan, interval, var) in [
            ("plus", "month", "POLAR_PRODUCT_PLUS_MONTHLY"),
            ("plus", "year", "POLAR_PRODUCT_PLUS_YEARLY"),
            ("pro", "month", "POLAR_PRODUCT_PRO_MONTHLY"),
            ("pro", "year", "POLAR_PRODUCT_PRO_YEARLY"),
        ] {
            let id = get(var).ok_or_else(|| anyhow::anyhow!("{var} is required when Polar is configured"))?;
            products.insert((plan, interval), id);
        }
        tracing::info!(api, "billing is on");
        Ok(Some(Self { token, webhook_secret, api, products, http: reqwest::Client::new() }))
    }

    fn plan_for_product(&self, product: &str) -> Option<(&'static str, &'static str)> {
        self.products.iter().find(|(_, id)| id.as_str() == product).map(|(k, _)| *k)
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value, ApiError> {
        let res = self
            .http
            .post(format!("{}{path}", self.api))
            .bearer_auth(&self.token)
            .json(body)
            .send()
            .await
            .map_err(|e| {
                tracing::error!(error = %e, path, "polar request failed");
                ApiError(StatusCode::BAD_GATEWAY, "billing_error")
            })?;
        let status = res.status();
        let out: Value = res.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            tracing::error!(path, %status, error = %out, "polar refused the request");
            return Err(ApiError(StatusCode::BAD_GATEWAY, "billing_error"));
        }
        Ok(out)
    }
}

impl Billing {
    async fn patch(&self, path: &str, body: &Value) -> Result<Value, ApiError> {
        let res = self
            .http
            .patch(format!("{}{path}", self.api))
            .bearer_auth(&self.token)
            .json(body)
            .send()
            .await
            .map_err(|e| {
                tracing::error!(error = %e, path, "polar request failed");
                ApiError(StatusCode::BAD_GATEWAY, "billing_error")
            })?;
        let status = res.status();
        let out: Value = res.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            tracing::error!(path, %status, error = %out, "polar refused the request");
            return Err(ApiError(StatusCode::BAD_GATEWAY, "billing_error"));
        }
        Ok(out)
    }
}

fn unavailable() -> ApiError {
    ApiError(StatusCode::NOT_IMPLEMENTED, "billing_unavailable")
}

#[derive(Serialize)]
pub struct PlanInfo {
    id: String,
    name: String,
    storage_limit_bytes: i64,
    price_monthly_cents: i32,
    price_yearly_cents: i32,
}

#[derive(Serialize)]
pub struct Current {
    plan_id: String,
    interval: Option<String>,
    status: Option<String>,
    /// RFC 3339.
    renews_at: Option<String>,
    /// The subscription ends at the end of the paid period.
    cancels: bool,
    /// There is a customer to open the portal for (invoices, card).
    can_manage: bool,
    /// A subscription is live, so plan changes go through the portal, not a new checkout.
    subscribed: bool,
    /// What the user stores right now, so the app can say how much to free before a downgrade.
    storage_used_bytes: i64,
}

#[derive(Serialize)]
pub struct BillingInfo {
    enabled: bool,
    plans: Vec<PlanInfo>,
    current: Current,
}

pub async fn info(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<BillingInfo>, ApiError> {
    let user = auth::session_user(&state, &headers).await?;
    let plans = sqlx::query_as::<_, (String, String, i64, i32, i32)>(
        "SELECT id, name, storage_limit_bytes, price_monthly_cents, price_yearly_cents FROM plans ORDER BY storage_limit_bytes",
    )
    .fetch_all(&state.db)
    .await
    .map_err(auth::db_error)?
    .into_iter()
    .map(|(id, name, storage_limit_bytes, price_monthly_cents, price_yearly_cents)| PlanInfo { id, name, storage_limit_bytes, price_monthly_cents, price_yearly_cents })
    .collect();
    let row = sqlx::query_as::<_, (Option<String>, Option<String>, Option<chrono::DateTime<chrono::Utc>>, bool, Option<String>, Option<String>)>(
        "SELECT plan_interval, billing_status, plan_renews_at, plan_cancels, billing_customer_id, billing_subscription_id FROM users WHERE id = $1",
    )
    .bind(user.id)
    .fetch_one(&state.db)
    .await
    .map_err(auth::db_error)?;
    Ok(Json(BillingInfo {
        enabled: state.billing.is_some(),
        plans,
        current: Current {
            plan_id: auth::plan_id_of(&user).to_owned(),
            interval: row.0,
            status: row.1,
            renews_at: row.2.map(|t| t.to_rfc3339()),
            cancels: row.3,
            can_manage: row.4.is_some() && state.billing.is_some(),
            subscribed: row.5.is_some() && state.billing.is_some(),
            storage_used_bytes: user.storage_used_bytes,
        },
    }))
}

#[derive(Deserialize)]
pub struct CheckoutRequest {
    plan: String,
    interval: String,
}

#[derive(Serialize)]
pub struct Url {
    url: String,
}

pub async fn checkout(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<CheckoutRequest>) -> Result<Json<Url>, ApiError> {
    let billing = state.billing.as_ref().ok_or_else(unavailable)?;
    let user = auth::session_user(&state, &headers).await?;
    if !state.limits.account.allow(&user.id.to_string()) {
        return Err(ApiError::RATE_LIMITED);
    }
    if user.email_verified_at.is_none() {
        return Err(ApiError(StatusCode::FORBIDDEN, "email_unverified"));
    }
    let bad = || ApiError(StatusCode::BAD_REQUEST, "invalid_request");
    let plan: &'static str = match req.plan.as_str() {
        "plus" => "plus",
        "pro" => "pro",
        _ => return Err(bad()),
    };
    let interval: &'static str = match req.interval.as_str() {
        "month" => "month",
        "year" => "year",
        _ => return Err(bad()),
    };
    let sub: Option<String> = sqlx::query_scalar("SELECT billing_subscription_id FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&state.db)
        .await
        .map_err(auth::db_error)?;
    // Changing plans is the portal's job; a second checkout would bill twice.
    if sub.is_some() {
        return Err(ApiError(StatusCode::CONFLICT, "already_subscribed"));
    }
    // The user's id is Polar's external customer id, and rides along as metadata that Polar copies
    // onto the subscription, so a webhook can always be matched back to the account.
    let session = billing
        .post(
            "/checkouts/",
            &json!({
                "products": [billing.products[&(plan, interval)]],
                "external_customer_id": user.id.to_string(),
                "customer_email": user.email,
                "metadata": { "app_user_id": user.id.to_string() },
                "success_url": format!("{}/?billing=success", state.app_url),
                "return_url": format!("{}/?billing=cancelled", state.app_url),
            }),
        )
        .await?;
    let url = session["url"].as_str().ok_or(ApiError(StatusCode::BAD_GATEWAY, "billing_error"))?;
    Ok(Json(Url { url: url.to_owned() }))
}

pub async fn portal(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Url>, ApiError> {
    let billing = state.billing.as_ref().ok_or_else(unavailable)?;
    let user = auth::session_user(&state, &headers).await?;
    let customer: Option<String> = sqlx::query_scalar("SELECT billing_customer_id FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&state.db)
        .await
        .map_err(auth::db_error)?;
    if customer.is_none() {
        return Err(ApiError(StatusCode::CONFLICT, "no_subscription"));
    }
    let session = billing
        .post("/customer-sessions/", &json!({ "external_customer_id": user.id.to_string(), "return_url": format!("{}/", state.app_url) }))
        .await?;
    let url = session["customer_portal_url"].as_str().ok_or(ApiError(StatusCode::BAD_GATEWAY, "billing_error"))?;
    Ok(Json(Url { url: url.to_owned() }))
}

/// The user's live subscription id, or 409 when there is none.
async fn live_subscription(state: &AppState, user: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar::<_, Option<String>>("SELECT billing_subscription_id FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(&state.db)
        .await
        .map_err(auth::db_error)?
        .ok_or(ApiError(StatusCode::CONFLICT, "no_subscription"))
}

/// What a plan holds, and what this user stores, in one read. A plan or a user that isn't there is
/// a server fault, not the caller's.
async fn fits(state: &AppState, user: Uuid, plan: &str) -> Result<bool, ApiError> {
    let (used, limit): (i64, i64) = sqlx::query_as(
        "SELECT u.storage_used_bytes, p.storage_limit_bytes FROM users u, plans p WHERE u.id = $1 AND p.id = $2",
    )
    .bind(user)
    .bind(plan)
    .fetch_one(&state.db)
    .await
    .map_err(auth::db_error)?;
    Ok(used <= limit)
}

#[derive(Deserialize)]
pub struct ChangeRequest {
    plan: String,
    interval: String,
}

/// Move a live subscription to another plan or interval. A smaller plan is only allowed when what
/// the user stores already fits in it, so a downgrade never leaves anyone over their limit; the
/// app asks them to export or delete first. The plan itself changes when Polar's webhook arrives.
pub async fn change(State(state): State<AppState>, headers: HeaderMap, Json(req): Json<ChangeRequest>) -> Result<Json<Done>, ApiError> {
    let billing = state.billing.as_ref().ok_or_else(unavailable)?;
    let user = auth::session_user(&state, &headers).await?;
    if !state.limits.account.allow(&user.id.to_string()) {
        return Err(ApiError::RATE_LIMITED);
    }
    let bad = || ApiError(StatusCode::BAD_REQUEST, "invalid_request");
    let plan: &'static str = match req.plan.as_str() {
        "plus" => "plus",
        "pro" => "pro",
        _ => return Err(bad()),
    };
    let interval: &'static str = match req.interval.as_str() {
        "month" => "month",
        "year" => "year",
        _ => return Err(bad()),
    };
    let sub = live_subscription(&state, user.id).await?;
    if !fits(&state, user.id, plan).await? {
        return Err(ApiError(StatusCode::CONFLICT, "over_plan_limit"));
    }
    // The change is charged or credited for the days left, and takes effect at once.
    billing
        .patch(&format!("/subscriptions/{sub}"), &json!({ "product_id": billing.products[&(plan, interval)], "proration_behavior": "prorate" }))
        .await?;
    tracing::info!(user = %user.id, plan, interval, "plan change requested");
    Ok(Json(Done { ok: true }))
}

/// End the subscription at the end of the paid period, but only when the free plan can hold what
/// the user stores. Otherwise the app asks them to export or delete first.
pub async fn cancel(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Done>, ApiError> {
    let billing = state.billing.as_ref().ok_or_else(unavailable)?;
    let user = auth::session_user(&state, &headers).await?;
    if !state.limits.account.allow(&user.id.to_string()) {
        return Err(ApiError::RATE_LIMITED);
    }
    let sub = live_subscription(&state, user.id).await?;
    if !fits(&state, user.id, "free").await? {
        return Err(ApiError(StatusCode::CONFLICT, "over_plan_limit"));
    }
    billing.patch(&format!("/subscriptions/{sub}"), &json!({ "cancel_at_period_end": true })).await?;
    tracing::info!(user = %user.id, "cancel at period end requested");
    Ok(Json(Done { ok: true }))
}

/// Take back a cancel that hasn't happened yet.
pub async fn resume(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Done>, ApiError> {
    let billing = state.billing.as_ref().ok_or_else(unavailable)?;
    let user = auth::session_user(&state, &headers).await?;
    let sub = live_subscription(&state, user.id).await?;
    billing.patch(&format!("/subscriptions/{sub}"), &json!({ "cancel_at_period_end": false })).await?;
    Ok(Json(Done { ok: true }))
}

/// Before an account is deleted: end its subscription so it isn't billed again.
pub async fn cancel_for_deletion(state: &AppState, user: Uuid) -> Result<(), ApiError> {
    let sub: Option<String> = sqlx::query_scalar("SELECT billing_subscription_id FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(&state.db)
        .await
        .map_err(auth::db_error)?;
    let Some(sub) = sub else { return Ok(()) };
    let Some(billing) = state.billing.as_ref() else { return Ok(()) };
    // DELETE revokes the subscription at once in Polar.
    let res = billing
        .http
        .delete(format!("{}/subscriptions/{sub}", billing.api))
        .bearer_auth(&billing.token)
        .send()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "revoking subscription failed");
            ApiError(StatusCode::BAD_GATEWAY, "billing_error")
        })?;
    // Already gone is fine; anything else stops the delete so nobody keeps paying for nothing.
    if !res.status().is_success() && res.status() != StatusCode::NOT_FOUND {
        tracing::error!(status = %res.status(), "polar would not revoke the subscription");
        return Err(ApiError(StatusCode::BAD_GATEWAY, "billing_error"));
    }
    Ok(())
}

/// Verify a Standard Webhooks delivery: `webhook-signature` holds one or more `v1,<base64>` values,
/// each the HMAC-SHA256 of `"{id}.{timestamp}.{body}"`. Polar's secret is a `whsec_…` string whose
/// key bytes are either that whole string (older endpoints) or the base64 after the prefix (newer
/// ones), so both keys are tried.
fn signature_ok(secret: &str, id: &str, timestamp: &str, signatures: &str, body: &[u8], now: i64) -> bool {
    let Ok(ts) = timestamp.parse::<i64>() else { return false };
    if id.is_empty() || (now - ts).abs() > TOLERANCE_SECS {
        return false;
    }
    let mut keys: Vec<Vec<u8>> = vec![secret.as_bytes().to_vec()];
    if let Some(Ok(decoded)) = secret.strip_prefix("whsec_").map(|b| STANDARD.decode(b)) {
        keys.push(decoded);
    }
    keys.iter().any(|key| {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("hmac takes any key length");
        mac.update(id.as_bytes());
        mac.update(b".");
        mac.update(timestamp.as_bytes());
        mac.update(b".");
        mac.update(body);
        let want = STANDARD.encode(mac.finalize().into_bytes());
        signatures.split(' ').filter_map(|s| s.strip_prefix("v1,")).any(|s| ct_eq(s.as_bytes(), want.as_bytes()))
    })
}

pub async fn webhook(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Result<Json<Done>, ApiError> {
    let billing = state.billing.as_ref().ok_or_else(unavailable)?;
    let h = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !signature_ok(&billing.webhook_secret, h("webhook-id"), h("webhook-timestamp"), h("webhook-signature"), &body, chrono::Utc::now().timestamp()) {
        return Err(ApiError(StatusCode::BAD_REQUEST, "invalid_signature"));
    }
    let event: Value = serde_json::from_slice(&body).map_err(|_| ApiError(StatusCode::BAD_REQUEST, "invalid_request"))?;
    // Event time, in milliseconds, so a late older event can't undo a newer one.
    let at = event["timestamp"]
        .as_str()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.timestamp_millis())
        .unwrap_or(0);
    let kind = event["type"].as_str().unwrap_or("");
    if matches!(
        kind,
        "subscription.created" | "subscription.active" | "subscription.updated" | "subscription.canceled" | "subscription.uncanceled" | "subscription.past_due" | "subscription.cycled" | "subscription.revoked"
    ) {
        apply_subscription(&state, billing, &event["data"], at, kind == "subscription.revoked").await?;
    }
    Ok(Json(Done { ok: true })) // everything else is acknowledged and ignored
}

async fn apply_subscription(state: &AppState, billing: &Billing, sub: &Value, at: i64, revoked: bool) -> Result<(), ApiError> {
    let customer = sub["customer"]["id"].as_str().or_else(|| sub["customer_id"].as_str()).unwrap_or("");
    // Who it belongs to: the id we put in the checkout's metadata, then the external customer id,
    // then a customer we have seen before.
    let from_text = |v: &Value| v.as_str().and_then(|s| s.parse::<Uuid>().ok());
    let mut user = from_text(&sub["metadata"]["app_user_id"]).or_else(|| from_text(&sub["customer"]["external_id"]));
    if user.is_none() && !customer.is_empty() {
        user = sqlx::query_scalar("SELECT id FROM users WHERE billing_customer_id = $1")
            .bind(customer)
            .fetch_optional(&state.db)
            .await
            .map_err(auth::db_error)?;
    }
    let Some(user) = user else {
        tracing::warn!(customer, "subscription event for an unknown user");
        return Ok(());
    };
    let status = sub["status"].as_str().unwrap_or("");
    let product = sub["product_id"].as_str().or_else(|| sub["product"]["id"].as_str()).unwrap_or("");
    let renews = sub["current_period_end"].as_str().and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok()).map(|t| t.with_timezone(&chrono::Utc));
    let cancels = sub["cancel_at_period_end"].as_bool().unwrap_or(false);

    // Paid while active, trialing or past due (a grace period while Polar retries the card).
    // Over once revoked, cancelled, unpaid or expired. A fresh, unpaid checkout changes nothing yet.
    let paid = !revoked && matches!(status, "active" | "trialing" | "past_due");
    let over = revoked || matches!(status, "canceled" | "unpaid" | "incomplete_expired");
    if !paid && !over {
        return Ok(());
    }
    let (plan, interval) = if paid {
        match billing.plan_for_product(product) {
            Some((p, i)) => (p, Some(i)),
            None => {
                tracing::error!(product, "subscription for a product we don't know; plan left alone");
                return Ok(());
            }
        }
    } else {
        ("free", None)
    };
    let res = sqlx::query(
        "UPDATE users SET plan_id = $2, plan_interval = $3, billing_status = $4, plan_renews_at = $5, plan_cancels = $6,
                          billing_customer_id = COALESCE($7, billing_customer_id),
                          billing_subscription_id = $8, billing_event_at = $9
         WHERE id = $1 AND billing_event_at <= $9",
    )
    .bind(user)
    .bind(plan)
    .bind(interval)
    .bind(status)
    .bind(if paid { renews } else { None })
    .bind(paid && cancels)
    .bind((!customer.is_empty()).then_some(customer))
    .bind(if paid { sub["id"].as_str() } else { None })
    .bind(at)
    .execute(&state.db)
    .await
    .map_err(auth::db_error)?;
    tracing::info!(%user, plan, status, applied = res.rows_affected() == 1, "subscription event");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(key: &[u8], id: &str, t: i64, body: &[u8]) -> String {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).unwrap();
        mac.update(format!("{id}.{t}.").as_bytes());
        mac.update(body);
        format!("v1,{}", STANDARD.encode(mac.finalize().into_bytes()))
    }

    #[test]
    fn webhook_signatures() {
        let body = br#"{"type":"x"}"#;
        let secret = format!("whsec_{}", STANDARD.encode(b"0123456789abcdef"));
        let t = "1000";
        // newer endpoints: the key is the base64 after the prefix
        let new = sign(b"0123456789abcdef", "msg_1", 1000, body);
        assert!(signature_ok(&secret, "msg_1", t, &new, body, 1100));
        // older endpoints: the key is the whole secret string
        let old = sign(secret.as_bytes(), "msg_1", 1000, body);
        assert!(signature_ok(&secret, "msg_1", t, &old, body, 1100));
        // wrong secret, tampered body, wrong id, stale timestamp, junk
        assert!(!signature_ok("whsec_other", "msg_1", t, &new, body, 1100));
        assert!(!signature_ok(&secret, "msg_1", t, &new, br#"{"type":"y"}"#, 1100));
        assert!(!signature_ok(&secret, "msg_2", t, &new, body, 1100));
        assert!(!signature_ok(&secret, "msg_1", t, &new, body, 1000 + TOLERANCE_SECS + 1));
        assert!(!signature_ok(&secret, "msg_1", t, "", body, 1100));
        assert!(!signature_ok(&secret, "msg_1", "soon", &new, body, 1100));
        // several signatures while rotating: any match counts
        assert!(signature_ok(&secret, "msg_1", t, &format!("v1,AAAA {new}"), body, 1100));
    }
}
