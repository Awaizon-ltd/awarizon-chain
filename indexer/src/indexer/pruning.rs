//! Keeps the rolling-window tables bounded. Only data the node can always
//! serve again is pruned: block rows (and, if configured, the transaction
//! index). Transfers, deliveries, campaigns, swaps, NFT and token activity,
//! and every state/rollup table are permanent and never touched here.
//!
//! Runs as an independent background loop so a slow prune never blocks
//! block ingestion or the API.

use crate::db::queries;
use crate::db::sqlx_compat::PgPool;

/// Rows deleted per statement, so each delete holds its locks briefly.
const BATCH: i64 = 10_000;

pub async fn run_pruning_loop(pool: PgPool, retain_blocks: u64, retain_tx_blocks: u64, interval_secs: u64) {
    if retain_blocks == 0 && retain_tx_blocks == 0 {
        tracing::info!("Pruning disabled (RETAIN_BLOCKS=0, RETAIN_TX_BLOCKS=0): keeping everything");
        return;
    }

    let describe = |n: u64| if n == 0 { "forever".to_string() } else { format!("{n} blocks") };
    tracing::info!(
        "Retention: block rows {}, transaction index {}; checking every {}s",
        describe(retain_blocks),
        describe(retain_tx_blocks),
        interval_secs
    );

    let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(interval_secs));
    loop {
        interval.tick().await;

        let latest = match queries::get_latest_block(&pool).await {
            Ok(Some(latest)) => latest,
            Ok(None) => continue,
            Err(e) => {
                tracing::error!("Failed to read sync position for pruning: {}", e);
                continue;
            }
        };

        for (table, retain) in [("blocks", retain_blocks), ("transactions", retain_tx_blocks)] {
            if retain == 0 {
                continue;
            }
            let before = latest - retain as i64;
            if before <= 0 {
                continue;
            }
            match queries::prune_table_before(&pool, table, before, BATCH).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("Pruned {} rows from {} (before #{})", n, table, before),
                Err(e) => tracing::error!("Pruning {} failed: {}", table, e),
            }
        }
    }
}
