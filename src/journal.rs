use serde::{Deserialize, Serialize};
use topcoat::metadata::Metadata;
use topcoat::view::Unescaped;
use topcoat::{
    Result,
    context::Cx,
    router::{
        content::Form,
        error::{SeeOther, see_other},
        href, page,
        response::{IntoResponse, Response},
        route,
    },
    view::{BoxView, View, ViewExt, view},
};

use crate::{Entry, User, current_user, db, now, ui};

const MAX_TITLE_CHARS: usize = 200;
const MAX_CONTENT_CHARS: usize = 100_000;

#[derive(Deserialize)]
struct NewEntryForm {
    title: String,
    content: String,
}

#[derive(Deserialize)]
struct EditEntryForm {
    id: u64,
    title: String,
    content: String,
}

#[derive(Deserialize)]
struct DeleteEntryForm {
    id: u64,
}

#[topcoat::router::query_params(error = bad_request)]
struct ListQuery {
    q: Option<String>,
    deleted: Option<i64>,
}

#[topcoat::router::query_params(error = bad_request)]
struct ViewQuery {
    id: Option<u64>,
    created: Option<i64>,
    updated: Option<i64>,
}

#[topcoat::router::query_params(error = bad_request)]
struct IdQuery {
    id: Option<u64>,
}

fn required_id(id: Option<u64>) -> Result<u64> {
    id.ok_or_else(|| topcoat::router::error::bad_request("missing entry id").into())
}

fn validate_entry(title: &str, content: &str) -> Option<&'static str> {
    if title.trim().is_empty() {
        Some("Give this entry a title.")
    } else if title.chars().count() > MAX_TITLE_CHARS {
        Some("Titles are limited to 200 characters.")
    } else if content.chars().count() > MAX_CONTENT_CHARS {
        Some("Entries are limited to 100,000 characters.")
    } else {
        None
    }
}

fn matches_query(entry: &Entry, needle: &str) -> bool {
    entry.title.to_lowercase().contains(needle)
        || ui::plain_text(&entry.content)
            .to_lowercase()
            .contains(needle)
}

async fn owned_entry(cx: &Cx, user: &User, id: u64) -> Result<Option<Entry>> {
    let mut db = db(cx);
    let entry = match Entry::get_by_id(&mut db, id).await {
        Ok(entry) => entry,
        Err(error) if error.is_record_not_found() => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok((entry.user_id == user.id).then_some(entry))
}

fn missing_entry_view<'a>(cx: &'a Cx) -> BoxView<'a> {
    view! {
        <section class="status-card">
            <div class="status-card__mark status-card__mark--error" aria-hidden="true">"!"</div>
            <span class="eyebrow">"Not found"</span>
            <h1>"That entry is not here"</h1>
            <p>"It may have been deleted, or it belongs to another journal."</p>
            <a class="btn btn--primary" href="/journal">"Back to your journal"</a>
        </section>
    }
    .boxed()
}

