// SPDX-License-Identifier: MPL-2.0
//! Pointer bindings: the actions, their triggers, and the masks compiled
//! from the pointer tables (`super::pointer_tables`) that the bundled
//! frontends read.
use crate::input::{KeyStroke, Modifiers, PointerButton, PointerEvent, PointerEventKind};
use serde_yaml::Value;
use std::sync::Arc;

/// The regions of the screen a pointer table is written for: where a press
/// lands decides which table reads it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(usize)]
pub enum Region {
    /// Any pane, over its text, terminal, media or preview content.
    Pane,
    /// Split borders and floating pane borders.
    Border,
    /// Pane content that is not a native media or preview surface.
    Text,
    /// The directory tree, its rows and its right border column.
    Tree,
    /// The session strip.
    Sessions,
    /// A native image or PDF surface.
    Media,
    /// A native document preview surface.
    Preview,
    /// The native window's input-loss notice.
    Window,
}

impl Region {
    pub const ALL: [Self; 8] = [
        Self::Pane,
        Self::Border,
        Self::Text,
        Self::Tree,
        Self::Sessions,
        Self::Media,
        Self::Preview,
        Self::Window,
    ];
    pub fn name(self) -> &'static str {
        [
            "pane", "border", "text", "tree", "sessions", "media", "preview", "window",
        ][self as usize]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Action {
    PaneMove,
    PaneExtend,
    Resize,
    TreeResize,
    Select,
    Extend,
    OpenLink,
    Copy,
    ScrollUp,
    ScrollDown,
    ScrollLeft,
    ScrollRight,
    TreeSelect,
    TreeOpen,
    SessionActivate,
    MediaPan,
    MediaRegion,
    MediaAutoSelect,
    MediaToggleZoom,
    MediaZoom,
    MediaHorizontal,
    MediaScroll,
    PreviewSelect,
    PreviewHorizontal,
    PreviewScroll,
    PreviewZoom,
    InputOverflowDismiss,
}
impl Action {
    pub const ALL: [Self; 27] = [
        Self::PaneMove,
        Self::PaneExtend,
        Self::Resize,
        Self::TreeResize,
        Self::Select,
        Self::Extend,
        Self::OpenLink,
        Self::Copy,
        Self::ScrollUp,
        Self::ScrollDown,
        Self::ScrollLeft,
        Self::ScrollRight,
        Self::TreeSelect,
        Self::TreeOpen,
        Self::SessionActivate,
        Self::MediaPan,
        Self::MediaRegion,
        Self::MediaAutoSelect,
        Self::MediaToggleZoom,
        Self::MediaZoom,
        Self::MediaHorizontal,
        Self::MediaScroll,
        Self::PreviewSelect,
        Self::PreviewHorizontal,
        Self::PreviewScroll,
        Self::PreviewZoom,
        Self::InputOverflowDismiss,
    ];
    pub fn name(self) -> &'static str {
        [
            "pane-move",
            "pane-extend",
            "pane-resize",
            "tree-resize",
            "select",
            "extend",
            "open-link",
            "copy",
            "scroll-up",
            "scroll-down",
            "scroll-left",
            "scroll-right",
            "tree-select",
            "tree-open",
            "session-activate",
            "media-pan",
            "media-region",
            "media-auto-select",
            "media-toggle-zoom",
            "media-zoom",
            "media-horizontal",
            "media-scroll",
            "preview-select",
            "preview-horizontal",
            "preview-scroll",
            "preview-zoom",
            "input-overflow-dismiss",
        ][self as usize]
    }
    /// What the gesture does, for help pages that explain one view's mouse.
    pub fn description(self) -> &'static str {
        match self {
            Self::PaneMove => "Move the pane",
            Self::PaneExtend => "Extend the pane into its neighbours",
            Self::Resize => "Resize the split at a shared pane border",
            Self::TreeResize => "Resize the directory tree",
            Self::Select => "Select text",
            Self::Extend => "Extend the selection",
            Self::OpenLink => "Follow the link under the pointer",
            Self::Copy => "Copy the current selections",
            Self::ScrollUp => "Scroll up",
            Self::ScrollDown => "Scroll down",
            Self::ScrollLeft => "Scroll left",
            Self::ScrollRight => "Scroll right",
            Self::TreeSelect => "Select a tree row",
            Self::TreeOpen => "Open a file or toggle a directory",
            Self::SessionActivate => "Switch to the session",
            Self::MediaPan => "Pan",
            Self::MediaRegion => "Select a rectangular region, also on PDFs",
            Self::MediaAutoSelect => {
                "Select PDF text in reading order; a scanned page selects a region and an image pans"
            }
            Self::MediaToggleZoom => "On an image, toggle between fit and twice fit at the pointer",
            Self::MediaZoom => "Zoom in or out at the pointer; touchpad scrolling zooms smoothly",
            Self::MediaHorizontal => "Pan horizontally",
            Self::MediaScroll => "Pan; at fit size a PDF changes pages instead",
            Self::PreviewSelect => "Select document text",
            Self::PreviewHorizontal => "Scroll horizontally",
            Self::PreviewScroll => "Scroll",
            Self::PreviewZoom => "Zoom in or out; touchpad scrolling zooms smoothly",
            Self::InputOverflowDismiss => "Dismiss the overflowing input notice",
        }
    }
    /// The region whose table binds this action. The wheel in the tree
    /// follows the text's `scroll-up` and `scroll-down`.
    pub fn region(self) -> Region {
        match self {
            Self::PaneMove | Self::PaneExtend => Region::Pane,
            Self::Resize => Region::Border,
            Self::Select
            | Self::Extend
            | Self::OpenLink
            | Self::Copy
            | Self::ScrollUp
            | Self::ScrollDown
            | Self::ScrollLeft
            | Self::ScrollRight => Region::Text,
            Self::TreeResize | Self::TreeSelect | Self::TreeOpen => Region::Tree,
            Self::SessionActivate => Region::Sessions,
            Self::MediaPan
            | Self::MediaRegion
            | Self::MediaAutoSelect
            | Self::MediaToggleZoom
            | Self::MediaZoom
            | Self::MediaHorizontal
            | Self::MediaScroll => Region::Media,
            Self::PreviewSelect
            | Self::PreviewHorizontal
            | Self::PreviewScroll
            | Self::PreviewZoom => Region::Preview,
            Self::InputOverflowDismiss => Region::Window,
        }
    }
    fn owner(self) -> usize {
        match self {
            Self::PaneMove | Self::PaneExtend => 0,
            Self::Resize => 1,
            Self::TreeResize => 2,
            Self::Select | Self::Extend => 3,
            Self::OpenLink => 4,
            Self::Copy => 5,
            Self::ScrollUp | Self::ScrollDown | Self::ScrollLeft | Self::ScrollRight => 6,
            Self::TreeSelect => 7,
            Self::TreeOpen => 8,
            Self::SessionActivate => 9,
            Self::MediaPan | Self::MediaRegion | Self::MediaAutoSelect => 10,
            Self::MediaToggleZoom => 11,
            Self::MediaZoom | Self::MediaHorizontal | Self::MediaScroll => 12,
            Self::PreviewSelect => 13,
            Self::PreviewHorizontal | Self::PreviewScroll | Self::PreviewZoom => 14,
            Self::InputOverflowDismiss => 15,
        }
    }
    pub(super) fn accepts(self, trigger: Trigger) -> bool {
        match self {
            Self::OpenLink
            | Self::Copy
            | Self::TreeSelect
            | Self::SessionActivate
            | Self::InputOverflowDismiss => trigger.is_click(),
            Self::TreeOpen | Self::MediaToggleZoom => trigger.is_double(),
            Self::ScrollUp | Self::ScrollDown | Self::ScrollLeft | Self::ScrollRight => {
                trigger.is_directional_wheel()
            }
            Self::MediaZoom
            | Self::MediaHorizontal
            | Self::MediaScroll
            | Self::PreviewHorizontal
            | Self::PreviewScroll
            | Self::PreviewZoom => trigger == Trigger::Wheel,
            _ => trigger.is_drag(),
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(usize)]
pub enum Trigger {
    LeftClick,
    MiddleClick,
    RightClick,
    LeftDrag,
    MiddleDrag,
    RightDrag,
    LeftDoubleClick,
    MiddleDoubleClick,
    RightDoubleClick,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
    Wheel,
}
impl Trigger {
    pub(super) const ALL: [Self; 14] = [
        Self::LeftClick,
        Self::MiddleClick,
        Self::RightClick,
        Self::LeftDrag,
        Self::MiddleDrag,
        Self::RightDrag,
        Self::LeftDoubleClick,
        Self::MiddleDoubleClick,
        Self::RightDoubleClick,
        Self::WheelUp,
        Self::WheelDown,
        Self::WheelLeft,
        Self::WheelRight,
        Self::Wheel,
    ];
    pub(super) fn name(self) -> &'static str {
        [
            "LeftClick",
            "MiddleClick",
            "RightClick",
            "LeftDrag",
            "MiddleDrag",
            "RightDrag",
            "LeftDoubleClick",
            "MiddleDoubleClick",
            "RightDoubleClick",
            "WheelUp",
            "WheelDown",
            "WheelLeft",
            "WheelRight",
            "Wheel",
        ][self as usize]
    }
    fn is_click(self) -> bool {
        (self as usize) < 3
    }
    fn is_drag(self) -> bool {
        (3..6).contains(&(self as usize))
    }
    fn is_double(self) -> bool {
        (6..9).contains(&(self as usize))
    }
    pub(super) fn is_directional_wheel(self) -> bool {
        (9..13).contains(&(self as usize))
    }
    pub fn click(button: PointerButton) -> Self {
        Self::ALL[super::pointer::button_index(button)]
    }
    pub fn drag(button: PointerButton) -> Self {
        Self::ALL[3 + super::pointer::button_index(button)]
    }
    pub fn double_click(button: PointerButton) -> Self {
        Self::ALL[6 + super::pointer::button_index(button)]
    }
}
/// The compiled pointer bindings: one mask per action and trigger, with a
/// bit per exact set of modifiers, and on the host the tables they were
/// compiled from. Two bindings are equal when their masks are: the masks are
/// all a frontend reads.
#[derive(Clone, Debug)]
pub struct Bindings {
    masks: Arc<[[u64; 14]; 27]>,
    /// The tables, where these were compiled from them; a frontend that
    /// received only the masks has none.
    tables: Option<Arc<super::pointer_tables::Tables>>,
}
impl PartialEq for Bindings {
    fn eq(&self, other: &Self) -> bool {
        self.masks == other.masks
    }
}
impl Eq for Bindings {}
impl Default for Bindings {
    fn default() -> Self {
        static DEFAULT: std::sync::OnceLock<Bindings> = std::sync::OnceLock::new();
        DEFAULT
            .get_or_init(|| Self::from_tables(super::pointer_tables::Tables::built_in().clone()))
            .clone()
    }
}
impl Bindings {
    fn from_tables(tables: super::pointer_tables::Tables) -> Self {
        Self {
            masks: Arc::new(tables.masks()),
            tables: Some(Arc::new(tables)),
        }
    }
    /// The tables these were compiled from, or the built-in ones for
    /// bindings a frontend received as masks.
    pub fn tables(&self) -> &super::pointer_tables::Tables {
        self.tables
            .as_deref()
            .unwrap_or_else(|| super::pointer_tables::Tables::built_in())
    }
    pub fn same_action(&self, other: &Self, action: Action) -> bool {
        self.masks[action as usize] == other.masks[action as usize]
    }
    pub fn is_default(&self, action: Action) -> bool {
        static DEFAULTS: std::sync::OnceLock<Bindings> = std::sync::OnceLock::new();
        self.masks[action as usize] == DEFAULTS.get_or_init(Self::default).masks[action as usize]
    }

