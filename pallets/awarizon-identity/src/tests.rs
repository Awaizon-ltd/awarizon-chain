use super::pallet::*;
use crate::mock::*;
use frame_support::{assert_noop, assert_ok};
use pallet_awarizon_types::REPUTATION_BASE_IDENTITY;

// ---- register_identity --------------------------------------------------

#[test]
fn register_identity_works() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            Some(b"harry".to_vec()),
            Some(b"Harry J".to_vec()),
            None,
            None,
            None,
        ));

        let record = IdentityRecords::<Test>::get(1).expect("record must exist");
        assert_eq!(record.riz_name.as_ref().map(|v| v.as_slice()), Some(b"harry" as &[u8]));
        assert_eq!(record.reputation_score, REPUTATION_BASE_IDENTITY);
        assert!(!record.verified);

        let owner = RizNameRegistry::<Test>::get(
            frame_support::BoundedVec::<u8, frame_support::traits::ConstU32<32>>::try_from(
                b"harry".to_vec(),
            )
            .unwrap(),
        );
        assert_eq!(owner, Some(1u64));

        assert_eq!(TotalIdentities::<Test>::get(), 1);
    });
}

#[test]
fn register_identity_without_name_works() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(2),
            None,
            None,
            None,
            None,
            None,
        ));
        let record = IdentityRecords::<Test>::get(2).expect("record must exist");
        assert!(record.riz_name.is_none());
    });
}

#[test]
fn duplicate_name_fails() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            Some(b"alice".to_vec()),
            None, None, None, None,
        ));
        assert_noop!(
            AwarizonIdentity::register_identity(
                RuntimeOrigin::signed(2),
                Some(b"alice".to_vec()),
                None, None, None, None,
            ),
            Error::<Test>::NameAlreadyTaken
        );
    });
}

#[test]
fn identity_already_registered_fails() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            None, None, None, None, None,
        ));
        assert_noop!(
            AwarizonIdentity::register_identity(
                RuntimeOrigin::signed(1),
                None, None, None, None, None,
            ),
            Error::<Test>::IdentityAlreadyRegistered
        );
    });
}

// ---- name validation ----------------------------------------------------

#[test]
fn invalid_name_rejected() {
    new_test_ext().execute_with(|| {
        // Too short (< 3 chars)
        assert_noop!(
            AwarizonIdentity::register_identity(
                RuntimeOrigin::signed(1),
                Some(b"ab".to_vec()),
                None, None, None, None,
            ),
            Error::<Test>::NameTooShort
        );

        // Invalid character
        assert_noop!(
            AwarizonIdentity::register_identity(
                RuntimeOrigin::signed(1),
                Some(b"alice!".to_vec()),
                None, None, None, None,
            ),
            Error::<Test>::NameInvalidCharacters
        );

        // Leading hyphen
        assert_noop!(
            AwarizonIdentity::register_identity(
                RuntimeOrigin::signed(1),
                Some(b"-alice".to_vec()),
                None, None, None, None,
            ),
            Error::<Test>::NameInvalidFormat
        );

        // Trailing hyphen
        assert_noop!(
            AwarizonIdentity::register_identity(
                RuntimeOrigin::signed(1),
                Some(b"alice-".to_vec()),
                None, None, None, None,
            ),
            Error::<Test>::NameInvalidFormat
        );

        // Uppercase
        assert_noop!(
            AwarizonIdentity::register_identity(
                RuntimeOrigin::signed(1),
                Some(b"Alice".to_vec()),
                None, None, None, None,
            ),
            Error::<Test>::NameInvalidCharacters
        );
    });
}

#[test]
fn valid_name_formats() {
    new_test_ext().execute_with(|| {
        // "alice" - valid
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            Some(b"alice".to_vec()),
            None, None, None, None,
        ));
        // "alice123" - valid
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(2),
            Some(b"alice123".to_vec()),
            None, None, None, None,
        ));
        // "alice-bob" - valid
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(3),
            Some(b"alice-bob".to_vec()),
            None, None, None, None,
        ));
        // "a1b" - minimum 3 chars
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(4),
            Some(b"a1b".to_vec()),
            None, None, None, None,
        ));
    });
}

// ---- update_identity ----------------------------------------------------

#[test]
fn update_identity_works() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            None, None, None, None, None,
        ));
        assert_ok!(AwarizonIdentity::update_identity(
            RuntimeOrigin::signed(1),
            Some(b"Harry Jefferson".to_vec()),
            Some(b"Building Awarizon".to_vec()),
            None,
            None,
        ));
        let record = IdentityRecords::<Test>::get(1).unwrap();
        assert_eq!(record.display_name.as_ref().map(|v| v.as_slice()), Some(b"Harry Jefferson" as &[u8]));
        assert_eq!(record.bio.as_ref().map(|v| v.as_slice()), Some(b"Building Awarizon" as &[u8]));
    });
}

#[test]
fn update_identity_without_registration_fails() {
    new_test_ext().execute_with(|| {
        assert_noop!(
            AwarizonIdentity::update_identity(
                RuntimeOrigin::signed(99),
                Some(b"Name".to_vec()),
                None, None, None,
            ),
            Error::<Test>::IdentityNotFound
        );
    });
}

// ---- reputation ---------------------------------------------------------

#[test]
fn reputation_starts_at_base() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            None, None, None, None, None,
        ));
        let record = IdentityRecords::<Test>::get(1).unwrap();
        assert_eq!(record.reputation_score, REPUTATION_BASE_IDENTITY);
    });
}