fn entry_editor<'a>(
    cx: &'a Cx,
    entry_id: Option<u64>,
    title: &str,
    content: &str,
    error: &str,
) -> BoxView<'a> {
    let is_edit = entry_id.is_some();
    let title = title.to_owned();
    let content = content.to_owned();
    let error = error.to_owned();
    let action = if is_edit { "/journal/edit" } else { "/journal" };
    let heading = if is_edit { "Edit entry" } else { "New entry" };
    let back_href = entry_id
        .map(|id| format!("/journal/view?id={id}"))
        .unwrap_or_else(|| "/journal".to_owned());
    let id_string = entry_id.map(|id| id.to_string()).unwrap_or_default();
    let words = ui::word_count(&content);
    let words_label = format!("{words} words");
    let editor_html = Unescaped::new_unchecked(content.clone());

    view! {
        <section class="editor-page">
            <a class="back-link" href=(back_href.clone())>"← Back"</a>
            <div class="page-head">
                <div class="page-head__copy">
                    <span class="eyebrow">(if is_edit { "Update entry" } else { "New entry" })</span>
                    <h1>(heading)</h1>
                    <p>(if is_edit { "Change what needs changing. Your words, your page." } else { "Start with a title. The rest can follow." })</p>
                </div>
            </div>
            if !error.is_empty() {
                (ui::flash(cx, &error, true))
            }
            <form method="post" action=(action) id="entry-form" class="editor-form">
                <input type="hidden" name="id" value=(id_string)>
                <div class="field">
                    <label for="entry-title">"Title"</label>
                    <input class="input input--title" id="entry-title" type="text" name="title" value=(title) maxlength=(MAX_TITLE_CHARS.to_string()) required="" autocomplete="off">
                </div>
                <div class="field">
                    <label for="editor">"Entry"</label>
                    <div class="editor-shell">
                        <div class="editor-toolbar" role="toolbar" aria-label="Text formatting">
                            <button class="tool" type="button" data-editor-command="setParagraph" title="Paragraph" aria-label="Paragraph">"P"</button>
                            <button class="tool" type="button" data-editor-command="toggleBold" title="Bold (Ctrl+B)" aria-label="Bold" aria-pressed="false"><strong>"B"</strong></button>
                            <button class="tool" type="button" data-editor-command="toggleItalic" title="Italic (Ctrl+I)" aria-label="Italic" aria-pressed="false"><em>"I"</em></button>
                            <button class="tool" type="button" data-editor-command="toggleStrike" title="Strikethrough" aria-label="Strikethrough" aria-pressed="false">"S"</button>
                            <button class="tool" type="button" data-editor-command="toggleCode" title="Inline code" aria-label="Inline code" aria-pressed="false">"<>"</button>
                            <span class="toolbar-divider" aria-hidden="true"></span>
                            <button class="tool" type="button" data-editor-command="toggleHeading" data-level="2" title="Heading 2" aria-label="Heading 2" aria-pressed="false">"H2"</button>
                            <button class="tool" type="button" data-editor-command="toggleHeading" data-level="3" title="Heading 3" aria-label="Heading 3" aria-pressed="false">"H3"</button>
                            <span class="toolbar-divider" aria-hidden="true"></span>
                            <button class="tool" type="button" data-editor-command="toggleBulletList" title="Bullet list" aria-label="Bullet list" aria-pressed="false">"•"</button>
                            <button class="tool" type="button" data-editor-command="toggleOrderedList" title="Numbered list" aria-label="Numbered list" aria-pressed="false">"1."</button>
                            <button class="tool" type="button" data-editor-command="toggleBlockquote" title="Blockquote" aria-label="Blockquote" aria-pressed="false">"&gt;"</button>
                            <button class="tool" type="button" data-editor-command="setHorizontalRule" title="Divider" aria-label="Divider">"--"</button>
                            <span class="toolbar-divider" aria-hidden="true"></span>
                            <button class="tool" type="button" data-editor-command="undo" title="Undo" aria-label="Undo">"U"</button>
                            <button class="tool" type="button" data-editor-command="redo" title="Redo" aria-label="Redo">"R"</button>
                        </div>
                        <div id="editor" class="editor-content" data-content=(content.clone()) data-placeholder="Start writing…">(editor_html)</div>
                    </div>
                </div>
                <input type="hidden" name="content" id="content-input" value=(content)>
                <div class="editor-footer">
                    <span class="editor-footer__words" id="editor-words">(words_label)</span>
                    <span>"Tip: Ctrl+B for bold, Ctrl+I for italic."</span>
                </div>
                <noscript>
                    (ui::flash(cx, "The rich-text editor needs JavaScript. Your existing text is preserved, but it cannot be changed without it.", true))
                </noscript>
                <div class="form-actions">
                    <button class="btn btn--primary" type="submit">"Save entry"</button>
                    <a class="btn" href=(back_href)>"Cancel"</a>
                </div>
            </form>
            <script src="/assets/tiptap.js" defer=""></script>
            <script src="/assets/editor.js" defer=""></script>
        </section>
    }
    .boxed()
}