    /// The top-level `pointer` section that loads back to these bindings.
    pub(super) fn export(&self) -> Value {
        self.tables().export()
    }

    pub fn label(&self, action: Action) -> String {
        if self.is_default(action) {
            return match action {
                Action::PaneMove => "Alt-LeftDrag",
                Action::PaneExtend => "Shift-Alt-LeftDrag",
                Action::Resize | Action::TreeResize => "LeftDrag (any modifiers)",
                Action::Select => "LeftDrag (without Shift)",
                Action::Extend => "Shift-LeftDrag (any other modifiers)",
                Action::OpenLink => {
                    if cfg!(target_os = "macos") {
                        "Super-LeftClick"
                    } else {
                        "Ctrl-LeftClick"
                    }
                }
                Action::Copy => "RightClick (any modifiers)",
                Action::ScrollUp => "WheelUp (any modifiers)",
                Action::ScrollDown => "WheelDown (any modifiers)",
                Action::ScrollLeft => "WheelLeft (any modifiers)",
                Action::ScrollRight => "WheelRight (any modifiers)",
                Action::TreeSelect | Action::SessionActivate | Action::InputOverflowDismiss => {
                    "LeftClick (any modifiers)"
                }
                Action::TreeOpen => "LeftDoubleClick (any modifiers)",
                Action::MediaPan => "MiddleDrag / RightDrag / Alt-LeftDrag (any other modifiers)",
                Action::MediaRegion => "Shift-LeftDrag (without Alt)",
                Action::MediaAutoSelect => "LeftDrag (without Shift or Alt)",
                Action::MediaToggleZoom => "LeftDoubleClick (without Shift or Alt)",
                Action::MediaZoom => "Ctrl-Wheel / Super-Wheel (any other modifiers)",
                Action::MediaHorizontal => "Shift-Wheel (without Ctrl or Super)",
                Action::MediaScroll => "Wheel (without Shift, Ctrl or Super)",
                Action::PreviewSelect => "LeftDrag (any modifiers)",
                Action::PreviewHorizontal => "Shift-Wheel (without Ctrl or Super)",
                Action::PreviewScroll => "Wheel (without Shift, Ctrl or Super)",
                Action::PreviewZoom => "Ctrl-Wheel / Super-Wheel (any other modifiers)",
            }
            .into();
        }
        // On the host, the entries that bind it, as they are written.
        if let Some(tables) = &self.tables {
            let spellings = tables.spellings(action);
            return if spellings.is_empty() {
                "unbound".into()
            } else {
                capped(spellings)
            };
        }
        // A frontend has only the masks.
        let labels = mask_labels(
            Trigger::ALL
                .into_iter()
                .map(|trigger| (trigger, self.masks[action as usize][trigger as usize])),
        );
        if labels.is_empty() {
            "unbound".into()
        } else {
            capped(labels)
        }
    }

