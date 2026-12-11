// This file is part of Substrate.

// Copyright (C) Parity Technologies (UK) Ltd.
// SPDX-License-Identifier: Apache-2.0

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
// 	http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use crate::{
	AccountId, AwarizonConsensusConfig, BalancesConfig, RuntimeGenesisConfig, SessionConfig, SessionKeys,
	SudoConfig, VestingConfig,
};
use alloc::{vec, vec::Vec};
use frame_support::{build_struct_json_patch, PalletId};
use hex_literal::hex;
use serde_json::Value;
use sp_consensus_aura::sr25519::AuthorityId as AuraId;
use sp_consensus_grandpa::AuthorityId as GrandpaId;
use sp_core::hashing::blake2_256;
use sp_genesis_builder::{self, PresetId};
use sp_runtime::traits::AccountIdConversion;

/// Deterministic placeholder account: `blake2_256(seed)` used directly as an
/// `AccountId32`. No ML-DSA key hashes to this, so nobody can sign for it.
/// It's used for allocation buckets that need a stable, derivable address
/// before real keys exist. `pub` so `node/src/awarizon_rpc.rs` can re-derive
/// the same addresses from the same seeds.
pub fn awarizon_account(seed: &[u8]) -> AccountId {
	AccountId::new(blake2_256(seed))
}

fn engagement_pool_account() -> AccountId {
	PalletId(*b"awz/engp").into_account_truncating()
}

/// Well-known ML-DSA-65 development accounts (`//Alice`, `//Bob`, ...). Their
/// keys are public, so they're NOT for any real deployment.
pub use awarizon_pq::dev::{alice, bob, charlie, dave};

fn team_account() -> AccountId {
	awarizon_account(b"team_allocation")
}

fn advisor_account() -> AccountId {
	awarizon_account(b"advisor_pool")
}

fn liquidity_account() -> AccountId {
	awarizon_account(b"liquidity_reserve")
}

fn airdrop_account() -> AccountId {
	awarizon_account(b"airdrop_pool")
}

/// Self-stake each genesis validator is registered with (the runtime's MinValidatorStake).
const GENESIS_VALIDATOR_STAKE_RIZ: u128 = 100_000;

fn session_keys(aura: AuraId, grandpa: GrandpaId) -> SessionKeys {
	SessionKeys { aura, grandpa }
}

// Returns the genesis config presets populated with given parameters.
// `initial_authorities` are (validator account, Aura key, GRANDPA key). Each is
// registered in AwarizonConsensus with GENESIS_VALIDATOR_STAKE_RIZ reserved,
// and its keys are set in pallet_session, which hands them to Aura/GRANDPA.
fn testnet_genesis(
	initial_authorities: Vec<(AccountId, AuraId, GrandpaId)>,
	endowed_accounts: Vec<AccountId>,
	root: AccountId,
) -> Value {
	let riz: u128 = crate::UNIT; // 1 RIZ, 18 decimals
	let mut balances: Vec<(AccountId, u128)> = endowed_accounts
		.iter()
		.cloned()
		// Was `1u128 << 60` — a fixed bit-pattern, not UNIT-relative, so it
		// meant ~1.15M RIZ under the old 12-decimal UNIT but would silently
		// shrink to ~1.15 RIZ under the new 18-decimal one. Rewritten to
		// stay a generous, obviously-intentional dev endowment either way.
		.map(|k| (k, 1_000_000u128 * riz))
		.collect();
	// Small seed so pallet-controlled accounts exist on chain (module accounts need ED to be created).
	let ed = crate::EXISTENTIAL_DEPOSIT;
	balances.extend(vec![
		(engagement_pool_account(),                                 200_000_000u128 * riz),
		(PalletId(*b"riz/vldr").into_account_truncating(),          250_000_000u128 * riz),
		(awarizon_account(b"developer_fund"),                       100_000_000u128 * riz),
		(awarizon_account(b"foundation_reserve"),                   100_000_000u128 * riz),
		(awarizon_account(b"community_sale"),                       100_000_000u128 * riz),
		(team_account(),                                             50_000_000u128 * riz),
		(advisor_account(),                                          20_000_000u128 * riz),
		(liquidity_account(),                                        50_000_000u128 * riz),
		(airdrop_account(),                                          10_000_000u128 * riz),
		(PalletId(*b"riz/fees").into_account_truncating(),          ed),
		(PalletId(*b"riz/insr").into_account_truncating(),          ed),
	]);
	build_struct_json_patch!(RuntimeGenesisConfig {
		balances: BalancesConfig { balances },
		vesting: VestingConfig {
			vesting: vec![
				(awarizon_account(b"developer_fund"),     5_184_001u32,  21_024_000u32, 0u128),
				(awarizon_account(b"foundation_reserve"), 10_512_001u32, 31_536_000u32, 0u128),
				(awarizon_account(b"community_sale"),     1u32,          10_368_000u32, 60_000_000u128 * riz),
				(team_account(),                          1u32,          63_072_000u32, 10_000_000u128 * riz),
				(advisor_account(),                       2_592_001u32,  21_024_000u32, 0u128),
			],
		},
		session: SessionConfig {
			keys: initial_authorities
				.iter()
				.map(|(acc, aura, grandpa)| {
					(acc.clone(), acc.clone(), session_keys(aura.clone(), grandpa.clone()))
				})
				.collect::<Vec<_>>(),
		},
		awarizon_consensus: AwarizonConsensusConfig {
			initial_validators: initial_authorities
				.iter()
				.map(|(acc, _, _)| (acc.clone(), GENESIS_VALIDATOR_STAKE_RIZ * riz, 0x01u8, 0x01u8))
				.collect::<Vec<_>>(),
		},
		sudo: SudoConfig { key: Some(root) },
	})
}

