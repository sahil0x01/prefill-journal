use topcoat::{
    Result,
    context::Cx,
    router::page,
    view::{View, view},
};

#[page]
pub async fn page(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <main class="mx-auto max-w-md px-4 py-16">
            <h1 class="text-3xl font-semibold tracking-tight">"Create account"</h1>
            <form action="/api/auth/signup" method="post" class="mt-6 flex flex-col gap-4">
                <label class="flex flex-col gap-1">
                    <span class="font-mono text-xs uppercase text-subtle">"Email"</span>
                    <input name="email" type="email" required="" class="pixel-inset h-10.5 bg-background px-3 text-sm">
                </label>
                <label class="flex flex-col gap-1">
                    <span class="font-mono text-xs uppercase text-subtle">"Password (min 8 chars)"</span>
                    <input name="password" type="password" required="" minlength="8" class="pixel-inset h-10.5 bg-background px-3 text-sm">
                </label>
                <button type="submit" class="pixel pressable h-10.5 w-fit bg-accent px-5 text-sm font-medium text-accent-foreground">
                    "Create account"
                </button>
            </form>
            <p class="mt-4 text-sm">
                "Already have an account? "
                <a href="/login" class="underline">"Sign in"</a>
            </p>
        </main>
    })
}
