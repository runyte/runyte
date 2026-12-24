// SPDX-License-Identifier: MPL-2.0

//! Native media classification. Media projections never own an editable file.

use std::path::Path;

pub fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| {
            matches!(
                value.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "pdf"
            )
        })
}

pub fn is_pdf(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

/// Presentation-only operations emitted by the shared command registry.
///
/// Each has one effect on a displayed page. Whether a key fits, pans, changes
/// page or leaves is decided before one of these is sent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewAction {
    ZoomIn,
    ZoomOut,
    Fit,
    ActualSize,
    Center,
    PanLeft,
    PanRight,
    PanUp,
    PanDown,
    CopySelection,
    ClearSelection,
    SelectAll,
    BeginSelection,
    ExtendLeft,
    ExtendRight,
    ExtendUp,
    ExtendDown,
}

#[derive(Clone, Debug)]
pub struct ViewRequest {
    pub pane: usize,
    pub path: std::path::PathBuf,
    pub page: usize,
    pub action: ViewAction,
    /// Position in the editor's sequence of requests, starting at one. A
    /// [`ViewReport`] names the last one it includes.
    pub revision: u64,
}

/// Whether a page at this zoom shows whole in its pane, with nowhere to pan.
/// The margin above one admits a page zoomed back by steps.
pub fn fits(zoom: f32) -> bool {
    zoom <= 1.01
}

/// What a displayed page's viewport contributes to choosing what a key does.
///
/// The window owns the viewport. The editor holds this much of it, predicts
/// the effect of its own requests with [`ViewState::after`], and takes the
/// window's [`ViewReport`] for what it cannot predict.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewState {
    /// Relative to fit size.
    pub zoom: f32,
    /// The zoom at which one image pixel fills one window pixel. Unknown until
    /// the page has been rendered.
    pub actual_zoom: Option<f32>,
    /// Whether text or a region of the displayed page is selected.
    pub selected: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            zoom: 1.,
            actual_zoom: None,
            selected: false,
        }
    }
}

impl ViewState {
    /// Zoom values a report may carry, wider than any the window produces.
    const REPORTED: std::ops::RangeInclusive<f32> = 1e-6..=1e6;

    pub fn at_fit(self) -> bool {
        fits(self.zoom)
    }

    /// The state once `action` has been applied. The editor predicts with this
    /// and the window's viewport follows it, so the two cannot drift apart.
    pub fn after(mut self, action: ViewAction) -> Self {
        use ViewAction as A;
        match action {
            A::ZoomIn => self.zoom = scaled_zoom(self.zoom, 1.25),
            A::ZoomOut => self.zoom = scaled_zoom(self.zoom, 0.8),
            A::Fit => self.zoom = 1.,
            A::ActualSize => self.zoom = self.actual_zoom.unwrap_or(self.zoom),
            A::ClearSelection => self.selected = false,
            A::SelectAll
            | A::BeginSelection
            | A::ExtendLeft
            | A::ExtendRight
            | A::ExtendUp
            | A::ExtendDown => self.selected = true,
            A::Center | A::PanLeft | A::PanRight | A::PanUp | A::PanDown | A::CopySelection => {}
        }
        self
    }

    /// One step back: fit a zoomed page, then clear its selection. `None` when
    /// nothing is left to undo and the page itself is left.
    pub fn back(self) -> Option<ViewAction> {
        if !self.at_fit() {
            Some(ViewAction::Fit)
        } else {
            self.selected.then_some(ViewAction::ClearSelection)
        }
    }

    /// Whether the values are ones a report may carry.
    pub fn reportable(self) -> bool {
        Self::REPORTED.contains(&self.zoom)
            && self
                .actual_zoom
                .is_none_or(|zoom| Self::REPORTED.contains(&zoom))
    }

    /// The nearest state that may be reported, for geometry degenerate enough
    /// to fall outside the limits.
    pub fn into_reportable(self) -> Self {
        let bounded = |zoom: f32| {
            if zoom.is_nan() {
                1.
            } else {
                zoom.clamp(*Self::REPORTED.start(), *Self::REPORTED.end())
            }
        };
        Self {
            zoom: bounded(self.zoom),
            actual_zoom: self.actual_zoom.map(bounded),
            selected: self.selected,
        }
    }
}

/// `zoom` enlarged by `factor`, within the limits keys and wheel share.
pub fn scaled_zoom(zoom: f32, factor: f32) -> f32 {
    (zoom * factor).clamp(0.1, 64.)
}

/// What the window shows in one pane, sent when it changes.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewReport {
    pub pane: usize,
    pub path: std::path::PathBuf,
    /// The page the selection belongs to.
    pub page: usize,
    /// The last [`ViewRequest`] this state includes. An older one than the
    /// editor has since made for the pane describes a state already replaced.
    pub revision: u64,
    pub state: ViewState,
}

#[cfg(test)]
#[path = "tests/media.rs"]
mod tests;
