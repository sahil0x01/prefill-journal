use serde::{Deserialize, Serialize};
use topcoat::metadata::Metadata;
use topcoat::view::Unescaped;
use topcoat::{
    Result,
    context::Cx,
    router::{
        content::{Form, Json},
        error::{SeeOther, bad_request, forbidden, see_other, unauthorized},
        href, page,
        response::{IntoResponse, Response},
        route,
    },
    view::{BoxView, View, ViewExt, view},
};

use crate::{Entry, User, current_user, db, now, ui};

const MAX_TITLE_CHARS: usize = 200;
const MAX_TITLE_CIPHER_BYTES: usize = 4_096;
const MAX_CONTENT_CIPHER_BYTES: usize = 700_000;
const PAGE_SIZE: usize = 20;

#[derive(Deserialize)]
struct NewEntryForm {
    title: String,
    content: String,
    encrypted: Option<String>,
    media_ids: Option<String>,
}

#[derive(Deserialize)]
struct EditEntryForm {
    id: u64,
    title: String,
    content: String,
    encrypted: Option<String>,
    media_ids: Option<String>,
}

#[derive(Deserialize)]
struct DeleteEntryForm {
    id: u64,
}

#[topcoat::router::query_params(error = bad_request)]
struct ListQuery {
    q: Option<String>,
    month: Option<String>,
    period: Option<String>,
    page: Option<usize>,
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
    error: Option<String>,
}

#[topcoat::router::query_params(error = bad_request)]
struct NewEntryQuery {
    error: Option<String>,
}

#[topcoat::router::query_params(error = bad_request)]
struct ApiQuery {
    all: Option<i64>,
    month: Option<String>,
    period: Option<String>,
}

#[derive(Serialize)]
struct ApiEntry {
    id: u64,
    title: String,
    content: String,
    created_at: i64,
    encrypted: bool,
}

#[derive(Serialize)]
struct ApiEntriesResponse {
    entries: Vec<ApiEntry>,
}

#[derive(Deserialize, Serialize)]
struct LegacyEntry {
    id: u64,
    title: String,
    content: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Period {
    Last7,
    Week,
    All,
}

impl Period {
    fn parse(value: Option<&str>) -> Self {
        match value {
            Some("week") => Self::Week,
            Some("all") => Self::All,
            _ => Self::Last7,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Last7 => "7d",
            Self::Week => "week",
            Self::All => "all",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Last7 => "Last 7 days",
            Self::Week => "This week",
            Self::All => "All entries",
        }
    }

    fn range(self, offset_minutes: i32) -> Option<(i64, i64)> {
        match self {
            Self::Last7 => Some((ui::last_days_start(7, offset_minutes), i64::MAX)),
            Self::Week => Some((ui::current_week_start(offset_minutes), i64::MAX)),
            Self::All => None,
        }
    }
}

fn required_id(id: Option<u64>) -> Result<u64> {
    id.ok_or_else(|| bad_request("missing entry id").into())
}

pub(crate) fn valid_ciphertext(value: &str, max_bytes: usize) -> bool {
    if value.len() > max_bytes {
        return false;
    }
    let Some(rest) = value.strip_prefix("v1.") else {
        return false;
    };
    let mut parts = rest.split('.');
    let Some(iv) = parts.next() else {
        return false;
    };
    let Some(ciphertext) = parts.next() else {
        return false;
    };
    parts.next().is_none()
        && (12..=64).contains(&iv.len())
        && iv.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '/' | '=')
        })
        && (20..=max_bytes).contains(&ciphertext.len())
        && ciphertext.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '/' | '=')
        })
}

fn validate_encrypted_entry(title: &str, content: &str) -> Option<&'static str> {
    if !valid_ciphertext(title, MAX_TITLE_CIPHER_BYTES) {
        Some("The encrypted title is missing or malformed. Unlock your journal and try again.")
    } else if !valid_ciphertext(content, MAX_CONTENT_CIPHER_BYTES) {
        Some("The encrypted entry is missing or malformed. Unlock your journal and try again.")
    } else {
        None
    }
}

fn editor_error(value: Option<&str>) -> &'static str {
    match value {
        Some("encryption") => {
            "Encryption is locked. Unlock your journal before saving, or the entry stays on this page."
        }
        Some("malformed") => {
            "That entry could not be verified as ciphertext. Unlock your journal and try again."
        }
        Some(_) => "The entry could not be saved. Try again.",
        None => "",
    }
}

