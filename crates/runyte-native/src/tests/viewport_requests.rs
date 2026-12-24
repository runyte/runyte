// SPDX-License-Identifier: MPL-2.0
use super::{
    super::media::{Page, Word},
    *,
};

const AREA: [f32; 2] = [400., 400.];

fn page(words: usize) -> Page {
    Page {
        source: (None, 42),
        image: std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(1, 1),
        )])),
        animation: None,
        width: 600.,
        height: 800.,
        words: (0..words)
            .map(|index| Word {
                bounds: [0.1, 0.1, 0.4, 0.2],
                text: "word".into(),
                line: index,
            })
            .collect(),
        text_error: None,
    }
}

/// The editor decides keys from its own prediction, so the viewport must end
/// where the shared transition says after every request, from any state the
/// pointer can leave it in.
#[test]
fn every_request_leaves_the_viewport_where_the_editor_predicted() {
    use ViewAction as A;
    let actions = [
        A::ZoomIn,
        A::ZoomOut,
        A::Fit,
        A::ActualSize,
        A::Center,
        A::PanLeft,
        A::PanRight,
        A::PanUp,
        A::PanDown,
        A::CopySelection,
        A::ClearSelection,
        A::SelectAll,
        A::BeginSelection,
        A::ExtendLeft,
        A::ExtendRight,
        A::ExtendUp,
        A::ExtendDown,
    ];
    for words in [0, 3] {
        let page = page(words);
        for zoom in [0.1, 0.8, 1., 1.005, 1.02, 3.125, 64., 500.] {
            for selection in [None, Some(Selection::Region([0.1; 2], [0.4; 2]))] {
                for first in actions {
                    for second in actions {
                        let mut view = Viewport::new(4);
                        view.show_source(&page);
                        view.zoom = zoom;
                        view.selection = match &selection {
                            Some(_) if words > 0 => Some(Selection::Text(0, 1)),
                            selection => selection.clone(),
                        };
                        let predicted = view.state(AREA).after(first).after(second);
                        view.apply(first, &page, AREA);
                        view.apply(second, &page, AREA);
                        assert_eq!(view.state(AREA), predicted, "{zoom} {first:?} {second:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn fitting_keeps_the_selection_and_recentres_before_clearing_it() {
    for (words, selection) in [
        (4, Selection::Text(1, 3)),
        (0, Selection::Region([0.1; 2], [0.4; 2])),
    ] {
        let page = page(words);
        let mut view = Viewport::new(4);
        view.show_source(&page);
        view.zoom = 3.125;
        view.center = [0.4, 0.6];
        view.scroll_y = 12.;
        view.selection = Some(selection.clone());
        view.drag = Some(Drag::Pan([1., 2.]));
        view.apply(view.state(AREA).back().unwrap(), &page, AREA);
        assert_eq!(view.zoom, 1.);
        assert_eq!(view.center, [0.5; 2]);
        assert_eq!(view.scroll_y, 0.);
        assert_eq!(view.selection, Some(selection));
        assert!(view.drag.is_none());
        view.drag = Some(Drag::Pan([1., 2.]));
        view.apply(view.state(AREA).back().unwrap(), &page, AREA);
        assert!(view.selection.is_none());
        assert!(view.drag.is_none());
        assert_eq!(view.state(AREA).back(), None);
        assert_eq!(view.page, 4);
    }
}

#[test]
fn clearing_a_selection_below_fit_keeps_the_zoom() {
    let page = page(0);
    let mut view = Viewport::new(4);
    view.show_source(&page);
    view.zoom = 0.8;
    view.selection = Some(Selection::Region([0.1, 0.2], [0.4, 0.5]));
    view.apply(view.state(AREA).back().unwrap(), &page, AREA);
    assert!(view.selection.is_none());
    assert_eq!(view.zoom, 0.8);
    assert_eq!(view.state(AREA).back(), None);
}

#[test]
fn pan_requests_move_a_zoomed_page() {
    let page = page(0);
    let mut view = Viewport::new(2);
    view.show_source(&page);
    view.zoom = 2.;
    view.apply(ViewAction::PanDown, &page, AREA);
    assert!(view.center[1] > 0.5);
    view.apply(ViewAction::PanUp, &page, AREA);
    assert!((view.center[1] - 0.5).abs() < 0.001);
    assert_eq!(view.page, 2);
}

/// Actual size depends on the page's pixels, which another page need not share.
#[test]
fn actual_size_is_unknown_until_the_shown_page_is_rendered() {
    let mut view = Viewport::new(1);
    assert_eq!(view.state(AREA).actual_zoom, None);
    view.show_source(&page(0));
    assert_eq!(view.state(AREA).actual_zoom, Some(2.));
    view.show_page(2);
    assert_eq!(view.state(AREA).actual_zoom, None);
}

/// With no page to act on, requests cannot undo a zoom or a selection, so
/// neither may outlive the page: Escape must leave and the motions must turn.
#[test]
fn a_failed_page_is_at_fit_with_nothing_selected() {
    let page = page(3);
    for zoom in [0.8, 1., 3.125] {
        for selection in [None, Some(Selection::Text(0, 1))] {
            let mut view = Viewport::new(4);
            view.show_source(&page);
            view.zoom = zoom;
            view.selection = selection;
            view.drag = Some(Drag::Pan([1., 2.]));
            view.show_failure(4);
            assert_eq!(view.state(AREA), ViewState::default());
            assert_eq!(view.state(AREA).back(), None);
            assert!(view.state(AREA).at_fit());
            assert!(view.drag.is_none());
            assert_eq!(view.page, 4);
        }
    }
}

/// A page can be left before the window acts on the requests made there.
#[test]
fn back_takes_effect_without_a_page() {
    let mut view = Viewport::new(4);
    view.show_source(&page(3));
    view.zoom = 3.125;
    view.center = [0.4, 0.6];
    view.selection = Some(Selection::Text(0, 1));
    for action in [ViewAction::ZoomIn, ViewAction::PanDown] {
        view.apply_without_page(action);
        assert_eq!((view.zoom, view.center), (3.125, [0.4, 0.6]));
    }
    for _ in 0..2 {
        let state = view.state(AREA);
        let action = state.back().unwrap();
        view.apply_without_page(action);
        assert_eq!(view.state(AREA), state.after(action));
    }
    assert_eq!(view.state(AREA).back(), None);
    assert_eq!(view.center, [0.5; 2]);
}