/// Awarizon public testnet genesis.
///
/// Token allocation (total ~890M RIZ):
///   200M — Engagement pool (inbox rewards)
///   250M — Yield reserve  (validator rewards)
///   100M — Developer fund  (2yr vest, day 180)
///   100M — Foundation      (3yr vest, day 365)
///   100M — Community sale  (1yr vest, 60M liquid)
///    50M — Team            (6yr vest, 10M liquid)
///    20M — Advisors        (2yr vest, day 90)
///    50M — Liquidity       (no vest, sudo access)
///    10M — Airdrop pool    (no vest, sudo access)
///    10M — Faucet (Bob)    (no vest, testnet use)
///   10K  — Sudo key        (operational)
pub fn public_testnet_genesis() -> Value {
	let riz: u128 = crate::UNIT; // 1 RIZ, 18 decimals
	let ed = crate::EXISTENTIAL_DEPOSIT;

	// ── Session keys ──────────────────────────────
	let aura_key: AuraId =
		sp_core::sr25519::Public::from_raw(hex!("3e840a8482f3bf93c8b1ad1f5dab285893337a0446fe4399de98a7bc7b6c6d55"))
			.into();

	let grandpa_key: GrandpaId =
		sp_core::ed25519::Public::from_raw(hex!("07a1d2318f0df27ccde49b8053f74b908babc4fa0457a3c8f48af610dc048aa3"))
			.into();

	// ── Key accounts ─────────────────────────────
	// PLACEHOLDER — nobody holds a key for this account. Before any real
	// deployment, generate the sudo key with `awarizon-node pq-key generate`
	// and put its account id here.
	let sudo_key: AccountId = awarizon_account(b"sudo_placeholder_REPLACE_BEFORE_REAL_DEPLOY");

	// PLACEHOLDER genesis validator account (holds the bootnode's session keys
	// above). Replace with a real ML-DSA account before deploying; it needs a
	// key to claim validator rewards or unregister.
	let validator: AccountId = awarizon_account(b"genesis_validator_REPLACE_BEFORE_REAL_DEPLOY");

	// Liquidity and airdrop controlled by sudo key
	// Use sudo forceTransfer to distribute these
	let _liquidity_controller = sudo_key.clone();
	let _airdrop_controller = sudo_key.clone();

	// Faucet — the well-known //Bob dev account (publicly known key,
	// intentionally funded, meant for testnet faucet use only).
	let faucet: AccountId = bob();

	// ── Genesis balances ─────────────────────────
	let balances: Vec<(AccountId, u128)> = vec![
		// ── PROTOCOL POOLS ────────────────────────

		// Engagement pool — 200M RIZ
		// PalletId: awz/engp (pallet-controlled)
		// Funds RIZ inbox rewards for app deliveries
		// No vesting — pallet distributes directly
		(engagement_pool_account(), 200_000_000u128 * riz),
		// Yield reserve — 250M RIZ
		// PalletId: riz/vldr (consensus pallet)
		// Emits 15,000 RIZ/day as staking rewards
		// Split: 60% base + 20% perf + 20% stake
		// No vesting — pallet controls emission
		(PalletId(*b"riz/vldr").into_account_truncating(), 250_000_000u128 * riz),
		// ── VESTED ALLOCATIONS ────────────────────

		// Developer fund — 100M RIZ
		// blake2_256("developer_fund")
		// Vesting: starts block 5,184,001 (~180 days)
		// Duration: 21,024,000 blocks (~2 years)
		// Liquid at vest start: 0
		(awarizon_account(b"developer_fund"), 100_000_000u128 * riz),
		// Foundation reserve — 100M RIZ
		// blake2_256("foundation_reserve")
		// Vesting: starts block 10,512,001 (~1 year)
		// Duration: 31,536,000 blocks (~3 years)
		// Liquid at vest start: 0
		(awarizon_account(b"foundation_reserve"), 100_000_000u128 * riz),
		// Community sale — 100M RIZ
		// blake2_256("community_sale")
		// Vesting: starts block 1 (immediate)
		// Duration: 10,368,000 blocks (~360 days)
		// Liquid immediately: 60M RIZ
		// Remaining 40M vests over 360 days
		(awarizon_account(b"community_sale"), 100_000_000u128 * riz),
		// Team allocation — 50M RIZ
		// blake2_256("team_allocation")
		// Vesting: starts block 1 (immediate)
		// Duration: 63,072,000 blocks (~6 years)
		// Liquid immediately: 10M RIZ
		// Remaining 40M vests over 6 years
		(team_account(), 50_000_000u128 * riz),
		// Advisor pool — 20M RIZ
		// blake2_256("advisor_pool")
		// Vesting: starts block 2,592,001 (~90 days)
		// Duration: 21,024,000 blocks (~2 years)
		// Liquid at vest start: 0
		// Advisors receive via sudo forceTransfer
		(advisor_account(), 20_000_000u128 * riz),
		// ── NON-VESTED OPERATIONAL ────────────────

		// Liquidity reserve — 50M RIZ
		// blake2_256("liquidity_reserve")
		// No vesting — for CEX/DEX listings
		// Controlled via sudo forceTransfer
		(liquidity_account(), 50_000_000u128 * riz),
		// Airdrop pool — 10M RIZ
		// blake2_256("airdrop_pool")
		// No vesting — distributed to community
		// Controlled via sudo forceTransfer
		(airdrop_account(), 10_000_000u128 * riz),
		// ── PALLET ACCOUNTS (need ED) ─────────────

		// Fee pool — collects tx fees each block
		// 60% → staking, 20% → inbox, 20% burned
		(PalletId(*b"riz/fees").into_account_truncating(), ed),
		// Insurance pool — receives 50% of slashes
		// Compensates delegators of slashed validators
		(PalletId(*b"riz/insr").into_account_truncating(), ed),
		// ── OPERATIONAL ACCOUNTS ──────────────────

		// Sudo key — operational balance for tx fees
		(sudo_key.clone(), 10_000u128 * riz),
		// Faucet (Bob) — 10M RIZ for testnet
		// Gives 10 RIZ per request via faucet site
		// 1,000 RIZ lifetime cap per address
		// Funds ~10,000 unique testnet addresses
		(faucet, 10_000_000u128 * riz),
		// Genesis validator — its self-stake (reserved at genesis) plus ED
		(validator.clone(), GENESIS_VALIDATOR_STAKE_RIZ * riz + ed),
	];

	build_struct_json_patch!(RuntimeGenesisConfig {
		balances: BalancesConfig { balances },
		vesting: VestingConfig {
			vesting: vec![
				// Developer fund
				// Starts: block 5,184,001 (~180 days)
				// Duration: 21,024,000 blocks (~2 years)
				// Per-block: 100M / 21,024,000 ≈ 4.76 RIZ
				(awarizon_account(b"developer_fund"), 5_184_001u32, 21_024_000u32, 0u128),
				// Foundation reserve
				// Starts: block 10,512,001 (~1 year)
				// Duration: 31,536,000 blocks (~3 years)
				// Per-block: 100M / 31,536,000 ≈ 3.17 RIZ
				(awarizon_account(b"foundation_reserve"), 10_512_001u32, 31_536_000u32, 0u128),
				// Community sale
				// Starts: block 1 (immediate)
				// Duration: 10,368,000 blocks (~360 days)
				// Liquid now: 60M RIZ
				// Vesting: 40M over 360 days
				(awarizon_account(b"community_sale"), 1u32, 10_368_000u32, 60_000_000u128 * riz),
				// Team allocation
				// Starts: block 1 (immediate)
				// Duration: 63,072,000 blocks (~6 years)
				//   At 3s/block:
				//   63,072,000 × 3 = 189,216,000s
				//   = ~6 years exactly
				// Liquid now: 10M RIZ
				// Vesting: 40M over 6 years
				// Per-block: 40M / 63,072,000 ≈ 0.634 RIZ
				(team_account(), 1u32, 63_072_000u32, 10_000_000u128 * riz),
				// Advisor pool
				// Starts: block 2,592,001 (~90 days)
				// Duration: 21,024,000 blocks (~2 years)
				// Liquid at vest start: 0
				// Per-block: 20M / 21,024,000 ≈ 0.95 RIZ
				(advisor_account(), 2_592_001u32, 21_024_000u32, 0u128),
			],
		},
		session: SessionConfig {
			keys: vec![(validator.clone(), validator.clone(), session_keys(aura_key, grandpa_key))],
		},
		awarizon_consensus: AwarizonConsensusConfig {
			initial_validators: vec![(validator, GENESIS_VALIDATOR_STAKE_RIZ * riz, 0x01u8, 0x01u8)],
		},
		sudo: SudoConfig { key: Some(sudo_key) },
	})
}