#[test]
fn recalculate_reputation_works() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            None, None, None, None, None,
        ));
        assert_ok!(AwarizonIdentity::recalculate_reputation(
            RuntimeOrigin::signed(2),
            1u64,
        ));
        let record = IdentityRecords::<Test>::get(1).unwrap();
        assert_eq!(record.reputation_score, REPUTATION_BASE_IDENTITY);
    });
}

// ---- transfer_name ------------------------------------------------------

#[test]
fn transfer_name_works() {
    new_test_ext().execute_with(|| {
        // Account 1 registers "alice"
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            Some(b"alice".to_vec()),
            None, None, None, None,
        ));
        // Account 2 registers without a name
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(2),
            None, None, None, None, None,
        ));
        // Transfer "alice" from 1 to 2
        assert_ok!(AwarizonIdentity::transfer_name(RuntimeOrigin::signed(1), 2u64));

        let rec1 = IdentityRecords::<Test>::get(1).unwrap();
        let rec2 = IdentityRecords::<Test>::get(2).unwrap();
        assert!(rec1.riz_name.is_none());
        assert_eq!(rec2.riz_name.as_ref().map(|v| v.as_slice()), Some(b"alice" as &[u8]));

        let bounded = frame_support::BoundedVec::<u8, frame_support::traits::ConstU32<32>>::try_from(
            b"alice".to_vec(),
        ).unwrap();
        assert_eq!(RizNameRegistry::<Test>::get(bounded), Some(2u64));
    });
}

#[test]
fn transfer_name_to_account_with_name_fails() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            Some(b"alice".to_vec()),
            None, None, None, None,
        ));
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(2),
            Some(b"bob".to_vec()),
            None, None, None, None,
        ));
        assert_noop!(
            AwarizonIdentity::transfer_name(RuntimeOrigin::signed(1), 2u64),
            Error::<Test>::TransferTargetHasName
        );
    });
}

// ---- set_verified -------------------------------------------------------

#[test]
fn set_verified_sudo_works() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            None, None, None, None, None,
        ));
        assert_ok!(AwarizonIdentity::set_verified(RuntimeOrigin::root(), 1u64, true));
        let record = IdentityRecords::<Test>::get(1).unwrap();
        assert!(record.verified);
    });
}

#[test]
fn set_verified_non_sudo_fails() {
    new_test_ext().execute_with(|| {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(1),
            None, None, None, None, None,
        ));
        assert_noop!(
            AwarizonIdentity::set_verified(RuntimeOrigin::signed(2), 1u64, true),
            sp_runtime::DispatchError::BadOrigin
        );
    });
}

// ---- deposits and validation ------------------------------------------------

mod deposits {
    use crate::mock::*;
    use crate::{Error, IdentityRecords, NameDeposits, RizNameRegistry};
    use frame_support::{assert_noop, assert_ok};

    fn register(who: u64, name: Option<&str>) {
        assert_ok!(AwarizonIdentity::register_identity(
            RuntimeOrigin::signed(who),
            name.map(|n| n.as_bytes().to_vec()),
            None,
            None,
            None,
            None,
        ));
    }

    #[test]
    fn short_names_cost_more_and_deposits_are_reserved() {
        new_test_ext().execute_with(|| {
            register(1, Some("abc")); // 3 chars: 1_000 << 5
            assert_eq!(NameDeposits::<Test>::get(1), 32_000);
            assert_eq!(Balances::reserved_balance(1), 100 + 32_000);
            register(2, Some("longname")); // 8 chars: base
            assert_eq!(Balances::reserved_balance(2), 100 + 1_000);
            register(3, None);
            assert_eq!(Balances::reserved_balance(3), 100);
        });
    }

    #[test]
    fn over_long_fields_are_rejected_not_blanked() {
        new_test_ext().execute_with(|| {
            assert_noop!(
                AwarizonIdentity::register_identity(
                    RuntimeOrigin::signed(1),
                    None,
                    Some(vec![b'x'; 65]),
                    None,
                    None,
                    None,
                ),
                Error::<Test>::FieldTooLong
            );
            register(1, None);
            assert_noop!(
                AwarizonIdentity::update_identity(
                    RuntimeOrigin::signed(1),
                    None,
                    Some(vec![b'x'; 257]),
                    None,
                    None,
                ),
                Error::<Test>::FieldTooLong
            );
        });
    }

    #[test]
    fn name_transfer_needs_target_identity_and_moves_deposit() {
        new_test_ext().execute_with(|| {
            register(1, Some("alice"));
            assert_noop!(
                AwarizonIdentity::transfer_name(RuntimeOrigin::signed(1), 2),
                Error::<Test>::TransferTargetHasNoIdentity
            );
            register(2, None);
            let deposit = NameDeposits::<Test>::get(1);
            assert_ok!(AwarizonIdentity::transfer_name(RuntimeOrigin::signed(1), 2));
            assert_eq!(Balances::reserved_balance(1), 100);
            assert_eq!(Balances::reserved_balance(2), 100 + deposit);
            assert_eq!(NameDeposits::<Test>::get(2), deposit);
        });
    }

    #[test]
    fn release_name_and_clear_identity_refund_deposits() {
        new_test_ext().execute_with(|| {
            register(1, Some("alice"));
            assert_ok!(AwarizonIdentity::release_name(RuntimeOrigin::signed(1)));
            assert_eq!(Balances::reserved_balance(1), 100);
            assert!(RizNameRegistry::<Test>::iter().next().is_none());
            assert_ok!(AwarizonIdentity::clear_identity(RuntimeOrigin::signed(1)));
            assert_eq!(Balances::reserved_balance(1), 0);
            assert!(IdentityRecords::<Test>::get(1).is_none());
        });
    }
}
