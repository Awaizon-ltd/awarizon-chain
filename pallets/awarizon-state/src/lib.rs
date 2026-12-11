//! # Awarizon State
//!
//! Developer registry (10,000 RIZ stake gate), app manifests, campaigns, the
//! per-wallet inbox, engagement rewards, and the daily epoch clock.
//!
//! Everything that used to run through off-chain-worker unsigned transactions
//! (campaign expiry, epoch advance, inbox pruning, campaign delivery) now runs
//! deterministically inside block hooks:
//!
//! - `on_initialize` advances the epoch when it is due and expires the
//!   campaigns scheduled for this block (bounded per block).
//! - `on_idle` spends only the block's leftover weight on queued campaign
//!   deliveries, cleanup of finished campaigns, and pruning old inbox records.
//!
//! No call in this pallet accepts an unsigned transaction.

#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

pub use pallet::*;

#[frame_support::pallet]
pub mod pallet {
    use alloc::vec::Vec;
    use frame_support::{
        pallet_prelude::*,
        traits::{
            ConstU32, Currency, EnsureOrigin, ExistenceRequirement, Get, ReservableCurrency,
            WithdrawReasons,
        },
        weights::WeightMeter,
        BoundedVec,
    };
    use frame_system::pallet_prelude::*;
    use pallet_awarizon_types::{
        AppCategory, AppManifest, Campaign, CampaignStatus, DeveloperProfile, DeveloperStatus,
        EpochRewardDistributor, InboxRecord, InboxRecordStatus, TargetingCriteria,
        DEVELOPER_UNBONDING_BLOCKS, EPOCH_LENGTH_BLOCKS, INBOX_PRUNING_THRESHOLD_BLOCKS,
        MAX_CAMPAIGNS_EXPIRING_PER_BLOCK, MAX_INBOX_RECORDS,
    };
    use sp_runtime::{traits::SaturatedConversion, Saturating};

    pub(crate) type BalanceOf<T> =
        <<T as Config>::Currency as Currency<<T as frame_system::Config>::AccountId>>::Balance;

    /// Raw storage key used as an iteration cursor.
    pub type RawCursor = BoundedVec<u8, ConstU32<256>>;

    /// A campaign queued for protocol delivery. The developer's fee for the
    /// remaining delivery cap is held in `escrow` (reserved on their account)
    /// and charged per wallet actually delivered to; the rest is refunded.
    /// A campaign's engagement reward budget. `remaining`/`owed` are the
    /// developer's own funds, reserved on its account. `sponsored_*` is
    /// assistance granted by governance from the engagement pool; those funds
    /// stay in the pool until a reward is claimed. `remaining` can still be
    /// allocated by attestations; `owed` is allocated but not yet claimed.
    #[derive(Clone, Debug, Default, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen)]
    pub struct RewardBudget {
        pub remaining: u128,
        pub owed: u128,
        pub sponsored_remaining: u128,
        pub sponsored_owed: u128,
    }

    impl RewardBudget {
        fn is_empty(&self) -> bool {
            self.remaining == 0 && self.owed == 0 && self.sponsored_remaining == 0 && self.sponsored_owed == 0
        }
    }

    #[derive(Clone, Debug, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen)]
    pub struct DeliveryJob {
        /// Raw key of the last `WalletIndexed` entry scanned, or `None` at start.
        pub cursor: Option<RawCursor>,
        /// Fee per delivered wallet, fixed when the job was scheduled.
        pub fee_per_wallet: u128,
        /// Fee still held in reserve for this job.
        pub escrow: u128,
    }

    /// Developer stake that is leaving: still reserved and slashable until `unlock_at`.
    #[derive(Clone, Debug, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen)]
    pub struct Unbonding<BlockNumber> {
        pub amount: u128,
        pub unlock_at: BlockNumber,
    }

    #[pallet::pallet]
    pub struct Pallet<T>(_);

    #[pallet::config]
    pub trait Config: frame_system::Config {
        type RuntimeEvent: From<Event<Self>> + IsType<<Self as frame_system::Config>::RuntimeEvent>;
        type Currency: ReservableCurrency<Self::AccountId>;
        /// Stake a developer must hold to be `Verified` (launch and distribute apps).
        type VerificationStakeThreshold: Get<u128>;
        /// Engagement pool: receives campaign storage fees, pays engagement rewards.
        type InboxStateReserveAccount: Get<Self::AccountId>;
        /// Origin allowed to suspend/reinstate developers and set the delivery fee.
        type ForceOrigin: EnsureOrigin<Self::RuntimeOrigin>;

        /// Notified exactly once per epoch advance so the staking pallet can run its
        /// reward distribution without a direct crate dependency between the two pallets.
        type RewardDistributor: pallet_awarizon_types::EpochRewardDistributor;
    }

    // ================================================================
    // DEVELOPER REGISTRY
    // ================================================================

    #[pallet::storage]
    pub type DeveloperProfiles<T: Config> = StorageMap<
        _,
        Blake2_128Concat,
        T::AccountId,
        DeveloperProfile<T::AccountId, BlockNumberFor<T>>,
    >;

    /// Number of currently active campaigns per developer.
    #[pallet::storage]
    pub type DeveloperActiveCampaigns<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, u32, ValueQuery>;

    /// Stake a developer has asked to withdraw, waiting out the unbonding period.
    #[pallet::storage]
    pub type DeveloperUnbonding<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, Unbonding<BlockNumberFor<T>>>;

    // ================================================================
    // MANIFEST REGISTRY
    // ================================================================

    #[pallet::storage]
    pub type AppManifests<T: Config> = StorageMap<
        _,
        Blake2_128Concat,
        [u8; 32],
        AppManifest<T::AccountId, BlockNumberFor<T>>,
    >;

    /// All manifest hashes registered by a specific developer.
    #[pallet::storage]
    pub type DeveloperManifests<T: Config> = StorageMap<
        _,
        Blake2_128Concat,
        T::AccountId,
        BoundedVec<[u8; 32], ConstU32<1000>>,
        ValueQuery,
    >;

    // ================================================================
    // CAMPAIGN STORAGE
    // ================================================================

    #[pallet::storage]
    pub type Campaigns<T: Config> = StorageMap<
        _,
        Blake2_128Concat,
        [u8; 32],
        Campaign<T::AccountId, BlockNumberFor<T>>,
    >;

    /// Campaign IDs created by a developer that are still in state (active, or
    /// ended and awaiting cleanup).
    #[pallet::storage]
    pub type DeveloperCampaigns<T: Config> = StorageMap<
        _,
        Blake2_128Concat,
        T::AccountId,
        BoundedVec<[u8; 32], ConstU32<500>>,
        ValueQuery,
    >;

    /// Total number of currently active campaigns.
    #[pallet::storage]
    pub type ActiveCampaignCount<T: Config> = StorageValue<_, u64, ValueQuery>;

    /// Campaigns scheduled to expire at a block, processed in `on_initialize`.
    #[pallet::storage]
    pub type ExpiryQueue<T: Config> = StorageMap<
        _,
        Twox64Concat,
        BlockNumberFor<T>,
        BoundedVec<[u8; 32], ConstU32<MAX_CAMPAIGNS_EXPIRING_PER_BLOCK>>,
        ValueQuery,
    >;

    /// Ended campaigns whose per-wallet delivery markers are being cleared in
    /// `on_idle`. The value is the `clear_prefix` cursor.
    #[pallet::storage]
    pub type CampaignsToClean<T: Config> =
        StorageMap<_, Blake2_128Concat, [u8; 32], Option<RawCursor>, ValueQuery>;

    // ================================================================
    // INBOX STORAGE
    // ================================================================

    /// All inbox records for a wallet, keyed by (wallet, record_id).
    #[pallet::storage]
    pub type InboxRecords<T: Config> = StorageDoubleMap<
        _,
        Blake2_128Concat,
        T::AccountId,
        Blake2_128Concat,
        [u8; 32],
        InboxRecord<T::AccountId, BlockNumberFor<T>>,
    >;

    /// How many inbox records a wallet currently holds (records in state).
    #[pallet::storage]
    pub type WalletInboxCount<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, u32, ValueQuery>;

    /// Cumulative total deliveries across all time.
    #[pallet::storage]
    pub type TotalDeliveries<T: Config> = StorageValue<_, u64, ValueQuery>;

    /// Wallets a campaign has already delivered to. Cleared when the campaign ends.
    #[pallet::storage]
    pub type DeliveredTo<T: Config> = StorageDoubleMap<
        _,
        Blake2_128Concat,
        [u8; 32],
        Blake2_128Concat,
        T::AccountId,
        (),
        OptionQuery,
    >;

    /// Raw key where the background inbox pruning sweep resumes.
    #[pallet::storage]
    pub type PruneCursor<T: Config> = StorageValue<_, RawCursor, OptionQuery>;

    // ================================================================
    // ENGAGEMENT STORAGE
    // ================================================================

    /// Block at which a wallet engaged with a specific record.
    #[pallet::storage]
    pub type EngagementTimestamps<T: Config> = StorageDoubleMap<
        _,
        Blake2_128Concat,
        T::AccountId,
        Blake2_128Concat,
        [u8; 32],
        BlockNumberFor<T>,
    >;

    /// How many engagement events a wallet submitted today.
    #[pallet::storage]
    pub type DailyEngagementCount<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, u32, ValueQuery>;

    /// The account a developer authorizes to attest engagements for its
    /// campaigns (typically the app's backend key). The developer can always
    /// attest itself.
    #[pallet::storage]
    pub type Attesters<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, T::AccountId, OptionQuery>;

