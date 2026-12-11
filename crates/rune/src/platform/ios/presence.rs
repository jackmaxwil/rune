//! iOS user presence: [`crate::Tx::request_user_presence`] answered by LocalAuthentication's
//! `LAContext` (Face ID, Touch ID, or the device passcode).
//!
//! Policy choice and `LAError` translation compile on every target so host unit tests check them
//! without a device.

#![cfg_attr(target_os = "ios", allow(unsafe_code))]

use crate::user_presence::UserPresenceError;

/// `LAErrorDomain`; an error from any other domain is reported as [`UserPresenceError::Failed`].
pub(crate) const LA_ERROR_DOMAIN: &str = "com.apple.LocalAuthentication";

/// `LAPolicyDeviceOwnerAuthenticationWithBiometrics` (`1`).
pub(crate) const POLICY_BIOMETRICS: isize = 1;
/// `LAPolicyDeviceOwnerAuthentication` (`2`): biometrics with the passcode as fallback.
pub(crate) const POLICY_OWNER: isize = 2;

/// `LAError` codes from `LAPublicDefines.h`.
pub(crate) mod codes {
    pub(crate) const USER_CANCEL: isize = -2;
    pub(crate) const USER_FALLBACK: isize = -3;
    pub(crate) const SYSTEM_CANCEL: isize = -4;
    pub(crate) const PASSCODE_NOT_SET: isize = -5;
    pub(crate) const BIOMETRY_NOT_AVAILABLE: isize = -6;
    pub(crate) const BIOMETRY_NOT_ENROLLED: isize = -7;
    pub(crate) const BIOMETRY_LOCKOUT: isize = -8;
    pub(crate) const APP_CANCEL: isize = -9;
    pub(crate) const COMPANION_NOT_AVAILABLE: isize = -11;
}

/// The `LAPolicy` for a request: the passcode may stand in for biometrics only when allowed.
pub(crate) const fn policy(allow_device_credential: bool) -> isize {
    if allow_device_credential {
        POLICY_OWNER
    } else {
        POLICY_BIOMETRICS
    }
}

/// Translates a failed evaluation's `NSError`. `code` is `None` when the error is not in
/// [`LA_ERROR_DOMAIN`]; `LAErrorAuthenticationFailed`, `LAErrorNotInteractive` and every code
/// not named here are [`UserPresenceError::Failed`] with the system's own description.
pub(crate) fn la_error(code: Option<isize>, description: String) -> UserPresenceError {
    use codes::*;
    match code {
        Some(USER_CANCEL | USER_FALLBACK | SYSTEM_CANCEL | APP_CANCEL) => {
            UserPresenceError::Cancelled
        }
        Some(PASSCODE_NOT_SET | BIOMETRY_NOT_ENROLLED) => UserPresenceError::NotEnrolled,
        Some(BIOMETRY_NOT_AVAILABLE | COMPANION_NOT_AVAILABLE) => UserPresenceError::Unavailable,
        Some(BIOMETRY_LOCKOUT) => UserPresenceError::LockedOut,
        _ => UserPresenceError::Failed(description),
    }
}

#[cfg(target_os = "ios")]
mod la {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::Arc;

    use block2::RcBlock;
    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;

    use super::{LA_ERROR_DOMAIN, la_error, policy};
    use crate::platform::ios::display_link::WakeSlot;
    use crate::platform::ios::view::deliver_user_presence;
    use crate::platform::main_queue;
    use crate::user_presence::{UserPresenceError, UserPresenceOptions};

    #[link(name = "LocalAuthentication", kind = "framework")]
    unsafe extern "C" {}