fn range_for(month: Option<&str>, period: Period, offset_minutes: i32) -> Option<(i64, i64)> {
    if let Some(month) = month {
        return ui::month_bounds(month, offset_minutes);
    }
    period.range(offset_minutes)
}

fn matches_range(created_at: i64, range: Option<(i64, i64)>) -> bool {
    match range {
        Some((start, end)) => created_at >= start && created_at < end,
        None => true,
    }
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

async fn entry_meta(cx: &Cx, user_id: u64) -> Result<Vec<(i64, bool)>> {
    let mut db = db(cx);
    Ok(Entry::filter(Entry::fields().user_id().eq(user_id))
        .select((Entry::fields().created_at(), Entry::fields().encrypted()))
        .exec(&mut db)
        .await?)
}

fn missing_entry_view<'a>(cx: &'a Cx) -> BoxView<'a> {
    view! {
        <section class="status-card">
            <div class="status-card__mark status-card__mark--error" aria-hidden="true">(ui::icon("alert"))</div>
            <span class="eyebrow">"Not found"</span>
            <h1>"That entry is not here"</h1>
            <p>"It may have been deleted, or it belongs to another journal."</p>
            <a class="btn btn--primary" href="/journal">"Back to your journal"</a>
        </section>
    }
    .boxed()
}

struct EditorDraft<'a> {
    entry_id: Option<u64>,
    created_at: Option<i64>,
    title: &'a str,
    content: &'a str,
    encrypted: bool,
    error: &'a str,
    offset_minutes: i32,
}