    /// Engagement reward budget per campaign, funded and reserved by its developer.
    #[pallet::storage]
    pub type CampaignRewards<T: Config> =
        StorageMap<_, Blake2_128Concat, [u8; 32], RewardBudget, ValueQuery>;

    /// Records whose reward was allocated from engagement-pool assistance
    /// rather than the developer's own budget.
    #[pallet::storage]
    pub type PoolFundedRecords<T: Config> = StorageMap<_, Blake2_128Concat, [u8; 32], (), OptionQuery>;

    /// Engagement-pool funds promised to campaigns (unallocated + owed). Grants
    /// can't exceed the pool balance minus this.
    #[pallet::storage]
    pub type CommittedSponsorship<T: Config> = StorageValue<_, u128, ValueQuery>;

    /// Assistance a developer has asked governance for, per campaign.
    #[pallet::storage]
    pub type SponsorshipRequests<T: Config> = StorageMap<_, Blake2_128Concat, [u8; 32], u128, OptionQuery>;

    /// The block at which a wallet's daily engagement count was last reset.
    #[pallet::storage]
    pub type LastEngagementResetBlock<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, BlockNumberFor<T>>;

    // ================================================================
    // STAKING STORAGE
    // ================================================================

    /// How much RIZ each developer has staked for distribution rights.
    #[pallet::storage]
    pub type DeveloperStakes<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, u128, ValueQuery>;

    /// Total RIZ staked across all developers (excludes unbonding stake).
    #[pallet::storage]
    pub type TotalStaked<T: Config> = StorageValue<_, u128, ValueQuery>;

    // ================================================================
    // INBOX STATE RESERVE
    // ================================================================

    /// Storage fees held in the engagement pool, net of rewards paid.
    #[pallet::storage]
    pub type InboxStateReserveBalance<T: Config> = StorageValue<_, u128, ValueQuery>;

    /// Cumulative total of user extrinsics processed since genesis.
    #[pallet::storage]
    pub type TotalExtrinsics<T: Config> = StorageValue<_, u64, ValueQuery>;

    // ================================================================
    // TARGETING INDEX (opt-in)
    // ================================================================

    /// Interest categories a wallet opted into (category IDs as u8).
    #[pallet::storage]
    pub type WalletCategoryHistory<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, BoundedVec<u8, ConstU32<8>>, ValueQuery>;

    /// Region a wallet opted into for geographic targeting.
    #[pallet::storage]
    pub type WalletRegionCode<T: Config> = StorageMap<_, Blake2_128Concat, T::AccountId, u8>;

    /// Wallets that opted into targeting, with the block they first did so.
    /// Wallet age for targeting is measured from this block; activity is the
    /// account's on-chain nonce and balance is its free balance, so none of
    /// the numeric targeting inputs are self-reported.
    #[pallet::storage]
    pub type WalletIndexed<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, BlockNumberFor<T>, OptionQuery>;

    /// Total wallets currently opted into targeting.
    #[pallet::storage]
    pub type TotalWallets<T: Config> = StorageValue<_, u64, ValueQuery>;

    // ================================================================
    // EPOCH TRACKING
    // ================================================================

    /// Current epoch number.
    #[pallet::storage]
    pub type CurrentEpoch<T: Config> = StorageValue<_, u64, ValueQuery>;

    /// Block number when the current epoch started.
    #[pallet::storage]
    pub type EpochStartBlock<T: Config> = StorageValue<_, BlockNumberFor<T>, ValueQuery>;

    // ================================================================
    // PROTOCOL DELIVERY
    // ================================================================

    /// Campaigns queued for protocol delivery, processed in `on_idle`.
    #[pallet::storage]
    pub type DeliveryJobs<T: Config> = StorageMap<_, Blake2_128Concat, [u8; 32], DeliveryJob>;

    #[pallet::type_value]
    pub fn DefaultDeliveryFeePerWallet() -> u128 {
        pallet_awarizon_types::DEFAULT_DELIVERY_FEE_PER_WALLET
    }

    /// Fee per wallet delivered, in planck. Default 0.01 RIZ.
    #[pallet::storage]
    pub type DeliveryFeePerWallet<T: Config> =
        StorageValue<_, u128, ValueQuery, DefaultDeliveryFeePerWallet>;

    // ================================================================
    // EVENTS
    // ================================================================

    #[pallet::event]
    #[pallet::generate_deposit(pub(super) fn deposit_event)]
    pub enum Event<T: Config> {
        DeveloperRegistered { developer: T::AccountId },
        DeveloperVerified { developer: T::AccountId },
        /// Stake fell below the threshold: the developer can no longer distribute.
        DeveloperUnverified { developer: T::AccountId },
        DeveloperUnstaked { developer: T::AccountId, amount: u128, unlock_at: BlockNumberFor<T> },
        UnbondedWithdrawn { developer: T::AccountId, amount: u128 },
        DeveloperSuspended { developer: T::AccountId, slashed: u128 },
        DeveloperReinstated { developer: T::AccountId },
        ManifestRegistered { developer: T::AccountId, manifest_hash: [u8; 32] },
        ManifestDeregistered { developer: T::AccountId, manifest_hash: [u8; 32] },
        CampaignCreated { developer: T::AccountId, campaign_id: [u8; 32] },
        CampaignTerminated { campaign_id: [u8; 32] },
        CampaignExpired { campaign_id: [u8; 32] },
        AppDelivered { wallet: T::AccountId, record_id: [u8; 32], campaign_id: [u8; 32] },
        InboxRecordDismissed { wallet: T::AccountId, record_id: [u8; 32] },
        EngagementSubmitted { wallet: T::AccountId, record_id: [u8; 32] },
        RewardClaimed { wallet: T::AccountId, record_id: [u8; 32], amount: u128 },
        EpochAdvanced { epoch: u64, start_block: BlockNumberFor<T> },
        StorageFeeCollected { developer: T::AccountId, amount: u128 },
        StorageFeeBurned { amount: u128 },
        WalletIndexUpdated { wallet: T::AccountId },
        WalletIndexCleared { wallet: T::AccountId },
        DailyEngagementReset { wallet: T::AccountId },
        DeliveryFeeUpdated { fee_per_wallet: u128 },
        /// A campaign was queued for protocol delivery; `escrowed` is held, not spent.
        DeliveryScheduled { developer: T::AccountId, campaign_id: [u8; 32], escrowed: u128 },
        /// A block's worth of protocol deliveries for a campaign.
        DeliveryBatchProcessed { campaign_id: [u8; 32], count: u32, fee_charged: u128 },
        /// Protocol delivery finished; unused escrow returned to the developer.
        DeliveryCompleted { campaign_id: [u8; 32], total_delivered: u64, refunded: u128 },
        AttesterSet { developer: T::AccountId, attester: Option<T::AccountId> },
        RewardsFunded { campaign_id: [u8; 32], amount: u128, remaining: u128 },
        /// Unallocated reward budget returned to the developer when the campaign ended.
        RewardBudgetRefunded { campaign_id: [u8; 32], amount: u128 },
        SponsorshipRequested { campaign_id: [u8; 32], developer: T::AccountId, amount: u128 },
        /// Governance granted engagement-pool assistance to a campaign.
        CampaignSponsored { campaign_id: [u8; 32], amount: u128 },
        /// Unallocated assistance went back to the engagement pool.
        SponsorshipReturned { campaign_id: [u8; 32], amount: u128 },
        /// Old inbox records removed from state by the background sweep.
        InboxRecordsPruned { count: u32 },
    }

    // ================================================================
    // ERRORS
    // ================================================================

    #[pallet::error]
    pub enum Error<T> {
        DeveloperNotFound,
        DeveloperAlreadyRegistered,
        DeveloperNotVerified,
        DeveloperSuspended,
        ManifestNotFound,
        ManifestAlreadyRegistered,
        ManifestLimitReached,
        /// The manifest is still used by an active campaign.
        ManifestInUse,
        CampaignNotFound,
        CampaignNotActive,
        CampaignExpired,
        CampaignDeliveryLimitReached,
        CampaignAlreadyExists,
        /// Developer has 500 campaigns in state; wait for ended ones to be cleaned up.
        CampaignLimitReached,
        /// Duration must be between MIN and MAX campaign days.
        InvalidDuration,
        /// `max_deliveries` must be at least 1.
        InvalidDeliveryCap,
        /// Too many campaigns already expire around that block; pick another duration.
        ExpiryScheduleFull,
        InboxRecordNotFound,
        InboxAlreadyDelivered,
        InboxFull,
        /// Record is not in the state this action needs.
        InvalidRecordStatus,
        EngagementCooldownActive,
        EngagementDailyLimitReached,
        EngagementInvalid,
        /// A developer cannot engage with or claim rewards from their own campaign.
        SelfEngagement,
        RewardAlreadyClaimed,
        InsufficientStake,
        InsufficientBalance,
        TargetingDimensionLimitExceeded,
        InvalidManifestHash,
        InvalidCampaignId,
        Unauthorized,
        EpochNotReady,
        NotExpiredYet,
        ResetNotReady,
        DeliveryAlreadyTriggered,
        NoMatchingWallets,
        /// Wallet has not opted into targeting, or does not match the campaign.
        WalletNotTargeted,
        /// Wallet already received this campaign.
        AlreadyDeliveredToWallet,
        /// Unstaking below the threshold needs all of the developer's campaigns ended.
        ActiveCampaignsExist,
        NothingToWithdraw,
        UnbondingNotFinished,
        InvalidCategory,
        ZeroAmount,
        /// The campaign's reward budget can't cover another engagement.
        RewardBudgetExhausted,
        /// The signer is neither the campaign's developer nor its attester.
        NotAttester,
        /// Grant exceeds MAX_SPONSORSHIP_PER_GRANT or the pool's uncommitted balance.
        SponsorshipTooLarge,
    }

