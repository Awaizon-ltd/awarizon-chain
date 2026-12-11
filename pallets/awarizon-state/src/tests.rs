use super::pallet::*;
use crate::mock::*;
use frame_support::{assert_noop, assert_ok, BoundedVec};
use pallet_awarizon_types::{
    AppCategory, AppManifest, Campaign, CampaignStatus, DeveloperProfile, DeveloperStatus,
    InboxRecord, InboxRecordStatus, TargetingCriteria,
};

// TestDefaultConfig uses u64 for AccountId and u64 for BlockNumber.
type AccountId = u64;
type BlockNumber = u64;

// ---- helpers ------------------------------------------------------------

fn empty_targeting() -> TargetingCriteria {
    TargetingCriteria {
        wallet_age_min: None,
        wallet_age_max: None,
        riz_balance_min: None,
        riz_balance_max: None,
        activity_min: None,
        activity_max: None,
        region_codes: BoundedVec::new(),
        category_history: BoundedVec::new(),
        custom_logic_hash: None,
    }
}

fn make_dev_profile(account: AccountId) -> DeveloperProfile<AccountId, BlockNumber> {
    DeveloperProfile {
        account,
        staked_riz: 1_000_000_000_000u128,
        status: DeveloperStatus::Verified,
        first_distribution_block: Some(1u64),
        violation_count: 0,
        total_campaigns: 0,
        total_deliveries: 0,
    }
}

fn make_manifest(developer: AccountId) -> AppManifest<AccountId, BlockNumber> {
    AppManifest {
        manifest_hash: [1u8; 32],
        developer,
        category: AppCategory::Gaming,
        registered_at: 1u64,
        metadata_uri: BoundedVec::try_from(b"ipfs://test".to_vec()).unwrap(),
    }
}

fn make_campaign(developer: AccountId) -> Campaign<AccountId, BlockNumber> {
    Campaign {
        campaign_id: [2u8; 32],
        developer,
        manifest_hash: [1u8; 32],
        targeting: empty_targeting(),
        status: CampaignStatus::Active,
        created_at: 1u64,
        expires_at: 100u64,
        max_deliveries: 1000,
        current_deliveries: 0,
        storage_fee_paid: 500_000,
    }
}

fn make_inbox_record(developer: AccountId) -> InboxRecord<AccountId, BlockNumber> {
    InboxRecord {
        record_id: [3u8; 32],
        campaign_id: [2u8; 32],
        developer,
        manifest_hash: [1u8; 32],
        category: AppCategory::Gaming,
        status: InboxRecordStatus::Delivered,
        delivered_at: 5u64,
        engaged_at: None,
        reward_claimed: false,
    }
}

// ---- DeveloperProfiles --------------------------------------------------

#[test]
fn developer_profiles_insert_and_retrieve() {
    new_test_ext().execute_with(|| {
        let dev = 1u64;
        let profile = make_dev_profile(dev);
        DeveloperProfiles::<Test>::insert(dev, profile.clone());
        let stored = DeveloperProfiles::<Test>::get(dev).expect("profile must exist");
        assert_eq!(stored, profile);
    });
}

#[test]
fn developer_profiles_missing_returns_none() {
    new_test_ext().execute_with(|| {
        assert!(DeveloperProfiles::<Test>::get(99u64).is_none());
    });
}

// ---- AppManifests -------------------------------------------------------

#[test]
fn app_manifests_insert_and_retrieve() {
    new_test_ext().execute_with(|| {
        let manifest = make_manifest(1u64);
        AppManifests::<Test>::insert([1u8; 32], manifest.clone());
        let stored = AppManifests::<Test>::get([1u8; 32]).expect("manifest must exist");
        assert_eq!(stored, manifest);
    });
}

// ---- Campaigns ----------------------------------------------------------

#[test]
fn campaigns_insert_and_retrieve() {
    new_test_ext().execute_with(|| {
        let campaign = make_campaign(1u64);
        Campaigns::<Test>::insert([2u8; 32], campaign.clone());
        let stored = Campaigns::<Test>::get([2u8; 32]).expect("campaign must exist");
        assert_eq!(stored, campaign);
    });
}

// ---- InboxRecords (DoubleMap) -------------------------------------------

#[test]
fn inbox_records_insert_and_retrieve() {
    new_test_ext().execute_with(|| {
        let wallet = 10u64;
        let record = make_inbox_record(1u64);
        InboxRecords::<Test>::insert(wallet, [3u8; 32], record.clone());
        let stored = InboxRecords::<Test>::get(wallet, [3u8; 32]).expect("record must exist");
        assert_eq!(stored, record);
    });
}

#[test]
fn inbox_records_different_wallets_isolated() {
    new_test_ext().execute_with(|| {
        let record = make_inbox_record(1u64);
        InboxRecords::<Test>::insert(10u64, [3u8; 32], record);
        assert!(InboxRecords::<Test>::get(11u64, [3u8; 32]).is_none());
    });
}

// ---- ValueQuery defaults ------------------------------------------------

#[test]
fn wallet_inbox_count_defaults_to_zero() {
    new_test_ext().execute_with(|| {
        assert_eq!(WalletInboxCount::<Test>::get(42u64), 0u32);
    });
}

#[test]
fn total_deliveries_defaults_to_zero() {
    new_test_ext().execute_with(|| {
        assert_eq!(TotalDeliveries::<Test>::get(), 0u64);
    });
}

#[test]
fn active_campaign_count_defaults_to_zero() {
    new_test_ext().execute_with(|| {
        assert_eq!(ActiveCampaignCount::<Test>::get(), 0u64);
    });
}

#[test]
fn total_staked_defaults_to_zero() {
    new_test_ext().execute_with(|| {
        assert_eq!(TotalStaked::<Test>::get(), 0u128);
    });
}

#[test]
fn current_epoch_defaults_to_zero() {
    new_test_ext().execute_with(|| {
        assert_eq!(CurrentEpoch::<Test>::get(), 0u64);
    });
}

#[test]
fn developer_stakes_defaults_to_zero_for_unknown_developer() {
    new_test_ext().execute_with(|| {
        assert_eq!(DeveloperStakes::<Test>::get(99u64), 0u128);
    });
}

// ---- WalletCategoryHistory ----------------------------------------------

#[test]
fn wallet_category_history_store_and_retrieve() {
    new_test_ext().execute_with(|| {
        let wallet = 5u64;
        let history: BoundedVec<u8, frame_support::traits::ConstU32<8>> =
            BoundedVec::try_from(vec![0x01u8, 0x02u8, 0x03u8]).unwrap();
        WalletCategoryHistory::<Test>::insert(wallet, history.clone());
        let stored = WalletCategoryHistory::<Test>::get(wallet);
        assert_eq!(stored, history);
    });
}

