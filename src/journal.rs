use serde::Deserialize;
use topcoat::view::ViewExt;
use topcoat::{
    Result,
    context::Cx,
    router::{
        content::Form,
        error::{SeeOther, see_other},
        href, page, route,
    },
    view::{View, view},
};

use crate::{Entry, User, current_user, db, now};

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

fn js_string_literal(value: &str) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "\"\"".to_owned())
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn editor_script(initial_content: &str) -> String {
    format!(
        r#"const Editor = window.Tiptap.Editor;
const StarterKit = window.Tiptap.StarterKit;
const editor = new Editor({{ element: document.querySelector('#editor'), extensions: [StarterKit], content: {} }});
document.querySelector('#entry-form').addEventListener('submit', () => {{
  document.querySelector('#content-input').value = editor.getHTML();
}});"#,
        js_string_literal(initial_content),
    )
}

async fn owned_entry(cx: &Cx, user: &User, id: u64) -> Result<Option<Entry>> {
    let mut db = db(cx);
    Ok(Entry::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .find(|e| e.id == id && e.user_id == user.id))
}

#[topcoat::router::query_params(error = bad_request)]
struct ViewQuery {
    id: Option<u64>,
}

#[page("/journal")]
pub async fn journal(cx: &Cx) -> Result<impl View> {
    let user = current_user(cx).await?;
    let Some(user) = user else {
        return Ok(view! {
            <h1>"Journal"</h1>
            <p><a href=(href!(crate::auth::login_page))>"Log in"</a> " to view your journal."</p>
        }
        .boxed());
    };

    let mut db = db(cx);
    let entries = Entry::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .filter(|e| e.user_id == user.id)
        .collect::<Vec<_>>();

    Ok(view! {
        <h1>"My Journal"</h1>
        <p><a href=(href!(crate::journal::new_entry))>"New entry"</a></p>
        if entries.is_empty() {
            <p>"No entries yet."</p>
        } else {
            <ul>
                for e in entries {
                    <li>
                        <a href=(format!("/journal/view?id={}", e.id))>(e.title.clone())</a>
                        " "
                        <small>(e.created_at.to_string())</small>
                    </li>
                }
            </ul>
        }
    }
    .boxed())
}

#[page("/journal/new")]
pub async fn new_entry(cx: &Cx) -> Result<impl View> {
    let user = current_user(cx).await?;
    if user.is_none() {
        return Ok(view! {
            <h1>"New entry"</h1>
            <p><a href=(href!(crate::auth::login_page))>"Log in"</a> " first."</p>
        }
        .boxed());
    }
    Ok(view! {
        <h1>"New entry"</h1>
        <form method="post" action=(href!(crate::journal::create)) id="entry-form">
            <p><input type="text" name="title" placeholder="Title" required="" style="width:100%"></p>
            <div id="editor" style="border:1px solid #ccc; min-height:12rem; padding:0.5rem;"></div>
            <input type="hidden" name="content" id="content-input">
            <p><button type="submit">"Save"</button></p>
        </form>
        <script src="/assets/tiptap.js"></script>
        <script>
            (topcoat::view::Unescaped::new_unchecked(editor_script("")))
        </script>
    }.boxed())
}

#[route(POST "/journal")]
pub async fn create(cx: &Cx, Form(form): Form<NewEntryForm>) -> Result<SeeOther> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };
    let title = form.title.trim().to_string();
    let content = form.content;
    if title.is_empty() {
        return Ok(see_other("/journal/new"));
    }
    let mut db = db(cx);
    toasty::create!(Entry {
        user_id: user.id,
        title,
        content,
        created_at: now(),
    })
    .exec(&mut db)
    .await?;
    Ok(see_other("/journal"))
}

