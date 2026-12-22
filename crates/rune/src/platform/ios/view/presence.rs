//! Starts and answers a view's user-presence requests ([`crate::platform::ios::presence`]).

#![allow(unsafe_code)]

use std::sync::Arc;

use rune_objc::{AnyObject, Retained};

use super::{ViewInner, cell_ptr, step_view_retained};
use crate::platform::ios::display_link::WakeSlot;
use crate::platform::ios::machine::Event;
use crate::platform::ios::presence;
use crate::platform::main_queue;
use crate::{UserPresenceOptions, UserPresenceResult};

/// Shows the system's prompt for the request `asked`, if any, keeping its context until it
/// answers.
///
/// # Safety
/// Must run on UIKit's main thread with `cell.inner` unborrowed.
pub(super) unsafe fn ask(view: &Retained<AnyObject>, asked: Option<(u64, UserPresenceOptions)>) {
    let Some((id, options)) = asked else {
        return;
    };
    // SAFETY: `view` is a strongly retained live `RuneView` on the main thread.
    let cell = unsafe { cell_ptr(&**view) };
    if cell.is_null() {
        return;
    }
    // SAFETY: `cell` stays alive while `view` is retained on the main thread.
    let slot = Arc::clone(unsafe { &(*cell).slot });
    match presence::evaluate(Arc::clone(&slot), id, &options) {
        Ok(ctx) => {
            // SAFETY: `cell` remains owned by `view` on the main thread.
            if let Ok(mut guard) = (unsafe { (*cell).inner.try_borrow_mut() })
                && let Some(inner) = guard.as_mut()
                && !inner.state.destroyed
            {
                inner.active_presence = Some((id, ctx));
            } else {
                presence::invalidate(&ctx);
            }
        }
        // SAFETY: main thread, and `cell.inner` is unborrowed.
        Err(err) => unsafe { deliver_user_presence(slot, id, Err(err)) },
    }
}

/// Ends the open evaluation when the view is torn down.
pub(super) fn end(inner: &mut ViewInner) {
    if let Some((_, ctx)) = inner.active_presence.take() {
        presence::invalidate(&ctx);
    }
}

/// Answers user-presence request `id` and wakes the view so its callback runs next frame.
///
/// # Safety
/// Must run on UIKit's main thread.
pub(in crate::platform::ios) unsafe fn deliver_user_presence(
    slot: Arc<WakeSlot>,
    id: u64,
    result: UserPresenceResult,
) {
    let Some(view) = slot.upgrade() else {
        return;
    };
    // SAFETY: `view` is a strongly retained live `RuneView` on the main thread.
    let cell = unsafe { cell_ptr(&view) };
    if cell.is_null() {
        return;
    }
    {
        // SAFETY: `cell` stays alive while `view` is retained on the main thread.
        let Ok(mut guard) = (unsafe { (*cell).inner.try_borrow_mut() }) else {
            // Busy under a nested UIKit run loop: retry once it unwinds, since a dropped answer
            // would leave the app waiting on a prompt that is gone.
            main_queue::on_main(move || {
                // SAFETY: `on_main` runs this closure on UIKit's main thread.
                unsafe { deliver_user_presence(slot, id, result) };
            });
            return;
        };
        let Some(inner) = guard.as_mut() else {
            return;
        };
        if inner.active_presence.as_ref().is_some_and(|(p, _)| *p == id) {
            inner.active_presence = None;
        }
        inner.app.answer_user_presence(id, result);
    }
    // SAFETY: `view` is strongly retained on the main thread and `cell.inner` is unborrowed.
    unsafe { step_view_retained(&view, Event::Wake) };
}