#[test]
fn wallet_category_history_defaults_to_empty() {
    new_test_ext().execute_with(|| {
        let history = WalletCategoryHistory::<Test>::get(99u64);
        assert!(history.is_empty());
    });
}

// ---- Epoch tracking -----------------------------------------------------

#[test]
fn epoch_values_can_be_updated() {
    new_test_ext().execute_with(|| {
        CurrentEpoch::<Test>::put(5u64);
        EpochStartBlock::<Test>::put(1500u64);
        assert_eq!(CurrentEpoch::<Test>::get(), 5u64);
        assert_eq!(EpochStartBlock::<Test>::get(), 1500u64);
    });
}

// ---- Staking ------------------------------------------------------------

#[test]
fn developer_stakes_can_be_set_and_retrieved() {
    new_test_ext().execute_with(|| {
        let dev = 7u64;
        DeveloperStakes::<Test>::insert(dev, 5_000_000_000_000u128);
        assert_eq!(DeveloperStakes::<Test>::get(dev), 5_000_000_000_000u128);
    });
}

#[test]
fn total_staked_can_be_updated() {
    new_test_ext().execute_with(|| {
        TotalStaked::<Test>::put(100_000_000_000_000u128);
        assert_eq!(TotalStaked::<Test>::get(), 100_000_000_000_000u128);
    });
}

// ================================================================
// INTEGRATION TESTS — extrinsic dispatch
// ================================================================

const DEV: AccountId = 1u64;
const USER: AccountId = 2u64;
const STAKE: u128 = pallet_awarizon_types::RIZ; // 1 RIZ = mock threshold

fn setup_verified_developer(dev: AccountId) {
    assert_ok!(AwarizonState::register_developer(RuntimeOrigin::signed(dev)));
    assert_ok!(AwarizonState::stake_riz(RuntimeOrigin::signed(dev), STAKE));
}

fn setup_manifest(dev: AccountId, hash: [u8; 32]) {
    let uri = BoundedVec::truncate_from(b"ipfs://test".to_vec());
    assert_ok!(AwarizonState::register_manifest(
        RuntimeOrigin::signed(dev),
        hash,
        AppCategory::Gaming,
        uri,
    ));
}

fn setup_campaign(dev: AccountId, campaign_id: [u8; 32], manifest_hash: [u8; 32]) {
    assert_ok!(AwarizonState::create_campaign(
        RuntimeOrigin::signed(dev),
        campaign_id,
        manifest_hash,
        empty_targeting(),
        1u32,
        1000u64,
    ));
}

// ---- register_developer -------------------------------------------------

#[test]
fn register_developer_works() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonState::register_developer(RuntimeOrigin::signed(DEV)));
        let profile = DeveloperProfiles::<Test>::get(DEV).expect("profile must exist");
        assert_eq!(profile.account, DEV);
        assert_eq!(profile.status, DeveloperStatus::Unverified);
        assert_eq!(profile.staked_riz, 0u128);
    });
}

#[test]
fn register_developer_fails_if_duplicate() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonState::register_developer(RuntimeOrigin::signed(DEV)));
        assert_noop!(
            AwarizonState::register_developer(RuntimeOrigin::signed(DEV)),
            Error::<Test>::DeveloperAlreadyRegistered
        );
    });
}

// ---- stake_riz ----------------------------------------------------------

#[test]
fn stake_riz_auto_verifies_at_threshold() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonState::register_developer(RuntimeOrigin::signed(DEV)));
        assert_ok!(AwarizonState::stake_riz(RuntimeOrigin::signed(DEV), STAKE));
        let profile = DeveloperProfiles::<Test>::get(DEV).expect("profile must exist");
        assert_eq!(profile.status, DeveloperStatus::Verified);
        assert_eq!(profile.staked_riz, STAKE);
        assert_eq!(DeveloperStakes::<Test>::get(DEV), STAKE);
        assert_eq!(TotalStaked::<Test>::get(), STAKE);
    });
}

#[test]
fn stake_riz_fails_if_not_registered() {
    new_test_ext().execute_with(|| {
        assert_noop!(
            AwarizonState::stake_riz(RuntimeOrigin::signed(DEV), STAKE),
            Error::<Test>::DeveloperNotFound
        );
    });
}

// ---- register_manifest --------------------------------------------------

#[test]
fn register_manifest_works() {
    new_test_ext().execute_with(|| {
        let hash = [10u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, hash);
        assert!(AppManifests::<Test>::get(hash).is_some());
        assert_eq!(DeveloperManifests::<Test>::get(DEV).len(), 1);
    });
}

#[test]
fn register_manifest_fails_if_not_verified() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonState::register_developer(RuntimeOrigin::signed(DEV)));
        let uri = BoundedVec::truncate_from(b"ipfs://test".to_vec());
        assert_noop!(
            AwarizonState::register_manifest(
                RuntimeOrigin::signed(DEV),
                [10u8; 32],
                AppCategory::Gaming,
                uri,
            ),
            Error::<Test>::DeveloperNotVerified
        );
    });
}

#[test]
fn register_manifest_fails_if_duplicate() {
    new_test_ext().execute_with(|| {
        let hash = [10u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, hash);
        let uri = BoundedVec::truncate_from(b"ipfs://test".to_vec());
        assert_noop!(
            AwarizonState::register_manifest(
                RuntimeOrigin::signed(DEV),
                hash,
                AppCategory::Gaming,
                uri,
            ),
            Error::<Test>::ManifestAlreadyRegistered
        );
    });
}

// ---- create_campaign ----------------------------------------------------

#[test]
fn create_campaign_works() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let campaign = Campaigns::<Test>::get(campaign_id).expect("campaign must exist");
        assert_eq!(campaign.developer, DEV);
        assert_eq!(campaign.status, CampaignStatus::Active);
        assert_eq!(ActiveCampaignCount::<Test>::get(), 1u64);
        assert_eq!(DeveloperProfiles::<Test>::get(DEV).unwrap().total_campaigns, 1u32);
    });
}

#[test]
fn create_campaign_fails_if_not_verified() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonState::register_developer(RuntimeOrigin::signed(DEV)));
        assert_noop!(
            AwarizonState::create_campaign(
                RuntimeOrigin::signed(DEV),
                [20u8; 32],
                [10u8; 32],
                empty_targeting(),
                1u32,
                1000u64,
            ),
            Error::<Test>::DeveloperNotVerified
        );
    });
}

