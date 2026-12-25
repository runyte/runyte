// SPDX-License-Identifier: MPL-2.0

//! Wire-owned immutable frame values and core conversions.

use serde::{Deserialize, Serialize};

use crate::{
    config::{Color as CoreColor, Theme as CoreTheme},
    diff::Change as CoreChange,
    git::{CountKind as CoreCountKind, DiffLine as CoreDiffLine, LineChange as CoreLineChange},
    jump_labels::LabelPart as CoreLabelPart,
    lsp::Severity as CoreSeverity,
    notification::NotificationCounts as CoreNotificationCounts,
    snapshot as core,
    syntax::Scope,
    workspace::{FrameId as CoreFrameId, HostFrame as CoreHostFrame},
};

use super::{BufferId, BufferRevision, FrameGeometry, Rect, decode_path, encode_path};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct FrameId(u64);

impl FrameId {
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl From<CoreFrameId> for FrameId {
    fn from(value: CoreFrameId) -> Self {
        Self(value.get())
    }
}

impl From<FrameId> for CoreFrameId {
    fn from(value: FrameId) -> Self {
        Self::from_raw(value.0)
    }
}

macro_rules! unit_enum {
    ($wire:ident, $core:path, [$($variant:ident),+ $(,)?]) => {
        #[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
        pub enum $wire { $($variant),+ }
        impl From<$core> for $wire {
            fn from(value: $core) -> Self {
                match value { $(<$core>::$variant => Self::$variant),+ }
            }
        }
        impl From<$wire> for $core {
            fn from(value: $wire) -> Self {
                match value { $($wire::$variant => Self::$variant),+ }
            }
        }
    };
}

unit_enum!(
    Mode,
    crate::command::Mode,
    [Normal, Insert, Replace, Select, Command, List]
);
unit_enum!(
    NotificationSeverity,
    crate::notification::NotificationSeverity,
    [Error, Warning, Info]
);
unit_enum!(
    OverlayKind,
    core::OverlayKind,
    [
        GitMergeReview,
        FilesystemConfirmation,
        FilePicker,
        ResultList,
        BufferActions,
        Confirmation,
        CommandPalette,
        ProgramHints,
        ProgramActions,
        Path,
        PathActions,
        PathCompletion,
        Prompt,
        Completion,
        Signature,
        Hover,
        KeyHints,
    ]
);
unit_enum!(
    OverlayPurpose,
    core::OverlayPurpose,
    [
        Picker,
        Choice,
        Manager,
        Report,
        Confirmation,
        CommandPalette,
        Context,
        Input,
        Info,
    ]
);
unit_enum!(OverlayInput, core::OverlayInput, [None, Filter, Text]);
unit_enum!(
    TreeEntryKind,
    crate::fs_plan::EntryKind,
    [File, Directory, Symlink, Other]
);
unit_enum!(
    OverlayLayout,
    core::OverlayLayout,
    [
        GitMergeReview,
        Standard,
        Preview,
        Setting,
        SettingChoice,
        Anchored,
        Bottom
    ]
);
unit_enum!(
    TextRole,
    core::TextRole,
    [
        Plain,
        GitHash,
        GitHead,
        GitLane0,
        GitLane1,
        GitLane2,
        GitLane3,
        Selected,
        PrimarySelected,
        PrimaryCaret,
        ReplaceCaret,
        Caret,
        SecondaryCaret,
    ]
);
unit_enum!(Severity, CoreSeverity, [Hint, Information, Warning, Error]);
unit_enum!(
    LineChange,
    CoreLineChange,
    [Added, Modified, RemovedAbove, RemovedBelow]
);
unit_enum!(DiffLine, CoreDiffLine, [Added, Removed, Hunk, Meta]);
unit_enum!(Change, CoreChange, [Added, Removed, Changed]);
unit_enum!(LabelPart, CoreLabelPart, [Immediate, Prefix, Suffix]);
unit_enum!(CountKind, CoreCountKind, [Added, Removed]);
unit_enum!(
    ExternalFileStatus,
    crate::buffer::ExternalFileStatus,
    [Synchronized, Changed, Deleted, Binary, Unreadable]
);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct HostFrame {
    pub id: FrameId,
    pub active_buffer: BufferId,
    pub active_revision: BufferRevision,
    pub editor: EditorSnapshot,
    pub overlays: Vec<OverlaySnapshot>,
}

/// Changed visible editor rows against a frame already written to the client.
/// An edit carries its new revision, any pane title it changed, such as the
/// unsaved marker, and the overlays when they changed, such as the completion
/// list. The active buffer, pane geometry, and viewport remain fixed; a larger
/// change is sent as a complete frame.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EditorDamageFrame {
    pub base: FrameId,
    pub id: FrameId,
    pub active_revision: BufferRevision,
    pub status: StatusSnapshot,
    /// Every overlay, when any of them changed.
    pub overlays: Option<Vec<OverlaySnapshot>>,
    pub panes: Vec<EditorPaneDamage>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EditorPaneDamage {
    pub pane_id: usize,
    /// The whole replacement title, when it changed.
    pub title: Option<PaneTitle>,
    pub cursor_screen_row: Option<usize>,
    pub rows: Vec<EditorRowDamage>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EditorRowDamage {
    pub row: usize,
    pub snapshot: SnapshotRow,
}

impl EditorDamageFrame {
    pub fn between(base: &HostFrame, next: &HostFrame) -> Option<Self> {
        if base.active_buffer != next.active_buffer
            || !same_editor_shell(&base.editor, &next.editor)
        {
            return None;
        }
        let mut panes = Vec::new();
        let mut total_rows = 0;
        let mut changed_rows = 0;
        for (old, new) in base.editor.panes.iter().zip(&next.editor.panes) {
            if !same_pane_shell(old, new)
                || old.terminal != new.terminal
                || old.rows.len() != new.rows.len()
            {
                return None;
            }
            let rows: Vec<_> = old
                .rows
                .iter()
                .zip(&new.rows)
                .enumerate()
                .filter(|(_, (before, after))| before != after)
                .map(|(row, (_, snapshot))| EditorRowDamage {
                    row,
                    snapshot: snapshot.clone(),
                })
                .collect();
            total_rows += old.rows.len();
            changed_rows += rows.len();
            let title = (old.title != new.title).then(|| new.title.clone());
            if !rows.is_empty() || title.is_some() || old.cursor_screen_row != new.cursor_screen_row
            {
                panes.push(EditorPaneDamage {
                    pane_id: new.pane_id,
                    title,
                    cursor_screen_row: new.cursor_screen_row,
                    rows,
                });
            }
        }
        // A small pane may repaint in full while a large sibling stays fixed.
        if total_rows > 4 && changed_rows > total_rows / 2 {
            return None;
        }
        Some(Self {
            base: base.id,
            id: next.id,
            active_revision: next.active_revision,
            status: next.editor.status.clone(),
            overlays: (base.overlays != next.overlays).then(|| next.overlays.clone()),
            panes,
        })
    }

    pub fn apply(&self, frame: &mut HostFrame) -> bool {
        if frame.id != self.base
            || self.panes.iter().any(|damage| {
                frame
                    .editor
                    .panes
                    .iter()
                    .find(|pane| pane.pane_id == damage.pane_id)
                    .is_none_or(|pane| damage.rows.iter().any(|row| row.row >= pane.rows.len()))
            })
        {
            return false;
        }
        for damage in &self.panes {
            let pane = frame
                .editor
                .panes
                .iter_mut()
                .find(|pane| pane.pane_id == damage.pane_id)
                .expect("damage pane was validated");
            pane.cursor_screen_row = damage.cursor_screen_row;
            if let Some(title) = &damage.title {
                pane.title = title.clone();
            }
            for row in &damage.rows {
                pane.rows[row.row] = row.snapshot.clone();
            }
        }
        frame.id = self.id;
        frame.active_revision = self.active_revision;
        frame.editor.status = self.status.clone();
        if let Some(overlays) = &self.overlays {
            frame.overlays = overlays.clone();
        }
        true
    }
}

/// Output-only update against one complete host frame. The reliable local
/// transport preserves order, while both frame and terminal revisions make a
/// stale update detectable instead of guessable.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TerminalDamageFrame {
    pub base: FrameId,
    pub id: FrameId,
    pub status: StatusSnapshot,
    pub panes: Vec<TerminalPaneDamage>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TerminalPaneDamage {
    pub pane_id: usize,
    pub title: PaneTitle,
    pub base_revision: u64,
    pub revision: u64,
    pub rows: Vec<TerminalRowDamage>,
    pub cursor: Option<(usize, usize)>,
    pub scrollback: usize,
    pub live: bool,
    pub review: bool,
    pub newer_output: bool,
    pub highlights: Vec<TerminalHighlight>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TerminalRowDamage {
    pub row: usize,
    pub cells: Vec<TerminalCell>,
    pub line_id: Option<u64>,
}

// Compare everything both updates leave alone outside the panes, which each
// compares for itself. Both carry the status.
// Destructure exhaustively so newly added fields cannot silently bypass fallback.
fn same_editor_shell(old: &EditorSnapshot, new: &EditorSnapshot) -> bool {
    let EditorSnapshot {
        geometry,
        theme,
        inactive_theme,
        terminal_theme_colors,
        native_cursor,
        preview_theme_colors,
        focus,
        mode,
        session_strip,
        resize,
        pane_drop,
        pointer_bindings,
        window_bindings,
        window_authored,
        window_guard,
        window_choices,
        preview_bindings,
        preview_fallback,
        preview_source,
        preview_terminal,
        preview_structural,
        preview_unavailable,
        directory_tree,
        panes,
        status: _,
    } = old;
    geometry == &new.geometry
        && theme == &new.theme
        && inactive_theme == &new.inactive_theme
        && terminal_theme_colors == &new.terminal_theme_colors
        && native_cursor == &new.native_cursor
        && preview_theme_colors == &new.preview_theme_colors
        && focus == &new.focus
        && mode == &new.mode
        && session_strip == &new.session_strip
        && resize == &new.resize
        && pane_drop == &new.pane_drop
        && pointer_bindings == &new.pointer_bindings
        && window_bindings == &new.window_bindings
        && window_authored == &new.window_authored
        && window_guard == &new.window_guard
        && window_choices == &new.window_choices
        && preview_bindings == &new.preview_bindings
        && preview_fallback == &new.preview_fallback
        && preview_source == &new.preview_source
        && preview_terminal == &new.preview_terminal
        && preview_structural == &new.preview_structural
        && preview_unavailable == &new.preview_unavailable
        && directory_tree == &new.directory_tree
        && panes.len() == new.panes.len()
}

// Compare what neither pane update carries, without cloning terminal grids or
// document rows. Each update compares the excluded fields it does not carry.
// Destructure exhaustively so newly added fields cannot silently bypass fallback.
fn same_pane_shell(old: &PaneSnapshot, new: &PaneSnapshot) -> bool {
    let PaneSnapshot {
        compact,
        left_separator,
        preview,
        media,
        pane_id,
        area,
        body,
        active,
        jump_active,
        dimmed,
        drawable,
        line_numbers,
        relative_line_origin,
        line_digits,
        signs,
        changes,
        text_width,
        gutter_width,
        content_indent,
        scroll_row,
        scroll_wrap,
        wrap_width,
        cursor_screen_row: _,
        rows: _,
        title: _,
        terminal: _,
    } = old;
    compact == &new.compact
        && left_separator == &new.left_separator
        && preview == &new.preview
        && media == &new.media
        && pane_id == &new.pane_id
        && area == &new.area
        && body == &new.body
        && active == &new.active
        && jump_active == &new.jump_active
        && dimmed == &new.dimmed
        && drawable == &new.drawable
        && line_numbers == &new.line_numbers
        && relative_line_origin == &new.relative_line_origin
        && line_digits == &new.line_digits
        && signs == &new.signs
        && changes == &new.changes
        && text_width == &new.text_width
        && gutter_width == &new.gutter_width
        && content_indent == &new.content_indent
        && scroll_row == &new.scroll_row
        && scroll_wrap == &new.scroll_wrap
        && wrap_width == &new.wrap_width
}

fn same_terminal_shell(old: &PaneSnapshot, new: &PaneSnapshot) -> bool {
    same_pane_shell(old, new)
        && old.cursor_screen_row == new.cursor_screen_row
        && old.rows == new.rows
}

impl TerminalDamageFrame {
    /// Produces a compact revision advance when at least one terminal pane is
    /// present and the editor panes otherwise stayed identical. Changed
    /// terminal rows are included when there are any. Layout, overlays, buffer
    /// rows, and mode changes require a complete frame; the compact status
    /// snapshot travels with terminal damage so concurrent service status is
    /// not held back.
    pub fn between(base: &HostFrame, next: &HostFrame) -> Option<Self> {
        if base.active_buffer != next.active_buffer
            || base.active_revision != next.active_revision
            || base.overlays != next.overlays
            || !same_editor_shell(&base.editor, &next.editor)
        {
            return None;
        }
        let mut panes = Vec::new();
        let mut terminal_present = false;
        for (old, new) in base.editor.panes.iter().zip(&next.editor.panes) {
            if !same_terminal_shell(old, new) {
                return None;
            }
            match (&old.terminal, &new.terminal) {
                // Only terminal titles are carried by this update. A document
                // title change (including a tree destination number) needs a
                // complete frame or the attached client keeps the old title.
                (None, None) if old.title == new.title => {}
                (Some(old_terminal), Some(new_terminal))
                    if old_terminal.columns == new_terminal.columns
                        && old_terminal.rows.len() == new_terminal.rows.len()
                        && old_terminal.line_ids.len() == new_terminal.line_ids.len() =>
                {
                    terminal_present = true;
                    if old_terminal == new_terminal && old.title == new.title {
                        continue;
                    }
                    let rows = old_terminal
                        .rows
                        .iter()
                        .zip(&new_terminal.rows)
                        .zip(old_terminal.line_ids.iter().zip(&new_terminal.line_ids))
                        .enumerate()
                        .filter(|(_, ((old_cells, new_cells), (old_id, new_id)))| {
                            old_cells != new_cells || old_id != new_id
                        })
                        .map(|(row, ((_, new_cells), (_, new_id)))| TerminalRowDamage {
                            row,
                            cells: new_cells.clone(),
                            line_id: *new_id,
                        })
                        .collect();
                    panes.push(TerminalPaneDamage {
                        pane_id: new.pane_id,
                        title: new.title.clone(),
                        base_revision: old_terminal.revision,
                        revision: new_terminal.revision,
                        rows,
                        cursor: new_terminal.cursor,
                        scrollback: new_terminal.scrollback,
                        live: new_terminal.live,
                        review: new_terminal.review,
                        newer_output: new_terminal.newer_output,
                        highlights: new_terminal.highlights.clone(),
                    });
                }
                _ => return None,
            }
        }
        if !terminal_present {
            return None;
        }
        Some(Self {
            base: base.id,
            id: next.id,
            status: next.editor.status.clone(),
            panes,
        })
    }

    /// Applies atomically. A missing pane, stale frame, or stale terminal
    /// revision leaves the complete cached frame untouched.
    pub fn apply(&self, frame: &mut HostFrame) -> bool {
        if frame.id != self.base
            || self.panes.iter().any(|damage| {
                frame
                    .editor
                    .panes
                    .iter()
                    .find(|pane| pane.pane_id == damage.pane_id)
                    .and_then(|pane| pane.terminal.as_ref())
                    .is_none_or(|terminal| terminal.revision != damage.base_revision)
            })
        {
            return false;
        }
        let mut updated = frame.clone();
        for damage in &self.panes {
            let pane = updated
                .editor
                .panes
                .iter_mut()
                .find(|pane| pane.pane_id == damage.pane_id)
                .expect("damage pane was validated");
            let terminal = pane.terminal.as_mut().expect("terminal was validated");
            if damage.rows.iter().any(|row| row.row >= terminal.rows.len()) {
                return false;
            }
            for row in &damage.rows {
                terminal.rows[row.row] = row.cells.clone();
                terminal.line_ids[row.row] = row.line_id;
            }
            pane.title = damage.title.clone();
            terminal.revision = damage.revision;
            terminal.cursor = damage.cursor;
            terminal.scrollback = damage.scrollback;
            terminal.live = damage.live;
            terminal.review = damage.review;
            terminal.newer_output = damage.newer_output;
            terminal.highlights = damage.highlights.clone();
        }
        updated.id = self.id;
        updated.editor.status = self.status.clone();
        *frame = updated;
        true
    }
}

impl From<CoreHostFrame> for HostFrame {
    fn from(value: CoreHostFrame) -> Self {
        Self {
            id: value.id.into(),
            active_buffer: value.active_buffer.into(),
            active_revision: value.active_revision.into(),
            editor: value.editor.into(),
            overlays: value.overlays.into_iter().map(Into::into).collect(),
        }
    }
}

impl TryFrom<HostFrame> for CoreHostFrame {
    type Error = String;
    fn try_from(value: HostFrame) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            active_buffer: value.active_buffer.into(),
            active_revision: value.active_revision.into(),
            editor: value.editor.try_into()?,
            overlays: value
                .overlays
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionStripEntry {
    pub name: String,
    pub number: Option<u8>,
    pub current: bool,
    pub health_unknown: bool,
    pub unread: bool,
    pub bell: bool,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SessionStripSnapshot {
    pub entries: Vec<SessionStripEntry>,
}
impl From<core::SessionStripSnapshot> for SessionStripSnapshot {
    fn from(value: core::SessionStripSnapshot) -> Self {
        Self {
            entries: value
                .entries
                .into_iter()
                .take(1024)
                .map(|entry| SessionStripEntry {
                    name: entry.name.chars().take(256).collect(),
                    number: entry.number,
                    current: entry.current,
                    health_unknown: entry.health_unknown,
                    unread: entry.unread,
                    bell: entry.bell,
                })
                .collect(),
        }
    }
}
impl TryFrom<SessionStripSnapshot> for core::SessionStripSnapshot {
    type Error = String;
    fn try_from(value: SessionStripSnapshot) -> Result<Self, String> {
        if value.entries.len() > 1024
            || value.entries.iter().any(|entry| {
                entry.name.len() > 1024
                    || entry
                        .number
                        .is_some_and(|number| !(1..=9).contains(&number))
            })
        {
            return Err("session strip exceeds protocol limits".to_owned());
        }
        Ok(Self {
            entries: value
                .entries
                .into_iter()
                .map(|entry| core::SessionStripEntry {
                    name: entry.name,
                    number: entry.number,
                    current: entry.current,
                    health_unknown: entry.health_unknown,
                    unread: entry.unread,
                    bell: entry.bell,
                })
                .collect(),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ResizeSnapshot {
    /// Content fade progress; 255 hides all original content.
    pub fade: u8,
    pub panes: Vec<ResizePaneSnapshot>,
    pub selected_edge: Option<Rect>,
    pub controls: String,
    pub decisions: String,
    pub detail: String,
}
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ResizePaneSnapshot {
    pub area: Rect,
    pub title: String,
    pub active: bool,
}
impl From<core::ResizeSnapshot> for ResizeSnapshot {
    fn from(value: core::ResizeSnapshot) -> Self {
        Self {
            fade: value.fade,
            panes: value
                .panes
                .into_iter()
                .map(|p| ResizePaneSnapshot {
                    area: p.area.into(),
                    title: p.title,
                    active: p.active,
                })
                .collect(),
            selected_edge: value.selected_edge.map(Into::into),
            controls: value.controls,
            decisions: value.decisions,
            detail: value.detail,
        }
    }
}
impl From<ResizeSnapshot> for core::ResizeSnapshot {
    fn from(value: ResizeSnapshot) -> Self {
        Self {
            fade: value.fade,
            panes: value
                .panes
                .into_iter()
                .map(|p| core::ResizePaneSnapshot {
                    area: p.area.into(),
                    title: p.title,
                    active: p.active,
                })
                .collect(),
            selected_edge: value.selected_edge.map(Into::into),
            controls: value.controls,
            decisions: value.decisions,
            detail: value.detail,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct EditorSnapshot {
    pub focus: Option<(u16, u16, u8, u8, Option<String>)>,
    pub inactive_theme: Option<Theme>,
    pub geometry: FrameGeometry,
    pub theme: Theme,
    pub terminal_theme_colors: bool,
    pub native_cursor: bool,
    pub preview_theme_colors: bool,
    pub mode: Mode,
    pub directory_tree: Option<DirectoryTreeSnapshot>,
    pub panes: Vec<PaneSnapshot>,
    pub pane_drop: Option<Rect>,
    pub resize: Option<ResizeSnapshot>,
    pub pointer_bindings: [[u64; 14]; 27],
    pub window_bindings: Vec<WindowBinding>,
    pub window_authored: u8,
    pub window_guard: u8,
    /// The option keys `window_guard` keeps from window bindings, at most
    /// `native_window::Bindings::MAX_CHOICES`.
    pub window_choices: Vec<char>,
    pub preview_bindings: Vec<PreviewBinding>,
    pub preview_fallback: Vec<PreviewBinding>,
    pub preview_source: Option<(usize, usize)>,
    pub preview_terminal: Option<(usize, u64)>,
    pub preview_structural: bool,
    pub preview_unavailable: bool,
    pub status: StatusSnapshot,
    pub session_strip: Option<SessionStripSnapshot>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WindowBinding {
    pub key: super::input::KeyStroke,
    pub action: WindowAction,
}
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum WindowAction {
    FontIncrease,
    FontDecrease,
    PasteText,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewBinding {
    pub keys: Vec<super::input::KeyStroke>,
    pub action: u8,
}
impl PreviewBinding {
    fn decode(
        self,
        canonical: bool,
    ) -> Result<
        (
            crate::keymap::KeySequence,
            crate::keymap::native_preview::Action,
        ),
        String,
    > {
        use crate::keymap::native_preview::Action;
        if self.keys.is_empty()
            || self.keys.len() > 8
            || self
                .keys
                .iter()
                .any(|key| crate::input::Modifiers::from_bits(key.modifiers).is_none())
        {
            return Err("invalid preview keys".into());
        }
        let action = Action::ALL
            .get(usize::from(self.action))
            .copied()
            .ok_or("invalid preview action")?;
        let keys = self
            .keys
            .into_iter()
            .map(crate::input::KeyStroke::from)
            .collect::<Vec<_>>();
        if canonical && keys.iter().any(|key| *key != key.canonical_for_binding()) {
            return Err("noncanonical preview key".into());
        }
        Ok((crate::keymap::KeySequence::new(keys), action))
    }
}

impl From<core::EditorSnapshot> for EditorSnapshot {
    fn from(value: core::EditorSnapshot) -> Self {
        Self {
            geometry: value.geometry.into(),
            theme: value.theme.into(),
            inactive_theme: value.inactive_theme.map(Into::into),
            focus: value.focus.map(|f| {
                (
                    f.radius,
                    f.fade_distance,
                    f.minimum_opacity,
                    f.inactive_opacity,
                    f.inactive_theme,
                )
            }),
            terminal_theme_colors: value.terminal_theme_colors,
            native_cursor: value.native_cursor,
            preview_theme_colors: value.preview_theme_colors,
            mode: value.mode.into(),
            directory_tree: value.directory_tree.map(Into::into),
            panes: value.panes.into_iter().map(Into::into).collect(),
            pane_drop: value.pane_drop.map(Into::into),
            resize: value.resize.map(Into::into),
            pointer_bindings: *value.pointer_bindings.masks(),
            preview_bindings: value
                .preview_bindings
                .entries()
                .iter()
                .map(|(keys, action)| PreviewBinding {
                    keys: keys.as_slice().iter().copied().map(Into::into).collect(),
                    action: *action as u8,
                })
                .collect(),
            preview_fallback: value
                .preview_bindings
                .fallback()
                .iter()
                .map(|(key, action)| PreviewBinding {
                    keys: vec![(*key).into()],
                    action: *action as u8,
                })
                .collect(),
            preview_source: value.preview_source,
            preview_terminal: value.preview_terminal,
            preview_structural: value.preview_structural,
            preview_unavailable: value.preview_bindings.unavailable,
            window_authored: value.window_bindings.authored(),
            window_guard: value.window_bindings.guard(),
            window_choices: value.window_bindings.choices().to_vec(),
            window_bindings: value
                .window_bindings
                .entries()
                .iter()
                .map(|(key, action)| WindowBinding {
                    key: (*key).into(),
                    action: match action {
                        crate::keymap::native_window::Action::FontSize(1) => {
                            WindowAction::FontIncrease
                        }
                        crate::keymap::native_window::Action::FontSize(-1) => {
                            WindowAction::FontDecrease
                        }
                        crate::keymap::native_window::Action::PasteText => WindowAction::PasteText,
                        _ => unreachable!("validated window action"),
                    },
                })
                .collect(),
            status: value.status.into(),
            session_strip: value.session_strip.map(Into::into),
        }
    }
}

impl TryFrom<EditorSnapshot> for core::EditorSnapshot {
    type Error = String;
    fn try_from(value: EditorSnapshot) -> Result<Self, Self::Error> {
        if value
            .focus
            .as_ref()
            .is_some_and(|(_, distance, minimum, inactive, name)| {
                *distance == 0
                    || *minimum > 100
                    || *inactive > 100
                    || name
                        .as_ref()
                        .is_some_and(|name| name.len() > crate::protocol::MAX_PATH_BYTES)
            })
        {
            return Err("invalid focus settings".into());
        }
        use crate::keymap::native_preview::Bindings as Preview;
        if value.preview_bindings.len() > Preview::MAX_ENTRIES
            || value.preview_fallback.len() > Preview::MAX_FALLBACK
        {
            return Err("too many preview bindings".into());
        }
        let entries = value
            .preview_bindings
            .into_iter()
            .map(|binding| binding.decode(true))
            .collect::<Result<Vec<_>, _>>()?;
        let fallback = value
            .preview_fallback
            .into_iter()
            .map(|binding| {
                if binding.keys.len() != 1 {
                    return Err("invalid preview fallback key".into());
                }
                // Decode validates the action and modifier bits, but fallback retains
                // the raw Shift spelling instead of registry canonicalization.
                let key = crate::input::KeyStroke::from(binding.keys[0]);
                let (_, action) = binding.decode(false)?;
                Ok((key, action))
            })
            .collect::<Result<Vec<_>, String>>()?;
        if value.preview_unavailable && (!entries.is_empty() || !fallback.is_empty()) {
            return Err("unavailable preview map must be empty".into());
        }
        let mut preview_bindings = Preview::from_entries(entries, fallback)?;
        preview_bindings.unavailable = value.preview_unavailable;
        let pointer_bindings =
            crate::keymap::pointer_actions::Bindings::from_masks(value.pointer_bindings)
                .ok_or("invalid pointer bindings")?;
        if value.window_bindings.len() > crate::keymap::native_window::Bindings::MAX_ENTRIES {
            return Err("too many window bindings".into());
        }
        let window_bindings = crate::keymap::native_window::Bindings::from_entries(
            value
                .window_bindings
                .into_iter()
                .map(|binding| {
                    if crate::input::Modifiers::from_bits(binding.key.modifiers).is_none() {
                        return Err("invalid window key modifiers".to_owned());
                    }
                    Ok((
                        binding.key.into(),
                        match binding.action {
                            WindowAction::FontIncrease => {
                                crate::keymap::native_window::Action::FontSize(1)
                            }
                            WindowAction::FontDecrease => {
                                crate::keymap::native_window::Action::FontSize(-1)
                            }
                            WindowAction::PasteText => {
                                crate::keymap::native_window::Action::PasteText
                            }
                        },
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?,
        )?;
        if value.window_choices.len() > crate::keymap::native_window::Bindings::MAX_CHOICES {
            return Err("too many window guard choices".into());
        }
        let window_bindings = window_bindings
            .with_policy(value.window_authored, value.window_guard)?
            .with_choices(value.window_choices)?;
        Ok(Self {
            preview_bindings,
            preview_source: value.preview_source,
            preview_terminal: value.preview_terminal,
            preview_structural: value.preview_structural,
            window_bindings,
            geometry: value.geometry.into(),
            theme: value.theme.into(),
            inactive_theme: value.inactive_theme.map(Into::into),
            focus: value.focus.map(
                |(radius, fade_distance, minimum_opacity, inactive_opacity, inactive_theme)| {
                    // Only an enabled focus configuration is sent at all.
                    crate::config::FocusConfig {
                        enabled: true,
                        radius,
                        fade_distance,
                        minimum_opacity,
                        inactive_opacity,
                        inactive_theme,
                    }
                },
            ),
            terminal_theme_colors: value.terminal_theme_colors,
            native_cursor: value.native_cursor,
            preview_theme_colors: value.preview_theme_colors,
            mode: value.mode.into(),
            directory_tree: value.directory_tree.map(TryInto::try_into).transpose()?,
            panes: value
                .panes
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            pane_drop: value.pane_drop.map(Into::into),
            resize: value.resize.map(Into::into),
            pointer_bindings,
            status: value.status.into(),
            session_strip: value.session_strip.map(TryInto::try_into).transpose()?,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DirectoryTreeSnapshot {
    pub jump_active: bool,
    pub area: Rect,
    pub focused: bool,
    pub title: String,
    pub total_rows: usize,
    pub selected: Option<usize>,
    pub rows: Vec<DirectoryTreeRowSnapshot>,
    pub legend: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DirectoryTreeRowSnapshot {
    pub jump_label: [Option<(char, LabelPart)>; 2],
    #[serde(deserialize_with = "super::deserialize_optional_path")]
    pub path: Option<Vec<u8>>,
    pub label: String,
    pub status: Option<char>,
    pub size: RowSize,
    pub unsaved: bool,
    pub depth: usize,
    pub kind: TreeEntryKind,
    pub expanded: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub selected: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum RowSize {
    None,
    Lines { added: usize, removed: usize },
    Label(String),
}

impl From<core::RowSize> for RowSize {
    fn from(value: core::RowSize) -> Self {
        match value {
            core::RowSize::None => Self::None,
            core::RowSize::Lines { added, removed } => Self::Lines { added, removed },
            core::RowSize::Label(label) => Self::Label(label),
        }
    }
}

impl From<RowSize> for core::RowSize {
    fn from(value: RowSize) -> Self {
        match value {
            RowSize::None => Self::None,
            RowSize::Lines { added, removed } => Self::Lines { added, removed },
            RowSize::Label(label) => Self::Label(label),
        }
    }
}

impl From<core::DirectoryTreeSnapshot> for DirectoryTreeSnapshot {
    fn from(value: core::DirectoryTreeSnapshot) -> Self {
        Self {
            jump_active: value.jump_active,
            area: value.area.into(),
            focused: value.focused,
            title: value.title,
            total_rows: value.total_rows,
            legend: value.legend,
            selected: value.selected,
            rows: value
                .rows
                .into_iter()
                .map(|row| DirectoryTreeRowSnapshot {
                    jump_label: row
                        .jump_label
                        .map(|label| label.map(|(key, part)| (key, part.into()))),
                    path: row.path.as_deref().map(encode_path),
                    label: row.label,
                    status: row.status,
                    size: row.size.into(),
                    unsaved: row.unsaved,
                    depth: row.depth,
                    kind: row.kind.into(),
                    expanded: row.expanded,
                    loading: row.loading,
                    error: row.error,
                    selected: row.selected,
                })
                .collect(),
        }
    }
}

impl TryFrom<DirectoryTreeSnapshot> for core::DirectoryTreeSnapshot {
    type Error = String;
    fn try_from(value: DirectoryTreeSnapshot) -> Result<Self, Self::Error> {
        if value.rows.len() > core::MAX_DIRECTORY_TREE_SNAPSHOT_ROWS
            || value.title.len() > 1024
            || value.total_rows > 1_000_000
            || value.legend.len() > 64
            || value.legend.iter().any(|line| line.len() > 4096)
            || value
                .selected
                .is_some_and(|index| index >= value.total_rows)
        {
            return Err("directory tree exceeds protocol limits".into());
        }
        let rows = value
            .rows
            .into_iter()
            .map(|row| {
                if let Some(path) = &row.path {
                    super::validate_path_bytes(path)?;
                }
                if row
                    .jump_label
                    .iter()
                    .flatten()
                    .any(|(key, _)| !key.is_ascii_lowercase())
                    || row.label.len() > core::MAX_DIRECTORY_TREE_ROW_TEXT_BYTES
                    || row.status.is_some_and(char::is_control)
                    || matches!(&row.size, RowSize::Label(label) if label.len() > 64)
                    || row.depth > 128
                    || row
                        .error
                        .as_ref()
                        .is_some_and(|error| error.len() > core::MAX_DIRECTORY_TREE_ROW_TEXT_BYTES)
                {
                    return Err("directory tree row exceeds protocol limits".into());
                }
                Ok(core::DirectoryTreeRowSnapshot {
                    jump_label: row
                        .jump_label
                        .map(|label| label.map(|(key, part)| (key, part.into()))),
                    path: row
                        .path
                        .map(decode_path)
                        .transpose()
                        .map_err(|error| error.to_string())?,
                    label: row.label,
                    status: row.status,
                    size: row.size.into(),
                    unsaved: row.unsaved,
                    depth: row.depth,
                    kind: row.kind.into(),
                    expanded: row.expanded,
                    loading: row.loading,
                    error: row.error,
                    selected: row.selected,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            area: value.area.into(),
            focused: value.focused,
            title: value.title,
            total_rows: value.total_rows,
            legend: value.legend,
            selected: value.selected,
            jump_active: value.jump_active,
            rows,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OverlaySnapshot {
    pub kind: OverlayKind,
    pub purpose: OverlayPurpose,
    pub input: OverlayInput,
    pub layout: OverlayLayout,
    pub actions: Vec<OverlayAction>,
    #[serde(default)]
    pub legend: Vec<OverlayAction>,
    pub title: String,
    pub query: String,
    #[serde(default)]
    pub query_placeholder: String,
    #[serde(default)]
    pub column_header: Option<OverlayColumnHeader>,
    pub rows: Vec<OverlayRow>,
    pub selected: Option<usize>,
    pub scroll_anchor: Option<usize>,
    pub row_offset: usize,
    pub message: Option<String>,
    pub omitted_rows: usize,
    pub total_rows: usize,
    pub query_cursor: Option<usize>,
    pub show_preview: bool,
    pub preview_title: Option<String>,
    pub preview: Option<OverlayPreview>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OverlayColumnHeader {
    pub label: String,
    pub detail: String,
    pub trailing_detail: String,
}

impl From<core::OverlayColumnHeader> for OverlayColumnHeader {
    fn from(value: core::OverlayColumnHeader) -> Self {
        Self {
            label: value.label,
            detail: value.detail,
            trailing_detail: value.trailing_detail,
        }
    }
}

impl From<OverlayColumnHeader> for core::OverlayColumnHeader {
    fn from(value: OverlayColumnHeader) -> Self {
        Self {
            label: value.label,
            detail: value.detail,
            trailing_detail: value.trailing_detail,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OverlayAction {
    pub key_hint: String,
    pub label: String,
}

impl From<core::OverlayAction> for OverlayAction {
    fn from(value: core::OverlayAction) -> Self {
        Self {
            key_hint: value.key_hint,
            label: value.label,
        }
    }
}

impl From<OverlayAction> for core::OverlayAction {
    fn from(value: OverlayAction) -> Self {
        Self {
            key_hint: value.key_hint,
            label: value.label,
        }
    }
}

impl From<core::OverlaySnapshot> for OverlaySnapshot {
    fn from(value: core::OverlaySnapshot) -> Self {
        Self {
            kind: value.kind.into(),
            purpose: value.purpose.into(),
            input: value.input.into(),
            layout: value.layout.into(),
            actions: value.actions.into_iter().map(Into::into).collect(),
            legend: value.legend.into_iter().map(Into::into).collect(),
            title: value.title,
            query: value.query,
            query_placeholder: value.query_placeholder,
            column_header: value.column_header.map(Into::into),
            rows: value.rows.into_iter().map(Into::into).collect(),
            selected: value.selected,
            scroll_anchor: value.scroll_anchor,
            row_offset: value.row_offset,
            message: value.message,
            omitted_rows: value.omitted_rows,
            total_rows: value.total_rows,
            query_cursor: value.query_cursor,
            show_preview: value.show_preview,
            preview_title: value.preview_title,
            preview: value.preview.map(Into::into),
        }
    }
}

impl TryFrom<OverlaySnapshot> for core::OverlaySnapshot {
    type Error = String;
    fn try_from(value: OverlaySnapshot) -> Result<Self, Self::Error> {
        Ok(Self {
            kind: value.kind.into(),
            purpose: value.purpose.into(),
            input: value.input.into(),
            layout: value.layout.into(),
            actions: value.actions.into_iter().map(Into::into).collect(),
            legend: value.legend.into_iter().map(Into::into).collect(),
            title: value.title,
            query: value.query,
            query_placeholder: value.query_placeholder,
            column_header: value.column_header.map(Into::into),
            rows: value
                .rows
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            selected: value.selected,
            scroll_anchor: value.scroll_anchor,
            row_offset: value.row_offset,
            message: value.message,
            omitted_rows: value.omitted_rows,
            total_rows: value.total_rows,
            query_cursor: value.query_cursor,
            show_preview: value.show_preview,
            preview_title: value.preview_title,
            preview: value.preview.map(Into::into),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct OverlayRow {
    pub heading: bool,
    pub identity: OverlayIdentity,
    pub label: String,
    pub detail: String,
    #[serde(default)]
    pub trailing_detail: String,
    pub available: bool,
    pub dimmed: bool,
    #[serde(default)]
    pub muted: Vec<usize>,
    pub emphasis: Vec<usize>,
    #[serde(default)]
    pub detail_emphasis: Vec<usize>,
    #[serde(default)]
    pub tints: Vec<TintedRun>,
    #[serde(default)]
    pub elide_from: Option<usize>,
}

unit_enum!(
    RowTint,
    core::RowTint,
    [
        File, Explorer, Generated, Scratch, Terminal, Modified, Stale, ReadOnly, Exited, Unread,
        Bell
    ]
);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TintedRun {
    pub trailing: bool,
    pub start: usize,
    pub len: usize,
    pub tint: RowTint,
}

impl From<core::TintedRun> for TintedRun {
    fn from(value: core::TintedRun) -> Self {
        Self {
            trailing: value.trailing,
            start: value.start,
            len: value.len,
            tint: value.tint.into(),
        }
    }
}

impl From<TintedRun> for core::TintedRun {
    fn from(value: TintedRun) -> Self {
        Self {
            trailing: value.trailing,
            start: value.start,
            len: value.len,
            tint: value.tint.into(),
        }
    }
}

impl From<core::OverlayRow> for OverlayRow {
    fn from(value: core::OverlayRow) -> Self {
        Self {
            heading: value.heading,
            identity: value.identity.into(),
            label: value.label,
            detail: value.detail,
            trailing_detail: value.trailing_detail,
            available: value.available,
            dimmed: value.dimmed,
            muted: value.muted,
            emphasis: value.emphasis,
            detail_emphasis: value.detail_emphasis,
            tints: value.tints.into_iter().map(Into::into).collect(),
            elide_from: value.elide_from,
        }
    }
}
impl TryFrom<OverlayRow> for core::OverlayRow {
    type Error = String;
    fn try_from(value: OverlayRow) -> Result<Self, Self::Error> {
        Ok(Self {
            heading: value.heading,
            identity: value.identity.try_into()?,
            label: value.label,
            detail: value.detail,
            trailing_detail: value.trailing_detail,
            available: value.available,
            dimmed: value.dimmed,
            muted: value.muted,
            emphasis: value.emphasis,
            detail_emphasis: value.detail_emphasis,
            tints: value.tints.into_iter().map(Into::into).collect(),
            elide_from: value.elide_from,
        })
    }
}

#[cfg(test)]
#[path = "tests/frame_damage.rs"]
mod damage_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_maximized_view_survives_the_wire() {
        use crate::app::MaximizedView as Core;
        for view in [Core::Zen, Core::ZenLeft, Core::ZenRight, Core::Fullscreen] {
            let encoded = serde_json::to_string(&MaximizedView::from(view)).unwrap();
            let decoded: MaximizedView = serde_json::from_str(&encoded).unwrap();
            assert_eq!(Core::from(decoded), view, "{encoded}");
        }
    }

    pub(super) fn terminal_frame(id: u64, revision: u64, character: char) -> HostFrame {
        let (_, theme) = crate::config::Config::default().startup_theme().unwrap();
        let status = StatusSnapshot {
            mode: Mode::Normal,
            mode_display_name: "NOR".into(),
            workspace_number: None,
            workspace_directory: "/workspace".to_owned(),
            working_directory: None,
            dirty: false,
            external_file_status: ExternalFileStatus::Synchronized,
            read_only: false,
            cursor: Position::default(),
            soft_wrap: false,
            line_count: 1,
            selection_count: 1,
            lsp_summary: None,
            git_summary: None,
            long_running_action: None,
            notification_counts: NotificationCounts::default(),
            interaction_line: String::new(),
            interaction_line_error: false,
            prompt_cursor_column: None,
        };
        HostFrame {
            id: FrameId::from_raw(id),
            active_buffer: BufferId(1),
            active_revision: BufferRevision(1),
            editor: EditorSnapshot {
                directory_tree: None,
                session_strip: None,
                pane_drop: None,
                resize: None,
                pointer_bindings: *crate::keymap::pointer_actions::Bindings::default().masks(),
                window_bindings: Vec::new(),
                window_authored: 0,
                window_guard: 0,
                window_choices: Vec::new(),
                preview_bindings: Vec::new(),
                preview_fallback: Vec::new(),
                preview_source: None,
                preview_terminal: None,
                preview_structural: false,
                preview_unavailable: false,
                geometry: FrameGeometry::default(),
                theme: theme.into(),
                focus: None,
                inactive_theme: None,
                terminal_theme_colors: true,
                native_cursor: false,
                preview_theme_colors: true,
                mode: Mode::Normal,
                panes: vec![PaneSnapshot {
                    compact: false,
                    left_separator: false,
                    preview: None,
                    media: None,
                    pane_id: 1,
                    area: Rect::default(),
                    body: Rect::default(),
                    active: true,
                    jump_active: false,
                    dimmed: false,
                    drawable: true,
                    title: PaneTitle {
                        name: "terminal".to_owned(),
                        dirty: false,
                        external_file_status: ExternalFileStatus::Synchronized,
                        read_only: false,
                        maximized: None,
                    },
                    line_numbers: false,
                    relative_line_origin: None,
                    line_digits: 0,
                    signs: false,
                    changes: false,
                    text_width: 1,
                    gutter_width: 0,
                    content_indent: 0,
                    scroll_row: 0,
                    scroll_wrap: 0,
                    wrap_width: 1,
                    cursor_screen_row: None,
                    rows: Vec::new(),
                    terminal: Some(TerminalView {
                        revision,
                        columns: 1,
                        rows: vec![vec![TerminalCell {
                            character,
                            combining: Vec::new(),
                            width: 1,
                            foreground: TerminalColor::Default,
                            background: TerminalColor::Default,
                            attributes: 0,
                        }]],
                        line_ids: vec![Some(1)],
                        cursor: Some((0, 0)),
                        scrollback: 0,
                        live: true,
                        review: false,
                        newer_output: false,
                        highlights: Vec::new(),
                    }),
                }],
                status,
            },
            overlays: Vec::new(),
        }
    }

    #[test]
    fn terminal_palette_changes_require_complete_frames_and_round_trip_indices() {
        let mut base = terminal_frame(1, 1, 'x');
        let cell = &mut base.editor.panes[0].terminal.as_mut().unwrap().rows[0][0];
        cell.foreground = TerminalColor::Indexed(1);
        cell.background = TerminalColor::Indexed(14);
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.editor.terminal_theme_colors = false;
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        let wire = serde_json::to_vec(&next).unwrap();
        let decoded: HostFrame = serde_json::from_slice(&wire).unwrap();
        let core: crate::workspace::HostFrame = decoded.try_into().unwrap();
        assert!(!core.editor.terminal_theme_colors);
        let cell = core.editor.panes[0].terminal.as_ref().unwrap().rows[0][0];
        assert_eq!(cell.foreground, crate::terminal::Color::Indexed(1));
        assert_eq!(cell.background, crate::terminal::Color::Indexed(14));
        assert_eq!(
            core.editor.theme.terminal,
            crate::config::Config::default()
                .startup_theme()
                .unwrap()
                .1
                .terminal
        );
        next.editor.terminal_theme_colors = true;
        next.editor.theme.terminal[1] = Color::Rgb(1, 2, 3);
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
    }

    #[test]
    fn focus_settings_round_trip_and_invalidate_damage() {
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        next.editor.focus = Some((2, 12, 25, 15, None));
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        let core: crate::workspace::HostFrame = next.clone().try_into().unwrap();
        assert_eq!(HostFrame::from(core).editor.focus, next.editor.focus);
        for settings in [
            (2, 0, 25, 15, None),
            (2, 12, 101, 15, None),
            (2, 12, 25, 101, None),
        ] {
            next.editor.focus = Some(settings);
            assert!(crate::workspace::HostFrame::try_from(next.clone()).is_err());
        }
    }

    #[test]
    fn inactive_theme_round_trips_and_invalidates_both_damage_paths() {
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        next.editor.inactive_theme = Some(
            crate::config::Config::default()
                .resolve_theme("light")
                .unwrap()
                .into(),
        );
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        let wire = serde_json::to_vec(&next).unwrap();
        let decoded: HostFrame = serde_json::from_slice(&wire).unwrap();
        let core: crate::workspace::HostFrame = decoded.try_into().unwrap();
        assert_eq!(
            HostFrame::from(core).editor.inactive_theme,
            next.editor.inactive_theme
        );
    }

    #[test]
    fn preview_theme_setting_requires_complete_frames_and_round_trips() {
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.editor.preview_theme_colors = false;
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        let wire = serde_json::to_vec(&next).unwrap();
        let decoded: HostFrame = serde_json::from_slice(&wire).unwrap();
        let core: crate::workspace::HostFrame = decoded.try_into().unwrap();
        assert!(!core.editor.preview_theme_colors);
        let wire = HostFrame::from(core);
        assert!(!wire.editor.preview_theme_colors);
    }

    fn path_frame(bytes: Vec<u8>) -> HostFrame {
        let mut frame = terminal_frame(1, 1, 'x');
        frame.overlays.push(OverlaySnapshot {
            kind: OverlayKind::FilePicker,
            purpose: OverlayPurpose::Picker,
            input: OverlayInput::Filter,
            layout: OverlayLayout::Standard,
            actions: Vec::new(),
            legend: Vec::new(),
            title: "Files".to_owned(),
            query: String::new(),
            query_placeholder: String::new(),
            column_header: None,
            rows: vec![OverlayRow {
                heading: false,
                identity: OverlayIdentity::Path(bytes),
                label: "file".to_owned(),
                detail: String::new(),
                trailing_detail: String::new(),
                available: true,
                dimmed: false,
                muted: Vec::new(),
                emphasis: Vec::new(),
                detail_emphasis: Vec::new(),
                tints: Vec::new(),
                elide_from: None,
            }],
            selected: Some(0),
            scroll_anchor: None,
            row_offset: 0,
            message: None,
            omitted_rows: 0,
            total_rows: 1,
            query_cursor: None,
            show_preview: false,
            preview_title: None,
            preview: None,
        });
        frame
    }

    #[test]
    fn received_frame_paths_round_trip_losslessly_through_core_conversion() {
        let path = std::path::PathBuf::from("literal [file] caf\u{e9} \u{1f600}");
        let mut paths = vec![path];
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            paths.push(std::ffi::OsString::from_wide(&[67, 58, 92, 0xd800]).into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            paths.push(std::ffi::OsString::from_vec(vec![b'/', 0xff, 0x80]).into());
        }
        for path in paths {
            let frame = path_frame(encode_path(&path));
            let received: HostFrame =
                serde_json::from_slice(&serde_json::to_vec(&frame).unwrap()).unwrap();
            let core = CoreHostFrame::try_from(received).unwrap();
            assert_eq!(
                core.overlays[0].rows[0].identity,
                core::OverlayIdentity::Path(path)
            );
            assert_eq!(HostFrame::from(core), frame);
        }
    }

    #[test]
    fn malformed_frame_paths_fail_wire_admission_and_entire_core_conversion() {
        let invalid = [Vec::new(), vec![65; super::super::MAX_PATH_BYTES + 2]];
        for bytes in invalid {
            assert_invalid_frame_path(bytes);
        }
        #[cfg(windows)]
        assert_invalid_frame_path(vec![65, 0, 66]);
    }

    fn assert_invalid_frame_path(bytes: Vec<u8>) {
        let frame = path_frame(bytes);
        let wire = serde_json::to_vec(&frame).unwrap();
        assert!(serde_json::from_slice::<HostFrame>(&wire).is_err());
        let response = super::super::HostResponse::Frame {
            frame: Box::new(frame.clone()),
        };
        assert!(
            serde_json::from_slice::<super::super::HostResponse>(
                &serde_json::to_vec(&response).unwrap()
            )
            .is_err()
        );
        assert!(CoreHostFrame::try_from(frame).is_err());
    }

    #[test]
    fn changed_session_strip_requires_full_frame_even_when_terminal_rows_match() {
        let mut base = terminal_frame(1, 1, 'x');
        base.editor.session_strip = Some(SessionStripSnapshot {
            entries: vec![SessionStripEntry {
                name: "main".to_owned(),
                number: Some(1),
                current: true,
                health_unknown: false,
                unread: false,
                bell: false,
            }],
        });
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.editor.session_strip.as_mut().unwrap().entries[0].unread = true;
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        let wire = serde_json::to_vec(&next).unwrap();
        let decoded: HostFrame = serde_json::from_slice(&wire).unwrap();
        assert_eq!(decoded.editor.session_strip, next.editor.session_strip);
    }

    #[test]
    fn a_moved_pane_drop_preview_requires_a_full_frame() {
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.editor.pane_drop = Some(Rect {
            x: 0,
            y: 0,
            width: 40,
            height: 20,
        });
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        let wire = serde_json::to_vec(&next).unwrap();
        let decoded: HostFrame = serde_json::from_slice(&wire).unwrap();
        assert_eq!(decoded.editor.pane_drop, next.editor.pane_drop);
    }

    #[test]
    fn resize_preview_round_trips_and_invalidates_both_damage_paths() {
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        next.editor.resize = Some(ResizeSnapshot {
            fade: 255,
            panes: vec![ResizePaneSnapshot {
                area: Rect {
                    x: 0,
                    y: 0,
                    width: 40,
                    height: 20,
                },
                title: "[terminal #1] shell".into(),
                active: true,
            }],
            selected_edge: Some(Rect {
                x: 39,
                y: 0,
                width: 1,
                height: 20,
            }),
            controls: "Tab edge".into(),
            decisions: "Enter apply · Esc cancel".into(),
            detail: "Right edge".into(),
        });
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        let decoded: HostFrame =
            serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        let core: CoreHostFrame = decoded.try_into().unwrap();
        let round_trip: HostFrame = core.into();
        assert_eq!(round_trip.editor.resize, next.editor.resize);
        let mut moved = next.clone();
        moved
            .editor
            .resize
            .as_mut()
            .unwrap()
            .selected_edge
            .as_mut()
            .unwrap()
            .x += 1;
        assert!(TerminalDamageFrame::between(&next, &moved).is_none());
        assert!(EditorDamageFrame::between(&next, &moved).is_none());
    }

    #[test]
    fn changed_pane_bindings_require_a_full_frame_and_round_trip() {
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.editor.pointer_bindings[0][3] = 0;
        next.editor.pointer_bindings[0][4] = 1;
        next.editor.pointer_bindings[1][3] = 1 << 6;
        next.editor.pointer_bindings[1][5] = 1 << 7;
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        let wire = serde_json::to_vec(&next).unwrap();
        let decoded: HostFrame = serde_json::from_slice(&wire).unwrap();
        let editor: core::EditorSnapshot = decoded.editor.try_into().unwrap();
        assert_eq!(editor.pointer_bindings.pane_gestures().move_pane, [0, 1, 0]);
        assert_eq!(
            editor.pointer_bindings.pane_gestures().extend_pane,
            [1 << 6, 0, 1 << 7]
        );
        next.editor.pointer_bindings[0][3] = 1 << 6;
        assert!(core::EditorSnapshot::try_from(next.editor).is_err());
    }

    #[test]
    fn nonpane_pointer_maps_force_full_publication_and_reject_invalid_owner_masks() {
        use crate::keymap::pointer_actions::{Action, Trigger};
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        next.editor.pointer_bindings[Action::Copy as usize] = [0; 14];
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        let decoded: HostFrame =
            serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        let editor: core::EditorSnapshot = decoded.editor.try_into().unwrap();
        assert_eq!(editor.pointer_bindings.label(Action::Copy), "unbound");
        let mut invalid = next.editor.clone();
        invalid.pointer_bindings[Action::Select as usize][Trigger::WheelUp as usize] = 1;
        assert!(core::EditorSnapshot::try_from(invalid).is_err());
        next.editor.pointer_bindings[Action::Extend as usize][Trigger::LeftDrag as usize] |= 1;
        assert!(core::EditorSnapshot::try_from(next.editor).is_err());
    }

    #[test]
    fn window_bindings_force_full_publication_and_validate_the_wire_projection() {
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        let binding = WindowBinding {
            key: crate::input::KeyStroke::plain(crate::input::KeyCode::Function(8)).into(),
            action: WindowAction::FontIncrease,
        };
        next.editor.window_bindings = vec![binding];
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        let decoded: HostFrame =
            serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        let editor = core::EditorSnapshot::try_from(decoded.editor).unwrap();
        assert_eq!(
            editor
                .window_bindings
                .lookup(crate::input::KeyStroke::plain(
                    crate::input::KeyCode::Function(8)
                )),
            Some(crate::keymap::native_window::Action::FontSize(1))
        );
        assert_eq!(EditorSnapshot::from(editor).window_bindings, vec![binding]);
        for entries in [
            vec![binding; 2],
            vec![binding; 97],
            vec![WindowBinding {
                key: super::super::input::KeyStroke {
                    modifiers: 128,
                    ..binding.key
                },
                ..binding
            }],
            vec![WindowBinding {
                key: crate::input::KeyStroke::char('x').into(),
                ..binding
            }],
        ] {
            let mut editor = next.editor.clone();
            editor.window_bindings = entries;
            assert!(core::EditorSnapshot::try_from(editor).is_err());
        }
        let mut wire = serde_json::to_value(&next).unwrap();
        wire["editor"]["window_bindings"][0]["action"] = serde_json::json!("Unknown");
        assert!(serde_json::from_value::<HostFrame>(wire).is_err());
    }

    #[test]
    fn window_guard_choices_travel_bounded_and_keep_their_keys_from_authored_bindings() {
        use crate::input::{KeyCode, KeyStroke, Modifiers};
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        let ctrl_r = KeyStroke::new(KeyCode::Char('r'), Modifiers::CONTROL).canonical_for_binding();
        next.editor.window_bindings = vec![WindowBinding {
            key: ctrl_r.into(),
            action: WindowAction::FontIncrease,
        }];
        next.editor.window_authored = 1;
        next.editor.window_guard = crate::keymap::native_window::Bindings::GUARD_PATH_CHOICE;
        next.editor.window_choices = vec!['r', 's'];
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        let decoded: HostFrame =
            serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        let editor = core::EditorSnapshot::try_from(decoded.editor).unwrap();
        assert_eq!(editor.window_bindings.choices(), ['r', 's']);
        assert_eq!(
            editor.window_bindings.lookup(ctrl_r),
            None,
            "the menu's key"
        );
        // Without the choice, the authored key is the window's again.
        let mut other = next.editor.clone();
        other.window_choices = vec!['s'];
        let editor = core::EditorSnapshot::try_from(other).unwrap();
        assert_eq!(
            editor.window_bindings.lookup(ctrl_r),
            Some(crate::keymap::native_window::Action::FontSize(1))
        );
        for choices in [vec!['r'; 9], vec!['-'], vec!['é']] {
            let mut editor = next.editor.clone();
            editor.window_choices = choices;
            assert!(core::EditorSnapshot::try_from(editor).is_err());
        }
    }

    #[test]
    fn preview_projection_round_trip_and_policy_changes_require_full_frames() {
        use crate::{
            input::{KeyCode, KeyStroke},
            keymap::{
                KeySequence,
                native_preview::{Action, Bindings},
            },
        };
        let base = terminal_frame(1, 1, 'x');
        let mut next = base.clone();
        let map = Bindings::from_entries(
            vec![(
                KeySequence::from(KeyStroke::plain(KeyCode::Function(8))),
                Action::ZoomIn,
            )],
            vec![(KeyStroke::plain(KeyCode::Escape), Action::Back)],
        )
        .unwrap();
        let mut editor = core::EditorSnapshot::try_from(next.editor).unwrap();
        editor.preview_bindings = map.clone();
        editor.preview_source = Some((2, 7));
        next.editor = editor.into();
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        let decoded: HostFrame =
            serde_json::from_slice(&serde_json::to_vec(&next).unwrap()).unwrap();
        let decoded = core::EditorSnapshot::try_from(decoded.editor).unwrap();
        assert_eq!(decoded.preview_bindings, map);
        assert_eq!(decoded.preview_source, Some((2, 7)));
        let mut terminal_change = next.clone();
        terminal_change.editor.preview_terminal = Some((3, 19));
        assert!(TerminalDamageFrame::between(&next, &terminal_change).is_none());
        assert!(EditorDamageFrame::between(&next, &terminal_change).is_none());
        let decoded: HostFrame =
            serde_json::from_slice(&serde_json::to_vec(&terminal_change).unwrap()).unwrap();
        assert_eq!(
            core::EditorSnapshot::try_from(decoded.editor)
                .unwrap()
                .preview_terminal,
            Some((3, 19))
        );
        for mutation in 0..5 {
            let mut editor = next.editor.clone();
            match mutation {
                0 => editor.preview_bindings[0].action = 255,
                1 => editor.preview_bindings[0].keys[0].modifiers = 128,
                2 => editor
                    .preview_bindings
                    .push(editor.preview_bindings[0].clone()),
                3 => editor.preview_fallback[0]
                    .keys
                    .push(KeyStroke::char('x').into()),
                4 => editor.preview_bindings[0].keys = vec![KeyStroke::char('x').into(); 9],
                _ => unreachable!(),
            }
            assert!(core::EditorSnapshot::try_from(editor).is_err());
        }
        let mut source_change = next.clone();
        source_change.editor.preview_source = Some((2, 8));
        assert!(TerminalDamageFrame::between(&next, &source_change).is_none());
        assert!(EditorDamageFrame::between(&next, &source_change).is_none());
    }

    #[test]
    fn preview_wire_budget_leaves_room_for_terminal_geometry() {
        use crate::input::{KeyCode, KeyStroke, Modifiers};
        use crate::keymap::{
            KeySequence,
            native_preview::{Action, Bindings},
        };
        let entries = (0..Bindings::MAX_ENTRIES)
            .map(|index| {
                let mut keys = vec![
                    KeyStroke::new(
                        KeyCode::Char('\u{10ffff}'),
                        Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER
                    );
                    8
                ];
                keys[0] = KeyStroke::plain(KeyCode::Function((index % 256) as u8));
                keys[1] = KeyStroke::plain(KeyCode::Function((index / 256) as u8));
                (KeySequence::new(keys), Action::Down)
            })
            .collect();
        let fallback = (0..Bindings::MAX_FALLBACK)
            .map(|index| {
                (
                    KeyStroke::new(
                        KeyCode::Function((index / 64) as u8),
                        Modifiers::from_bits((index % 64) as u8).unwrap(),
                    ),
                    Action::Forward,
                )
            })
            .collect();
        let map = Bindings::from_entries(entries, fallback).unwrap();
        let mut editor = core::EditorSnapshot::try_from(terminal_frame(1, 1, 'x').editor).unwrap();
        editor.preview_bindings = map;
        let editor = EditorSnapshot::from(editor);
        assert!(serde_json::to_vec(&editor).unwrap().len() < 256 * 1024);
        let mut oversized = editor.clone();
        oversized
            .preview_bindings
            .push(oversized.preview_bindings[0].clone());
        assert!(core::EditorSnapshot::try_from(oversized).is_err());
        let mut unavailable = editor;
        unavailable.preview_unavailable = true;
        assert!(core::EditorSnapshot::try_from(unavailable).is_err());
    }

    #[test]
    fn terminal_row_damage_is_generated_and_applied_from_an_exact_base() {
        let base = terminal_frame(7, 10, 'a');
        let next = terminal_frame(8, 11, 'b');

        let damage = TerminalDamageFrame::between(&base, &next)
            .expect("a terminal-only row change should use damage");
        assert_eq!(damage.base, base.id);
        assert_eq!(damage.id, next.id);
        assert_eq!(damage.panes.len(), 1);
        assert_eq!(damage.panes[0].rows.len(), 1);

        let mut applied = base;
        assert!(damage.apply(&mut applied));
        assert_eq!(applied, next);
    }

    pub(super) fn editor_frame(id: u64) -> HostFrame {
        let mut frame = terminal_frame(id, 1, 'x');
        let pane = &mut frame.editor.panes[0];
        pane.terminal = None;
        pane.rows = vec![SnapshotRow::Placeholder; 12];
        pane.cursor_screen_row = Some(0);
        frame
    }

    #[test]
    fn terminal_damage_requires_full_frame_when_a_file_pane_title_changes() {
        let mut base = terminal_frame(1, 1, 'x');
        let mut file = editor_frame(1).editor.panes.remove(0);
        file.pane_id = 2;
        file.active = false;
        file.title.name = "[file] /workspace/NOTICE".into();
        base.editor.panes.push(file);

        let mut numbered = base.clone();
        numbered.id = FrameId::from_raw(2);
        numbered.editor.panes[0].title.name = "1".into();
        numbered.editor.panes[1].title.name = "2".into();
        // Opening and cancelling the directory-tree destination chooser must
        // publish both titles, even when the terminal has no new output.
        assert!(TerminalDamageFrame::between(&base, &numbered).is_none());
        assert!(TerminalDamageFrame::between(&numbered, &base).is_none());

        // Buffer markers are title changes too, including during PTY output.
        for marker in 0..3 {
            let mut next = base.clone();
            next.id = FrameId::from_raw(2);
            match marker {
                0 => next.editor.panes[1].title.dirty = true,
                1 => next.editor.panes[1].title.read_only = true,
                _ => next.editor.panes[1].title.name = "[file] /workspace/renamed".into(),
            }
            let terminal = next.editor.panes[0].terminal.as_mut().unwrap();
            terminal.revision += 1;
            terminal.rows[0][0].character = 'y';
            assert!(TerminalDamageFrame::between(&base, &next).is_none());
        }

        // A terminal's own title still travels in a compact update alongside
        // an unchanged file pane.
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.editor.panes[0].title.name = "renamed terminal".into();
        let damage = TerminalDamageFrame::between(&base, &next).unwrap();
        assert!(damage.panes[0].rows.is_empty());
        let mut received = base;
        assert!(damage.apply(&mut received));
        assert_eq!(received, next);
    }

    #[test]
    fn relative_line_numbers_round_trip_and_cursor_movement_repaints_gutters() {
        let mut base = editor_frame(10);
        base.editor.panes[0].relative_line_origin = Some(42);
        let wire: HostFrame = serde_json::from_slice(&serde_json::to_vec(&base).unwrap()).unwrap();
        assert_eq!(wire, base);
        let core = crate::snapshot::EditorSnapshot::try_from(wire.editor.clone()).unwrap();
        assert_eq!(core.panes[0].relative_line_origin, Some(42));
        assert_eq!(EditorSnapshot::from(core), wire.editor);
        let mut next = base.clone();
        next.id = FrameId::from_raw(11);
        next.editor.panes[0].relative_line_origin = Some(43);
        assert!(EditorDamageFrame::between(&base, &next).is_none());
    }

    #[test]
    fn editor_damage_round_trips_cursor_selection_and_status_from_exact_base() {
        let base = editor_frame(10);
        let mut next = base.clone();
        next.id = FrameId::from_raw(11);
        next.editor.panes[0].cursor_screen_row = Some(1);
        next.editor.panes[0].rows[0] = SnapshotRow::Filler;
        next.editor.panes[0].rows[1] = SnapshotRow::Padding;
        next.editor.status.selection_count += 1;
        let damage = EditorDamageFrame::between(&base, &next).unwrap();
        assert_eq!(damage.base, base.id);
        assert_eq!(damage.panes[0].rows.len(), 2);
        assert!(
            serde_json::to_vec(&damage).unwrap().len() < serde_json::to_vec(&next).unwrap().len()
        );
        let wire: EditorDamageFrame =
            serde_json::from_slice(&serde_json::to_vec(&damage).unwrap()).unwrap();
        let mut received = base.clone();
        assert!(wire.apply(&mut received));
        assert_eq!(received, next);
        let mut invalid = wire.clone();
        invalid.panes[0].rows[0].row = 100;
        let mut unchanged = base.clone();
        assert!(!invalid.apply(&mut unchanged));
        assert_eq!(unchanged, base);
        let mut stale = base;
        stale.id = FrameId::from_raw(9);
        assert!(!wire.apply(&mut stale));
        assert_eq!(stale.id.get(), 9);
    }

    #[test]
    fn editor_damage_carries_an_edited_row_its_revision_and_the_unsaved_marker() {
        let mut base = editor_frame(10);
        let mut sibling = base.editor.panes[0].clone();
        sibling.pane_id = 2;
        sibling.active = false;
        base.editor.panes.push(sibling);
        let mut next = base.clone();
        next.id = FrameId::from_raw(11);
        next.active_revision = BufferRevision(base.active_revision.get() + 1);
        next.editor.panes[0].rows[0] = SnapshotRow::Filler;
        next.editor.panes[0].title.dirty = true;
        next.editor.status.dirty = true;
        let damage = EditorDamageFrame::between(&base, &next).unwrap();
        assert_eq!(damage.panes.len(), 1, "the unedited pane is not sent");
        assert_eq!(damage.panes[0].rows.len(), 1);
        let wire: EditorDamageFrame =
            serde_json::from_slice(&serde_json::to_vec(&damage).unwrap()).unwrap();
        let mut received = base.clone();
        assert!(wire.apply(&mut received));
        assert_eq!(received, next);

        // A later edit leaves the marker as it is, so no title is sent again.
        let mut later = next.clone();
        later.id = FrameId::from_raw(12);
        later.active_revision = BufferRevision(next.active_revision.get() + 1);
        later.editor.panes[0].rows[0] = SnapshotRow::Padding;
        let damage = EditorDamageFrame::between(&next, &later).unwrap();
        assert_eq!(damage.panes[0].title, None);
        assert!(damage.apply(&mut received));
        assert_eq!(received, later);

        // A title can change alone, as when another pane's buffer is saved.
        let mut titled = later.clone();
        titled.id = FrameId::from_raw(13);
        titled.editor.panes[1].title.name = "renamed".to_owned();
        let damage = EditorDamageFrame::between(&later, &titled).unwrap();
        assert!(damage.apply(&mut received));
        assert_eq!(received, titled);

        // Typing can open a completion list, change it, and close it again.
        let overlay = path_frame(encode_path(std::path::Path::new("file"))).overlays;
        let mut listed = titled.clone();
        listed.id = FrameId::from_raw(14);
        listed.overlays = overlay;
        let damage = EditorDamageFrame::between(&titled, &listed).unwrap();
        assert!(damage.panes.is_empty());
        assert!(damage.apply(&mut received));
        assert_eq!(received, listed);
        let mut unlisted = listed.clone();
        unlisted.id = FrameId::from_raw(15);
        unlisted.overlays.clear();
        let damage = EditorDamageFrame::between(&listed, &unlisted).unwrap();
        assert_eq!(damage.overlays, Some(Vec::new()));
        assert!(damage.apply(&mut received));
        assert_eq!(received, unlisted);

        // Damage for another base changes nothing, revision included.
        let mut stale = base.clone();
        assert!(!damage.apply(&mut stale));
        assert_eq!(stale, base);
    }

    #[test]
    fn editor_damage_requires_full_frame_for_buffer_scroll_geometry_and_broad_repaint() {
        let base = editor_frame(1);
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.active_buffer = BufferId(2);
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        next = base.clone();
        next.editor.panes[0].preview = Some(DocumentPreview {
            generation: 1,
            source: 1,
            selection_only: false,
            text: "# Title".to_owned(),
            language: "markdown".to_owned(),
            path: None,
        });
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        next = base.clone();
        next.editor.panes[0].compact = true;
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        next = base.clone();
        next.editor.panes[0].scroll_row += 1;
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        next = base.clone();
        next.editor.geometry.screen.width += 1;
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        next = base.clone();
        next.editor.directory_tree = Some(DirectoryTreeSnapshot {
            jump_active: false,
            area: crate::layout::Rect::default().into(),
            title: "Files".into(),
            rows: Vec::new(),
            selected: None,
            focused: false,
            legend: Vec::new(),
            total_rows: 0,
        });
        assert!(EditorDamageFrame::between(&base, &next).is_none());
        assert!(TerminalDamageFrame::between(&base, &next).is_none());
        next = base.clone();
        next.editor.panes[0].rows.fill(SnapshotRow::Filler);
        assert!(EditorDamageFrame::between(&base, &next).is_none());
    }

    #[test]
    fn tall_directory_tree_frames_round_trip_within_the_shared_row_bound() {
        let core = crate::snapshot::DirectoryTreeSnapshot {
            jump_active: false,
            area: crate::layout::Rect {
                x: 0,
                y: 0,
                width: 28,
                height: 300,
            },
            focused: true,
            title: "project".into(),
            total_rows: 271,
            legend: Vec::new(),
            selected: Some(270),
            rows: (0..271)
                .map(|index| crate::snapshot::DirectoryTreeRowSnapshot {
                    jump_label: [None; 2],
                    path: (index > 0)
                        .then(|| std::path::PathBuf::from(format!("/project/file-{index}"))),
                    status: Some('M'),
                    size: match index % 3 {
                        0 => crate::snapshot::RowSize::None,
                        1 => crate::snapshot::RowSize::Label("binary".into()),
                        _ => crate::snapshot::RowSize::Lines {
                            added: index,
                            removed: 2,
                        },
                    },
                    unsaved: index % 2 == 0,
                    label: format!("file-{index}"),
                    depth: 1,
                    kind: crate::fs_plan::EntryKind::File,
                    expanded: false,
                    loading: false,
                    error: None,
                    selected: index == 270,
                })
                .collect(),
        };
        let wire: DirectoryTreeSnapshot = core.clone().into();
        assert_eq!(
            crate::snapshot::DirectoryTreeSnapshot::try_from(wire).unwrap(),
            core
        );
        let mut too_many: DirectoryTreeSnapshot = core.into();
        too_many.rows =
            vec![too_many.rows[0].clone(); crate::snapshot::MAX_DIRECTORY_TREE_SNAPSHOT_ROWS + 1];
        assert!(crate::snapshot::DirectoryTreeSnapshot::try_from(too_many).is_err());
    }

    #[test]
    fn changed_one_row_pane_does_not_retransmit_large_unchanged_sibling() {
        let mut base = editor_frame(1);
        let mut sibling = base.editor.panes[0].clone();
        sibling.pane_id = 2;
        sibling.active = false;
        base.editor.panes[0].rows.truncate(1);
        base.editor.panes.push(sibling);
        let mut next = base.clone();
        next.id = FrameId::from_raw(2);
        next.editor.panes[0].rows[0] = SnapshotRow::Filler;
        let damage = EditorDamageFrame::between(&base, &next).unwrap();
        assert_eq!(damage.panes.len(), 1);
        assert_eq!(damage.panes[0].rows.len(), 1);
        let mut received = base;
        assert!(damage.apply(&mut received));
        assert_eq!(received, next);
    }

    #[test]
    fn overlay_row_availability_survives_the_wire_round_trip() {
        let row = core::OverlayRow {
            heading: false,
            identity: core::OverlayIdentity::Text("Space l".to_owned()),
            label: "Space l".to_owned(),
            detail: "Language (LSP) · unavailable: no server".to_owned(),
            trailing_detail: "5min ago".to_owned(),
            available: false,
            dimmed: true,
            muted: vec![0, 1],
            emphasis: Vec::new(),
            detail_emphasis: vec![3, 4],
            tints: vec![
                core::TintedRun {
                    trailing: false,
                    start: 0,
                    len: 5,
                    tint: core::RowTint::File,
                },
                core::TintedRun {
                    trailing: true,
                    start: 0,
                    len: 4,
                    tint: core::RowTint::Stale,
                },
            ],
            elide_from: Some(6),
        };

        let wire = OverlayRow::from(row.clone());
        let encoded = serde_json::to_vec(&wire).unwrap();
        let decoded: OverlayRow = serde_json::from_slice(&encoded).unwrap();

        assert_eq!(core::OverlayRow::try_from(decoded).unwrap(), row);
    }

    #[test]
    fn overlay_column_header_survives_the_wire_round_trip() {
        let header = core::OverlayColumnHeader {
            label: "No. Name".to_owned(),
            detail: "Branch  Path".to_owned(),
            trailing_detail: "Last active".to_owned(),
        };

        let wire = OverlayColumnHeader::from(header.clone());
        let encoded = serde_json::to_vec(&wire).unwrap();
        let decoded: OverlayColumnHeader = serde_json::from_slice(&encoded).unwrap();

        assert_eq!(core::OverlayColumnHeader::from(decoded), header);
    }

    #[test]
    fn wire_enum_variants_and_terminal_damage_rejections_are_exhaustive() {
        assert_eq!(FrameId::from_raw(42).get(), 42);

        let previews = vec![
            core::OverlayPreview::Terminal(
                terminal_frame(1, 1, 'x').editor.panes[0]
                    .terminal
                    .clone()
                    .unwrap()
                    .into(),
            ),
            core::OverlayPreview::Text(vec!["text".to_owned()]),
            core::OverlayPreview::MatchedText {
                lines: vec!["match".to_owned()],
                emphasis: vec![0],
            },
            core::OverlayPreview::Snippet {
                lines: vec!["snippet".to_owned()],
                start_row: 1,
                focus_row: 2,
                emphasis: vec![0],
            },
            core::OverlayPreview::Binary,
            core::OverlayPreview::Unavailable("reason".to_owned()),
            core::OverlayPreview::Empty,
        ];
        for preview in previews {
            let wire = OverlayPreview::from(preview.clone());
            let bytes = serde_json::to_vec(&wire).unwrap();
            let decoded: OverlayPreview = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(core::OverlayPreview::from(decoded), preview);
        }

        let identities = vec![
            core::OverlayIdentity::Text("text".to_owned()),
            core::OverlayIdentity::Path(std::path::PathBuf::from("path")),
            core::OverlayIdentity::Index(7),
        ];
        for identity in identities {
            let wire = OverlayIdentity::from(identity.clone());
            assert_eq!(core::OverlayIdentity::try_from(wire).unwrap(), identity);
        }

        for kind in [
            crate::terminal::TerminalHighlightKind::Match,
            crate::terminal::TerminalHighlightKind::ActiveMatch,
            crate::terminal::TerminalHighlightKind::Selection,
            crate::terminal::TerminalHighlightKind::JumpLabelImmediate,
            crate::terminal::TerminalHighlightKind::JumpLabelPrefix,
            crate::terminal::TerminalHighlightKind::JumpLabelSuffix,
        ] {
            let wire = TerminalHighlightKind::from(kind);
            assert_eq!(crate::terminal::TerminalHighlightKind::from(wire), kind);
        }
        for color in [
            crate::terminal::Color::Default,
            crate::terminal::Color::Indexed(17),
            crate::terminal::Color::Rgb(1, 2, 3),
        ] {
            let wire = TerminalColor::from(color);
            assert_eq!(crate::terminal::Color::from(wire), color);
        }

        let base = terminal_frame(7, 10, 'a');
        let mut no_terminal = base.clone();
        no_terminal.editor.panes[0].terminal = None;
        assert!(TerminalDamageFrame::between(&base, &no_terminal).is_none());
        let mut no_panes = base.clone();
        no_panes.editor.panes.clear();
        assert!(TerminalDamageFrame::between(&base, &no_panes).is_none());

        let next = terminal_frame(8, 11, 'b');
        let damage = TerminalDamageFrame::between(&base, &next).unwrap();
        let mut stale_frame = base.clone();
        stale_frame.id = FrameId::from_raw(99);
        assert!(!damage.apply(&mut stale_frame));
        let mut stale_terminal = base.clone();
        stale_terminal.editor.panes[0]
            .terminal
            .as_mut()
            .unwrap()
            .revision = 99;
        assert!(!damage.apply(&mut stale_terminal));
        let mut invalid_row = damage.clone();
        invalid_row.panes[0].rows[0].row = 99;
        let mut unchanged = base.clone();
        assert!(!invalid_row.apply(&mut unchanged));
        assert_eq!(unchanged, base);
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum OverlayPreview {
    Terminal(TerminalView),
    Text(Vec<String>),
    MatchedText {
        lines: Vec<String>,
        emphasis: Vec<usize>,
    },
    Snippet {
        lines: Vec<String>,
        start_row: usize,
        focus_row: usize,
        emphasis: Vec<usize>,
    },
    Binary,
    Unavailable(String),
    Empty,
}
impl From<core::OverlayPreview> for OverlayPreview {
    fn from(value: core::OverlayPreview) -> Self {
        match value {
            core::OverlayPreview::Terminal(view) => Self::Terminal(view.into()),
            core::OverlayPreview::Text(rows) => Self::Text(rows),
            core::OverlayPreview::MatchedText { lines, emphasis } => {
                Self::MatchedText { lines, emphasis }
            }
            core::OverlayPreview::Snippet {
                lines,
                start_row,
                focus_row,
                emphasis,
            } => Self::Snippet {
                lines,
                start_row,
                focus_row,
                emphasis,
            },
            core::OverlayPreview::Binary => Self::Binary,
            core::OverlayPreview::Unavailable(reason) => Self::Unavailable(reason),
            core::OverlayPreview::Empty => Self::Empty,
        }
    }
}
impl From<OverlayPreview> for core::OverlayPreview {
    fn from(value: OverlayPreview) -> Self {
        match value {
            OverlayPreview::Terminal(view) => Self::Terminal(view.into()),
            OverlayPreview::Text(rows) => Self::Text(rows),
            OverlayPreview::MatchedText { lines, emphasis } => {
                Self::MatchedText { lines, emphasis }
            }
            OverlayPreview::Snippet {
                lines,
                start_row,
                focus_row,
                emphasis,
            } => Self::Snippet {
                lines,
                start_row,
                focus_row,
                emphasis,
            },
            OverlayPreview::Binary => Self::Binary,
            OverlayPreview::Unavailable(reason) => Self::Unavailable(reason),
            OverlayPreview::Empty => Self::Empty,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum OverlayIdentity {
    Text(String),
    Path(#[serde(deserialize_with = "super::deserialize_path")] Vec<u8>),
    Index(usize),
}
impl From<core::OverlayIdentity> for OverlayIdentity {
    fn from(value: core::OverlayIdentity) -> Self {
        match value {
            core::OverlayIdentity::Text(text) => Self::Text(text),
            core::OverlayIdentity::Path(path) => Self::Path(encode_path(&path)),
            core::OverlayIdentity::Index(index) => Self::Index(index),
        }
    }
}
impl TryFrom<OverlayIdentity> for core::OverlayIdentity {
    type Error = String;
    fn try_from(value: OverlayIdentity) -> Result<Self, Self::Error> {
        Ok(match value {
            OverlayIdentity::Text(text) => Self::Text(text),
            OverlayIdentity::Path(path) => {
                super::validate_path_bytes(&path)?;
                Self::Path(decode_path(path).map_err(|error| error.to_string())?)
            }
            OverlayIdentity::Index(index) => Self::Index(index),
        })
    }
}

unit_enum!(
    MediaAction,
    crate::media::ViewAction,
    [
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
        ExtendDown
    ]
);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct MediaSnapshot {
    pub path: Vec<u8>,
    pub page: usize,
    pub page_buffer: bool,
    pub pages: usize,
}
impl From<core::MediaSnapshot> for MediaSnapshot {
    fn from(value: core::MediaSnapshot) -> Self {
        Self {
            path: encode_path(&value.path),
            page: value.page,
            page_buffer: value.page_buffer,
            pages: value.pages,
        }
    }
}
impl TryFrom<MediaSnapshot> for core::MediaSnapshot {
    type Error = String;
    fn try_from(value: MediaSnapshot) -> Result<Self, Self::Error> {
        super::validate_path_bytes(&value.path)?;
        if !(1..=10_000).contains(&value.pages) || !(1..=value.pages).contains(&value.page) {
            return Err("invalid media page".into());
        }
        Ok(Self {
            path: decode_path(value.path).map_err(|error| error.to_string())?,
            page: value.page,
            page_buffer: value.page_buffer,
            pages: value.pages,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PaneSnapshot {
    /// Compact title strip instead of a full frame.
    pub compact: bool,
    /// This tile owns the shared separator on its left edge.
    pub left_separator: bool,
    pub preview: Option<DocumentPreview>,
    pub media: Option<MediaSnapshot>,
    pub pane_id: usize,
    pub area: Rect,
    pub body: Rect,
    pub active: bool,
    pub jump_active: bool,
    pub dimmed: bool,
    pub drawable: bool,
    pub title: PaneTitle,
    pub line_numbers: bool,
    /// Document row used as the origin for relative gutter numbers.
    pub relative_line_origin: Option<usize>,
    pub line_digits: usize,
    pub signs: bool,
    pub changes: bool,
    pub text_width: usize,
    pub gutter_width: usize,
    pub content_indent: usize,
    pub scroll_row: usize,
    pub scroll_wrap: usize,
    pub wrap_width: usize,
    pub cursor_screen_row: Option<usize>,
    pub rows: Vec<SnapshotRow>,
    pub terminal: Option<TerminalView>,
}

/// A terminal pane's rectangle of styled cells.
///
/// The deliberate exception to this protocol's rule that the host ships
/// semantics and the client resolves colour. A `TextRun` names a tree-sitter
/// scope because the editor knows what a run of text *is*; a child process on
/// a pty has only ever said what colour it wants. There is nothing semantic
/// left to send, so the colour itself is what crosses the wire, and only
/// [`TerminalColor::Default`] is still the client's to resolve.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TerminalView {
    pub revision: u64,
    pub columns: usize,
    pub rows: Vec<Vec<TerminalCell>>,
    pub line_ids: Vec<Option<u64>>,
    pub cursor: Option<(usize, usize)>,
    pub scrollback: usize,
    pub live: bool,
    pub review: bool,
    pub newer_output: bool,
    pub highlights: Vec<TerminalHighlight>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TerminalHighlight {
    pub row: usize,
    pub start_column: usize,
    pub end_column: usize,
    pub kind: TerminalHighlightKind,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum TerminalHighlightKind {
    Match,
    ActiveMatch,
    Selection,
    JumpLabelImmediate,
    JumpLabelPrefix,
    JumpLabelSuffix,
}

impl From<crate::terminal::TerminalHighlightKind> for TerminalHighlightKind {
    fn from(value: crate::terminal::TerminalHighlightKind) -> Self {
        match value {
            crate::terminal::TerminalHighlightKind::Match => Self::Match,
            crate::terminal::TerminalHighlightKind::ActiveMatch => Self::ActiveMatch,
            crate::terminal::TerminalHighlightKind::Selection => Self::Selection,
            crate::terminal::TerminalHighlightKind::JumpLabelImmediate => Self::JumpLabelImmediate,
            crate::terminal::TerminalHighlightKind::JumpLabelPrefix => Self::JumpLabelPrefix,
            crate::terminal::TerminalHighlightKind::JumpLabelSuffix => Self::JumpLabelSuffix,
        }
    }
}

impl From<TerminalHighlightKind> for crate::terminal::TerminalHighlightKind {
    fn from(value: TerminalHighlightKind) -> Self {
        match value {
            TerminalHighlightKind::Match => Self::Match,
            TerminalHighlightKind::ActiveMatch => Self::ActiveMatch,
            TerminalHighlightKind::Selection => Self::Selection,
            TerminalHighlightKind::JumpLabelImmediate => Self::JumpLabelImmediate,
            TerminalHighlightKind::JumpLabelPrefix => Self::JumpLabelPrefix,
            TerminalHighlightKind::JumpLabelSuffix => Self::JumpLabelSuffix,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TerminalCell {
    pub character: char,
    pub combining: Vec<char>,
    pub width: u8,
    pub foreground: TerminalColor,
    pub background: TerminalColor,
    /// The attribute bit set, carried as its bits so a frontend that gains an
    /// attribute needs no protocol change to ignore one it does not know.
    pub attributes: u16,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum TerminalColor {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl From<crate::terminal::Color> for TerminalColor {
    fn from(value: crate::terminal::Color) -> Self {
        match value {
            crate::terminal::Color::Default => Self::Default,
            crate::terminal::Color::Indexed(index) => Self::Indexed(index),
            crate::terminal::Color::Rgb(red, green, blue) => Self::Rgb(red, green, blue),
        }
    }
}
impl From<TerminalColor> for crate::terminal::Color {
    fn from(value: TerminalColor) -> Self {
        match value {
            TerminalColor::Default => Self::Default,
            TerminalColor::Indexed(index) => Self::Indexed(index),
            TerminalColor::Rgb(red, green, blue) => Self::Rgb(red, green, blue),
        }
    }
}

impl From<crate::terminal::Cell> for TerminalCell {
    fn from(value: crate::terminal::Cell) -> Self {
        Self {
            character: value.character,
            combining: value.combining[..usize::from(value.combining_len)].to_vec(),
            width: value.width,
            foreground: value.foreground.into(),
            background: value.background.into(),
            attributes: value.attributes.bits(),
        }
    }
}
impl From<TerminalCell> for crate::terminal::Cell {
    fn from(value: TerminalCell) -> Self {
        Self {
            character: value.character,
            combining: {
                let mut combining = ['\0'; crate::terminal::COMBINING_CAPACITY];
                for (target, source) in combining.iter_mut().zip(value.combining.iter().copied()) {
                    *target = source;
                }
                combining
            },
            combining_len: value
                .combining
                .len()
                .min(crate::terminal::COMBINING_CAPACITY) as u8,
            width: value.width,
            foreground: value.foreground.into(),
            background: value.background.into(),
            attributes: crate::terminal::Attributes::from_bits(value.attributes),
        }
    }
}

impl From<crate::terminal::TerminalView> for TerminalView {
    fn from(value: crate::terminal::TerminalView) -> Self {
        Self {
            revision: value.revision,
            columns: value.columns,
            rows: value
                .rows
                .into_iter()
                .map(|row| row.into_iter().map(Into::into).collect())
                .collect(),
            line_ids: value.line_ids,
            cursor: value.cursor,
            scrollback: value.scrollback,
            live: value.live,
            review: value.review,
            newer_output: value.newer_output,
            highlights: value
                .highlights
                .into_iter()
                .map(|highlight| TerminalHighlight {
                    row: highlight.row,
                    start_column: highlight.start_column,
                    end_column: highlight.end_column,
                    kind: highlight.kind.into(),
                })
                .collect(),
        }
    }
}
impl From<TerminalView> for crate::terminal::TerminalView {
    fn from(value: TerminalView) -> Self {
        Self {
            revision: value.revision,
            columns: value.columns,
            rows: value
                .rows
                .into_iter()
                .map(|row| row.into_iter().map(Into::into).collect())
                .collect(),
            line_ids: value.line_ids,
            cursor: value.cursor,
            scrollback: value.scrollback,
            live: value.live,
            review: value.review,
            newer_output: value.newer_output,
            highlights: value
                .highlights
                .into_iter()
                .map(|highlight| crate::terminal::TerminalHighlight {
                    row: highlight.row,
                    start_column: highlight.start_column,
                    end_column: highlight.end_column,
                    kind: highlight.kind.into(),
                })
                .collect(),
        }
    }
}

impl From<core::PaneSnapshot> for PaneSnapshot {
    fn from(value: core::PaneSnapshot) -> Self {
        Self {
            preview: value.preview.map(Into::into),
            media: value.media.map(Into::into),
            pane_id: value.pane_id,
            area: value.area.into(),
            body: value.body.into(),
            compact: value.compact,
            left_separator: value.left_separator,
            active: value.active,
            jump_active: value.jump_active,
            dimmed: value.dimmed,
            drawable: value.drawable,
            title: value.title.into(),
            line_numbers: value.line_numbers,
            relative_line_origin: value.relative_line_origin,
            line_digits: value.line_digits,
            signs: value.signs,
            changes: value.changes,
            text_width: value.text_width,
            gutter_width: value.gutter_width,
            content_indent: value.content_indent,
            scroll_row: value.scroll_row,
            scroll_wrap: value.scroll_wrap,
            wrap_width: value.wrap_width,
            cursor_screen_row: value.cursor_screen_row,
            rows: value.rows.into_iter().map(Into::into).collect(),
            terminal: value.terminal.map(Into::into),
        }
    }
}
impl TryFrom<PaneSnapshot> for core::PaneSnapshot {
    type Error = String;
    fn try_from(value: PaneSnapshot) -> Result<Self, Self::Error> {
        Ok(Self {
            preview: value.preview.map(TryInto::try_into).transpose()?,
            media: value.media.map(TryInto::try_into).transpose()?,
            pane_id: value.pane_id,
            area: value.area.into(),
            body: value.body.into(),
            compact: value.compact,
            left_separator: value.left_separator,
            active: value.active,
            jump_active: value.jump_active,
            dimmed: value.dimmed,
            drawable: value.drawable,
            title: value.title.into(),
            line_numbers: value.line_numbers,
            relative_line_origin: value.relative_line_origin,
            line_digits: value.line_digits,
            signs: value.signs,
            changes: value.changes,
            text_width: value.text_width,
            gutter_width: value.gutter_width,
            content_indent: value.content_indent,
            scroll_row: value.scroll_row,
            scroll_wrap: value.scroll_wrap,
            wrap_width: value.wrap_width,
            cursor_screen_row: value.cursor_screen_row,
            rows: value
                .rows
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            terminal: value.terminal.map(Into::into),
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PaneTitle {
    pub name: String,
    pub dirty: bool,
    pub external_file_status: ExternalFileStatus,
    pub read_only: bool,
    pub maximized: Option<MaximizedView>,
}
impl From<core::PaneTitle> for PaneTitle {
    fn from(value: core::PaneTitle) -> Self {
        Self {
            name: value.name,
            dirty: value.dirty,
            external_file_status: value.external_file_status.into(),
            read_only: value.read_only,
            maximized: value.maximized.map(Into::into),
        }
    }
}
impl From<PaneTitle> for core::PaneTitle {
    fn from(value: PaneTitle) -> Self {
        Self {
            name: value.name,
            dirty: value.dirty,
            external_file_status: value.external_file_status.into(),
            read_only: value.read_only,
            maximized: value.maximized.map(Into::into),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum MaximizedView {
    Zen,
    Fullscreen,
    ZenLeft,
    ZenRight,
}

impl From<crate::app::MaximizedView> for MaximizedView {
    fn from(value: crate::app::MaximizedView) -> Self {
        match value {
            crate::app::MaximizedView::Zen => Self::Zen,
            crate::app::MaximizedView::ZenLeft => Self::ZenLeft,
            crate::app::MaximizedView::ZenRight => Self::ZenRight,
            crate::app::MaximizedView::Fullscreen => Self::Fullscreen,
        }
    }
}

impl From<MaximizedView> for crate::app::MaximizedView {
    fn from(value: MaximizedView) -> Self {
        match value {
            MaximizedView::Zen => Self::Zen,
            MaximizedView::ZenLeft => Self::ZenLeft,
            MaximizedView::ZenRight => Self::ZenRight,
            MaximizedView::Fullscreen => Self::Fullscreen,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum SnapshotRow {
    Placeholder,
    Filler,
    Padding,
    Text(VisibleRow),
}
impl From<core::SnapshotRow> for SnapshotRow {
    fn from(value: core::SnapshotRow) -> Self {
        match value {
            core::SnapshotRow::Placeholder => Self::Placeholder,
            core::SnapshotRow::Filler => Self::Filler,
            core::SnapshotRow::Padding => Self::Padding,
            core::SnapshotRow::Text(row) => Self::Text(row.into()),
        }
    }
}
impl TryFrom<SnapshotRow> for core::SnapshotRow {
    type Error = String;
    fn try_from(value: SnapshotRow) -> Result<Self, Self::Error> {
        match value {
            SnapshotRow::Placeholder => Ok(Self::Placeholder),
            SnapshotRow::Filler => Ok(Self::Filler),
            SnapshotRow::Padding => Ok(Self::Padding),
            SnapshotRow::Text(row) => Ok(Self::Text(row.try_into()?)),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VisibleRow {
    pub document_row: usize,
    pub continuation: bool,
    pub folded: bool,
    pub cursor_row: bool,
    pub diagnostic_sign: Option<Severity>,
    pub change: Option<LineChange>,
    pub diff: Option<DiffLine>,
    pub compared: Option<Change>,
    pub notification_severity: Option<NotificationSeverity>,
    pub under_caret: Option<TextRole>,
    pub runs: Vec<TextRun>,
}
impl From<core::VisibleRow> for VisibleRow {
    fn from(value: core::VisibleRow) -> Self {
        Self {
            document_row: value.document_row,
            continuation: value.continuation,
            folded: value.folded,
            cursor_row: value.cursor_row,
            diagnostic_sign: value.diagnostic_sign.map(Into::into),
            change: value.change.map(Into::into),
            diff: value.diff.map(Into::into),
            compared: value.compared.map(Into::into),
            notification_severity: value.notification_severity.map(Into::into),
            under_caret: value.under_caret.map(Into::into),
            runs: value.runs.into_iter().map(Into::into).collect(),
        }
    }
}
impl TryFrom<VisibleRow> for core::VisibleRow {
    type Error = String;
    fn try_from(value: VisibleRow) -> Result<Self, Self::Error> {
        Ok(Self {
            document_row: value.document_row,
            continuation: value.continuation,
            folded: value.folded,
            cursor_row: value.cursor_row,
            diagnostic_sign: value.diagnostic_sign.map(Into::into),
            change: value.change.map(Into::into),
            diff: value.diff.map(Into::into),
            compared: value.compared.map(Into::into),
            notification_severity: value.notification_severity.map(Into::into),
            under_caret: value.under_caret.map(Into::into),
            runs: value
                .runs
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct TextRun {
    pub text: String,
    pub kind: TextRunKind,
}
impl From<core::TextRun> for TextRun {
    fn from(value: core::TextRun) -> Self {
        Self {
            text: value.text,
            kind: value.kind.into(),
        }
    }
}
impl TryFrom<TextRun> for core::TextRun {
    type Error = String;
    fn try_from(value: TextRun) -> Result<Self, Self::Error> {
        Ok(Self {
            text: value.text,
            kind: value.kind.try_into()?,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum TextRunKind {
    Text {
        role: TextRole,
        scope: Option<String>,
        diagnostic: Option<Severity>,
        directory: bool,
        #[serde(default)]
        whitespace: bool,
        count: Option<CountKind>,
    },
    JumpLabel(LabelPart),
    InlineDiagnostic(Severity),
    FoldMarker,
    Hint,
}
impl From<core::TextRunKind> for TextRunKind {
    fn from(value: core::TextRunKind) -> Self {
        match value {
            core::TextRunKind::Text {
                role,
                scope,
                diagnostic,
                directory,
                whitespace,
                count,
            } => Self::Text {
                role: role.into(),
                scope: scope.map(|scope| scope.name().to_owned()),
                diagnostic: diagnostic.map(Into::into),
                directory,
                whitespace,
                count: count.map(Into::into),
            },
            core::TextRunKind::JumpLabel(part) => Self::JumpLabel(part.into()),
            core::TextRunKind::InlineDiagnostic(severity) => {
                Self::InlineDiagnostic(severity.into())
            }
            core::TextRunKind::FoldMarker => Self::FoldMarker,
            core::TextRunKind::Hint => Self::Hint,
        }
    }
}
impl TryFrom<TextRunKind> for core::TextRunKind {
    type Error = String;
    fn try_from(value: TextRunKind) -> Result<Self, Self::Error> {
        match value {
            TextRunKind::Text {
                role,
                scope,
                diagnostic,
                directory,
                whitespace,
                count,
            } => Ok(Self::Text {
                role: role.into(),
                scope: scope
                    .map(|name| {
                        Scope::named(&name).ok_or_else(|| format!("unknown snapshot scope {name}"))
                    })
                    .transpose()?,
                diagnostic: diagnostic.map(Into::into),
                directory,
                whitespace,
                count: count.map(Into::into),
            }),
            TextRunKind::JumpLabel(part) => Ok(Self::JumpLabel(part.into())),
            TextRunKind::InlineDiagnostic(severity) => Ok(Self::InlineDiagnostic(severity.into())),
            TextRunKind::FoldMarker => Ok(Self::FoldMarker),
            TextRunKind::Hint => Ok(Self::Hint),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct StatusSnapshot {
    pub mode: Mode,
    pub mode_display_name: String,
    #[serde(default)]
    pub workspace_number: Option<u8>,
    pub workspace_directory: String,
    #[serde(default)]
    pub working_directory: Option<String>,
    pub dirty: bool,
    pub external_file_status: ExternalFileStatus,
    pub read_only: bool,
    pub cursor: Position,
    #[serde(default)]
    pub soft_wrap: bool,
    pub line_count: usize,
    pub selection_count: usize,
    pub lsp_summary: Option<String>,
    pub git_summary: Option<String>,
    pub long_running_action: Option<LongRunningActionSnapshot>,
    pub notification_counts: NotificationCounts,
    pub interaction_line: String,
    pub interaction_line_error: bool,
    pub prompt_cursor_column: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct NotificationCounts {
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
}

impl From<CoreNotificationCounts> for NotificationCounts {
    fn from(value: CoreNotificationCounts) -> Self {
        Self {
            errors: value.errors,
            warnings: value.warnings,
            infos: value.infos,
        }
    }
}

impl From<NotificationCounts> for CoreNotificationCounts {
    fn from(value: NotificationCounts) -> Self {
        Self {
            errors: value.errors,
            warnings: value.warnings,
            infos: value.infos,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LongRunningActionSnapshot {
    pub label: String,
    pub detail: String,
    pub elapsed_millis: u64,
    pub cancel_hint: Option<String>,
}

impl From<core::LongRunningActionSnapshot> for LongRunningActionSnapshot {
    fn from(value: core::LongRunningActionSnapshot) -> Self {
        Self {
            label: value.label,
            detail: value.detail,
            elapsed_millis: value.elapsed_millis,
            cancel_hint: value.cancel_hint,
        }
    }
}

impl From<LongRunningActionSnapshot> for core::LongRunningActionSnapshot {
    fn from(value: LongRunningActionSnapshot) -> Self {
        Self {
            label: value.label,
            detail: value.detail,
            elapsed_millis: value.elapsed_millis,
            cancel_hint: value.cancel_hint,
        }
    }
}

impl From<core::StatusSnapshot> for StatusSnapshot {
    fn from(value: core::StatusSnapshot) -> Self {
        Self {
            mode: value.mode.into(),
            mode_display_name: value.mode_display_name,
            workspace_number: value.workspace_number,
            workspace_directory: value.workspace_directory,
            working_directory: value.working_directory,
            dirty: value.dirty,
            external_file_status: value.external_file_status.into(),
            read_only: value.read_only,
            cursor: value.cursor.into(),
            soft_wrap: value.soft_wrap,
            line_count: value.line_count,
            selection_count: value.selection_count,
            lsp_summary: value.lsp_summary,
            git_summary: value.git_summary,
            long_running_action: value.long_running_action.map(Into::into),
            notification_counts: value.notification_counts.into(),
            interaction_line: value.interaction_line,
            interaction_line_error: value.interaction_line_error,
            prompt_cursor_column: value.prompt_cursor_column,
        }
    }
}
impl From<StatusSnapshot> for core::StatusSnapshot {
    fn from(value: StatusSnapshot) -> Self {
        Self {
            mode: value.mode.into(),
            mode_display_name: value.mode_display_name,
            workspace_number: value.workspace_number,
            workspace_directory: value.workspace_directory,
            working_directory: value.working_directory,
            dirty: value.dirty,
            external_file_status: value.external_file_status.into(),
            read_only: value.read_only,
            cursor: value.cursor.into(),
            soft_wrap: value.soft_wrap,
            line_count: value.line_count,
            selection_count: value.selection_count,
            lsp_summary: value.lsp_summary,
            git_summary: value.git_summary,
            long_running_action: value.long_running_action.map(Into::into),
            notification_counts: value.notification_counts.into(),
            interaction_line: value.interaction_line,
            interaction_line_error: value.interaction_line_error,
            prompt_cursor_column: value.prompt_cursor_column,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Position {
    pub row: usize,
    pub col: usize,
}
impl From<crate::text::Position> for Position {
    fn from(value: crate::text::Position) -> Self {
        Self {
            row: value.row,
            col: value.col,
        }
    }
}
impl From<Position> for crate::text::Position {
    fn from(value: Position) -> Self {
        Self::new(value.row, value.col)
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Theme {
    pub background: Color,
    pub foreground: Color,
    pub muted: Color,
    pub whitespace: Color,
    pub jump_text_muted: Color,
    pub accent: Color,
    pub command: Color,
    pub cursor_normal: Color,
    pub cursor_insert: Color,
    pub cursor_replace: Color,
    pub cursor_select: Color,
    pub cursor_command: Color,
    pub cursor_secondary: Color,
    pub directory: Color,
    pub destination_file: Color,
    pub destination_explorer: Color,
    pub destination_generated: Color,
    pub destination_scratch: Color,
    pub destination_terminal: Color,
    pub selection: Color,
    pub selection_primary: Color,
    pub fuzzy_match_secondary: Color,
    pub fuzzy_match_primary: Color,
    pub status_background: Color,
    pub status_foreground: Color,
    pub error: Color,
    pub warning: Color,
    pub info: Color,
    pub jump_label_immediate: Color,
    pub jump_label_primary: Color,
    pub jump_label_secondary: Color,
    pub change_added: Color,
    pub change_modified: Color,
    pub change_removed: Color,
    pub diff_added: Option<Color>,
    pub diff_removed: Option<Color>,
    pub diff_changed: Option<Color>,
    pub syntax: Vec<Option<Color>>,
    pub terminal: [Color; 16],
}

macro_rules! theme {
    ($value:ident, $map:expr) => {
        Self {
            terminal: $value.terminal.map($map),
            background: $map($value.background),
            foreground: $map($value.foreground),
            muted: $map($value.muted),
            whitespace: $map($value.whitespace),
            jump_text_muted: $map($value.jump_text_muted),
            accent: $map($value.accent),
            command: $map($value.command),
            cursor_normal: $map($value.cursor_normal),
            cursor_insert: $map($value.cursor_insert),
            cursor_replace: $map($value.cursor_replace),
            cursor_select: $map($value.cursor_select),
            cursor_command: $map($value.cursor_command),
            cursor_secondary: $map($value.cursor_secondary),
            directory: $map($value.directory),
            destination_file: $map($value.destination_file),
            destination_explorer: $map($value.destination_explorer),
            destination_generated: $map($value.destination_generated),
            destination_scratch: $map($value.destination_scratch),
            destination_terminal: $map($value.destination_terminal),
            selection: $map($value.selection),
            selection_primary: $map($value.selection_primary),
            fuzzy_match_secondary: $map($value.fuzzy_match_secondary),
            fuzzy_match_primary: $map($value.fuzzy_match_primary),
            status_background: $map($value.status_background),
            status_foreground: $map($value.status_foreground),
            error: $map($value.error),
            warning: $map($value.warning),
            info: $map($value.info),
            jump_label_immediate: $map($value.jump_label_immediate),
            jump_label_primary: $map($value.jump_label_primary),
            jump_label_secondary: $map($value.jump_label_secondary),
            change_added: $map($value.change_added),
            change_modified: $map($value.change_modified),
            change_removed: $map($value.change_removed),
            diff_added: $value.diff_added.map($map),
            diff_removed: $value.diff_removed.map($map),
            diff_changed: $value.diff_changed.map($map),
            syntax: $value
                .syntax
                .into_iter()
                .map(|color| color.map($map))
                .collect(),
        }
    };
}
impl From<CoreTheme> for Theme {
    fn from(value: CoreTheme) -> Self {
        theme!(value, Color::from)
    }
}
impl From<Theme> for CoreTheme {
    fn from(value: Theme) -> Self {
        theme!(value, CoreColor::from)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Color {
    Reset,
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    Gray,
    DarkGray,
    Rgb(u8, u8, u8),
}
impl From<CoreColor> for Color {
    fn from(value: CoreColor) -> Self {
        match value {
            CoreColor::Reset => Self::Reset,
            CoreColor::Black => Self::Black,
            CoreColor::Red => Self::Red,
            CoreColor::Green => Self::Green,
            CoreColor::Yellow => Self::Yellow,
            CoreColor::Blue => Self::Blue,
            CoreColor::Magenta => Self::Magenta,
            CoreColor::Cyan => Self::Cyan,
            CoreColor::White => Self::White,
            CoreColor::Gray => Self::Gray,
            CoreColor::DarkGray => Self::DarkGray,
            CoreColor::Rgb(r, g, b) => Self::Rgb(r, g, b),
        }
    }
}
impl From<Color> for CoreColor {
    fn from(value: Color) -> Self {
        match value {
            Color::Reset => Self::Reset,
            Color::Black => Self::Black,
            Color::Red => Self::Red,
            Color::Green => Self::Green,
            Color::Yellow => Self::Yellow,
            Color::Blue => Self::Blue,
            Color::Magenta => Self::Magenta,
            Color::Cyan => Self::Cyan,
            Color::White => Self::White,
            Color::Gray => Self::Gray,
            Color::DarkGray => Self::DarkGray,
            Color::Rgb(r, g, b) => Self::Rgb(r, g, b),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct DocumentPreview {
    generation: u64,
    source: usize,
    selection_only: bool,
    text: String,
    language: String,
    path: Option<Vec<u8>>,
}
impl From<crate::document_preview::DocumentPreview> for DocumentPreview {
    fn from(p: crate::document_preview::DocumentPreview) -> Self {
        Self {
            generation: p.generation,
            source: p.source,
            selection_only: p.selection_only,
            text: p.text,
            language: p.language,
            path: p.path.map(|p| encode_path(&p)),
        }
    }
}
impl TryFrom<DocumentPreview> for crate::document_preview::DocumentPreview {
    type Error = String;
    fn try_from(p: DocumentPreview) -> Result<Self, String> {
        if p.text.len() > crate::document_preview::MAX_BYTES || p.language.len() > 64 {
            return Err("preview capture exceeds limit".into());
        }
        let path = p
            .path
            .map(|p| {
                super::validate_path_bytes(&p)?;
                decode_path(p).map_err(|e| e.to_string())
            })
            .transpose()?;
        Ok(Self {
            generation: p.generation,
            source: p.source,
            selection_only: p.selection_only,
            text: p.text,
            language: p.language,
            path,
        })
    }
}
