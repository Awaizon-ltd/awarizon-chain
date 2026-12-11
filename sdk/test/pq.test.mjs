// Run with `npm test` (builds dist first). Set UPDATE_VECTORS=1 to rewrite
// the cross-language vector that primitives/awarizon-pq verifies in Rust.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { TypeRegistry } from '@polkadot/types'
import { hexToU8a, stringToU8a, u8aToHex } from '@polkadot/util'
import { blake2AsU8a, decodeAddress } from '@polkadot/util-crypto'
import {
  PqKeypair,
  createPqSigner,
  awarizonTypes,
  verifyPqSignature,
  verifyPqMessage,
  isValidAddress,
  PQ_ENCODED_SIGNATURE_LEN,
} from '../dist/index.mjs'

// awarizon_pq::dev — primitives/awarizon-pq/src/lib.rs
const RUST_DEV_ACCOUNTS = {
  '//Alice': '0x5182b38ad2d4ff7d23a7c11cab43de0a68437f2ee1595d8bf9309324e2bcd389',
  '//Bob': '0x3fc7fa3dd060a1f6a1544149bb758e7b99f0cef70469c5c5bb1e6ccc5eb33a61',
  '//Charlie': '0x157ac0b8ccb3a4ee1229de172aacaae2e3bc22f96f6464182c2b7765a7445579',
  '//Dave': '0x24aface4a63e9482eadb34d199af5f5d97646bb046ef573a00a8e5cf31f3f1ab',
}

const VECTOR_PATH = fileURLToPath(new URL('../../primitives/awarizon-pq/tests/js_vectors.txt', import.meta.url))

const alice = PqKeypair.fromDevUri('//Alice')
const bob = PqKeypair.fromDevUri('//Bob')

test('dev account ids match the Rust constants', () => {
  for (const [uri, expected] of Object.entries(RUST_DEV_ACCOUNTS)) {
    const kp = PqKeypair.fromDevUri(uri)
    assert.equal(u8aToHex(kp.accountId), expected, uri)
    assert.deepEqual(decodeAddress(kp.address), hexToU8a(expected))
  }
})

test('sizes match FIPS 204 ML-DSA-65', () => {
  assert.equal(alice.publicKey.length, 1952)
  assert.equal(alice.signRaw('hello').length, 3309)
  assert.equal(alice.sign('hello').length, PQ_ENCODED_SIGNATURE_LEN)
})

test('address is SS58 prefix 42 and validates', () => {
  assert.ok(alice.address.startsWith('5'))
  assert.ok(isValidAddress(alice.address))
  assert.ok(isValidAddress(u8aToHex(alice.accountId)))
  assert.ok(!isValidAddress('0x' + '11'.repeat(20)))
})

test('sign / verify round trip and rejections', () => {
  const msg = stringToU8a('transfer 10 RIZ')
  const sig = alice.sign(msg)
  assert.ok(verifyPqSignature(msg, sig, alice.address))
  assert.ok(!verifyPqSignature(stringToU8a('transfer 99 RIZ'), sig, alice.address))
  assert.ok(!verifyPqSignature(msg, sig, bob.address), 'key hash must match the account')
  const tampered = sig.slice()
  tampered[2000] ^= 1
  assert.ok(!verifyPqSignature(msg, tampered, alice.address))
})

test('signing is deterministic', () => {
  assert.deepEqual(alice.sign('x'), PqKeypair.fromSeed(alice.seed()).sign('x'))
})

test('signMessage is wrapped and cannot pass as a raw signature', () => {
  const sig = alice.signMessage('hello')
  assert.ok(verifyPqMessage('hello', sig, alice.address))
  assert.ok(!verifyPqSignature(stringToU8a('hello'), sig, alice.address))
})

test('mnemonic derivation is stable and rejects derivation paths', () => {
  const phrase = 'bottom drive obey lake curtain smoke basket hold race lonely fit walk'
  assert.equal(PqKeypair.fromMnemonic(phrase).address, PqKeypair.fromMnemonic(phrase).address)
  assert.notEqual(PqKeypair.fromMnemonic(phrase).address, PqKeypair.fromMnemonic(phrase, 'pw').address)
  assert.throws(() => PqKeypair.fromMnemonic(phrase + '//Alice'))
})

test('polkadot.js signer signs the extrinsic payload (with >256-byte hashing)', async () => {
  const registry = new TypeRegistry()
  registry.register(awarizonTypes)
  const signer = createPqSigner(registry, alice)
  for (const methodLen of [10, 400]) {
    const payload = {
      address: alice.address,
      method: u8aToHex(new Uint8Array(methodLen).fill(7)),
      era: '0x00',
      nonce: '0x00000000',
      tip: '0x00000000000000000000000000000000',
      specVersion: '0x00000001',
      transactionVersion: '0x00000001',
      genesisHash: '0x' + '11'.repeat(32),
      blockHash: '0x' + '11'.repeat(32),
      blockNumber: '0x00000000',
      signedExtensions: registry.signedExtensions,
      version: 4,
    }
    const { signature } = await signer.signPayload(payload)
    const bytes = registry.createType('ExtrinsicPayload', payload, { version: 4 }).toU8a({ method: true })
    const signed = bytes.length > 256 ? blake2AsU8a(bytes, 256) : bytes
    assert.ok(verifyPqSignature(signed, signature, alice.address), `method ${methodLen} bytes`)
  }
})

test('PqSignature encodes into the extrinsic as public ‖ signature', () => {
  const registry = new TypeRegistry()
  registry.register(awarizonTypes)
  const sig = alice.sign('payload')
  const decoded = registry.createType('ExtrinsicSignature', sig)
  assert.equal(decoded.toU8a().length, PQ_ENCODED_SIGNATURE_LEN)
  assert.deepEqual(decoded.toU8a(), sig)
  const xsig = registry.createType('ExtrinsicSignatureV4')
  xsig.addSignature(alice.address, sig, {
    method: '0x00', era: '0x00', nonce: 0, tip: 0, specVersion: 1, transactionVersion: 1,
    genesisHash: '0x' + '11'.repeat(32), blockHash: '0x' + '11'.repeat(32),
  })
  const enc = xsig.toU8a()
  // MultiAddress::Id (0x00 ‖ 32-byte id), then the 5261-byte signature
  assert.equal(enc[0], 0)
  assert.deepEqual(enc.subarray(1, 33), alice.accountId)
  assert.deepEqual(enc.subarray(33, 33 + PQ_ENCODED_SIGNATURE_LEN), sig)
})

test('cross-language vector (verified by primitives/awarizon-pq in Rust)', () => {
  const message = stringToU8a('Awarizon cross-language test vector: JS signs, Rust verifies.')
  const lines = [
    '# ML-DSA-65 test vector produced by sdk/test/pq.test.mjs (UPDATE_VECTORS=1 to regenerate).',
    '# Checked by `dev_key_js_vector` in primitives/awarizon-pq/src/lib.rs.',
    'uri=//Alice',
    `account=${u8aToHex(alice.accountId).slice(2)}`,
    `message=${u8aToHex(message).slice(2)}`,
    `signature=${u8aToHex(alice.sign(message)).slice(2)}`,
    '',
  ].join('\n')
  if (process.env.UPDATE_VECTORS) writeFileSync(VECTOR_PATH, lines)
  assert.equal(readFileSync(VECTOR_PATH, 'utf8').replace(/\r\n/g, '\n'), lines)
})
