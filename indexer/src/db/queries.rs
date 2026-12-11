use super::sqlx_compat::{query, types::BigDecimal, PgPool, Row};
use anyhow::Result;
use serde_json::Value;
use std::str::FromStr;

fn planck_to_decimal(amount: u128) -> BigDecimal {
    BigDecimal::from_str(&amount.to_string()).expect("u128 always parses as BigDecimal")
}

/// Hashes arrive as "0x…" hex and are stored as raw 32-byte BYTEA (half
/// the size of the text form). Read them back with the `hex0x()` SQL
/// function defined in the schema.
fn hash_bytes(hex_hash: Option<&str>) -> Option<Vec<u8>> {
    hex_hash.and_then(|h| hex::decode(h.trim_start_matches("0x")).ok())
}

// ── Sync state ────────────────────────────────────────────────────

pub async fn get_last_indexed_block(pool: &PgPool) -> Result<i64> {
    let row = query("SELECT last_indexed_block FROM indexer_state WHERE id = 1")
        .fetch_one(pool)
        .await?;
    Ok(row.try_get("last_indexed_block")?)
}

pub async fn update_last_indexed_block(pool: &PgPool, block_number: i64, block_hash: &str) -> Result<()> {
    query(
        "UPDATE indexer_state SET last_indexed_block = $1, last_indexed_hash = $2, updated_at = NOW() WHERE id = 1",
    )
    .bind(block_number)
    .bind(block_hash)
    .execute(pool)
    .await?;
    Ok(())
}

// ── Block / transaction ingestion ────────────────────────────────

/// What one block adds to the day's totals. Counted while the block is
/// processed, written in the same statement as the block row.
#[derive(Default, Debug, Clone)]
pub struct BlockTally {
    pub transactions: i32,
    pub failed_transactions: i32,
    pub transfers: i32,
    pub transfer_volume: u128,
    pub new_accounts: i32,
    pub deliveries: i32,
    pub engagements: i32,
    pub rewards_claimed: u128,
    pub swaps: i32,
}

/// Inserts the block and adds its tally to `daily_stats` in one statement.
/// The daily totals only move when the block row is new, so re-processing a
/// block after a crash or restart never double-counts. Returns whether the
/// block was new.
#[allow(clippy::too_many_arguments)]
pub async fn insert_block(
    pool: &PgPool,
    block_number: i64,
    block_hash: &str,
    extrinsic_count: i32,
    event_count: i32,
    timestamp_ms: Option<i64>,
    tally: &BlockTally,
) -> Result<bool> {
    let row = query(
        "WITH ins AS (
           INSERT INTO blocks (block_number, block_hash, timestamp_ms, extrinsic_count, event_count, tx_count)
           VALUES ($1, $2, $3, $4, $5, $6)
           ON CONFLICT (block_number) DO NOTHING
           RETURNING timestamp_ms
         ), day AS (
           INSERT INTO daily_stats (
             day, blocks, transactions, failed_transactions, transfers, transfer_volume,
             new_accounts, deliveries, engagements, rewards_claimed, swaps
           )
           SELECT (to_timestamp(COALESCE(timestamp_ms, 0) / 1000.0) AT TIME ZONE 'UTC')::date,
                  1, $6, $7, $8, $9, $10, $11, $12, $13, $14
           FROM ins
           ON CONFLICT (day) DO UPDATE SET
             blocks              = daily_stats.blocks + 1,
             transactions        = daily_stats.transactions + EXCLUDED.transactions,
             failed_transactions = daily_stats.failed_transactions + EXCLUDED.failed_transactions,
             transfers           = daily_stats.transfers + EXCLUDED.transfers,
             transfer_volume     = daily_stats.transfer_volume + EXCLUDED.transfer_volume,
             new_accounts        = daily_stats.new_accounts + EXCLUDED.new_accounts,
             deliveries          = daily_stats.deliveries + EXCLUDED.deliveries,
             engagements         = daily_stats.engagements + EXCLUDED.engagements,
             rewards_claimed     = daily_stats.rewards_claimed + EXCLUDED.rewards_claimed,
             swaps               = daily_stats.swaps + EXCLUDED.swaps
           RETURNING 1
         )
         SELECT EXISTS (SELECT 1 FROM ins) AS inserted",
    )
    .bind(block_number)
    .bind(hash_bytes(Some(block_hash)))
    .bind(timestamp_ms)
    .bind(extrinsic_count)
    .bind(event_count)
    .bind(tally.transactions)
    .bind(tally.failed_transactions)
    .bind(tally.transfers)
    .bind(planck_to_decimal(tally.transfer_volume))
    .bind(tally.new_accounts)
    .bind(tally.deliveries)
    .bind(tally.engagements)
    .bind(planck_to_decimal(tally.rewards_claimed))
    .bind(tally.swaps)
    .fetch_one(pool)
    .await?;
    Ok(row.try_get("inserted")?)
}

/// One signed (user) transaction. Inherents are not stored.
#[allow(clippy::too_many_arguments)]
pub async fn insert_transaction(
    pool: &PgPool,
    block_number: i64,
    extrinsic_index: i32,
    tx_hash: &str,
    signer: &str,
    call: &str,
    success: bool,
) -> Result<()> {
    query(
        "INSERT INTO transactions (block_number, extrinsic_index, tx_hash, signer, call, success)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (block_number, extrinsic_index) DO NOTHING",
    )
    .bind(block_number)
    .bind(extrinsic_index)
    .bind(hash_bytes(Some(tx_hash)))
    .bind(signer)
    .bind(call)
    .bind(success)
    .execute(pool)
    .await?;
    touch_accounts(pool, &[signer], block_number).await
}

/// Records that these addresses were active at `block_number`: adds unseen
/// ones to `accounts` and moves `last_active_block` forward for the rest.
pub async fn touch_accounts(pool: &PgPool, addresses: &[&str], block_number: i64) -> Result<()> {
    if addresses.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = addresses.iter().map(|a| a.to_string()).collect();
    query(
        "INSERT INTO accounts (address, first_seen_block, last_active_block)
         SELECT DISTINCT u.addr, $2::bigint, $2::bigint FROM unnest($1::text[]) AS u(addr)
         ON CONFLICT (address) DO UPDATE
           SET last_active_block = GREATEST(accounts.last_active_block, EXCLUDED.last_active_block)",
    )
    .bind(list)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_transaction_by_hash(pool: &PgPool, tx_hash: &str) -> Result<Option<Value>> {
    let Some(bytes) = hash_bytes(Some(tx_hash)) else { return Ok(None) };
    let row = query(
        "SELECT t.block_number, t.extrinsic_index, hex0x(t.tx_hash) AS tx_hash, t.signer, t.call,
                t.success, hex0x(b.block_hash) AS block_hash, b.timestamp_ms
         FROM transactions t
         LEFT JOIN blocks b ON b.block_number = t.block_number
         WHERE t.tx_hash = $1
         ORDER BY t.block_number DESC
         LIMIT 1",
    )
    .bind(bytes)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| {
        serde_json::json!({
            "hash": r.get::<String, _>("tx_hash"),
            "blockNumber": r.get::<i64, _>("block_number"),
            "blockHash": r.get::<Option<String>, _>("block_hash"),
            "index": r.get::<i32, _>("extrinsic_index"),
            "signer": r.get::<String, _>("signer"),
            "call": r.get::<String, _>("call"),
            "success": r.get::<bool, _>("success"),
            "timestamp": r.get::<Option<i64>, _>("timestamp_ms"),
        })
    }))
}

/// Transactions an address signed, newest first.
pub async fn get_transactions_by_signer(pool: &PgPool, signer: &str, limit: i64, offset: i64) -> Result<Value> {
    let rows = query(
        "SELECT block_number, extrinsic_index, hex0x(tx_hash) AS tx_hash, call, success
         FROM transactions
         WHERE signer = $1
         ORDER BY block_number DESC, extrinsic_index DESC
         LIMIT $2 OFFSET $3",
    )
    .bind(signer)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;
    Ok(serde_json::json!({
        "signer": signer,
        "transactions": rows.iter().map(|r| serde_json::json!({
            "hash": r.get::<String, _>("tx_hash"),
            "blockNumber": r.get::<i64, _>("block_number"),
            "index": r.get::<i32, _>("extrinsic_index"),
            "call": r.get::<String, _>("call"),
            "success": r.get::<bool, _>("success"),
        })).collect::<Vec<_>>(),
        "limit": limit,
        "offset": offset,
    }))
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_transfer(
    pool: &PgPool,
    block_number: i64,
    event_index: i32,
    extrinsic_hash: Option<&str>,
    from_address: &str,
    to_address: &str,
    amount_planck: u128,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    query(
        "INSERT INTO transfers (
           block_number, event_index, extrinsic_hash, from_address, to_address, amount_planck, timestamp_ms
         ) VALUES ($1,$2,$3,$4,$5,$6,$7)
         ON CONFLICT (block_number, event_index) DO NOTHING",
    )
    .bind(block_number)
    .bind(event_index)
    .bind(hash_bytes(extrinsic_hash))
    .bind(from_address)
    .bind(to_address)
    .bind(planck_to_decimal(amount_planck))
    .bind(timestamp_ms)
    .execute(pool)
    .await?;
    touch_accounts(pool, &[from_address, to_address], block_number).await
}

// ── Domain event ingestion ────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub async fn insert_identity_event(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_type: &str,
    account: &str,
    riz_name: Option<&str>,
    new_score: Option<i32>,
    transferred_from: Option<&str>,
    transferred_to: Option<&str>,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    query(
        "INSERT INTO identity_events (
           block_number, extrinsic_hash, event_type, account, riz_name,
           new_score, transferred_from, transferred_to, timestamp_ms
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(block_number)
    .bind(hash_bytes(extrinsic_hash))
    .bind(event_type)
    .bind(account)
    .bind(riz_name)
    .bind(new_score)
    .bind(transferred_from)
    .bind(transferred_to)
    .bind(timestamp_ms)
    .execute(pool)
    .await?;
    touch_accounts(pool, &[account], block_number).await
}

// ── Inbox and campaigns ───────────────────────────────────────────
//
// One `inbox_records` row per delivered app and one `campaigns` row per
// campaign. Each inbox step fills in its own columns on the record and bumps
// the campaign's counter in the same statement. A step is only counted the
// first time it is seen, so re-processing a block never double-counts.

