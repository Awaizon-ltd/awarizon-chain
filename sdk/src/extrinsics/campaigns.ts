// AwarizonState pallet — campaign extrinsics
// call_index 3:  create_campaign(campaign_id, manifest_hash, targeting, duration_days, max_deliveries)
// call_index 5:  terminate_campaign(campaign_id)
// call_index 10: advance_epoch()
// call_index 11: expire_campaign(campaign_id)
// call_index 12: reset_daily_engagement()
// call_index 16: trigger_campaign_delivery(campaign_id)
// call_index 26: set_attester(attester: Option<AccountId>)
// call_index 27: fund_campaign_rewards(campaign_id, amount)
// call_index 28: request_sponsorship(campaign_id, amount)
// call_index 29: sponsor_campaign(campaign_id, amount)  — governance only
// call_index 30: revoke_sponsorship(campaign_id)         — governance only

import { ApiPromise } from '@polkadot/api'
import type { SubmittableExtrinsic } from '@polkadot/api/types'
import type { ISubmittableResult } from '@polkadot/types/types'
import type { TargetingCriteria } from '../types'

export function buildCreateCampaign(
  api: ApiPromise,
  campaignId: string,           // [u8; 32] 0x hex
  manifestHash: string,          // [u8; 32] 0x hex
  targeting: TargetingCriteria,
  durationDays: number,          // u32, 1–90
  maxDeliveries: bigint          // u64
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.createCampaign(
    campaignId,
    manifestHash,
    targeting,
    durationDays,
    maxDeliveries
  )
}

export function buildTerminateCampaign(
  api: ApiPromise,
  campaignId: string  // [u8; 32] 0x hex
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.terminateCampaign(campaignId)
}

export function buildExpireCampaign(
  api: ApiPromise,
  campaignId: string  // [u8; 32] 0x hex
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.expireCampaign(campaignId)
}

export function buildAdvanceEpoch(
  api: ApiPromise
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.advanceEpoch()
}

export function buildResetDailyEngagement(
  api: ApiPromise
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.resetDailyEngagement()
}

// Protocol-run delivery: the developer signs once, the chain reserves an escrow
// of fee × min(remaining cap, indexed wallets), then delivers in on_idle batches
// to every matching wallet. Unused escrow is refunded when the campaign ends.
export function buildTriggerCampaignDelivery(
  api: ApiPromise,
  campaignId: string  // [u8; 32] 0x hex
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.triggerCampaignDelivery(campaignId)
}

// Authorize an account (e.g. your app backend's key) to attest engagements for
// all your campaigns. Pass null to revoke.
export function buildSetAttester(
  api: ApiPromise,
  attester: string | null  // SS58 address
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.setAttester(attester)
}

// Reserve `amount` planck as the campaign's engagement reward budget. Each
// attested engagement allocates one reward from it; whatever is unallocated
// is refunded when the campaign ends.
export function buildFundCampaignRewards(
  api: ApiPromise,
  campaignId: string,  // [u8; 32] 0x hex
  amount: bigint       // u128 planck
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.fundCampaignRewards(campaignId, amount)
}

// Ask governance for reward assistance from the 200M RIZ engagement pool.
export function buildRequestSponsorship(
  api: ApiPromise,
  campaignId: string,  // [u8; 32] 0x hex
  amount: bigint       // u128 planck, at most 1,000,000 RIZ
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.requestSponsorship(campaignId, amount)
}

// Governance (wrap in sudo): grant engagement-pool assistance to a campaign.
export function buildSponsorCampaign(
  api: ApiPromise,
  campaignId: string,
  amount: bigint
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.sponsorCampaign(campaignId, amount)
}

// Governance (wrap in sudo): withdraw a campaign's unallocated assistance.
export function buildRevokeSponsorship(
  api: ApiPromise,
  campaignId: string
): SubmittableExtrinsic<'promise', ISubmittableResult> {
  return api.tx.awarizonState.revokeSponsorship(campaignId)
}
