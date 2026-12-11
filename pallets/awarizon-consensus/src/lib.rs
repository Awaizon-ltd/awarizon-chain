#![cfg_attr(not(feature = "std"), no_std)]

//! # Awarizon Consensus (staking economy)
//!
//! Validator registration, delegation, elections, slashing and epoch rewards.
//!
//! - Performance scores, offline reports and elections are privileged
//!   (`ForceOrigin`); the election also runs automatically at every epoch.
//! - Epoch rewards go to the *elected* set (at most 21 validators). Delegator
//!   rewards use per-stake accounting, so distribution never iterates
//!   delegations.
//! - Leaving (undelegating, unregistering) goes through an unbonding period
//!   during which the stake stays reserved.

pub mod geography;
pub mod performance;

pub use pallet::*;

use codec::{Decode, DecodeWithMemTracking, Encode, MaxEncodedLen};
use pallet_awarizon_types::constants::*;
use performance::PerformanceCalculator;
use scale_info::TypeInfo;

/// Registration info for a validator candidate.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen)]
pub struct ValidatorInfo<AccountId>
where
    AccountId: Encode + Decode + TypeInfo + Clone + PartialEq + MaxEncodedLen,
{
    pub account: AccountId,
    pub self_stake: u128,
    pub delegated_stake: u128,
    pub region_code: u8,
    pub country_code: u8,
    pub uptime_bps: u32,
    pub finality_bps: u32,
    pub blocks_bps: u32,
    pub slash_count: u32,
    pub is_active: bool,
    pub epoch_registered: u64,

    /// Commission rate 0-20 percent. Validator keeps this % of the delegator reward pool.
    pub commission: u32,
    /// Accumulated reward claimable by this validator. Resets to 0 on claim.
    pub pending_validator_reward: u128,
    /// Global slash nonce at this validator's most recent slash (0 = never slashed).
    pub last_slash_nonce: u64,
}

impl<AccountId> ValidatorInfo<AccountId>
where
    AccountId: Encode + Decode + TypeInfo + Clone + PartialEq + MaxEncodedLen,
{
    pub fn performance_score(&self) -> u32 {
        let slash_history_bps = if self.slash_count == 0 {
            10_000u32
        } else {
            10_000u32.saturating_sub(self.slash_count.saturating_mul(1_000))
        };
        PerformanceCalculator::score(
            self.uptime_bps,
            self.finality_bps,
            self.blocks_bps,
            slash_history_bps,
        )
    }

    pub fn effective_rank(&self) -> u128 {
        PerformanceCalculator::effective_rank(
            self.self_stake.saturating_add(self.delegated_stake),
            self.performance_score(),
        )
    }
}

/// Reasons a validator can be slashed for cause (offline / equivocation), distinct from
/// the flat-rate root-only `slash_validator` extrinsic.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode, DecodeWithMemTracking, TypeInfo, MaxEncodedLen)]
pub enum SlashReason {
    Offline,
    DoubleSign,
}

/// Snapshot of one epoch's reward distribution, for historical queries.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen)]
pub struct EpochRewardRecord {
    pub epoch: u64,
    pub fees_collected: u128,
    pub yield_emission: u128,
    pub total_pool: u128,
    pub burned: u128,
    pub to_inbox: u128,
    pub to_staking: u128,
    pub validators_rewarded: u32,
    /// Validators whose delegators earned this epoch (delegators are paid
    /// lazily through per-stake accounting, so they are not counted one by one).
    pub delegators_rewarded: u32,
}

/// A single delegator → validator staking record.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen)]
pub struct Delegation<AccountId>
where
    AccountId: Encode + Decode + TypeInfo + Clone + PartialEq + MaxEncodedLen,
{
    pub delegator: AccountId,
    pub validator: AccountId,
    pub amount: u128,
    pub epoch_delegated: u64,
    /// Validator's reward-per-stake accumulator when this delegation was last settled.
    pub reward_debt: u128,
    /// Global slash nonce when the delegation was made: only slashes after this count
    /// toward compensation.
    pub slash_nonce: u64,
}

/// Stake waiting out the unbonding period.
#[derive(Clone, Debug, PartialEq, Eq, Encode, Decode, TypeInfo, MaxEncodedLen)]
pub struct UnbondingChunk<BlockNumber> {
    pub amount: u128,
    pub unlock_at: BlockNumber,
}

#[frame_support::pallet]
pub mod pallet {
    use super::geography::GeographyEnforcer;
    use super::*;
    use frame_support::{
        pallet_prelude::*,
        traits::{
            Contains, Currency, ExistenceRequirement, Imbalance, ReservableCurrency, WithdrawReasons,
        },
        PalletId,
    };
    use frame_system::pallet_prelude::*;
    use sp_runtime::{
        helpers_128bit::multiply_by_rational_with_rounding,
        traits::{AccountIdConversion, SaturatedConversion, Saturating},
        Rounding,
    };

    #[pallet::pallet]
    pub struct Pallet<T>(_);

    #[pallet::config]
    pub trait Config: frame_system::Config {
        type RuntimeEvent: From<Event<Self>>
            + IsType<<Self as frame_system::Config>::RuntimeEvent>;
        type Currency: ReservableCurrency<Self::AccountId>;
        type MinValidatorStake: Get<u128>;
        /// Smallest amount that can be delegated.
        type MinDelegation: Get<u128>;

        /// PalletId for the validator yield reserve account. Holds 250M RIZ, emits daily to stakers.
        #[pallet::constant]
        type ValidatorRewardsPalletId: Get<PalletId>;

        /// PalletId for epoch fee collection pool.
        #[pallet::constant]
        type FeePoolPalletId: Get<PalletId>;

        /// PalletId for slash insurance pool.
        #[pallet::constant]
        type InsurancePalletId: Get<PalletId>;

        /// Account that receives the "inbox" share of each epoch's reward distribution.
        type InboxReserveAccount: Get<Self::AccountId>;

        /// Origin for privileged calls: performance reports, offline/double-sign
        /// slashing, manual elections, yield reserve init.
        type ForceOrigin: EnsureOrigin<Self::RuntimeOrigin>;

        /// Validators that may be elected, on top of being active. The runtime uses
        /// this to require session keys, so nobody is elected who can't author.
        type CandidateFilter: Contains<Self::AccountId>;
    }

    #[pallet::genesis_config]
    #[derive(frame_support::DefaultNoBound)]
    pub struct GenesisConfig<T: Config> {
        /// (account, self_stake, region_code, country_code), registered and
        /// elected at genesis. Their stake is reserved from genesis balances.
        pub initial_validators: alloc::vec::Vec<(T::AccountId, u128, u8, u8)>,
    }

