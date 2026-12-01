use topcoat::{
    Result,
    context::Cx,
    router::{error::RouterErrorExt, href, page},
    view::{View, view},
};

#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    let _user = crate::features::user::current_user(cx)
        .await?
        .ok_or_redirect(href!(crate::app::login::page).resolve(cx))?;
    Ok(view! {
        <main class="mx-auto max-w-3xl px-4 py-10">
            <header class="mb-8 flex items-center justify-between">
                <h1 class="text-3xl font-semibold tracking-tight">"Journal"</h1>
                <form action="/api/auth/logout" method="post">
                    <button type="submit" class="text-sm text-muted underline">"Sign out"</button>
                </form>
            </header>

            <section class="pixel flex flex-col gap-4 bg-surface p-6 [--drop:6px]">
                <h2 class="text-xl font-semibold tracking-tight">"New entry"</h2>
                <label class="flex flex-col gap-1">
                    <span class="font-mono text-xs uppercase text-subtle">"Title"</span>
                    <input id="entry-title" type="text" class="pixel-inset h-10.5 bg-background px-3 text-sm" placeholder="Title (encrypted)">
                </label>
                <label class="flex flex-col gap-1">
                    <span class="font-mono text-xs uppercase text-subtle">"Body"</span>
                    <div id="entry-editor" class="pixel-inset min-h-40 bg-background px-3 py-2 text-sm"></div>
                </label>
                <label class="flex flex-col gap-1">
                    <span class="font-mono text-xs uppercase text-subtle">"Passphrase"</span>
                    <input id="entry-pass" type="password" class="pixel-inset h-10.5 bg-background px-3 text-sm" placeholder="Never sent to the server">
                </label>
                <button id="entry-save" class="pixel pressable h-10.5 w-fit bg-accent px-5 text-sm font-medium text-accent-foreground" type="button">
                    "Encrypt and save"
                </button>
                <p id="entry-status" class="text-sm text-muted"></p>
            </section>

            <section class="mt-8 flex flex-col gap-4">
                <div class="flex items-center justify-between">
                    <h2 class="text-xl font-semibold tracking-tight">"Your entries"</h2>
                    <input id="unlock-pass" type="password" class="pixel-inset h-9 w-48 bg-background px-3 text-sm" placeholder="Passphrase to unlock">
                </div>
                <div id="entries" class="flex flex-col gap-3"></div>
            </section>
        </main>
        <script src="/journal.js"></script>
    })
}
