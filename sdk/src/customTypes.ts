// Custom SCALE type registry and RPC definitions for @polkadot/api.
// Enum variants and struct field names derived from:
//   pallets/awarizon-types/src/lib.rs
//   pallets/awarizon-consensus/src/lib.rs
//   node/src/awarizon_rpc.rs

export const awarizonTypes = {
  // primitives/awarizon-pq/src/lib.rs — post-quantum account signatures.
  // With runtime metadata, polkadot.js takes `ExtrinsicSignature`/`Address`/
  // `AccountId` from the UncheckedExtrinsic type params anyway; these keep the
  // registry right before metadata loads and for offline encoding. The SCALE
  // encoding of PqSignature is `public ‖ signature` (5261 bytes, no prefixes).
  // The 3309-byte signature is split as `([u8; 2048], [u8; 1261])`, matching the
  // runtime metadata: polkadot.js rejects fixed arrays longer than 2048. The
  // encoded bytes are identical to a single `[u8; 3309]`.
  AccountId: 'AccountId32',
  Address: 'MultiAddress',
  LookupSource: 'MultiAddress',
  MlDsaPublic: '[u8; 1952]',
  MlDsaSignature: '([u8; 2048], [u8; 1261])',
  PqSignature: {
    public: 'MlDsaPublic',
    signature: 'MlDsaSignature',
  },
  ExtrinsicSignature: 'PqSignature',

  // pallets/awarizon-types/src/lib.rs — enum AppCategory
  AppCategory: {
    _enum: [
      'DeFi',
      'Gaming',
      'Social',
      'Productivity',
      'Infrastructure',
      'DigitalAssets',
      'DeveloperTools',
      'Education',
    ],
  },

  // pallets/awarizon-types/src/lib.rs — enum CampaignStatus
  CampaignStatus: {
    _enum: ['Pending', 'Active', 'Expired', 'Terminated'],
  },

  // pallets/awarizon-types/src/lib.rs — enum InboxRecordStatus
  InboxRecordStatus: {
    _enum: ['Pending', 'Delivered', 'Dismissed', 'Engaged'],
  },

  // pallets/awarizon-types/src/lib.rs — enum DeveloperStatus
  DeveloperStatus: {
    _enum: ['Unverified', 'Verified', 'Suspended'],
  },

  // pallets/awarizon-types/src/lib.rs — enum TransactionType
  TransactionType: {
    _enum: ['Financial', 'Distribution', 'System'],
  },

  // pallets/awarizon-types/src/lib.rs — struct TargetingCriteria
  TargetingCriteria: {
    wallet_age_min: 'Option<u32>',
    wallet_age_max: 'Option<u32>',
    riz_balance_min: 'Option<u128>',
    riz_balance_max: 'Option<u128>',
    activity_min: 'Option<u32>',
    activity_max: 'Option<u32>',
    region_codes: 'Vec<u8>',
    category_history: 'Vec<AppCategory>',
    custom_logic_hash: 'Option<H256>',
  },

  // pallets/awarizon-types/src/lib.rs — struct DeveloperProfile<AccountId, BlockNumber>
  DeveloperProfile: {
    account: 'AccountId',
    staked_riz: 'u128',
    status: 'DeveloperStatus',
    first_distribution_block: 'Option<u32>',
    violation_count: 'u32',
    total_campaigns: 'u32',
    total_deliveries: 'u64',
  },

  // pallets/awarizon-types/src/lib.rs — struct AppManifest<AccountId, BlockNumber>
  AppManifest: {
    manifest_hash: 'H256',
    developer: 'AccountId',
    category: 'AppCategory',
    registered_at: 'u32',
    metadata_uri: 'Vec<u8>',
  },

  // pallets/awarizon-types/src/lib.rs — struct Campaign<AccountId, BlockNumber>
  Campaign: {
    campaign_id: 'H256',
    developer: 'AccountId',
    manifest_hash: 'H256',
    targeting: 'TargetingCriteria',
    status: 'CampaignStatus',
    created_at: 'u32',
    expires_at: 'u32',
    max_deliveries: 'u64',
    current_deliveries: 'u64',
    storage_fee_paid: 'u128',
  },

  // pallets/awarizon-types/src/lib.rs — struct InboxRecord<AccountId, BlockNumber>
  InboxRecord: {
    record_id: 'H256',
    campaign_id: 'H256',
    developer: 'AccountId',
    manifest_hash: 'H256',
    category: 'AppCategory',
    status: 'InboxRecordStatus',
    delivered_at: 'u32',
    engaged_at: 'Option<u32>',
    reward_claimed: 'bool',
  },

  // pallets/awarizon-consensus/src/lib.rs — struct ValidatorInfo<AccountId>
  ValidatorInfo: {
    account: 'AccountId',
    self_stake: 'u128',
    delegated_stake: 'u128',
    region_code: 'u8',
    country_code: 'u8',
    uptime_bps: 'u32',
    finality_bps: 'u32',
    blocks_bps: 'u32',
    slash_count: 'u32',
    is_active: 'bool',
    epoch_registered: 'u64',
  },

  // pallets/awarizon-consensus/src/lib.rs — struct Delegation<AccountId>
  Delegation: {
    delegator: 'AccountId',
    validator: 'AccountId',
    amount: 'u128',
    epoch_delegated: 'u64',
  },
}

