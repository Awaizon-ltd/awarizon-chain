// AwarizonState pallet — inbox extrinsics
// call_index 4: deliver_to_inbox(wallet, campaign_id) — campaign's developer only; record id is derived on chain
// call_index 6: dismiss_inbox_record(record_id)
// call_index 7: attest_engagement(wallet, record_id, session_duration_seconds, interaction_count)
//                — signed by the campaign's developer or its attester; allocates the reward
//                  from the campaign's reward budget
// call_index 8: claim_reward(record_id)
// call_index 9: update_wallet_index(category_history, region_code) — age/activity come from chain data
// call_index 22: clear_wallet_index()

import { ApiPromise } from '@polkadot/api'
import type { SubmittableExtrinsic } from '@polkadot/api/types'
import type { ISubmittableResult } from '@polkadot/types/types'

export function buildDeliverToInbox(
  api: ApiPromise,
  wallet: string,      // SS58 address of target wallet
  campaignId: string   // [u8; 32] 0x hex
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.deliverToInbox(wallet, campaignId)
}

export function buildDismissInboxRecord(
  api: ApiPromise,
  recordId: string  // [u8; 32] 0x hex
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.dismissInboxRecord(recordId)
}

export function buildAttestEngagement(
  api: ApiPromise,
  wallet: string,                 // SS58 address of the engaged user
  recordId: string,               // [u8; 32] 0x hex
  sessionDurationSeconds: number, // u32, must be >= MIN_SESSION_SECONDS (120)
  interactionCount: number        // u32, must be >= MIN_INTERACTIONS (5)
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.attestEngagement(
    wallet,
    recordId,
    sessionDurationSeconds,
    interactionCount
  )
}

export function buildClaimReward(
  api: ApiPromise,
  recordId: string  // [u8; 32] 0x hex
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.claimReward(recordId)
}

export function buildUpdateWalletIndex(
  api: ApiPromise,
  categoryHistory: number[],   // BoundedVec<u8, 8> — AppCategory IDs
  regionCode: number           // u8
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.updateWalletIndex(categoryHistory, regionCode)
}

// Opt out of targeting (removes the wallet's index entry).
export function buildClearWalletIndex(
  api: ApiPromise
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.clearWalletIndex()
}
