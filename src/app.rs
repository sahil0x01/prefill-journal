mod api;
mod journal;
mod login;
mod signup;

use topcoat::{
    Result,
    asset::{AssetBundle, RouterBuilderAssetExt},
    context::Cx,
    cookie::CookieLayer,
    font::{Font, fontsource::fontsource_font},
    router::{
        RouterBuilder, RouterBuilderDirectoryExt, RouterBuilderDiscoverExt, Slot, href, layout,
        module_router, page,
    },
    runtime::RuntimeLayer,
    session::SessionLifetime,
    tailwind,
    view::{View, view},
};

use crate::components::button::{ButtonSize, ButtonVariant, button_variants};
use crate::components::card::{card, card_content, card_description, card_header, card_title};

/// The Geist font family, loaded from Fontsource.
const GEIST: Font = fontsource_font!(GEIST, weight: [400, 700], style: Normal);

/// Builds the application's router.
pub fn router() -> RouterBuilder {
    module_router!()
        .discover()
        .assets(AssetBundle::load().unwrap())
        .public_dir("./public")
        .layer(CookieLayer::new())
        .layer(RuntimeLayer::new())
        .with(SessionLifetime(std::time::Duration::from_secs(
            60 * 60 * 24 * 30,
        )))
}

#[layout]
async fn root(cx: &Cx, slot: Slot<'_>) -> Result<impl View> {
    Ok(view! {
        <!DOCTYPE html>
        <html lang="en" data-theme="light">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <title>"prefill-journal"</title>
                <script>
                    "(function(){try{var t=localStorage.getItem('theme');if(t!=='light'&&t!=='dark'){t=matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'}document.documentElement.setAttribute('data-theme',t)}catch(e){}})()"
                </script>
                <link rel="stylesheet" href=(tailwind::stylesheet!())>
                topcoat::font::link(font: GEIST)
                topcoat::runtime::script()
                topcoat::dev::script()
            </head>
            <body class="min-h-full flex flex-col">(slot)</body>
        </html>
    })
}

#[page]
async fn home(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <main class="mx-auto max-w-2xl px-4 py-16">
            card(
                card_header(
                    card_title("prefill-journal")
                    card_description("An open source, end-to-end encrypted journaling web app.")
                )
                card_content(
                    <div class="flex flex-wrap gap-3">
                        <a
                            class=(button_variants(ButtonVariant::Primary, ButtonSize::Md))
                            href=(href!(journal::page))
                        >
                            "Open your journal"
                        </a>
                        <a
                            class=(button_variants(ButtonVariant::Outline, ButtonSize::Md))
                            href=(href!(login::page))
                        >
                            "Sign in"
                        </a>
                    </div>
                )
            )
        </main>
    })
}