/// Records one inbox step for `record_id`. `event_type` is 'delivered',
/// 'dismissed', 'engaged' or 'claimed'. Only 'delivered' carries the
/// campaign; later steps find it through the record.
#[allow(clippy::too_many_arguments)]
pub async fn insert_inbox_event(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_type: &str,
    wallet: &str,
    record_id: &str,
    campaign_id: Option<&str>,
    reward_planck: Option<u128>,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    if event_type == "delivered" {
        query(
            "WITH up AS (
               INSERT INTO inbox_records (record_id, wallet, campaign_id, delivered_block, delivered_ts, delivered_tx)
               VALUES ($1, $2, $3, $4, $5, $6)
               ON CONFLICT (record_id) DO UPDATE SET
                 campaign_id     = COALESCE(inbox_records.campaign_id, EXCLUDED.campaign_id),
                 delivered_block = EXCLUDED.delivered_block,
                 delivered_ts    = EXCLUDED.delivered_ts,
                 delivered_tx    = EXCLUDED.delivered_tx
               WHERE inbox_records.delivered_block IS NULL
               RETURNING campaign_id
             )
             INSERT INTO campaigns (campaign_id, delivered)
             SELECT campaign_id, 1 FROM up WHERE campaign_id IS NOT NULL
             ON CONFLICT (campaign_id) DO UPDATE SET delivered = campaigns.delivered + 1",
        )
        .bind(record_id)
        .bind(wallet)
        .bind(campaign_id)
        .bind(block_number)
        .bind(timestamp_ms)
        .bind(hash_bytes(extrinsic_hash))
        .execute(pool)
        .await?;
        return touch_accounts(pool, &[wallet], block_number).await;
    }

    // The column names differ per step but are fixed strings, never input.
    let (block_col, ts_col, counter) = match event_type {
        "dismissed" => ("dismissed_block", "dismissed_ts", "dismissed"),
        "engaged" => ("engaged_block", "engaged_ts", "engaged"),
        "claimed" => ("claimed_block", "claimed_ts", "claimed"),
        other => anyhow::bail!("unknown inbox event type {other}"),
    };
    let sql = format!(
        "WITH up AS (
           INSERT INTO inbox_records (record_id, wallet, {block_col}, {ts_col}, reward_planck)
           VALUES ($1, $2, $3, $4, $5)
           ON CONFLICT (record_id) DO UPDATE SET
             {block_col}   = EXCLUDED.{block_col},
             {ts_col}      = EXCLUDED.{ts_col},
             reward_planck = COALESCE(EXCLUDED.reward_planck, inbox_records.reward_planck)
           WHERE inbox_records.{block_col} IS NULL
           RETURNING campaign_id, reward_planck
         )
         INSERT INTO campaigns (campaign_id, {counter}, rewards_planck)
         SELECT campaign_id, 1, COALESCE(reward_planck, 0) FROM up WHERE campaign_id IS NOT NULL
         ON CONFLICT (campaign_id) DO UPDATE SET
           {counter}      = campaigns.{counter} + 1,
           rewards_planck = campaigns.rewards_planck + EXCLUDED.rewards_planck"
    );
    // Only a claim carries a reward; for the other steps it stays NULL.
    let reward = if event_type == "claimed" { reward_planck.map(planck_to_decimal) } else { None };
    query(&sql)
        .bind(record_id)
        .bind(wallet)
        .bind(block_number)
        .bind(timestamp_ms)
        .bind(reward)
        .execute(pool)
        .await?;
    Ok(())
}

/// Records a campaign's creation ('created') or end ('terminated' |
/// 'expired').
pub async fn insert_campaign_event(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_type: &str,
    campaign_id: &str,
    developer: Option<&str>,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    let sql = if event_type == "created" {
        "INSERT INTO campaigns (campaign_id, developer, created_block, created_ts, created_tx)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (campaign_id) DO UPDATE SET
           developer     = COALESCE(EXCLUDED.developer, campaigns.developer),
           created_block = EXCLUDED.created_block,
           created_ts    = EXCLUDED.created_ts,
           created_tx    = EXCLUDED.created_tx"
    } else {
        "INSERT INTO campaigns (campaign_id, developer, ended_block, ended_ts, ended_tx, end_reason)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (campaign_id) DO UPDATE SET
           developer   = COALESCE(campaigns.developer, EXCLUDED.developer),
           ended_block = EXCLUDED.ended_block,
           ended_ts    = EXCLUDED.ended_ts,
           ended_tx    = EXCLUDED.ended_tx,
           end_reason  = EXCLUDED.end_reason"
    };
    let mut q = query(sql)
        .bind(campaign_id)
        .bind(developer)
        .bind(block_number)
        .bind(timestamp_ms)
        .bind(hash_bytes(extrinsic_hash));
    if event_type != "created" {
        q = q.bind(event_type);
    }
    q.execute(pool).await?;
    Ok(())
}

// ── Campaign / inbox read queries ─────────────────────────────────

/// A campaign's lifecycle as an event list: one 'created' entry and, once it
/// has ended, one 'terminated' or 'expired' entry.
const CAMPAIGN_EVENTS_CTE: &str = "
    WITH ev AS (
      SELECT created_block AS block_number, created_tx AS tx, 'created' AS event_type,
             campaign_id, developer, created_ts AS ts
      FROM campaigns WHERE created_block IS NOT NULL
      UNION ALL
      SELECT ended_block, ended_tx, end_reason, campaign_id, developer, ended_ts
      FROM campaigns WHERE ended_block IS NOT NULL
    )";

pub async fn get_campaign_events(
    pool: &PgPool,
    developer: Option<&str>,
    event_type: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Value> {
    let rows = query(&format!(
        "{CAMPAIGN_EVENTS_CTE}
         SELECT block_number, hex0x(tx) AS extrinsic_hash, event_type, campaign_id, developer, ts
         FROM ev
         WHERE ($1::text IS NULL OR developer = $1)
           AND ($2::text IS NULL OR event_type = $2)
         ORDER BY block_number DESC
         LIMIT $3 OFFSET $4"
    ))
    .bind(developer)
    .bind(event_type)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    let total: i64 = query(&format!(
        "{CAMPAIGN_EVENTS_CTE}
         SELECT COUNT(*) AS count FROM ev
         WHERE ($1::text IS NULL OR developer = $1)
           AND ($2::text IS NULL OR event_type = $2)"
    ))
    .bind(developer)
    .bind(event_type)
    .fetch_one(pool)
    .await?
    .try_get("count")?;

    Ok(serde_json::json!({
        "events": rows.iter().map(|r| serde_json::json!({
            "blockNumber": r.get::<i64, _>("block_number"),
            "extrinsicHash": r.get::<Option<String>, _>("extrinsic_hash"),
            "eventType": r.get::<String, _>("event_type"),
            "campaignId": r.get::<String, _>("campaign_id"),
            "developer": r.get::<Option<String>, _>("developer"),
            "timestamp": r.get::<Option<i64>, _>("ts"),
        })).collect::<Vec<_>>(),
        "total": total,
        "limit": limit,
        "offset": offset,
    }))
}

/// Each inbox record unrolled into its steps, so the API keeps returning a
/// flat event list.
const INBOX_EVENTS_FROM: &str = "
    FROM inbox_records r
    CROSS JOIN LATERAL (VALUES
      ('delivered', r.delivered_block, r.delivered_ts),
      ('dismissed', r.dismissed_block, r.dismissed_ts),
      ('engaged',   r.engaged_block,   r.engaged_ts),
      ('claimed',   r.claimed_block,   r.claimed_ts)
    ) AS s(event_type, block_number, ts)
    WHERE s.block_number IS NOT NULL
      AND ($1::text IS NULL OR r.wallet = $1)
      AND ($2::text IS NULL OR r.campaign_id = $2)
      AND ($3::text IS NULL OR s.event_type = $3)";

pub async fn get_inbox_events(
    pool: &PgPool,
    wallet: Option<&str>,
    campaign_id: Option<&str>,
    event_type: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Value> {
    let rows = query(&format!(
        "SELECT s.block_number, s.event_type, s.ts, r.record_id, r.wallet, r.campaign_id,
                CASE WHEN s.event_type = 'delivered' THEN hex0x(r.delivered_tx) END AS extrinsic_hash,
                CASE WHEN s.event_type = 'claimed' THEN r.reward_planck::TEXT END AS reward_planck
         {INBOX_EVENTS_FROM}
         ORDER BY s.block_number DESC
         LIMIT $4 OFFSET $5"
    ))
    .bind(wallet)
    .bind(campaign_id)
    .bind(event_type)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    let total: i64 = query(&format!("SELECT COUNT(*) AS count {INBOX_EVENTS_FROM}"))
        .bind(wallet)
        .bind(campaign_id)
        .bind(event_type)
        .fetch_one(pool)
        .await?
        .try_get("count")?;

    Ok(serde_json::json!({
        "events": rows.iter().map(|r| serde_json::json!({
            "blockNumber": r.get::<i64, _>("block_number"),
            "extrinsicHash": r.get::<Option<String>, _>("extrinsic_hash"),
            "eventType": r.get::<String, _>("event_type"),
            "recordId": r.get::<String, _>("record_id"),
            "wallet": r.get::<String, _>("wallet"),
            "campaignId": r.get::<Option<String>, _>("campaign_id"),
            "rewardPlanck": r.get::<Option<String>, _>("reward_planck"),
            "timestamp": r.get::<Option<i64>, _>("ts"),
        })).collect::<Vec<_>>(),
        "total": total,
        "limit": limit,
        "offset": offset,
    }))
}

/// Candidate wallets for campaign targeting: every address the indexer has
/// seen, with the block it first appeared in (a wallet-age proxy) and the
/// campaigns it engaged with (resolved to categories on the portal side).
pub async fn get_wallet_candidates(pool: &PgPool, limit: i64, offset: i64) -> Result<Value> {
    let rows = query(
        "SELECT a.address, a.first_seen_block,
                COALESCE((
                  SELECT array_agg(DISTINCT r.campaign_id)
                  FROM inbox_records r
                  WHERE r.wallet = a.address AND r.engaged_block IS NOT NULL AND r.campaign_id IS NOT NULL
                ), ARRAY[]::text[]) AS engaged_campaign_ids
         FROM accounts a
         ORDER BY a.address
         LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    let total: i64 = query("SELECT COUNT(*) AS count FROM accounts")
        .fetch_one(pool)
        .await?
        .try_get("count")?;

    Ok(serde_json::json!({
        "wallets": rows.iter().map(|r| serde_json::json!({
            "address": r.get::<String, _>("address"),
            "firstSeenBlock": r.get::<i64, _>("first_seen_block"),
            "engagedCampaignIds": r.get::<Vec<String>, _>("engaged_campaign_ids"),
        })).collect::<Vec<_>>(),
        "total": total,
        "limit": limit,
        "offset": offset,
    }))
}

/// Campaign summary for a developer, from the per-campaign counters.
pub async fn get_campaign_stats(pool: &PgPool, developer: &str) -> Result<Value> {
    let row = query(
        "SELECT COUNT(*) FILTER (WHERE created_block IS NOT NULL) AS campaigns,
                COALESCE(SUM(delivered), 0)::BIGINT AS delivered,
                COALESCE(SUM(engaged), 0)::BIGINT AS engaged
         FROM campaigns WHERE developer = $1",
    )
    .bind(developer)
    .fetch_one(pool)
    .await?;
    let campaign_count: i64 = row.try_get("campaigns")?;
    let delivery_count: i64 = row.try_get("delivered")?;
    let engagement_count: i64 = row.try_get("engaged")?;

    let engagement_rate = if delivery_count > 0 {
        (engagement_count as f64 / delivery_count as f64 * 100.0).round() / 100.0
    } else {
        0.0
    };

    Ok(serde_json::json!({
        "developer": developer,
        "totalCampaigns": campaign_count,
        "totalDeliveries": delivery_count,
        "totalEngagements": engagement_count,
        "engagementRate": engagement_rate,
    }))
}

/// Substring search over campaign_id/developer, with delivery/engagement
/// counts. Category isn't filterable here: it lives in off-chain manifest
/// data, not on the campaign.
pub async fn search_campaigns(pool: &PgPool, search_query: &str, developer: Option<&str>, limit: i64) -> Result<Value> {
    let pattern = format!("%{}%", search_query.to_lowercase());

    let rows = query(
        "SELECT campaign_id, developer, created_block, created_ts, delivered, engaged
         FROM campaigns
         WHERE created_block IS NOT NULL
           AND (LOWER(campaign_id) LIKE $1 OR LOWER(developer) LIKE $1)
           AND ($2::text IS NULL OR developer = $2)
         ORDER BY delivered DESC
         LIMIT $3",
    )
    .bind(&pattern)
    .bind(developer)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let results: Vec<Value> = rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "campaignId": r.get::<String, _>("campaign_id"),
                "developer": r.get::<Option<String>, _>("developer"),
                "blockNumber": r.get::<i64, _>("created_block"),
                "deliveries": r.get::<i32, _>("delivered") as i64,
                "engagements": r.get::<i32, _>("engaged") as i64,
                "timestamp": r.get::<Option<i64>, _>("created_ts"),
            })
        })
        .collect();

    Ok(serde_json::json!({
        "results": results,
        "query": search_query,
        "total": rows.len(),
    }))
}

