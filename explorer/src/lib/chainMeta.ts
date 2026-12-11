// Awarizon chain identity. Accounts are AccountId32 (blake2_256 of an
// ML-DSA-65 public key), written as SS58 addresses. There is no EVM, so no
// EVM chain ID.
export const AWARIZON_CHAIN = {
  chainName: 'Awarizon Testnet',
  rpcUrl: 'wss://rpc.awarizon.com',
  ss58Format: 42,
  signatureScheme: 'ML-DSA-65',
  tokenSymbol: 'RIZ',
  tokenDecimals: 18,
  specVersion: 1,
  color: '#F9A900',
  explorerUrl: 'https://rizscan.awarizon.com',
} as const