fn entry_editor<'a>(cx: &'a Cx, draft: EditorDraft<'_>) -> BoxView<'a> {
    let EditorDraft {
        entry_id,
        created_at,
        title,
        content,
        encrypted,
        error,
        offset_minutes,
    } = draft;
    let is_edit = entry_id.is_some();
    let title = title.to_owned();
    let content = content.to_owned();
    let error = error.to_owned();
    let action = if is_edit { "/journal/edit" } else { "/journal" };
    let tag = if is_edit { "Editing" } else { "New entry" };
    let date_line = created_at
        .map(|created_at| ui::entry_day_line(created_at, offset_minutes))
        .unwrap_or_else(|| ui::today_line(offset_minutes));
    let back_href = entry_id
        .map(|id| format!("/journal/view?id={id}"))
        .unwrap_or_else(|| "/journal".to_owned());
    let id_string = entry_id.map(|id| id.to_string()).unwrap_or_default();
    let words = (!encrypted).then(|| ui::word_count(&content));
    let plain_title = if encrypted {
        String::new()
    } else {
        title.clone()
    };
    let cipher_title = if encrypted {
        title.clone()
    } else {
        String::new()
    };
    let plain_content = if encrypted {
        String::new()
    } else {
        content.clone()
    };
    let cipher_content = if encrypted {
        content.clone()
    } else {
        String::new()
    };
    let editor_html = Unescaped::new_unchecked(plain_content.clone());
    let media_enabled = crate::media::enabled(cx);
    let media_disabled = !media_enabled;
    let media_max_mb = crate::media::max_mb(cx);

    view! {
        <header class="page-bar">
            <div class="page-bar__inner">
                <div class="page-bar__title">
                    <span class="tag tag--primary">(tag)</span>
                    <h1>(date_line)</h1>
                </div>
                <div class="page-bar__actions">
                    <a class="btn btn--ghost btn--small" href=(back_href.clone())>"Cancel"</a>
                    <button class="btn btn--primary" type="submit" form="entry-form" data-entry-save="">"Save entry"</button>
                </div>
            </div>
        </header>
        <div class="content">
            <div class="content__inner">
                if !error.is_empty() {
                    (ui::flash(cx, &error, true))
                }
                <form method="post" action=(action) id="entry-form" class="editor-form" data-entry-editor="">
                    <input type="hidden" name="id" value=(id_string)>
                    <input type="hidden" name="encrypted" value="1">
                    <section class="editor-card">
                        <div class="editor-card__head">
                            <span class="eyebrow">(if is_edit { "Editing entry" } else { "New entry" })</span>
                            <span class="mono muted" id="editor-words" data-word-count="">
                                if let Some(words) = words {
                                    (format!("{words} words"))
                                } else {
                                    "—"
                                }
                            </span>
                        </div>
                        <div class="field field--title">
                            <label class="sr-only" for="entry-title">"Title"</label>
                            <input class="input input--title" id="entry-title" type="text" name="title" value=(plain_title) data-cipher-value=(cipher_title) maxlength=(MAX_TITLE_CHARS.to_string()) placeholder="Give this page a title…" required="" autocomplete="off">
                        </div>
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
                            <button class="tool" type="button" data-editor-command="toggleBlockquote" title="Blockquote" aria-label="Blockquote" aria-pressed="false">">"</button>
                            <button class="tool" type="button" data-editor-command="setHorizontalRule" title="Divider" aria-label="Divider">"--"</button>
                            <span class="toolbar-divider" aria-hidden="true"></span>
                            <button class="tool" type="button" data-editor-command="undo" title="Undo" aria-label="Undo">"U"</button>
                            <button class="tool" type="button" data-editor-command="redo" title="Redo" aria-label="Redo">"R"</button>
                            <span class="toolbar-divider" aria-hidden="true"></span>
                            <span class="toolbar-group" role="group" aria-label="Add media">
                                <button class="tool tool--media" type="button" data-media-insert="image" title="Add photo" aria-label="Add photo" disabled=(media_disabled.then_some("")) aria-describedby=(media_disabled.then_some("media-note"))>
                                    (ui::icon("image"))
                                </button>
                                <button class="tool tool--media" type="button" data-media-insert="video" title="Add video" aria-label="Add video" disabled=(media_disabled.then_some("")) aria-describedby=(media_disabled.then_some("media-note"))>
                                    (ui::icon("video"))
                                </button>
                                <button class="tool tool--media" type="button" data-media-insert="audio" title="Add audio" aria-label="Add audio" disabled=(media_disabled.then_some("")) aria-describedby=(media_disabled.then_some("media-note"))>
                                    (ui::icon("audio"))
                                </button>
                            </span>
                        </div>
                        if !media_enabled {
                            <p class="media-note" id="media-note" role="status">"Media uploads are off. This server has no media storage."</p>
                        }
                        <div class="media-upload" data-media-upload="" hidden="" aria-live="polite">
                            <span class="media-shutter" aria-hidden="true"></span>
                            <div class="media-upload__copy">
                                <p class="media-upload__name" data-media-upload-name=""></p>
                                <div class="media-upload__bar" data-media-upload-bar=""><span></span></div>
                                <p class="media-upload__status mono" data-media-upload-status=""></p>
                            </div>
                            <button class="btn btn--small" type="button" data-media-cancel="">"Cancel"</button>
                        </div>
                        <div id="editor" class="editor-content prose" data-content=(plain_content) data-cipher-content=(cipher_content) data-placeholder="Start writing…">
                            if encrypted {
                                <p class="muted" data-encrypted-placeholder="">"Unlock your journal to edit this entry."</p>
                            } else {
                                (editor_html)
                            }
                        </div>
                        <input type="hidden" name="content" id="content-input" value="">
                        <input type="hidden" name="media_ids" id="media-ids-input" value="">
                        <input type="file" accept=(crate::media::accept_for("image")) data-media-input="image" hidden="">
                        <input type="file" accept=(crate::media::accept_for("video")) data-media-input="video" hidden="">
                        <input type="file" accept=(crate::media::accept_for("audio")) data-media-input="audio" hidden="">
                        <div class="editor-card__foot">
                            <span class="mono muted">"AES-256-GCM, encrypted in this browser"</span>
                            if media_enabled {
                                <span class="mono muted">(format!("Media is encrypted before upload. Up to {media_max_mb} MB per file."))</span>
                            } else {
                                <span class="mono muted">"Bold Ctrl+B, italic Ctrl+I"</span>
                            }
                        </div>
                    </section>
                    <noscript>
                        (ui::flash(cx, "Encryption needs JavaScript. This editor will not save without it.", true))
                    </noscript>
                </form>
            </div>
        </div>
        <script src=(format!("/assets/tiptap.js?v={}", crate::ASSET_VERSION)) defer=""></script>
        <script src=(format!("/assets/editor.js?v={}", crate::ASSET_VERSION)) defer=""></script>
    }
    .boxed()
}