#[page("/journal", with(Metadata::new().title("Journal — Prefill Journal")))]
pub async fn journal(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };

    let query = topcoat::router::query_params::<ListQuery>(cx)?;
    let query_text = query
        .q
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_owned();
    let deleted = query.deleted.is_some();

    let mut db = db(cx);
    let mut entries = Entry::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .filter(|entry| entry.user_id == user.id)
        .collect::<Vec<_>>();
    ui::newest_first(&mut entries);

    let needle = query_text.to_lowercase();
    if !needle.is_empty() {
        entries.retain(|entry| matches_query(entry, &needle));
    }

    let stats = ui::stats(&entries);
    let count_label = format!(
        "{} {} · {} words",
        stats.entries,
        if stats.entries == 1 { "entry" } else { "entries" },
        stats.words
    );

    Ok(view! {
        <section class="page-head">
            <div class="page-head__copy">
                <span class="eyebrow">"All entries"</span>
                <h1>"Journal"</h1>
                <p>(count_label)</p>
            </div>
            <a class="btn btn--primary" href=(href!(crate::journal::new_entry))>"New entry"</a>
        </section>
        if deleted {
            (ui::flash(cx, "Entry deleted. That page is gone for good.", false))
        }
        <div class="journal-toolbar">
            <form class="search-form" method="get" action=(href!(crate::journal::journal)) role="search">
                <label class="sr-only" for="journal-search">"Search entries"</label>
                <input class="input" id="journal-search" type="search" name="q" value=(query_text.clone()) placeholder="Search titles and entries…" autocomplete="off">
                <button class="btn" type="submit">"Search"</button>
                if !query_text.is_empty() {
                    <a class="btn btn--ghost" href=(href!(crate::journal::journal))>"Clear"</a>
                }
            </form>
        </div>
        if entries.is_empty() {
            <div class="empty-state">
                <div class="empty-state__mark" aria-hidden="true"></div>
                if query_text.is_empty() {
                    <h2>"No entries yet"</h2>
                    <p>"Your first page is one sentence away."</p>
                    <a class="btn btn--primary" href=(href!(crate::journal::new_entry))>"Write your first entry"</a>
                } else {
                    <h2>"Nothing found"</h2>
                    <p>(format!("No entries match “{query_text}”."))</p>
                    <a class="btn" href=(href!(crate::journal::journal))>"Clear search"</a>
                }
            </div>
        } else {
            <div class="entry-grid">
                for entry in &entries {
                    (ui::entry_card(cx, entry))
                }
            </div>
        }
    }
    .boxed())
}

#[page("/journal/new", with(Metadata::new().title("New entry — Prefill Journal")))]
pub async fn new_entry(cx: &Cx) -> Result<impl View> {
    if current_user(cx).await?.is_none() {
        return Ok(ui::login_required(cx).boxed());
    }
    Ok(entry_editor(cx, None, "", "", "").boxed())
}

#[route(POST "/journal")]
pub async fn create(cx: &Cx, Form(form): Form<NewEntryForm>) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login").into_response(cx)?);
    };

    if let Some(error) = validate_entry(&form.title, &form.content) {
        let content = ui::sanitize_html(&form.content);
        let view = entry_editor(cx, None, &form.title, &content, error);
        return Ok(view.first().await?.into_response(cx)?);
    }

    let title = form.title.trim().to_owned();
    let content = ui::sanitize_html(&form.content);
    let mut db = db(cx);
    let entry = toasty::create!(Entry {
        user_id: user.id,
        title,
        content,
        created_at: now(),
    })
    .exec(&mut db)
    .await?;

    Ok(see_other(format!("/journal/view?id={}&created=1", entry.id)).into_response(cx)?)
}

