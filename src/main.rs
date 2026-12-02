use topcoat::{Result, context::Cx, router::{module_router, page}, view::{View, view}};

#[tokio::main]
async fn main() {
    topcoat::start(module_router!().build()).await.unwrap();
}

#[page]
async fn home(cx: &Cx) -> Result<impl View> {
    Ok(view! {
        <!DOCTYPE html>
        <html>
            <head><title>"Prefill Journal"</title> topcoat::dev::script()</head>
            <body><h1>"Prefill Journal"</h1></body>
        </html>
    })
}
