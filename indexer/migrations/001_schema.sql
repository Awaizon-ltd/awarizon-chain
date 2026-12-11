-- ═══════════════════════════════════════════════════════════════════════════
-- Awarizon indexer schema, version 2.
--
-- What it stores, in three tiers:
--
--   1. Rolling window — data that only matters while it's recent.
--      `blocks` keeps the last RETAIN_BLOCKS blocks (default ≈30 days) for the
--      explorer's "latest blocks" view. Older block headers live on the node.
--
--   2. Permanent, compact history — the things people look up.
--      User transactions (by hash and by sender), RIZ and token transfers,
--      app deliveries and engagement, campaigns, swaps, NFT activity,
--      identity and staking events. One narrow row per fact: no copies of
--      the block hash, no raw JSON, no surrogate ids, hashes as 32-byte BYTEA.
--
--   3. Current state and rollups — answers that would otherwise need scans.
--      Pools, collections, items, assets, holders, wallet targeting profiles,
--      known accounts, per-campaign counters, hourly price candles and daily
--      chain statistics. These grow with the number of things, not with time.
--
-- Not stored at all: the generic event log, inherent extrinsics (the
-- per-block timestamp), decoded call arguments, state/extrinsics roots,
-- parent hashes, per-swap price points and per-swap protocol-fee rows. The
-- node serves all of these on demand, and nothing in the APIs read them.
--
-- Every statement is idempotent, so the file is applied on every start.
-- ═══════════════════════════════════════════════════════════════════════════

-- Hashes are stored as raw bytes; this renders them back as "0x…" hex.
CREATE OR REPLACE FUNCTION hex0x(b BYTEA) RETURNS TEXT
  LANGUAGE sql IMMUTABLE PARALLEL SAFE
  AS $$ SELECT '0x' || encode(b, 'hex') $$;

CREATE TABLE IF NOT EXISTS schema_meta (
  id      INTEGER PRIMARY KEY DEFAULT 1 CHECK (id = 1),
  version INTEGER NOT NULL
);
INSERT INTO schema_meta (id, version) VALUES (1, 2) ON CONFLICT (id) DO NOTHING;

