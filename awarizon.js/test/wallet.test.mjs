// `npm test` (builds dist first)
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { decodeAddress } from '@polkadot/util-crypto'
import { u8aToHex } from '@polkadot/util'
import { Wallet, verifyPqMessage, verifyPqSignature } from '../dist/index.mjs'

const ALICE = '0x5182b38ad2d4ff7d23a7c11cab43de0a68437f2ee1595d8bf9309324e2bcd389'

test('dev Alice wallet matches the chain dev account', async () => {
  const w = await Wallet.fromDevUri('//Alice')
  assert.equal(w.accountId, ALICE)
  assert.equal(u8aToHex(decodeAddress(w.address)), ALICE)
})

test('random wallet restores from its mnemonic', async () => {
  const w = await Wallet.createRandom()
  const restored = await Wallet.fromMnemonic(w.mnemonic)
  assert.equal(restored.address, w.address)
  await assert.rejects(Wallet.fromMnemonic(w.mnemonic + '//1'))
})

test('encrypted keystore round trip', async () => {
  const w = await Wallet.createRandom()
  const json = await w.encrypt('correct horse')
  const back = await Wallet.fromEncryptedJson(json, 'correct horse')
  assert.equal(back.address, w.address)
  await assert.rejects(Wallet.fromEncryptedJson(json, 'wrong'), /WRONG_PASSWORD|password/i)
})

test('signMessage verifies and is not a raw signature', async () => {
  const w = await Wallet.fromDevUri('//Bob')
  const sig = w.signMessage('hello')
  assert.ok(verifyPqMessage('hello', sig, w.address))
  assert.ok(!verifyPqSignature('hello', sig, w.address))
})