// ---- deliver_to_inbox ---------------------------------------------------

#[test]
fn deliver_to_inbox_works() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let record_id = deliver(USER, campaign_id);
        let record = InboxRecords::<Test>::get(USER, record_id).expect("record must exist");
        assert_eq!(record.status, InboxRecordStatus::Delivered);
        assert_eq!(WalletInboxCount::<Test>::get(USER), 1u32);
        assert_eq!(TotalDeliveries::<Test>::get(), 1u64);
    });
}

#[test]
fn deliver_to_inbox_fails_if_campaign_terminated() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        assert_ok!(AwarizonState::terminate_campaign(
            RuntimeOrigin::signed(DEV),
            campaign_id,
        ));
        assert_noop!(
            AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(DEV), USER, campaign_id),
            Error::<Test>::CampaignNotActive
        );
    });
}

// ---- terminate_campaign -------------------------------------------------

#[test]
fn terminate_campaign_works() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        assert_ok!(AwarizonState::terminate_campaign(
            RuntimeOrigin::signed(DEV),
            campaign_id,
        ));
        let campaign = Campaigns::<Test>::get(campaign_id).expect("campaign must exist");
        assert_eq!(campaign.status, CampaignStatus::Terminated);
        assert_eq!(ActiveCampaignCount::<Test>::get(), 0u64);
    });
}

#[test]
fn terminate_campaign_fails_if_unauthorized() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        assert_noop!(
            AwarizonState::terminate_campaign(RuntimeOrigin::signed(USER), campaign_id),
            Error::<Test>::Unauthorized
        );
    });
}

// ---- dismiss_inbox_record -----------------------------------------------

#[test]
fn dismiss_inbox_record_works() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let record_id = deliver(USER, campaign_id);
        assert_ok!(AwarizonState::dismiss_inbox_record(
            RuntimeOrigin::signed(USER),
            record_id,
        ));
        // Dismissed records leave state immediately; the count drops exactly once.
        assert!(InboxRecords::<Test>::get(USER, record_id).is_none());
        assert_eq!(WalletInboxCount::<Test>::get(USER), 0u32);
    });
}

#[test]
fn dismiss_inbox_record_fails_if_already_engaged() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let record_id = deliver(USER, campaign_id);
        attest(USER, record_id);
        assert_noop!(
            AwarizonState::dismiss_inbox_record(RuntimeOrigin::signed(USER), record_id),
            Error::<Test>::InvalidRecordStatus
        );
    });
}

// ---- attest_engagement --------------------------------------------------

#[test]
fn submit_engagement_works() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let record_id = deliver(USER, campaign_id);
        attest(USER, record_id);
        let record = InboxRecords::<Test>::get(USER, record_id).expect("record must exist");
        assert_eq!(record.status, InboxRecordStatus::Engaged);
        assert!(record.engaged_at.is_some());
        assert_eq!(DailyEngagementCount::<Test>::get(USER), 1u32);
    });
}

#[test]
fn submit_engagement_fails_invalid_session() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let record_id = deliver(USER, campaign_id);
        assert_noop!(
            AwarizonState::attest_engagement(
                RuntimeOrigin::signed(DEV),
                USER,
                record_id,
                0u32, // session too short
                pallet_awarizon_types::MIN_INTERACTIONS,
            ),
            Error::<Test>::EngagementInvalid
        );
    });
}

#[test]
fn submit_engagement_fails_if_already_engaged() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let record_id = deliver(USER, campaign_id);
        attest(USER, record_id);
        assert_noop!(
            AwarizonState::attest_engagement(
                RuntimeOrigin::signed(DEV),
                USER,
                record_id,
                pallet_awarizon_types::MIN_SESSION_SECONDS,
                pallet_awarizon_types::MIN_INTERACTIONS,
            ),
            Error::<Test>::EngagementInvalid
        );
    });
}

// ================================================================
// PHASE 4 INTEGRATION TESTS
// ================================================================

// ---- claim_reward -------------------------------------------------------

fn setup_engaged_record(
    dev: AccountId,
    user: AccountId,
    manifest_hash: [u8; 32],
    campaign_id: [u8; 32],
    record_id: [u8; 32],
) -> [u8; 32] {
    setup_verified_developer(dev);
    setup_manifest(dev, manifest_hash);
    setup_campaign(dev, campaign_id, manifest_hash);
    let rid = deliver(user, campaign_id);
    attest(user, rid);
    let _ = record_id;
    rid
}

#[test]
fn claim_reward_works_gaming_category() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        let record_id = [30u8; 32];
        let record_id = setup_engaged_record(DEV, USER, manifest_hash, campaign_id, record_id);
        let balance_before = pallet_balances::Pallet::<Test>::free_balance(USER);
        assert_ok!(AwarizonState::claim_reward(RuntimeOrigin::signed(USER), record_id));
        let balance_after = pallet_balances::Pallet::<Test>::free_balance(USER);
        // Gaming category → 1.5 RIZ
        assert_eq!(balance_after - balance_before, pallet_awarizon_types::REWARD_DEFI_GAMING);
        // Claimed records leave the inbox.
        assert!(InboxRecords::<Test>::get(USER, record_id).is_none());
        assert_eq!(WalletInboxCount::<Test>::get(USER), 0u32);
    });
}

#[test]
fn claim_reward_fails_if_not_engaged() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let record_id = deliver(USER, campaign_id);
        // Record is Delivered, not Engaged
        assert_noop!(
            AwarizonState::claim_reward(RuntimeOrigin::signed(USER), record_id),
            Error::<Test>::EngagementInvalid
        );
    });
}

#[test]
fn claim_reward_fails_if_already_claimed() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        let record_id = [30u8; 32];
        let record_id = setup_engaged_record(DEV, USER, manifest_hash, campaign_id, record_id);
        assert_ok!(AwarizonState::claim_reward(RuntimeOrigin::signed(USER), record_id));
        assert_noop!(
            AwarizonState::claim_reward(RuntimeOrigin::signed(USER), record_id),
            Error::<Test>::InboxRecordNotFound
        );
    });
}

// ---- update_wallet_index ------------------------------------------------