#[page("/journal/edit")]
pub async fn edit_entry(cx: &Cx) -> Result<impl View> {
    let Some(user) = current_user(cx).await? else {
        return Ok(view! {
            <h1>"Edit entry"</h1>
            <p><a href=(href!(crate::auth::login_page))>"Log in"</a> " to edit entries."</p>
        }
        .boxed());
    };
    let id = topcoat::router::query_params::<ViewQuery>(cx)
        .ok()
        .and_then(|q| q.id)
        .unwrap_or(0);

    let Some(entry) = owned_entry(cx, &user, id).await? else {
        return Ok(view! {
            <h1>"Entry not found"</h1>
            <p><a href=(href!(crate::journal::journal))>"Back"</a></p>
        }
        .boxed());
    };

    Ok(view! {
        <h1>"Edit entry"</h1>
        <form method="post" action=(href!(crate::journal::update)) id="entry-form">
            <input type="hidden" name="id" value=(entry.id.to_string())>
            <p><input type="text" name="title" value=(entry.title.clone()) placeholder="Title" required="" style="width:100%"></p>
            <div id="editor" style="border:1px solid #ccc; min-height:12rem; padding:0.5rem;"></div>
            <input type="hidden" name="content" id="content-input">
            <p><button type="submit">"Save changes"</button></p>
        </form>
        <script src="/assets/tiptap.js"></script>
        <script>
            (topcoat::view::Unescaped::new_unchecked(editor_script(&entry.content)))
        </script>
        <p><a href=(format!("/journal/view?id={}", entry.id))>"Cancel"</a></p>
    }
    .boxed())
}

#[route(POST "/journal/edit")]
pub async fn update(cx: &Cx, Form(form): Form<EditEntryForm>) -> Result<SeeOther> {
    let Some(user) = current_user(cx).await? else {
        return Ok(see_other("/login"));
    };
    let title = form.title.trim().to_string();
    if title.is_empty() {
        return Ok(see_other(format!("/journal/edit?id={}", form.id)));
    }
    let mut db = db(cx);
    let Some(mut entry) = Entry::get_by_id(&mut db, form.id).await.ok() else {
        return Ok(see_other("/journal"));
    };
    if entry.user_id != user.id {
        return Ok(see_other("/journal"));
    }
    let content = form.content;
    toasty::update!(entry {
        title,
        content
    })
    .exec(&mut db)
    .await?;
    Ok(see_other(format!("/journal/view?id={}", form.id)))
}

#[page("/journal/view")]
pub async fn view_entry(cx: &Cx) -> Result<impl View> {
    let user = current_user(cx).await?;
    let Some(user) = user else {
        return Ok(view! {
            <h1>"Entry"</h1>
            <p><a href=(href!(crate::auth::login_page))>"Log in"</a></p>
        }
        .boxed());
    };
    let id = topcoat::router::query_params::<ViewQuery>(cx)
        .ok()
        .and_then(|q| q.id)
        .unwrap_or(0);

    let entry = owned_entry(cx, &user, id).await?;

    let Some(entry) = entry else {
        return Ok(view! {
            <h1>"Not found"</h1>
            <p><a href=(href!(crate::journal::journal))>"Back"</a></p>
        }
        .boxed());
    };

    Ok(view! {
        <h1>(entry.title.clone())</h1>
        <div style="border:1px solid #eee; padding:1rem;">(topcoat::view::Unescaped::new_unchecked(entry.content.clone()))</div>
        <p>
            <a href=(href!(crate::journal::journal))>"Back"</a>
            " · "
            <a href=(format!("/journal/edit?id={}", entry.id))>"Edit"</a>
        </p>
    }
    .boxed())
}

#[cfg(test)]
mod tests {
    use super::{editor_script, js_string_literal};

    #[test]
    fn js_string_literal_cannot_close_script_tag() {
        let literal = js_string_literal("</script><script>alert(1)</script>");
        assert!(!literal.contains("</script>"));
        assert!(literal.contains("\\u003c/script>"));
    }

    #[test]
    fn editor_script_embeds_initial_content() {
        let script = editor_script("<p>Hello</p>");
        assert!(script.contains("content: \"<p>Hello</p>\""));
        assert!(script.contains("editor.getHTML()"));
    }
    .boxed())
}
