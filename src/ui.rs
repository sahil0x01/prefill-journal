use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use time::format_description::FormatItem;
use time::macros::format_description;
use time::{Date, Month, OffsetDateTime, UtcOffset};
use topcoat::context::Cx;
use topcoat::cookie::Cookies;
use topcoat::view::{BoxView, Unescaped, ViewExt, view};

use crate::{Entry, now};

static ALLOWED_TAGS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    HashSet::from([
        "p",
        "br",
        "strong",
        "em",
        "s",
        "code",
        "pre",
        "blockquote",
        "ul",
        "ol",
        "li",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "hr",
    ])
});

const DATE_FORMAT: &[FormatItem<'static>] =
    format_description!("[month repr:short] [day padding:none], [year]");
const DAY_LINE_FORMAT: &[FormatItem<'static>] =
    format_description!("[weekday repr:long], [month repr:short] [day padding:none], [year]");
const TODAY_LINE_FORMAT: &[FormatItem<'static>] =
    format_description!("[weekday repr:long], [month repr:long] [day padding:none], [year]");
const FULL_DATE_FORMAT: &[FormatItem<'static>] =
    format_description!("[month repr:long] [day padding:none], [year] at [hour]:[minute]");
const TIME_FORMAT: &[FormatItem<'static>] = format_description!("[hour]:[minute]");
const ISO_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]Z");
const MONTH_KEY_FORMAT: &[FormatItem<'static>] = format_description!("[year]-[month]");
const MONTH_NAME_FORMAT: &[FormatItem<'static>] = format_description!("[month repr:long]");
const MONTH_SHORT_FORMAT: &[FormatItem<'static>] = format_description!("[month repr:short] [year]");

const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const PROMPTS: [&str; 8] = [
    "What did today teach you that yesterday could not?",
    "Write about a small thing you noticed this morning.",
    "What are you carrying that you could set down?",
    "Describe a place you would like to return to.",
    "What is one sentence you want to remember from today?",
    "Who made your day easier, and how?",
    "What would you tell yourself one year ago?",
    "What are you looking forward to next?",
];

/// Keep only the markup the bundled Tiptap editor produces.
pub fn sanitize_html(input: &str) -> String {
    ammonia::Builder::default()
        .tags(ALLOWED_TAGS.clone())
        .tag_attributes(HashMap::new())
        .generic_attributes(HashSet::new())
        .url_schemes(HashSet::new())
        .clean(input)
        .to_string()
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "apos" | "#39" => Some('\''),
        "gt" => Some('>'),
        "lt" => Some('<'),
        "nbsp" => Some('\u{a0}'),
        "quot" => Some('"'),
        _ => {
            let number = entity.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse::<u32>().ok()?,
            };
            char::from_u32(code)
        }
    }
}

fn decode_entities(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(ampersand) = rest.find('&') {
        output.push_str(&rest[..ampersand]);
        let after = &rest[ampersand..];
        let semicolon = after
            .char_indices()
            .take(13)
            .find(|(_, character)| *character == ';')
            .map(|(index, _)| index);

        if let Some(end) = semicolon
            && let Some(decoded) = decode_entity(&after[1..end])
        {
            output.push(decoded);
            rest = &after[end + 1..];
            continue;
        }

        output.push('&');
        rest = &after[1..];
    }

    output.push_str(rest);
    output
}

/// Plain text of stored editor HTML, for snippets, counts and exports.
pub fn plain_text(input: &str) -> String {
    let mut text = String::with_capacity(input.len());
    let mut tag = String::new();
    let mut inside_tag = false;

    for character in input.chars() {
        if inside_tag {
            if character == '>' {
                inside_tag = false;
                let name = tag
                    .trim_start_matches('/')
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "p" | "br"
                        | "h1"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "li"
                        | "ul"
                        | "ol"
                        | "blockquote"
                        | "pre"
                        | "hr"
                        | "div"
                ) {
                    text.push(' ');
                }
                tag.clear();
            } else {
                tag.push(character);
            }
        } else if character == '<' {
            inside_tag = true;
            tag.clear();
        } else {
            text.push(character);
        }
    }

    decode_entities(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn word_count(input: &str) -> usize {
    plain_text(input).split_whitespace().count()
}

pub fn snippet(input: &str, max_characters: usize) -> String {
    let text = plain_text(input);
    if text.chars().count() <= max_characters {
        return text;
    }
    if max_characters == 0 {
        return "…".to_owned();
    }

    let cut = text
        .char_indices()
        .nth(max_characters)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    let mut truncated = text[..cut].trim_end();
    let cut_splits_word = text[cut..]
        .chars()
        .next()
        .is_some_and(|character| !character.is_whitespace());
    if cut_splits_word && let Some((head, _)) = truncated.rsplit_once(' ') {
        truncated = head;
    }
    format!("{truncated}…")
}

fn timestamp(created_at: i64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp(created_at).ok()
}

/// Minutes east of UTC, from the `tz_offset` cookie written by preferences.js.
/// The value is bounded to real-world UTC offsets and defaults to UTC.
pub fn tz_offset(cx: &Cx) -> i32 {
    topcoat::cookie::cookies(cx)
        .get("tz_offset")
        .and_then(|cookie| cookie.value_trimmed().parse::<i32>().ok())
        .filter(|offset| (-840..=840).contains(offset))
        .unwrap_or(0)
}

fn local_datetime(created_at: i64, offset_minutes: i32) -> Option<OffsetDateTime> {
    let offset = UtcOffset::from_whole_seconds(offset_minutes * 60).ok()?;
    Some(timestamp(created_at)?.to_offset(offset))
}

pub fn local_day_index(created_at: i64, offset_minutes: i32) -> i64 {
    (created_at + i64::from(offset_minutes) * 60).div_euclid(86_400)
}

pub fn local_day_start(day_index: i64, offset_minutes: i32) -> i64 {
    day_index * 86_400 - i64::from(offset_minutes) * 60
}

pub fn last_days_start(days: i64, offset_minutes: i32) -> i64 {
    local_day_start(
        local_day_index(now(), offset_minutes) - (days - 1).max(0),
        offset_minutes,
    )
}

pub fn current_week_start(offset_minutes: i32) -> i64 {
    let Some(date) = local_datetime(now(), offset_minutes) else {
        return local_day_start(local_day_index(now(), offset_minutes), offset_minutes);
    };
    let weekday = i64::from(date.weekday().number_days_from_monday());
    local_day_start(
        local_day_index(now(), offset_minutes) - weekday,
        offset_minutes,
    )
}

pub fn month_bounds(key: &str, offset_minutes: i32) -> Option<(i64, i64)> {
    let (year, month) = key.split_once('-')?;
    let year = year.parse::<i32>().ok()?;
    let month = Month::try_from(month.parse::<u8>().ok()?).ok()?;
    let offset = UtcOffset::from_whole_seconds(offset_minutes * 60).ok()?;
    let start = Date::from_calendar_date(year, month, 1)
        .ok()?
        .with_hms(0, 0, 0)
        .ok()?
        .assume_offset(offset)
        .unix_timestamp();
    let (next_year, next_month) = if month == Month::December {
        (year + 1, Month::January)
    } else {
        (year, Month::try_from(u8::from(month) + 1).ok()?)
    };
    let end = Date::from_calendar_date(next_year, next_month, 1)
        .ok()?
        .with_hms(0, 0, 0)
        .ok()?
        .assume_offset(offset)
        .unix_timestamp();
    Some((start, end))
}

fn tz_label(offset_minutes: i32) -> String {
    if offset_minutes == 0 {
        return "UTC".to_owned();
    }
    let sign = if offset_minutes < 0 { '-' } else { '+' };
    let total = offset_minutes.abs();
    format!("UTC{sign}{:02}:{:02}", total / 60, total % 60)
}

pub fn entry_date(created_at: i64, offset_minutes: i32) -> String {
    let Some(date) = local_datetime(created_at, offset_minutes) else {
        return "Unknown date".to_owned();
    };

    let day = local_day_index(created_at, offset_minutes);
    let today = local_day_index(now(), offset_minutes);
    let time = date
        .format(TIME_FORMAT)
        .unwrap_or_else(|_| "00:00".to_owned());

    match today - day {
        0 => format!("Today at {time}"),
        1 => format!("Yesterday at {time}"),
        _ => date
            .format(DATE_FORMAT)
            .unwrap_or_else(|_| "Unknown date".to_owned()),
    }
}

pub fn entry_day_line(created_at: i64, offset_minutes: i32) -> String {
    local_datetime(created_at, offset_minutes)
        .and_then(|date| date.format(DAY_LINE_FORMAT).ok())
        .unwrap_or_else(|| "Unknown date".to_owned())
}

pub fn today_line(offset_minutes: i32) -> String {
    local_datetime(now(), offset_minutes)
        .and_then(|date| date.format(TODAY_LINE_FORMAT).ok())
        .unwrap_or_else(|| "Today".to_owned())
}

pub fn entry_time(created_at: i64, offset_minutes: i32) -> String {
    local_datetime(created_at, offset_minutes)
        .and_then(|date| date.format(TIME_FORMAT).ok())
        .unwrap_or_else(|| "00:00".to_owned())
}

pub fn is_today(created_at: i64, offset_minutes: i32) -> bool {
    local_day_index(created_at, offset_minutes) == local_day_index(now(), offset_minutes)
}

pub fn full_date(created_at: i64, offset_minutes: i32) -> String {
    local_datetime(created_at, offset_minutes)
        .and_then(|date| date.format(FULL_DATE_FORMAT).ok())
        .map(|date| format!("{date} {}", tz_label(offset_minutes)))
        .unwrap_or_else(|| "Unknown date".to_owned())
}

/// ISO 8601 in UTC, suitable for a `<time datetime>` attribute.
pub fn iso_date(created_at: i64) -> String {
    timestamp(created_at)
        .and_then(|date| date.format(ISO_FORMAT).ok())
        .unwrap_or_default()
}

pub fn display_name(email: &str) -> String {
    email
        .split('@')
        .next()
        .unwrap_or("writer")
        .replace(['.', '_', '-'], " ")
}

pub fn writing_prompt() -> &'static str {
    let index = (now() / 86_400).rem_euclid(PROMPTS.len() as i64) as usize;
    PROMPTS[index]
}

#[derive(Debug, Clone)]
pub struct MonthBucket {
    pub key: String,
    pub label: String,
    pub short: String,
    pub year: i32,
    pub count: usize,
}

/// A strictly valid `YYYY-MM` key, safe to use in links and comparisons.
pub fn valid_month(key: &str) -> bool {
    let bytes = key.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(|byte| byte.is_ascii_digit())
        || !bytes[5..].iter().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let month = (bytes[5] - b'0') * 10 + (bytes[6] - b'0');
    (1..=12).contains(&month)
}

#[cfg(test)]
pub fn month_key(created_at: i64, offset_minutes: i32) -> String {
    local_datetime(created_at, offset_minutes)
        .and_then(|date| date.format(MONTH_KEY_FORMAT).ok())
        .unwrap_or_else(|| "1970-01".to_owned())
}

pub fn month_title(key: &str) -> String {
    let Some((year, month)) = key.split_once('-') else {
        return "Entries".to_owned();
    };
    let Ok(index) = month.parse::<usize>() else {
        return "Entries".to_owned();
    };
    let name = MONTH_NAMES
        .get(index.wrapping_sub(1))
        .copied()
        .unwrap_or("Month");
    format!("{name} {year}")
}

/// Newest first, with one bucket per calendar month that has entries.
#[cfg(test)]
pub fn month_buckets(entries: &[Entry], offset_minutes: i32) -> Vec<MonthBucket> {
    month_buckets_from_dates(entries.iter().map(|entry| entry.created_at), offset_minutes)
}

pub fn month_buckets_from_dates(
    dates: impl IntoIterator<Item = i64>,
    offset_minutes: i32,
) -> Vec<MonthBucket> {
    let mut buckets: BTreeMap<String, MonthBucket> = BTreeMap::new();

    for created_at in dates {
        let Some(date) = local_datetime(created_at, offset_minutes) else {
            continue;
        };
        let key = date
            .format(MONTH_KEY_FORMAT)
            .unwrap_or_else(|_| "1970-01".to_owned());
        let label = date
            .format(MONTH_NAME_FORMAT)
            .unwrap_or_else(|_| "Unknown".to_owned());
        let short = date
            .format(MONTH_SHORT_FORMAT)
            .unwrap_or_else(|_| "Unknown".to_owned());
        let bucket = buckets.entry(key.clone()).or_insert(MonthBucket {
            key,
            label,
            short,
            year: date.year(),
            count: 0,
        });
        bucket.count += 1;
    }

    let mut buckets: Vec<_> = buckets.into_values().collect();
    buckets.sort_by(|a, b| b.key.cmp(&a.key));
    buckets
}

pub fn month_groups_from_buckets(buckets: Vec<MonthBucket>) -> Vec<(i32, Vec<MonthBucket>)> {
    let mut groups: Vec<(i32, Vec<MonthBucket>)> = Vec::new();
    for bucket in buckets {
        match groups.last_mut() {
            Some((year, months)) if *year == bucket.year => months.push(bucket),
            _ => groups.push((bucket.year, vec![bucket])),
        }
    }
    groups
}

#[derive(Debug, Clone, Copy)]
pub struct Stats {
    pub entries: usize,
    /// `None` when any entry is encrypted: the server cannot count words it
    /// cannot read. The browser fills this in after unlocking.
    pub words: Option<usize>,
    pub days: usize,
}

#[cfg(test)]
pub fn stats(entries: &[Entry], offset_minutes: i32) -> Stats {
    let mut days = BTreeSet::new();
    let mut words = Some(0usize);

    for entry in entries {
        days.insert(local_day_index(entry.created_at, offset_minutes));
        if entry.encrypted {
            words = None;
        } else if let Some(total) = words.as_mut() {
            *total += word_count(&entry.content);
        }
    }

    Stats {
        entries: entries.len(),
        words,
        days: days.len(),
    }
}

/// Stats from `(created_at, encrypted)` metadata, without loading content.
pub fn stats_from_meta(meta: &[(i64, bool)], offset_minutes: i32) -> Stats {
    let mut days = BTreeSet::new();
    let mut encrypted = false;
    for (created_at, is_encrypted) in meta {
        days.insert(local_day_index(*created_at, offset_minutes));
        encrypted |= *is_encrypted;
    }
    Stats {
        entries: meta.len(),
        words: if encrypted { None } else { Some(0) },
        days: days.len(),
    }
}

/// A local, hard-edged SVG icon. Names are compile-time constants, never user input.
pub fn icon(name: &str) -> Unescaped<String> {
    let glyph = match name {
        "pen" => r#"<path d="M4 20h4L19 9l-4-4L4 16v4Z"/><path d="m14 6 4 4"/>"#,
        "timeline" => r#"<path d="M4 6h16M4 12h16M4 18h10"/>"#,
        "today" => r#"<rect x="3" y="5" width="18" height="16"/><path d="M3 9h18M8 3v4M16 3v4"/>"#,
        "key" => r#"<circle cx="8" cy="9" r="3"/><path d="m10 11 8 8M15 16l2-2M18 19l2-2"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="6"/><path d="m16 16 5 5"/>"#,
        "mail" => r#"<rect x="3" y="5" width="18" height="14"/><path d="m3 6 9 7 9-7"/>"#,
        "lock" => {
            r#"<rect x="4" y="10" width="16" height="11"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>"#
        }
        "logout" => r#"<path d="M10 4H4v16h6M14 8l4 4-4 4M8 12h10"/>"#,
        "arrow-left" => r#"<path d="M19 12H5M11 6l-6 6 6 6"/>"#,
        "arrow-right" => r#"<path d="M4 12h16M13 5l7 7-7 7"/>"#,
        "close" => r#"<path d="M6 6l12 12M18 6 6 18"/>"#,
        "download" => r#"<path d="M12 3v12M7 10l5 5 5-5M4 20h16"/>"#,
        "trash" => r#"<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6"/>"#,
        "check" => r#"<path d="m4 12 5 5L20 6"/>"#,
        "alert" => r#"<path d="M12 3 2 21h20L12 3Z"/><path d="M12 9v5M12 17h.01"/>"#,
        "user" => r#"<circle cx="12" cy="8" r="4"/><path d="M4 21c0-4 4-6 8-6s8 2 8 6"/>"#,
        "chevron-right" => r#"<path d="m9 5 7 7-7 7"/>"#,
        "gear" => {
            r#"<circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M4.9 4.9 7 7M17 17l2.1 2.1M19.1 4.9 17 7M7 17l-2.1 2.1"/>"#
        }
        "plus" => r#"<path d="M4 12h16M12 4v16"/>"#,
        "image" => {
            r#"<rect x="3" y="4" width="18" height="16"/><circle cx="8" cy="9" r="1.5"/><path d="m4 18 5-5 4 4 2-2 5 5"/>"#
        }
        "video" => {
            r#"<rect x="3" y="5" width="13" height="14"/><path d="m16 10 5-3v10l-5-3"/>"#
        }
        "audio" => r#"<path d="M4 10v4M8 7v10M12 4v16M16 8v8M20 11v2"/>"#,
        _ => "",
    };
    Unescaped::new_unchecked(format!(
        r#"<svg class="icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="square" stroke-linejoin="miter" aria-hidden="true">{glyph}</svg>"#
    ))
}

pub fn flash<'a>(cx: &'a Cx, message: &str, is_error: bool) -> BoxView<'a> {
    let class = if is_error {
        "flash flash--error"
    } else {
        "flash"
    };
    let role = if is_error { "alert" } else { "status" };
    let message = message.to_owned();

    view! {
        <p class=(class) role=(role)>(message)</p>
    }
    .boxed()
}

pub fn login_required<'a>(cx: &'a Cx) -> BoxView<'a> {
    view! {
        <section class="status-card">
            <div class="status-card__mark" aria-hidden="true">(icon("lock"))</div>
            <span class="eyebrow">"Members only"</span>
            <h1>"Your journal is waiting"</h1>
            <p>"Log in to write, search and revisit your entries."</p>
            <div class="form-actions">
                <a class="btn btn--primary" href="/login">"Log in"</a>
                <a class="btn" href="/register">"Create an account"</a>
            </div>
        </section>
    }
    .boxed()
}

pub fn entry_card<'a>(cx: &'a Cx, entry: &Entry, offset_minutes: i32) -> BoxView<'a> {
    let encrypted = entry.encrypted;
    let title = entry.title.clone();
    let content_cipher = entry.content.clone();
    let content = if encrypted {
        String::new()
    } else {
        sanitize_html(&content_cipher)
    };
    let empty = !encrypted && plain_text(&content).is_empty();
    let words = (!encrypted).then(|| word_count(&content));
    let day_line = entry_day_line(entry.created_at, offset_minutes);
    let time = entry_time(entry.created_at, offset_minutes);
    let full = full_date(entry.created_at, offset_minutes);
    let iso = iso_date(entry.created_at);
    let today = is_today(entry.created_at, offset_minutes);
    let view_href = format!("/journal/view?id={}", entry.id);
    let edit_href = format!("/journal/edit?id={}", entry.id);
    let delete_href = format!("/journal/delete?id={}", entry.id);
    let entry_number = format!("Entry #{}", entry.id);
    let entry_id = entry.id;
    let title_placeholder = if encrypted {
        "Encrypted entry".to_owned()
    } else {
        title.clone()
    };

    view! {
        <article class=(if today { "entry-card entry-card--today" } else { "entry-card" }) id=(format!("entry-{entry_id}"))>
            <header class="entry-card__head">
                <div class="entry-card__meta">
                    if today {
                        <span class="tag tag--primary">"Today"</span>
                    }
                    <time class="entry-card__date" datetime=(iso) title=(full)>(day_line)</time>
                </div>
                <span class="entry-card__stats">
                    (format!("{time}, "))
                    if let Some(words) = words {
                        (format!("{words} words"))
                    } else {
                        <span data-word-count="entry">"—"</span>
                    }
                </span>
            </header>
            <h2 class="entry-card__title">
                <a href=(view_href.clone())>
                    if encrypted {
                        <span data-cipher-title=(title.clone())>(title_placeholder.clone())</span>
                    } else {
                        (title_placeholder.clone())
                    }
                </a>
            </h2>
            if encrypted {
                <div class="entry-card__body">
                    <div class="prose" data-cipher-content=(content_cipher.clone())>
                        <p class="muted" data-encrypted-placeholder="">"Locked entry. Unlock your journal to read it."</p>
                    </div>
                </div>
            } else if empty {
                <p class="muted">"No text in this entry yet."</p>
            } else {
                <div class="entry-card__body">
                    <div class="prose">(Unescaped::new_unchecked(content))</div>
                </div>
            }
            <footer class="entry-card__foot">
                <span class="mono muted">(entry_number)</span>
                <div class="entry-card__actions">
                    <a class="btn btn--small" href=(view_href)>"Read"</a>
                    <a class="btn btn--small" href=(edit_href)>"Edit"</a>
                    <a class="btn btn--small btn--danger" href=(delete_href)>"Delete"</a>
                </div>
            </footer>
        </article>
    }
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::{
        entry_date, full_date, iso_date, local_day_index, local_day_start, month_bounds,
        month_buckets, month_key, month_title, plain_text, sanitize_html, snippet, stats,
        valid_month, word_count,
    };
    use crate::Entry;

    fn entry(created_at: i64) -> Entry {
        Entry {
            id: 1,
            user_id: 1,
            title: "Day".to_owned(),
            content: "<p>text</p>".to_owned(),
            created_at,
            encrypted: false,
        }
    }

    #[test]
    fn sanitizer_keeps_editor_markup() {
        let html =
            "<h2>Notes</h2><p><strong>Bold</strong> and <em>italic</em></p><ul><li>one</li></ul>";
        assert_eq!(sanitize_html(html), html);
    }

    #[test]
    fn sanitizer_removes_scripts_handlers_and_images() {
        let html = r#"<p onclick="alert(1)">Safe<script>alert(1)</script><img src=x onerror=alert(1)></p>"#;
        let cleaned = sanitize_html(html);
        assert_eq!(cleaned, "<p>Safe</p>");
    }

    #[test]
    fn sanitizer_strips_all_attributes() {
        let html = r#"<ol start="5"><li><span style="color:red">one</span></li></ol>"#;
        assert_eq!(sanitize_html(html), "<ol><li>one</li></ol>");
    }

    #[test]
    fn words_come_from_visible_text() {
        assert_eq!(
            plain_text("<p>Hello&nbsp;<strong>world</strong>!</p>"),
            "Hello world!"
        );
        assert_eq!(word_count("<p>One two <em>three</em></p>"), 3);
        assert_eq!(word_count("&lt;not a tag&gt;"), 3);
    }

    #[test]
    fn snippets_stop_on_a_word_boundary() {
        assert_eq!(
            snippet("<p>The quick brown fox jumps</p>", 15),
            "The quick brown…"
        );
        assert_eq!(snippet("<p>Short</p>", 20), "Short");
    }

    #[test]
    fn dates_are_stable_utc_values() {
        assert_eq!(iso_date(0), "1970-01-01T00:00:00Z");
        assert_eq!(full_date(0, 0), "January 1, 1970 at 00:00 UTC");
        assert!(entry_date(0, 0).contains("1970"));
        assert_eq!(month_key(0, 330), "1970-01");
        assert_eq!(month_key(0, -300), "1969-12");
    }

    #[test]
    fn local_day_boundaries_follow_the_offset() {
        assert_eq!(local_day_index(0, 330), 0);
        assert_eq!(local_day_index(0, -300), -1);
        assert_eq!(local_day_start(0, 330), -19_800);
        assert_eq!(local_day_start(0, -300), 18_000);
        assert_eq!(local_day_index(local_day_start(12, 330), 330), 12);
        assert_eq!(local_day_index(local_day_start(12, -300), -300), 12);
    }

    #[test]
    fn month_bounds_respect_the_local_offset() {
        let (start, end) = month_bounds("2026-01", 330).expect("january bounds");
        assert_eq!(month_key(start - 1, 330), "2025-12");
        assert_eq!(month_key(start, 330), "2026-01");
        assert_eq!(month_key(end - 1, 330), "2026-01");
        assert_eq!(month_key(end, 330), "2026-02");
        assert_eq!(end - start, 31 * 86_400);
    }

    #[test]
    fn stats_count_entries_words_and_distinct_days() {
        let entries = vec![
            Entry {
                id: 1,
                user_id: 1,
                title: "Monday".to_owned(),
                content: "<p>one two</p>".to_owned(),
                created_at: 86_400,
                encrypted: false,
            },
            Entry {
                id: 2,
                user_id: 1,
                title: "Same day".to_owned(),
                content: "<p>three four five</p>".to_owned(),
                created_at: 90_000,
                encrypted: false,
            },
            Entry {
                id: 3,
                user_id: 1,
                title: "Next day".to_owned(),
                content: "<p>six</p>".to_owned(),
                created_at: 172_800,
                encrypted: false,
            },
        ];

        let summary = stats(&entries, 0);
        assert_eq!(summary.entries, 3);
        assert_eq!(summary.words, Some(6));
        assert_eq!(summary.days, 2);

        let mut locked = entry(86_400);
        locked.encrypted = true;
        locked.title = "v1.ciphertext".to_owned();
        locked.content = "v1.ciphertext".to_owned();
        assert_eq!(stats(&[locked], 0).words, None);
    }

    #[test]
    fn months_are_validated_strictly() {
        assert!(valid_month("2026-12"));
        assert!(valid_month("2026-01"));
        assert!(!valid_month("2026-13"));
        assert!(!valid_month("2026-00"));
        assert!(!valid_month("2026-1"));
        assert!(!valid_month("2026-1x"));
        assert!(!valid_month("2026_12"));
        assert!(!valid_month("month=2026-12"));
        assert!(!valid_month(""));
    }

    #[test]
    fn month_buckets_are_newest_first_and_counted() {
        let entries = vec![
            entry(0),
            entry(0),
            entry(1_735_689_600), // 2025-01-01
        ];
        let buckets = month_buckets(&entries, 0);
        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0].key, "2025-01");
        assert_eq!(buckets[0].count, 1);
        assert_eq!(buckets[1].key, "1970-01");
        assert_eq!(buckets[1].count, 2);
        assert_eq!(month_title("2025-01"), "January 2025");
    }
}
