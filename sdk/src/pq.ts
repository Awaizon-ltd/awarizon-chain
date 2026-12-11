// Post-quantum (ML-DSA-65, NIST FIPS 204) account keys for Awarizon.
//
// Mirrors primitives/awarizon-pq/src/lib.rs on the chain:
//   - A key pair is derived from a 32-byte seed (FIPS 204 `ML-DSA.KeyGen_internal(ξ)`).
//   - The account id is `blake2_256(public_key)` (AccountId32, SS58 prefix 42).
//   - Signatures use the FIPS 204 context string "awarizon" and deterministic
//     signing (rnd = 0^32), so a JS signature is byte-identical to the Rust one.
//   - The runtime `Signature` is `PqSignature { public: [u8; 1952], signature: [u8; 3309] }`.
//     Its SCALE encoding is just `public ‖ signature` (5261 bytes): fixed-size
//     arrays carry no length prefix.

import { ml_dsa65 } from '@noble/post-quantum/ml-dsa.js'
import type { ApiPromise } from '@polkadot/api'
import type { SubmittableExtrinsic } from '@polkadot/api/types'
import type { Registry, Signer, SignerPayloadJSON, SignerPayloadRaw, SignerResult } from '@polkadot/types/types'
import {
  hexToU8a,
  isHex,
  isU8a,
  stringToU8a,
  u8aConcat,
  u8aEq,
  u8aToHex,
  u8aToU8a,
  u8aWrapBytes,
} from '@polkadot/util'
import {
  blake2AsU8a,
  checkAddress,
  decodeAddress,
  encodeAddress,
  mnemonicGenerate,
  mnemonicToMiniSecret,
  mnemonicValidate,
} from '@polkadot/util-crypto'

/** Length of an encoded ML-DSA-65 public key, in bytes. */
export const PQ_PUBLIC_KEY_LEN = 1952
/** Length of an encoded ML-DSA-65 signature, in bytes. */
export const PQ_SIGNATURE_LEN = 3309
/** Length of a SCALE-encoded `PqSignature` (`public ‖ signature`). */
export const PQ_ENCODED_SIGNATURE_LEN = PQ_PUBLIC_KEY_LEN + PQ_SIGNATURE_LEN
/** Length of the secret seed a key pair is derived from (FIPS 204 `ξ`). */
export const PQ_SEED_LEN = 32
/** FIPS 204 context string. Must match `awarizon_pq::SIGNING_CONTEXT`. */
export const PQ_SIGNING_CONTEXT = stringToU8a('awarizon')
/** SS58 address prefix of Awarizon accounts. */
export const SS58_PREFIX = 42

// Domain tag mixing a BIP39 mini-secret into an ML-DSA seed, so the same
// phrase never yields the same secret bytes for two different schemes.
const MNEMONIC_SEED_DOMAIN = stringToU8a('awarizon:ml-dsa-65:')

const CONTEXT_OPTS = { context: PQ_SIGNING_CONTEXT, extraEntropy: false as const }

type BytesLike = Uint8Array | string

function toBytes(value: BytesLike): Uint8Array {
  if (isU8a(value)) return value
  return isHex(value) ? hexToU8a(value) : stringToU8a(value)
}

/** `blake2_256(public_key)`: the account id an ML-DSA public key controls. */
export function pqAccountId(publicKey: Uint8Array): Uint8Array {
  if (publicKey.length !== PQ_PUBLIC_KEY_LEN) {
    throw new Error(`ML-DSA-65 public key must be ${PQ_PUBLIC_KEY_LEN} bytes, got ${publicKey.length}`)
  }
  return blake2AsU8a(publicKey, 256)
}

/** SS58 address (prefix 42) of an ML-DSA public key. */
export function pqAddress(publicKey: Uint8Array): string {
  return encodeAddress(pqAccountId(publicKey), SS58_PREFIX)
}

/** SCALE-encode a `PqSignature`: `public ‖ signature`. */
export function encodePqSignature(publicKey: Uint8Array, signature: Uint8Array): Uint8Array {
  if (publicKey.length !== PQ_PUBLIC_KEY_LEN || signature.length !== PQ_SIGNATURE_LEN) {
    throw new Error('Wrong ML-DSA-65 public key or signature length')
  }
  return u8aConcat(publicKey, signature)
}

