import { u8aToHex } from '@polkadot/util'
import type { PqKeypair } from '@awarizon/sdk'
import { Provider } from './Provider'
import { AwarizonError } from './errors'
import { isLocalKeypair, type InjectedSigner, type SigningSource } from './utils'

export class Signer extends Provider {
  private _source: SigningSource

  private constructor(
    endpoint: string,
    source: SigningSource
  ) {
    super(endpoint)
    this._source = source
  }

  // Internal factory — called by Wallet.connect()
  static async _create(
    endpoint: string,
    keypair: PqKeypair
  ): Promise<Signer> {
    const signer = new Signer(endpoint, keypair)
    await signer._connect()
    return signer
  }

  // Connect using a browser-extension account (the Awarizon wallet, or any
  // injected signer) instead of a local key pair. `injectedSigner` is the
  // `signer` field from `web3FromAddress(address)` (@polkadot/extension-dapp).
  // Its signPayload must return a SCALE-encoded PqSignature (ML-DSA-65).
  static async fromInjected(
    endpoint: string,
    address: string,
    injectedSigner: InjectedSigner
  ): Promise<Signer> {
    const signer = new Signer(
      endpoint, { address, signer: injectedSigner }
    )
    await signer._connect()
    return signer
  }

  protected async _connect(): Promise<void> {
    await super._connect()
    // Reinitialize modules with the signing source
    this._initModules(this._source)
  }

  get address(): string {
    return this._source.address
  }

  // The local ML-DSA key pair, or null for browser-extension accounts
  // (an extension never exposes its keys).
  getKeypair(): PqKeypair | null {
    return isLocalKeypair(this._source) ? this._source : null
  }

  /** @deprecated Use getKeypair(). Accounts are ML-DSA-65 now, not KeyringPairs. */
  getPair(): PqKeypair | null {
    return this.getKeypair()
  }

  // Sign an off-chain message with the local key; returns the 0x-hex
  // SCALE-encoded PqSignature over `<Bytes>message</Bytes>`. Verify with
  // verifyPqMessage from @awarizon/sdk. Extension-backed signers must use
  // their own signRaw flow.
  signMessage(message: string | Uint8Array): string {
    const keypair = this.getKeypair()
    if (!keypair) {
      throw new AwarizonError(
        'signMessage() requires a local wallet. ' +
        'Browser-extension accounts cannot sign raw messages here.',
        'NOT_SUPPORTED'
      )
    }
    return u8aToHex(keypair.signMessage(message))
  }
}