#[page("/journal", with(Metadata::new().title("Journal — Prefill Journal")))]
pub async fn journal(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let offset_minutes = ui::tz_offset(cx);

    let query = topcoat::router::query_params::<ListQuery>(cx)?;
    let query_text = query
        .q
        .as_deref()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(100)
        .collect::<String>();
    let deleted = query.deleted.is_some();
    let month = query
        .month
        .as_deref()
        .map(str::trim)
        .filter(|value| ui::valid_month(value))
        .map(str::to_owned);
    let period = Period::parse(query.period.as_deref());
    let page = query.page.unwrap_or(1).clamp(1, 10_000);
    let range = range_for(month.as_deref(), period, offset_minutes);

    let meta = entry_meta(cx, user.id).await?;
    let months = ui::month_buckets_from_dates(
        meta.iter().map(|(created_at, _)| *created_at),
        offset_minutes,
    );
    let filtered_meta: Vec<(i64, bool)> = meta
        .iter()
        .filter(|(created_at, _)| matches_range(*created_at, range))
        .copied()
        .collect();
    let stats = ui::stats_from_meta(&filtered_meta, offset_minutes);

    let mut db = db(cx);
    let mut count_query = Entry::filter(Entry::fields().user_id().eq(user.id));
    let mut feed_query = Entry::filter(Entry::fields().user_id().eq(user.id));
    if let Some((start, end)) = range {
        count_query = count_query.filter(Entry::fields().created_at().ge(start));
        count_query = count_query.filter(Entry::fields().created_at().lt(end));
        feed_query = feed_query.filter(Entry::fields().created_at().ge(start));
        feed_query = feed_query.filter(Entry::fields().created_at().lt(end));
    }
    let filtered_total =
        usize::try_from(count_query.count().exec(&mut db).await?).unwrap_or(usize::MAX);
    let entries = feed_query
        .order_by(Entry::fields().created_at().desc())
        .limit(PAGE_SIZE)
        .offset((page - 1) * PAGE_SIZE)
        .exec(&mut db)
        .await?;

    let count_label = if stats.words.is_some() {
        format!(
            "{} {}, {} words",
            filtered_total,
            if filtered_total == 1 {
                "entry"
            } else {
                "entries"
            },
            stats.words.unwrap_or(0)
        )
    } else {
        format!(
            "{} {}, encrypted",
            filtered_total,
            if filtered_total == 1 {
                "entry"
            } else {
                "entries"
            }
        )
    };
    let heading = month
        .as_deref()
        .map(ui::month_title)
        .unwrap_or_else(|| period.label().to_owned());
    let eyebrow = if month.is_some() { "Month" } else { "Timeline" };
    let mut chip_months: Vec<ui::MonthBucket> = months.iter().take(3).cloned().collect();
    if let Some(month) = &month
        && !chip_months.iter().any(|bucket| &bucket.key == month)
        && let Some(bucket) = months.iter().find(|bucket| &bucket.key == month)
    {
        chip_months.push(bucket.clone());
    }
    let has_previous = page > 1;
    let has_next = page * PAGE_SIZE < filtered_total;
    let page_href = |target: usize| -> String {
        if let Some(month) = &month {
            format!("/journal?month={month}&page={target}")
        } else {
            format!("/journal?period={}&page={target}", period.key())
        }
    };
    let previous_href = page_href(page.saturating_sub(1));
    let next_href = page_href(page + 1);

    Ok(view! {
        <header class="page-bar">
            <div class="page-bar__inner">
                <form class="search-form" method="get" action=(href!(crate::journal::journal)) role="search" data-journal-search="">
                    if let Some(month) = &month {
                        <input type="hidden" name="month" value=(month.clone())>
                    } else {
                        <input type="hidden" name="period" value=(period.key())>
                    }
                    <div class="search-field">
                        (ui::icon("search"))
                        <input class="input input--icon" id="journal-search" type="search" name="q" value=(query_text.clone()) placeholder="Search encrypted entries…" autocomplete="off" aria-label="Search entries">
                    </div>
                    <button class="btn btn--small" type="submit">"Search"</button>
                </form>
                <div class="filter-chips" role="group" aria-label="Filter entries">
                    <a class=(if month.is_none() && period == Period::Last7 { "chip chip--active" } else { "chip" }) href="/journal?period=7d" aria-current=((month.is_none() && period == Period::Last7).then_some("true"))>"7 days"</a>
                    <a class=(if month.is_none() && period == Period::Week { "chip chip--active" } else { "chip" }) href="/journal?period=week" aria-current=((month.is_none() && period == Period::Week).then_some("true"))>"This week"</a>
                    <a class=(if month.is_none() && period == Period::All { "chip chip--active" } else { "chip" }) href="/journal?period=all" aria-current=((month.is_none() && period == Period::All).then_some("true"))>"All"</a>
                    for bucket in &chip_months {
                        <a class=(if month.as_deref() == Some(bucket.key.as_str()) { "chip chip--active" } else { "chip" }) href=(format!("/journal?month={}", bucket.key)) aria-current=((month.as_deref() == Some(bucket.key.as_str())).then_some("true"))>(bucket.short.clone())</a>
                    }
                </div>
            </div>
        </header>
        <div class="content">
            <div class="content__inner">
                if deleted {
                    (ui::flash(cx, "Entry deleted. That page is gone for good.", false))
                }
                <div class="feed-head">
                    <div>
                        <span class="eyebrow">(eyebrow)</span>
                        <h1>(heading.clone())</h1>
                        <p class="muted">(count_label)</p>
                    </div>
                    <a class="btn btn--primary btn--small" href=(href!(crate::journal::new_entry))>(ui::icon("plus")) "New entry"</a>
                </div>
                <section class="search-results" data-search-results="" hidden="">
                    <div class="feed-head">
                        <div>
                            <span class="eyebrow">"Search"</span>
                            <h2 data-search-heading="">"Results"</h2>
                            <p class="muted" data-search-count=""></p>
                        </div>
                        <button class="btn btn--small" type="button" data-search-clear="">"Clear search"</button>
                    </div>
                    <div class="entry-feed" data-search-feed=""></div>
                </section>
                <div data-feed-region="">
                    if entries.is_empty() {
                        <div class="empty-state" data-empty-state="">
                            <div class="empty-state__mark" aria-hidden="true"></div>
                            if page > 1 {
                                <h2>"No more entries"</h2>
                                <p>"You have reached the end of this view."</p>
                                <a class="btn" href=(previous_href.clone())>"Newer entries"</a>
                            } else if month.is_some() {
                                <h2>"A quiet month"</h2>
                                <p>(format!("Nothing written in {heading} yet."))</p>
                                <a class="btn" href="/journal?period=all">"See all entries"</a>
                            } else if period != Period::All {
                                <h2>"Nothing in this window"</h2>
                                <p>"No entries in this range. Your older pages are still here."</p>
                                <a class="btn" href="/journal?period=all">"See all entries"</a>
                            } else {
                                <h2>"No entries yet"</h2>
                                <p>"Your first page is one sentence away."</p>
                                <a class="btn btn--primary" href=(href!(crate::journal::new_entry))>"Write your first entry"</a>
                            }
                        </div>
                    } else {
                        <div class="entry-feed" data-feed="">
                            for entry in &entries {
                                (ui::entry_card(cx, entry, offset_minutes))
                            }
                        </div>
                        <nav class="feed-pagination" aria-label="Entry pages">
                            if has_previous {
                                <a class="btn btn--small" href=(previous_href.clone())>"Newer"</a>
                            }
                            <span class="mono muted">(format!("Page {page}"))</span>
                            if has_next {
                                <a class="btn btn--small" href=(next_href.clone())>"Older"</a>
                            }
                        </nav>
                    }
                </div>
                <noscript>
                    (ui::flash(cx, "Search and entry text need JavaScript for decryption. This page still shows dates and links.", true))
                </noscript>
            </div>
        </div>
    }
    .boxed())
}

