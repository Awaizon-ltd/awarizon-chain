use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    /// WebSocket URL of the Awarizon node.
    pub node_url: String,

    /// PostgreSQL connection string.
    pub database_url: String,

    /// API port.
    pub port: u16,

    /// How many blocks to process per batch during historical sync.
    pub batch_size: u64,

    /// Delay between batches in ms. 0 = maximum speed for initial sync.
    pub batch_delay_ms: u64,

    /// Maximum Postgres connections.
    pub db_pool_size: u32,

    /// Redis connection string (caching + pub/sub notifications).
    pub redis_url: String,

    /// Block number to begin syncing from when the indexer state is fresh
    /// (last_indexed_block == 0). Ignored once the indexer has real
    /// progress, so it never rewinds an already-running sync. 0 = disabled
    /// (sync from genesis, the historical default).
    pub start_block: u64,

    /// How many recent blocks keep a row in `blocks` (the explorer's latest
    /// blocks list). Older headers are read from the node. Only block rows
    /// are pruned by this; transfers, deliveries, campaigns and the rest of
    /// the history are kept forever. 0 = keep every block row.
    /// Default: 864_000 (30 days at 3-second blocks).
    /// Env: RETAIN_BLOCKS (PRUNE_RETENTION_BLOCKS is accepted as an alias).
    pub retain_blocks: u64,

    /// How many recent blocks keep their user transactions in the
    /// `transactions` index (look-up by hash and by sender). 0 = forever.
    /// Default: 0. Env: RETAIN_TX_BLOCKS.
    pub retain_tx_blocks: u64,

    /// How often the pruning loop runs, in seconds. Default: 3600 (1 hour).
    pub prune_interval_secs: u64,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        dotenv::dotenv().ok();

        Ok(Self {
            node_url: env::var("NODE_URL").unwrap_or_else(|_| "ws://127.0.0.1:9944".to_string()),
            database_url: env::var("DATABASE_URL").expect("DATABASE_URL must be set"),
            port: env::var("PORT").unwrap_or_else(|_| "3036".to_string()).parse()?,
            batch_size: env::var("BATCH_SIZE").unwrap_or_else(|_| "10".to_string()).parse()?,
            batch_delay_ms: env::var("BATCH_DELAY_MS").unwrap_or_else(|_| "0".to_string()).parse()?,
            db_pool_size: env::var("DB_POOL_SIZE").unwrap_or_else(|_| "10".to_string()).parse()?,
            redis_url: env::var("REDIS_URL").expect("REDIS_URL must be set"),
            start_block: env::var("START_BLOCK").unwrap_or_else(|_| "0".to_string()).parse()?,
            retain_blocks: env::var("RETAIN_BLOCKS")
                .or_else(|_| env::var("PRUNE_RETENTION_BLOCKS"))
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(864_000),
            retain_tx_blocks: env::var("RETAIN_TX_BLOCKS").ok().and_then(|v| v.parse().ok()).unwrap_or(0),
            prune_interval_secs: env::var("PRUNE_INTERVAL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3600),
        })
    }
}