#[test]
fn update_wallet_index_increments_total_wallets_once() {
    new_test_ext().execute_with(|| {
        let history: BoundedVec<u8, frame_support::traits::ConstU32<8>> =
            BoundedVec::try_from(vec![0x01u8]).unwrap();
        assert_ok!(AwarizonState::update_wallet_index(
            RuntimeOrigin::signed(USER),
            history.clone(),
            1u8,
        ));
        assert_eq!(TotalWallets::<Test>::get(), 1u64);
        assert_eq!(WalletIndexed::<Test>::get(USER), Some(1u64));
        assert_eq!(WalletRegionCode::<Test>::get(USER), Some(1u8));
        // Second call — TotalWallets must not increment again, opt-in block kept
        frame_system::Pallet::<Test>::set_block_number(50);
        assert_ok!(AwarizonState::update_wallet_index(
            RuntimeOrigin::signed(USER),
            history,
            2u8,
        ));
        assert_eq!(WalletIndexed::<Test>::get(USER), Some(1u64));
        assert_eq!(TotalWallets::<Test>::get(), 1u64);
    });
}

#[test]
fn update_wallet_index_multiple_unique_wallets() {
    new_test_ext().execute_with(|| {
        let history: BoundedVec<u8, frame_support::traits::ConstU32<8>> = BoundedVec::new();
        assert_ok!(AwarizonState::update_wallet_index(
            RuntimeOrigin::signed(DEV),
            history.clone(), 0u8,
        ));
        assert_ok!(AwarizonState::update_wallet_index(
            RuntimeOrigin::signed(USER),
            history, 0u8,
        ));
        assert_eq!(TotalWallets::<Test>::get(), 2u64);
    });
}

// ---- advance_epoch -------------------------------------------------------

#[test]
fn advance_epoch_fails_before_epoch_length() {
    new_test_ext().execute_with(|| {
        frame_system::Pallet::<Test>::set_block_number(0u64);
        EpochStartBlock::<Test>::put(0u64);
        assert_noop!(
            AwarizonState::advance_epoch(RuntimeOrigin::signed(DEV)),
            Error::<Test>::EpochNotReady
        );
    });
}

#[test]
fn advance_epoch_works_after_epoch_length() {
    new_test_ext().execute_with(|| {
        let epoch_len = pallet_awarizon_types::EPOCH_LENGTH_BLOCKS as u64;
        frame_system::Pallet::<Test>::set_block_number(epoch_len);
        EpochStartBlock::<Test>::put(0u64);
        assert_ok!(AwarizonState::advance_epoch(RuntimeOrigin::signed(DEV)));
        assert_eq!(CurrentEpoch::<Test>::get(), 1u64);
        assert_eq!(EpochStartBlock::<Test>::get(), epoch_len);
    });
}

#[test]
fn advance_epoch_increments_sequentially() {
    new_test_ext().execute_with(|| {
        let epoch_len = pallet_awarizon_types::EPOCH_LENGTH_BLOCKS as u64;
        frame_system::Pallet::<Test>::set_block_number(epoch_len);
        EpochStartBlock::<Test>::put(0u64);
        assert_ok!(AwarizonState::advance_epoch(RuntimeOrigin::signed(DEV)));
        frame_system::Pallet::<Test>::set_block_number(epoch_len * 2);
        assert_ok!(AwarizonState::advance_epoch(RuntimeOrigin::signed(DEV)));
        assert_eq!(CurrentEpoch::<Test>::get(), 2u64);
    });
}

// ---- expire_campaign -----------------------------------------------------

#[test]
fn expire_campaign_fails_before_expiry() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        // Campaign expires_at = 1 + 28_800; current block = 1
        assert_noop!(
            AwarizonState::expire_campaign(RuntimeOrigin::signed(USER), campaign_id),
            Error::<Test>::NotExpiredYet
        );
    });
}

#[test]
fn expire_campaign_works_after_expiry() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        let epoch_len = pallet_awarizon_types::EPOCH_LENGTH_BLOCKS as u64;
        frame_system::Pallet::<Test>::set_block_number(1 + epoch_len);
        assert_ok!(AwarizonState::expire_campaign(RuntimeOrigin::signed(USER), campaign_id));
        let campaign = Campaigns::<Test>::get(campaign_id).expect("campaign must exist");
        assert_eq!(campaign.status, CampaignStatus::Expired);
    });
}

#[test]
fn expire_campaign_decrements_active_count() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        setup_campaign(DEV, campaign_id, manifest_hash);
        assert_eq!(ActiveCampaignCount::<Test>::get(), 1u64);
        let epoch_len = pallet_awarizon_types::EPOCH_LENGTH_BLOCKS as u64;
        frame_system::Pallet::<Test>::set_block_number(1 + epoch_len);
        assert_ok!(AwarizonState::expire_campaign(RuntimeOrigin::signed(USER), campaign_id));
        assert_eq!(ActiveCampaignCount::<Test>::get(), 0u64);
    });
}

// ---- reset_daily_engagement ----------------------------------------------

#[test]
fn reset_daily_engagement_works_first_time() {
    new_test_ext().execute_with(|| {
        DailyEngagementCount::<Test>::insert(USER, 5u32);
        assert_ok!(AwarizonState::reset_daily_engagement(RuntimeOrigin::signed(USER)));
        assert_eq!(DailyEngagementCount::<Test>::get(USER), 0u32);
        assert!(LastEngagementResetBlock::<Test>::get(USER).is_some());
    });
}

#[test]
fn reset_daily_engagement_fails_too_soon() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonState::reset_daily_engagement(RuntimeOrigin::signed(USER)));
        // Immediately call again — not a full day elapsed
        assert_noop!(
            AwarizonState::reset_daily_engagement(RuntimeOrigin::signed(USER)),
            Error::<Test>::ResetNotReady
        );
    });
}

// ---- fee burning --------------------------------------------------------

#[test]
fn create_campaign_burns_20_percent_of_storage_fee() {
    new_test_ext().execute_with(|| {
        let manifest_hash = [10u8; 32];
        let campaign_id = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, manifest_hash);
        let storage_fee: u128 = pallet_awarizon_types::BASE_STORAGE_RATE_PLANCK_PER_BYTE_PER_EPOCH
            .saturating_mul(pallet_awarizon_types::MANIFEST_STORAGE_BYTES as u128)
            .saturating_mul(1u128); // duration_days = 1
        let burn_amount = storage_fee / 5;
        let remaining = storage_fee - burn_amount;
        setup_campaign(DEV, campaign_id, manifest_hash);
        assert_eq!(InboxStateReserveBalance::<Test>::get(), remaining);
    });
}

// ================================================================
// DELIVERY, HOOKS, STAKE LIFECYCLE
// ================================================================

use frame_support::traits::{Hooks, ReservableCurrency};
use frame_support::weights::Weight;