#[page("/journal/new", with(Metadata::new().title("New entry — Prefill Journal")))]
pub async fn new_entry(cx: &Cx) -> Result<impl View> {
    if current_user(cx).await?.is_none() {
        return Ok(ui::login_required(cx).boxed());
    }
    let offset_minutes = ui::tz_offset(cx);
    let error = editor_error(
        topcoat::router::query_params::<NewEntryQuery>(cx)
            .ok()
            .and_then(|query| query.error.clone())
            .as_deref(),
    );
    Ok(entry_editor(
        cx,
        EditorDraft {
            entry_id: None,
            created_at: None,
            title: "",
            content: "",
            encrypted: false,
            error,
            offset_minutes,
        },
    )
    .boxed())
}

#[route(POST "/journal")]
pub async fn create(cx: &Cx, Form(form): Form<NewEntryForm>) -> Result<SeeOther> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };

    if form.encrypted.as_deref() != Some("1") {
        return Ok(see_other("/journal/new?error=encryption"));
    }
    if validate_encrypted_entry(&form.title, &form.content).is_some() {
        return Ok(see_other("/journal/new?error=malformed"));
    }

    let media_ids = crate::media::parse_media_ids(form.media_ids.as_deref());
    let mut db = db(cx);
    let entry = toasty::create!(Entry {
        user_id: user.id,
        title: form.title,
        content: form.content,
        created_at: now(),
        encrypted: true,
    })
    .exec(&mut db)
    .await?;
    crate::media::attach_to_entry(cx, user.id, entry.id, &media_ids).await?;

    Ok(see_other(format!(
        "/journal/view?id={}&created=1",
        entry.id
    )))
}