    /// A help section naming each gesture and what it does. Spellings are
    /// long and vary with configuration, so each description sits on its own
    /// indented row rather than in a key column. Unbound gestures are left
    /// out; nothing is written when none remain.
    pub fn help(&self, title: &str, actions: &[Action]) -> String {
        let mut text = String::new();
        for &action in actions {
            if self.masks[action as usize].iter().all(|mask| *mask == 0) {
                continue;
            }
            if text.is_empty() {
                text = format!("{title}\n");
            }
            text.push_str(&format!(
                "  {}\n      {}\n",
                self.label(action),
                action.description()
            ));
        }
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }
    pub fn matches(&self, action: Action, trigger: Trigger, modifiers: Modifiers) -> bool {
        self.masks[action as usize][trigger as usize] & (1u64 << modifiers.bits()) != 0
    }
    pub fn press(&self, action: Action, event: PointerEvent) -> bool {
        let PointerEventKind::Down(button) = event.kind else {
            return false;
        };
        let click = Trigger::click(button);
        let drag = Trigger::drag(button);
        self.matches(
            action,
            if action.accepts(click) {
                click
            } else if action.accepts(drag) {
                drag
            } else {
                Trigger::double_click(button)
            },
            event.modifiers,
        )
    }
    pub fn wheel(&self, event: PointerEvent) -> Option<Action> {
        let trigger = match event.kind {
            PointerEventKind::ScrollUp => Trigger::WheelUp,
            PointerEventKind::ScrollDown => Trigger::WheelDown,
            PointerEventKind::ScrollLeft => Trigger::WheelLeft,
            PointerEventKind::ScrollRight => Trigger::WheelRight,
            _ => return None,
        };
        [
            Action::ScrollUp,
            Action::ScrollDown,
            Action::ScrollLeft,
            Action::ScrollRight,
        ]
        .into_iter()
        .find(|action| self.matches(*action, trigger, event.modifiers))
    }
    pub fn pane_gestures(&self) -> super::pointer::PaneGestures {
        let masks = |action: Action| {
            [
                self.masks[action as usize][3],
                self.masks[action as usize][4],
                self.masks[action as usize][5],
            ]
        };
        super::pointer::PaneGestures {
            move_pane: masks(Action::PaneMove),
            extend_pane: masks(Action::PaneExtend),
        }
    }
    pub fn masks(&self) -> &[[u64; 14]; 27] {
        &self.masks
    }
    pub fn from_masks(masks: [[u64; 14]; 27]) -> Option<Self> {
        for action in Action::ALL {
            for trigger in Trigger::ALL {
                let mask = masks[action as usize][trigger as usize];
                if mask != 0 && !action.accepts(trigger) {
                    return None;
                }
                for prior in Action::ALL.into_iter().take(action as usize) {
                    if action.owner() == prior.owner()
                        && mask & masks[prior as usize][trigger as usize] != 0
                    {
                        return None;
                    }
                }
            }
        }
        Some(Self {
            masks: Arc::new(masks),
            tables: None,
        })
    }
}

