use frame_support::{construct_runtime, derive_impl, parameter_types, traits::ConstU32};
use sp_runtime::BuildStorage;

pub type Block = frame_system::mocking::MockBlock<Test>;

construct_runtime!(
    pub enum Test {
        System: frame_system,
        Balances: pallet_balances,
        AwarizonState: crate,
    }
);

#[derive_impl(frame_system::config_preludes::TestDefaultConfig)]
impl frame_system::Config for Test {
    type Block = Block;
    type AccountData = pallet_balances::AccountData<u128>;
}

parameter_types! {
    pub const ExistentialDeposit: u128 = 1;
    pub const VerificationStakeThreshold: u128 = pallet_awarizon_types::RIZ; // 1 RIZ for testing
    pub const InboxStateReserveAccountId: u64 = 999u64;
}

impl pallet_balances::Config for Test {
    type MaxLocks = ConstU32<50>;
    type MaxReserves = ();
    type ReserveIdentifier = [u8; 8];
    type Balance = u128;
    type RuntimeEvent = RuntimeEvent;
    type DustRemoval = ();
    type ExistentialDeposit = ExistentialDeposit;
    type AccountStore = System;
    type WeightInfo = ();
    type FreezeIdentifier = ();
    type MaxFreezes = ConstU32<0>;
    type RuntimeHoldReason = RuntimeHoldReason;
    type RuntimeFreezeReason = RuntimeFreezeReason;
    type DoneSlashHandler = ();
}

impl crate::Config for Test {
    type RuntimeEvent = RuntimeEvent;
    type Currency = Balances;
    type VerificationStakeThreshold = VerificationStakeThreshold;
    type InboxStateReserveAccount = InboxStateReserveAccountId;
    type ForceOrigin = frame_system::EnsureRoot<u64>;
    type RewardDistributor = ();
}

pub fn new_test_ext() -> sp_io::TestExternalities {
    let mut t = frame_system::GenesisConfig::<Test>::default()
        .build_storage()
        .unwrap();
    pallet_balances::GenesisConfig::<Test> {
        balances: vec![
            (1u64, 1_000_000 * pallet_awarizon_types::RIZ),
            (2u64, 1_000_000 * pallet_awarizon_types::RIZ),
            (3u64, 1_000_000 * pallet_awarizon_types::RIZ),
            (4u64, 1_000_000 * pallet_awarizon_types::RIZ),
            (5u64, 1_000_000 * pallet_awarizon_types::RIZ),
            (999u64, 1_000_000 * pallet_awarizon_types::RIZ), // engagement pool: covers reward payouts
        ],
        ..Default::default()
    }
    .assimilate_storage(&mut t)
    .unwrap();
    let mut ext: sp_io::TestExternalities = t.into();
    // Events are only recorded from block 1.
    ext.execute_with(|| System::set_block_number(1));
    ext
}
