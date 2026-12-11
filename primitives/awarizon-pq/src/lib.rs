//! Post-quantum account signatures for Awarizon.
//!
//! Every signed extrinsic on Awarizon carries a [`PqSignature`]: an ML-DSA-65
//! (NIST FIPS 204, security category 3) signature plus the signer's public key.
//! ML-DSA is a lattice scheme. Unlike secp256k1/sr25519/ed25519, it is not
//! broken by Shor's algorithm, so a quantum computer can't derive a private
//! key from a public key.
//!
//! Account ids are `AccountId32 = blake2_256(public_key)`. A signature is valid
//! for an account only if both of these hold:
//! 1. `blake2_256(signature.public) == account`, and
//! 2. `signature.signature` is a valid ML-DSA-65 signature over the message,
//!    under `signature.public`, with the context string [`SIGNING_CONTEXT`].
//!
//! The public key isn't recoverable from an ML-DSA signature, so it travels
//! with every signature. Until an account sends its first transaction, only
//! the hash of its key is public.
//!
//! The ML-DSA arithmetic runs natively in the node through the [`pq_crypto`]
//! host function. The wasm runtime doesn't contain an ML-DSA implementation.

#![cfg_attr(not(feature = "std"), no_std)]

use codec::{Decode, DecodeWithMemTracking, Encode, MaxEncodedLen};
use core::fmt;
use scale_info::TypeInfo;
use sp_core::{crypto::AccountId32, hashing::blake2_256};
use sp_runtime::traits::{IdentifyAccount, Lazy, Verify};

/// Length of an encoded ML-DSA-65 public key, in bytes.
pub const PUBLIC_KEY_LEN: usize = 1952;
/// Length of an encoded ML-DSA-65 signature, in bytes.
pub const SIGNATURE_LEN: usize = 3309;
/// Length of the secret seed an ML-DSA-65 key pair is derived from (FIPS 204 `ξ`).
pub const SEED_LEN: usize = 32;
/// FIPS 204 context string. It keeps Awarizon transaction signatures from
/// being valid ML-DSA signatures in any other protocol that uses the same key.
pub const SIGNING_CONTEXT: &[u8] = b"awarizon";

/// An ML-DSA-65 public key.
#[derive(Clone, PartialEq, Eq, Encode, Decode, DecodeWithMemTracking, TypeInfo, MaxEncodedLen)]
pub struct MlDsaPublic(pub [u8; PUBLIC_KEY_LEN]);

/// An ML-DSA-65 signature.
///
/// `TypeInfo` is written by hand (see below); the SCALE encoding is the plain
/// 3309 bytes.
#[derive(Clone, PartialEq, Eq, Encode, Decode, DecodeWithMemTracking, MaxEncodedLen)]
pub struct MlDsaSignature(pub [u8; SIGNATURE_LEN]);

/// Length of the first chunk `MlDsaSignature` is described as in metadata.
const SIGNATURE_METADATA_HEAD: usize = 2048;

/// Metadata describes the signature as `([u8; 2048], [u8; 1261])` rather than
/// `[u8; 3309]`. Both encode to the same 3309 bytes (fixed-size arrays carry no
/// length prefix), but polkadot.js refuses fixed arrays longer than 2048 elements,
/// so with a single array it couldn't build or decode any Awarizon extrinsic.
impl TypeInfo for MlDsaSignature {
	type Identity = Self;

	fn type_info() -> scale_info::Type {
		scale_info::Type::builder()
			.path(scale_info::Path::new("MlDsaSignature", module_path!()))
			.docs(&["An ML-DSA-65 signature (3309 bytes), split in two for metadata consumers."])
			.composite(
				scale_info::build::Fields::unnamed()
					.field(|f| f.ty::<[u8; SIGNATURE_METADATA_HEAD]>().type_name("[u8; 2048]"))
					.field(|f| {
						f.ty::<[u8; SIGNATURE_LEN - SIGNATURE_METADATA_HEAD]>().type_name("[u8; 1261]")
					}),
			)
	}
}

/// The signature type of Awarizon extrinsics: an ML-DSA-65 signature and the
/// public key that produced it.
#[derive(Clone, PartialEq, Eq, Encode, Decode, DecodeWithMemTracking, TypeInfo, MaxEncodedLen)]
pub struct PqSignature {
	pub public: MlDsaPublic,
	pub signature: MlDsaSignature,
}

impl MlDsaPublic {
	/// The account id this key controls: `blake2_256(public_key)`.
	pub fn account_id(&self) -> AccountId32 {
		AccountId32::new(blake2_256(&self.0))
	}
}

impl IdentifyAccount for MlDsaPublic {
	type AccountId = AccountId32;

	fn into_account(self) -> AccountId32 {
		self.account_id()
	}
}