const RIZ: u128 = pallet_awarizon_types::RIZ;
const FEE: u128 = pallet_awarizon_types::DEFAULT_DELIVERY_FEE_PER_WALLET;

/// Opt a wallet into targeting with no categories and region 0.
fn index_wallet(wallet: AccountId) {
    assert_ok!(AwarizonState::update_wallet_index(
        RuntimeOrigin::signed(wallet),
        BoundedVec::new(),
        0u8,
    ));
}

/// Opt `wallet` in and deliver `campaign_id` to it from DEV. Returns the record id.
fn deliver(wallet: AccountId, campaign_id: [u8; 32]) -> [u8; 32] {
    if WalletIndexed::<Test>::get(wallet).is_none() {
        index_wallet(wallet);
    }
    assert_ok!(AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(DEV), wallet, campaign_id));
    AwarizonState::record_id_for(&campaign_id, &wallet)
}

fn setup_all(campaign_id: [u8; 32]) {
    setup_verified_developer(DEV);
    setup_manifest(DEV, [10u8; 32]);
    setup_campaign(DEV, campaign_id, [10u8; 32]);
}

fn run_idle() {
    let n = System::block_number();
    AwarizonState::on_idle(n, Weight::from_parts(u64::MAX / 4, u64::MAX / 4));
}

fn go_to(n: u64) {
    System::set_block_number(n);
    AwarizonState::on_initialize(n);
}

#[test]
fn deliver_to_inbox_rejects_other_developers() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        index_wallet(USER);
        setup_verified_developer(3);
        assert_noop!(
            AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(3), USER, cid),
            Error::<Test>::Unauthorized
        );
        // Not a developer at all.
        assert_noop!(
            AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(4), USER, cid),
            Error::<Test>::DeveloperNotFound
        );
    });
}

#[test]
fn deliver_to_inbox_requires_opt_in_and_charges_fee() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        assert_noop!(
            AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(DEV), USER, cid),
            Error::<Test>::WalletNotTargeted
        );
        index_wallet(USER);
        let before = Balances::free_balance(DEV);
        assert_ok!(AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(DEV), USER, cid));
        assert_eq!(before - Balances::free_balance(DEV), FEE);
        assert_noop!(
            AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(DEV), USER, cid),
            Error::<Test>::AlreadyDeliveredToWallet
        );
        assert_noop!(
            AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(DEV), DEV, cid),
            Error::<Test>::SelfEngagement
        );
    });
}

#[test]
fn deliver_to_inbox_enforces_targeting_from_chain_state() {
    new_test_ext().execute_with(|| {
        let cid = [21u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, [10u8; 32]);
        let mut t = empty_targeting();
        t.riz_balance_min = Some(2_000_000 * RIZ); // more than USER holds
        assert_ok!(AwarizonState::create_campaign(
            RuntimeOrigin::signed(DEV), cid, [10u8; 32], t, 1, 100
        ));
        index_wallet(USER);
        assert_noop!(
            AwarizonState::deliver_to_inbox(RuntimeOrigin::signed(DEV), USER, cid),
            Error::<Test>::WalletNotTargeted
        );
    });
}

#[test]
fn wallet_age_is_measured_from_opt_in() {
    new_test_ext().execute_with(|| {
        index_wallet(USER);
        let mut t = empty_targeting();
        t.wallet_age_min = Some(2);
        let day = pallet_awarizon_types::EPOCH_LENGTH_BLOCKS as u64;
        assert!(!AwarizonState::wallet_matches_targeting(&USER, 1, &t, 1 + day));
        assert!(AwarizonState::wallet_matches_targeting(&USER, 1, &t, 1 + 2 * day));
        t.wallet_age_max = Some(3);
        assert!(!AwarizonState::wallet_matches_targeting(&USER, 1, &t, 1 + 4 * day));
    });
}

#[test]
fn developer_cannot_engage_with_own_campaign() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        // Even a record planted directly for the developer cannot be engaged or claimed.
        let rid = AwarizonState::record_id_for(&cid, &DEV);
        let mut rec = make_inbox_record(DEV);
        rec.record_id = rid;
        InboxRecords::<Test>::insert(DEV, rid, rec);
        assert_noop!(
            AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), DEV, rid, 999, 999),
            Error::<Test>::SelfEngagement
        );
    });
}

#[test]
fn create_campaign_reports_specific_errors() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        assert_noop!(
            AwarizonState::create_campaign(
                RuntimeOrigin::signed(DEV), cid, [10u8; 32], empty_targeting(), 1, 10
            ),
            Error::<Test>::CampaignAlreadyExists
        );
        assert_noop!(
            AwarizonState::create_campaign(
                RuntimeOrigin::signed(DEV), [21u8; 32], [10u8; 32], empty_targeting(), 0, 10
            ),
            Error::<Test>::InvalidDuration
        );
        assert_noop!(
            AwarizonState::create_campaign(
                RuntimeOrigin::signed(DEV), [21u8; 32], [10u8; 32], empty_targeting(), 1, 0
            ),
            Error::<Test>::InvalidDeliveryCap
        );
    });
}

#[test]
fn trigger_delivery_escrows_delivers_in_on_idle_and_refunds() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, [10u8; 32]);
        // Cap 2 deliveries, 3 opted-in wallets.
        assert_ok!(AwarizonState::create_campaign(
            RuntimeOrigin::signed(DEV), cid, [10u8; 32], empty_targeting(), 1, 2
        ));
        for w in [USER, 3, 4] {
            index_wallet(w);
        }
        let reserved_before = Balances::reserved_balance(DEV);
        assert_ok!(AwarizonState::trigger_campaign_delivery(RuntimeOrigin::signed(DEV), cid));
        assert_eq!(Balances::reserved_balance(DEV) - reserved_before, 2 * FEE);
        assert_noop!(
            AwarizonState::trigger_campaign_delivery(RuntimeOrigin::signed(DEV), cid),
            Error::<Test>::DeliveryAlreadyTriggered
        );

        run_idle();
        let c = Campaigns::<Test>::get(cid).unwrap();
        assert_eq!(c.current_deliveries, 2);
        assert!(DeliveryJobs::<Test>::get(cid).is_none());
        // Both escrowed fees were spent (burned); stake untouched.
        assert_eq!(Balances::reserved_balance(DEV), reserved_before);
        let delivered = [USER, 3, 4]
            .iter()
            .filter(|w| InboxRecords::<Test>::get(**w, AwarizonState::record_id_for(&cid, w)).is_some())
            .count();
        assert_eq!(delivered, 2);
    });
}

