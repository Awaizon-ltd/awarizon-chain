//! Shared client/backend type aliases.

use awarizon_runtime::{apis::RuntimeApi, opaque::Block};

/// Host functions the wasm runtime may call:
/// - `SubstrateHostFunctions`: the standard set.
/// - `storage_proof_size`: needed by `frame_system::WeightReclaim` in the
///   runtime's `TxExtension`.
/// - `pq_crypto`: native ML-DSA-65 verification for every signed extrinsic.
pub type HostFunctions = (
	sp_io::SubstrateHostFunctions,
	cumulus_primitives_proof_size_hostfunction::storage_proof_size::HostFunctions,
	awarizon_pq::pq_crypto::HostFunctions,
);

pub type FullClient = sc_service::TFullClient<Block, RuntimeApi, sc_executor::WasmExecutor<HostFunctions>>;
pub type FullBackend = sc_service::TFullBackend<Block>;