impl From<MlDsaPublic> for AccountId32 {
	fn from(public: MlDsaPublic) -> Self {
		public.account_id()
	}
}

impl Verify for PqSignature {
	type Signer = MlDsaPublic;

	fn verify<L: Lazy<[u8]>>(&self, mut msg: L, signer: &AccountId32) -> bool {
		let expected: &[u8; 32] = signer.as_ref();
		if blake2_256(&self.public.0) != *expected {
			return false;
		}
		pq_crypto::ml_dsa_65_verify(&self.public.0, msg.get(), &self.signature.0)
	}
}

fn fmt_prefix(f: &mut fmt::Formatter, name: &str, bytes: &[u8]) -> fmt::Result {
	write!(f, "{name}(0x")?;
	for b in bytes.iter().take(8) {
		write!(f, "{b:02x}")?;
	}
	write!(f, "…, {} bytes)", bytes.len())
}

impl fmt::Debug for MlDsaPublic {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		fmt_prefix(f, "MlDsaPublic", &self.0)
	}
}

impl fmt::Debug for MlDsaSignature {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		fmt_prefix(f, "MlDsaSignature", &self.0)
	}
}

impl fmt::Debug for PqSignature {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.debug_struct("PqSignature")
			.field("public", &self.public)
			.field("signature", &self.signature)
			.finish()
	}
}

/// Host functions for post-quantum cryptography. The node registers
/// `pq_crypto::HostFunctions` with its wasm executor.
#[sp_runtime_interface::runtime_interface]
pub trait PqCrypto {
	/// Verify an ML-DSA-65 signature over `msg`, with context [`SIGNING_CONTEXT`].
	/// Inputs of the wrong length make it return `false`; it never panics.
	fn ml_dsa_65_verify(public: &[u8], msg: &[u8], signature: &[u8]) -> bool {
		crate::native::verify(public, msg, signature)
	}
}

/// Native ML-DSA-65 operations (node, CLI and tests only).
#[cfg(feature = "std")]
pub mod native {
	use super::*;
	use ml_dsa::{
		signature::Keypair, EncodedSignature, EncodedVerifyingKey, MlDsa65, Seed, Signature,
		SigningKey, VerifyingKey,
	};

	/// Verify an ML-DSA-65 signature with the Awarizon context string.
	pub fn verify(public: &[u8], msg: &[u8], signature: &[u8]) -> bool {
		let Ok(public) = EncodedVerifyingKey::<MlDsa65>::try_from(public) else { return false };
		let Ok(signature) = EncodedSignature::<MlDsa65>::try_from(signature) else { return false };
		let Some(signature) = Signature::<MlDsa65>::decode(&signature) else { return false };
		VerifyingKey::<MlDsa65>::decode(&public).verify_with_context(msg, SIGNING_CONTEXT, &signature)
	}

	/// An ML-DSA-65 key pair.
	pub struct Pair {
		seed: [u8; SEED_LEN],
		signing_key: SigningKey<MlDsa65>,
		public: MlDsaPublic,
	}

	impl Clone for Pair {
		fn clone(&self) -> Self {
			Self::from_seed(&self.seed)
		}
	}

	impl Pair {
		/// Derive a key pair from a 32-byte seed (FIPS 204 `ML-DSA.KeyGen_internal`).
		/// The seed alone is enough to rebuild the whole key pair, so keep it secret.
		pub fn from_seed(seed: &[u8; SEED_LEN]) -> Self {
			let signing_key = SigningKey::<MlDsa65>::from_seed(&Seed::from(*seed));
			let mut public = [0u8; PUBLIC_KEY_LEN];
			public.copy_from_slice(&signing_key.verifying_key().encode());
			Self { seed: *seed, signing_key, public: MlDsaPublic(public) }
		}

		/// Generate a fresh key pair from the operating system's secure RNG.
		pub fn generate() -> Self {
			use rand::RngCore;
			let mut seed = [0u8; SEED_LEN];
			rand::rngs::OsRng.fill_bytes(&mut seed);
			Self::from_seed(&seed)
		}

		/// **Development only.** Derive a well-known key from a string such as
		/// `"//Alice"`, using seed `blake2_256(uri)`. Anyone can recompute these
		/// keys, so never hold real funds with them.
		pub fn from_dev_uri(uri: &str) -> Self {
			Self::from_seed(&blake2_256(uri.as_bytes()))
		}

		/// The secret seed.
		pub fn seed(&self) -> [u8; SEED_LEN] {
			self.seed
		}

		/// The public key.
		pub fn public(&self) -> MlDsaPublic {
			self.public.clone()
		}

		/// The account id this key pair controls.
		pub fn account_id(&self) -> AccountId32 {
			self.public.account_id()
		}