// ── DEX event ingestion (pallet_awarizon_dex) ─────────────────────

#[allow(clippy::too_many_arguments)]
pub async fn upsert_dex_pool_created(
    pool: &PgPool,
    asset_a: &str,
    asset_b: &str,
    lp_asset_id: i32,
    reserve_a: u128,
    reserve_b: u128,
    creator: &str,
    block_number: i64,
) -> Result<()> {
    query(
        "INSERT INTO dex_pools (
           asset_a, asset_b, lp_asset_id, reserve_a, reserve_b,
           lp_total_supply, creator, created_block, last_updated_block
         ) VALUES ($1,$2,$3,$4,$5,0,$6,$7,$7)
         ON CONFLICT (asset_a, asset_b) DO UPDATE SET
           reserve_a = EXCLUDED.reserve_a,
           reserve_b = EXCLUDED.reserve_b,
           last_updated_block = EXCLUDED.last_updated_block",
    )
    .bind(asset_a)
    .bind(asset_b)
    .bind(lp_asset_id)
    .bind(planck_to_decimal(reserve_a))
    .bind(planck_to_decimal(reserve_b))
    .bind(creator)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// Updates a pool's reserves/LP supply after LiquidityAdded or LiquidityRemoved.
/// A no-op if the pool row doesn't exist yet (shouldn't happen — PoolCreated
/// always precedes these — but a partially-synced range shouldn't panic).
pub async fn update_dex_pool_liquidity(
    pool: &PgPool,
    asset_a: &str,
    asset_b: &str,
    reserve_a: u128,
    reserve_b: u128,
    lp_total_supply: u128,
    block_number: i64,
) -> Result<()> {
    query(
        "UPDATE dex_pools SET
           reserve_a = $3, reserve_b = $4, lp_total_supply = $5, last_updated_block = $6
         WHERE asset_a = $1 AND asset_b = $2",
    )
    .bind(asset_a)
    .bind(asset_b)
    .bind(planck_to_decimal(reserve_a))
    .bind(planck_to_decimal(reserve_b))
    .bind(planck_to_decimal(lp_total_supply))
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_dex_liquidity_event(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_index: i32,
    event_type: &str,
    asset_a: &str,
    asset_b: &str,
    provider: &str,
    amount_a: u128,
    amount_b: u128,
    lp_amount: u128,
    reserve_a: u128,
    reserve_b: u128,
    lp_total_supply: u128,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    query(
        "INSERT INTO dex_liquidity_events (
           block_number, extrinsic_hash, event_index, event_type,
           asset_a, asset_b, provider, amount_a, amount_b, lp_amount,
           reserve_a, reserve_b, lp_total_supply, timestamp_ms
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         ON CONFLICT (block_number, event_index) DO NOTHING",
    )
    .bind(block_number)
    .bind(hash_bytes(extrinsic_hash))
    .bind(event_index)
    .bind(event_type)
    .bind(asset_a)
    .bind(asset_b)
    .bind(provider)
    .bind(planck_to_decimal(amount_a))
    .bind(planck_to_decimal(amount_b))
    .bind(planck_to_decimal(lp_amount))
    .bind(planck_to_decimal(reserve_a))
    .bind(planck_to_decimal(reserve_b))
    .bind(planck_to_decimal(lp_total_supply))
    .bind(timestamp_ms)
    .execute(pool)
    .await?;
    Ok(())
}

/// Updates a pool's reserves/volume/fees after a direct (single-hop) Swapped event.
/// Multi-hop swaps have no per-pool equivalent — see `route_dex`'s `MultiHopSwapped`
/// arm for why — so this is never called for those.
#[allow(clippy::too_many_arguments)]
pub async fn update_dex_pool_after_swap(
    pool: &PgPool,
    asset_a: &str,
    asset_b: &str,
    reserve_a: u128,
    reserve_b: u128,
    amount_in: u128,
    fee: u128,
    protocol_fee: u128,
    block_number: i64,
) -> Result<()> {
    query(
        "UPDATE dex_pools SET
           reserve_a = $3, reserve_b = $4,
           total_volume = total_volume + $5,
           total_fees = total_fees + $6,
           total_burned = total_burned + $7,
           last_updated_block = $8
         WHERE asset_a = $1 AND asset_b = $2",
    )
    .bind(asset_a)
    .bind(asset_b)
    .bind(planck_to_decimal(reserve_a))
    .bind(planck_to_decimal(reserve_b))
    .bind(planck_to_decimal(amount_in))
    .bind(planck_to_decimal(fee))
    .bind(planck_to_decimal(protocol_fee))
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// Records one swap — direct (all `Option` fields `Some`) or multi-hop (fee/reserve/
/// price breakdown unavailable, so `None`; see `route_dex`).
#[allow(clippy::too_many_arguments)]
pub async fn insert_dex_swap(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_index: i32,
    trader: &str,
    asset_in: &str,
    asset_out: &str,
    amount_in: u128,
    amount_out: u128,
    fee: Option<u128>,
    protocol_fee: Option<u128>,
    protocol_fee_burned: Option<bool>,
    reserve_a: Option<u128>,
    reserve_b: Option<u128>,
    price_a_per_b: Option<u128>,
    price_b_per_a: Option<u128>,
    is_multi_hop: bool,
    hop_path: Option<&str>,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    query(
        "INSERT INTO dex_swaps (
           block_number, extrinsic_hash, event_index,
           trader, asset_in, asset_out, amount_in, amount_out,
           fee, protocol_fee, protocol_fee_burned,
           reserve_a, reserve_b, price_a_per_b, price_b_per_a,
           is_multi_hop, hop_path, timestamp_ms
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)
         ON CONFLICT (block_number, event_index) DO NOTHING",
    )
    .bind(block_number)
    .bind(hash_bytes(extrinsic_hash))
    .bind(event_index)
    .bind(trader)
    .bind(asset_in)
    .bind(asset_out)
    .bind(planck_to_decimal(amount_in))
    .bind(planck_to_decimal(amount_out))
    .bind(fee.map(planck_to_decimal))
    .bind(protocol_fee.map(planck_to_decimal))
    .bind(protocol_fee_burned)
    .bind(reserve_a.map(planck_to_decimal))
    .bind(reserve_b.map(planck_to_decimal))
    .bind(price_a_per_b.map(planck_to_decimal))
    .bind(price_b_per_a.map(planck_to_decimal))
    .bind(is_multi_hop)
    .bind(hop_path)
    .bind(timestamp_ms)
    .execute(pool)
    .await?;
    Ok(())
}

/// Folds one price update into the pool's hourly candle. Skipped when the
/// block has no timestamp (only genesis).
pub async fn insert_dex_price_point(
    pool: &PgPool,
    block_number: i64,
    asset_a: &str,
    asset_b: &str,
    price_a_per_b: u128,
    price_b_per_a: u128,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    let Some(ts) = timestamp_ms else { return Ok(()) };
    let bucket_ms = ts - ts.rem_euclid(3_600_000);
    let a_per_b = planck_to_decimal(price_a_per_b);
    query(
        "INSERT INTO dex_price_candles (
           asset_a, asset_b, bucket_ms, open_a_per_b, high_a_per_b, low_a_per_b,
           close_a_per_b, close_b_per_a, first_block, last_block
         ) VALUES ($1, $2, $3, $4, $4, $4, $4, $5, $6, $6)
         ON CONFLICT (asset_a, asset_b, bucket_ms) DO UPDATE SET
           high_a_per_b  = GREATEST(dex_price_candles.high_a_per_b, EXCLUDED.high_a_per_b),
           low_a_per_b   = LEAST(dex_price_candles.low_a_per_b, EXCLUDED.low_a_per_b),
           close_a_per_b = CASE WHEN EXCLUDED.last_block >= dex_price_candles.last_block
                                THEN EXCLUDED.close_a_per_b ELSE dex_price_candles.close_a_per_b END,
           close_b_per_a = CASE WHEN EXCLUDED.last_block >= dex_price_candles.last_block
                                THEN EXCLUDED.close_b_per_a ELSE dex_price_candles.close_b_per_a END,
           last_block    = GREATEST(dex_price_candles.last_block, EXCLUDED.last_block),
           updates       = dex_price_candles.updates + 1",
    )
    .bind(asset_a)
    .bind(asset_b)
    .bind(bucket_ms)
    .bind(a_per_b)
    .bind(planck_to_decimal(price_b_per_a))
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_staking_event(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_type: &str,
    delegator: Option<&str>,
    validator: Option<&str>,
    amount_planck: Option<u128>,
    epoch: Option<i64>,
    commission: Option<i32>,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    query(
        "INSERT INTO staking_events (
           block_number, extrinsic_hash, event_type, delegator, validator,
           amount_planck, epoch, commission, timestamp_ms
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)",
    )
    .bind(block_number)
    .bind(hash_bytes(extrinsic_hash))
    .bind(event_type)
    .bind(delegator)
    .bind(validator)
    .bind(amount_planck.map(planck_to_decimal))
    .bind(epoch)
    .bind(commission)
    .bind(timestamp_ms)
    .execute(pool)
    .await?;
    Ok(())
}

// ── DEX read queries ──────────────────────────────────────────────

/// `pallet_awarizon_dex::types::PoolId::new` always sorts Native before any
/// Token(id), and Token(id) by ascending id — dex_pools rows are stored in
/// that same order. Path params can arrive in either order, so canonicalize
/// before looking a pool up by (asset_a, asset_b).
fn canonical_asset_pair(a: &str, b: &str) -> (String, String) {
    fn rank(s: &str) -> (u8, u32) {
        match s.strip_prefix("token:").and_then(|n| n.parse::<u32>().ok()) {
            Some(id) => (1, id),
            None => (0, 0), // "native"
        }
    }
    if rank(a) <= rank(b) { (a.to_string(), b.to_string()) } else { (b.to_string(), a.to_string()) }
}

fn dex_pool_row_to_json(r: &sqlx_postgres::PgRow) -> Value {
    serde_json::json!({
        "assetA": r.get::<String, _>("asset_a"),
        "assetB": r.get::<String, _>("asset_b"),
        "lpAssetId": r.get::<i32, _>("lp_asset_id"),
        "reserveA": r.get::<BigDecimal, _>("reserve_a").to_string(),
        "reserveB": r.get::<BigDecimal, _>("reserve_b").to_string(),
        "lpTotalSupply": r.get::<BigDecimal, _>("lp_total_supply").to_string(),
        "totalVolume": r.get::<BigDecimal, _>("total_volume").to_string(),
        "totalFees": r.get::<BigDecimal, _>("total_fees").to_string(),
        "totalBurned": r.get::<BigDecimal, _>("total_burned").to_string(),
        "creator": r.get::<Option<String>, _>("creator"),
        "createdBlock": r.get::<i64, _>("created_block"),
        "lastUpdatedBlock": r.get::<i64, _>("last_updated_block"),
    })
}

