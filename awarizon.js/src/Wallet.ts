import {
  cryptoWaitReady,
  jsonDecrypt,
  jsonEncrypt,
  mnemonicValidate,
} from '@polkadot/util-crypto'
import { u8aToHex } from '@polkadot/util'
import { PqKeypair } from '@awarizon/sdk'
import { AwarizonError } from './errors'
import type { Signer } from './Signer'

// Awarizon accounts are post-quantum: an ML-DSA-65 (FIPS 204) key pair whose
// account id is blake2_256(public key), shown as an SS58 address (prefix 42).
// See PqKeypair in @awarizon/sdk and primitives/awarizon-pq on the chain.

// Called once before any crypto operation (polkadot's wasm helpers)
let ready = false
async function ensureReady(): Promise<void> {
  if (ready) return
  await cryptoWaitReady()
  ready = true
}

// Content type tag of the encrypted keystore JSON this class writes.
const KEYSTORE_CONTENT = ['ml-dsa-65', 'seed']

export class Wallet {
  // Public readable properties — like ethers.js
  readonly mnemonic: string
  readonly address: string
  /** 0x-hex of the 1952-byte ML-DSA-65 public key. */
  readonly publicKey: string
  /** 0x-hex of the 32-byte AccountId32 (`blake2_256(publicKey)`). */
  readonly accountId: string

  // Internal — not exposed directly
  private readonly _keypair: PqKeypair

  private constructor(mnemonic: string, keypair: PqKeypair) {
    this.mnemonic = mnemonic
    this.address = keypair.address
    this.publicKey = u8aToHex(keypair.publicKey)
    this.accountId = u8aToHex(keypair.accountId)
    this._keypair = keypair
  }

  // ─── STATIC CREATORS ─────────────────────────

  // Create a new random wallet (like ethers.js Wallet.createRandom()).
  static async createRandom(wordCount: 12 | 24 = 12): Promise<Wallet> {
    await ensureReady()
    const mnemonic = PqKeypair.generateMnemonic(wordCount)
    return new Wallet(mnemonic, PqKeypair.fromMnemonic(mnemonic))
  }

  // Restore from a mnemonic phrase (like ethers.js Wallet.fromPhrase()).
  // ML-DSA has no hierarchical derivation, so `//path` suffixes are rejected.
  static async fromMnemonic(phrase: string): Promise<Wallet> {
    await ensureReady()
    const words = phrase.trim()
    if (words.includes('/')) {
      throw new AwarizonError(
        'Derivation paths (//...) are not supported for post-quantum accounts. ' +
        'Use the bare mnemonic.',
        'INVALID_MNEMONIC'
      )
    }
    if (!mnemonicValidate(words)) {
      throw new AwarizonError(
        'Invalid mnemonic phrase. Check all words and try again.',
        'INVALID_MNEMONIC'
      )
    }
    return new Wallet(words, PqKeypair.fromMnemonic(words))
  }

  // Restore from a raw 32-byte seed (0x-hex or bytes). No mnemonic.
  static async fromSeed(seed: string | Uint8Array): Promise<Wallet> {
    await ensureReady()
    return new Wallet('', PqKeypair.fromSeed(seed))
  }

  // **Development only.** The well-known dev accounts funded by the
  // dev/local chain presets: '//Alice', '//Bob', '//Charlie', '//Dave'.
  static async fromDevUri(uri: string): Promise<Wallet> {
    await ensureReady()
    return new Wallet('', PqKeypair.fromDevUri(uri))
  }

  // ─── OPTIONAL ENCRYPTION ─────────────────────
  // Like ethers.js wallet.encrypt(): scrypt + xsalsa20-poly1305 over the
  // 32-byte secret seed. Slow — call it with your own loading UI.

  async encrypt(
    password: string,
    progress?: (percent: number) => void
  ): Promise<string> {
    await ensureReady()
    progress?.(0)
    const json = jsonEncrypt(this._keypair.seed(), KEYSTORE_CONTENT, password)
    progress?.(100)
    return JSON.stringify({
      ...json,
      address: this.address,
      meta: { keyType: 'ml-dsa-65' },
    })
  }

  // Restore from encrypted JSON written by encrypt(). The mnemonic isn't
  // stored, so `wallet.mnemonic` is '' (same as ethers.js).
  static async fromEncryptedJson(
    json: string,
    password: string,
    progress?: (percent: number) => void
  ): Promise<Wallet> {
    await ensureReady()
    progress?.(0)

    let parsed: any
    try {
      parsed = JSON.parse(json)
    } catch {
      throw new AwarizonError('Encrypted wallet is not valid JSON.', 'INVALID_KEYSTORE')
    }
    if (!parsed?.encoding?.content?.includes('ml-dsa-65')) {
      throw new AwarizonError(
        'This keystore is not a post-quantum (ML-DSA-65) Awarizon wallet. ' +
        'Older sr25519/ECDSA keystores cannot sign on this chain.',
        'INVALID_KEYSTORE'
      )
    }

    let seed: Uint8Array
    try {
      seed = jsonDecrypt(parsed, password)
    } catch {
      throw new AwarizonError(
        'Failed to decrypt wallet. Check your password and try again.',
        'WRONG_PASSWORD'
      )
    }
    const wallet = new Wallet('', PqKeypair.fromSeed(seed))
    if (parsed.address && parsed.address !== wallet.address) {
      throw new AwarizonError(
        'Decrypted key does not match the keystore address.',
        'INVALID_KEYSTORE'
      )
    }
    progress?.(100)
    return wallet
  }

  // ─── SIGNING ──────────────────────────────────

  // Sign an off-chain message; returns the 0x-hex SCALE-encoded PqSignature.
  // The bytes are wrapped in <Bytes>…</Bytes> so the signature can never pass
  // as an extrinsic signature. Check with verifyPqMessage from @awarizon/sdk.
  signMessage(message: string | Uint8Array): string {
    return u8aToHex(this._keypair.signMessage(message))
  }

  // ─── CHAIN CONNECTION ─────────────────────────
  // Connect to Awarizon chain — returns a Signer
  // Like ethers.js wallet.connect(provider)

  async connect(endpoint?: string): Promise<Signer> {
    const ep = endpoint ?? getDefaultEndpoint()
    const { Signer } = await import('./Signer')
    return Signer._create(ep, this._keypair)
  }

  // Internal access for Signer creation
  _getKeypair(): PqKeypair {
    return this._keypair
  }
}

function getDefaultEndpoint(): string {
  if (typeof process !== 'undefined') {
    return process.env.AWARIZON_ENDPOINT
      ?? 'wss://rpc.awarizon.com'
  }
  return 'wss://rpc.awarizon.com'
}