		/// Sign `msg` with the Awarizon context string, using deterministic ML-DSA.
		pub fn sign(&self, msg: &[u8]) -> PqSignature {
			let signature = self
				.signing_key
				.expanded_key()
				.sign_deterministic(msg, SIGNING_CONTEXT)
				.expect("SIGNING_CONTEXT is shorter than 255 bytes; qed");
			let mut bytes = [0u8; SIGNATURE_LEN];
			bytes.copy_from_slice(&signature.encode());
			PqSignature { public: self.public(), signature: MlDsaSignature(bytes) }
		}
	}
}

#[cfg(feature = "std")]
pub use native::Pair;

/// Account ids of the well-known development keys (`Pair::from_dev_uri("//Alice")`
/// and so on). They're listed as constants because genesis presets run inside the
/// wasm runtime, which has no ML-DSA key generation. The `dev_accounts_match_keys`
/// test keeps them in sync with the real derivation.
pub mod dev {
	use sp_core::crypto::AccountId32;

	pub const ALICE: [u8; 32] = [
		0x51, 0x82, 0xb3, 0x8a, 0xd2, 0xd4, 0xff, 0x7d, 0x23, 0xa7, 0xc1, 0x1c, 0xab, 0x43, 0xde, 0x0a,
		0x68, 0x43, 0x7f, 0x2e, 0xe1, 0x59, 0x5d, 0x8b, 0xf9, 0x30, 0x93, 0x24, 0xe2, 0xbc, 0xd3, 0x89,
	];
	pub const BOB: [u8; 32] = [
		0x3f, 0xc7, 0xfa, 0x3d, 0xd0, 0x60, 0xa1, 0xf6, 0xa1, 0x54, 0x41, 0x49, 0xbb, 0x75, 0x8e, 0x7b,
		0x99, 0xf0, 0xce, 0xf7, 0x04, 0x69, 0xc5, 0xc5, 0xbb, 0x1e, 0x6c, 0xcc, 0x5e, 0xb3, 0x3a, 0x61,
	];
	pub const CHARLIE: [u8; 32] = [
		0x15, 0x7a, 0xc0, 0xb8, 0xcc, 0xb3, 0xa4, 0xee, 0x12, 0x29, 0xde, 0x17, 0x2a, 0xac, 0xaa, 0xe2,
		0xe3, 0xbc, 0x22, 0xf9, 0x6f, 0x64, 0x64, 0x18, 0x2c, 0x2b, 0x77, 0x65, 0xa7, 0x44, 0x55, 0x79,
	];
	pub const DAVE: [u8; 32] = [
		0x24, 0xaf, 0xac, 0xe4, 0xa6, 0x3e, 0x94, 0x82, 0xea, 0xdb, 0x34, 0xd1, 0x99, 0xaf, 0x5f, 0x5d,
		0x97, 0x64, 0x6b, 0xb0, 0x46, 0xef, 0x57, 0x3a, 0x00, 0xa8, 0xe5, 0xcf, 0x31, 0xf3, 0xf1, 0xab,
	];

	/// `(uri, account id)` for every development account.
	pub const ALL: [(&str, [u8; 32]); 4] =
		[("//Alice", ALICE), ("//Bob", BOB), ("//Charlie", CHARLIE), ("//Dave", DAVE)];