/// The labels of masks, one per trigger, as a frontend writes them without
/// the tables: a set of modifiers with all its supersets is one `Any-`
/// spelling, and other sets are listed one by one.
pub(super) fn mask_labels(masks: impl IntoIterator<Item = (Trigger, u64)>) -> Vec<String> {
    let mut labels = Vec::new();
    for (trigger, mask) in masks {
        if mask == 0 {
            continue;
        }
        let least = (0..64u8)
            .filter(|bits| mask & (1u64 << bits) != 0)
            .fold(63u8, |least, bits| least & bits);
        let supersets = (0..64u8)
            .filter(|bits| bits & least == least)
            .fold(0u64, |mask, bits| mask | 1u64 << bits);
        let spell = |bits: u8| {
            let spelling = KeyStroke::new(
                crate::input::KeyCode::Left,
                Modifiers::from_bits(bits).unwrap(),
            )
            .label();
            format!(
                "{}{}",
                spelling.strip_suffix("Left").unwrap(),
                trigger.name()
            )
        };
        if mask == supersets {
            labels.push(format!("Any-{}", spell(least)));
            continue;
        }
        for bits in 0..64u8 {
            if mask & (1u64 << bits) != 0 {
                labels.push(spell(bits));
            }
        }
    }
    labels
}

/// Labels joined for help and messages, at most six of them and a count.
pub(super) fn capped(labels: Vec<String>) -> String {
    const SHOWN: usize = 6;
    if labels.len() <= SHOWN {
        return labels.join(" / ");
    }
    format!(
        "{} (and {} more)",
        labels[..SHOWN].join(" / "),
        labels.len() - SHOWN
    )
}

/// Compiles a configuration's top-level `pointer`, the region tables, over
/// the built-in entries.
pub(super) fn compile(section: Option<&Value>, errors: &mut Vec<String>) -> Bindings {
    Bindings::from_tables(super::pointer_tables::Tables::configured(section, errors))
}

#[cfg(test)]
#[path = "../tests/pointer_actions.rs"]
mod tests;