#[test]
fn delivery_refunds_unused_escrow_when_fewer_wallets_match() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_verified_developer(DEV);
        setup_manifest(DEV, [10u8; 32]);
        let mut t = empty_targeting();
        t.region_codes = BoundedVec::try_from(vec![7u8]).unwrap();
        assert_ok!(AwarizonState::create_campaign(
            RuntimeOrigin::signed(DEV), cid, [10u8; 32], t, 1, 100
        ));
        index_wallet(USER); // region 0: no match
        assert_ok!(AwarizonState::update_wallet_index(
            RuntimeOrigin::signed(3), BoundedVec::new(), 7u8
        ));
        let reserved_before = Balances::reserved_balance(DEV);
        let free_before = Balances::free_balance(DEV);
        assert_ok!(AwarizonState::trigger_campaign_delivery(RuntimeOrigin::signed(DEV), cid));
        run_idle();
        assert_eq!(Campaigns::<Test>::get(cid).unwrap().current_deliveries, 1);
        assert_eq!(Balances::reserved_balance(DEV), reserved_before);
        // Only the one delivery was paid for.
        assert_eq!(free_before - Balances::free_balance(DEV), FEE);
    });
}

#[test]
fn terminate_campaign_refunds_pending_escrow() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        index_wallet(USER);
        let free_before = Balances::free_balance(DEV);
        assert_ok!(AwarizonState::trigger_campaign_delivery(RuntimeOrigin::signed(DEV), cid));
        assert!(Balances::free_balance(DEV) < free_before);
        assert_ok!(AwarizonState::terminate_campaign(RuntimeOrigin::signed(DEV), cid));
        assert_eq!(Balances::free_balance(DEV), free_before);
        assert!(DeliveryJobs::<Test>::get(cid).is_none());
    });
}

#[test]
fn campaign_expires_in_on_initialize_and_is_cleaned_up() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        deliver(USER, cid);
        let expires_at = Campaigns::<Test>::get(cid).unwrap().expires_at;
        assert_eq!(ActiveCampaignCount::<Test>::get(), 1);
        go_to(expires_at);
        assert_eq!(Campaigns::<Test>::get(cid).unwrap().status, CampaignStatus::Expired);
        assert_eq!(ActiveCampaignCount::<Test>::get(), 0);
        assert_eq!(DeveloperActiveCampaigns::<Test>::get(DEV), 0);
        run_idle();
        assert!(Campaigns::<Test>::get(cid).is_none());
        assert!(DeliveredTo::<Test>::get(cid, USER).is_none());
        assert!(DeveloperCampaigns::<Test>::get(DEV).is_empty());
        // The wallet's record survives until the inbox TTL.
        assert!(InboxRecords::<Test>::get(USER, AwarizonState::record_id_for(&cid, &USER)).is_some());
    });
}

#[test]
fn epoch_advances_in_on_initialize() {
    new_test_ext().execute_with(|| {
        let len = pallet_awarizon_types::EPOCH_LENGTH_BLOCKS as u64;
        go_to(len - 1);
        assert_eq!(CurrentEpoch::<Test>::get(), 0);
        go_to(len);
        assert_eq!(CurrentEpoch::<Test>::get(), 1);
        assert_eq!(EpochStartBlock::<Test>::get(), len);
    });
}

#[test]
fn old_inbox_records_are_pruned_whatever_their_status() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid = deliver(USER, cid); // stays Delivered: never acted on
        assert_eq!(WalletInboxCount::<Test>::get(USER), 1);
        let ttl = pallet_awarizon_types::INBOX_PRUNING_THRESHOLD_BLOCKS as u64;
        System::set_block_number(1 + ttl - 1);
        run_idle();
        assert!(InboxRecords::<Test>::get(USER, rid).is_some());
        System::set_block_number(1 + ttl);
        run_idle();
        assert!(InboxRecords::<Test>::get(USER, rid).is_none());
        assert_eq!(WalletInboxCount::<Test>::get(USER), 0);
    });
}

#[test]
fn unstake_below_threshold_needs_campaigns_ended_and_unbonds() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        assert_noop!(
            AwarizonState::unstake_riz(RuntimeOrigin::signed(DEV), STAKE),
            Error::<Test>::ActiveCampaignsExist
        );
        assert_ok!(AwarizonState::terminate_campaign(RuntimeOrigin::signed(DEV), cid));
        assert_ok!(AwarizonState::unstake_riz(RuntimeOrigin::signed(DEV), STAKE));
        assert_eq!(DeveloperProfiles::<Test>::get(DEV).unwrap().status, DeveloperStatus::Unverified);
        assert_eq!(TotalStaked::<Test>::get(), 0);
        // Still reserved during unbonding.
        assert_eq!(Balances::reserved_balance(DEV), STAKE);
        assert_noop!(
            AwarizonState::withdraw_unbonded(RuntimeOrigin::signed(DEV)),
            Error::<Test>::UnbondingNotFinished
        );
        System::set_block_number(1 + pallet_awarizon_types::DEVELOPER_UNBONDING_BLOCKS as u64);
        assert_ok!(AwarizonState::withdraw_unbonded(RuntimeOrigin::signed(DEV)));
        assert_eq!(Balances::reserved_balance(DEV), 0);
        // Unverified developers can't create campaigns.
        assert_noop!(
            AwarizonState::create_campaign(
                RuntimeOrigin::signed(DEV), [22u8; 32], [10u8; 32], empty_targeting(), 1, 10
            ),
            Error::<Test>::DeveloperNotVerified
        );
    });
}

#[test]
fn suspend_developer_slashes_and_ends_campaigns() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        assert_noop!(
            AwarizonState::suspend_developer(RuntimeOrigin::signed(USER), DEV, STAKE / 2),
            sp_runtime::DispatchError::BadOrigin
        );
        let issuance = Balances::total_issuance();
        assert_ok!(AwarizonState::suspend_developer(RuntimeOrigin::root(), DEV, STAKE / 2));
        let p = DeveloperProfiles::<Test>::get(DEV).unwrap();
        assert_eq!(p.status, DeveloperStatus::Suspended);
        assert_eq!(p.violation_count, 1);
        assert_eq!(p.staked_riz, STAKE / 2);
        assert_eq!(issuance - Balances::total_issuance(), STAKE / 2);
        assert_eq!(Campaigns::<Test>::get(cid).unwrap().status, CampaignStatus::Terminated);
        assert_noop!(
            AwarizonState::unstake_riz(RuntimeOrigin::signed(DEV), 1),
            Error::<Test>::DeveloperSuspended
        );
        assert_ok!(AwarizonState::reinstate_developer(RuntimeOrigin::root(), DEV));
        // Half the stake is below the 1 RIZ mock threshold.
        assert_eq!(DeveloperProfiles::<Test>::get(DEV).unwrap().status, DeveloperStatus::Unverified);
    });
}