    // ================================================================
    // HOOKS
    // ================================================================

    #[pallet::hooks]
    impl<T: Config> Hooks<BlockNumberFor<T>> for Pallet<T> {
        fn on_initialize(n: BlockNumberFor<T>) -> Weight {
            let db = T::DbWeight::get();
            // on_finalize: TotalExtrinsics read+write.
            let mut weight = db.reads_writes(1, 1);

            // Campaigns scheduled to expire at this block (at most 50).
            weight.saturating_accrue(db.reads_writes(1, 1));
            let due = ExpiryQueue::<T>::take(n);
            for campaign_id in due {
                weight.saturating_accrue(db.reads(1));
                if let Some(campaign) = Campaigns::<T>::get(campaign_id) {
                    if campaign.status == CampaignStatus::Active {
                        weight.saturating_accrue(Self::end_campaign_weight());
                        Self::end_campaign(campaign_id, campaign, CampaignStatus::Expired);
                    }
                }
            }

            // Epoch clock.
            weight.saturating_accrue(db.reads(1));
            if Self::epoch_due(n) {
                weight.saturating_accrue(Self::epoch_advance_weight());
                let _ = Self::do_advance_epoch(n);
            }
            weight
        }

        fn on_finalize(_n: BlockNumberFor<T>) {
            // Index 0 is the timestamp inherent; count only user-submitted extrinsics.
            let user_count = frame_system::Pallet::<T>::extrinsic_count().saturating_sub(1);
            if user_count > 0 {
                TotalExtrinsics::<T>::mutate(|total| {
                    *total = total.saturating_add(user_count as u64);
                });
            }
        }

        fn on_idle(n: BlockNumberFor<T>, remaining: Weight) -> Weight {
            let mut meter = WeightMeter::with_limit(remaining);
            Self::process_deliveries(n, &mut meter);
            Self::process_cleanup(&mut meter);
            Self::process_pruning(n, &mut meter);
            meter.consumed()
        }
    }

    // ================================================================
    // CALLS
    // ================================================================