#[page("/journal/edit", with(Metadata::new().title("Edit entry — Prefill Journal")))]
pub async fn edit_entry(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let id = required_id(
        topcoat::router::query_params::<IdQuery>(cx)?
            .id,
    )?;
    let Some(entry) = owned_entry(cx, &user, id).await? else {
        return Ok(missing_entry_view(cx).boxed());
    };
    let content = ui::sanitize_html(&entry.content);

    Ok(entry_editor(cx, Some(entry.id), &entry.title, &content, "").boxed())
}

#[route(POST "/journal/edit")]
pub async fn update(cx: &Cx, Form(form): Form<EditEntryForm>) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login").into_response(cx)?);
    };

    let Some(entry) = owned_entry(cx, &user, form.id).await? else {
        return Ok(see_other("/journal").into_response(cx)?);
    };

    if let Some(error) = validate_entry(&form.title, &form.content) {
        let content = ui::sanitize_html(&form.content);
        let view = entry_editor(cx, Some(entry.id), &form.title, &content, error);
        return Ok(view.first().await?.into_response(cx)?);
    }

    let mut entry = entry;
    let title = form.title.trim().to_owned();
    let content = ui::sanitize_html(&form.content);
    let mut db = db(cx);
    toasty::update!(entry { title, content })
        .exec(&mut db)
        .await?;

    Ok(see_other(format!("/journal/view?id={}&updated=1", form.id)).into_response(cx)?)
}

#[page("/journal/view", with(Metadata::new().title("Entry — Prefill Journal")))]
pub async fn view_entry(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let query = topcoat::router::query_params::<ViewQuery>(cx)?;
    let id = required_id(query.id)?;
    let Some(entry) = owned_entry(cx, &user, id).await? else {
        return Ok(missing_entry_view(cx).boxed());
    };

    let content = ui::sanitize_html(&entry.content);
    let words = ui::word_count(&content);
    let created = query.created.is_some();
    let updated = query.updated.is_some();
    let meta = format!(
        "{} · {} {}",
        ui::entry_date(entry.created_at),
        words,
        if words == 1 { "word" } else { "words" }
    );
    let view_href = format!("/journal/view?id={}", entry.id);
    let delete_href = format!("/journal/delete?id={}", entry.id);
    let editor_content = Unescaped::new_unchecked(content.clone());

    Ok(view! {
        <article class="entry-detail">
            <a class="back-link" href=(href!(crate::journal::journal))>"← Back to journal"</a>
            if created {
                (ui::flash(cx, "Entry created. It is yours to keep.", false))
            }
            if updated {
                (ui::flash(cx, "Changes saved.", false))
            }
            <div class="entry-detail__meta">
                <time datetime=(ui::iso_date(entry.created_at)) title=(ui::full_date(entry.created_at))>(meta)</time>
            </div>
            <h1>(entry.title.clone())</h1>
            if ui::plain_text(&content).is_empty() {
                <p class="muted">"No text in this entry yet."</p>
            } else {
                <div class="prose">(editor_content)</div>
            }
            <div class="entry-actions">
                <a class="btn btn--primary" href=(format!("/journal/edit?id={}", entry.id))>"Edit entry"</a>
                <a class="btn" href=(view_href)>"Back to journal"</a>
                <a class="btn btn--danger" href=(delete_href)>"Delete"</a>
            </div>
        </article>
    }
    .boxed())
}

#[page("/journal/delete", with(Metadata::new().title("Delete entry — Prefill Journal")))]
pub async fn delete_entry_page(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let id = required_id(
        topcoat::router::query_params::<IdQuery>(cx)?
            .id,
    )?;
    let Some(entry) = owned_entry(cx, &user, id).await? else {
        return Ok(missing_entry_view(cx).boxed());
    };

    let view_href = format!("/journal/view?id={}", entry.id);
    let preview = ui::snippet(&entry.content, 180);
    let id_string = entry.id.to_string();

    Ok(view! {
        <a class="back-link" href=(view_href.clone())>"← Back to entry"</a>
        <section class="panel danger-panel">
            <span class="eyebrow">"Delete entry"</span>
            <h1>(entry.title.clone())</h1>
            <p>"Deleting this entry removes it permanently. This cannot be undone."</p>
            if !preview.is_empty() {
                <p class="entry-card__snippet">(preview)</p>
            }
            <form method="post" action=(href!(crate::journal::delete_entry))>
                <input type="hidden" name="id" value=(id_string)>
                <div class="entry-actions">
                    <button class="btn btn--danger" type="submit">"Delete forever"</button>
                    <a class="btn" href=(view_href)>"Keep entry"</a>
                </div>
            </form>
        </section>
    }
    .boxed())
}