#[page("/journal/edit", with(Metadata::new().title("Edit entry — Prefill Journal")))]
pub async fn edit_entry(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let offset_minutes = ui::tz_offset(cx);
    let query = topcoat::router::query_params::<IdQuery>(cx)?;
    let id = required_id(query.id)?;
    let Some(entry) = owned_entry(cx, &user, id).await? else {
        return Ok(missing_entry_view(cx).boxed());
    };
    let content = if entry.encrypted {
        entry.content.clone()
    } else {
        ui::sanitize_html(&entry.content)
    };
    let error = editor_error(query.error.as_deref());

    Ok(entry_editor(
        cx,
        EditorDraft {
            entry_id: Some(entry.id),
            created_at: Some(entry.created_at),
            title: &entry.title,
            content: &content,
            encrypted: entry.encrypted,
            error,
            offset_minutes,
        },
    )
    .boxed())
}

#[route(POST "/journal/edit")]
pub async fn update(cx: &Cx, Form(form): Form<EditEntryForm>) -> Result<SeeOther> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };

    let Some(entry) = owned_entry(cx, &user, form.id).await? else {
        return Ok(see_other("/journal"));
    };

    if form.encrypted.as_deref() != Some("1") {
        return Ok(see_other(format!(
            "/journal/edit?id={}&error=encryption",
            form.id
        )));
    }
    if validate_encrypted_entry(&form.title, &form.content).is_some() {
        return Ok(see_other(format!(
            "/journal/edit?id={}&error=malformed",
            form.id
        )));
    }

    let media_ids = crate::media::parse_media_ids(form.media_ids.as_deref());
    let mut entry = entry;
    let mut db = db(cx);
    toasty::update!(entry {
        title: form.title,
        content: form.content,
        encrypted: true
    })
    .exec(&mut db)
    .await?;
    crate::media::attach_to_entry(cx, user.id, entry.id, &media_ids).await?;

    Ok(see_other(format!("/journal/view?id={}&updated=1", form.id)))
}

#[page("/journal/view", with(Metadata::new().title("Entry — Prefill Journal")))]
pub async fn view_entry(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let offset_minutes = ui::tz_offset(cx);
    let query = topcoat::router::query_params::<ViewQuery>(cx)?;
    let id = required_id(query.id)?;
    let Some(entry) = owned_entry(cx, &user, id).await? else {
        return Ok(missing_entry_view(cx).boxed());
    };

    let encrypted = entry.encrypted;
    let content = if encrypted {
        String::new()
    } else {
        ui::sanitize_html(&entry.content)
    };
    let words = (!encrypted).then(|| ui::word_count(&content));
    let created = query.created.is_some();
    let updated = query.updated.is_some();
    let delete_href = format!("/journal/delete?id={}", entry.id);
    let editor_content = Unescaped::new_unchecked(content.clone());
    let edit_href = format!("/journal/edit?id={}", entry.id);
    let entry_number = format!("Entry #{}", entry.id);
    let title_placeholder = if encrypted {
        "Encrypted entry".to_owned()
    } else {
        entry.title.clone()
    };

    Ok(view! {
        <header class="page-bar">
            <div class="page-bar__inner">
                <div class="page-bar__title">
                    <span class="tag tag--outline">"Entry"</span>
                    <h1>(ui::entry_day_line(entry.created_at, offset_minutes))</h1>
                </div>
                <div class="page-bar__actions">
                    <a class="btn btn--ghost btn--small" href=(href!(crate::journal::journal))>"Back"</a>
                    <a class="btn btn--primary btn--small" href=(edit_href.clone())>"Edit entry"</a>
                </div>
            </div>
        </header>
        <div class="content">
            <div class="content__inner">
                if created {
                    (ui::flash(cx, "Entry created. Encrypted before it left this browser.", false))
                }
                if updated {
                    (ui::flash(cx, "Changes saved and re-encrypted.", false))
                }
                <article class="entry-full">
                    <div class="entry-full__meta">
                        <span class="mono muted">(entry_number)</span>
                        <span class="mono muted">
                            (format!("{}, ", ui::entry_time(entry.created_at, offset_minutes)))
                            if let Some(words) = words {
                                (format!("{words} {}", if words == 1 { "word" } else { "words" }))
                            } else {
                                <span data-word-count="full">"—"</span>
                            }
                        </span>
                    </div>
                    <h1 class="entry-full__title">
                        if encrypted {
                            <span data-cipher-title=(entry.title.clone())>"Encrypted entry"</span>
                        } else {
                            (title_placeholder.clone())
                        }
                    </h1>
                    if encrypted {
                        <div class="prose" data-cipher-content=(entry.content.clone())>
                            <p class="muted" data-encrypted-placeholder="">"Unlock your journal to read this entry."</p>
                        </div>
                    } else if ui::plain_text(&content).is_empty() {
                        <p class="muted">"No text in this entry yet."</p>
                    } else {
                        <div class="prose">(editor_content)</div>
                    }
                    <footer class="entry-full__foot">
                        <span class="mono muted">(format!("Written {}", ui::full_date(entry.created_at, offset_minutes)))</span>
                        <div class="entry-card__actions">
                            <a class="btn btn--small" href=(edit_href)>"Edit"</a>
                            <a class="btn btn--small btn--danger" href=(delete_href)>"Delete"</a>
                        </div>
                    </footer>
                </article>
            </div>
        </div>
    }
    .boxed())
}