    #[pallet::genesis_build]
    impl<T: Config> BuildGenesisConfig for GenesisConfig<T> {
        fn build(&self) {
            for (who, stake, region, country) in &self.initial_validators {
                T::Currency::reserve(who, (*stake).saturated_into())
                    .expect("genesis validator must be endowed with its self-stake");
                Validators::<T>::insert(
                    who,
                    ValidatorInfo {
                        account: who.clone(),
                        self_stake: *stake,
                        delegated_stake: 0,
                        region_code: *region,
                        country_code: *country,
                        uptime_bps: 10_000,
                        finality_bps: 10_000,
                        blocks_bps: 10_000,
                        slash_count: 0,
                        is_active: true,
                        epoch_registered: 0,
                        commission: 10,
                        pending_validator_reward: 0,
                        last_slash_nonce: 0,
                    },
                );
                TotalValidatorSelfStake::<T>::mutate(|t| *t = t.saturating_add(*stake));
                RegisteredValidatorCount::<T>::mutate(|c| *c = c.saturating_add(1));
                RegionValidatorCount::<T>::mutate(region, |c| *c = c.saturating_add(1));
                CountryValidatorCount::<T>::mutate(country, |c| *c = c.saturating_add(1));
                TotalValidatorCount::<T>::mutate(|c| *c = c.saturating_add(1));
            }
            let initial: alloc::vec::Vec<T::AccountId> = self
                .initial_validators
                .iter()
                .take(TARGET_VALIDATORS as usize)
                .map(|v| v.0.clone())
                .collect();
            let set: BoundedVec<T::AccountId, ConstU32<21>> =
                BoundedVec::truncate_from(initial);
            EpochValidatorRankings::<T>::insert(0, set.clone());
            ActiveValidators::<T>::put(set);
        }
    }

    /// All registered validators.
    #[pallet::storage]
    pub type Validators<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, ValidatorInfo<T::AccountId>, OptionQuery>;

    /// Number of entries in `Validators` (active or not). Capped at MAX_REGISTERED_VALIDATORS.
    #[pallet::storage]
    pub type RegisteredValidatorCount<T: Config> = StorageValue<_, u32, ValueQuery>;

    /// Elected validator set for the current epoch (at most 21).
    #[pallet::storage]
    pub type ActiveValidators<T: Config> =
        StorageValue<_, BoundedVec<T::AccountId, ConstU32<21>>, ValueQuery>;

    /// Number of active (registered, not deactivated) validators per region code.
    #[pallet::storage]
    pub type RegionValidatorCount<T: Config> =
        StorageMap<_, Blake2_128Concat, u8, u32, ValueQuery>;

    /// Number of active validators per country code.
    #[pallet::storage]
    pub type CountryValidatorCount<T: Config> =
        StorageMap<_, Blake2_128Concat, u8, u32, ValueQuery>;

    /// Total number of active (registered, not deactivated) validators.
    #[pallet::storage]
    pub type TotalValidatorCount<T: Config> = StorageValue<_, u32, ValueQuery>;

    /// Delegation records: (delegator, validator) → Delegation.
    #[pallet::storage]
    pub type Delegations<T: Config> = StorageDoubleMap<
        _,
        Blake2_128Concat,
        T::AccountId,
        Blake2_128Concat,
        T::AccountId,
        Delegation<T::AccountId>,
        OptionQuery,
    >;

    /// How many validators each account currently delegates to.
    #[pallet::storage]
    pub type DelegationCount<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, u32, ValueQuery>;

    /// Total delegated stake per validator.
    #[pallet::storage]
    pub type ValidatorDelegatedStake<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, u128, ValueQuery>;

    /// Cumulative delegator reward per unit of delegated stake, scaled by
    /// REWARD_PER_STAKE_SCALE, per validator.
    #[pallet::storage]
    pub type RewardPerStake<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, u128, ValueQuery>;

    /// Commission changes waiting for the next epoch: (commission, effective epoch).
    #[pallet::storage]
    pub type PendingCommission<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, (u32, u64), OptionQuery>;

    /// Unbonding stake per account.
    #[pallet::storage]
    pub type Unbonding<T: Config> = StorageMap<
        _,
        Blake2_128Concat,
        T::AccountId,
        BoundedVec<UnbondingChunk<BlockNumberFor<T>>, ConstU32<MAX_UNBONDING_CHUNKS>>,
        ValueQuery,
    >;

    /// Top validator rankings stored per epoch.
    #[pallet::storage]
    pub type EpochValidatorRankings<T: Config> =
        StorageMap<_, Blake2_128Concat, u64, BoundedVec<T::AccountId, ConstU32<21>>, OptionQuery>;

    /// Optional reward destination for a validator (Validator-as-a-Service).
    #[pallet::storage]
    pub type ValidatorRewardDestination<T: Config> =
        StorageMap<_, Blake2_128Concat, T::AccountId, T::AccountId, OptionQuery>;

    /// Current consensus epoch number.
    #[pallet::storage]
    pub type ConsensusEpoch<T: Config> = StorageValue<_, u64, ValueQuery>;

    /// Total RIZ staked as validator self-stake (excludes unbonding).
    #[pallet::storage]
    pub type TotalValidatorSelfStake<T: Config> = StorageValue<_, u128, ValueQuery>;

    /// Total RIZ delegated to validators (excludes unbonding).
    #[pallet::storage]
    pub type TotalValidatorDelegatedStake<T: Config> = StorageValue<_, u128, ValueQuery>;

    /// Total fees collected in the current epoch.
    #[pallet::storage]
    pub type EpochFeesCollected<T: Config> = StorageValue<_, u128, ValueQuery>;

    /// Settled, claimable reward for each (delegator, validator) pair. Rewards
    /// accrued since the last settlement are added on claim / delegation change.
    #[pallet::storage]
    pub type PendingDelegatorRewards<T: Config> = StorageDoubleMap<
        _,
        Blake2_128Concat, T::AccountId, // delegator
        Blake2_128Concat, T::AccountId, // validator
        u128,
        ValueQuery,
    >;

    /// Total RIZ remaining in the yield reserve.
    #[pallet::storage]
    pub type YieldReserveRemaining<T: Config> = StorageValue<_, u128, ValueQuery>;

    /// Balance in the slash insurance pool.
    #[pallet::storage]
    pub type InsurancePoolBalance<T: Config> = StorageValue<_, u128, ValueQuery>;

    /// Incremented on every slash; used to make compensation claimable once per slash.
    #[pallet::storage]
    pub type SlashNonce<T: Config> = StorageValue<_, u64, ValueQuery>;