CREATE TABLE IF NOT EXISTS indexer_state (
  id                  INTEGER PRIMARY KEY DEFAULT 1 CHECK (id = 1),
  last_indexed_block  BIGINT NOT NULL DEFAULT 0,
  last_indexed_hash   TEXT,
  started_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
  updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
INSERT INTO indexer_state (id, last_indexed_block) VALUES (1, 0) ON CONFLICT (id) DO NOTHING;

-- ── Tier 1: rolling window ─────────────────────────────────────────────────

CREATE TABLE IF NOT EXISTS blocks (
  block_number    BIGINT PRIMARY KEY,
  block_hash      BYTEA NOT NULL,
  timestamp_ms    BIGINT,
  extrinsic_count INTEGER NOT NULL,
  event_count     INTEGER NOT NULL,
  tx_count        INTEGER NOT NULL      -- signed (user) transactions only
);

-- ── Tier 2: permanent history ──────────────────────────────────────────────

-- Signed extrinsics only. Inherents (Timestamp.set every block) are skipped:
-- they are a fixed per-block cost that nobody searches for.
CREATE TABLE IF NOT EXISTS transactions (
  block_number    BIGINT NOT NULL,
  extrinsic_index INTEGER NOT NULL,
  tx_hash         BYTEA NOT NULL,
  signer          TEXT NOT NULL,
  call            TEXT NOT NULL,        -- "Pallet.method"
  success         BOOLEAN NOT NULL,
  PRIMARY KEY (block_number, extrinsic_index)
);
CREATE INDEX IF NOT EXISTS transactions_hash   ON transactions (tx_hash);
CREATE INDEX IF NOT EXISTS transactions_signer ON transactions (signer, block_number DESC);

CREATE TABLE IF NOT EXISTS transfers (
  block_number    BIGINT NOT NULL,
  event_index     INTEGER NOT NULL,
  extrinsic_hash  BYTEA,
  from_address    TEXT NOT NULL,
  to_address      TEXT NOT NULL,
  amount_planck   NUMERIC(39, 0) NOT NULL,
  timestamp_ms    BIGINT,
  PRIMARY KEY (block_number, event_index)
);
CREATE INDEX IF NOT EXISTS transfers_from ON transfers (from_address, block_number DESC);
CREATE INDEX IF NOT EXISTS transfers_to   ON transfers (to_address, block_number DESC);

-- event_type: 'registered' | 'updated' | 'reputation_updated' | 'name_transferred'
CREATE TABLE IF NOT EXISTS identity_events (
  block_number      BIGINT NOT NULL,
  extrinsic_hash    BYTEA,
  event_type        TEXT NOT NULL,
  account           TEXT NOT NULL,
  riz_name          TEXT,
  new_score         INTEGER,
  transferred_from  TEXT,
  transferred_to    TEXT,
  timestamp_ms      BIGINT
);
CREATE INDEX IF NOT EXISTS identity_account  ON identity_events (account, block_number DESC);
CREATE INDEX IF NOT EXISTS identity_riz_name ON identity_events (riz_name) WHERE riz_name IS NOT NULL;

-- One row per campaign, with its lifecycle and running counters. Replaces
-- the old append-only campaign_events log (a campaign only ever has a
-- "created" and at most one "ended" event, so a row holds both).
CREATE TABLE IF NOT EXISTS campaigns (
  campaign_id     TEXT PRIMARY KEY,
  developer       TEXT,
  created_block   BIGINT,
  created_ts      BIGINT,
  created_tx      BYTEA,
  ended_block     BIGINT,
  ended_ts        BIGINT,
  ended_tx        BYTEA,
  end_reason      TEXT,                 -- 'terminated' | 'expired'
  delivered       INTEGER NOT NULL DEFAULT 0,
  dismissed       INTEGER NOT NULL DEFAULT 0,
  engaged         INTEGER NOT NULL DEFAULT 0,
  claimed         INTEGER NOT NULL DEFAULT 0,
  rewards_planck  NUMERIC(39, 0) NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS campaigns_developer ON campaigns (developer, created_block DESC);
CREATE INDEX IF NOT EXISTS campaigns_created   ON campaigns (created_block DESC);

-- One row per inbox record (one app delivered to one wallet), carrying every
-- step it went through. Replaces inbox_events (up to four rows per record)
-- and campaign_deliveries (a second copy of every delivery).
CREATE TABLE IF NOT EXISTS inbox_records (
  record_id        TEXT PRIMARY KEY,
  wallet           TEXT NOT NULL,
  campaign_id      TEXT,
  delivered_block  BIGINT,
  delivered_ts     BIGINT,
  delivered_tx     BYTEA,
  dismissed_block  BIGINT,
  dismissed_ts     BIGINT,
  engaged_block    BIGINT,
  engaged_ts       BIGINT,
  claimed_block    BIGINT,
  claimed_ts       BIGINT,
  reward_planck    NUMERIC(39, 0)
);
CREATE INDEX IF NOT EXISTS inbox_wallet   ON inbox_records (wallet, delivered_block DESC);
CREATE INDEX IF NOT EXISTS inbox_campaign ON inbox_records (campaign_id, wallet) WHERE campaign_id IS NOT NULL;

-- Validator and delegator actions. Per-transaction fee deposits are not
-- stored (they are one row per transaction and were never read).
-- event_type: 'validator_registered' | 'validator_deactivated' | 'delegated'
--   | 'undelegated' | 'slashed' | 'misbehavior_slashed' | 'commission_updated'
--   | 'epoch_election_completed' | 'rewards_distributed'
--   | 'validator_reward_claimed' | 'delegator_reward_claimed'
--   | 'delegator_compensated' | 'yield_reserve_emission'
CREATE TABLE IF NOT EXISTS staking_events (
  block_number    BIGINT NOT NULL,
  extrinsic_hash  BYTEA,
  event_type      TEXT NOT NULL,
  delegator       TEXT,
  validator       TEXT,
  amount_planck   NUMERIC(39, 0),
  epoch           BIGINT,
  commission      INTEGER,
  timestamp_ms    BIGINT
);
CREATE INDEX IF NOT EXISTS staking_delegator ON staking_events (delegator, block_number DESC) WHERE delegator IS NOT NULL;
CREATE INDEX IF NOT EXISTS staking_validator ON staking_events (validator, block_number DESC) WHERE validator IS NOT NULL;

-- DEX swaps — direct (Swapped) or multi-hop (MultiHopSwapped). Multi-hop rows
-- have no fee/reserve/price breakdown (the per-hop events carry that).
CREATE TABLE IF NOT EXISTS dex_swaps (
  block_number        BIGINT NOT NULL,
  event_index         INTEGER NOT NULL,
  extrinsic_hash      BYTEA,
  trader              TEXT NOT NULL,
  asset_in            TEXT NOT NULL,
  asset_out           TEXT NOT NULL,
  amount_in           NUMERIC(39, 0) NOT NULL,
  amount_out          NUMERIC(39, 0) NOT NULL,
  fee                 NUMERIC(39, 0),
  protocol_fee        NUMERIC(39, 0),
  protocol_fee_burned BOOLEAN,
  reserve_a           NUMERIC(39, 0),
  reserve_b           NUMERIC(39, 0),
  price_a_per_b       NUMERIC(39, 0),
  price_b_per_a       NUMERIC(39, 0),
  is_multi_hop        BOOLEAN NOT NULL DEFAULT false,
  hop_path            TEXT,             -- JSON array of assets, multi-hop only
  timestamp_ms        BIGINT,
  PRIMARY KEY (block_number, event_index)
);
CREATE INDEX IF NOT EXISTS dex_swaps_trader ON dex_swaps (trader, block_number DESC);

CREATE TABLE IF NOT EXISTS dex_liquidity_events (
  block_number        BIGINT NOT NULL,
  event_index         INTEGER NOT NULL,
  extrinsic_hash      BYTEA,
  event_type          TEXT NOT NULL,    -- 'added' | 'removed'
  asset_a             TEXT NOT NULL,
  asset_b             TEXT NOT NULL,
  provider            TEXT NOT NULL,
  amount_a            NUMERIC(39, 0) NOT NULL,
  amount_b            NUMERIC(39, 0) NOT NULL,
  lp_amount           NUMERIC(39, 0) NOT NULL,
  reserve_a           NUMERIC(39, 0),
  reserve_b           NUMERIC(39, 0),
  lp_total_supply     NUMERIC(39, 0),
  timestamp_ms        BIGINT,
  PRIMARY KEY (block_number, event_index)
);
CREATE INDEX IF NOT EXISTS dex_liquidity_provider ON dex_liquidity_events (provider, block_number DESC);

-- event_type: 'create' | 'mint' | 'transfer' | 'burn' | 'list' | 'delist'
--   | 'sale' | 'owner_changed' | 'destroy'
CREATE TABLE IF NOT EXISTS nft_events (
  block_number      BIGINT NOT NULL,
  event_index       INTEGER NOT NULL,
  extrinsic_hash    BYTEA,
  event_type        TEXT NOT NULL,
  collection_id     BIGINT NOT NULL,
  item_id           BIGINT,
  from_address      TEXT,
  to_address        TEXT,
  price             NUMERIC(39, 0),
  timestamp_ms      BIGINT,
  PRIMARY KEY (block_number, event_index)
);
CREATE INDEX IF NOT EXISTS nft_events_collection ON nft_events (collection_id, block_number DESC);
CREATE INDEX IF NOT EXISTS nft_events_from ON nft_events (from_address, block_number DESC) WHERE from_address IS NOT NULL;
CREATE INDEX IF NOT EXISTS nft_events_to   ON nft_events (to_address, block_number DESC) WHERE to_address IS NOT NULL;
CREATE INDEX IF NOT EXISTS nft_events_type ON nft_events (event_type, block_number DESC);

-- Issued (mint, from_address NULL) / Transferred / Burned (to_address NULL).
CREATE TABLE IF NOT EXISTS asset_transfers (
  block_number   BIGINT NOT NULL,
  event_index    INTEGER NOT NULL,
  extrinsic_hash BYTEA,
  asset_id       BIGINT NOT NULL,
  from_address   TEXT,
  to_address     TEXT,
  amount         NUMERIC(39, 0) NOT NULL,
  timestamp_ms   BIGINT,
  PRIMARY KEY (block_number, event_index)
);
CREATE INDEX IF NOT EXISTS asset_transfers_asset ON asset_transfers (asset_id, block_number DESC);
CREATE INDEX IF NOT EXISTS asset_transfers_from  ON asset_transfers (from_address, block_number DESC) WHERE from_address IS NOT NULL;
CREATE INDEX IF NOT EXISTS asset_transfers_to    ON asset_transfers (to_address, block_number DESC) WHERE to_address IS NOT NULL;

-- ── Tier 3: current state and rollups ──────────────────────────────────────

-- Every address the indexer has seen act or receive something. Makes "all
-- wallets" and "first seen" a primary-key lookup instead of a scan over
-- every transfer ever made.
CREATE TABLE IF NOT EXISTS accounts (
  address            TEXT PRIMARY KEY,
  first_seen_block   BIGINT NOT NULL,
  last_active_block  BIGINT NOT NULL
);

-- One row per day (UTC). Feeds activity charts and the all-time totals in
-- /stats without counting rows in the big tables.
CREATE TABLE IF NOT EXISTS daily_stats (
  day                  DATE PRIMARY KEY,
  blocks               INTEGER NOT NULL DEFAULT 0,
  transactions         INTEGER NOT NULL DEFAULT 0,
  failed_transactions  INTEGER NOT NULL DEFAULT 0,
  transfers            INTEGER NOT NULL DEFAULT 0,
  transfer_volume      NUMERIC(39, 0) NOT NULL DEFAULT 0,
  new_accounts         INTEGER NOT NULL DEFAULT 0,
  deliveries           INTEGER NOT NULL DEFAULT 0,
  engagements          INTEGER NOT NULL DEFAULT 0,
  rewards_claimed      NUMERIC(39, 0) NOT NULL DEFAULT 0,
  swaps                INTEGER NOT NULL DEFAULT 0
);

-- Hourly OHLC per pool. Replaces one price row per swap.
CREATE TABLE IF NOT EXISTS dex_price_candles (
  asset_a         TEXT NOT NULL,
  asset_b         TEXT NOT NULL,
  bucket_ms       BIGINT NOT NULL,      -- start of the hour, unix ms
  open_a_per_b    NUMERIC(39, 0) NOT NULL,
  high_a_per_b    NUMERIC(39, 0) NOT NULL,
  low_a_per_b     NUMERIC(39, 0) NOT NULL,
  close_a_per_b   NUMERIC(39, 0) NOT NULL,
  close_b_per_a   NUMERIC(39, 0) NOT NULL,
  first_block     BIGINT NOT NULL,
  last_block      BIGINT NOT NULL,
  updates         INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (asset_a, asset_b, bucket_ms)
);

-- asset_a/asset_b are "native" (RIZ) or "token:<id>", in the pallet's sorted
-- PoolId order.
CREATE TABLE IF NOT EXISTS dex_pools (
  asset_a             TEXT NOT NULL,
  asset_b             TEXT NOT NULL,
  lp_asset_id         INTEGER NOT NULL,
  reserve_a           NUMERIC(39, 0) NOT NULL DEFAULT 0,
  reserve_b           NUMERIC(39, 0) NOT NULL DEFAULT 0,
  lp_total_supply     NUMERIC(39, 0) NOT NULL DEFAULT 0,
  total_volume        NUMERIC(39, 0) NOT NULL DEFAULT 0,
  total_fees          NUMERIC(39, 0) NOT NULL DEFAULT 0,
  total_burned        NUMERIC(39, 0) NOT NULL DEFAULT 0,
  creator             TEXT,
  created_block       BIGINT NOT NULL,
  last_updated_block  BIGINT NOT NULL,
  PRIMARY KEY (asset_a, asset_b)
);

-- total_items/listed_items/total_volume/floor_price are kept in sync by the
-- item-level queries in db/queries.rs.
CREATE TABLE IF NOT EXISTS nft_collections (
  collection_id       BIGINT PRIMARY KEY,
  owner               TEXT NOT NULL,
  creator             TEXT,
  metadata_uri        TEXT,
  name                TEXT,
  image_url           TEXT,
  banner_url          TEXT,
  description         TEXT,
  total_items         BIGINT NOT NULL DEFAULT 0,
  listed_items        BIGINT NOT NULL DEFAULT 0,
  total_volume        NUMERIC(39, 0) NOT NULL DEFAULT 0,
  floor_price         NUMERIC(39, 0),
  max_supply          BIGINT,
  created_block       BIGINT NOT NULL,
  last_updated_block  BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS nft_collections_owner  ON nft_collections (owner);
CREATE INDEX IF NOT EXISTS nft_collections_volume ON nft_collections (total_volume DESC);

CREATE TABLE IF NOT EXISTS nft_items (
  collection_id       BIGINT NOT NULL,
  item_id             BIGINT NOT NULL,
  owner               TEXT NOT NULL,
  metadata_uri        TEXT,
  name                TEXT,
  image_url           TEXT,
  description         TEXT,
  listed              BOOLEAN NOT NULL DEFAULT false,
  price               NUMERIC(39, 0),
  whitelisted_buyer   TEXT,
  minted_block        BIGINT NOT NULL,
  last_updated_block  BIGINT NOT NULL,
  burned              BOOLEAN NOT NULL DEFAULT false,
  PRIMARY KEY (collection_id, item_id)
);
CREATE INDEX IF NOT EXISTS nft_items_owner  ON nft_items (owner);
CREATE INDEX IF NOT EXISTS nft_items_listed ON nft_items (collection_id, price) WHERE listed AND NOT burned;

CREATE TABLE IF NOT EXISTS assets (
  asset_id           BIGINT PRIMARY KEY,
  creator            TEXT,
  owner              TEXT NOT NULL,
  name               TEXT,
  symbol             TEXT,
  decimals           SMALLINT NOT NULL DEFAULT 0,
  is_frozen          BOOLEAN NOT NULL DEFAULT false,
  total_supply       NUMERIC(39, 0) NOT NULL DEFAULT 0,
  holder_count       BIGINT NOT NULL DEFAULT 0,
  destroyed          BOOLEAN NOT NULL DEFAULT false,
  created_block      BIGINT NOT NULL,
  last_updated_block BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS assets_owner ON assets (owner);

CREATE TABLE IF NOT EXISTS asset_holders (
  asset_id           BIGINT NOT NULL,
  address            TEXT NOT NULL,
  balance            NUMERIC(39, 0) NOT NULL DEFAULT 0,
  last_updated_block BIGINT NOT NULL,
  PRIMARY KEY (asset_id, address)
);
CREATE INDEX IF NOT EXISTS asset_holders_balance ON asset_holders (asset_id, balance DESC) WHERE balance > 0;
CREATE INDEX IF NOT EXISTS asset_holders_address ON asset_holders (address) WHERE balance > 0;

-- Campaign targeting pool, from AwarizonState.update_wallet_index call
-- arguments (the WalletIndexUpdated event only carries the address).
-- category_history: 0=DeFi 1=Gaming 2=Social 3=Productivity 4=Infrastructure
--   5=DigitalAssets 6=DeveloperTools 7=Education
CREATE TABLE IF NOT EXISTS wallet_index (
  address             TEXT PRIMARY KEY,
  wallet_age_days     INTEGER NOT NULL DEFAULT 0,
  activity_count      INTEGER NOT NULL DEFAULT 0,
  category_history    INTEGER[] NOT NULL DEFAULT '{}',
  region_code         SMALLINT NOT NULL DEFAULT 0,
  is_active           BOOLEAN NOT NULL DEFAULT true,
  first_indexed_block BIGINT NOT NULL DEFAULT 0,
  last_indexed_block  BIGINT NOT NULL DEFAULT 0,
  updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS wallet_index_activity ON wallet_index (activity_count DESC) WHERE is_active;
CREATE INDEX IF NOT EXISTS wallet_index_region   ON wallet_index (region_code) WHERE is_active;
CREATE INDEX IF NOT EXISTS wallet_index_category ON wallet_index USING GIN (category_history);