#[route(POST "/journal/delete")]
pub async fn delete_entry(cx: &Cx, Form(form): Form<DeleteEntryForm>) -> Result<SeeOther> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };
    let Some(entry) = owned_entry(cx, &user, form.id).await? else {
        return Ok(see_other("/journal"));
    };

    let mut db = db(cx);
    entry.delete().exec(&mut db).await?;
    Ok(see_other("/journal?deleted=1"))
}

#[derive(Serialize)]
struct ExportEntry {
    id: u64,
    title: String,
    content: String,
    created_at: i64,
    created_at_iso: String,
    word_count: usize,
}

#[derive(Serialize)]
struct ExportDocument {
    application: &'static str,
    version: &'static str,
    exported_at: String,
    email: String,
    entries: Vec<ExportEntry>,
}

#[route(GET "/journal/export")]
pub async fn export(cx: &Cx) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login").into_response(cx)?);
    };

    let mut db = db(cx);
    let mut entries = Entry::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .filter(|entry| entry.user_id == user.id)
        .collect::<Vec<_>>();
    ui::newest_first(&mut entries);

    let document = ExportDocument {
        application: "prefill-journal",
        version: env!("CARGO_PKG_VERSION"),
        exported_at: ui::iso_date(now()),
        email: user.email,
        entries: entries
            .into_iter()
            .map(|entry| {
                let content = ui::sanitize_html(&entry.content);
                ExportEntry {
                    id: entry.id,
                    title: entry.title,
                    word_count: ui::word_count(&content),
                    content,
                    created_at: entry.created_at,
                    created_at_iso: ui::iso_date(entry.created_at),
                }
            })
            .collect(),
    };
    let json = serde_json::to_vec_pretty(&document)?;

    let mut response = Response::new(topcoat::router::Body::from(json));
    let headers = response.headers_mut();
    headers.insert(
        http::header::CONTENT_TYPE,
        http::header::HeaderValue::from_static("application/json; charset=utf-8"),
    );
    headers.insert(
        http::header::CONTENT_DISPOSITION,
        http::header::HeaderValue::from_static(
            "attachment; filename=\"prefill-journal-export.json\"",
        ),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::{MAX_CONTENT_CHARS, MAX_TITLE_CHARS, matches_query, validate_entry};
    use crate::Entry;

    fn entry(title: &str, content: &str) -> Entry {
        Entry {
            id: 1,
            user_id: 1,
            title: title.to_owned(),
            content: content.to_owned(),
            created_at: 0,
        }
    }

    #[test]
    fn titles_are_required() {
        assert!(validate_entry("   ", "<p>text</p>").is_some());
        assert!(validate_entry("A day", "<p>text</p>").is_none());
    }

    #[test]
    fn lengths_are_bounded() {
        assert!(validate_entry(&"x".repeat(MAX_TITLE_CHARS + 1), "").is_some());
        assert!(validate_entry("ok", &"x".repeat(MAX_CONTENT_CHARS + 1)).is_some());
        assert!(validate_entry(&"x".repeat(MAX_TITLE_CHARS), "").is_none());
    }

    #[test]
    fn search_checks_titles_and_visible_text_not_markup() {
        let entry = entry("Morning walk", "<p>I saw a <strong>fox</strong>.</p>");
        assert!(matches_query(&entry, "morning"));
        assert!(matches_query(&entry, "fox"));
        assert!(!matches_query(&entry, "strong"));
        assert!(!matches_query(&entry, "evening"));
    }
}