    /// Last slash nonce a delegator was compensated for, per validator.
    #[pallet::storage]
    pub type CompensationClaimed<T: Config> = StorageDoubleMap<
        _,
        Blake2_128Concat, T::AccountId,
        Blake2_128Concat, T::AccountId,
        u64,
        ValueQuery,
    >;

    /// Reward distribution record per epoch.
    #[pallet::storage]
    pub type EpochRewardHistory<T: Config> =
        StorageMap<_, Blake2_128Concat, u64, EpochRewardRecord, OptionQuery>;

    #[pallet::event]
    #[pallet::generate_deposit(pub(super) fn deposit_event)]
    pub enum Event<T: Config> {
        ValidatorRegistered { validator: T::AccountId, self_stake: u128, region_code: u8 },
        ValidatorDeactivated { validator: T::AccountId },
        DelegationAdded { delegator: T::AccountId, validator: T::AccountId, amount: u128 },
        DelegationRemoved { delegator: T::AccountId, validator: T::AccountId, amount: u128 },
        ValidatorPerformanceUpdated {
            validator: T::AccountId,
            performance_score: u32,
            effective_rank: u128,
        },
        EpochElectionCompleted { epoch: u64, validator_count: u32 },
        ValidatorSlashed { validator: T::AccountId, amount: u128, reason: u8 },
        CommissionUpdated { validator: T::AccountId, commission: u32 },
        /// Commission change scheduled; applies from `effective_epoch`.
        CommissionChangeScheduled { validator: T::AccountId, commission: u32, effective_epoch: u64 },
        RewardsDistributed {
            epoch: u64,
            total_distributed: u128,
            total_burned: u128,
            validators_rewarded: u32,
            delegators_rewarded: u32,
        },
        ValidatorRewardClaimed { validator: T::AccountId, amount: u128 },
        DelegatorRewardClaimed { delegator: T::AccountId, amount: u128 },
        MisbehaviorSlashed {
            validator: T::AccountId,
            amount: u128,
            reason: SlashReason,
            burned: u128,
            to_insurance: u128,
        },
        DelegatorCompensated { delegator: T::AccountId, amount: u128 },
        YieldReserveEmission { epoch: u64, amount: u128, remaining: u128 },
        FeeDeposited { amount: u128 },
        RewardDestinationSet { validator: T::AccountId, destination: T::AccountId },
        RewardDestinationCleared { validator: T::AccountId },
        /// A validator left: self-stake is unbonding.
        ValidatorUnregistered { validator: T::AccountId, unlock_at: BlockNumberFor<T> },
        /// Stake moved into unbonding.
        Unbonded { who: T::AccountId, amount: u128, unlock_at: BlockNumberFor<T> },
        /// Unbonded stake released.
        Withdrawn { who: T::AccountId, amount: u128 },
    }

    #[pallet::error]
    pub enum Error<T> {
        ValidatorAlreadyRegistered,
        ValidatorNotFound,
        InsufficientStake,
        RegionCapExceeded,
        CountryCapExceeded,
        DelegationNotFound,
        CannotDelegateToSelf,
        ValidatorNotActive,
        AlreadyDelegated,
        MaxValidatorsReached,
        InsufficientBalance,
        CommissionTooHigh,
        NoPendingReward,
        InsufficientInsuranceFund,
        SlashExceedsStake,
        NotDelegating,
        NoSlashOccurred,
        InsufficientEvidence,
        YieldReserveEmpty,
        /// Caller is not a registered validator.
        NotAValidator,
        /// Below the minimum delegation.
        DelegationTooSmall,
        /// Already delegating to the maximum number of validators.
        TooManyDelegations,
        /// Too many pending unbonding chunks; withdraw first.
        TooManyUnbondingChunks,
        NothingToWithdraw,
        /// Compensation for this validator's latest slash was already claimed, or the
        /// delegation was made after it.
        CompensationAlreadyClaimed,
        /// Election epoch must not go backwards.
        StaleEpoch,
    }

    #[pallet::call]
    impl<T: Config> Pallet<T> {
        /// Register as a validator candidate with self-stake.
        #[pallet::call_index(0)]
        #[pallet::weight(Weight::from_parts(100_000_000, 0))]
        pub fn register_validator(
            origin: OriginFor<T>,
            self_stake: u128,
            region_code: u8,
            country_code: u8,
        ) -> DispatchResult {
            let who = ensure_signed(origin)?;
            ensure!(!Validators::<T>::contains_key(&who), Error::<T>::ValidatorAlreadyRegistered);
            ensure!(self_stake >= T::MinValidatorStake::get(), Error::<T>::InsufficientStake);
            ensure!(
                RegisteredValidatorCount::<T>::get() < MAX_REGISTERED_VALIDATORS,
                Error::<T>::MaxValidatorsReached
            );
            let total = TotalValidatorCount::<T>::get();
            ensure!(
                GeographyEnforcer::check_region_cap(total, RegionValidatorCount::<T>::get(region_code)),
                Error::<T>::RegionCapExceeded
            );
            ensure!(
                GeographyEnforcer::check_country_cap(total, CountryValidatorCount::<T>::get(country_code)),
                Error::<T>::CountryCapExceeded
            );
            T::Currency::reserve(&who, self_stake.saturated_into())
                .map_err(|_| Error::<T>::InsufficientBalance)?;
            TotalValidatorSelfStake::<T>::mutate(|t| *t = t.saturating_add(self_stake));
            let validator_info = ValidatorInfo {
                account: who.clone(),
                self_stake,
                delegated_stake: 0,
                region_code,
                country_code,
                uptime_bps: 10_000,
                finality_bps: 10_000,
                blocks_bps: 10_000,
                slash_count: 0,
                is_active: true,
                epoch_registered: ConsensusEpoch::<T>::get(),
                commission: 10, // default 10%
                pending_validator_reward: 0,
                last_slash_nonce: 0,
            };
            Validators::<T>::insert(&who, validator_info);
            RegisteredValidatorCount::<T>::mutate(|c| *c = c.saturating_add(1));
            RegionValidatorCount::<T>::mutate(region_code, |c| *c = c.saturating_add(1));
            CountryValidatorCount::<T>::mutate(country_code, |c| *c = c.saturating_add(1));
            TotalValidatorCount::<T>::mutate(|c| *c = c.saturating_add(1));
            Self::deposit_event(Event::ValidatorRegistered { validator: who, self_stake, region_code });
            Ok(())
        }