    /// Starts evaluating `options` for request `id` and returns the `LAContext`, whose answer
    /// reaches [`deliver_user_presence`] on the main queue. The caller keeps the context alive
    /// until then: LocalAuthentication cancels an evaluation whose context is released.
    ///
    /// `options` passed [`UserPresenceOptions::validate`], so the reason is non-empty and has no
    /// NUL (`evaluatePolicy:` raises `NSInvalidArgumentException` on an empty reason).
    pub(in crate::platform::ios) fn evaluate(
        slot: Arc<WakeSlot>,
        id: u64,
        options: &UserPresenceOptions,
    ) -> Result<Retained<AnyObject>, UserPresenceError> {
        let Some(class) = AnyClass::get(c"LAContext") else {
            return Err(UserPresenceError::Unavailable);
        };
        // SAFETY: `+[LAContext new]` takes no arguments and returns an owned context or nil.
        let ctx: Option<Retained<AnyObject>> = unsafe { msg_send![class, new] };
        let Some(ctx) = ctx else {
            return Err(UserPresenceError::Failed(
                "LAContext could not be created".into(),
            ));
        };
        let reply = RcBlock::new(move |ok: Bool, error: *mut AnyObject| {
            let caught = catch_unwind(AssertUnwindSafe(|| {
                let result = if ok.as_bool() {
                    Ok(())
                } else {
                    // SAFETY: LocalAuthentication passes nil or an `NSError` valid for this call.
                    Err(unsafe { error_of(error) })
                };
                let slot = Arc::clone(&slot);
                main_queue::on_main(move || {
                    // SAFETY: `on_main` runs this closure on UIKit's main thread.
                    unsafe { deliver_user_presence(slot, id, result) };
                });
            }));
            if caught.is_err() {
                eprintln!("rune: user presence reply panicked");
            }
        });
        let reason = NSString::from_str(options.reason.trim());
        // SAFETY: `localizedCancelTitle` and `localizedFallbackTitle` are `copy` `NSString`
        // properties; `evaluatePolicy:localizedReason:reply:` takes an `NSInteger` policy, a
        // non-empty `NSString`, and copies `reply`, which captures only `Send` values
        // (`Arc<WakeSlot>`, `u64`) because LocalAuthentication calls it on a private queue.
        unsafe {
            if let Some(cancel) = options.effective_cancel() {
                let _: () = msg_send![&*ctx, setLocalizedCancelTitle: &*NSString::from_str(cancel)];
            }
            if !options.allow_device_credential {
                // An empty title hides "Enter Password": a biometric-only request has no passcode.
                let _: () = msg_send![&*ctx, setLocalizedFallbackTitle: &*NSString::from_str("")];
            }
            let _: () = msg_send![
                &*ctx,
                evaluatePolicy: policy(options.allow_device_credential),
                localizedReason: &*reason,
                reply: &*reply
            ];
        }
        Ok(ctx)
    }

    /// Ends `ctx`'s evaluation; its reply then answers `LAErrorAppCancel`.
    pub(in crate::platform::ios) fn invalidate(ctx: &AnyObject) {
        // SAFETY: `ctx` is a live `LAContext`; `invalidate` takes no arguments.
        let _: () = unsafe { msg_send![ctx, invalidate] };
    }

    /// # Safety
    /// `error` is null or a live `NSError`.
    unsafe fn error_of(error: *mut AnyObject) -> UserPresenceError {
        // SAFETY: caller guarantees `error` is null or a live `NSError`.
        let Some(error) = (unsafe { error.as_ref() }) else {
            return UserPresenceError::Failed("the system refused without an error".into());
        };
        // SAFETY: `domain` and `localizedDescription` return non-null `NSString`s; `code` is an
        // `NSInteger`. `NSError` is immutable, so reading it off the main thread is sound.
        let (domain, code, what) = unsafe {
            let domain: Retained<NSString> = msg_send![error, domain];
            let code: isize = msg_send![error, code];
            let what: Retained<NSString> = msg_send![error, localizedDescription];
            (domain, code, what)
        };
        la_error(
            (domain.to_string() == LA_ERROR_DOMAIN).then_some(code),
            what.to_string(),
        )
    }
}

#[cfg(target_os = "ios")]
pub(in crate::platform::ios) use la::{evaluate, invalidate};