/** Split a SCALE-encoded `PqSignature` into its public key and raw signature. */
export function decodePqSignature(encoded: BytesLike): { publicKey: Uint8Array; signature: Uint8Array } {
  const bytes = toBytes(encoded)
  if (bytes.length !== PQ_ENCODED_SIGNATURE_LEN) {
    throw new Error(`PqSignature must be ${PQ_ENCODED_SIGNATURE_LEN} bytes, got ${bytes.length}`)
  }
  return {
    publicKey: bytes.subarray(0, PQ_PUBLIC_KEY_LEN),
    signature: bytes.subarray(PQ_PUBLIC_KEY_LEN),
  }
}

/**
 * Verify a `PqSignature` the way the runtime does (`<PqSignature as Verify>::verify`):
 * the public key must hash to `account`, and the signature must be valid over
 * `message` with context "awarizon". `account` is an SS58 address or 32 raw bytes.
 */
export function verifyPqSignature(message: BytesLike, encoded: BytesLike, account: string | Uint8Array): boolean {
  try {
    const { publicKey, signature } = decodePqSignature(encoded)
    const accountId = typeof account === 'string' ? decodeAddress(account) : account
    if (!u8aEq(pqAccountId(publicKey), accountId)) return false
    return ml_dsa65.verify(signature, toBytes(message), publicKey, { context: PQ_SIGNING_CONTEXT })
  } catch {
    return false
  }
}

/**
 * The bytes `sp_runtime` actually hands to `Signature::verify` for a signed
 * extrinsic: the SCALE-encoded `SignedPayload` itself when it's at most 256
 * bytes, otherwise `blake2_256(payload)`.
 */
export function extrinsicSigningBytes(payload: Uint8Array): Uint8Array {
  return payload.length > 256 ? blake2AsU8a(payload, 256) : payload
}

/** An ML-DSA-65 key pair controlling one Awarizon account. */
export class PqKeypair {
  /** Key type label, analogous to KeyringPair's `type`. */
  readonly type = 'ml-dsa-65' as const
  readonly publicKey: Uint8Array
  /** `blake2_256(publicKey)`: the raw 32-byte AccountId32. */
  readonly accountId: Uint8Array
  /** SS58 address (prefix 42). */
  readonly address: string

  readonly #seed: Uint8Array
  readonly #secretKey: Uint8Array

  private constructor(seed: Uint8Array) {
    if (seed.length !== PQ_SEED_LEN) {
      throw new Error(`ML-DSA-65 seed must be ${PQ_SEED_LEN} bytes, got ${seed.length}`)
    }
    const { publicKey, secretKey } = ml_dsa65.keygen(seed)
    this.#seed = seed.slice()
    this.#secretKey = secretKey
    this.publicKey = publicKey
    this.accountId = pqAccountId(publicKey)
    this.address = encodeAddress(this.accountId, SS58_PREFIX)
  }

  /** Derive a key pair from a 32-byte seed (same as `awarizon_pq::Pair::from_seed`). */
  static fromSeed(seed: BytesLike): PqKeypair {
    return new PqKeypair(toBytes(seed))
  }

  /** Generate a fresh key pair from a secure random seed. */
  static generate(): PqKeypair {
    const seed = new Uint8Array(PQ_SEED_LEN)
    globalThis.crypto.getRandomValues(seed)
    return new PqKeypair(seed)
  }

  /**
   * **Development only.** The well-known dev keys (`"//Alice"`, `"//Bob"`, ...),
   * seed `blake2_256(uri)`, matching `awarizon_pq::Pair::from_dev_uri` and the
   * accounts funded by the dev/local genesis presets. Never hold real funds with them.
   */
  static fromDevUri(uri: string): PqKeypair {
    return new PqKeypair(blake2AsU8a(stringToU8a(uri), 256))
  }

  /**
   * Derive a key pair from a BIP39 phrase:
   * `seed = blake2_256("awarizon:ml-dsa-65:" ‖ mnemonicToMiniSecret(phrase, password))`.
   * ML-DSA has no hierarchical derivation, so `//path` suffixes are rejected.
   */
  static fromMnemonic(phrase: string, password = ''): PqKeypair {
    const words = phrase.trim()
    if (words.includes('/')) {
      throw new Error('ML-DSA keys do not support derivation paths; pass the bare mnemonic')
    }
    if (!mnemonicValidate(words)) throw new Error('Invalid mnemonic phrase')
    const miniSecret = mnemonicToMiniSecret(words, password)
    return new PqKeypair(blake2AsU8a(u8aConcat(MNEMONIC_SEED_DOMAIN, miniSecret), 256))
  }

  /** A new random BIP39 phrase (use with `fromMnemonic`). */
  static generateMnemonic(words: 12 | 24 = 12): string {
    return mnemonicGenerate(words)
  }