        /// Delegate stake to an active validator.
        #[pallet::call_index(1)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn delegate_stake(
            origin: OriginFor<T>,
            validator: T::AccountId,
            amount: u128,
        ) -> DispatchResult {
            let who = ensure_signed(origin)?;
            ensure!(who != validator, Error::<T>::CannotDelegateToSelf);
            ensure!(amount >= T::MinDelegation::get().max(1), Error::<T>::DelegationTooSmall);
            let validator_info =
                Validators::<T>::get(&validator).ok_or(Error::<T>::ValidatorNotFound)?;
            ensure!(validator_info.is_active, Error::<T>::ValidatorNotActive);
            ensure!(!Delegations::<T>::contains_key(&who, &validator), Error::<T>::AlreadyDelegated);
            ensure!(
                DelegationCount::<T>::get(&who) < MAX_DELEGATIONS_PER_DELEGATOR,
                Error::<T>::TooManyDelegations
            );
            T::Currency::reserve(&who, amount.saturated_into())
                .map_err(|_| Error::<T>::InsufficientBalance)?;
            TotalValidatorDelegatedStake::<T>::mutate(|t| *t = t.saturating_add(amount));
            let delegation = Delegation {
                delegator: who.clone(),
                validator: validator.clone(),
                amount,
                epoch_delegated: ConsensusEpoch::<T>::get(),
                reward_debt: RewardPerStake::<T>::get(&validator),
                slash_nonce: SlashNonce::<T>::get(),
            };
            Delegations::<T>::insert(&who, &validator, delegation);
            DelegationCount::<T>::mutate(&who, |c| *c = c.saturating_add(1));
            ValidatorDelegatedStake::<T>::mutate(&validator, |s| *s = s.saturating_add(amount));
            Validators::<T>::mutate(&validator, |v| {
                if let Some(ref mut info) = v {
                    info.delegated_stake = info.delegated_stake.saturating_add(amount);
                }
            });
            Self::deposit_event(Event::DelegationAdded { delegator: who, validator, amount });
            Ok(())
        }

