use anyhow::{bail, Result};

pub mod queries;
pub mod sqlx_compat;

use sqlx_compat::{query, raw_sql, PgPool, PgPoolOptions, Row};

/// Schema version this build reads and writes. See migrations/001_schema.sql.
const SCHEMA_VERSION: i32 = 2;

pub async fn create_pool(database_url: &str, max_connections: u32) -> Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(database_url)
        .await?;

    // A database from the old (v1) layout has the generic `events` log and
    // the append-only inbox/campaign tables. Its accounts are also 20-byte
    // Ethereum-style addresses from before the post-quantum chain reset, so
    // the data can't be carried over: refuse to start rather than mix the two.
    let legacy = query("SELECT to_regclass('public.events') IS NOT NULL AS legacy")
        .fetch_one(&pool)
        .await?
        .try_get::<bool, _>("legacy")?;
    if legacy {
        bail!(
            "This database uses the old indexer layout (v1). The chain was reset for \
             post-quantum accounts, so its data can't be reused. Point DATABASE_URL at an \
             empty database, or drop and recreate this one, then start the indexer again \
             to re-sync from genesis."
        );
    }

    // Idempotent (CREATE ... IF NOT EXISTS), so it's applied on every start.
    raw_sql(include_str!("../../migrations/001_schema.sql")).execute(&pool).await?;

    let version: i32 = query("SELECT version FROM schema_meta WHERE id = 1")
        .fetch_one(&pool)
        .await?
        .try_get("version")?;
    if version != SCHEMA_VERSION {
        bail!("Database schema version is {version}, this indexer expects {SCHEMA_VERSION}");
    }

    tracing::info!("Database pool created (schema v{SCHEMA_VERSION})");
    Ok(pool)
}