pub async fn get_dex_pools(pool: &PgPool) -> Result<Vec<Value>> {
    let rows = query("SELECT * FROM dex_pools ORDER BY created_block ASC, asset_a, asset_b").fetch_all(pool).await?;
    Ok(rows.iter().map(dex_pool_row_to_json).collect())
}

pub async fn get_dex_pool(pool: &PgPool, asset_a: &str, asset_b: &str) -> Result<Option<Value>> {
    let (a, b) = canonical_asset_pair(asset_a, asset_b);
    let row = query("SELECT * FROM dex_pools WHERE asset_a = $1 AND asset_b = $2")
        .bind(a)
        .bind(b)
        .fetch_optional(pool)
        .await?;
    Ok(row.as_ref().map(dex_pool_row_to_json))
}

pub async fn get_dex_swaps(
    pool: &PgPool,
    address: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Vec<Value>> {
    let rows = match address {
        Some(addr) => {
            query(
                r#"
                SELECT s.block_number, hex0x(b.block_hash) AS block_hash, hex0x(s.extrinsic_hash) AS extrinsic_hash, trader, asset_in, asset_out,
                       amount_in::TEXT as amount_in, amount_out::TEXT as amount_out,
                       fee::TEXT as fee, protocol_fee::TEXT as protocol_fee,
                       is_multi_hop, hop_path, s.timestamp_ms
                FROM dex_swaps s
                LEFT JOIN blocks b ON b.block_number = s.block_number
                WHERE trader = $1
                ORDER BY s.block_number DESC, s.event_index DESC
                LIMIT $2 OFFSET $3
                "#,
            )
            .bind(addr)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await?
        }
        None => {
            query(
                r#"
                SELECT s.block_number, hex0x(b.block_hash) AS block_hash, hex0x(s.extrinsic_hash) AS extrinsic_hash, trader, asset_in, asset_out,
                       amount_in::TEXT as amount_in, amount_out::TEXT as amount_out,
                       fee::TEXT as fee, protocol_fee::TEXT as protocol_fee,
                       is_multi_hop, hop_path, s.timestamp_ms
                FROM dex_swaps s
                LEFT JOIN blocks b ON b.block_number = s.block_number
                ORDER BY s.block_number DESC, s.event_index DESC
                LIMIT $1 OFFSET $2
                "#,
            )
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await?
        }
    };

    Ok(rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "blockNumber": r.get::<i64, _>("block_number"),
                "blockHash": r.get::<Option<String>, _>("block_hash"),
                "extrinsicHash": r.get::<Option<String>, _>("extrinsic_hash"),
                "trader": r.get::<String, _>("trader"),
                "assetIn": r.get::<String, _>("asset_in"),
                "assetOut": r.get::<String, _>("asset_out"),
                "amountIn": r.get::<String, _>("amount_in"),
                "amountOut": r.get::<String, _>("amount_out"),
                "fee": r.get::<Option<String>, _>("fee"),
                "protocolFee": r.get::<Option<String>, _>("protocol_fee"),
                "isMultiHop": r.get::<bool, _>("is_multi_hop"),
                "hopPath": r.get::<Option<String>, _>("hop_path"),
                "timestamp": r.get::<Option<i64>, _>("timestamp_ms"),
            })
        })
        .collect())
}

/// Hourly price candles for a pool, newest first. `priceAPerB`/`priceBPerA`
/// are the hour's closing prices, so callers that plot a line keep working;
/// open/high/low are there for candlestick charts.
pub async fn get_dex_price_history(
    pool: &PgPool,
    asset_a: &str,
    asset_b: &str,
    limit: i64,
) -> Result<Vec<Value>> {
    let (a, b) = canonical_asset_pair(asset_a, asset_b);
    let rows = query(
        "SELECT bucket_ms, last_block,
                open_a_per_b::TEXT AS open_a_per_b, high_a_per_b::TEXT AS high_a_per_b,
                low_a_per_b::TEXT AS low_a_per_b, close_a_per_b::TEXT AS close_a_per_b,
                close_b_per_a::TEXT AS close_b_per_a
         FROM dex_price_candles
         WHERE asset_a = $1 AND asset_b = $2
         ORDER BY bucket_ms DESC
         LIMIT $3",
    )
    .bind(a)
    .bind(b)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "blockNumber": r.get::<i64, _>("last_block"),
                "timestamp": r.get::<i64, _>("bucket_ms"),
                "priceAPerB": r.get::<String, _>("close_a_per_b"),
                "priceBPerA": r.get::<String, _>("close_b_per_a"),
                "open": r.get::<String, _>("open_a_per_b"),
                "high": r.get::<String, _>("high_a_per_b"),
                "low": r.get::<String, _>("low_a_per_b"),
            })
        })
        .collect())
}

// totalVolumeRiz/totalFeesCollected/totalProtocolBurned are summed only over
// RIZ-paired pools (asset_a = 'native', guaranteed by PoolId's sort order for
// any pool that includes RIZ) — a Token/Token pool's total_volume is
// denominated in its own asset_a token, not RIZ, so summing it in would mix
// incompatible units into one number.
pub async fn get_dex_stats(pool: &PgPool) -> Result<Value> {
    let total_pools: i64 =
        query("SELECT COUNT(*) as count FROM dex_pools").fetch_one(pool).await?.try_get("count")?;

    let total_swaps: i64 = query("SELECT COALESCE(SUM(swaps), 0)::BIGINT AS count FROM daily_stats")
        .fetch_one(pool)
        .await?
        .try_get("count")?;

    let riz_totals = query(
        "SELECT
           COALESCE(SUM(total_volume), 0)::TEXT as volume,
           COALESCE(SUM(total_fees), 0)::TEXT as fees,
           COALESCE(SUM(total_burned), 0)::TEXT as burned
         FROM dex_pools WHERE asset_a = 'native'",
    )
    .fetch_one(pool)
    .await?;

    Ok(serde_json::json!({
        "totalPools": total_pools,
        "totalSwaps": total_swaps,
        "totalVolumeRiz": riz_totals.get::<String, _>("volume"),
        "totalFeesCollected": riz_totals.get::<String, _>("fees"),
        "totalProtocolBurned": riz_totals.get::<String, _>("burned"),
    }))
}

// ── NFT event ingestion (pallet_nfts) ─────────────────────────────