#[page("/journal/delete", with(Metadata::new().title("Delete entry — Prefill Journal")))]
pub async fn delete_entry_page(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(ui::login_required(cx).boxed());
    };
    let id = required_id(topcoat::router::query_params::<IdQuery>(cx)?.id)?;
    let Some(entry) = owned_entry(cx, &user, id).await? else {
        return Ok(missing_entry_view(cx).boxed());
    };

    let view_href = format!("/journal/view?id={}", entry.id);
    let preview = if entry.encrypted {
        String::new()
    } else {
        ui::snippet(&entry.content, 180)
    };
    let id_string = entry.id.to_string();
    let encrypted = entry.encrypted;
    let title_placeholder = if encrypted {
        "Encrypted entry".to_owned()
    } else {
        entry.title.clone()
    };

    Ok(view! {
        <header class="page-bar">
            <div class="page-bar__inner">
                <div class="page-bar__title">
                    <span class="tag tag--danger">"Delete"</span>
                    <h1>"Delete entry"</h1>
                </div>
                <div class="page-bar__actions">
                    <a class="btn btn--ghost btn--small" href=(view_href.clone())>"Back to entry"</a>
                </div>
            </div>
        </header>
        <div class="content">
            <div class="content__inner">
                <section class="panel danger-panel">
                    <span class="eyebrow">"Permanent action"</span>
                    <h1 class="danger-panel__title">
                        if encrypted {
                            <span data-cipher-title=(entry.title.clone())>(title_placeholder.clone())</span>
                        } else {
                            (title_placeholder.clone())
                        }
                    </h1>
                    <p>"Deleting this entry removes it permanently. This cannot be undone."</p>
                    if encrypted {
                        <p class="muted">"This entry is stored as ciphertext. Deleting it removes the encrypted record too."</p>
                    } else if !preview.is_empty() {
                        <blockquote class="danger-panel__preview">(preview)</blockquote>
                    }
                    <form class="form-actions" method="post" action=(href!(crate::journal::delete_entry))>
                        <input type="hidden" name="id" value=(id_string)>
                        <button class="btn btn--danger" type="submit">"Delete forever"</button>
                        <a class="btn" href=(view_href)>"Keep entry"</a>
                    </form>
                </section>
            </div>
        </div>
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

    crate::media::delete_for_entry(cx, user.id, entry.id).await?;
    let mut db = db(cx);
    entry.delete().exec(&mut db).await?;
    Ok(see_other("/journal?deleted=1"))
}

#[route(GET "/api/journal/entries")]
pub async fn api_entries(cx: &Cx) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return Err(unauthorized().into());
    };
    let query = topcoat::router::query_params::<ApiQuery>(cx)?;
    let offset_minutes = ui::tz_offset(cx);
    let month = query
        .month
        .as_deref()
        .map(str::trim)
        .filter(|value| ui::valid_month(value))
        .map(str::to_owned);
    let period = Period::parse(query.period.as_deref());

    let mut db = db(cx);
    let mut entries_query = Entry::filter(Entry::fields().user_id().eq(user.id));
    if query.all.is_none()
        && let Some((start, end)) = range_for(month.as_deref(), period, offset_minutes)
    {
        entries_query = entries_query.filter(Entry::fields().created_at().ge(start));
        entries_query = entries_query.filter(Entry::fields().created_at().lt(end));
    }
    let entries = entries_query
        .order_by(Entry::fields().created_at().desc())
        .exec(&mut db)
        .await?;
    let response = ApiEntriesResponse {
        entries: entries
            .into_iter()
            .map(|entry| ApiEntry {
                id: entry.id,
                title: entry.title,
                content: entry.content,
                created_at: entry.created_at,
                encrypted: entry.encrypted,
            })
            .collect(),
    };

    let mut response = Json(response).into_response(cx)?;
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        http::header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

