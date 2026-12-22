//! Host-side unit tests for iOS `LAContext` policy choice and `LAError` translation.

use super::presence::{POLICY_BIOMETRICS, POLICY_OWNER, codes, la_error, policy};
use crate::UserPresenceError;

#[test]
fn the_passcode_may_stand_in_only_when_the_request_allows_it() {
    assert_eq!(policy(true), POLICY_OWNER);
    assert_eq!(policy(false), POLICY_BIOMETRICS);
}

#[test]
fn every_la_error_code_maps_to_what_the_user_did() {
    let why = || "described".to_owned();
    for code in [
        codes::USER_CANCEL,
        codes::USER_FALLBACK,
        codes::SYSTEM_CANCEL,
        codes::APP_CANCEL,
    ] {
        assert_eq!(
            la_error(Some(code), why()),
            UserPresenceError::Cancelled,
            "code {code}"
        );
    }
    for code in [codes::PASSCODE_NOT_SET, codes::BIOMETRY_NOT_ENROLLED] {
        assert_eq!(
            la_error(Some(code), why()),
            UserPresenceError::NotEnrolled,
            "code {code}"
        );
    }
    for code in [
        codes::BIOMETRY_NOT_AVAILABLE,
        codes::COMPANION_NOT_AVAILABLE,
    ] {
        assert_eq!(
            la_error(Some(code), why()),
            UserPresenceError::Unavailable,
            "code {code}"
        );
    }
    assert_eq!(
        la_error(Some(codes::BIOMETRY_LOCKOUT), why()),
        UserPresenceError::LockedOut
    );
}

#[test]
fn a_failed_face_and_an_unknown_error_fail_with_the_systems_words() {
    // `LAErrorAuthenticationFailed` (-1), `LAErrorInvalidContext` (-10), `LAErrorNotInteractive`
    // (-1004), and a code no SDK defines yet.
    for code in [-1, -10, -1004, -99] {
        assert_eq!(
            la_error(Some(code), "Face not recognized".into()),
            UserPresenceError::Failed("Face not recognized".into()),
            "code {code}"
        );
    }
}

#[test]
fn a_cancel_code_from_another_domain_is_not_a_cancel() {
    assert_eq!(
        la_error(None, "NSCocoaErrorDomain 3072".into()),
        UserPresenceError::Failed("NSCocoaErrorDomain 3072".into())
    );
}