// RPC method definitions for @polkadot/api.
// All methods are in the "awarizon" namespace and return JSON (not SCALE).
// Wire names from: node/src/awarizon_rpc.rs #[method(name = "...")]
export const awarizonRpc = {
  awarizon: {
    // Developer endpoints
    getDeveloperProfile: {
      description: 'Get developer profile by account address (0x-hex)',
      params: [{ name: 'account', type: 'Text' }],
      type: 'Json',
    },
    getDeveloperCampaigns: {
      description: 'Get all campaign IDs for a developer',
      params: [{ name: 'account', type: 'Text' }],
      type: 'Json',
    },
    getDeveloperManifests: {
      description: 'Get all manifest hashes for a developer',
      params: [{ name: 'account', type: 'Text' }],
      type: 'Json',
    },

    // Campaign endpoints
    getCampaign: {
      description: 'Get campaign details by campaign ID (0x hex)',
      params: [{ name: 'campaign_id', type: 'H256' }],
      type: 'Json',
    },
    getActiveCampaignCount: {
      description: 'Get the number of currently active campaigns',
      params: [],
      type: 'u64',
    },
    getCampaignDeliveryStatus: {
      description: 'Get delivery progress for a campaign',
      params: [{ name: 'campaign_id', type: 'H256' }],
      type: 'Json',
    },

    // Inbox endpoints
    getInboxCount: {
      description: 'Get number of inbox records for a wallet',
      params: [{ name: 'wallet', type: 'Text' }],
      type: 'u32',
    },
    getInboxRecord: {
      description: 'Get a specific inbox record by wallet and record ID',
      params: [
        { name: 'wallet', type: 'Text' },
        { name: 'record_id', type: 'Text' },
      ],
      type: 'Json',
    },

    // Targeting endpoints
    getWalletTargetingProfile: {
      description: 'Get pre-computed targeting profile for a wallet',
      params: [{ name: 'wallet', type: 'Text' }],
      type: 'Json',
    },
    checkCampaignMatch: {
      description: 'Check cached targeting match result for (campaign, wallet)',
      params: [
        { name: 'campaign_id', type: 'Text' },
        { name: 'wallet', type: 'Text' },
      ],
      type: 'bool',
    },

    // Validator endpoints
    getActiveValidators: {
      description: 'Get addresses (0x-hex) of all active validators',
      params: [],
      type: 'Vec<Text>',
    },
    getValidatorCount: {
      description: 'Get total number of active validators',
      params: [],
      type: 'u32',
    },
    getValidatorPerformance: {
      description: 'Get performance metrics for a validator',
      params: [{ name: 'account', type: 'Text' }],
      type: 'Json',
    },

    // Network stats endpoints
    getNetworkStats: {
      description: 'Get Awarizon network statistics',
      params: [],
      type: 'Json',
    },
    getTokenStats: {
      description: 'Get token issuance and engagement pool statistics',
      params: [],
      type: 'Json',
    },
    getRecentTransactions: {
      description: 'Get recent transactions across the chain',
      params: [],
      type: 'Json',
    },
    getBlockTransactions: {
      description: 'Get all transactions in a specific block',
      params: [{ name: 'block_number', type: 'u32' }],
      type: 'Json',
    },

    // Identity endpoints
    getIdentity: {
      description: 'Get identity record for an account',
      params: [
        { name: 'account', type: 'Text' },
        { name: 'at', type: 'Option<Hash>' },
      ],
      type: 'Json',
    },
    lookupName: {
      description: 'Resolve a .riz name to an account and identity',
      params: [
        { name: 'name', type: 'Text' },
        { name: 'at', type: 'Option<Hash>' },
      ],
      type: 'Json',
    },
    isNameAvailable: {
      description: 'Check if a .riz name is available to register',
      params: [
        { name: 'name', type: 'Text' },
        { name: 'at', type: 'Option<Hash>' },
      ],
      type: 'bool',
    },
    getTotalIdentities: {
      description: 'Get total number of registered identities',
      params: [{ name: 'at', type: 'Option<Hash>' }],
      type: 'u32',
    },

    // Links endpoints
    getLinkedAddresses: {
      description: 'Get all linked external addresses for an account',
      params: [
        { name: 'account', type: 'Text' },
        { name: 'at', type: 'Option<Hash>' },
      ],
      type: 'Json',
    },
  },

  // DEX endpoints — separate "dex" namespace, unlike the rest of the
  // RPC surface which lives under "awarizon". Matches the wire names
  // in node/src/awarizon_rpc.rs (dex_getPool, dex_getQuote, ...).
  // Asset params/returns are serde JSON (a bare string "native" or a
  // { token: n } object), not SCALE — declared as 'Json' so
  // @polkadot/api passes them through unchanged instead of trying to
  // SCALE-encode/decode them.
  dex: {
    getPool: {
      description: 'Get pool info for an asset pair',
      params: [
        { name: 'asset_a', type: 'Json' },
        { name: 'asset_b', type: 'Json' },
      ],
      type: 'Json',
    },
    getQuote: {
      description: 'Get a price quote for a swap',
      params: [
        { name: 'asset_in', type: 'Json' },
        { name: 'asset_out', type: 'Json' },
        { name: 'amount_in', type: 'Text' },
      ],
      type: 'Json',
    },
    getTwap: {
      description: 'Get TWAP price accumulator data for a pool',
      params: [
        { name: 'asset_a', type: 'Json' },
        { name: 'asset_b', type: 'Json' },
      ],
      type: 'Json',
    },
    getAllPools: {
      description: 'Get all DEX pools, up to limit',
      params: [{ name: 'limit', type: 'u32' }],
      type: 'Json',
    },
    getFeeDestination: {
      description: 'Get protocol fee destination ("burn" or "treasury")',
      params: [],
      type: 'Text',
    },
    getTotalBurned: {
      description: 'Get total protocol fees burned, as planck decimal string',
      params: [],
      type: 'Text',
    },
  },
}
