// SPDX-License-Identifier: MPL-2.0
use super::*;

fn state(zoom: f32, selected: bool) -> ViewState {
    ViewState {
        zoom,
        selected,
        actual_zoom: Some(2.5),
    }
}

#[test]
fn back_fits_then_clears_then_leaves() {
    for (zoom, selected, action) in [
        (3., true, Some(ViewAction::Fit)),
        (3., false, Some(ViewAction::Fit)),
        (1.02, true, Some(ViewAction::Fit)),
        (1., true, Some(ViewAction::ClearSelection)),
        (0.8, true, Some(ViewAction::ClearSelection)),
        (1.005, false, None),
        (0.8, false, None),
    ] {
        assert_eq!(state(zoom, selected).back(), action, "{zoom} {selected}");
    }
}

#[test]
fn a_predicted_zoom_stays_within_the_key_limits() {
    let mut view = ViewState::default();
    for _ in 0..40 {
        view = view.after(ViewAction::ZoomIn);
    }
    assert_eq!(view.zoom, 64.);
    for _ in 0..60 {
        view = view.after(ViewAction::ZoomOut);
    }
    assert_eq!(view.zoom, 0.1);
    assert_eq!(view.after(ViewAction::Fit).zoom, 1.);
}

/// Actual size depends on pixels only the window knows; until it reports them
/// the prediction leaves the zoom alone rather than guess.
#[test]
fn actual_size_is_predicted_once_reported() {
    assert_eq!(state(1., false).after(ViewAction::ActualSize).zoom, 2.5);
    assert_eq!(ViewState::default().after(ViewAction::ActualSize).zoom, 1.);
}

#[test]
fn only_finite_bounded_zooms_are_reportable() {
    for zoom in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0., -1., 1e9] {
        for view in [
            state(zoom, true),
            ViewState {
                actual_zoom: Some(zoom),
                ..Default::default()
            },
        ] {
            assert!(!view.reportable(), "{view:?}");
            assert!(view.into_reportable().reportable(), "{view:?}");
        }
    }
    let view = state(1.25, true);
    assert!(view.reportable());
    assert_eq!(view.into_reportable(), view);
}