/// Return the development genesis config.
///
/// Aura/Grandpa session (consensus) keys still use sr25519/ed25519 (moving
/// them to post-quantum keys is a later phase), so these stay
/// `sp_keyring::{Sr25519,Ed25519}Keyring::Alice`. Endowed accounts and the
/// sudo key are ML-DSA-65 development accounts.
pub fn development_config_genesis() -> Value {
	testnet_genesis(
		vec![(
			alice(),
			sp_keyring::Sr25519Keyring::Alice.public().into(),
			sp_keyring::Ed25519Keyring::Alice.public().into(),
		)],
		vec![alice(), bob(), charlie(), dave()],
		alice(),
	)
}

/// Return the local genesis config preset.
pub fn local_config_genesis() -> Value {
	testnet_genesis(
		vec![
			(
				alice(),
				sp_keyring::Sr25519Keyring::Alice.public().into(),
				sp_keyring::Ed25519Keyring::Alice.public().into(),
			),
			(
				bob(),
				sp_keyring::Sr25519Keyring::Bob.public().into(),
				sp_keyring::Ed25519Keyring::Bob.public().into(),
			),
		],
		vec![alice(), bob(), charlie(), dave()],
		alice(),
	)
}

/// Provides the JSON representation of predefined genesis config for given `id`.
pub fn get_preset(id: &PresetId) -> Option<Vec<u8>> {
	let patch = match id.as_ref() {
		sp_genesis_builder::DEV_RUNTIME_PRESET => development_config_genesis(),
		sp_genesis_builder::LOCAL_TESTNET_RUNTIME_PRESET => local_config_genesis(),
		"public-testnet" => public_testnet_genesis(),
		_ => return None,
	};
	Some(
		serde_json::to_string(&patch)
			.expect("serialization to json is expected to work. qed.")
			.into_bytes(),
	)
}

/// List of supported presets.
pub fn preset_names() -> Vec<PresetId> {
	vec![
		PresetId::from(sp_genesis_builder::DEV_RUNTIME_PRESET),
		PresetId::from(sp_genesis_builder::LOCAL_TESTNET_RUNTIME_PRESET),
		PresetId::from("public-testnet"),
	]
}