  /** The secret seed. The whole key pair can be rebuilt from it, so keep it secret. */
  seed(): Uint8Array {
    return this.#seed.slice()
  }

  /** Raw 3309-byte ML-DSA-65 signature over `message`, context "awarizon", deterministic. */
  signRaw(message: BytesLike): Uint8Array {
    return ml_dsa65.sign(toBytes(message), this.#secretKey, CONTEXT_OPTS)
  }

  /** SCALE-encoded `PqSignature` (`public ‖ signature`, 5261 bytes) over `message`. */
  sign(message: BytesLike): Uint8Array {
    return encodePqSignature(this.publicKey, this.signRaw(message))
  }

  /** Sign an encoded extrinsic `SignedPayload`, applying the >256-byte hashing rule. */
  signExtrinsicPayload(payload: Uint8Array): Uint8Array {
    return this.sign(extrinsicSigningBytes(payload))
  }

  /**
   * Sign an off-chain message. The bytes are wrapped in `<Bytes>…</Bytes>`
   * (the Polkadot convention) so a signed message can never double as a valid
   * extrinsic signature.
   */
  signMessage(message: BytesLike): Uint8Array {
    return this.sign(u8aWrapBytes(toBytes(message)))
  }

  verify(message: BytesLike, signature: BytesLike): boolean {
    return verifyPqSignature(message, signature, this.accountId)
  }
}

/** Verify a `signMessage` signature against an account. */
export function verifyPqMessage(message: BytesLike, signature: BytesLike, account: string | Uint8Array): boolean {
  return verifyPqSignature(u8aWrapBytes(toBytes(message)), signature, account)
}

/** Duck-typed check, so it works across duplicated copies of this package. */
export function isPqKeypair(value: unknown): value is PqKeypair {
  return (
    typeof value === 'object' &&
    value !== null &&
    (value as PqKeypair).type === 'ml-dsa-65' &&
    typeof (value as PqKeypair).signExtrinsicPayload === 'function'
  )
}

/**
 * A polkadot.js `Signer` backed by a local ML-DSA key, for
 * `tx.signAndSend(keypair.address, { signer }, cb)`. It returns the
 * SCALE-encoded `PqSignature`, which polkadot.js decodes into the chain's
 * `ExtrinsicSignature` type (taken from runtime metadata).
 */
export function createPqSigner(registry: Registry, keypair: PqKeypair): Signer {
  let id = 0
  return {
    async signPayload(payload: SignerPayloadJSON): Promise<SignerResult> {
      const bytes = registry
        .createType('ExtrinsicPayload', payload, { version: payload.version })
        .toU8a({ method: true })
      return { id: ++id, signature: u8aToHex(keypair.signExtrinsicPayload(bytes)) }
    },
    async signRaw(raw: SignerPayloadRaw): Promise<SignerResult> {
      const data = u8aToU8a(raw.data)
      const signature =
        raw.type === 'payload' ? keypair.signExtrinsicPayload(data) : keypair.signMessage(data)
      return { id: ++id, signature: u8aToHex(signature) }
    },
  }
}

/**
 * Estimate the fee of `tx` sent from `address`. Use this instead of
 * `tx.paymentInfo()`: polkadot.js fills in a 256-byte fake signature there,
 * which can't decode as a fixed-size 5261-byte `PqSignature`.
 */
export async function estimatePqFee(
  api: ApiPromise,
  tx: SubmittableExtrinsic<'promise'>,
  address: string
): Promise<bigint> {
  const nonce = await api.rpc.system.accountNextIndex(address)
  const payload = api.registry.createType('SignerPayload', {
    method: tx.method.toHex(),
    nonce,
    genesisHash: api.genesisHash,
    blockHash: api.genesisHash,
    runtimeVersion: api.runtimeVersion,
    version: api.extrinsicVersion,
    signedExtensions: api.registry.signedExtensions,
  })
  const fake = api.createType('Extrinsic', tx.method, { version: api.extrinsicVersion })
  fake.addSignature(address, new Uint8Array(PQ_ENCODED_SIGNATURE_LEN), payload.toPayload())
  const info = (await api.call.transactionPaymentApi.queryInfo(fake.toHex(), fake.encodedLength)) as unknown as {
    partialFee: { toString(): string }
  }
  return BigInt(info.partialFee.toString())
}

/** True for a valid Awarizon SS58 address (prefix 42) or a 0x-prefixed 32-byte account id. */
export function isAwarizonAddress(address: string): boolean {
  if (/^0x[0-9a-fA-F]{64}$/.test(address)) return true
  return checkAddress(address, SS58_PREFIX)[0]
}
