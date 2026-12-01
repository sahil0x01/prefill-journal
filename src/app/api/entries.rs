use serde::{Deserialize, Serialize};

use topcoat::{
    Result,
    context::Cx,
    router::{content::Json, route},
};

use crate::features::journal::{JournalEntry, JournalEntry as Model};

#[derive(Deserialize)]
struct CreateInput {
    title: String,
    ciphertext: String,
    iv: String,
    salt: String,
}

#[derive(Deserialize)]
struct DeleteInput {
    id: u64,
}

#[derive(Serialize)]
struct OkResponse {
    ok: bool,
}

#[derive(Serialize)]
struct EntryOutput {
    id: u64,
    title: String,
    ciphertext: String,
    iv: String,
    salt: String,
    created_at: String,
}

fn to_output(e: JournalEntry) -> EntryOutput {
    EntryOutput {
        id: e.id,
        title: e.title,
        ciphertext: e.ciphertext,
        iv: e.iv,
        salt: e.salt,
        created_at: e.created_at,
    }
}

#[route(GET)]
pub async fn list(cx: &Cx) -> Result<Json<Vec<EntryOutput>>> {
    let entries = Model::list_all(cx).await?;
    Ok(Json(entries.into_iter().map(to_output).collect()))
}

#[route(POST)]
pub async fn create(cx: &Cx, Json(input): Json<CreateInput>) -> Result<Json<EntryOutput>> {
    let entry = Model::create_entry(cx, &input.title, &input.ciphertext, &input.iv, &input.salt).await?;
    Ok(Json(to_output(entry)))
}

#[route(POST, "/api/entries/delete")]
pub async fn delete(cx: &Cx, Json(input): Json<DeleteInput>) -> Result<Json<OkResponse>> {
    Model::delete_entry(cx, input.id).await?;
    Ok(Json(OkResponse { ok: true }))
}