#[route(GET "/api/journal/legacy")]
pub async fn api_legacy_entries(cx: &Cx) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return Err(unauthorized().into());
    };
    if !user.vault_configured() {
        return Err(forbidden().into());
    }
    let mut db = db(cx);
    let entries = Entry::filter(
        Entry::fields()
            .user_id()
            .eq(user.id)
            .and(Entry::fields().encrypted().eq(false)),
    )
    .order_by(Entry::fields().created_at().desc())
    .exec(&mut db)
    .await?;
    let entries: Vec<LegacyEntry> = entries
        .into_iter()
        .map(|entry| LegacyEntry {
            id: entry.id,
            title: entry.title,
            content: entry.content,
        })
        .collect();
    let mut response = Json(entries).into_response(cx)?;
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        http::header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

#[route(POST "/api/journal/legacy")]
pub async fn api_encrypt_legacy(
    cx: &Cx,
    Json(entries): Json<Vec<LegacyEntry>>,
) -> Result<Response> {
    let Some(user) = current_user(cx).await? else {
        return Err(unauthorized().into());
    };
    if !user.vault_configured() {
        return Err(forbidden().into());
    }
    if entries.len() > 1_000 {
        return Err(bad_request("too many entries to encrypt at once").into());
    }
    for entry in &entries {
        if validate_encrypted_entry(&entry.title, &entry.content).is_some() {
            return Err(bad_request("malformed ciphertext").into());
        }
    }

    let mut db = db(cx);
    let mut count = 0usize;
    for payload in entries {
        let Some(mut entry) = owned_entry(cx, &user, payload.id).await? else {
            continue;
        };
        if entry.encrypted {
            continue;
        }
        toasty::update!(entry {
            title: payload.title,
            content: payload.content,
            encrypted: true
        })
        .exec(&mut db)
        .await?;
        count += 1;
    }
    let mut response = Json(serde_json::json!({ "encrypted": count })).into_response(cx)?;
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        http::header::HeaderValue::from_static("no-store"),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_CONTENT_CIPHER_BYTES, MAX_TITLE_CIPHER_BYTES, Period, valid_ciphertext,
        validate_encrypted_entry,
    };

    const IV: &str = "AAAAAAAAAAAAAAAA";
    const TAG: &str = "AAAAAAAAAAAAAAAAAAAAAA==";

    #[test]
    fn ciphertext_shape_is_validated() {
        let value = format!("v1.{IV}.{TAG}");
        assert!(valid_ciphertext(&value, MAX_TITLE_CIPHER_BYTES));
        assert!(!valid_ciphertext("plain text", MAX_TITLE_CIPHER_BYTES));
        assert!(!valid_ciphertext("v1.short.short", MAX_TITLE_CIPHER_BYTES));
        assert!(!valid_ciphertext(
            &format!("v1.{IV}.{TAG}.extra"),
            MAX_TITLE_CIPHER_BYTES
        ));
        assert!(!valid_ciphertext(
            &format!("v1.{IV}.{}", "A".repeat(MAX_CONTENT_CIPHER_BYTES + 1)),
            MAX_CONTENT_CIPHER_BYTES
        ));
    }

    #[test]
    fn encrypted_entries_require_both_fields() {
        let title = format!("v1.{IV}.{TAG}");
        let content = format!("v1.{IV}.{TAG}");
        assert!(validate_encrypted_entry(&title, &content).is_none());
        assert!(validate_encrypted_entry("", &content).is_some());
        assert!(validate_encrypted_entry(&title, "").is_some());
    }

    #[test]
    fn periods_default_to_the_last_seven_days() {
        assert!(Period::parse(None) == Period::Last7);
        assert!(Period::parse(Some("week")) == Period::Week);
        assert!(Period::parse(Some("all")) == Period::All);
        assert!(Period::parse(Some("unexpected")) == Period::Last7);
    }
}