        /// Remove a delegation. Accrued rewards are settled (still claimable) and
        /// the stake unbonds for STAKING_UNBONDING_BLOCKS before it can be withdrawn.
        #[pallet::call_index(2)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn undelegate_stake(origin: OriginFor<T>, validator: T::AccountId) -> DispatchResult {
            let who = ensure_signed(origin)?;
            let mut delegation =
                Delegations::<T>::get(&who, &validator).ok_or(Error::<T>::DelegationNotFound)?;
            Self::settle(&mut delegation);
            let amount = delegation.amount;
            let unlock_at = Self::push_unbonding(&who, amount)?;
            TotalValidatorDelegatedStake::<T>::mutate(|t| *t = t.saturating_sub(amount));
            ValidatorDelegatedStake::<T>::mutate(&validator, |s| *s = s.saturating_sub(amount));
            Validators::<T>::mutate(&validator, |v| {
                if let Some(ref mut info) = v {
                    info.delegated_stake = info.delegated_stake.saturating_sub(amount);
                }
            });
            Delegations::<T>::remove(&who, &validator);
            DelegationCount::<T>::mutate_exists(&who, |c| {
                let next = c.unwrap_or(0).saturating_sub(1);
                *c = if next == 0 { None } else { Some(next) };
            });
            Self::deposit_event(Event::DelegationRemoved {
                delegator: who.clone(),
                validator,
                amount,
            });
            Self::deposit_event(Event::Unbonded { who, amount, unlock_at });
            Ok(())
        }

        /// Record a validator's performance scores. Privileged: the chain has no
        /// trustless source for these yet, so only `ForceOrigin` may report them.
        #[pallet::call_index(3)]
        #[pallet::weight(Weight::from_parts(10_000_000, 0))]
        pub fn update_performance(
            origin: OriginFor<T>,
            validator: T::AccountId,
            uptime_bps: u32,
            finality_bps: u32,
            blocks_bps: u32,
        ) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            let mut info = Validators::<T>::get(&validator).ok_or(Error::<T>::ValidatorNotFound)?;
            info.uptime_bps = uptime_bps.min(10_000);
            info.finality_bps = finality_bps.min(10_000);
            info.blocks_bps = blocks_bps.min(10_000);
            let performance_score = info.performance_score();
            let effective_rank = info.effective_rank();
            Validators::<T>::insert(&validator, info);
            Self::deposit_event(Event::ValidatorPerformanceUpdated {
                validator,
                performance_score,
                effective_rank,
            });
            Ok(())
        }

        /// Run an election now. The election runs automatically each epoch; this is
        /// a privileged override and cannot move the epoch backwards.
        #[pallet::call_index(4)]
        #[pallet::weight(Weight::from_parts(250_000_000, 0).saturating_add(T::DbWeight::get().reads(MAX_REGISTERED_VALIDATORS as u64)))]
        pub fn run_epoch_election(origin: OriginFor<T>, epoch: u64) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            ensure!(epoch >= ConsensusEpoch::<T>::get(), Error::<T>::StaleEpoch);
            Self::do_election(epoch);
            Ok(())
        }

        /// Slash a validator for misbehavior (root only). Burns 10% of self-stake.
        #[pallet::call_index(5)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn slash_validator(
            origin: OriginFor<T>,
            validator: T::AccountId,
            reason: u8,
        ) -> DispatchResult {
            ensure_root(origin)?;
            let mut info = Validators::<T>::get(&validator).ok_or(Error::<T>::ValidatorNotFound)?;
            let slash_amount = info.self_stake / 10;
            let (imbalance, _) =
                T::Currency::slash_reserved(&validator, slash_amount.saturated_into());
            drop(imbalance); // burn: reduces TotalIssuance
            TotalValidatorSelfStake::<T>::mutate(|t| *t = t.saturating_sub(slash_amount));
            info.self_stake = info.self_stake.saturating_sub(slash_amount);
            info.slash_count = info.slash_count.saturating_add(1);
            info.last_slash_nonce = Self::next_slash_nonce();
            if info.slash_count >= 3 {
                Self::deactivate(&mut info);
            }
            Validators::<T>::insert(&validator, info);
            Self::deposit_event(Event::ValidatorSlashed { validator, amount: slash_amount, reason });
            Ok(())
        }

        /// Validator sets their commission rate (0-20%). Applies from the next epoch,
        /// so it can't be raised just before a payout.
        #[pallet::call_index(6)]
        #[pallet::weight(Weight::from_parts(10_000_000, 0))]
        pub fn set_commission(origin: OriginFor<T>, commission: u32) -> DispatchResult {
            let who = ensure_signed(origin)?;
            ensure!(commission <= MAX_COMMISSION, Error::<T>::CommissionTooHigh);
            ensure!(Validators::<T>::contains_key(&who), Error::<T>::ValidatorNotFound);
            let effective_epoch = ConsensusEpoch::<T>::get().saturating_add(1);
            PendingCommission::<T>::insert(&who, (commission, effective_epoch));
            Self::deposit_event(Event::CommissionChangeScheduled {
                validator: who,
                commission,
                effective_epoch,
            });
            Ok(())
        }

        /// Validator claims accumulated epoch rewards (to the reward destination if set).
        #[pallet::call_index(7)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn claim_validator_reward(origin: OriginFor<T>) -> DispatchResult {
            let who = ensure_signed(origin)?;
            let pending = Validators::<T>::try_mutate(&who, |maybe| -> Result<u128, DispatchError> {
                let info = maybe.as_mut().ok_or(Error::<T>::ValidatorNotFound)?;
                ensure!(info.pending_validator_reward > 0, Error::<T>::NoPendingReward);
                let amt = info.pending_validator_reward;
                info.pending_validator_reward = 0;
                Ok(amt)
            })?;
            let recipient = ValidatorRewardDestination::<T>::get(&who).unwrap_or_else(|| who.clone());
            T::Currency::transfer(
                &Self::fee_pool_account(),
                &recipient,
                pending.saturated_into(),
                ExistenceRequirement::AllowDeath,
            )?;
            Self::deposit_event(Event::ValidatorRewardClaimed { validator: who, amount: pending });
            Ok(())
        }

        /// Delegator claims rewards from a specific validator.
        #[pallet::call_index(8)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn claim_delegation_reward(origin: OriginFor<T>, validator: T::AccountId) -> DispatchResult {
            let who = ensure_signed(origin)?;
            if let Some(mut d) = Delegations::<T>::get(&who, &validator) {
                Self::settle(&mut d);
                Delegations::<T>::insert(&who, &validator, d);
            }
            let pending = PendingDelegatorRewards::<T>::take(&who, &validator);
            ensure!(pending > 0, Error::<T>::NoPendingReward);
            T::Currency::transfer(
                &Self::fee_pool_account(),
                &who,
                pending.saturated_into(),
                ExistenceRequirement::AllowDeath,
            )?;
            Self::deposit_event(Event::DelegatorRewardClaimed { delegator: who, amount: pending });
            Ok(())
        }

        /// Claim rewards from every validator you delegate to (at most 16), plus any
        /// settled rewards left from past delegations.
        #[pallet::call_index(9)]
        #[pallet::weight(Weight::from_parts(100_000_000, 0).saturating_add(T::DbWeight::get().reads_writes(64, 48)))]
        pub fn claim_all_delegation_rewards(origin: OriginFor<T>) -> DispatchResult {
            let who = ensure_signed(origin)?;
            let delegations: alloc::vec::Vec<_> = Delegations::<T>::iter_prefix(&who)
                .take(MAX_DELEGATIONS_PER_DELEGATOR as usize)
                .collect();
            for (validator, mut d) in delegations {
                Self::settle(&mut d);
                Delegations::<T>::insert(&who, &validator, d);
            }
            let pending: alloc::vec::Vec<_> = PendingDelegatorRewards::<T>::iter_prefix(&who)
                .take((MAX_DELEGATIONS_PER_DELEGATOR * 2) as usize)
                .collect();
            let mut total = 0u128;
            for (validator, amount) in pending {
                total = total.saturating_add(amount);
                PendingDelegatorRewards::<T>::remove(&who, &validator);
            }
            ensure!(total > 0, Error::<T>::NoPendingReward);
            T::Currency::transfer(
                &Self::fee_pool_account(),
                &who,
                total.saturated_into(),
                ExistenceRequirement::AllowDeath,
            )?;
            Self::deposit_event(Event::DelegatorRewardClaimed { delegator: who, amount: total });
            Ok(())
        }

        /// Report a validator offline. Privileged: missed-block evidence cannot be
        /// verified on chain yet.
        #[pallet::call_index(10)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn report_offline(
            origin: OriginFor<T>,
            validator: T::AccountId,
            missed_blocks: u32,
        ) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            ensure!(missed_blocks >= OFFLINE_SLASH_THRESHOLD, Error::<T>::InsufficientEvidence);
            let info = Validators::<T>::get(&validator).ok_or(Error::<T>::ValidatorNotFound)?;
            ensure!(info.is_active, Error::<T>::ValidatorNotActive);
            Self::apply_cause_slash(&validator, SlashReason::Offline)
        }

        /// Report double signing (privileged).
        #[pallet::call_index(11)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn report_double_sign(origin: OriginFor<T>, validator: T::AccountId) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            Self::apply_cause_slash(&validator, SlashReason::DoubleSign)
        }

        /// Delegator claims compensation from the insurance pool for their validator's
        /// latest slash. Claimable once per slash, and only by delegations that existed
        /// before it.
        #[pallet::call_index(12)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn claim_slash_compensation(origin: OriginFor<T>, validator: T::AccountId) -> DispatchResult {
            let who = ensure_signed(origin)?;
            let delegation =
                Delegations::<T>::get(&who, &validator).ok_or(Error::<T>::NotDelegating)?;
            let info = Validators::<T>::get(&validator).ok_or(Error::<T>::ValidatorNotFound)?;
            ensure!(info.last_slash_nonce > 0, Error::<T>::NoSlashOccurred);
            ensure!(
                info.last_slash_nonce > delegation.slash_nonce
                    && info.last_slash_nonce > CompensationClaimed::<T>::get(&who, &validator),
                Error::<T>::CompensationAlreadyClaimed
            );
            let insurance = InsurancePoolBalance::<T>::get();
            ensure!(insurance > 0, Error::<T>::InsufficientInsuranceFund);

            // Pro-rata compensation, capped at 10% of the pool.
            let compensation = if info.delegated_stake > 0 {
                multiply_by_rational_with_rounding(
                    insurance,
                    delegation.amount,
                    info.delegated_stake,
                    Rounding::Down,
                )
                .unwrap_or(0)
                .min(insurance / 10)
            } else {
                0
            };
            ensure!(compensation > 0, Error::<T>::NoPendingReward);

            CompensationClaimed::<T>::insert(&who, &validator, info.last_slash_nonce);
            InsurancePoolBalance::<T>::mutate(|b| *b = b.saturating_sub(compensation));
            T::Currency::transfer(
                &Self::insurance_account(),
                &who,
                compensation.saturated_into(),
                ExistenceRequirement::AllowDeath,
            )?;
            Self::deposit_event(Event::DelegatorCompensated { delegator: who, amount: compensation });
            Ok(())
        }

        /// Sync the yield reserve counter with the reserve account's actual balance
        /// (capped at the 250M RIZ allocation).
        #[pallet::call_index(13)]
        #[pallet::weight(Weight::from_parts(10_000_000, 0))]
        pub fn init_yield_reserve(origin: OriginFor<T>) -> DispatchResult {
            T::ForceOrigin::ensure_origin(origin)?;
            let actual: u128 =
                T::Currency::free_balance(&Self::yield_reserve_account()).saturated_into();
            YieldReserveRemaining::<T>::put(actual.min(YIELD_RESERVE_TOTAL));
            Ok(())
        }

        /// Route this validator's rewards to another account.
        #[pallet::call_index(14)]
        #[pallet::weight(Weight::from_parts(50_000_000, 0))]
        pub fn set_reward_destination(origin: OriginFor<T>, destination: T::AccountId) -> DispatchResult {
            let who = ensure_signed(origin)?;
            ensure!(Validators::<T>::contains_key(&who), Error::<T>::NotAValidator);
            ValidatorRewardDestination::<T>::insert(&who, &destination);
            Self::deposit_event(Event::RewardDestinationSet { validator: who, destination });
            Ok(())
        }

        #[pallet::call_index(15)]
        #[pallet::weight(Weight::from_parts(30_000_000, 0))]
        pub fn clear_reward_destination(origin: OriginFor<T>) -> DispatchResult {
            let who = ensure_signed(origin)?;
            ensure!(Validators::<T>::contains_key(&who), Error::<T>::NotAValidator);
            ValidatorRewardDestination::<T>::remove(&who);
            Self::deposit_event(Event::RewardDestinationCleared { validator: who });
            Ok(())
        }

        /// Stop validating. The validator leaves future elections and its self-stake
        /// unbonds. Pending rewards stay claimable; delegators can undelegate.
        #[pallet::call_index(16)]
        #[pallet::weight(Weight::from_parts(60_000_000, 0))]
        pub fn unregister_validator(origin: OriginFor<T>) -> DispatchResult {
            let who = ensure_signed(origin)?;
            let mut info = Validators::<T>::get(&who).ok_or(Error::<T>::NotAValidator)?;
            ensure!(info.self_stake > 0, Error::<T>::NothingToWithdraw);
            let amount = info.self_stake;
            let unlock_at = Self::push_unbonding(&who, amount)?;
            TotalValidatorSelfStake::<T>::mutate(|t| *t = t.saturating_sub(amount));
            info.self_stake = 0;
            Self::deactivate(&mut info);
            Validators::<T>::insert(&who, info);
            PendingCommission::<T>::remove(&who);
            Self::deposit_event(Event::ValidatorUnregistered { validator: who.clone(), unlock_at });
            Self::deposit_event(Event::Unbonded { who, amount, unlock_at });
            Ok(())
        }

        /// Release every unbonding chunk whose period has finished.
        #[pallet::call_index(17)]
        #[pallet::weight(Weight::from_parts(40_000_000, 0))]
        pub fn withdraw_unbonded(origin: OriginFor<T>) -> DispatchResult {
            let who = ensure_signed(origin)?;
            let now = frame_system::Pallet::<T>::block_number();
            let mut released = 0u128;
            Unbonding::<T>::mutate_exists(&who, |maybe| {
                if let Some(chunks) = maybe {
                    chunks.retain(|c| {
                        if c.unlock_at <= now {
                            released = released.saturating_add(c.amount);
                            false
                        } else {
                            true
                        }
                    });
                    if chunks.is_empty() {
                        *maybe = None;
                    }
                }
            });
            ensure!(released > 0, Error::<T>::NothingToWithdraw);
            T::Currency::unreserve(&who, released.saturated_into());
            Self::deposit_event(Event::Withdrawn { who, amount: released });
            Ok(())
        }
    }

    // ================================================================
    // STAKING ECONOMY — internal helpers (not extrinsics)
    // ================================================================

    impl<T: Config> Pallet<T> {
        /// Called by the runtime fee handler every block to record fees into the epoch pool.
        pub fn deposit_fee(amount: u128) {
            if amount == 0 {
                return;
            }
            EpochFeesCollected::<T>::mutate(|f| *f = f.saturating_add(amount));
        }

        pub fn fee_pool_account() -> T::AccountId {
            T::FeePoolPalletId::get().into_account_truncating()
        }

        pub fn yield_reserve_account() -> T::AccountId {
            T::ValidatorRewardsPalletId::get().into_account_truncating()
        }

        pub fn insurance_account() -> T::AccountId {
            T::InsurancePalletId::get().into_account_truncating()
        }

        /// Rewards accrued to a delegation since it was last settled.
        pub fn unsettled_reward(d: &Delegation<T::AccountId>) -> u128 {
            let acc = RewardPerStake::<T>::get(&d.validator);
            multiply_by_rational_with_rounding(
                d.amount,
                acc.saturating_sub(d.reward_debt),
                REWARD_PER_STAKE_SCALE,
                Rounding::Down,
            )
            .unwrap_or(0)
        }

        /// Move accrued rewards into `PendingDelegatorRewards` and reset the debt.
        /// The caller stores (or removes) the delegation afterwards.
        fn settle(d: &mut Delegation<T::AccountId>) {
            let owed = Self::unsettled_reward(d);
            if owed > 0 {
                PendingDelegatorRewards::<T>::mutate(&d.delegator, &d.validator, |p| {
                    *p = p.saturating_add(owed)
                });
            }
            d.reward_debt = RewardPerStake::<T>::get(&d.validator);
        }

        fn push_unbonding(who: &T::AccountId, amount: u128) -> Result<BlockNumberFor<T>, DispatchError> {
            let unlock_at = frame_system::Pallet::<T>::block_number()
                .saturating_add(STAKING_UNBONDING_BLOCKS.into());
            Unbonding::<T>::try_mutate(who, |chunks| {
                chunks
                    .try_push(UnbondingChunk { amount, unlock_at })
                    .map_err(|_| Error::<T>::TooManyUnbondingChunks)
            })?;
            Ok(unlock_at)
        }

        fn next_slash_nonce() -> u64 {
            SlashNonce::<T>::mutate(|n| {
                *n = n.saturating_add(1);
                *n
            })
        }

        /// Take a validator out of the active pool (idempotent).
        fn deactivate(info: &mut ValidatorInfo<T::AccountId>) {
            if !info.is_active {
                return;
            }
            info.is_active = false;
            RegionValidatorCount::<T>::mutate(info.region_code, |c| *c = c.saturating_sub(1));
            CountryValidatorCount::<T>::mutate(info.country_code, |c| *c = c.saturating_sub(1));
            TotalValidatorCount::<T>::mutate(|c| *c = c.saturating_sub(1));
            Self::deposit_event(Event::ValidatorDeactivated { validator: info.account.clone() });
        }

        /// Internal slash for cause (offline / double-sign).
        fn apply_cause_slash(validator: &T::AccountId, reason: SlashReason) -> DispatchResult {
            let slash_per_mille = match reason {
                SlashReason::Offline => SLASH_OFFLINE,
                SlashReason::DoubleSign => SLASH_DOUBLE_SIGN,
            };
            let mut info = Validators::<T>::get(validator).ok_or(Error::<T>::ValidatorNotFound)?;
            let total_stake = info.self_stake.saturating_add(info.delegated_stake);

            // Delegated stake is reserved under each delegator's own account; only
            // self_stake is reserved here, so cap the slash at that.
            let target_slash = total_stake.saturating_mul(slash_per_mille as u128) / 1000u128;
            let slash_amount = target_slash.min(info.self_stake);
            if slash_amount == 0 {
                return Ok(());
            }

            let (imbalance, _) =
                T::Currency::slash_reserved(validator, slash_amount.saturated_into());
            let actual: u128 = imbalance.peek().saturated_into();
            let burn_amount = actual.saturating_mul(SLASH_BURN_PCT as u128) / 100u128;
            let insurance_amount = actual.saturating_sub(burn_amount);
            let (burn_imbalance, insurance_imbalance) =
                imbalance.split(burn_amount.saturated_into());
            drop(burn_imbalance); // burn: reduces TotalIssuance
            if insurance_amount > 0 {
                T::Currency::resolve_creating(&Self::insurance_account(), insurance_imbalance);
                InsurancePoolBalance::<T>::mutate(|b| *b = b.saturating_add(insurance_amount));
            } else {
                drop(insurance_imbalance);
            }

            TotalValidatorSelfStake::<T>::mutate(|t| *t = t.saturating_sub(actual));
            info.self_stake = info.self_stake.saturating_sub(actual);
            info.slash_count = info.slash_count.saturating_add(1);
            info.last_slash_nonce = Self::next_slash_nonce();
            if matches!(reason, SlashReason::DoubleSign) || info.slash_count >= 3 {
                Self::deactivate(&mut info);
            }
            Validators::<T>::insert(validator, info);

            Self::deposit_event(Event::MisbehaviorSlashed {
                validator: validator.clone(),
                amount: actual,
                reason,
                burned: burn_amount,
                to_insurance: insurance_amount,
            });
            Ok(())
        }

        /// Elect up to TARGET_VALIDATORS active validators by effective rank, respecting
        /// geographic caps. Iterates at most MAX_REGISTERED_VALIDATORS entries.
        pub fn do_election(epoch: u64) {
            let mut ranked: alloc::vec::Vec<(u128, T::AccountId, u8, u8)> = Validators::<T>::iter()
                .take(MAX_REGISTERED_VALIDATORS as usize)
                .filter(|(account, info)| info.is_active && T::CandidateFilter::contains(account))
                .map(|(account, info)| (info.effective_rank(), account, info.region_code, info.country_code))
                .collect();
            ranked.sort_by(|a, b| b.0.cmp(&a.0));

            let mut selected: BoundedVec<T::AccountId, ConstU32<21>> = BoundedVec::default();
            let mut region_counts: alloc::vec::Vec<(u8, u32)> = alloc::vec::Vec::new();
            let mut country_counts: alloc::vec::Vec<(u8, u32)> = alloc::vec::Vec::new();
            for (_, account, region, country) in ranked.into_iter() {
                if selected.len() >= TARGET_VALIDATORS as usize {
                    break;
                }
                let region_count =
                    region_counts.iter().find(|(r, _)| *r == region).map(|(_, c)| *c).unwrap_or(0);
                let country_count =
                    country_counts.iter().find(|(c, _)| *c == country).map(|(_, c)| *c).unwrap_or(0);
                let total = selected.len() as u32;
                if GeographyEnforcer::check_region_cap(total, region_count)
                    && GeographyEnforcer::check_country_cap(total, country_count)
                    && selected.try_push(account).is_ok()
                {
                    match region_counts.iter_mut().find(|(r, _)| *r == region) {
                        Some(e) => e.1 = e.1.saturating_add(1),
                        None => region_counts.push((region, 1)),
                    }
                    match country_counts.iter_mut().find(|(c, _)| *c == country) {
                        Some(e) => e.1 = e.1.saturating_add(1),
                        None => country_counts.push((country, 1)),
                    }
                }
            }
            let validator_count = selected.len() as u32;
            EpochValidatorRankings::<T>::insert(epoch, selected.clone());
            ActiveValidators::<T>::put(selected);
            ConsensusEpoch::<T>::put(epoch);
            Self::deposit_event(Event::EpochElectionCompleted { epoch, validator_count });
        }

        fn burn_from_fee_pool(amount: u128) {
            if amount == 0 {
                return;
            }
            if let Ok(imbalance) = T::Currency::withdraw(
                &Self::fee_pool_account(),
                amount.saturated_into(),
                WithdrawReasons::TRANSFER,
                ExistenceRequirement::AllowDeath,
            ) {
                drop(imbalance); // reduces TotalIssuance
            }
        }

        /// Core epoch reward distribution, then the election for the next epoch.
        /// Called once per epoch from awarizon-state's epoch advance. Bounded by the
        /// elected set (≤ 21) plus one election.
        pub fn distribute_epoch_rewards(epoch: u64) -> DispatchResult {
            // Before the first election there is no elected set to pay.
            if ActiveValidators::<T>::get().is_empty() {
                Self::do_election(ConsensusEpoch::<T>::get());
            }
            Self::pay_epoch(epoch);
            Self::do_election(epoch);
            Ok(())
        }

        fn pay_epoch(epoch: u64) {
            // ── 1. Collect epoch fees ─────────────────────────────────
            let fees = EpochFeesCollected::<T>::take();

            // ── 2. Daily yield emission ───────────────────────────────
            let yield_remaining = YieldReserveRemaining::<T>::get();
            let yield_emission = if yield_remaining > 0 {
                let emit = YIELD_RESERVE_DAILY_EMISSION.min(yield_remaining);
                let result = T::Currency::transfer(
                    &Self::yield_reserve_account(),
                    &Self::fee_pool_account(),
                    emit.saturated_into(),
                    ExistenceRequirement::AllowDeath,
                );
                if result.is_ok() {
                    YieldReserveRemaining::<T>::mutate(|r| *r = r.saturating_sub(emit));
                    Self::deposit_event(Event::YieldReserveEmission {
                        epoch,
                        amount: emit,
                        remaining: yield_remaining.saturating_sub(emit),
                    });
                    emit
                } else {
                    0u128
                }
            } else {
                0u128
            };

            // ── 3. Total pool ──────────────────────────────────────────
            let total_pool = fees.saturating_add(yield_emission);
            if total_pool == 0 {
                return;
            }

            // ── 4. Split ────────────────────────────────────────────────
            let staking_pool = total_pool.saturating_mul(FEE_SPLIT_STAKING_PCT as u128) / 100u128;
            let inbox_amount = total_pool.saturating_mul(FEE_SPLIT_INBOX_PCT as u128) / 100u128;
            let burn_amount = total_pool.saturating_sub(staking_pool).saturating_sub(inbox_amount);

            // ── 5. Burn ─────────────────────────────────────────────────
            Self::burn_from_fee_pool(burn_amount);

            // ── 6. Inbox share ────────────────────────────────────────
            if inbox_amount > 0 {
                let _ = T::Currency::transfer(
                    &Self::fee_pool_account(),
                    &T::InboxReserveAccount::get(),
                    inbox_amount.saturated_into(),
                    ExistenceRequirement::AllowDeath,
                );
            }

            // ── 7. Distribute to the elected set ──────────────────────
            let elected: alloc::vec::Vec<(T::AccountId, ValidatorInfo<T::AccountId>)> =
                ActiveValidators::<T>::get()
                    .into_iter()
                    .filter_map(|a| Validators::<T>::get(&a).map(|i| (a, i)))
                    .filter(|(_, i)| i.is_active)
                    .collect();
            let active_count = elected.len() as u128;
            if active_count == 0 || staking_pool == 0 {
                Self::burn_from_fee_pool(staking_pool);
                Self::record_epoch(epoch, fees, yield_emission, total_pool, burn_amount.saturating_add(staking_pool), inbox_amount, 0, 0, 0);
                return;
            }

            let base_pool = staking_pool.saturating_mul(BASE_REWARD_PCT as u128) / 100u128;
            let perf_pool = staking_pool.saturating_mul(PERF_REWARD_PCT as u128) / 100u128;
            let stake_pool = staking_pool.saturating_sub(base_pool).saturating_sub(perf_pool);
            let base_per_validator = base_pool / active_count;
            let perf_max_per_validator = perf_pool / active_count;
            let total_active_stake: u128 = elected
                .iter()
                .map(|(_, i)| i.self_stake.saturating_add(i.delegated_stake))
                .fold(0u128, |a, b| a.saturating_add(b));

            let mut validators_rewarded: u32 = 0;
            let mut delegator_pools: u32 = 0;
            let mut paid: u128 = 0;

            for (validator_acct, mut info) in elected.into_iter() {
                // Scheduled commission changes take effect at the epoch boundary.
                if let Some((c, effective)) = PendingCommission::<T>::get(&validator_acct) {
                    if effective <= epoch {
                        info.commission = c;
                        PendingCommission::<T>::remove(&validator_acct);
                        Self::deposit_event(Event::CommissionUpdated {
                            validator: validator_acct.clone(),
                            commission: c,
                        });
                    }
                }

                let perf_bonus = perf_max_per_validator
                    .saturating_mul(info.uptime_bps as u128)
                    / BPS_DENOMINATOR;

                let v_total = info.self_stake.saturating_add(info.delegated_stake);
                let (self_portion, commission_take, delegator_distributable) =
                    if v_total > 0 && total_active_stake > 0 {
                        let v_stake_pool = multiply_by_rational_with_rounding(
                            stake_pool, v_total, total_active_stake, Rounding::Down,
                        ).unwrap_or(0);
                        let self_portion = multiply_by_rational_with_rounding(
                            v_stake_pool, info.self_stake, v_total, Rounding::Down,
                        ).unwrap_or(0);
                        let delegator_pool = v_stake_pool.saturating_sub(self_portion);
                        let commission_take = delegator_pool
                            .saturating_mul(info.commission as u128)
                            / 100u128;
                        (self_portion, commission_take, delegator_pool.saturating_sub(commission_take))
                    } else {
                        (0u128, 0u128, 0u128)
                    };

                let v_reward = base_per_validator
                    .saturating_add(perf_bonus)
                    .saturating_add(self_portion)
                    .saturating_add(commission_take);
                if v_reward > 0 {
                    info.pending_validator_reward = info.pending_validator_reward.saturating_add(v_reward);
                    validators_rewarded = validators_rewarded.saturating_add(1);
                    paid = paid.saturating_add(v_reward);
                }

                if delegator_distributable > 0 && info.delegated_stake > 0 {
                    let per_stake = multiply_by_rational_with_rounding(
                        delegator_distributable,
                        REWARD_PER_STAKE_SCALE,
                        info.delegated_stake,
                        Rounding::Down,
                    )
                    .unwrap_or(0);
                    if per_stake > 0 {
                        RewardPerStake::<T>::mutate(&validator_acct, |a| *a = a.saturating_add(per_stake));
                        delegator_pools = delegator_pools.saturating_add(1);
                        paid = paid.saturating_add(delegator_distributable);
                    }
                }
                Validators::<T>::insert(&validator_acct, info);
            }

            // Undistributed remainder (perf shortfall, rounding) is burned so the fee
            // pool only ever holds what is owed to stakers.
            let leftover = staking_pool.saturating_sub(paid);
            Self::burn_from_fee_pool(leftover);

            Self::record_epoch(
                epoch,
                fees,
                yield_emission,
                total_pool,
                burn_amount.saturating_add(leftover),
                inbox_amount,
                paid,
                validators_rewarded,
                delegator_pools,
            );
        }

        #[allow(clippy::too_many_arguments)]
        fn record_epoch(
            epoch: u64,
            fees: u128,
            yield_emission: u128,
            total_pool: u128,
            burned: u128,
            to_inbox: u128,
            to_staking: u128,
            validators_rewarded: u32,
            delegators_rewarded: u32,
        ) {
            EpochRewardHistory::<T>::insert(
                epoch,
                EpochRewardRecord {
                    epoch,
                    fees_collected: fees,
                    yield_emission,
                    total_pool,
                    burned,
                    to_inbox,
                    to_staking,
                    validators_rewarded,
                    delegators_rewarded,
                },
            );
            Self::deposit_event(Event::RewardsDistributed {
                epoch,
                total_distributed: to_staking,
                total_burned: burned,
                validators_rewarded,
                delegators_rewarded,
            });
        }
    }

    impl<T: Config> pallet_awarizon_types::EpochRewardDistributor for Pallet<T> {
        fn distribute_epoch_rewards(epoch: u64) -> DispatchResult {
            Self::distribute_epoch_rewards(epoch)
        }
    }

    impl<T: Config> pallet_awarizon_types::FeeDepositor for Pallet<T> {
        fn deposit_fee(amount: u128) {
            Self::deposit_fee(amount)
        }
    }
}

extern crate alloc;

#[cfg(test)]
mod mock;

#[cfg(test)]
mod tests;
