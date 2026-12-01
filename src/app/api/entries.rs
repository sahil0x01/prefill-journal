use serde::{Deserialize, Serialize};

use topcoat::{
    Result,
    context::Cx,
    router::{content::Json, route},
};
use uuid::Uuid;

use crate::features::journal::{JournalEntry, JournalEntry as Model};
use crate::features::user;

#[derive(Deserialize)]
struct CreateInput {
    title: String,
    ciphertext: String,
    iv: String,
    salt: String,
}

#[derive(Deserialize)]
struct DeleteInput {
    id: String,
}

#[derive(Serialize)]
struct OkResponse {
    ok: bool,
}

#[derive(Serialize)]
struct EntryOutput {
    id: String,
    title: String,
    ciphertext: String,
    iv: String,
    salt: String,
    created_at: String,
}

fn to_output(e: JournalEntry) -> EntryOutput {
    EntryOutput {
        id: e.id.to_string(),
        title: e.title,
        ciphertext: e.ciphertext,
        iv: e.iv,
        salt: e.salt,
        created_at: e.created_at,
    }
}

#[route(GET "/api/entries")]
pub async fn list(cx: &Cx) -> Result<Json<Vec<EntryOutput>>> {
    let user = user::current_user(cx)
        .await?
        .ok_or_else(|| topcoat::router::error::unauthorized().into())?;
    let entries = Model::list_for_user(cx, user.id).await?;
    Ok(Json(entries.into_iter().map(to_output).collect()))
}

#[route(POST "/api/entries")]
pub async fn create(cx: &Cx, Json(input): Json<CreateInput>) -> Result<Json<EntryOutput>> {
    let user = user::current_user(cx)
        .await?
        .ok_or_else(|| topcoat::router::error::unauthorized().into())?;
    let entry = Model::create_entry(
        cx,
        user.id,
        &input.title,
        &input.ciphertext,
        &input.iv,
        &input.salt,
    )
    .await?;
    Ok(Json(to_output(entry)))
}

#[route(POST "/api/entries/delete")]
pub async fn delete(cx: &Cx, Json(input): Json<DeleteInput>) -> Result<Json<OkResponse>> {
    let user = user::current_user(cx)
        .await?
        .ok_or_else(|| topcoat::router::error::unauthorized().into())?;
    let id = Uuid::parse_str(&input.id).map_err(|e| e.into())?;
    Model::delete_entry(cx, user.id, id).await?;
    Ok(Json(OkResponse { ok: true }))
}