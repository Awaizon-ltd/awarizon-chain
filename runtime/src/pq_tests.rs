//! End-to-end checks that the real Awarizon runtime accepts ML-DSA-65 signed
//! extrinsics and rejects forged ones.

use crate::*;
use awarizon_pq::{
	dev::{alice, bob},
	Pair,
};
use codec::{Decode, Encode};
use frame_support::assert_ok;
use sp_runtime::{
	generic::Era,
	traits::Header as _,
	transaction_validity::{InvalidTransaction, TransactionValidityError},
	BuildStorage,
};

fn new_ext() -> sp_io::TestExternalities {
	let storage = RuntimeGenesisConfig {
		balances: BalancesConfig {
			balances: vec![(alice(), 1_000 * UNIT), (bob(), 1_000 * UNIT)],
			..Default::default()
		},
		..Default::default()
	}
	.build_storage()
	.unwrap();
	let mut ext = sp_io::TestExternalities::new(storage);
	ext.execute_with(|| {
		Executive::initialize_block(&Header::new(
			1,
			Default::default(),
			Default::default(),
			System::block_hash(0),
			Default::default(),
		));
	});
	ext
}

fn tx_ext(nonce: Nonce) -> TxExtension {
	(
		frame_system::CheckNonZeroSender::new(),
		frame_system::CheckSpecVersion::new(),
		frame_system::CheckTxVersion::new(),
		frame_system::CheckGenesis::new(),
		frame_system::CheckEra::from(Era::Immortal),
		frame_system::CheckNonce::from(nonce),
		frame_system::CheckWeight::new(),
		pallet_transaction_payment::ChargeTransactionPayment::from(0),
		frame_metadata_hash_extension::CheckMetadataHash::new(false),
		frame_system::WeightReclaim::new(),
	)
}

fn transfer(value: Balance) -> RuntimeCall {
	RuntimeCall::Balances(BalancesCall::transfer_keep_alive { dest: Address::Id(bob()), value })
}

/// Sign `call` with `signer` and claim it came from `from`.
fn signed_xt(signer: &Pair, from: AccountId, call: RuntimeCall, nonce: Nonce) -> UncheckedExtrinsic {
	let ext = tx_ext(nonce);
	let payload = SignedPayload::new(call.clone(), ext.clone()).unwrap();
	let signature = payload.using_encoded(|p| signer.sign(p));
	UncheckedExtrinsic::new_signed(call, Address::Id(from), signature, ext)
}

#[test]
fn dev_account_constants_are_real_keys() {
	assert_eq!(Pair::from_dev_uri("//Alice").account_id(), alice());
	assert_eq!(Pair::from_dev_uri("//Bob").account_id(), bob());
}

#[test]
fn ml_dsa_signed_transfer_is_applied() {
	new_ext().execute_with(|| {
		let alice_pair = Pair::from_dev_uri("//Alice");
		let before = Balances::free_balance(bob());
		let xt = signed_xt(&alice_pair, alice(), transfer(10 * UNIT), 0);

		assert_ok!(Executive::apply_extrinsic(xt).expect("extrinsic should be valid"));
		assert_eq!(Balances::free_balance(bob()), before + 10 * UNIT);
		assert_eq!(System::account_nonce(alice()), 1);
	});
}

#[test]
fn signed_extrinsic_round_trips_through_scale() {
	new_ext().execute_with(|| {
		let xt = signed_xt(&Pair::from_dev_uri("//Alice"), alice(), transfer(UNIT), 0);
		let encoded = xt.encode();
		// ~5.3 KB of ML-DSA public key and signature, plus the call and extensions.
		assert!(encoded.len() > awarizon_pq::PUBLIC_KEY_LEN + awarizon_pq::SIGNATURE_LEN);
		let decoded = UncheckedExtrinsic::decode(&mut &encoded[..]).unwrap();
		assert_eq!(decoded.encode(), encoded);
		assert_ok!(Executive::apply_extrinsic(decoded).expect("decoded extrinsic should be valid"));
	});
}

#[test]
fn signature_from_another_key_is_rejected() {
	new_ext().execute_with(|| {
		// Bob's key signs, but the extrinsic claims to come from Alice.
		let xt = signed_xt(&Pair::from_dev_uri("//Bob"), alice(), transfer(UNIT), 0);
		assert_eq!(
			Executive::apply_extrinsic(xt),
			Err(TransactionValidityError::Invalid(InvalidTransaction::BadProof))
		);
	});
}

#[test]
fn tampered_call_is_rejected() {
	new_ext().execute_with(|| {
		let alice_pair = Pair::from_dev_uri("//Alice");
		let signed = signed_xt(&alice_pair, alice(), transfer(UNIT), 0);
		// Keep Alice's valid signature over a 1 RIZ transfer, but swap in a 500 RIZ call.
		let sp_runtime::generic::Preamble::Signed(addr, sig, ext) = signed.preamble else {
			panic!("expected a signed extrinsic")
		};
		let forged = UncheckedExtrinsic::new_signed(transfer(500 * UNIT), addr, sig, ext);
		assert_eq!(
			Executive::apply_extrinsic(forged),
			Err(TransactionValidityError::Invalid(InvalidTransaction::BadProof))
		);
	});
}

#[test]
fn flipped_signature_bit_is_rejected() {
	new_ext().execute_with(|| {
		let signed = signed_xt(&Pair::from_dev_uri("//Alice"), alice(), transfer(UNIT), 0);
		let sp_runtime::generic::Preamble::Signed(addr, mut sig, ext) = signed.preamble else {
			panic!("expected a signed extrinsic")
		};
		sig.signature.0[0] ^= 0x80;
		let forged = UncheckedExtrinsic::new_signed(transfer(UNIT), addr, sig, ext);
		assert_eq!(
			Executive::apply_extrinsic(forged),
			Err(TransactionValidityError::Invalid(InvalidTransaction::BadProof))
		);
	});
}

#[test]
fn replay_with_same_nonce_is_rejected() {
	new_ext().execute_with(|| {
		let alice_pair = Pair::from_dev_uri("//Alice");
		let xt = signed_xt(&alice_pair, alice(), transfer(UNIT), 0);
		assert_ok!(Executive::apply_extrinsic(xt.clone()).unwrap());
		assert_eq!(
			Executive::apply_extrinsic(xt),
			Err(TransactionValidityError::Invalid(InvalidTransaction::Stale))
		);
	});
}