#[test]
fn deregister_manifest_only_when_unused() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        assert_noop!(
            AwarizonState::deregister_manifest(RuntimeOrigin::signed(DEV), [10u8; 32]),
            Error::<Test>::ManifestInUse
        );
        assert_ok!(AwarizonState::terminate_campaign(RuntimeOrigin::signed(DEV), cid));
        assert_ok!(AwarizonState::deregister_manifest(RuntimeOrigin::signed(DEV), [10u8; 32]));
        assert!(AppManifests::<Test>::get([10u8; 32]).is_none());
        assert!(DeveloperManifests::<Test>::get(DEV).is_empty());
    });
}

#[test]
fn clear_wallet_index_opts_out() {
    new_test_ext().execute_with(|| {
        index_wallet(USER);
        assert_eq!(TotalWallets::<Test>::get(), 1);
        assert_ok!(AwarizonState::clear_wallet_index(RuntimeOrigin::signed(USER)));
        assert_eq!(TotalWallets::<Test>::get(), 0);
        assert!(WalletIndexed::<Test>::get(USER).is_none());
        assert!(WalletRegionCode::<Test>::get(USER).is_none());
    });
}

#[test]
fn update_wallet_index_rejects_unknown_categories() {
    new_test_ext().execute_with(|| {
        assert_noop!(
            AwarizonState::update_wallet_index(
                RuntimeOrigin::signed(USER),
                BoundedVec::try_from(vec![0xEEu8]).unwrap(),
                0
            ),
            Error::<Test>::InvalidCategory
        );
    });
}

#[test]
fn set_delivery_fee_is_root_only() {
    new_test_ext().execute_with(|| {
        assert_noop!(
            AwarizonState::set_delivery_fee(RuntimeOrigin::signed(DEV), 0),
            sp_runtime::DispatchError::BadOrigin
        );
        assert_ok!(AwarizonState::set_delivery_fee(RuntimeOrigin::root(), 5));
        assert_eq!(DeliveryFeePerWallet::<Test>::get(), 5);
    });
}

#[test]
fn stake_reserve_is_separate_from_escrow() {
    new_test_ext().execute_with(|| {
        setup_verified_developer(DEV);
        assert_eq!(Balances::reserved_balance(DEV), STAKE);
        assert!(<Balances as ReservableCurrency<u64>>::can_reserve(&DEV, STAKE));
    });
}

/// Fund DEV's campaign for one more reward (if needed) and attest `user`'s engagement as DEV.
fn attest(user: AccountId, record_id: [u8; 32]) {
    let rec = InboxRecords::<Test>::get(user, record_id).expect("record exists");
    let reward = AwarizonState::reward_for(&rec.category);
    if CampaignRewards::<Test>::get(rec.campaign_id).remaining < reward {
        assert_ok!(AwarizonState::fund_campaign_rewards(
            RuntimeOrigin::signed(DEV),
            rec.campaign_id,
            reward,
        ));
    }
    assert_ok!(AwarizonState::attest_engagement(
        RuntimeOrigin::signed(DEV),
        user,
        record_id,
        pallet_awarizon_types::MIN_SESSION_SECONDS,
        pallet_awarizon_types::MIN_INTERACTIONS,
    ));
}

const ATTESTER: AccountId = 5;

#[test]
fn only_developer_or_its_attester_can_attest() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid = deliver(USER, cid);
        assert_ok!(AwarizonState::fund_campaign_rewards(RuntimeOrigin::signed(DEV), cid, 10 * RIZ));
        let args = (pallet_awarizon_types::MIN_SESSION_SECONDS, pallet_awarizon_types::MIN_INTERACTIONS);
        // The wallet can't vouch for itself, nor can a stranger.
        assert_noop!(
            AwarizonState::attest_engagement(RuntimeOrigin::signed(USER), USER, rid, args.0, args.1),
            Error::<Test>::NotAttester
        );
        assert_noop!(
            AwarizonState::attest_engagement(RuntimeOrigin::signed(ATTESTER), USER, rid, args.0, args.1),
            Error::<Test>::NotAttester
        );
        assert_ok!(AwarizonState::set_attester(RuntimeOrigin::signed(DEV), Some(ATTESTER)));
        assert_ok!(AwarizonState::attest_engagement(
            RuntimeOrigin::signed(ATTESTER),
            USER,
            rid,
            args.0,
            args.1
        ));
        assert_eq!(InboxRecords::<Test>::get(USER, rid).unwrap().status, InboxRecordStatus::Engaged);
    });
}

#[test]
fn attestation_needs_budget_and_claims_are_paid_by_the_developer() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid = deliver(USER, cid);
        let reward = AwarizonState::reward_for(&InboxRecords::<Test>::get(USER, rid).unwrap().category);
        assert_noop!(
            AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), USER, rid, 999, 999),
            Error::<Test>::RewardBudgetExhausted
        );
        let reserved0 = Balances::reserved_balance(DEV);
        assert_ok!(AwarizonState::fund_campaign_rewards(RuntimeOrigin::signed(DEV), cid, reward));
        assert_eq!(Balances::reserved_balance(DEV), reserved0 + reward);
        assert_ok!(AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), USER, rid, 999, 999));
        assert_eq!(
            CampaignRewards::<Test>::get(cid),
            RewardBudget { remaining: 0, owed: reward, ..Default::default() }
        );

        let pool_before = Balances::free_balance(999);
        let user_before = Balances::free_balance(USER);
        assert_ok!(AwarizonState::claim_reward(RuntimeOrigin::signed(USER), rid));
        assert_eq!(Balances::free_balance(USER) - user_before, reward);
        assert_eq!(Balances::reserved_balance(DEV), reserved0);
        assert_eq!(Balances::free_balance(999), pool_before, "protocol pool pays nothing");
        assert!(!CampaignRewards::<Test>::contains_key(cid));
    });
}