/// Insert or update an NFT collection on Created/ForceCreated. `creator` is
/// `None` for ForceCreated (the pallet has no creator concept for admin-forced
/// collections) — left untouched on conflict so a later event can't blank it.
pub async fn upsert_nft_collection(
    pool: &PgPool,
    collection_id: i64,
    owner: &str,
    creator: Option<&str>,
    block_number: i64,
) -> Result<()> {
    query(
        "INSERT INTO nft_collections (
           collection_id, owner, creator, created_block, last_updated_block
         ) VALUES ($1,$2,$3,$4,$4)
         ON CONFLICT (collection_id) DO UPDATE SET
           owner = EXCLUDED.owner,
           last_updated_block = EXCLUDED.last_updated_block",
    )
    .bind(collection_id)
    .bind(owner)
    .bind(creator)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_nft_collection_owner(pool: &PgPool, collection_id: i64, new_owner: &str, block_number: i64) -> Result<()> {
    query(
        "UPDATE nft_collections SET owner = $2, last_updated_block = $3 WHERE collection_id = $1",
    )
    .bind(collection_id)
    .bind(new_owner)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// Sets the raw on-chain metadata_uri. When it's cleared (`None`), the
/// previously-resolved name/image_url/banner_url/description are cleared
/// too — they're derived from that URI and would otherwise go stale.
/// When it's set to a new URI, resolving those fields is the metadata
/// resolver's job (see `indexer::metadata_resolver`), not this function's —
/// keeps this a fast, synchronous DB write with no outbound HTTP call
/// blocking block processing.
pub async fn update_nft_collection_metadata(
    pool: &PgPool,
    collection_id: i64,
    metadata_uri: Option<&str>,
    block_number: i64,
) -> Result<()> {
    if metadata_uri.is_some() {
        query("UPDATE nft_collections SET metadata_uri = $2, last_updated_block = $3 WHERE collection_id = $1")
            .bind(collection_id)
            .bind(metadata_uri)
            .bind(block_number)
            .execute(pool)
            .await?;
    } else {
        query(
            "UPDATE nft_collections SET metadata_uri = NULL, name = NULL, image_url = NULL,
             banner_url = NULL, description = NULL, last_updated_block = $2 WHERE collection_id = $1",
        )
        .bind(collection_id)
        .bind(block_number)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Writes back the name/image/banner/description resolved from a
/// collection's off-chain metadata JSON. See `update_nft_collection_metadata`
/// for why this is a separate call from setting the URI itself.
pub async fn set_nft_collection_resolved_metadata(
    pool: &PgPool,
    collection_id: i64,
    name: Option<&str>,
    image_url: Option<&str>,
    banner_url: Option<&str>,
    description: Option<&str>,
) -> Result<()> {
    query(
        "UPDATE nft_collections SET name = $2, image_url = $3, banner_url = $4, description = $5
         WHERE collection_id = $1",
    )
    .bind(collection_id)
    .bind(name)
    .bind(image_url)
    .bind(banner_url)
    .bind(description)
    .execute(pool)
    .await?;
    Ok(())
}

/// Collections with an on-chain metadata_uri but no resolved image yet —
/// either minted before the resolver existed, or a fire-and-forget
/// resolution that failed transiently. Bounded by `limit` so a sweep never
/// bursts more outbound requests than intended.
pub async fn unresolved_nft_collections(pool: &PgPool, limit: i64) -> Result<Vec<(i64, String)>> {
    let rows = query(
        "SELECT collection_id, metadata_uri FROM nft_collections
         WHERE metadata_uri IS NOT NULL AND image_url IS NULL LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| (r.get::<i64, _>("collection_id"), r.get::<String, _>("metadata_uri")))
        .collect())
}

pub async fn update_nft_collection_max_supply(pool: &PgPool, collection_id: i64, max_supply: i64, block_number: i64) -> Result<()> {
    query("UPDATE nft_collections SET max_supply = $2, last_updated_block = $3 WHERE collection_id = $1")
        .bind(collection_id)
        .bind(max_supply)
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

/// Marks a collection destroyed by zeroing its live stats. The row is kept
/// (not deleted) so nft_events' collection_id foreign reference and historical
/// activity feed entries stay meaningful.
pub async fn mark_nft_collection_destroyed(pool: &PgPool, collection_id: i64, block_number: i64) -> Result<()> {
    query(
        "UPDATE nft_collections SET
           total_items = 0, listed_items = 0, floor_price = NULL, last_updated_block = $2
         WHERE collection_id = $1",
    )
    .bind(collection_id)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// Insert an item on mint (Issued). Bumps the parent collection's total_items;
/// a no-op `ON CONFLICT DO NOTHING` guards against re-processing the same block.
pub async fn insert_nft_item(pool: &PgPool, collection_id: i64, item_id: i64, owner: &str, block_number: i64) -> Result<()> {
    query(
        "INSERT INTO nft_items (collection_id, item_id, owner, minted_block, last_updated_block)
         VALUES ($1,$2,$3,$4,$4)
         ON CONFLICT (collection_id, item_id) DO NOTHING",
    )
    .bind(collection_id)
    .bind(item_id)
    .bind(owner)
    .bind(block_number)
    .execute(pool)
    .await?;

    query("UPDATE nft_collections SET total_items = total_items + 1, last_updated_block = $2 WHERE collection_id = $1")
        .bind(collection_id)
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn transfer_nft_item(pool: &PgPool, collection_id: i64, item_id: i64, new_owner: &str, block_number: i64) -> Result<()> {
    query(
        "UPDATE nft_items SET owner = $3, last_updated_block = $4 WHERE collection_id = $1 AND item_id = $2",
    )
    .bind(collection_id)
    .bind(item_id)
    .bind(new_owner)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// Marks an item burned and delists it, then decrements the parent
/// collection's total_items/listed_items and recomputes its floor price.
pub async fn burn_nft_item(pool: &PgPool, collection_id: i64, item_id: i64, block_number: i64) -> Result<()> {
    query(
        "UPDATE nft_items SET burned = true, listed = false, price = NULL, whitelisted_buyer = NULL, last_updated_block = $3
         WHERE collection_id = $1 AND item_id = $2",
    )
    .bind(collection_id)
    .bind(item_id)
    .bind(block_number)
    .execute(pool)
    .await?;

    refresh_nft_collection_stats(pool, collection_id, block_number).await?;
    query("UPDATE nft_collections SET total_items = GREATEST(total_items - 1, 0) WHERE collection_id = $1")
        .bind(collection_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// See `update_nft_collection_metadata` — same clear-on-`None` /
/// resolve-separately split, for items.
pub async fn set_nft_item_metadata(pool: &PgPool, collection_id: i64, item_id: i64, metadata_uri: Option<&str>, block_number: i64) -> Result<()> {
    if metadata_uri.is_some() {
        query(
            "UPDATE nft_items SET metadata_uri = $3, last_updated_block = $4 WHERE collection_id = $1 AND item_id = $2",
        )
        .bind(collection_id)
        .bind(item_id)
        .bind(metadata_uri)
        .bind(block_number)
        .execute(pool)
        .await?;
    } else {
        query(
            "UPDATE nft_items SET metadata_uri = NULL, name = NULL, image_url = NULL,
             description = NULL, last_updated_block = $3 WHERE collection_id = $1 AND item_id = $2",
        )
        .bind(collection_id)
        .bind(item_id)
        .bind(block_number)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Writes back the name/image/description resolved from an item's off-chain
/// metadata JSON. See `update_nft_collection_metadata` for why this is
/// separate from setting the URI itself.
pub async fn set_nft_item_resolved_metadata(
    pool: &PgPool,
    collection_id: i64,
    item_id: i64,
    name: Option<&str>,
    image_url: Option<&str>,
    description: Option<&str>,
) -> Result<()> {
    query(
        "UPDATE nft_items SET name = $3, image_url = $4, description = $5
         WHERE collection_id = $1 AND item_id = $2",
    )
    .bind(collection_id)
    .bind(item_id)
    .bind(name)
    .bind(image_url)
    .bind(description)
    .execute(pool)
    .await?;
    Ok(())
}

/// Items with an on-chain metadata_uri but no resolved image yet. See
/// `unresolved_nft_collections` for the sweep-bounding rationale; burned
/// items are excluded since nothing renders them anymore.
pub async fn unresolved_nft_items(pool: &PgPool, limit: i64) -> Result<Vec<(i64, i64, String)>> {
    let rows = query(
        "SELECT collection_id, item_id, metadata_uri FROM nft_items
         WHERE metadata_uri IS NOT NULL AND image_url IS NULL AND burned = false LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            (
                r.get::<i64, _>("collection_id"),
                r.get::<i64, _>("item_id"),
                r.get::<String, _>("metadata_uri"),
            )
        })
        .collect())
}

pub async fn set_nft_item_price(
    pool: &PgPool,
    collection_id: i64,
    item_id: i64,
    price: u128,
    whitelisted_buyer: Option<&str>,
    block_number: i64,
) -> Result<()> {
    query(
        "UPDATE nft_items SET listed = true, price = $3, whitelisted_buyer = $4, last_updated_block = $5
         WHERE collection_id = $1 AND item_id = $2",
    )
    .bind(collection_id)
    .bind(item_id)
    .bind(planck_to_decimal(price))
    .bind(whitelisted_buyer)
    .bind(block_number)
    .execute(pool)
    .await?;

    refresh_nft_collection_stats(pool, collection_id, block_number).await?;
    Ok(())
}

pub async fn remove_nft_item_price(pool: &PgPool, collection_id: i64, item_id: i64, block_number: i64) -> Result<()> {
    query(
        "UPDATE nft_items SET listed = false, price = NULL, whitelisted_buyer = NULL, last_updated_block = $3
         WHERE collection_id = $1 AND item_id = $2",
    )
    .bind(collection_id)
    .bind(item_id)
    .bind(block_number)
    .execute(pool)
    .await?;

    refresh_nft_collection_stats(pool, collection_id, block_number).await?;
    Ok(())
}

/// Transfers ownership to the buyer, delists the item, and rolls the sale
/// into the collection's total_volume, then recomputes listed_items/floor_price.
pub async fn process_nft_sale(pool: &PgPool, collection_id: i64, item_id: i64, price: u128, buyer: &str, block_number: i64) -> Result<()> {
    query(
        "UPDATE nft_items SET owner = $3, listed = false, price = NULL, whitelisted_buyer = NULL, last_updated_block = $4
         WHERE collection_id = $1 AND item_id = $2",
    )
    .bind(collection_id)
    .bind(item_id)
    .bind(buyer)
    .bind(block_number)
    .execute(pool)
    .await?;

    query("UPDATE nft_collections SET total_volume = total_volume + $2, last_updated_block = $3 WHERE collection_id = $1")
        .bind(collection_id)
        .bind(planck_to_decimal(price))
        .bind(block_number)
        .execute(pool)
        .await?;

    refresh_nft_collection_stats(pool, collection_id, block_number).await?;
    Ok(())
}

/// Recomputes a collection's listed_items count and floor_price from its
/// live nft_items rows. Called after any listing/delisting/sale/burn so the
/// two tables never drift out of sync.
async fn refresh_nft_collection_stats(pool: &PgPool, collection_id: i64, block_number: i64) -> Result<()> {
    query(
        "UPDATE nft_collections SET
           listed_items = (SELECT COUNT(*) FROM nft_items WHERE collection_id = $1 AND listed = true AND burned = false),
           floor_price = (SELECT MIN(price) FROM nft_items WHERE collection_id = $1 AND listed = true AND burned = false),
           last_updated_block = $2
         WHERE collection_id = $1",
    )
    .bind(collection_id)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_nft_event(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_index: i32,
    event_type: &str,
    collection_id: i64,
    item_id: Option<i64>,
    from_address: Option<&str>,
    to_address: Option<&str>,
    price: Option<u128>,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    query(
        "INSERT INTO nft_events (
           block_number, extrinsic_hash, event_index, event_type,
           collection_id, item_id, from_address, to_address, price, timestamp_ms
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)
         ON CONFLICT (block_number, event_index) DO NOTHING",
    )
    .bind(block_number)
    .bind(hash_bytes(extrinsic_hash))
    .bind(event_index)
    .bind(event_type)
    .bind(collection_id)
    .bind(item_id)
    .bind(from_address)
    .bind(to_address)
    .bind(price.map(planck_to_decimal))
    .bind(timestamp_ms)
    .execute(pool)
    .await?;
    Ok(())
}

// ── NFT read queries ──────────────────────────────────────────────

fn nft_collection_row_to_json(r: &sqlx_postgres::PgRow) -> Value {
    serde_json::json!({
        "collectionId": r.get::<i64, _>("collection_id"),
        "owner": r.get::<String, _>("owner"),
        "creator": r.get::<Option<String>, _>("creator"),
        "metadataUri": r.get::<Option<String>, _>("metadata_uri"),
        "name": r.get::<Option<String>, _>("name"),
        "imageUrl": r.get::<Option<String>, _>("image_url"),
        "bannerUrl": r.get::<Option<String>, _>("banner_url"),
        "description": r.get::<Option<String>, _>("description"),
        "totalItems": r.get::<i64, _>("total_items"),
        "listedItems": r.get::<i64, _>("listed_items"),
        "totalVolume": r.get::<BigDecimal, _>("total_volume").to_string(),
        "floorPrice": r.get::<Option<BigDecimal>, _>("floor_price").map(|d| d.to_string()),
        "maxSupply": r.get::<Option<i64>, _>("max_supply"),
        "createdBlock": r.get::<i64, _>("created_block"),
        "lastUpdatedBlock": r.get::<i64, _>("last_updated_block"),
    })
}

pub async fn get_nft_collections(pool: &PgPool, limit: i64, offset: i64) -> Result<Value> {
    let rows = query("SELECT * FROM nft_collections ORDER BY total_volume DESC, created_block DESC LIMIT $1 OFFSET $2")
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;

    let total: i64 =
        query("SELECT COUNT(*) as count FROM nft_collections").fetch_one(pool).await?.try_get("count")?;

    Ok(serde_json::json!({
        "collections": rows.iter().map(nft_collection_row_to_json).collect::<Vec<_>>(),
        "total": total,
        "limit": limit,
        "offset": offset,
    }))
}

pub async fn get_nft_collection(pool: &PgPool, collection_id: i64) -> Result<Option<Value>> {
    let row = query("SELECT * FROM nft_collections WHERE collection_id = $1")
        .bind(collection_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.as_ref().map(nft_collection_row_to_json))
}

fn nft_item_row_to_json(r: &sqlx_postgres::PgRow) -> Value {
    serde_json::json!({
        "collectionId": r.get::<i64, _>("collection_id"),
        "itemId": r.get::<i64, _>("item_id"),
        "owner": r.get::<String, _>("owner"),
        "metadataUri": r.get::<Option<String>, _>("metadata_uri"),
        "name": r.get::<Option<String>, _>("name"),
        "imageUrl": r.get::<Option<String>, _>("image_url"),
        "listed": r.get::<bool, _>("listed"),
        "price": r.get::<Option<BigDecimal>, _>("price").map(|d| d.to_string()),
        "mintedBlock": r.get::<i64, _>("minted_block"),
    })
}

pub async fn get_nft_items(pool: &PgPool, collection_id: i64, listed_only: bool, limit: i64, offset: i64) -> Result<Value> {
    let rows = if listed_only {
        query(
            "SELECT * FROM nft_items WHERE collection_id = $1 AND listed = true AND burned = false
             ORDER BY price ASC LIMIT $2 OFFSET $3",
        )
        .bind(collection_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?
    } else {
        query(
            "SELECT * FROM nft_items WHERE collection_id = $1 AND burned = false
             ORDER BY item_id ASC LIMIT $2 OFFSET $3",
        )
        .bind(collection_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?
    };

    Ok(serde_json::json!({
        "items": rows.iter().map(nft_item_row_to_json).collect::<Vec<_>>(),
        "limit": limit,
        "offset": offset,
    }))
}

pub async fn get_nft_items_by_owner(pool: &PgPool, owner: &str, limit: i64, offset: i64) -> Result<Value> {
    let rows = query(
        "SELECT * FROM nft_items WHERE owner = $1 AND burned = false
         ORDER BY last_updated_block DESC LIMIT $2 OFFSET $3",
    )
    .bind(owner)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(serde_json::json!({
        "items": rows.iter().map(nft_item_row_to_json).collect::<Vec<_>>(),
        "limit": limit,
        "offset": offset,
    }))
}

pub async fn get_nft_events(
    pool: &PgPool,
    collection_id: Option<i64>,
    address: Option<&str>,
    event_type: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Value> {
    let rows = query(
        r#"
        SELECT block_number, event_index, hex0x(extrinsic_hash) AS extrinsic_hash, event_type,
               collection_id, item_id, from_address, to_address, price, timestamp_ms
        FROM nft_events
        WHERE ($1::bigint IS NULL OR collection_id = $1)
          AND ($2::text IS NULL OR from_address = $2 OR to_address = $2)
          AND ($3::text IS NULL OR event_type = $3)
        ORDER BY block_number DESC
        LIMIT $4 OFFSET $5
        "#,
    )
    .bind(collection_id)
    .bind(address)
    .bind(event_type)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(serde_json::json!({
        "events": rows.iter().map(|r| serde_json::json!({
            "blockNumber": r.get::<i64, _>("block_number"),
            "extrinsicHash": r.get::<Option<String>, _>("extrinsic_hash"),
            "eventType": r.get::<String, _>("event_type"),
            "collectionId": r.get::<i64, _>("collection_id"),
            "itemId": r.get::<Option<i64>, _>("item_id"),
            "fromAddress": r.get::<Option<String>, _>("from_address"),
            "toAddress": r.get::<Option<String>, _>("to_address"),
            "price": r.get::<Option<BigDecimal>, _>("price").map(|d| d.to_string()),
            "timestamp": r.get::<Option<i64>, _>("timestamp_ms"),
        })).collect::<Vec<_>>(),
        "limit": limit,
        "offset": offset,
    }))
}

/// Top collections by lifetime volume, with a live unique-owner count joined
/// from nft_items (not denormalized — it'd need updating on every transfer).
pub async fn get_nft_rankings(pool: &PgPool, limit: i64) -> Result<Value> {
    let rows = query(
        r#"
        SELECT c.*, COUNT(DISTINCT i.owner) as unique_owners
        FROM nft_collections c
        LEFT JOIN nft_items i ON i.collection_id = c.collection_id AND i.burned = false
        GROUP BY c.collection_id
        ORDER BY c.total_volume DESC
        LIMIT $1
        "#,
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(serde_json::json!({
        "rankings": rows.iter().enumerate().map(|(i, r)| serde_json::json!({
            "rank": i + 1,
            "collectionId": r.get::<i64, _>("collection_id"),
            "name": r.get::<Option<String>, _>("name"),
            "imageUrl": r.get::<Option<String>, _>("image_url"),
            "bannerUrl": r.get::<Option<String>, _>("banner_url"),
            "totalVolume": r.get::<BigDecimal, _>("total_volume").to_string(),
            "floorPrice": r.get::<Option<BigDecimal>, _>("floor_price").map(|d| d.to_string()),
            "totalItems": r.get::<i64, _>("total_items"),
            "uniqueOwners": r.get::<i64, _>("unique_owners"),
        })).collect::<Vec<_>>(),
    }))
}

/// Substring search over collection/item name, split roughly in half between
/// the two result kinds like `search_campaigns` splits its query budget.
pub async fn search_nfts(pool: &PgPool, search_query: &str, limit: i64) -> Result<Value> {
    let pattern = format!("%{}%", search_query.to_lowercase());
    let half = (limit / 2).max(1);

    let collections = query(
        "SELECT collection_id, name, image_url, total_items, floor_price
         FROM nft_collections WHERE LOWER(COALESCE(name, '')) LIKE $1 LIMIT $2",
    )
    .bind(&pattern)
    .bind(half)
    .fetch_all(pool)
    .await?;

    let items = query(
        "SELECT collection_id, item_id, name, image_url, owner, price, listed
         FROM nft_items WHERE LOWER(COALESCE(name, '')) LIKE $1 AND burned = false LIMIT $2",
    )
    .bind(&pattern)
    .bind(half)
    .fetch_all(pool)
    .await?;

    Ok(serde_json::json!({
        "collections": collections.iter().map(|r| serde_json::json!({
            "collectionId": r.get::<i64, _>("collection_id"),
            "name": r.get::<Option<String>, _>("name"),
            "imageUrl": r.get::<Option<String>, _>("image_url"),
            "totalItems": r.get::<i64, _>("total_items"),
            "floorPrice": r.get::<Option<BigDecimal>, _>("floor_price").map(|d| d.to_string()),
        })).collect::<Vec<_>>(),
        "items": items.iter().map(|r| serde_json::json!({
            "collectionId": r.get::<i64, _>("collection_id"),
            "itemId": r.get::<i64, _>("item_id"),
            "name": r.get::<Option<String>, _>("name"),
            "imageUrl": r.get::<Option<String>, _>("image_url"),
            "owner": r.get::<String, _>("owner"),
            "price": r.get::<Option<BigDecimal>, _>("price").map(|d| d.to_string()),
            "listed": r.get::<bool, _>("listed"),
        })).collect::<Vec<_>>(),
        "query": search_query,
    }))
}

// ── Asset event ingestion (pallet_assets) ─────────────────────────

/// Signed counterpart to `planck_to_decimal`, for holder-balance/supply deltas
/// that can go negative (Burned/Withdrawn/Transferred-out). `BigDecimal::from_str`
/// parses a leading `-` fine, so this is the same conversion, just over `i128`.
fn delta_to_decimal(delta: i128) -> BigDecimal {
    BigDecimal::from_str(&delta.to_string()).expect("i128 always parses as BigDecimal")
}

/// Insert an asset on Created/ForceCreated. `ON CONFLICT DO NOTHING` so a
/// ForceCreated arriving after Created (or a re-processed block) can't
/// clobber the row.
pub async fn insert_asset(pool: &PgPool, asset_id: i64, creator: Option<&str>, owner: &str, created_block: i64) -> Result<()> {
    query(
        "INSERT INTO assets (asset_id, creator, owner, created_block, last_updated_block)
         VALUES ($1,$2,$3,$4,$4)
         ON CONFLICT (asset_id) DO NOTHING",
    )
    .bind(asset_id)
    .bind(creator)
    .bind(owner)
    .bind(created_block)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn update_asset_metadata(pool: &PgPool, asset_id: i64, name: &str, symbol: &str, decimals: i16, block_number: i64) -> Result<()> {
    query("UPDATE assets SET name = $2, symbol = $3, decimals = $4, last_updated_block = $5 WHERE asset_id = $1")
        .bind(asset_id)
        .bind(name)
        .bind(symbol)
        .bind(decimals)
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn clear_asset_metadata(pool: &PgPool, asset_id: i64, block_number: i64) -> Result<()> {
    query("UPDATE assets SET name = NULL, symbol = NULL, decimals = 0, last_updated_block = $2 WHERE asset_id = $1")
        .bind(asset_id)
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn update_asset_owner(pool: &PgPool, asset_id: i64, owner: &str, block_number: i64) -> Result<()> {
    query("UPDATE assets SET owner = $2, last_updated_block = $3 WHERE asset_id = $1")
        .bind(asset_id)
        .bind(owner)
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn freeze_asset(pool: &PgPool, asset_id: i64, block_number: i64) -> Result<()> {
    query("UPDATE assets SET is_frozen = true, last_updated_block = $2 WHERE asset_id = $1")
        .bind(asset_id)
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn thaw_asset(pool: &PgPool, asset_id: i64, block_number: i64) -> Result<()> {
    query("UPDATE assets SET is_frozen = false, last_updated_block = $2 WHERE asset_id = $1")
        .bind(asset_id)
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

/// Zeroes live stats rather than deleting the row, so asset_transfers'
/// asset_id reference and historical rows stay meaningful (same approach as
/// `mark_nft_collection_destroyed`).
pub async fn destroy_asset(pool: &PgPool, asset_id: i64, block_number: i64) -> Result<()> {
    query(
        "UPDATE assets SET destroyed = true, total_supply = 0, holder_count = 0, last_updated_block = $2
         WHERE asset_id = $1",
    )
    .bind(asset_id)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// Applies a signed balance delta to one (asset, address) holder row, floored
/// at zero, then refreshes the parent asset's holder_count. `delta` is
/// positive for Issued/Deposited/incoming Transferred, negative for
/// Burned/Withdrawn/outgoing Transferred.
pub async fn upsert_asset_holder(pool: &PgPool, asset_id: i64, address: &str, delta: i128, block_number: i64) -> Result<()> {
    query(
        "INSERT INTO asset_holders (asset_id, address, balance, last_updated_block)
         VALUES ($1, $2, GREATEST(0, $3), $4)
         ON CONFLICT (asset_id, address) DO UPDATE SET
           balance = GREATEST(0, asset_holders.balance + $3),
           last_updated_block = $4",
    )
    .bind(asset_id)
    .bind(address)
    .bind(delta_to_decimal(delta))
    .bind(block_number)
    .execute(pool)
    .await?;

    query(
        "UPDATE assets SET
           holder_count = (SELECT COUNT(*) FROM asset_holders WHERE asset_id = $1 AND balance > 0),
           last_updated_block = $2
         WHERE asset_id = $1",
    )
    .bind(asset_id)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// Applies a signed delta to an asset's total_supply (positive on Issued,
/// negative on Burned), floored at zero.
pub async fn update_asset_supply(pool: &PgPool, asset_id: i64, delta: i128, block_number: i64) -> Result<()> {
    query("UPDATE assets SET total_supply = GREATEST(0, total_supply + $2), last_updated_block = $3 WHERE asset_id = $1")
        .bind(asset_id)
        .bind(delta_to_decimal(delta))
        .bind(block_number)
        .execute(pool)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn insert_asset_transfer(
    pool: &PgPool,
    block_number: i64,
    extrinsic_hash: Option<&str>,
    event_index: i32,
    asset_id: i64,
    from_address: Option<&str>,
    to_address: Option<&str>,
    amount: u128,
    timestamp_ms: Option<i64>,
) -> Result<()> {
    query(
        "INSERT INTO asset_transfers (
           block_number, extrinsic_hash, event_index,
           asset_id, from_address, to_address, amount, timestamp_ms
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
         ON CONFLICT (block_number, event_index) DO NOTHING",
    )
    .bind(block_number)
    .bind(hash_bytes(extrinsic_hash))
    .bind(event_index)
    .bind(asset_id)
    .bind(from_address)
    .bind(to_address)
    .bind(planck_to_decimal(amount))
    .bind(timestamp_ms)
    .execute(pool)
    .await?;
    Ok(())
}

// ── Asset read queries ─────────────────────────────────────────────

fn asset_row_to_json(r: &sqlx_postgres::PgRow) -> Value {
    serde_json::json!({
        "assetId": r.get::<i64, _>("asset_id"),
        "creator": r.get::<Option<String>, _>("creator"),
        "owner": r.get::<String, _>("owner"),
        "name": r.get::<Option<String>, _>("name"),
        "symbol": r.get::<Option<String>, _>("symbol"),
        "decimals": r.get::<i16, _>("decimals"),
        "isFrozen": r.get::<bool, _>("is_frozen"),
        "totalSupply": r.get::<BigDecimal, _>("total_supply").to_string(),
        "holderCount": r.get::<i64, _>("holder_count"),
        "destroyed": r.get::<bool, _>("destroyed"),
        "createdBlock": r.get::<i64, _>("created_block"),
        "lastUpdatedBlock": r.get::<i64, _>("last_updated_block"),
    })
}

pub async fn get_assets(pool: &PgPool, limit: i64, offset: i64) -> Result<Value> {
    let rows = query("SELECT * FROM assets WHERE destroyed = false ORDER BY created_block DESC LIMIT $1 OFFSET $2")
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await?;

    let total: i64 =
        query("SELECT COUNT(*) as count FROM assets WHERE destroyed = false").fetch_one(pool).await?.try_get("count")?;

    Ok(serde_json::json!({
        "assets": rows.iter().map(asset_row_to_json).collect::<Vec<_>>(),
        "total": total,
        "limit": limit,
        "offset": offset,
    }))
}

pub async fn get_asset(pool: &PgPool, asset_id: i64) -> Result<Option<Value>> {
    let row = query("SELECT * FROM assets WHERE asset_id = $1").bind(asset_id).fetch_optional(pool).await?;
    Ok(row.as_ref().map(asset_row_to_json))
}

pub async fn get_asset_holders(pool: &PgPool, asset_id: i64, limit: i64, offset: i64) -> Result<Value> {
    let rows = query(
        "SELECT address, balance, last_updated_block FROM asset_holders
         WHERE asset_id = $1 AND balance > 0
         ORDER BY balance DESC LIMIT $2 OFFSET $3",
    )
    .bind(asset_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    let total: i64 = query("SELECT COUNT(*) as count FROM asset_holders WHERE asset_id = $1 AND balance > 0")
        .bind(asset_id)
        .fetch_one(pool)
        .await?
        .try_get("count")?;

    Ok(serde_json::json!({
        "holders": rows.iter().map(|r| serde_json::json!({
            "address": r.get::<String, _>("address"),
            "balance": r.get::<BigDecimal, _>("balance").to_string(),
            "lastUpdatedBlock": r.get::<i64, _>("last_updated_block"),
        })).collect::<Vec<_>>(),
        "total": total,
        "limit": limit,
        "offset": offset,
    }))
}

pub async fn get_asset_transfers(pool: &PgPool, asset_id: i64, address: Option<&str>, limit: i64, offset: i64) -> Result<Value> {
    let rows = query(
        r#"
        SELECT block_number, hex0x(extrinsic_hash) AS extrinsic_hash, from_address, to_address, amount::TEXT as amount, timestamp_ms
        FROM asset_transfers
        WHERE asset_id = $1
          AND ($2::text IS NULL OR from_address = $2 OR to_address = $2)
        ORDER BY block_number DESC
        LIMIT $3 OFFSET $4
        "#,
    )
    .bind(asset_id)
    .bind(address)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(serde_json::json!({
        "transfers": rows.iter().map(|r| serde_json::json!({
            "blockNumber": r.get::<i64, _>("block_number"),
            "extrinsicHash": r.get::<Option<String>, _>("extrinsic_hash"),
            "fromAddress": r.get::<Option<String>, _>("from_address"),
            "toAddress": r.get::<Option<String>, _>("to_address"),
            "amount": r.get::<String, _>("amount"),
            "timestamp": r.get::<Option<i64>, _>("timestamp_ms"),
        })).collect::<Vec<_>>(),
        "limit": limit,
        "offset": offset,
    }))
}

/// All tokens held by an address, joined with each asset's live metadata/supply.
pub async fn get_address_assets(pool: &PgPool, address: &str) -> Result<Value> {
    let rows = query(
        r#"
        SELECT h.asset_id, h.balance, a.name, a.symbol, a.decimals, a.total_supply, a.holder_count
        FROM asset_holders h
        JOIN assets a ON a.asset_id = h.asset_id
        WHERE h.address = $1 AND h.balance > 0 AND a.destroyed = false
        ORDER BY h.balance DESC
        "#,
    )
    .bind(address)
    .fetch_all(pool)
    .await?;

    Ok(serde_json::json!({
        "assets": rows.iter().map(|r| serde_json::json!({
            "assetId": r.get::<i64, _>("asset_id"),
            "balance": r.get::<BigDecimal, _>("balance").to_string(),
            "name": r.get::<Option<String>, _>("name"),
            "symbol": r.get::<Option<String>, _>("symbol"),
            "decimals": r.get::<i16, _>("decimals"),
            "totalSupply": r.get::<BigDecimal, _>("total_supply").to_string(),
            "holderCount": r.get::<i64, _>("holder_count"),
        })).collect::<Vec<_>>(),
        "address": address,
    }))
}

// ── REST/GraphQL read queries ─────────────────────────────────────

/// RIZ transfers for an address, newest first. `blockHash` is filled in
/// while the block is still in the rolling `blocks` window and null after.
pub async fn get_transactions_for_address(
    pool: &PgPool,
    address: &str,
    limit: i64,
    offset: i64,
) -> Result<Vec<Value>> {
    // Two index range scans (sent, received) merged, rather than one OR
    // filter that can't use either index for ordering.
    let rows = query(
        r#"
        WITH t AS (
          (SELECT * FROM transfers WHERE from_address = $1
           ORDER BY block_number DESC, event_index DESC LIMIT $2 + $3)
          UNION
          (SELECT * FROM transfers WHERE to_address = $1
           ORDER BY block_number DESC, event_index DESC LIMIT $2 + $3)
        )
        SELECT t.block_number, t.event_index, hex0x(b.block_hash) AS block_hash,
               hex0x(t.extrinsic_hash) AS extrinsic_hash,
               CASE WHEN t.from_address = $1 THEN 'sent' ELSE 'received' END AS direction,
               t.from_address, t.to_address, t.amount_planck::TEXT AS amount, t.timestamp_ms
        FROM t
        LEFT JOIN blocks b ON b.block_number = t.block_number
        ORDER BY t.block_number DESC, t.event_index DESC
        LIMIT $2 OFFSET $3
        "#,
    )
    .bind(address)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "blockNumber": r.get::<i64, _>("block_number"),
                "blockHash": r.get::<Option<String>, _>("block_hash"),
                "extrinsicHash": r.get::<Option<String>, _>("extrinsic_hash"),
                "direction": r.get::<String, _>("direction"),
                "from": r.get::<String, _>("from_address"),
                "to": r.get::<String, _>("to_address"),
                "amount": r.get::<String, _>("amount"),
                "timestamp": r.get::<Option<i64>, _>("timestamp_ms"),
            })
        })
        .collect())
}

/// Chain-wide newest RIZ transfers (the explorer's activity feed).
pub async fn get_recent_transfers(pool: &PgPool, limit: i64) -> Result<Vec<Value>> {
    let rows = query(
        r#"
        SELECT t.block_number, hex0x(b.block_hash) AS block_hash, hex0x(t.extrinsic_hash) AS extrinsic_hash,
               t.from_address, t.to_address, t.amount_planck::TEXT AS amount, t.timestamp_ms
        FROM transfers t
        LEFT JOIN blocks b ON b.block_number = t.block_number
        ORDER BY t.block_number DESC, t.event_index DESC
        LIMIT $1
        "#,
    )
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "blockNumber": r.get::<i64, _>("block_number"),
                "blockHash": r.get::<Option<String>, _>("block_hash"),
                "extrinsicHash": r.get::<Option<String>, _>("extrinsic_hash"),
                "from": r.get::<String, _>("from_address"),
                "to": r.get::<String, _>("to_address"),
                "amount": r.get::<String, _>("amount"),
                "timestamp": r.get::<Option<i64>, _>("timestamp_ms"),
            })
        })
        .collect())
}

pub async fn get_transaction_count_for_address(pool: &PgPool, address: &str) -> Result<i64> {
    let row = query(
        "SELECT (SELECT COUNT(*) FROM transfers WHERE from_address = $1)
              + (SELECT COUNT(*) FROM transfers WHERE to_address = $1 AND from_address <> $1) AS count",
    )
    .bind(address)
    .fetch_one(pool)
    .await?;
    Ok(row.try_get("count")?)
}

fn block_row_to_json(r: &sqlx_postgres::PgRow) -> Value {
    serde_json::json!({
        "blockNumber": r.get::<i64, _>("block_number"),
        "blockHash": r.get::<String, _>("block_hash"),
        "extrinsicCount": r.get::<i32, _>("extrinsic_count"),
        "eventCount": r.get::<i32, _>("event_count"),
        "transactionCount": r.get::<i32, _>("tx_count"),
        "timestamp": r.get::<Option<i64>, _>("timestamp_ms"),
    })
}

const BLOCK_COLUMNS: &str =
    "block_number, hex0x(block_hash) AS block_hash, extrinsic_count, event_count, tx_count, timestamp_ms";

/// A block from the rolling window; `None` once it has been pruned (the
/// explorer then reads it from the node).
pub async fn get_block_by_number(pool: &PgPool, block_number: i64) -> Result<Option<Value>> {
    let row = query(&format!("SELECT {BLOCK_COLUMNS} FROM blocks WHERE block_number = $1"))
        .bind(block_number)
        .fetch_optional(pool)
        .await?;
    Ok(row.as_ref().map(block_row_to_json))
}

pub async fn get_recent_blocks(pool: &PgPool, limit: i64) -> Result<Vec<Value>> {
    let rows = query(&format!("SELECT {BLOCK_COLUMNS} FROM blocks ORDER BY block_number DESC LIMIT $1"))
        .bind(limit)
        .fetch_all(pool)
        .await?;
    Ok(rows.iter().map(block_row_to_json).collect())
}

/// Sync position plus all-time totals. Totals come from `daily_stats` (a few
/// hundred rows) rather than counting the history tables.
pub async fn get_indexer_stats(pool: &PgPool) -> Result<Value> {
    let state = query("SELECT last_indexed_block, updated_at FROM indexer_state WHERE id = 1")
        .fetch_one(pool)
        .await?;

    let totals = query(
        "SELECT COALESCE(SUM(blocks), 0)::BIGINT AS blocks,
                COALESCE(SUM(transactions), 0)::BIGINT AS transactions,
                COALESCE(SUM(transfers), 0)::BIGINT AS transfers,
                COALESCE(SUM(deliveries), 0)::BIGINT AS deliveries,
                COALESCE(SUM(engagements), 0)::BIGINT AS engagements,
                COALESCE(SUM(new_accounts), 0)::BIGINT AS new_accounts
         FROM daily_stats",
    )
    .fetch_one(pool)
    .await?;

    let window = query("SELECT MIN(block_number) AS oldest FROM blocks").fetch_one(pool).await?;

    Ok(serde_json::json!({
        "lastIndexedBlock": state.get::<i64, _>("last_indexed_block"),
        "lastUpdated": state.get::<chrono::DateTime<chrono::Utc>, _>("updated_at"),
        "totalBlocks": totals.get::<i64, _>("blocks"),
        "totalTransfers": totals.get::<i64, _>("transfers"),
        // User (signed) transactions; inherents are not counted.
        "totalExtrinsics": totals.get::<i64, _>("transactions"),
        "totalTransactions": totals.get::<i64, _>("transactions"),
        "totalDeliveries": totals.get::<i64, _>("deliveries"),
        "totalEngagements": totals.get::<i64, _>("engagements"),
        "totalAccounts": totals.get::<i64, _>("new_accounts"),
        "oldestBlockInWindow": window.get::<Option<i64>, _>("oldest"),
    }))
}

/// Per-day activity for charts, newest first.
pub async fn get_daily_stats(pool: &PgPool, days: i64) -> Result<Vec<Value>> {
    let rows = query(
        "SELECT day::TEXT AS day, blocks, transactions, failed_transactions, transfers,
                transfer_volume::TEXT AS transfer_volume, new_accounts, deliveries, engagements,
                rewards_claimed::TEXT AS rewards_claimed, swaps
         FROM daily_stats
         ORDER BY day DESC
         LIMIT $1",
    )
    .bind(days)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .map(|r| {
            serde_json::json!({
                "day": r.get::<String, _>("day"),
                "blocks": r.get::<i32, _>("blocks"),
                "transactions": r.get::<i32, _>("transactions"),
                "failedTransactions": r.get::<i32, _>("failed_transactions"),
                "transfers": r.get::<i32, _>("transfers"),
                "transferVolume": r.get::<String, _>("transfer_volume"),
                "newAccounts": r.get::<i32, _>("new_accounts"),
                "deliveries": r.get::<i32, _>("deliveries"),
                "engagements": r.get::<i32, _>("engagements"),
                "rewardsClaimed": r.get::<String, _>("rewards_claimed"),
                "swaps": r.get::<i32, _>("swaps"),
            })
        })
        .collect())
}

// ── Retention ─────────────────────────────────────────────────────

pub async fn get_latest_block(pool: &PgPool) -> Result<Option<i64>> {
    let last = get_last_indexed_block(pool).await?;
    Ok(if last > 0 { Some(last) } else { None })
}

/// Deletes rows of `table` with `block_number < before`, at most `batch` rows
/// per statement so each delete holds its locks only briefly. Returns the
/// number of rows removed. `table` is one of a fixed set, never user input.
pub async fn prune_table_before(pool: &PgPool, table: &str, before: i64, batch: i64) -> Result<u64> {
    let sql = format!(
        "DELETE FROM {table} WHERE ctid IN (
           SELECT ctid FROM {table} WHERE block_number < $1 LIMIT $2
         )"
    );
    let mut total = 0u64;
    loop {
        let done = query(&sql).bind(before).bind(batch).execute(pool).await?.rows_affected();
        total += done;
        if done < batch as u64 {
            return Ok(total);
        }
    }
}

// ── Wallet targeting index ────────────────────────────────────────
//
// Populated from `AwarizonState.update_wallet_index` extrinsic call
// arguments, not the `WalletIndexUpdated` event — that event only carries
// the wallet address, none of the targeting fields. See
// `indexer::blocks::process_block`, which decodes the extrinsic directly.

/// Upsert one wallet's targeting profile.
#[allow(clippy::too_many_arguments)]
pub async fn upsert_wallet_index(
    pool: &PgPool,
    address: &str,
    wallet_age_days: i32,
    activity_count: i32,
    category_history: &[i32],
    region_code: i16,
    block_number: i64,
) -> Result<()> {
    query(
        "INSERT INTO wallet_index (
           address, wallet_age_days, activity_count, category_history,
           region_code, first_indexed_block, last_indexed_block, updated_at
         ) VALUES ($1, $2, $3, $4, $5, $6, $6, NOW())
         ON CONFLICT (address) DO UPDATE SET
           wallet_age_days = $2,
           activity_count = $3,
           category_history = $4,
           region_code = $5,
           last_indexed_block = $6,
           updated_at = NOW()",
    )
    .bind(address)
    .bind(wallet_age_days)
    .bind(activity_count)
    .bind(category_history)
    .bind(region_code)
    .bind(block_number)
    .execute(pool)
    .await?;
    Ok(())
}

/// All indexed wallets with their targeting profile, for the developer
/// portal's raw candidate-pool view.
pub async fn get_indexed_wallets(pool: &PgPool, limit: i64, offset: i64) -> Result<Value> {
    let rows = query(
        "SELECT address, wallet_age_days, activity_count, category_history,
                region_code, last_indexed_block, updated_at
         FROM wallet_index
         WHERE is_active = true
         ORDER BY activity_count DESC, wallet_age_days DESC
         LIMIT $1 OFFSET $2",
    )
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    let total: i64 = query("SELECT COUNT(*) as count FROM wallet_index WHERE is_active = true")
        .fetch_one(pool)
        .await?
        .try_get("count")?;

    Ok(serde_json::json!({
        "wallets": rows.iter().map(|r| serde_json::json!({
            "address": r.get::<String, _>("address"),
            "walletAgeDays": r.get::<i32, _>("wallet_age_days"),
            "activityCount": r.get::<i32, _>("activity_count"),
            "categoryHistory": r.get::<Vec<i32>, _>("category_history"),
            "regionCode": r.get::<i16, _>("region_code"),
            "lastIndexedBlock": r.get::<i64, _>("last_indexed_block"),
        })).collect::<Vec<_>>(),
        "total": total,
        "limit": limit,
        "offset": offset,
    }))
}

/// Wallets matching campaign targeting criteria — the core resolution query
/// behind `/targeting/match`. Every filter is optional; `None` disables it
/// via the `$n::type IS NULL OR ...` guard. `category_history` matches on
/// array overlap (`&&`) against the wallet's own categories — any one shared
/// category counts as a match. `exclude_campaign_id`, when set, excludes
/// wallets that already received that campaign.
#[allow(clippy::too_many_arguments)]
pub async fn get_matching_wallets(
    pool: &PgPool,
    min_wallet_age_days: Option<i32>,
    min_activity_count: Option<i32>,
    category_history: Option<&[i32]>,
    region_codes: Option<&[i16]>,
    exclude_campaign_id: Option<&str>,
    limit: i64,
    offset: i64,
) -> Result<Value> {
    let rows = query(
        "SELECT w.address, w.wallet_age_days, w.activity_count,
                w.category_history, w.region_code
         FROM wallet_index w
         WHERE w.is_active = true
           AND ($1::int IS NULL OR w.wallet_age_days >= $1)
           AND ($2::int IS NULL OR w.activity_count >= $2)
           AND ($3::int[] IS NULL OR w.category_history && $3::int[])
           AND ($4::smallint[] IS NULL OR w.region_code = ANY($4))
           AND ($5::text IS NULL OR w.address NOT IN (
                 SELECT wallet FROM inbox_records WHERE campaign_id = $5
               ))
         ORDER BY w.activity_count DESC
         LIMIT $6 OFFSET $7",
    )
    .bind(min_wallet_age_days)
    .bind(min_activity_count)
    .bind(category_history)
    .bind(region_codes)
    .bind(exclude_campaign_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(pool)
    .await?;

    let total: i64 = query(
        "SELECT COUNT(*) as count FROM wallet_index w
         WHERE w.is_active = true
           AND ($1::int IS NULL OR w.wallet_age_days >= $1)
           AND ($2::int IS NULL OR w.activity_count >= $2)
           AND ($3::int[] IS NULL OR w.category_history && $3::int[])
           AND ($4::smallint[] IS NULL OR w.region_code = ANY($4))
           AND ($5::text IS NULL OR w.address NOT IN (
                 SELECT wallet FROM inbox_records WHERE campaign_id = $5
               ))",
    )
    .bind(min_wallet_age_days)
    .bind(min_activity_count)
    .bind(category_history)
    .bind(region_codes)
    .bind(exclude_campaign_id)
    .fetch_one(pool)
    .await?
    .try_get("count")?;

    Ok(serde_json::json!({
        "wallets": rows.iter().map(|r| serde_json::json!({
            "address": r.get::<String, _>("address"),
            "walletAgeDays": r.get::<i32, _>("wallet_age_days"),
            "activityCount": r.get::<i32, _>("activity_count"),
            "categoryHistory": r.get::<Vec<i32>, _>("category_history"),
            "regionCode": r.get::<i16, _>("region_code"),
        })).collect::<Vec<_>>(),
        "total": total,
        "matched": rows.len(),
        "limit": limit,
        "offset": offset,
    }))
}

/// Match count for a set of targeting criteria, without materializing the
/// wallet list — backs `/targeting/summary`'s fast "N wallets will receive
/// this" preview ahead of an actual delivery.
#[allow(clippy::too_many_arguments)]
pub async fn get_targeting_summary(
    pool: &PgPool,
    min_wallet_age_days: Option<i32>,
    min_activity_count: Option<i32>,
    category_history: Option<&[i32]>,
    region_codes: Option<&[i16]>,
    exclude_campaign_id: Option<&str>,
) -> Result<Value> {
    let total_indexed: i64 = query("SELECT COUNT(*) as count FROM wallet_index WHERE is_active = true")
        .fetch_one(pool)
        .await?
        .try_get("count")?;

    let matched: i64 = query(
        "SELECT COUNT(*) as count FROM wallet_index w
         WHERE w.is_active = true
           AND ($1::int IS NULL OR w.wallet_age_days >= $1)
           AND ($2::int IS NULL OR w.activity_count >= $2)
           AND ($3::int[] IS NULL OR w.category_history && $3::int[])
           AND ($4::smallint[] IS NULL OR w.region_code = ANY($4))
           AND ($5::text IS NULL OR w.address NOT IN (
                 SELECT wallet FROM inbox_records WHERE campaign_id = $5
               ))",
    )
    .bind(min_wallet_age_days)
    .bind(min_activity_count)
    .bind(category_history)
    .bind(region_codes)
    .bind(exclude_campaign_id)
    .fetch_one(pool)
    .await?
    .try_get("count")?;

    let already_delivered: i64 = match exclude_campaign_id {
        Some(cid) => {
            query("SELECT COUNT(*) as count FROM inbox_records WHERE campaign_id = $1 AND delivered_block IS NOT NULL")
                .bind(cid)
                .fetch_one(pool)
                .await?
                .try_get("count")?
        }
        None => 0,
    };

    Ok(serde_json::json!({
        "totalIndexed": total_indexed,
        "matched": matched,
        "alreadyDelivered": already_delivered,
        "remaining": matched,
        "matchRate": if total_indexed > 0 {
            (matched as f64 / total_indexed as f64 * 100.0).round()
        } else {
            0.0
        },
    }))
}

/// A campaign's counters plus its 100 most recent deliveries.
pub async fn get_campaign_delivery_stats(pool: &PgPool, campaign_id: &str) -> Result<Value> {
    let counts = query(
        "SELECT delivered, dismissed, engaged, claimed, rewards_planck::TEXT AS rewards
         FROM campaigns WHERE campaign_id = $1",
    )
    .bind(campaign_id)
    .fetch_optional(pool)
    .await?;

    let rows = query(
        "SELECT wallet, delivered_block, record_id, engaged_block IS NOT NULL AS engaged
         FROM inbox_records
         WHERE campaign_id = $1 AND delivered_block IS NOT NULL
         ORDER BY delivered_block DESC
         LIMIT 100",
    )
    .bind(campaign_id)
    .fetch_all(pool)
    .await?;

    let count = |col: &str| counts.as_ref().map(|r| r.get::<i32, _>(col) as i64).unwrap_or(0);
    Ok(serde_json::json!({
        "campaignId": campaign_id,
        "totalDelivered": count("delivered"),
        "totalDismissed": count("dismissed"),
        "totalEngaged": count("engaged"),
        "totalClaimed": count("claimed"),
        "totalRewardsPlanck": counts.as_ref().map(|r| r.get::<String, _>("rewards")).unwrap_or_else(|| "0".into()),
        "recentDeliveries": rows.iter().map(|r| serde_json::json!({
            "wallet": r.get::<String, _>("wallet"),
            "deliveredBlock": r.get::<i64, _>("delivered_block"),
            "recordId": r.get::<String, _>("record_id"),
            "engaged": r.get::<bool, _>("engaged"),
        })).collect::<Vec<_>>(),
    }))
}
