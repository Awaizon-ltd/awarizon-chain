import type { ApiPromise } from '@polkadot/api'
import type { SubmittableExtrinsic } from '@polkadot/api/types'
import type { ISubmittableResult } from '@polkadot/types/types'
import { parseChainError } from './errors'
import { createPqSigner, PqKeypair } from './pq'

// Accounts are AccountId32 = blake2_256(ML-DSA-65 public key), and every
// extrinsic is signed with a post-quantum `PqSignature` (see ./pq.ts and
// primitives/awarizon-pq). The old ethers/secp256k1 (AccountId20) signers are gone.

/** Key pair from a raw 32-byte seed (0x-hex or bytes). */
export function keypairFromSeed(seed: string | Uint8Array): PqKeypair {
  return PqKeypair.fromSeed(seed)
}

/** Key pair from a BIP39 phrase (see `PqKeypair.fromMnemonic`). */
export function keypairFromMnemonic(mnemonic: string, password?: string): PqKeypair {
  return PqKeypair.fromMnemonic(mnemonic, password)
}

/** **Dev only.** Alice, funded by the dev/local genesis presets (`awarizon_pq::dev::ALICE`). */
export function aliceKeypair(): PqKeypair {
  return PqKeypair.fromDevUri('//Alice')
}

/** **Dev only.** Bob, funded by the dev/local genesis presets (`awarizon_pq::dev::BOB`). */
export function bobKeypair(): PqKeypair {
  return PqKeypair.fromDevUri('//Bob')
}

// Sign and submit an extrinsic, returning where it was included.
export async function signAndSend(
  api: ApiPromise,
  extrinsic: SubmittableExtrinsic<'promise', ISubmittableResult>,
  keypair: PqKeypair
): Promise<{ blockHash: string; txHash: string; blockNumber: number }> {
  const signer = createPqSigner(api.registry, keypair)
  return new Promise((resolve, reject) => {
    extrinsic
      .signAndSend(keypair.address, { signer }, ({ status, dispatchError }: ISubmittableResult) => {
        if (status.isInBlock || status.isFinalized) {
          if (dispatchError) {
            reject(parseChainError(dispatchError.toString()))
          } else {
            const blockHash = status.isInBlock ? status.asInBlock.toHex() : status.asFinalized.toHex()
            const txHash = extrinsic.hash.toHex()
            api.rpc.chain
              .getHeader(blockHash)
              .then((header) => resolve({ blockHash, txHash, blockNumber: header.number.toNumber() }))
              .catch(() => resolve({ blockHash, txHash, blockNumber: 0 }))
          }
        }
      })
      .catch(reject)
  })
}
