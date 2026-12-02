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

use crate::{Entry, current_user, db, now};

#[derive(Deserialize)]
struct NewEntryForm {
    title: String,
    content: String,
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
            (topcoat::view::Unescaped::new_unchecked(r#"const Editor = window.Tiptap.Editor;
const StarterKit = window.Tiptap.StarterKit;
const editor = new Editor({ element: document.querySelector('#editor'), extensions: [StarterKit], content: '' });
window.editor = editor;
document.querySelector('#entry-form').addEventListener('submit', () => {
  console.log('submit fired, html=', editor.getHTML());
  document.querySelector('#content-input').value = editor.getHTML();
});"#))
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

    let mut db = db(cx);
    let entry = Entry::all()
        .exec(&mut db)
        .await?
        .into_iter()
        .find(|e| e.id == id && e.user_id == user.id);

    let Some(entry) = entry else {
        return Ok(view! {
            <h1>"Not found"</h1>
            <p><a href=(href!(crate::journal::journal))>"Back"</a></p>
        }
        .boxed());
    };

    Ok(view! {
        <h1>(entry.title.clone())</h1>
        <div style="border:1px solid #eee; padding:1rem;">(entry.content.clone())</div>
        <p><a href=(href!(crate::journal::journal))>"Back"</a></p>
    }
    .boxed())
}
