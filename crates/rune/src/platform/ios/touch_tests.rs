use crate::TouchPhase;
use super::touch::*;

#[test]
fn phase_from_raw_maps_uikit_touch_phases() {
    assert_eq!(phase_from_raw(UI_TOUCH_PHASE_BEGAN), Some(TouchPhase::Started));
    assert_eq!(phase_from_raw(UI_TOUCH_PHASE_MOVED), Some(TouchPhase::Moved));
    assert_eq!(phase_from_raw(UI_TOUCH_PHASE_STATIONARY), None);
    assert_eq!(phase_from_raw(UI_TOUCH_PHASE_ENDED), Some(TouchPhase::Ended));
    assert_eq!(phase_from_raw(UI_TOUCH_PHASE_CANCELLED), Some(TouchPhase::Cancelled));
    assert_eq!(phase_from_raw(5), None);
    assert_eq!(phase_from_raw(-1), None);
}

#[test]
fn sanitize_point_and_timestamp_guard_non_finite_values() {
    assert_eq!(sanitize_point(120.5, 340.25), Some((120.5, 340.25)));
    assert_eq!(sanitize_point(-10.0, 5.0), Some((-10.0, 5.0)));
    assert_eq!(sanitize_point(f32::NAN, 10.0), None);
    assert_eq!(sanitize_point(10.0, f32::INFINITY), None);

    assert_eq!(sanitize_timestamp(1234.5), 1234.5);
    assert_eq!(sanitize_timestamp(0.0), 0.0);
    assert_eq!(sanitize_timestamp(-1.0), 0.0);
    assert_eq!(sanitize_timestamp(f64::NAN), 0.0);
    assert_eq!(sanitize_timestamp(f64::INFINITY), 0.0);
}

#[test]
fn touch_tracker_filters_stray_events_and_cancels_active_contacts() {
    let mut tracker = TouchTracker::default();

    // Stray move/end for an unknown touch are ignored.
    assert!(!tracker.record(1, TouchPhase::Moved));
    assert!(!tracker.record(1, TouchPhase::Ended));
    assert_eq!(tracker.active_count(), 0);

    // Normal start -> move -> end sequence.
    assert!(tracker.record(1, TouchPhase::Started));
    assert!(!tracker.record(1, TouchPhase::Started), "duplicate start ignored");
    assert!(tracker.record(1, TouchPhase::Moved));
    assert_eq!(tracker.active_count(), 1);
    assert!(tracker.record(1, TouchPhase::Ended));
    assert!(!tracker.record(1, TouchPhase::Ended), "duplicate end ignored");
    assert_eq!(tracker.active_count(), 0);

    // Multi-touch cancel_all drains every live contact cleanly.
    assert!(tracker.record(10, TouchPhase::Started));
    assert!(tracker.record(20, TouchPhase::Started));
    assert_eq!(tracker.active_count(), 2);
    assert_eq!(tracker.cancel_all(), vec![10, 20]);
    assert_eq!(tracker.active_count(), 0);
    assert!(tracker.cancel_all().is_empty());
}

#[test]
fn touch_tracker_caps_simultaneous_touches() {
    let mut tracker = TouchTracker::default();
    for id in 1..=(MAX_ACTIVE_TOUCHES as u64) {
        assert!(tracker.record(id, TouchPhase::Started));
    }
    assert!(!tracker.record(999, TouchPhase::Started));
    assert_eq!(tracker.active_count(), MAX_ACTIVE_TOUCHES);
}

#[test]
fn touch_id_preserves_pointer_bits() {
    assert_eq!(touch_id_from_ptr(0x1_0040_2200), 0x1_0040_2200);
}

#[test]
fn a_tap_under_zoom_lands_on_the_row_under_the_finger() {
    use crate::{Cx, El, Env, Runtime, col, el};
    // Rows 40 view points tall at zoom 1.5 on a 3x screen: row 1 spans UIKit y 60 to 120.
    fn view(hit: &Vec<usize>, cx: &mut Cx<Vec<usize>>) -> El {
        let _ = hit;
        cx.zoom(1.5);
        col().children((0..6).map(|i| el().key(format!("row{i}")).size(160.0, 40.0).on_press(move |hit: &mut Vec<usize>| hit.push(i))))
    }
    let mut rt = Runtime::new(Vec::new(), view, (240.0, 360.0), Env::new(false, 3.0));
    rt.frame(0.0);
    deliver(&mut rt, 1, TouchPhase::Started, 75.0, 90.0, 0.0);
    deliver(&mut rt, 1, TouchPhase::Ended, 75.0, 90.0, 0.05);
    rt.frame(0.1);
    assert_eq!(rt.state, vec![1], "a tap at UIKit y 90 is row 1 (view y 60), not row 2 (view y 90)");
}