	pub fn alice() -> AccountId32 {
		ALICE.into()
	}
	pub fn bob() -> AccountId32 {
		BOB.into()
	}
	pub fn charlie() -> AccountId32 {
		CHARLIE.into()
	}
	pub fn dave() -> AccountId32 {
		DAVE.into()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn alice() -> Pair {
		Pair::from_dev_uri("//Alice")
	}

	#[test]
	fn sizes_match_fips_204_ml_dsa_65() {
		let sig = alice().sign(b"hello");
		assert_eq!(sig.public.0.len(), 1952);
		assert_eq!(sig.signature.0.len(), 3309);
		assert_eq!(sig.encode().len(), PUBLIC_KEY_LEN + SIGNATURE_LEN);
		assert_eq!(PqSignature::max_encoded_len(), PUBLIC_KEY_LEN + SIGNATURE_LEN);
	}

	#[test]
	fn sign_and_verify_round_trip() {
		let pair = alice();
		let sig = pair.sign(b"transfer 10 RIZ");
		assert!(sig.verify(&b"transfer 10 RIZ"[..], &pair.account_id()));
	}

	#[test]
	fn rejects_tampered_message() {
		let pair = alice();
		let sig = pair.sign(b"transfer 10 RIZ");
		assert!(!sig.verify(&b"transfer 99 RIZ"[..], &pair.account_id()));
	}

	#[test]
	fn rejects_tampered_signature() {
		let pair = alice();
		let mut sig = pair.sign(b"msg");
		sig.signature.0[100] ^= 0x01;
		assert!(!sig.verify(&b"msg"[..], &pair.account_id()));
	}

	#[test]
	fn rejects_signature_for_another_account() {
		let alice = alice();
		let bob = Pair::from_dev_uri("//Bob");
		let sig = alice.sign(b"msg");
		assert!(!sig.verify(&b"msg"[..], &bob.account_id()));
	}

	#[test]
	fn rejects_key_swap_even_with_valid_signature() {
		// Bob signs, but claims to be Alice by keeping Alice's account id.
		// The key-hash check has to reject it.
		let alice = alice();
		let bob = Pair::from_dev_uri("//Bob");
		let sig = bob.sign(b"msg");
		assert!(sig.verify(&b"msg"[..], &bob.account_id()));
		assert!(!sig.verify(&b"msg"[..], &alice.account_id()));
	}

	#[test]
	fn rejects_signature_without_awarizon_context() {
		use ml_dsa::{signature::Keypair, MlDsa65, Seed, SigningKey};
		let seed = blake2_256(b"//Alice");
		let sk = SigningKey::<MlDsa65>::from_seed(&Seed::from(seed));
		let raw = sk.expanded_key().sign_deterministic(b"msg", b"").unwrap();
		assert!(!native::verify(&sk.verifying_key().encode(), b"msg", &raw.encode()));
	}

	#[test]
	fn native_verify_rejects_malformed_lengths() {
		let pair = alice();
		let sig = pair.sign(b"msg");
		assert!(!native::verify(&sig.public.0[..100], b"msg", &sig.signature.0));
		assert!(!native::verify(&sig.public.0, b"msg", &sig.signature.0[..100]));
		assert!(!native::verify(&[], b"msg", &[]));
	}

	#[test]
	fn signature_scale_round_trip() {
		let sig = alice().sign(b"msg");
		let decoded = PqSignature::decode(&mut &sig.encode()[..]).unwrap();
		assert_eq!(decoded, sig);
	}

	#[test]
	fn key_derivation_is_deterministic() {
		assert_eq!(alice().public(), alice().public());
		assert_eq!(Pair::from_seed(&[7u8; 32]).public(), Pair::from_seed(&[7u8; 32]).public());
		assert_ne!(Pair::generate().public(), Pair::generate().public());
	}

	/// Every fixed-size array in the signature's metadata must be at most 2048
	/// long (polkadot.js's limit), and the split must cover exactly 3309 bytes.
	#[test]
	fn signature_metadata_fits_polkadot_js() {
		use scale_info::{form::PortableForm, MetaType, PortableRegistry, Registry, TypeDef};
		let mut registry = Registry::new();
		registry.register_type(&MetaType::new::<PqSignature>());
		let portable: PortableRegistry = registry.into();
		let mut array_bytes = 0;
		for ty in portable.types.iter() {
			if let TypeDef::<PortableForm>::Array(a) = &ty.ty.type_def {
				assert!(a.len <= 2048, "array of {} elements in metadata", a.len);
				array_bytes += a.len as usize;
			}
		}
		assert_eq!(array_bytes, PUBLIC_KEY_LEN + SIGNATURE_LEN);
	}

	/// A signature produced by the JS SDK (`sdk/test/pq.test.mjs`, `@noble/post-quantum`)
	/// verifies here, and Rust signs the same message to the identical bytes.
	#[test]
	fn dev_key_js_vector() {
		fn unhex(s: &str) -> Vec<u8> {
			(0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
		}
		let vector = include_str!("../tests/js_vectors.txt");
		let field = |name: &str| {
			vector
				.lines()
				.find_map(|l| l.trim().strip_prefix(name)?.strip_prefix('='))
				.unwrap_or_else(|| panic!("missing {name}"))
		};
		let pair = Pair::from_dev_uri(field("uri"));
		let account: [u8; 32] = unhex(field("account")).try_into().unwrap();
		let message = unhex(field("message"));
		let js_sig = PqSignature::decode(&mut &unhex(field("signature"))[..]).unwrap();

		assert_eq!(account, dev::ALICE);
		assert_eq!(js_sig.public, pair.public());
		assert!(js_sig.verify(&message[..], &AccountId32::new(account)));
		assert!(!js_sig.verify(&b"other message"[..], &AccountId32::new(account)));
		assert_eq!(pair.sign(&message), js_sig, "deterministic signing differs between JS and Rust");
	}

	#[test]
	fn dev_accounts_match_keys() {
		for (uri, account) in dev::ALL {
			let derived: [u8; 32] = Pair::from_dev_uri(uri).account_id().into();
			assert_eq!(derived, account, "dev::{uri} is stale: expected {}", sp_core::hexdisplay::HexDisplay::from(&derived));
		}
	}
}
