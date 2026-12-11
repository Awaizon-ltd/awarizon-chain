use super::{events, NodeClient};
use crate::db::queries::{self, BlockTally};
use crate::db::sqlx_compat::PgPool;
use crate::decode;
use crate::notifications::NotificationService;
use anyhow::Result;
use std::collections::HashMap;
use subxt::blocks::Block;
use subxt::events::Phase;
use subxt::ext::codec::Decode;
use subxt::utils::{AccountId32, MultiAddress};
use subxt::SubstrateConfig;
use tokio::sync::broadcast;

pub async fn process_block(
    pool: &PgPool,
    notifier: &NotificationService,
    block: Block<SubstrateConfig, NodeClient>,
    block_tx: &broadcast::Sender<serde_json::Value>,
) -> Result<()> {
    let block_number = block.number() as i64;
    let block_hash = format!("{:?}", block.hash());

    let extrinsics = block.extrinsics().await?;
    let block_events = block.events().await?;

    // Success/failure per extrinsic comes from the System.ExtrinsicSuccess /
    // System.ExtrinsicFailed event at that extrinsic's phase — only known
    // once we've looked at events, not from the extrinsic itself.
    let mut success_by_index: HashMap<u32, bool> = HashMap::new();
    for ev in block_events.iter().flatten() {
        if let Phase::ApplyExtrinsic(idx) = ev.phase() {
            if ev.pallet_name() == "System" {
                match ev.variant_name() {
                    "ExtrinsicSuccess" => {
                        success_by_index.insert(idx, true);
                    }
                    "ExtrinsicFailed" => {
                        success_by_index.insert(idx, false);
                    }
                    _ => {}
                }
            }
        }
    }

    // Timestamp.set(now) carries the block's wall-clock time.
    let mut timestamp_ms: Option<i64> = None;
    for ext in extrinsics.iter() {
        if ext.pallet_name().ok().as_deref() == Some("Timestamp")
            && ext.variant_name().ok().as_deref() == Some("set")
        {
            if let Ok(fields) = ext.field_values() {
                timestamp_ms = decode::field_u64(&fields, "now").map(|n| n as i64);
            }
            break;
        }
    }

    // Decode every event once; the tally and the routing below both use it.
    let mut decoded = Vec::new();
    for (idx, ev) in block_events.iter().enumerate() {
        let ev = match ev {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("Failed to decode event {} in block {}: {}", idx, block_number, e);
                continue;
            }
        };
        let pallet = ev.pallet_name().to_string();
        let method = ev.variant_name().to_string();
        let fields = match ev.field_values() {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(
                    "Failed to decode fields for {}.{} in block {}: {}",
                    pallet, method, block_number, e
                );
                continue;
            }
        };
        let phase_idx = match ev.phase() {
            Phase::ApplyExtrinsic(i) => Some(i),
            _ => None,
        };
        decoded.push((idx as i32, pallet, method, phase_idx, fields));
    }

    let ext_hashes: HashMap<u32, String> =
        extrinsics.iter().map(|e| (e.index(), format!("{:?}", e.hash()))).collect();
    let signed: Vec<_> = extrinsics.iter().filter(|e| e.is_signed()).collect();

    let tally = tally_block(&decoded, &signed, &success_by_index);
    let extrinsic_count = extrinsics.len() as i32;
    let event_count = block_events.len() as i32;

    queries::insert_block(pool, block_number, &block_hash, extrinsic_count, event_count, timestamp_ms, &tally).await?;

    for ext in &signed {
        let idx = ext.index();
        let pallet = ext.pallet_name().unwrap_or("Unknown").to_string();
        let method = ext.variant_name().unwrap_or("unknown").to_string();
        let success = success_by_index.get(&idx).copied().unwrap_or(true);
        let Some(signer) = signer_ss58(ext) else { continue };

        queries::insert_transaction(
            pool,
            block_number,
            idx as i32,
            &ext_hashes[&idx],
            &signer,
            &format!("{pallet}.{method}"),
            success,
        )
        .await?;

        // `AwarizonState.update_wallet_index`'s targeting fields
        // (category_history/region_code) are call arguments, not `WalletIndexUpdated` event fields — that event
        // only carries the wallet address — so this is indexed from the
        // extrinsic here rather than through the per-event routing.
        if success && pallet == "AwarizonState" && method == "update_wallet_index" {
            if let Ok(fields) = ext.field_values() {
                // Age and activity are no longer self-reported: the chain
                // computes them (days since opt-in, account nonce) when it
                // matches targeting. The columns are kept, zeroed.
                let wallet_age_days = 0u32;
                let activity_count = 0u32;
                let region_code = decode::field_u8(&fields, "region_code").unwrap_or(0);
                let category_history: Vec<i32> = decode::field_u8_vec(&fields, "category_history")
                    .unwrap_or_default()
                    .iter()
                    .map(|&c| c as i32)
                    .collect();

                queries::upsert_wallet_index(
                    pool,
                    &signer,
                    wallet_age_days as i32,
                    activity_count as i32,
                    &category_history,
                    region_code as i16,
                    block_number,
                )
                .await?;

                if let Err(e) = notifier.cache().del_pattern("idx:walletindex:*").await {
                    tracing::warn!("Failed to invalidate cache pattern idx:walletindex:*: {}", e);
                }
                if let Err(e) = notifier.cache().del_pattern("idx:targeting:*").await {
                    tracing::warn!("Failed to invalidate cache pattern idx:targeting:*: {}", e);
                }
            }
        }
    }

    // Only events with a domain table are stored; the rest live on the node.
    for (idx, pallet, method, phase_idx, fields) in &decoded {
        let extrinsic_hash = phase_idx.and_then(|i| ext_hashes.get(&i)).map(String::as_str);
        events::route_event(
            pool,
            notifier,
            block_number,
            *idx,
            extrinsic_hash,
            pallet,
            method,
            fields,
            timestamp_ms,
        )
        .await?;
    }

    queries::update_last_indexed_block(pool, block_number, &block_hash).await?;

    let _ = block_tx.send(serde_json::json!({
        "type": "block",
        "blockNumber": block_number,
        "blockHash": block_hash,
        "extrinsicCount": extrinsic_count,
        "eventCount": event_count,
        "transactionCount": tally.transactions,
        "timestamp": timestamp_ms,
    }));

    Ok(())
}