#[test]
fn unallocated_budget_is_refunded_when_campaign_ends_but_owed_stays_claimable() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid = deliver(USER, cid);
        let reward = AwarizonState::reward_for(&InboxRecords::<Test>::get(USER, rid).unwrap().category);
        let reserved0 = Balances::reserved_balance(DEV);
        assert_ok!(AwarizonState::fund_campaign_rewards(RuntimeOrigin::signed(DEV), cid, 10 * reward));
        assert_ok!(AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), USER, rid, 999, 999));
        assert_ok!(AwarizonState::terminate_campaign(RuntimeOrigin::signed(DEV), cid));
        // 9 rewards' worth refunded; one stays reserved for the attested engagement.
        assert_eq!(Balances::reserved_balance(DEV), reserved0 + reward);
        assert_ok!(AwarizonState::claim_reward(RuntimeOrigin::signed(USER), rid));
        assert_eq!(Balances::reserved_balance(DEV), reserved0);
    });
}

#[test]
fn pruned_unclaimed_engagement_returns_its_reward() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid = deliver(USER, cid);
        let reserved0 = Balances::reserved_balance(DEV);
        attest(USER, rid);
        assert_ok!(AwarizonState::terminate_campaign(RuntimeOrigin::signed(DEV), cid));
        System::set_block_number(1 + pallet_awarizon_types::INBOX_PRUNING_THRESHOLD_BLOCKS as u64);
        run_idle();
        assert!(InboxRecords::<Test>::get(USER, rid).is_none());
        assert_eq!(Balances::reserved_balance(DEV), reserved0);
        assert!(!CampaignRewards::<Test>::contains_key(cid));
    });
}

const POOL: AccountId = 999;

#[test]
fn only_governance_can_sponsor_and_grants_are_bounded_by_the_pool() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        assert_ok!(AwarizonState::request_sponsorship(RuntimeOrigin::signed(DEV), cid, 500 * RIZ));
        assert_eq!(SponsorshipRequests::<Test>::get(cid), Some(500 * RIZ));
        assert_noop!(
            AwarizonState::sponsor_campaign(RuntimeOrigin::signed(DEV), cid, 500 * RIZ),
            sp_runtime::DispatchError::BadOrigin
        );
        assert_noop!(
            AwarizonState::sponsor_campaign(
                RuntimeOrigin::root(),
                cid,
                pallet_awarizon_types::MAX_SPONSORSHIP_PER_GRANT + 1
            ),
            Error::<Test>::SponsorshipTooLarge
        );
        // The pool holds 1M RIZ (+ storage fees): two 1M grants can't both fit.
        let pool = Balances::free_balance(POOL);
        assert_ok!(AwarizonState::sponsor_campaign(RuntimeOrigin::root(), cid, pool - 10 * RIZ));
        assert_eq!(SponsorshipRequests::<Test>::get(cid), None);
        assert_noop!(
            AwarizonState::sponsor_campaign(RuntimeOrigin::root(), cid, 10 * RIZ),
            Error::<Test>::SponsorshipTooLarge
        );
    });
}

#[test]
fn sponsored_rewards_are_paid_by_the_pool_before_the_developer_budget() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid1 = deliver(USER, cid);
        let rid2 = deliver(3, cid);
        let reward = AwarizonState::reward_for(&InboxRecords::<Test>::get(USER, rid1).unwrap().category);
        assert_ok!(AwarizonState::sponsor_campaign(RuntimeOrigin::root(), cid, reward));
        assert_ok!(AwarizonState::fund_campaign_rewards(RuntimeOrigin::signed(DEV), cid, reward));
        let dev_reserved = Balances::reserved_balance(DEV);
        let pool_before = Balances::free_balance(POOL);

        assert_ok!(AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), USER, rid1, 999, 999));
        assert!(PoolFundedRecords::<Test>::contains_key(rid1));
        assert_ok!(AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), 3, rid2, 999, 999));
        assert!(!PoolFundedRecords::<Test>::contains_key(rid2));

        assert_ok!(AwarizonState::claim_reward(RuntimeOrigin::signed(USER), rid1));
        assert_eq!(pool_before - Balances::free_balance(POOL), reward);
        assert_eq!(Balances::reserved_balance(DEV), dev_reserved);
        assert_ok!(AwarizonState::claim_reward(RuntimeOrigin::signed(3), rid2));
        assert_eq!(Balances::reserved_balance(DEV), dev_reserved - reward);
        assert_eq!(CommittedSponsorship::<Test>::get(), 0);
        assert!(!CampaignRewards::<Test>::contains_key(cid));
    });
}

#[test]
fn unused_and_revoked_assistance_returns_to_the_pool() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid = deliver(USER, cid);
        let reward = AwarizonState::reward_for(&InboxRecords::<Test>::get(USER, rid).unwrap().category);
        assert_ok!(AwarizonState::sponsor_campaign(RuntimeOrigin::root(), cid, 10 * reward));
        assert_ok!(AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), USER, rid, 999, 999));
        assert_ok!(AwarizonState::revoke_sponsorship(RuntimeOrigin::root(), cid));
        // Only the earned reward stays committed, and it's still claimable.
        assert_eq!(CommittedSponsorship::<Test>::get(), reward);
        let rid3 = deliver(3, cid);
        assert_noop!(
            AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), 3, rid3, 999, 999),
            Error::<Test>::RewardBudgetExhausted
        );
        assert_ok!(AwarizonState::terminate_campaign(RuntimeOrigin::signed(DEV), cid));
        assert_ok!(AwarizonState::claim_reward(RuntimeOrigin::signed(USER), rid));
        assert_eq!(CommittedSponsorship::<Test>::get(), 0);
    });
}

#[test]
fn pruned_pool_funded_engagement_is_uncommitted() {
    new_test_ext().execute_with(|| {
        let cid = [20u8; 32];
        setup_all(cid);
        let rid = deliver(USER, cid);
        let reward = AwarizonState::reward_for(&InboxRecords::<Test>::get(USER, rid).unwrap().category);
        assert_ok!(AwarizonState::sponsor_campaign(RuntimeOrigin::root(), cid, 3 * reward));
        assert_ok!(AwarizonState::attest_engagement(RuntimeOrigin::signed(DEV), USER, rid, 999, 999));
        assert_ok!(AwarizonState::terminate_campaign(RuntimeOrigin::signed(DEV), cid));
        assert_eq!(CommittedSponsorship::<Test>::get(), reward);
        System::set_block_number(1 + pallet_awarizon_types::INBOX_PRUNING_THRESHOLD_BLOCKS as u64);
        run_idle();
        assert_eq!(CommittedSponsorship::<Test>::get(), 0);
        assert!(!PoolFundedRecords::<Test>::contains_key(rid));
        assert!(!CampaignRewards::<Test>::contains_key(cid));
    });
}
