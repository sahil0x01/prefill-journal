mod app;
mod components;
mod db;
mod features;

#[tokio::main]
async fn main() {
    let db = db::connect().await.unwrap();

    topcoat::start(app::router().with(db).build())
        .await
        .unwrap();
}