    #[pallet::call]
    impl<T: Config> Pallet<T> {
        #[pallet::call_index(0)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn register_developer(origin: OriginFor<T>) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            ensure!(
                !DeveloperProfiles::<T>::contains_key(&developer),
                Error::<T>::DeveloperAlreadyRegistered
            );
            let profile = DeveloperProfile {
                account: developer.clone(),
                staked_riz: 0u128,
                status: DeveloperStatus::Unverified,
                first_distribution_block: None,
                violation_count: 0u32,
                total_campaigns: 0u32,
                total_deliveries: 0u64,
            };
            DeveloperProfiles::<T>::insert(&developer, profile);
            Self::deposit_event(Event::DeveloperRegistered { developer });
            Ok(())
        }

        #[pallet::call_index(1)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn stake_riz(origin: OriginFor<T>, amount: BalanceOf<T>) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            let amount_u128 = amount.saturated_into::<u128>();
            ensure!(amount_u128 > 0, Error::<T>::ZeroAmount);
            let mut profile =
                DeveloperProfiles::<T>::get(&developer).ok_or(Error::<T>::DeveloperNotFound)?;
            ensure!(profile.status != DeveloperStatus::Suspended, Error::<T>::DeveloperSuspended);
            T::Currency::reserve(&developer, amount).map_err(|_| Error::<T>::InsufficientBalance)?;
            profile.staked_riz = profile.staked_riz.saturating_add(amount_u128);
            let threshold = T::VerificationStakeThreshold::get();
            if profile.status == DeveloperStatus::Unverified && profile.staked_riz >= threshold {
                profile.status = DeveloperStatus::Verified;
                Self::deposit_event(Event::DeveloperVerified { developer: developer.clone() });
            }
            DeveloperProfiles::<T>::insert(&developer, &profile);
            DeveloperStakes::<T>::mutate(&developer, |s| *s = s.saturating_add(amount_u128));
            TotalStaked::<T>::mutate(|t| *t = t.saturating_add(amount_u128));
            Ok(())
        }

        #[pallet::call_index(2)]
        #[pallet::weight(Weight::from_parts(100_000_000, 0))]
        pub fn register_manifest(
            origin: OriginFor<T>,
            manifest_hash: [u8; 32],
            category: AppCategory,
            metadata_uri: BoundedVec<u8, ConstU32<256>>,
        ) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            Self::ensure_verified(&developer)?;
            ensure!(
                !AppManifests::<T>::contains_key(&manifest_hash),
                Error::<T>::ManifestAlreadyRegistered
            );
            DeveloperManifests::<T>::try_mutate(&developer, |list| {
                list.try_push(manifest_hash).map_err(|_| Error::<T>::ManifestLimitReached)
            })?;
            let manifest = AppManifest {
                manifest_hash,
                developer: developer.clone(),
                category,
                registered_at: <frame_system::Pallet<T>>::block_number(),
                metadata_uri,
            };
            AppManifests::<T>::insert(manifest_hash, manifest);
            Self::deposit_event(Event::ManifestRegistered { developer, manifest_hash });
            Ok(())
        }

        #[pallet::call_index(3)]
        #[pallet::weight(Weight::from_parts(250_000_000, 0))]
        pub fn create_campaign(
            origin: OriginFor<T>,
            campaign_id: [u8; 32],
            manifest_hash: [u8; 32],
            targeting: TargetingCriteria,
            duration_days: u32,
            max_deliveries: u64,
        ) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            let mut profile = Self::ensure_verified(&developer)?;
            ensure!(!Campaigns::<T>::contains_key(&campaign_id), Error::<T>::CampaignAlreadyExists);
            ensure!(
                !CampaignsToClean::<T>::contains_key(&campaign_id),
                Error::<T>::CampaignAlreadyExists
            );
            let manifest =
                AppManifests::<T>::get(&manifest_hash).ok_or(Error::<T>::ManifestNotFound)?;
            ensure!(manifest.developer == developer, Error::<T>::Unauthorized);
            ensure!(
                duration_days >= pallet_awarizon_types::MIN_CAMPAIGN_DURATION_DAYS
                    && duration_days <= pallet_awarizon_types::MAX_CAMPAIGN_DURATION_DAYS,
                Error::<T>::InvalidDuration
            );
            ensure!(max_deliveries > 0, Error::<T>::InvalidDeliveryCap);
            ensure!(
                targeting.dimension_count() <= pallet_awarizon_types::MAX_TARGETING_DIMENSIONS,
                Error::<T>::TargetingDimensionLimitExceeded
            );
            DeveloperCampaigns::<T>::try_mutate(&developer, |list| {
                list.try_push(campaign_id).map_err(|_| Error::<T>::CampaignLimitReached)
            })?;

            let created_at = <frame_system::Pallet<T>>::block_number();
            let duration_blocks =
                (duration_days as u64).saturating_mul(EPOCH_LENGTH_BLOCKS as u64);
            let expires_at =
                created_at.saturating_add(duration_blocks.saturated_into::<BlockNumberFor<T>>());
            Self::schedule_expiry(campaign_id, expires_at)?;

            let storage_fee = pallet_awarizon_types::BASE_STORAGE_RATE_PLANCK_PER_BYTE_PER_EPOCH
                .saturating_mul(pallet_awarizon_types::MANIFEST_STORAGE_BYTES as u128)
                .saturating_mul(duration_days as u128);
            T::Currency::transfer(
                &developer,
                &T::InboxStateReserveAccount::get(),
                storage_fee.saturated_into::<BalanceOf<T>>(),
                ExistenceRequirement::KeepAlive,
            )
            .map_err(|_| Error::<T>::InsufficientBalance)?;

            let campaign = Campaign {
                campaign_id,
                developer: developer.clone(),
                manifest_hash,
                targeting,
                status: CampaignStatus::Active,
                created_at,
                expires_at,
                max_deliveries,
                current_deliveries: 0u64,
                storage_fee_paid: storage_fee,
            };
            Campaigns::<T>::insert(campaign_id, campaign);
            ActiveCampaignCount::<T>::mutate(|c| *c = c.saturating_add(1));
            DeveloperActiveCampaigns::<T>::mutate(&developer, |c| *c = c.saturating_add(1));
            profile.total_campaigns = profile.total_campaigns.saturating_add(1);
            DeveloperProfiles::<T>::insert(&developer, profile);

            // 20% of the storage fee is burned; the rest stays in the engagement pool.
            let burn_amount = storage_fee / 5;
            let remaining = storage_fee.saturating_sub(burn_amount);
            let (burned, _) = T::Currency::slash(
                &T::InboxStateReserveAccount::get(),
                burn_amount.saturated_into::<BalanceOf<T>>(),
            );
            drop(burned);
            InboxStateReserveBalance::<T>::mutate(|b| *b = b.saturating_add(remaining));
            Self::deposit_event(Event::CampaignCreated { developer: developer.clone(), campaign_id });
            Self::deposit_event(Event::StorageFeeCollected { developer, amount: storage_fee });
            Self::deposit_event(Event::StorageFeeBurned { amount: burn_amount });
            Ok(())
        }

        /// Deliver one campaign to one wallet. Only the campaign's developer may
        /// call this; the wallet must have opted into targeting and match the
        /// campaign's criteria; the per-wallet delivery fee is charged (burned).
        /// The record ID is derived on chain from (campaign, wallet).
        #[pallet::call_index(4)]
        #[pallet::weight(Weight::from_parts(150_000_000, 0))]
        pub fn deliver_to_inbox(
            origin: OriginFor<T>,
            wallet: T::AccountId,
            campaign_id: [u8; 32],
        ) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            Self::ensure_verified(&developer)?;
            let mut campaign =
                Campaigns::<T>::get(&campaign_id).ok_or(Error::<T>::CampaignNotFound)?;
            ensure!(campaign.developer == developer, Error::<T>::Unauthorized);
            ensure!(campaign.status == CampaignStatus::Active, Error::<T>::CampaignNotActive);
            let now = <frame_system::Pallet<T>>::block_number();
            ensure!(now <= campaign.expires_at, Error::<T>::CampaignExpired);
            ensure!(
                campaign.current_deliveries < campaign.max_deliveries,
                Error::<T>::CampaignDeliveryLimitReached
            );
            ensure!(wallet != developer, Error::<T>::SelfEngagement);
            let indexed_at = WalletIndexed::<T>::get(&wallet).ok_or(Error::<T>::WalletNotTargeted)?;
            ensure!(
                Self::wallet_matches_targeting(&wallet, indexed_at, &campaign.targeting, now),
                Error::<T>::WalletNotTargeted
            );
            let manifest = AppManifests::<T>::get(&campaign.manifest_hash)
                .ok_or(Error::<T>::ManifestNotFound)?;

            let fee = DeliveryFeePerWallet::<T>::get();
            if fee > 0 {
                let imbalance = T::Currency::withdraw(
                    &developer,
                    fee.saturated_into::<BalanceOf<T>>(),
                    WithdrawReasons::FEE,
                    ExistenceRequirement::KeepAlive,
                )
                .map_err(|_| Error::<T>::InsufficientBalance)?;
                drop(imbalance); // burned
            }
            Self::deliver_record(&wallet, &mut campaign, manifest.category, now)?;
            Campaigns::<T>::insert(campaign_id, &campaign);
            Self::note_deliveries(&developer, 1, now);
            Ok(())
        }

        #[pallet::call_index(5)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn terminate_campaign(origin: OriginFor<T>, campaign_id: [u8; 32]) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            let campaign = Campaigns::<T>::get(&campaign_id).ok_or(Error::<T>::CampaignNotFound)?;
            ensure!(campaign.developer == developer, Error::<T>::Unauthorized);
            ensure!(campaign.status == CampaignStatus::Active, Error::<T>::CampaignNotActive);
            Self::end_campaign(campaign_id, campaign, CampaignStatus::Terminated);
            Ok(())
        }

        /// Remove a delivered record from your inbox.
        #[pallet::call_index(6)]
        #[pallet::weight(Weight::from_parts(20_000_000, 0))]
        pub fn dismiss_inbox_record(origin: OriginFor<T>, record_id: [u8; 32]) -> DispatchResult {
            let wallet = ensure_signed(origin)?;
            let record = InboxRecords::<T>::get(&wallet, &record_id)
                .ok_or(Error::<T>::InboxRecordNotFound)?;
            ensure!(record.status == InboxRecordStatus::Delivered, Error::<T>::InvalidRecordStatus);
            Self::remove_record(&wallet, &record_id);
            Self::deposit_event(Event::InboxRecordDismissed { wallet, record_id });
            Ok(())
        }

        /// Attest that `wallet` engaged with a delivered record. Only the
        /// campaign's developer or its attester can call this, and it allocates
        /// the record's reward from the campaign's reward budget, so rewards
        /// are always paid by the developer who vouched for the engagement.
        #[pallet::call_index(7)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn attest_engagement(
            origin: OriginFor<T>,
            wallet: T::AccountId,
            record_id: [u8; 32],
            session_duration_seconds: u32,
            interaction_count: u32,
        ) -> DispatchResult {
            let attester = ensure_signed(origin)?;
            let mut record = InboxRecords::<T>::get(&wallet, &record_id)
                .ok_or(Error::<T>::InboxRecordNotFound)?;
            ensure!(
                attester == record.developer
                    || Attesters::<T>::get(&record.developer).as_ref() == Some(&attester),
                Error::<T>::NotAttester
            );
            ensure!(record.developer != wallet && attester != wallet, Error::<T>::SelfEngagement);
            ensure!(record.status == InboxRecordStatus::Delivered, Error::<T>::EngagementInvalid);
            ensure!(
                session_duration_seconds >= pallet_awarizon_types::MIN_SESSION_SECONDS
                    && interaction_count >= pallet_awarizon_types::MIN_INTERACTIONS,
                Error::<T>::EngagementInvalid
            );
            let current_block = <frame_system::Pallet<T>>::block_number();
            let blocks_per_day = EPOCH_LENGTH_BLOCKS as u64;
            let reset_needed = match LastEngagementResetBlock::<T>::get(&wallet) {
                None => true,
                Some(last_reset) => {
                    current_block.saturating_sub(last_reset).saturated_into::<u64>()
                        >= blocks_per_day
                },
            };
            if reset_needed {
                DailyEngagementCount::<T>::insert(&wallet, 0u32);
                LastEngagementResetBlock::<T>::insert(&wallet, current_block);
            }
            let daily_count = DailyEngagementCount::<T>::get(&wallet);
            ensure!(
                daily_count < pallet_awarizon_types::MAX_ENGAGEMENT_EVENTS_PER_DAY,
                Error::<T>::EngagementDailyLimitReached
            );
            let reward = Self::reward_for(&record.category);
            // Pool assistance is spent first, then the developer's own budget.
            let from_pool = CampaignRewards::<T>::try_mutate(record.campaign_id, |b| -> Result<bool, DispatchError> {
                if b.sponsored_remaining >= reward {
                    b.sponsored_remaining -= reward;
                    b.sponsored_owed = b.sponsored_owed.saturating_add(reward);
                    Ok(true)
                } else {
                    ensure!(b.remaining >= reward, Error::<T>::RewardBudgetExhausted);
                    b.remaining -= reward;
                    b.owed = b.owed.saturating_add(reward);
                    Ok(false)
                }
            })?;
            if from_pool {
                PoolFundedRecords::<T>::insert(record_id, ());
            }
            record.status = InboxRecordStatus::Engaged;
            record.engaged_at = Some(current_block);
            InboxRecords::<T>::insert(&wallet, record_id, &record);
            EngagementTimestamps::<T>::insert(&wallet, record_id, current_block);
            DailyEngagementCount::<T>::mutate(&wallet, |c| *c = c.saturating_add(1));
            Self::deposit_event(Event::EngagementSubmitted { wallet, record_id });
            Ok(())
        }

        /// Claim the reward for an engaged record. The record is removed from
        /// the inbox afterwards (the indexer keeps the history).
        #[pallet::call_index(8)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn claim_reward(origin: OriginFor<T>, record_id: [u8; 32]) -> DispatchResult {
            let wallet = ensure_signed(origin)?;
            let record = InboxRecords::<T>::get(&wallet, &record_id)
                .ok_or(Error::<T>::InboxRecordNotFound)?;
            ensure!(record.developer != wallet, Error::<T>::SelfEngagement);
            ensure!(record.status == InboxRecordStatus::Engaged, Error::<T>::EngagementInvalid);
            ensure!(!record.reward_claimed, Error::<T>::RewardAlreadyClaimed);
            let reward = Self::reward_for(&record.category);
            if PoolFundedRecords::<T>::take(record_id).is_some() {
                // Paid by the engagement pool under a governance grant.
                T::Currency::transfer(
                    &T::InboxStateReserveAccount::get(),
                    &wallet,
                    reward.saturated_into::<BalanceOf<T>>(),
                    ExistenceRequirement::KeepAlive,
                )
                .map_err(|_| Error::<T>::InsufficientBalance)?;
                CommittedSponsorship::<T>::mutate(|c| *c = c.saturating_sub(reward));
                InboxStateReserveBalance::<T>::mutate(|b| *b = b.saturating_sub(reward));
                Self::settle_owed(record.campaign_id, reward, true);
            } else {
                // Paid out of the developer's reserved reward budget.
                T::Currency::repatriate_reserved(
                    &record.developer,
                    &wallet,
                    reward.saturated_into::<BalanceOf<T>>(),
                    frame_support::traits::BalanceStatus::Free,
                )?;
                Self::settle_owed(record.campaign_id, reward, false);
            }
            Self::remove_record(&wallet, &record_id);
            Self::deposit_event(Event::RewardClaimed { wallet, record_id, amount: reward });
            Ok(())
        }

        /// Opt into targeting with your interest categories and region. Wallet
        /// age, activity and balance are read from chain state, not supplied.
        #[pallet::call_index(9)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn update_wallet_index(
            origin: OriginFor<T>,
            category_history: BoundedVec<u8, ConstU32<8>>,
            region_code: u8,
        ) -> DispatchResult {
            let caller = ensure_signed(origin)?;
            ensure!(
                category_history.iter().all(|id| AppCategory::from_id(*id).is_some()),
                Error::<T>::InvalidCategory
            );
            WalletCategoryHistory::<T>::insert(&caller, &category_history);
            WalletRegionCode::<T>::insert(&caller, region_code);
            if !WalletIndexed::<T>::contains_key(&caller) {
                WalletIndexed::<T>::insert(&caller, <frame_system::Pallet<T>>::block_number());
                TotalWallets::<T>::mutate(|w| *w = w.saturating_add(1));
            }
            Self::deposit_event(Event::WalletIndexUpdated { wallet: caller });
            Ok(())
        }

        /// Permissionless fallback; the epoch normally advances in `on_initialize`.
        #[pallet::call_index(10)]
        #[pallet::weight(Weight::from_parts(250_000_000, 0))]
        pub fn advance_epoch(origin: OriginFor<T>) -> DispatchResult {
            ensure_signed(origin)?;
            let now = <frame_system::Pallet<T>>::block_number();
            ensure!(Self::epoch_due(now), Error::<T>::EpochNotReady);
            Self::do_advance_epoch(now)
        }

        /// Permissionless fallback; campaigns normally expire in `on_initialize`.
        #[pallet::call_index(11)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn expire_campaign(origin: OriginFor<T>, campaign_id: [u8; 32]) -> DispatchResult {
            ensure_signed(origin)?;
            let campaign = Campaigns::<T>::get(&campaign_id).ok_or(Error::<T>::CampaignNotFound)?;
            ensure!(campaign.status == CampaignStatus::Active, Error::<T>::CampaignNotActive);
            let now = <frame_system::Pallet<T>>::block_number();
            ensure!(now >= campaign.expires_at, Error::<T>::NotExpiredYet);
            Self::end_campaign(campaign_id, campaign, CampaignStatus::Expired);
            Ok(())
        }

        #[pallet::call_index(12)]
        #[pallet::weight(Weight::from_parts(10_000_000, 0))]
        pub fn reset_daily_engagement(origin: OriginFor<T>) -> DispatchResult {
            let wallet = ensure_signed(origin)?;
            let current_block = <frame_system::Pallet<T>>::block_number();
            if let Some(last_reset) = LastEngagementResetBlock::<T>::get(&wallet) {
                let elapsed = current_block.saturating_sub(last_reset).saturated_into::<u64>();
                ensure!(elapsed >= EPOCH_LENGTH_BLOCKS as u64, Error::<T>::ResetNotReady);
            }
            DailyEngagementCount::<T>::insert(&wallet, 0u32);
            LastEngagementResetBlock::<T>::insert(&wallet, current_block);
            Self::deposit_event(Event::DailyEngagementReset { wallet });
            Ok(())
        }

        // Call indices 13, 14, 15 and 17 (the old unsigned OCW calls) are retired.

        /// Queue a campaign for protocol delivery to every matching opted-in
        /// wallet. The fee for the remaining delivery cap is reserved now,
        /// charged per wallet delivered, and the unused part refunded when
        /// delivery finishes or the campaign ends.
        #[pallet::call_index(16)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn trigger_campaign_delivery(
            origin: OriginFor<T>,
            campaign_id: [u8; 32],
        ) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            Self::ensure_verified(&developer)?;
            let campaign = Campaigns::<T>::get(&campaign_id).ok_or(Error::<T>::CampaignNotFound)?;
            ensure!(campaign.developer == developer, Error::<T>::Unauthorized);
            ensure!(campaign.status == CampaignStatus::Active, Error::<T>::CampaignNotActive);
            let now = <frame_system::Pallet<T>>::block_number();
            ensure!(now <= campaign.expires_at, Error::<T>::CampaignExpired);
            ensure!(
                !DeliveryJobs::<T>::contains_key(&campaign_id),
                Error::<T>::DeliveryAlreadyTriggered
            );
            let remaining_cap = campaign.max_deliveries.saturating_sub(campaign.current_deliveries);
            ensure!(remaining_cap > 0, Error::<T>::CampaignDeliveryLimitReached);
            ensure!(TotalWallets::<T>::get() > 0, Error::<T>::NoMatchingWallets);

            let fee_per_wallet = DeliveryFeePerWallet::<T>::get();
            let cap = remaining_cap.min(TotalWallets::<T>::get()) as u128;
            let escrow = fee_per_wallet.saturating_mul(cap);
            if escrow > 0 {
                T::Currency::reserve(&developer, escrow.saturated_into::<BalanceOf<T>>())
                    .map_err(|_| Error::<T>::InsufficientBalance)?;
            }
            DeliveryJobs::<T>::insert(
                &campaign_id,
                DeliveryJob { cursor: None, fee_per_wallet, escrow },
            );
            Self::deposit_event(Event::DeliveryScheduled { developer, campaign_id, escrowed: escrow });
            Ok(())
        }

        /// Start withdrawing developer stake. The amount stays reserved (and
        /// slashable) for the unbonding period. Dropping below the verification
        /// threshold requires all of the developer's campaigns to have ended.
        #[pallet::call_index(19)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn unstake_riz(origin: OriginFor<T>, amount: BalanceOf<T>) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            let amount = amount.saturated_into::<u128>();
            ensure!(amount > 0, Error::<T>::ZeroAmount);
            let mut profile =
                DeveloperProfiles::<T>::get(&developer).ok_or(Error::<T>::DeveloperNotFound)?;
            ensure!(profile.status != DeveloperStatus::Suspended, Error::<T>::DeveloperSuspended);
            ensure!(amount <= profile.staked_riz, Error::<T>::InsufficientStake);
            let remaining = profile.staked_riz - amount;
            let threshold = T::VerificationStakeThreshold::get();
            if remaining < threshold {
                ensure!(
                    DeveloperActiveCampaigns::<T>::get(&developer) == 0,
                    Error::<T>::ActiveCampaignsExist
                );
                if profile.status == DeveloperStatus::Verified {
                    profile.status = DeveloperStatus::Unverified;
                    Self::deposit_event(Event::DeveloperUnverified { developer: developer.clone() });
                }
            }
            profile.staked_riz = remaining;
            DeveloperProfiles::<T>::insert(&developer, &profile);
            DeveloperStakes::<T>::insert(&developer, remaining);
            TotalStaked::<T>::mutate(|t| *t = t.saturating_sub(amount));

            let unlock_at = <frame_system::Pallet<T>>::block_number()
                .saturating_add(DEVELOPER_UNBONDING_BLOCKS.into());
            DeveloperUnbonding::<T>::mutate(&developer, |u| {
                let prior = u.as_ref().map(|u| u.amount).unwrap_or(0);
                *u = Some(Unbonding { amount: prior.saturating_add(amount), unlock_at });
            });
            Self::deposit_event(Event::DeveloperUnstaked { developer, amount, unlock_at });
            Ok(())
        }

        /// Release stake whose unbonding period has finished.
        #[pallet::call_index(20)]
        #[pallet::weight(Weight::from_parts(40_000_000, 0))]
        pub fn withdraw_unbonded(origin: OriginFor<T>) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            let unbonding =
                DeveloperUnbonding::<T>::get(&developer).ok_or(Error::<T>::NothingToWithdraw)?;
            ensure!(
                <frame_system::Pallet<T>>::block_number() >= unbonding.unlock_at,
                Error::<T>::UnbondingNotFinished
            );
            T::Currency::unreserve(&developer, unbonding.amount.saturated_into::<BalanceOf<T>>());
            DeveloperUnbonding::<T>::remove(&developer);
            Self::deposit_event(Event::UnbondedWithdrawn { developer, amount: unbonding.amount });
            Ok(())
        }

        /// Remove a manifest that no active campaign uses, freeing a slot.
        #[pallet::call_index(21)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0).saturating_add(T::DbWeight::get().reads(500)))]
        pub fn deregister_manifest(origin: OriginFor<T>, manifest_hash: [u8; 32]) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            let manifest =
                AppManifests::<T>::get(&manifest_hash).ok_or(Error::<T>::ManifestNotFound)?;
            ensure!(manifest.developer == developer, Error::<T>::Unauthorized);
            let in_use = DeveloperCampaigns::<T>::get(&developer).iter().any(|id| {
                Campaigns::<T>::get(id).map_or(false, |c| {
                    c.manifest_hash == manifest_hash && c.status == CampaignStatus::Active
                })
            });
            ensure!(!in_use, Error::<T>::ManifestInUse);
            AppManifests::<T>::remove(&manifest_hash);
            DeveloperManifests::<T>::mutate(&developer, |list| list.retain(|h| h != &manifest_hash));
            Self::deposit_event(Event::ManifestDeregistered { developer, manifest_hash });
            Ok(())
        }

        /// Opt out of targeting: removes your categories, region and opt-in record.
        #[pallet::call_index(22)]
        #[pallet::weight(Weight::from_parts(30_000_000, 0))]
        pub fn clear_wallet_index(origin: OriginFor<T>) -> DispatchResult {
            let wallet = ensure_signed(origin)?;
            if WalletIndexed::<T>::take(&wallet).is_some() {
                TotalWallets::<T>::mutate(|w| *w = w.saturating_sub(1));
            }
            WalletCategoryHistory::<T>::remove(&wallet);
            WalletRegionCode::<T>::remove(&wallet);
            Self::deposit_event(Event::WalletIndexCleared { wallet });
            Ok(())
        }

        /// Suspend a developer for a violation: ends their active campaigns and
        /// burns up to `slash` from their stake (then from unbonding stake).
        #[pallet::call_index(23)]
        #[pallet::weight(Weight::from_parts(100_000_000, 0).saturating_add(T::DbWeight::get().reads_writes(500, 500)))]
        pub fn suspend_developer(
            origin: OriginFor<T>,
            developer: T::AccountId,
            slash: BalanceOf<T>,
        ) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            let mut profile =
                DeveloperProfiles::<T>::get(&developer).ok_or(Error::<T>::DeveloperNotFound)?;
            let mut to_slash = slash.saturated_into::<u128>();

            let from_stake = to_slash.min(profile.staked_riz);
            let mut slashed = 0u128;
            if from_stake > 0 {
                let (imb, _) =
                    T::Currency::slash_reserved(&developer, from_stake.saturated_into());
                drop(imb);
                profile.staked_riz -= from_stake;
                DeveloperStakes::<T>::insert(&developer, profile.staked_riz);
                TotalStaked::<T>::mutate(|t| *t = t.saturating_sub(from_stake));
                to_slash -= from_stake;
                slashed += from_stake;
            }
            if to_slash > 0 {
                DeveloperUnbonding::<T>::mutate_exists(&developer, |maybe| {
                    if let Some(u) = maybe {
                        let take = to_slash.min(u.amount);
                        let (imb, _) =
                            T::Currency::slash_reserved(&developer, take.saturated_into());
                        drop(imb);
                        u.amount -= take;
                        slashed += take;
                        if u.amount == 0 {
                            *maybe = None;
                        }
                    }
                });
            }

            profile.status = DeveloperStatus::Suspended;
            profile.violation_count = profile.violation_count.saturating_add(1);
            DeveloperProfiles::<T>::insert(&developer, &profile);

            for campaign_id in DeveloperCampaigns::<T>::get(&developer).into_iter() {
                if let Some(c) = Campaigns::<T>::get(campaign_id) {
                    if c.status == CampaignStatus::Active {
                        Self::end_campaign(campaign_id, c, CampaignStatus::Terminated);
                    }
                }
            }
            Self::deposit_event(Event::DeveloperSuspended { developer, slashed });
            Ok(())
        }

        /// Lift a suspension. The developer is Verified again only if their
        /// remaining stake still meets the threshold.
        #[pallet::call_index(24)]
        #[pallet::weight(Weight::from_parts(30_000_000, 0))]
        pub fn reinstate_developer(origin: OriginFor<T>, developer: T::AccountId) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            let mut profile =
                DeveloperProfiles::<T>::get(&developer).ok_or(Error::<T>::DeveloperNotFound)?;
            ensure!(profile.status == DeveloperStatus::Suspended, Error::<T>::Unauthorized);
            profile.status = if profile.staked_riz >= T::VerificationStakeThreshold::get() {
                DeveloperStatus::Verified
            } else {
                DeveloperStatus::Unverified
            };
            DeveloperProfiles::<T>::insert(&developer, profile);
            Self::deposit_event(Event::DeveloperReinstated { developer });
            Ok(())
        }

        #[pallet::call_index(25)]
        #[pallet::weight(Weight::from_parts(10_000_000, 0))]
        pub fn set_delivery_fee(origin: OriginFor<T>, fee_per_wallet: u128) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            DeliveryFeePerWallet::<T>::put(fee_per_wallet);
            Self::deposit_event(Event::DeliveryFeeUpdated { fee_per_wallet });
            Ok(())
        }

        /// Authorize (or, with `None`, revoke) an account to attest engagements
        /// for all of the caller's campaigns.
        #[pallet::call_index(26)]
        #[pallet::weight(Weight::from_parts(20_000_000, 0))]
        pub fn set_attester(origin: OriginFor<T>, attester: Option<T::AccountId>) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            ensure!(DeveloperProfiles::<T>::contains_key(&developer), Error::<T>::DeveloperNotFound);
            match &attester {
                Some(a) => Attesters::<T>::insert(&developer, a),
                None => Attesters::<T>::remove(&developer),
            }
            Self::deposit_event(Event::AttesterSet { developer, attester });
            Ok(())
        }

        /// Reserve `amount` from the caller's balance as the campaign's
        /// engagement reward budget. Unallocated budget is refunded when the
        /// campaign ends.
        #[pallet::call_index(27)]
        #[pallet::weight(Weight::from_parts(30_000_000, 0))]
        pub fn fund_campaign_rewards(
            origin: OriginFor<T>,
            campaign_id: [u8; 32],
            amount: u128,
        ) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            ensure!(amount > 0, Error::<T>::ZeroAmount);
            let campaign = Campaigns::<T>::get(&campaign_id).ok_or(Error::<T>::CampaignNotFound)?;
            ensure!(campaign.developer == developer, Error::<T>::Unauthorized);
            ensure!(campaign.status == CampaignStatus::Active, Error::<T>::CampaignNotActive);
            T::Currency::reserve(&developer, amount.saturated_into::<BalanceOf<T>>())
                .map_err(|_| Error::<T>::InsufficientBalance)?;
            let remaining = CampaignRewards::<T>::mutate(campaign_id, |b| {
                b.remaining = b.remaining.saturating_add(amount);
                b.remaining
            });
            Self::deposit_event(Event::RewardsFunded { campaign_id, amount, remaining });
            Ok(())
        }

        /// Ask governance for engagement-pool assistance with this campaign's
        /// rewards. Replaces any earlier request for the campaign.
        #[pallet::call_index(28)]
        #[pallet::weight(Weight::from_parts(20_000_000, 0))]
        pub fn request_sponsorship(
            origin: OriginFor<T>,
            campaign_id: [u8; 32],
            amount: u128,
        ) -> DispatchResult {
            let developer = ensure_signed(origin)?;
            ensure!(amount > 0, Error::<T>::ZeroAmount);
            ensure!(
                amount <= pallet_awarizon_types::MAX_SPONSORSHIP_PER_GRANT,
                Error::<T>::SponsorshipTooLarge
            );
            let campaign = Campaigns::<T>::get(&campaign_id).ok_or(Error::<T>::CampaignNotFound)?;
            ensure!(campaign.developer == developer, Error::<T>::Unauthorized);
            ensure!(campaign.status == CampaignStatus::Active, Error::<T>::CampaignNotActive);
            SponsorshipRequests::<T>::insert(campaign_id, amount);
            Self::deposit_event(Event::SponsorshipRequested { campaign_id, developer, amount });
            Ok(())
        }

        /// Governance: grant `amount` of engagement-pool assistance to a
        /// campaign. Attested rewards are paid from it before the developer's
        /// own budget; whatever is unallocated returns to the pool when the
        /// campaign ends.
        #[pallet::call_index(29)]
        #[pallet::weight(Weight::from_parts(30_000_000, 0))]
        pub fn sponsor_campaign(
            origin: OriginFor<T>,
            campaign_id: [u8; 32],
            amount: u128,
        ) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            ensure!(amount > 0, Error::<T>::ZeroAmount);
            ensure!(
                amount <= pallet_awarizon_types::MAX_SPONSORSHIP_PER_GRANT,
                Error::<T>::SponsorshipTooLarge
            );
            let campaign = Campaigns::<T>::get(&campaign_id).ok_or(Error::<T>::CampaignNotFound)?;
            ensure!(campaign.status == CampaignStatus::Active, Error::<T>::CampaignNotActive);
            let pool: u128 =
                T::Currency::free_balance(&T::InboxStateReserveAccount::get()).saturated_into();
            let committed = CommittedSponsorship::<T>::get();
            // Keep the existential deposit's worth in the pool (KeepAlive transfers).
            let available = pool.saturating_sub(committed).saturating_sub(
                T::Currency::minimum_balance().saturated_into::<u128>(),
            );
            ensure!(amount <= available, Error::<T>::SponsorshipTooLarge);
            CommittedSponsorship::<T>::put(committed.saturating_add(amount));
            CampaignRewards::<T>::mutate(campaign_id, |b| {
                b.sponsored_remaining = b.sponsored_remaining.saturating_add(amount)
            });
            SponsorshipRequests::<T>::remove(campaign_id);
            Self::deposit_event(Event::CampaignSponsored { campaign_id, amount });
            Ok(())
        }

        /// Governance: withdraw a campaign's unallocated assistance (e.g. on
        /// suspected abuse). Rewards already earned stay claimable.
        #[pallet::call_index(30)]
        #[pallet::weight(Weight::from_parts(30_000_000, 0))]
        pub fn revoke_sponsorship(origin: OriginFor<T>, campaign_id: [u8; 32]) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            let amount = CampaignRewards::<T>::mutate_exists(campaign_id, |maybe| {
                let Some(b) = maybe else { return 0 };
                let s = core::mem::take(&mut b.sponsored_remaining);
                if b.is_empty() {
                    *maybe = None;
                }
                s
            });
            if amount > 0 {
                CommittedSponsorship::<T>::mutate(|c| *c = c.saturating_sub(amount));
                Self::deposit_event(Event::SponsorshipReturned { campaign_id, amount });
            }
            Ok(())
        }
    }

    // ================================================================
    // INTERNAL HELPERS
    // ================================================================

    impl<T: Config> Pallet<T> {
        fn ensure_verified(
            developer: &T::AccountId,
        ) -> Result<DeveloperProfile<T::AccountId, BlockNumberFor<T>>, DispatchError> {
            let profile =
                DeveloperProfiles::<T>::get(developer).ok_or(Error::<T>::DeveloperNotFound)?;
            ensure!(profile.status != DeveloperStatus::Suspended, Error::<T>::DeveloperSuspended);
            ensure!(profile.status == DeveloperStatus::Verified, Error::<T>::DeveloperNotVerified);
            Ok(profile)
        }

        /// The inbox record ID for a campaign delivered to a wallet.
        pub fn record_id_for(campaign_id: &[u8; 32], wallet: &T::AccountId) -> [u8; 32] {
            let mut data = b"awz/inbx".to_vec();
            data.extend_from_slice(campaign_id);
            data.extend_from_slice(&wallet.encode());
            sp_core::hashing::blake2_256(&data)
        }

        /// Write one inbox record. Callers check developer, status, expiry and
        /// targeting; this checks the delivery cap, duplicates and inbox space.
        fn deliver_record(
            wallet: &T::AccountId,
            campaign: &mut Campaign<T::AccountId, BlockNumberFor<T>>,
            category: AppCategory,
            now: BlockNumberFor<T>,
        ) -> DispatchResult {
            let campaign_id = campaign.campaign_id;
            ensure!(
                campaign.current_deliveries < campaign.max_deliveries,
                Error::<T>::CampaignDeliveryLimitReached
            );
            ensure!(
                !DeliveredTo::<T>::contains_key(&campaign_id, wallet),
                Error::<T>::AlreadyDeliveredToWallet
            );
            ensure!(
                WalletInboxCount::<T>::get(wallet) < MAX_INBOX_RECORDS,
                Error::<T>::InboxFull
            );
            let record_id = Self::record_id_for(&campaign_id, wallet);
            ensure!(
                !InboxRecords::<T>::contains_key(wallet, &record_id),
                Error::<T>::InboxAlreadyDelivered
            );
            let record = InboxRecord {
                record_id,
                campaign_id,
                developer: campaign.developer.clone(),
                manifest_hash: campaign.manifest_hash,
                category,
                status: InboxRecordStatus::Delivered,
                delivered_at: now,
                engaged_at: None,
                reward_claimed: false,
            };
            InboxRecords::<T>::insert(wallet, record_id, record);
            WalletInboxCount::<T>::mutate(wallet, |c| *c = c.saturating_add(1));
            DeliveredTo::<T>::insert(&campaign_id, wallet, ());
            campaign.current_deliveries = campaign.current_deliveries.saturating_add(1);
            TotalDeliveries::<T>::mutate(|d| *d = d.saturating_add(1));
            Self::deposit_event(Event::AppDelivered {
                wallet: wallet.clone(),
                record_id,
                campaign_id,
            });
            Ok(())
        }

        fn note_deliveries(developer: &T::AccountId, count: u64, now: BlockNumberFor<T>) {
            DeveloperProfiles::<T>::mutate(developer, |maybe| {
                if let Some(p) = maybe {
                    p.total_deliveries = p.total_deliveries.saturating_add(count);
                    if p.first_distribution_block.is_none() {
                        p.first_distribution_block = Some(now);
                    }
                }
            });
        }

        /// Reward for one attested engagement in an app of this category.
        pub fn reward_for(category: &AppCategory) -> u128 {
            match category {
                AppCategory::DeFi | AppCategory::Gaming => pallet_awarizon_types::REWARD_DEFI_GAMING,
                AppCategory::Social | AppCategory::Productivity => {
                    pallet_awarizon_types::REWARD_SOCIAL_PRODUCTIVITY
                },
                _ => pallet_awarizon_types::REWARD_OTHER,
            }
        }

        /// Reduce a campaign's owed rewards; drop the entry once nothing is left.
        fn settle_owed(campaign_id: [u8; 32], amount: u128, from_pool: bool) {
            CampaignRewards::<T>::mutate_exists(campaign_id, |maybe| {
                if let Some(b) = maybe {
                    if from_pool {
                        b.sponsored_owed = b.sponsored_owed.saturating_sub(amount);
                    } else {
                        b.owed = b.owed.saturating_sub(amount);
                    }
                    if b.is_empty() {
                        *maybe = None;
                    }
                }
            });
        }

        /// An attested record expired unclaimed: return its reward to the
        /// campaign's budget, or to the developer if the campaign has ended.
        fn release_unclaimed(record: &InboxRecord<T::AccountId, BlockNumberFor<T>>) {
            let reward = Self::reward_for(&record.category);
            let from_pool = PoolFundedRecords::<T>::take(record.record_id).is_some();
            let active = Campaigns::<T>::get(record.campaign_id)
                .map_or(false, |c| c.status == CampaignStatus::Active);
            if active {
                CampaignRewards::<T>::mutate(record.campaign_id, |b| {
                    if from_pool {
                        let r = reward.min(b.sponsored_owed);
                        b.sponsored_owed -= r;
                        b.sponsored_remaining = b.sponsored_remaining.saturating_add(r);
                    } else {
                        let r = reward.min(b.owed);
                        b.owed -= r;
                        b.remaining = b.remaining.saturating_add(r);
                    }
                });
            } else {
                if from_pool {
                    // Never left the pool; just uncommit it.
                    CommittedSponsorship::<T>::mutate(|c| *c = c.saturating_sub(reward));
                } else {
                    T::Currency::unreserve(&record.developer, reward.saturated_into::<BalanceOf<T>>());
                }
                Self::settle_owed(record.campaign_id, reward, from_pool);
            }
        }

        fn remove_record(wallet: &T::AccountId, record_id: &[u8; 32]) {
            InboxRecords::<T>::remove(wallet, record_id);
            EngagementTimestamps::<T>::remove(wallet, record_id);
            WalletInboxCount::<T>::mutate_exists(wallet, |c| {
                let next = c.unwrap_or(0).saturating_sub(1);
                *c = if next == 0 { None } else { Some(next) };
            });
        }

        /// Whether an opted-in wallet matches a campaign's criteria. Age is
        /// days since opt-in, activity is the account nonce, balance is free
        /// balance. `custom_logic_hash` cannot be evaluated on chain and is
        /// ignored here.
        pub fn wallet_matches_targeting(
            wallet: &T::AccountId,
            indexed_at: BlockNumberFor<T>,
            targeting: &TargetingCriteria,
            now: BlockNumberFor<T>,
        ) -> bool {
            if targeting.wallet_age_min.is_some() || targeting.wallet_age_max.is_some() {
                let age_days = (now.saturating_sub(indexed_at).saturated_into::<u64>()
                    / EPOCH_LENGTH_BLOCKS as u64) as u32;
                if targeting.wallet_age_min.map_or(false, |m| age_days < m) {
                    return false;
                }
                if targeting.wallet_age_max.map_or(false, |m| age_days > m) {
                    return false;
                }
            }
            if targeting.activity_min.is_some() || targeting.activity_max.is_some() {
                let nonce: u64 =
                    frame_system::Pallet::<T>::account_nonce(wallet).saturated_into::<u64>();
                let activity = nonce.min(u32::MAX as u64) as u32;
                if targeting.activity_min.map_or(false, |m| activity < m) {
                    return false;
                }
                if targeting.activity_max.map_or(false, |m| activity > m) {
                    return false;
                }
            }
            if targeting.riz_balance_min.is_some() || targeting.riz_balance_max.is_some() {
                let balance: u128 = T::Currency::free_balance(wallet).saturated_into::<u128>();
                if targeting.riz_balance_min.map_or(false, |m| balance < m) {
                    return false;
                }
                if targeting.riz_balance_max.map_or(false, |m| balance > m) {
                    return false;
                }
            }
            if !targeting.category_history.is_empty() {
                let wallet_cats = WalletCategoryHistory::<T>::get(wallet);
                if !targeting.category_history.iter().any(|cat| wallet_cats.contains(&cat.to_id())) {
                    return false;
                }
            }
            if !targeting.region_codes.is_empty() {
                match WalletRegionCode::<T>::get(wallet) {
                    Some(region) if targeting.region_codes.contains(&region) => {},
                    _ => return false,
                }
            }
            true
        }

        fn schedule_expiry(campaign_id: [u8; 32], at: BlockNumberFor<T>) -> DispatchResult {
            let mut block = at;
            for _ in 0..100u32 {
                let pushed =
                    ExpiryQueue::<T>::mutate(block, |q| q.try_push(campaign_id).is_ok());
                if pushed {
                    return Ok(());
                }
                block = block.saturating_add(1u32.into());
            }
            Err(Error::<T>::ExpiryScheduleFull.into())
        }

        fn end_campaign_weight() -> Weight {
            T::DbWeight::get().reads_writes(5, 8)
        }

        /// Mark a campaign ended, refund any delivery escrow and queue cleanup.
        fn end_campaign(
            campaign_id: [u8; 32],
            mut campaign: Campaign<T::AccountId, BlockNumberFor<T>>,
            status: CampaignStatus,
        ) {
            campaign.status = status.clone();
            let developer = campaign.developer.clone();
            let total_delivered = campaign.current_deliveries;
            Campaigns::<T>::insert(campaign_id, &campaign);
            ActiveCampaignCount::<T>::mutate(|c| *c = c.saturating_sub(1));
            DeveloperActiveCampaigns::<T>::mutate_exists(&developer, |c| {
                let next = c.unwrap_or(0).saturating_sub(1);
                *c = if next == 0 { None } else { Some(next) };
            });
            if let Some(job) = DeliveryJobs::<T>::take(campaign_id) {
                Self::refund_escrow(&developer, campaign_id, job.escrow, total_delivered);
            }
            let (unallocated, unsponsored) = CampaignRewards::<T>::mutate_exists(campaign_id, |maybe| {
                let b = maybe.get_or_insert_with(Default::default);
                let r = core::mem::take(&mut b.remaining);
                let s = core::mem::take(&mut b.sponsored_remaining);
                if b.is_empty() {
                    *maybe = None;
                }
                (r, s)
            });
            if unallocated > 0 {
                T::Currency::unreserve(&developer, unallocated.saturated_into::<BalanceOf<T>>());
                Self::deposit_event(Event::RewardBudgetRefunded { campaign_id, amount: unallocated });
            }
            if unsponsored > 0 {
                CommittedSponsorship::<T>::mutate(|c| *c = c.saturating_sub(unsponsored));
                Self::deposit_event(Event::SponsorshipReturned { campaign_id, amount: unsponsored });
            }
            SponsorshipRequests::<T>::remove(campaign_id);
            CampaignsToClean::<T>::insert(campaign_id, None::<RawCursor>);
            match status {
                CampaignStatus::Expired => Self::deposit_event(Event::CampaignExpired { campaign_id }),
                _ => Self::deposit_event(Event::CampaignTerminated { campaign_id }),
            }
        }

        fn refund_escrow(
            developer: &T::AccountId,
            campaign_id: [u8; 32],
            escrow: u128,
            total_delivered: u64,
        ) {
            if escrow > 0 {
                T::Currency::unreserve(developer, escrow.saturated_into::<BalanceOf<T>>());
            }
            Self::deposit_event(Event::DeliveryCompleted {
                campaign_id,
                total_delivered,
                refunded: escrow,
            });
        }

        fn epoch_due(now: BlockNumberFor<T>) -> bool {
            let elapsed = now.saturating_sub(EpochStartBlock::<T>::get()).saturated_into::<u64>();
            elapsed >= EPOCH_LENGTH_BLOCKS as u64
        }

        /// Upper bound for one epoch advance: reward distribution over at most 21
        /// elected validators plus an election scanning at most 1,000 candidates.
        fn epoch_advance_weight() -> Weight {
            T::DbWeight::get()
                .reads_writes(1_200, 150)
                .saturating_add(Weight::from_parts(500_000_000, 0))
        }

        fn do_advance_epoch(now: BlockNumberFor<T>) -> DispatchResult {
            let new_epoch = CurrentEpoch::<T>::mutate(|e| {
                *e = e.saturating_add(1);
                *e
            });
            EpochStartBlock::<T>::put(now);
            T::RewardDistributor::distribute_epoch_rewards(new_epoch)?;
            Self::deposit_event(Event::EpochAdvanced { epoch: new_epoch, start_block: now });
            Ok(())
        }

        /// Spend leftover block weight on queued protocol deliveries.
        fn process_deliveries(now: BlockNumberFor<T>, meter: &mut WeightMeter) {
            let db = T::DbWeight::get();
            let job_overhead = db.reads_writes(5, 4);
            // Scan one opted-in wallet: key + nonce/balance + categories + region.
            let per_wallet_scan = db.reads(5);
            let per_delivery = db.reads_writes(3, 6);

            if meter.try_consume(db.reads(3)).is_err() {
                return;
            }
            let ids: Vec<[u8; 32]> = DeliveryJobs::<T>::iter_keys().take(3).collect();
            for campaign_id in ids {
                if meter.try_consume(job_overhead).is_err() {
                    return;
                }
                let Some(mut job) = DeliveryJobs::<T>::get(campaign_id) else { continue };
                let Some(mut campaign) = Campaigns::<T>::get(campaign_id) else {
                    DeliveryJobs::<T>::remove(campaign_id);
                    continue;
                };
                let developer = campaign.developer.clone();
                let manifest = match AppManifests::<T>::get(campaign.manifest_hash) {
                    Some(m) if campaign.status == CampaignStatus::Active
                        && now <= campaign.expires_at => m,
                    // Ended or expiring: on_initialize / end_campaign refunds the escrow.
                    _ => continue,
                };

                let mut iter = match &job.cursor {
                    Some(k) => WalletIndexed::<T>::iter_from(k.to_vec()),
                    None => WalletIndexed::<T>::iter(),
                };
                let mut delivered = 0u32;
                let mut fee_charged = 0u128;
                let mut finished = false;
                let mut last_key: Option<Vec<u8>> = None;
                loop {
                    if campaign.current_deliveries >= campaign.max_deliveries
                        || job.escrow < job.fee_per_wallet
                    {
                        finished = true;
                        break;
                    }
                    if meter.try_consume(per_wallet_scan.saturating_add(per_delivery)).is_err() {
                        break;
                    }
                    let Some((wallet, indexed_at)) = iter.next() else {
                        finished = true;
                        break;
                    };
                    last_key = Some(WalletIndexed::<T>::hashed_key_for(&wallet));
                    if wallet == developer
                        || !Self::wallet_matches_targeting(&wallet, indexed_at, &campaign.targeting, now)
                    {
                        continue;
                    }
                    if Self::deliver_record(&wallet, &mut campaign, manifest.category.clone(), now)
                        .is_ok()
                    {
                        if job.fee_per_wallet > 0 {
                            let (imb, _) = T::Currency::slash_reserved(
                                &developer,
                                job.fee_per_wallet.saturated_into::<BalanceOf<T>>(),
                            );
                            drop(imb); // burned, like any other delivery fee
                            job.escrow = job.escrow.saturating_sub(job.fee_per_wallet);
                            fee_charged = fee_charged.saturating_add(job.fee_per_wallet);
                        }
                        delivered = delivered.saturating_add(1);
                    }
                }
                drop(iter);

                Campaigns::<T>::insert(campaign_id, &campaign);
                if delivered > 0 {
                    Self::note_deliveries(&developer, delivered as u64, now);
                    Self::deposit_event(Event::DeliveryBatchProcessed {
                        campaign_id,
                        count: delivered,
                        fee_charged,
                    });
                }
                if finished {
                    DeliveryJobs::<T>::remove(campaign_id);
                    Self::refund_escrow(
                        &developer,
                        campaign_id,
                        job.escrow,
                        campaign.current_deliveries,
                    );
                } else {
                    if let Some(k) = last_key {
                        job.cursor = RawCursor::try_from(k).ok();
                    }
                    DeliveryJobs::<T>::insert(campaign_id, job);
                }
            }
        }

        /// Clear per-wallet delivery markers of ended campaigns, then drop the campaign.
        fn process_cleanup(meter: &mut WeightMeter) {
            const KEYS_PER_STEP: u32 = 200;
            let db = T::DbWeight::get();
            let step = db.reads_writes(3, 3).saturating_add(db.writes(KEYS_PER_STEP as u64));
            for _ in 0..8 {
                if meter.try_consume(step).is_err() {
                    return;
                }
                let Some((campaign_id, cursor)) = CampaignsToClean::<T>::iter().next() else {
                    return;
                };
                let res = DeliveredTo::<T>::clear_prefix(
                    campaign_id,
                    KEYS_PER_STEP,
                    cursor.as_ref().map(|c| c.as_slice()),
                );
                match res.maybe_cursor {
                    Some(next) => {
                        CampaignsToClean::<T>::insert(campaign_id, RawCursor::try_from(next).ok());
                    },
                    None => {
                        CampaignsToClean::<T>::remove(campaign_id);
                        if let Some(c) = Campaigns::<T>::take(campaign_id) {
                            DeveloperCampaigns::<T>::mutate(&c.developer, |list| {
                                list.retain(|id| id != &campaign_id)
                            });
                        }
                    },
                }
            }
        }

        /// Background sweep removing inbox records older than the TTL, whatever
        /// their status, so inboxes can't stay full forever.
        fn process_pruning(now: BlockNumberFor<T>, meter: &mut WeightMeter) {
            const MAX_SCAN: u32 = 500;
            let db = T::DbWeight::get();
            let per_scan = db.reads(1);
            let per_remove = db.reads_writes(1, 3);
            if meter.try_consume(db.reads_writes(1, 1)).is_err() {
                return;
            }
            let threshold: BlockNumberFor<T> = INBOX_PRUNING_THRESHOLD_BLOCKS.into();
            let mut iter = match PruneCursor::<T>::get() {
                Some(k) => InboxRecords::<T>::iter_from(k.into_inner()),
                None => InboxRecords::<T>::iter(),
            };
            let mut to_remove: Vec<(T::AccountId, [u8; 32])> = Vec::new();
            let mut to_release: Vec<InboxRecord<T::AccountId, BlockNumberFor<T>>> = Vec::new();
            let mut last: Option<(T::AccountId, [u8; 32])> = None;
            let mut wrapped = false;
            let mut scanned = 0u32;
            while scanned < MAX_SCAN {
                if meter.try_consume(per_scan.saturating_add(per_remove)).is_err() {
                    break;
                }
                match iter.next() {
                    Some((wallet, record_id, record)) => {
                        scanned += 1;
                        if now.saturating_sub(record.delivered_at) >= threshold {
                            if record.status == InboxRecordStatus::Engaged && !record.reward_claimed {
                                to_release.push(record);
                            }
                            to_remove.push((wallet.clone(), record_id));
                        }
                        last = Some((wallet, record_id));
                    },
                    None => {
                        wrapped = true;
                        break;
                    },
                }
            }
            drop(iter);
            let count = to_remove.len() as u32;
            for record in &to_release {
                Self::release_unclaimed(record);
            }
            for (wallet, record_id) in to_remove {
                Self::remove_record(&wallet, &record_id);
            }
            if wrapped {
                PruneCursor::<T>::kill();
            } else if let Some((wallet, record_id)) = last {
                if let Ok(k) = RawCursor::try_from(InboxRecords::<T>::hashed_key_for(&wallet, &record_id)) {
                    PruneCursor::<T>::put(k);
                }
            }
            if count > 0 {
                Self::deposit_event(Event::InboxRecordsPruned { count });
            }
        }
    }
}

#[cfg(test)]
mod mock;

#[cfg(test)]
mod tests;