/// SS58 address of a signed extrinsic's sender. The runtime's `Address` is
/// `MultiAddress<AccountId32, ()>`; only the `Id` variant names an account.
fn signer_ss58(ext: &subxt::blocks::ExtrinsicDetails<SubstrateConfig, NodeClient>) -> Option<String> {
    if !ext.is_signed() {
        return None;
    }
    let mut bytes = ext.address_bytes()?;
    match MultiAddress::<AccountId32, ()>::decode(&mut bytes).ok()? {
        MultiAddress::Id(id) => Some(id.to_string()),
        _ => None,
    }
}

type DecodedEvent = (i32, String, String, Option<u32>, scale_value::Composite<u32>);

/// Counts what this block adds to the day's totals in `daily_stats`.
fn tally_block(
    events: &[DecodedEvent],
    signed: &[subxt::blocks::ExtrinsicDetails<SubstrateConfig, NodeClient>],
    success_by_index: &HashMap<u32, bool>,
) -> BlockTally {
    let mut t = BlockTally {
        transactions: signed.len() as i32,
        failed_transactions: signed
            .iter()
            .filter(|e| success_by_index.get(&e.index()) == Some(&false))
            .count() as i32,
        ..Default::default()
    };

    // A multi-hop swap also emits one Swapped per hop; count it once.
    let multi_hop_exts: std::collections::HashSet<u32> = events
        .iter()
        .filter(|(_, p, m, _, _)| p == "AwarizonDex" && m == "MultiHopSwapped")
        .filter_map(|(_, _, _, phase, _)| *phase)
        .collect();

    for (_, pallet, method, phase, fields) in events {
        match (pallet.as_str(), method.as_str()) {
            ("Balances", "Transfer") => {
                t.transfers += 1;
                t.transfer_volume = t.transfer_volume.saturating_add(decode::field_u128(fields, "amount").unwrap_or(0));
            }
            ("System", "NewAccount") => t.new_accounts += 1,
            ("AwarizonState", "AppDelivered") => t.deliveries += 1,
            ("AwarizonState", "EngagementSubmitted") => t.engagements += 1,
            ("AwarizonState", "RewardClaimed") => {
                t.rewards_claimed = t.rewards_claimed.saturating_add(decode::field_u128(fields, "amount").unwrap_or(0));
            }
            ("AwarizonDex", "MultiHopSwapped") => t.swaps += 1,
            ("AwarizonDex", "Swapped") if !phase.is_some_and(|i| multi_hop_exts.contains(&i)) => t.swaps += 1,
            _ => {}
        }
    }
    t
}
