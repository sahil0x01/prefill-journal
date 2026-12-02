//! The database connection.

use toasty::Db;
use topcoat::context::{Cx, context};

/// Opens the database with every model in the application.
///
/// The URL comes from `DATABASE_URL` (Postgres in production) and defaults to a
/// local SQLite file for development.
pub async fn connect() -> toasty::Result<Db> {
    let database_url =
        std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite:data.db".to_owned());
    Db::builder()
        .models(toasty::models!(crate::*))
        .connect(&database_url)
        .await
}

/// Clones the database handle stored in the context. The clone uses the same
/// connection pool, so it is cheap to create.
pub fn db(cx: &Cx) -> Db {
    context::<Db>(cx).clone()
}
