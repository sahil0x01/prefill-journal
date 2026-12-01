//! The database connection (PostgreSQL via sqlx).

use sqlx::PgPool;
use topcoat::context::{Cx, context};

/// Opens the database pool and runs migrations.
pub async fn connect() -> sqlx::Result<PgPool> {
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:postgres@localhost:5432/journal".to_owned());
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(5)
        .statement_cache_capacity(0)
        .connect(&url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

/// Clones the pool stored in the context.
pub fn pool(cx: &Cx) -> PgPool {
    context::<PgPool>(cx).clone()
}