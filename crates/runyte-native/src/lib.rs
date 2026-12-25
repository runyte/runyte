// SPDX-License-Identifier: MPL-2.0

//! GPUI owns the main thread; the existing host loop owns all editor state.
//! The bridge retains only the latest owned frame, never a queue of frames.

mod window;
pub use window::WINDOW;

mod animation;
mod cells;
#[cfg(not(windows))]
mod clipboard;
mod grid;
pub mod helper;
mod icon;
mod input_queue;
mod input_routing;
mod interactions;
mod media;
mod media_views;
pub mod pdf;
mod pointer;
mod preview;
mod viewport;

use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyModifiers};
use futures_util::StreamExt;
use gpui::{prelude::*, *};
use ratatui::{Terminal, backend::CrosstermBackend, style::Color};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct CellMetrics {
    font_size: f32,
    width: f32,
    height: f32,
}
impl CellMetrics {
    fn new(font_size: usize) -> Self {
        let font_size = font_size.clamp(8, 48) as f32;
        Self {
            font_size,
            width: font_size * 0.6,
            height: font_size * (4.0 / 3.0),
        }
    }

    /// The window's grid for a viewport at these metrics.
    fn grid(self, viewport: Size<Pixels>) -> (u16, u16) {
        (
            ((f32::from(viewport.width) / self.width) as u16).clamp(10, 500),
            ((f32::from(viewport.height) / self.height) as u16).clamp(5, 200),
        )
    }
}

/// The metrics to paint a frame with. A frame keeps the metrics it was laid
/// out for until the host publishes one for the requested grid, so a font
/// change never shows the previous layout rescaled.
fn painted_metrics(
    painted: CellMetrics,
    requested: CellMetrics,
    frame_grid: Option<(u16, u16)>,
    requested_grid: (u16, u16),
) -> CellMetrics {
    if frame_grid.is_none_or(|grid| grid == requested_grid) {
        requested
    } else {
        painted
    }
}
/// Requests can be overtaken by newer font changes before their frames arrive.
/// Retain a bounded history so each intermediate grid keeps its own metrics.
#[derive(Default)]
struct GeometryRequests(std::collections::VecDeque<((u16, u16), CellMetrics)>);
impl GeometryRequests {
    fn record(&mut self, grid: (u16, u16), metrics: CellMetrics) {
        self.0.retain(|(old, _)| *old != grid);
        if self.0.len() == 64 {
            self.0.pop_front();
        }
        self.0.push_back((grid, metrics));
    }
    fn metrics(&self, grid: (u16, u16)) -> Option<CellMetrics> {
        self.0
            .iter()
            .rev()
            .find(|(old, _)| *old == grid)
            .map(|(_, metrics)| *metrics)
    }
}
impl Default for CellMetrics {
    fn default() -> Self {
        Self::new(15)
    }
}

#[derive(Clone)]
struct MediaPane {
    pane: usize,
    path: PathBuf,
    page: usize,
    body: runyte::layout::Rect,
}
/// The bundled JetBrains Mono Nerd Font faces: Medium, Medium Italic, Bold and
/// Bold Italic. The window grid and the document-preview helper share this one
/// embedded copy rather than each carrying its own.
pub static BUNDLED_FONTS: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/jetbrains-mono/JetBrainsMonoNerdFont-Medium.ttf"),
    include_bytes!("../../../assets/fonts/jetbrains-mono/JetBrainsMonoNerdFont-MediumItalic.ttf"),
    include_bytes!("../../../assets/fonts/jetbrains-mono/JetBrainsMonoNerdFont-Bold.ttf"),
    include_bytes!("../../../assets/fonts/jetbrains-mono/JetBrainsMonoNerdFont-BoldItalic.ttf"),
];

/// Window colours used where no cell supplies one, before the first frame.
const FALLBACK_BACKGROUND: u32 = 0x181818;
const FALLBACK_FOREGROUND: u32 = 0xdddddd;

#[derive(Clone)]
struct FrameData {
    attachment: u64,
    /// The theme's default colours for this frame, as RGB.
    background: u32,
    foreground: u32,
    id: Option<runyte::workspace::FrameId>,
    cells: grid::Grid,
    media: Vec<MediaPane>,
    previews: Vec<preview::Pane>,
    cursor: Option<ratatui::layout::Position>,
    overlays: Vec<runyte::layout::Rect>,
    pane_areas: Vec<(usize, runyte::layout::Rect)>,
    media_input: bool,
    pointer_bindings: runyte::keymap::pointer_actions::Bindings,
    window_bindings: runyte::keymap::native_window::Bindings,
    preview_bindings: runyte::keymap::native_preview::Bindings,
    preview_source: Option<(usize, usize)>,
    preview_terminal: Option<(usize, u64)>,
    preview_structural: bool,
    routing_serial: u64,
    metadata_paths: Vec<PathBuf>,
}
fn pane_at(areas: &[(usize, runyte::layout::Rect)], x: f32, y: f32) -> Option<usize> {
    areas
        .iter()
        .rev()
        .find(|(_, r)| {
            x >= f32::from(r.x)
                && y >= f32::from(r.y)
                && x < f32::from(r.x.saturating_add(r.width))
                && y < f32::from(r.y.saturating_add(r.height))
        })
        .map(|(id, _)| *id)
}
impl FrameData {
    fn occluders(&self, pane: usize) -> Vec<runyte::layout::Rect> {
        let mut result = self.overlays.clone();
        if let Some(index) = self.pane_areas.iter().position(|(id, _)| *id == pane) {
            result.extend(self.pane_areas[index + 1..].iter().map(|(_, area)| *area));
        }
        result
    }
    fn under_media(&self, x: u16, y: u16) -> bool {
        let contains = |r: &runyte::layout::Rect| {
            x >= r.x
                && x < r.x.saturating_add(r.width)
                && y >= r.y
                && y < r.y.saturating_add(r.height)
        };
        let owner = pane_at(&self.pane_areas, f32::from(x), f32::from(y));
        (self
            .media
            .iter()
            .any(|pane| owner.is_none_or(|id| id == pane.pane) && contains(&pane.body))
            || self
                .previews
                .iter()
                .any(|pane| owner.is_none_or(|id| id == pane.pane) && contains(&pane.body)))
            && !self.overlays.iter().any(contains)
    }
}
#[derive(Default)]
struct MediaInputMask {
    metrics: CellMetrics,
    blocked: Vec<runyte::layout::Rect>,
}
impl MediaInputMask {
    fn blocks(&self, position: Point<Pixels>) -> bool {
        let x = f32::from(position.x) / self.metrics.width;
        let y = f32::from(position.y) / self.metrics.height;
        let contains = |r: &runyte::layout::Rect| {
            x >= r.x as f32
                && x < (r.x + r.width) as f32
                && y >= r.y as f32
                && y < (r.y + r.height) as f32
        };
        self.blocked.iter().any(contains)
    }
}
#[derive(Clone)]
pub(crate) struct NativeInput {
    attachment: u64,
    event: Event,
    presented: Option<runyte::workspace::FrameId>,
    presentation_only: bool,
    pointer_target: Option<pointer::Target>,
    pointer_bindings: runyte::keymap::pointer_actions::Bindings,
    window_bindings: runyte::keymap::native_window::Bindings,
    preview_bindings: runyte::keymap::native_preview::Bindings,
    preview_target: Option<preview::Target>,
    routing_serial: u64,
}
struct Bridge {
    attachment: Arc<AtomicU64>,
    painted_attachment: AtomicU64,
    prepared: Mutex<Option<runyte::workspace::FrameId>>,
    presented: Mutex<Option<runyte::workspace::FrameId>>,
    frame: Mutex<Option<FrameData>>,
    media: Mutex<Vec<MediaPane>>,
    previews: Mutex<Vec<preview::Pane>>,
    painted_media: Mutex<Vec<MediaPane>>,
    painted_pane_areas: Mutex<Vec<(usize, runyte::layout::Rect)>>,
    painted_pointer_surfaces: Mutex<Vec<pointer::Surface>>,
    painted_pointer_bindings: Mutex<runyte::keymap::pointer_actions::Bindings>,
    painted_window_bindings: Mutex<runyte::keymap::native_window::Bindings>,
    painted_preview_bindings: Mutex<runyte::keymap::native_preview::Bindings>,
    painted_preview_target: Mutex<Option<preview::Target>>,
    overlays: Mutex<Vec<runyte::layout::Rect>>,
    pane_areas: Mutex<Vec<(usize, runyte::layout::Rect)>>,
    default_colors: Mutex<(u32, u32)>,
    media_input: AtomicBool,
    pointer_bindings: Mutex<runyte::keymap::pointer_actions::Bindings>,
    window_bindings: Mutex<runyte::keymap::native_window::Bindings>,
    preview_bindings: Mutex<runyte::keymap::native_preview::Bindings>,
    preview_source: Mutex<Option<(usize, usize)>>,
    preview_terminal: Mutex<Option<(usize, u64)>>,
    preview_structural: AtomicBool,
    dequeued_serial: AtomicU64,
    remote_serial: AtomicU64,
    metadata_paths: Mutex<Vec<PathBuf>>,
    blocked_media: Mutex<MediaInputMask>,
    media_requests: Mutex<media_views::Requests>,
    media_views: Mutex<Vec<(u64, runyte::media::ViewReport)>>,
    media_pointer: Mutex<Vec<(u64, usize, PathBuf, i32)>>,
    preview_dismissals: Mutex<Vec<(u64, usize, u64)>>,
    dimensions: Mutex<(u16, u16)>,
    input: input_queue::Sender,
    receiver: Mutex<Option<input_queue::Receiver>>,
    pages: Mutex<Vec<media::PageCount>>,
    close_requested: AtomicBool,
    done: AtomicBool,
    failure: Mutex<Option<String>>,
    wake: async_channel::Sender<()>,
    wakes: async_channel::Receiver<()>,
}
impl Bridge {
    fn dismiss_preview(&self, attachment: u64, pane: usize, generation: u64) {
        let mut pending = self.preview_dismissals.lock().unwrap();
        if pending.len() < 256 {
            pending.push((attachment, pane, generation));
        }
        drop(pending);
        // Wake the editor loop, which drains lifecycle requests before subsequent input.
        let (width, height) = *self.dimensions.lock().unwrap();
        self.send(Event::Resize(width, height));
    }
    fn capture(&self, event: Event) -> NativeInput {
        NativeInput {
            attachment: self.painted_attachment.load(Ordering::Acquire),
            event,
            presented: *self.presented.lock().unwrap(),
            presentation_only: false,
            pointer_target: None,
            pointer_bindings: self.painted_pointer_bindings.lock().unwrap().clone(),
            window_bindings: self.painted_window_bindings.lock().unwrap().clone(),
            preview_bindings: self.painted_preview_bindings.lock().unwrap().clone(),
            preview_target: *self.painted_preview_target.lock().unwrap(),
            routing_serial: 0,
        }
    }
    fn send(&self, event: Event) {
        self.send_captured(self.capture(event));
    }
    fn send_captured(&self, input: NativeInput) -> bool {
        if self.input.try_send(input).is_err() {
            let _ = self.wake.try_send(());
            false
        } else {
            true
        }
    }
}
static BRIDGE: OnceLock<Arc<Bridge>> = OnceLock::new();

pub(crate) fn take_close_request() -> bool {
    BRIDGE
        .get()
        .is_some_and(|bridge| bridge.close_requested.swap(false, Ordering::AcqRel))
}

pub(crate) fn update_media(app: &mut runyte::app::App) {
    let Some(bridge) = BRIDGE.get() else { return };
    for (attachment, pane, generation) in bridge.preview_dismissals.lock().unwrap().drain(..) {
        if attachment == bridge.attachment.load(Ordering::Acquire) {
            app.dismiss_document_preview(pane, generation);
        }
    }
    for (attachment, pane, path, delta) in bridge.media_pointer.lock().unwrap().drain(..) {
        if attachment != bridge.attachment.load(Ordering::Acquire) {
            continue;
        }
        app.navigate_native_media(pane, &path, delta);
    }
    let counts = bridge.pages.lock().unwrap().clone();
    for (path, modified, length, pages) in &counts {
        let metadata = path.metadata().ok();
        if metadata.as_ref().and_then(|m| m.modified().ok()) == *modified
            && metadata.as_ref().map_or(0, |m| m.len()) == *length
        {
            app.update_native_media_pages(path, *pages);
        }
    }
}

pub(crate) fn update_media_views(app: &mut runyte::app::App) {
    let Some(bridge) = BRIDGE.get() else { return };
    for (attachment, report) in bridge.media_views.lock().unwrap().drain(..) {
        if attachment == bridge.attachment.load(Ordering::Acquire) {
            app.note_media_view(report);
        }
    }
}

pub(crate) fn capture_media(
    snapshot: &runyte::workspace::HostFrame,
    app: &mut runyte::app::App,
    hints: &runyte::key_hints::KeyHintState,
) {
    let Some(bridge) = BRIDGE.get() else { return };
    {
        let mut requests = bridge.media_requests.lock().unwrap();
        for request in app.media_requests.drain(..) {
            requests.push(media_views::Pending {
                attachment: bridge.attachment.load(Ordering::Acquire),
                frame: snapshot.id,
                request,
            });
        }
    }
    bridge.media_input.store(
        !app.has_input_overlay()
            && app.mode != runyte::app::Mode::Command
            && snapshot.overlays.is_empty()
            && !hints.is_visible(),
        Ordering::Release,
    );
    *bridge.overlays.lock().unwrap() =
        runyte::ui::overlay_rectangles(&snapshot.editor, &snapshot.overlays);
    let counts = bridge.pages.lock().unwrap().clone();
    capture_snapshot_media(snapshot, &counts);
}

fn capture_snapshot_media(snapshot: &runyte::workspace::HostFrame, counts: &[media::PageCount]) {
    let Some(bridge) = BRIDGE.get() else { return };
    *bridge.pane_areas.lock().unwrap() = snapshot
        .editor
        .panes
        .iter()
        .filter(|pane| pane.drawable)
        .map(|pane| (pane.pane_id, pane.area))
        .collect();
    *bridge.pointer_bindings.lock().unwrap() = snapshot.editor.pointer_bindings.clone();
    *bridge.window_bindings.lock().unwrap() = snapshot.editor.window_bindings.clone();
    *bridge.preview_bindings.lock().unwrap() = snapshot.editor.preview_bindings.clone();
    *bridge.preview_source.lock().unwrap() = snapshot.editor.preview_source;
    *bridge.preview_terminal.lock().unwrap() = snapshot.editor.preview_terminal;
    bridge
        .preview_structural
        .store(snapshot.editor.preview_structural, Ordering::Release);
    let (background, foreground) = runyte::ui::native_default_colors(&snapshot.editor.theme);
    *bridge.default_colors.lock().unwrap() = (
        rgb_value(background, FALLBACK_BACKGROUND),
        rgb_value(foreground, FALLBACK_FOREGROUND),
    );
    *bridge.overlays.lock().unwrap() =
        runyte::ui::overlay_rectangles(&snapshot.editor, &snapshot.overlays);
    *bridge.metadata_paths.lock().unwrap() = snapshot
        .editor
        .panes
        .iter()
        .filter_map(|pane| pane.media.as_ref())
        .filter(|media| media.page_buffer)
        .filter_map(|media| {
            let metadata = media.path.metadata().ok();
            let modified = metadata.as_ref().and_then(|m| m.modified().ok());
            let length = metadata.map_or(0, |m| m.len());
            (!counts
                .iter()
                .any(|count| count.0 == media.path && count.1 == modified && count.2 == length))
            .then(|| media.path.clone())
        })
        .collect();
    *bridge.media.lock().unwrap() = snapshot
        .editor
        .panes
        .iter()
        .filter_map(|pane| {
            let media = pane.media.as_ref()?;
            (pane.drawable && !media.page_buffer).then(|| MediaPane {
                pane: pane.pane_id,
                path: media.path.clone(),
                page: media.page,
                body: pane.body,
            })
        })
        .collect();
    *bridge.previews.lock().unwrap() = snapshot
        .editor
        .panes
        .iter()
        .filter_map(|pane| {
            (pane.drawable).then_some(())?;
            Some(preview::Pane {
                pane: pane.pane_id,
                active: pane.active,
                body: pane.body,
                document: pane.preview.clone()?,
                palette: preview::pane_palette(&snapshot.editor, pane),
            })
        })
        .collect();
    *bridge.prepared.lock().unwrap() = Some(snapshot.id);
}

/// Send navigation and fresh cached page counts for the displayed projections.
pub(crate) fn attached_media_requests(
    snapshot: &runyte::workspace::HostFrame,
) -> Vec<runyte::protocol::ClientRequest> {
    use runyte::protocol::{ClientRequest, encode_path};
    let Some(bridge) = BRIDGE.get() else {
        return Vec::new();
    };
    let mut requests = Vec::new();
    for (attachment, pane, generation) in bridge.preview_dismissals.lock().unwrap().drain(..) {
        if attachment == bridge.attachment.load(Ordering::Acquire) {
            requests.push(ClientRequest::DismissDocumentPreview { pane, generation });
        }
    }

    for (attachment, report) in bridge.media_views.lock().unwrap().drain(..) {
        if attachment != bridge.attachment.load(Ordering::Acquire) {
            continue;
        }
        requests.push(ClientRequest::MediaView {
            pane: report.pane,
            path: encode_path(&report.path),
            page: report.page,
            revision: report.revision,
            zoom: report.state.zoom,
            actual_zoom: report.state.actual_zoom,
            selected: report.state.selected,
        });
    }
    for (attachment, pane, path, delta) in bridge.media_pointer.lock().unwrap().drain(..) {
        if attachment != bridge.attachment.load(Ordering::Acquire) {
            continue;
        }
        requests.push(ClientRequest::MediaNavigate {
            pane,
            path: encode_path(&path),
            delta,
        });
    }
    let counts = bridge.pages.lock().unwrap().clone();
    for count in &counts {
        let (path, modified, length, pages) = count;
        let metadata = path.metadata().ok();
        if snapshot
            .editor
            .panes
            .iter()
            .filter_map(|pane| pane.media.as_ref())
            .any(|media| media.path == *path && media.pages != *pages)
            && metadata.as_ref().and_then(|m| m.modified().ok()) == *modified
            && metadata.as_ref().map_or(0, |m| m.len()) == *length
        {
            requests.push(ClientRequest::MediaPages {
                path: encode_path(path),
                pages: *pages,
            });
        }
    }
    requests
}

pub(crate) fn begin_attachment() {
    let Some(bridge) = BRIDGE.get() else { return };
    bridge.attachment.fetch_add(1, Ordering::AcqRel);
    bridge.media_requests.lock().unwrap().clear();
    bridge.media_pointer.lock().unwrap().clear();
    bridge.media_views.lock().unwrap().clear();
    bridge.preview_dismissals.lock().unwrap().clear();
    bridge.media.lock().unwrap().clear();
    // A client can draw a screen of its own before the next session's first
    // frame, and nothing of the previous session may cover it.
    bridge.previews.lock().unwrap().clear();
    bridge.overlays.lock().unwrap().clear();
    bridge.pane_areas.lock().unwrap().clear();
    bridge.metadata_paths.lock().unwrap().clear();
    *bridge.preview_source.lock().unwrap() = None;
    *bridge.preview_terminal.lock().unwrap() = None;
    *bridge.prepared.lock().unwrap() = None;
    bridge.painted_media.lock().unwrap().clear();
    bridge.painted_pointer_surfaces.lock().unwrap().clear();
    *bridge.presented.lock().unwrap() = None;
}

pub(crate) fn receive_media_action(
    frame: runyte::workspace::FrameId,
    request: runyte::media::ViewRequest,
) {
    let Some(bridge) = BRIDGE.get() else { return };
    bridge
        .media_requests
        .lock()
        .unwrap()
        .push(media_views::Pending {
            attachment: bridge.attachment.load(Ordering::Acquire),
            frame,
            request,
        });
    let _ = bridge.wake.try_send(());
}

pub(crate) fn dimensions() -> (u16, u16) {
    *BRIDGE.get().unwrap().dimensions.lock().unwrap()
}

pub(crate) fn capture_attached(snapshot: &runyte::workspace::HostFrame) {
    let Some(bridge) = BRIDGE.get() else { return };
    bridge.media_input.store(
        snapshot.editor.mode != runyte::app::Mode::Command
            && snapshot.overlays.is_empty()
            && snapshot.editor.resize.is_none(),
        Ordering::Release,
    );
    let counts = bridge.pages.lock().unwrap().clone();
    capture_snapshot_media(snapshot, &counts);
}

pub(crate) fn render_frame(
    frame: &mut ratatui::Frame<'_>,
    app: &runyte::app::App,
    snapshot: &runyte::workspace::HostFrame,
    color_depth: runyte::ui::TerminalColorDepth,
) {
    let session = if app.is_editor_mode() {
        runyte::ui::SessionMode::Editor
    } else {
        runyte::ui::SessionMode::Standalone
    };
    runyte::ui::render_native_frame(frame, snapshot, session, color_depth);
}

pub(crate) enum Surface {
    Tui(Terminal<CrosstermBackend<io::Stdout>>),
    Native(Terminal<grid::GridBackend>),
}
impl Surface {
    pub fn new(backend: CrosstermBackend<io::Stdout>, native: bool) -> io::Result<Self> {
        if native {
            Ok(Self::Native(
                Terminal::new(grid::GridBackend::new(120, 40)).unwrap(),
            ))
        } else {
            Terminal::new(backend).map(Self::Tui)
        }
    }
    pub fn resize(&mut self, area: ratatui::layout::Rect) -> io::Result<()> {
        match self {
            Self::Tui(terminal) => terminal.resize(area),
            Self::Native(terminal) => {
                terminal.backend_mut().resize(area.width, area.height);
                terminal.resize(area).unwrap();
                Ok(())
            }
        }
    }
    pub fn draw(&mut self, draw: impl FnOnce(&mut ratatui::Frame<'_>)) -> io::Result<()> {
        self.draw_sized(None, draw)
    }
    pub fn draw_host_frame(
        &mut self,
        snapshot: &runyte::workspace::HostFrame,
        depth: runyte::ui::TerminalColorDepth,
    ) -> io::Result<()> {
        let window = matches!(self, Self::Native(_));
        if window {
            capture_attached(snapshot);
        }
        self.draw_sized(Some(snapshot.editor.geometry.screen), |frame| {
            if window {
                runyte::ui::render_window_host_frame(frame, snapshot, depth);
            } else {
                runyte::ui::render_host_frame(frame, snapshot, depth);
            }
        })
    }
    fn draw_sized(
        &mut self,
        snapshot_area: Option<runyte::layout::Rect>,
        draw: impl FnOnce(&mut ratatui::Frame<'_>),
    ) -> io::Result<()> {
        match self {
            Self::Tui(terminal) => {
                terminal.draw(draw)?;
            }
            Self::Native(terminal) => {
                let bridge = BRIDGE.get().unwrap();
                let (width, height) = *bridge.dimensions.lock().unwrap();
                draw_native_grid(terminal, (width, height), snapshot_area, draw)?;
                let (background, foreground) = *bridge.default_colors.lock().unwrap();
                *bridge.frame.lock().unwrap() = Some(FrameData {
                    attachment: bridge.attachment.load(Ordering::Acquire),
                    background,
                    foreground,
                    id: *bridge.prepared.lock().unwrap(),
                    cells: terminal.backend().snapshot(),
                    media: bridge.media.lock().unwrap().clone(),
                    previews: bridge.previews.lock().unwrap().clone(),
                    overlays: bridge.overlays.lock().unwrap().clone(),
                    pane_areas: bridge.pane_areas.lock().unwrap().clone(),
                    media_input: bridge.media_input.load(Ordering::Acquire),
                    pointer_bindings: bridge.pointer_bindings.lock().unwrap().clone(),
                    window_bindings: bridge.window_bindings.lock().unwrap().clone(),
                    preview_bindings: bridge.preview_bindings.lock().unwrap().clone(),
                    preview_source: *bridge.preview_source.lock().unwrap(),
                    preview_terminal: *bridge.preview_terminal.lock().unwrap(),
                    preview_structural: bridge.preview_structural.load(Ordering::Acquire),
                    routing_serial: if snapshot_area.is_some() {
                        bridge.remote_serial.load(Ordering::Acquire)
                    } else {
                        bridge.dequeued_serial.load(Ordering::Acquire)
                    },
                    metadata_paths: bridge.metadata_paths.lock().unwrap().clone(),
                    cursor: terminal
                        .backend()
                        .cursor_visible()
                        .then(|| terminal.backend().cursor_position()),
                });
                let _ = bridge.wake.try_send(());
            }
        }
        Ok(())
    }
}

/// An attached snapshot has already been laid out by the host. Rendering it
/// into the latest requested grid would falsely label it with newer geometry.
fn draw_native_grid(
    terminal: &mut Terminal<grid::GridBackend>,
    requested: (u16, u16),
    snapshot_area: Option<runyte::layout::Rect>,
    draw: impl FnOnce(&mut ratatui::Frame<'_>),
) -> io::Result<()> {
    let (width, height) = snapshot_area.map_or(requested, |area| (area.width, area.height));
    terminal.backend_mut().resize(width, height);
    terminal.draw(draw).unwrap();
    Ok(())
}

pub(crate) enum Events {
    Tui(EventStream),
    Native {
        attachment: Arc<AtomicU64>,
        events: input_queue::Receiver,
        batch: usize,
        presented: Option<runyte::workspace::FrameId>,
        presentation_only: bool,
        routing_serial: u64,
    },
}
impl Events {
    pub fn new(native: bool) -> Self {
        if native {
            Self::Native {
                attachment: BRIDGE.get().unwrap().attachment.clone(),
                events: BRIDGE
                    .get()
                    .unwrap()
                    .receiver
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap(),
                batch: 0,
                presented: None,
                presentation_only: false,
                routing_serial: 0,
            }
        } else {
            Self::Tui(EventStream::new())
        }
    }
    pub async fn next(&mut self) -> Option<io::Result<Event>> {
        match self {
            Self::Tui(events) => events.next().await,
            Self::Native {
                attachment,
                events,
                presented,
                presentation_only,
                routing_serial,
                ..
            } => {
                *presentation_only = false;
                let input = loop {
                    let input = events.recv().await?;
                    // Geometry and close wakeups describe the window, not a
                    // document in the previously painted persistent session.
                    if matches!(input.event, Event::Resize(..))
                        || input.attachment == attachment.load(Ordering::Acquire)
                    {
                        break input;
                    }
                };
                if input.routing_serial != 0
                    && let Some(bridge) = BRIDGE.get()
                {
                    bridge
                        .dequeued_serial
                        .store(input.routing_serial, Ordering::Release);
                }
                *routing_serial = input.routing_serial;
                *presented = input.presented;
                *presentation_only = input.presentation_only;
                Some(Ok(input.event))
            }
        }
    }
    /// Drain an already queued key/text burst before preparing its result.
    /// Never wait for another event, and publish at least every 64 applied inputs.
    /// Mark pending here so later approval admission sees the unpublished state.
    pub fn defer_frame(&mut self, applied_key_or_text: bool, pending: &mut bool) -> bool {
        let Self::Native { events, batch, .. } = self else {
            return false;
        };
        *batch += 1;
        if applied_key_or_text && *batch < 64 && events.has_batchable_input() {
            *pending = true;
            true
        } else {
            *batch = 0;
            false
        }
    }

    /// The GUI may lag or coalesce host frames. Never acknowledge a newer frame
    /// than the one painted when this physical input was captured.
    pub fn presented_frame(
        &self,
        synchronous: Option<runyte::workspace::FrameId>,
    ) -> Option<runyte::workspace::FrameId> {
        match self {
            Self::Tui(_) => synchronous,
            Self::Native { presented, .. } => *presented,
        }
    }

    pub fn is_presentation_acknowledgement(&self) -> bool {
        matches!(
            self,
            Self::Native {
                presentation_only: true,
                ..
            }
        )
    }

    /// Approvals require the frame painted when their physical input arrived.
    /// Editing remains queued; plugin actions check their captured revisions
    /// at the core invocation boundary, regardless of their key or menu path.
    pub fn accepts_input(
        &self,
        host: &runyte::workspace::WorkspaceHost,
        input: &runyte::input::InputEvent,
        publication_pending: bool,
    ) -> bool {
        if matches!(self, Self::Tui(_)) {
            return true;
        }
        host.accepts_frontend_input(input, self.presented_frame(None), publication_pending)
    }
}

/// A failed worker is presentation only: no replacement App or services are started.
fn startup_failure_text(error: &anyhow::Error) -> String {
    let mut message = String::new();
    for character in format!("{error:#}").chars() {
        let character = if character.is_control() && character != '\n' {
            ' '
        } else {
            character
        };
        if message.len() + character.len_utf8() > 16 * 1024 {
            break;
        }
        message.push(character);
    }
    message
}

/// Publish close before observing failure: the worker must either see close,
/// or this observation must see its completed failure.
fn request_window_close(
    close_requested: &AtomicBool,
    done: &AtomicBool,
    failed: impl FnOnce() -> bool,
) -> bool {
    close_requested.store(true, Ordering::Release);
    let failed = failed();
    if failed {
        done.store(true, Ordering::Release);
    }
    failed
}

fn publish_worker_failure(
    close_requested: &AtomicBool,
    failure: &Mutex<Option<String>>,
    done: &AtomicBool,
    message: String,
) {
    *failure.lock().unwrap() = Some(message);
    if close_requested.load(Ordering::Acquire) {
        done.store(true, Ordering::Release);
    }
}

pub(crate) fn launch(
    worker: Box<dyn FnOnce() -> anyhow::Result<()> + Send>,
    font_size: usize,
) -> anyhow::Result<()> {
    let (input, receiver) = input_queue::channel(4096);
    let (wake, wakes) = async_channel::bounded(1);
    let bridge = Arc::new(Bridge {
        attachment: Arc::new(AtomicU64::new(0)),
        painted_attachment: AtomicU64::new(0),
        prepared: Mutex::new(None),
        presented: Mutex::new(None),
        frame: Mutex::new(None),
        media: Mutex::new(Vec::new()),
        previews: Mutex::new(Vec::new()),
        painted_media: Mutex::new(Vec::new()),
        painted_pane_areas: Mutex::new(Vec::new()),
        painted_pointer_surfaces: Mutex::new(Vec::new()),
        painted_pointer_bindings: Mutex::new(Default::default()),
        painted_window_bindings: Mutex::new(Default::default()),
        painted_preview_bindings: Mutex::new(Default::default()),
        painted_preview_target: Mutex::new(None),
        overlays: Mutex::new(Vec::new()),
        pane_areas: Mutex::new(Vec::new()),
        default_colors: Mutex::new((FALLBACK_BACKGROUND, FALLBACK_FOREGROUND)),
        media_input: AtomicBool::new(true),
        pointer_bindings: Mutex::new(Default::default()),
        window_bindings: Mutex::new(Default::default()),
        preview_bindings: Mutex::new(Default::default()),
        preview_source: Mutex::new(None),
        preview_terminal: Mutex::new(None),
        preview_structural: AtomicBool::new(false),
        dequeued_serial: AtomicU64::new(0),
        remote_serial: AtomicU64::new(0),
        metadata_paths: Mutex::new(Vec::new()),
        blocked_media: Mutex::new(MediaInputMask::default()),
        media_requests: Mutex::new(Default::default()),
        media_pointer: Mutex::new(Vec::new()),
        media_views: Mutex::new(Vec::new()),
        preview_dismissals: Mutex::new(Vec::new()),
        dimensions: Mutex::new((120, 40)),
        input,
        receiver: Mutex::new(Some(receiver)),
        pages: Mutex::new(Vec::new()),
        close_requested: AtomicBool::new(false),
        done: AtomicBool::new(false),
        failure: Mutex::new(None),
        wake,
        wakes,
    });
    BRIDGE
        .set(bridge.clone())
        .map_err(|_| anyhow::anyhow!("native frontend already started"))?;
    let completion = bridge.clone();
    let editor = std::thread::Builder::new()
        .name("runyte-editor".into())
        .spawn(move || {
            // The worker is consumed once. Failure remains in the window
            // until close; no captured editor state is reused after unwinding.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(worker))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("editor worker panicked")));
            if let Err(error) = &result {
                publish_worker_failure(
                    &completion.close_requested,
                    &completion.failure,
                    &completion.done,
                    startup_failure_text(error),
                );
            } else {
                completion.done.store(true, Ordering::Release);
            }
            let _ = completion.wake.try_send(());
            result
        })?;
    Application::new().run(move |cx| {
        #[cfg(target_os = "macos")]
        icon::install_application_icon();
        cx.text_system()
            .add_fonts(
                BUNDLED_FONTS
                    .iter()
                    .map(|face| std::borrow::Cow::Borrowed(*face))
                    .collect(),
            )
            .expect("load bundled JetBrains Mono Nerd Font faces");
        let bridge = bridge.clone();
        let bounds = Bounds::centered(None, size(px(1080.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                app_id: Some(icon::APP_ID.into()),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Runyte".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let close = bridge.clone();
                window.on_window_should_close(cx, move |_, _| {
                    if request_window_close(&close.close_requested, &close.done, || {
                        close.failure.lock().unwrap().is_some()
                    }) {
                        // X11 retains its client borrow during this callback.
                        // Quit through the async completion gate after it returns.
                        let _ = close.wake.try_send(());
                    } else {
                        let (w, h) = *close.dimensions.lock().unwrap();
                        close.send(Event::Resize(w, h));
                    }
                    false
                });
                cx.new(|cx| NativeView::new(bridge, font_size, window, cx))
            },
        )
        .expect("open Runyte window");
        icon::install();
        cx.activate(true);
    });
    editor
        .join()
        .map_err(|_| anyhow::anyhow!("editor worker panicked"))?
}

struct NativeView {
    /// The metrics of the frame on screen: painting, pointer mapping, media
    /// geometry and the IME caret all use these.
    metrics: CellMetrics,
    /// The metrics the font size asks for; the grid requested from the host.
    requested: CellMetrics,
    frame_metrics: CellMetrics,
    geometry_requests: GeometryRequests,
    bridge: Arc<Bridge>,
    focus: FocusHandle,
    frame: Option<std::rc::Rc<FrameData>>,
    glyphs: std::rc::Rc<std::cell::RefCell<cells::GlyphCache>>,
    media: media::Loader,
    previews: preview::Views,
    local_pointer: Option<pointer::Capture>,
    routing: input_routing::Queue<input_routing::Action>,
    preview_routing_ready: bool,
    composition: String,
    /// A key press left to the platform's text input, with the text it types
    /// by itself. See [`platform_text`].
    pending_text_key: Option<(KeyEvent, String)>,
    scroll: ScrollAccumulator,
    image_clipboard: Option<arboard::Clipboard>,
    viewports: std::collections::HashMap<(usize, PathBuf), viewport::Viewport>,
    reported_views: media_views::Reported,
    animation_deadline: Option<std::time::Instant>,
    animation_generation: u64,
    animation_timer: Option<Task<()>>,
    painted_images: Vec<Arc<RenderImage>>,
}
impl NativeView {
    fn new(
        bridge: Arc<Bridge>,
        font_size: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window);
        cx.observe_window_activation(window, |view, window, cx| {
            if !window.is_window_active() {
                view.queue_input(Event::FocusLost, input_routing::Action::Direct, cx);
            }
        })
        .detach();
        let frame = bridge.frame.lock().unwrap().take().map(std::rc::Rc::new);
        let (width, height) = *bridge.dimensions.lock().unwrap();
        bridge.send(Event::Resize(width, height));
        let mut geometry_requests = GeometryRequests::default();
        geometry_requests.record((width, height), CellMetrics::new(font_size));
        let wakes = bridge.wakes.clone();
        cx.spawn(async move |view, cx| {
            while wakes.recv().await.is_ok() {
                if view
                    .update(cx, |view, cx| {
                        if view.bridge.done.load(Ordering::Acquire) {
                            cx.quit();
                            return;
                        }
                        let frame = view.bridge.frame.lock().unwrap().take();
                        let changed =
                            frame.is_some() || view.bridge.failure.lock().unwrap().is_some();
                        if let Some(frame) = frame
                            && let Some(metrics) = view
                                .geometry_requests
                                .metrics((frame.cells.area.width, frame.cells.area.height))
                        {
                            view.frame_metrics = metrics;
                            if view.viewports.len() > 32 && !frame.media.is_empty() {
                                view.viewports.retain(|(id, path), _| {
                                    frame
                                        .media
                                        .iter()
                                        .any(|pane| pane.pane == *id && pane.path == *path)
                                });
                            }
                            view.frame = Some(std::rc::Rc::new(frame));
                            view.preview_routing_ready = false;
                        }
                        let loaded = view.media.poll(&view.bridge) | view.previews.poll();
                        view.apply_media_requests(cx);
                        view.report_media_views();
                        // Host-owned input needs the processed frame, not a GPU paint.
                        // Active preview navigation waits for local layout in Render.
                        view.route_pending(cx);
                        if changed || loaded || view.bridge.input.overflowed() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            metrics: CellMetrics::new(font_size),
            requested: CellMetrics::new(font_size),
            frame_metrics: CellMetrics::new(font_size),
            geometry_requests,
            media: media::Loader::new(bridge.clone()),
            previews: preview::Views::default(),
            local_pointer: None,
            routing: input_routing::Queue::default(),
            preview_routing_ready: false,
            bridge,
            focus,
            frame,
            glyphs: Default::default(),
            composition: String::new(),
            pending_text_key: None,
            scroll: ScrollAccumulator::default(),
            image_clipboard: None,
            viewports: Default::default(),
            reported_views: Default::default(),
            animation_deadline: None,
            animation_generation: 0,
            animation_timer: None,
            painted_images: Vec::new(),
        }
    }
    fn schedule_animation(
        &mut self,
        deadline: Option<std::time::Instant>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.animation_deadline == deadline {
            return;
        }
        self.animation_generation = self.animation_generation.wrapping_add(1);
        self.animation_deadline = deadline;
        self.animation_timer = None;
        let Some(deadline) = deadline else {
            return;
        };
        let generation = self.animation_generation;
        // Register during drawing so Wayland gates this callback on the compositor.
        // A minimized/occluded window cannot keep arming timers behind that gate.
        cx.on_next_frame(window, move |view, _, cx| {
            if view.animation_generation != generation {
                return;
            }
            view.animation_timer = Some(cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(deadline.saturating_duration_since(std::time::Instant::now()))
                    .await;
                let _ = view.update(cx, |view, cx| {
                    if view.animation_generation == generation {
                        view.animation_deadline = None;
                        cx.notify();
                    }
                });
            }));
        });
    }

    fn window_shortcut(
        &mut self,
        key: KeyEvent,
        bindings: &runyte::keymap::native_window::Bindings,
        cx: &mut Context<Self>,
    ) -> Option<Option<Event>> {
        let Some(runyte::input::InputEvent::Key(key)) =
            runyte::tui::input::convert_event(Event::Key(key))
                .ok()
                .flatten()
        else {
            return None;
        };
        let action = bindings.lookup(key)?;
        match action {
            runyte::keymap::native_window::Action::FontSize(delta) => {
                self.requested = CellMetrics::new(
                    (self.requested.font_size as i32 + i32::from(delta)).clamp(8, 48) as usize,
                );
                cx.notify();
            }
            runyte::keymap::native_window::Action::PasteText => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    && !text.is_empty()
                    && text.len() <= runyte::input::MAX_TEXT_INPUT_BYTES
                {
                    return Some(Some(Event::Paste(text)));
                }
            }
        }
        Some(None)
    }
    fn send(&self, event: Event) {
        self.bridge.send(event);
    }
}

impl Render for NativeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(message) = self.bridge.failure.lock().unwrap().clone() {
            return div()
                .size_full()
                .bg(rgb(FALLBACK_BACKGROUND))
                .text_color(rgb(FALLBACK_FOREGROUND))
                .font_family("JetBrainsMono Nerd Font")
                .text_size(px(self.requested.font_size))
                .p_4()
                .child(div().child("Runyte could not start"))
                .child(div().mt_4().child(message))
                .child(
                    div()
                        .mt_4()
                        .child("Close this window after reviewing the error."),
                );
        }
        let dimensions = self.requested.grid(window.viewport_size());
        self.geometry_requests.record(dimensions, self.requested);
        let painted = painted_metrics(
            self.frame_metrics,
            self.requested,
            self.frame
                .as_ref()
                .map(|frame| (frame.cells.area.width, frame.cells.area.height)),
            dimensions,
        );
        if painted != self.metrics {
            // Glyph layouts are shaped at one font size.
            self.metrics = painted;
            *self.glyphs.borrow_mut() = cells::GlyphCache::default();
        }
        let metrics = self.metrics;
        if *self.bridge.dimensions.lock().unwrap() != dimensions {
            *self.bridge.dimensions.lock().unwrap() = dimensions;
            self.send(Event::Resize(dimensions.0, dimensions.1));
        }
        let frame = self.prepare_previews(window);
        self.preview_routing_ready = true;
        self.route_pending(cx);
        let glyphs = self.glyphs.clone();
        let (background, foreground) = frame
            .as_ref()
            .map_or((FALLBACK_BACKGROUND, FALLBACK_FOREGROUND), |frame| {
                (frame.background, frame.foreground)
            });
        let mut root = div()
            .font_family("JetBrainsMono Nerd Font")
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(metrics.font_size))
            .size_full()
            .bg(rgb(background))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if view.composition.is_empty()
                    && !closes_platform_window(&event.keystroke)
                    && let Some(mut key) = translate_key(&event.keystroke)
                {
                    if event.is_held {
                        key.kind = crossterm::event::KeyEventKind::Repeat;
                    }
                    if let Some(text) = platform_text(&event.keystroke, &key) {
                        // Left unhandled, so the platform turns the press into
                        // text; `replace_text_in_range` forwards what arrives.
                        view.pending_text_key = Some((key, text.to_owned()));
                        return;
                    }
                    view.pending_text_key = None;
                    view.queue_input(Event::Key(key), input_routing::Action::Direct, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                let input = mouse_event(
                    view.metrics,
                    event.position,
                    input_routing::pointer_motion(event.pressed_button),
                    event.modifiers,
                );
                view.queue_input(input, input_routing::Action::Move(event.clone()), cx);
            }))
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, _, cx| {
                let input = mouse_event(
                    view.metrics,
                    event.position,
                    crossterm::event::MouseEventKind::Moved,
                    event.modifiers,
                );
                view.queue_input(
                    input,
                    input_routing::Action::Scroll(
                        event.clone(),
                        view.metrics,
                        std::time::Instant::now(),
                    ),
                    cx,
                );
            }));
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            let native_button = match button {
                MouseButton::Left => crossterm::event::MouseButton::Left,
                MouseButton::Middle => crossterm::event::MouseButton::Middle,
                _ => crossterm::event::MouseButton::Right,
            };
            root = root
                .on_mouse_down(
                    button,
                    cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                        let input = mouse_event(
                            view.metrics,
                            event.position,
                            crossterm::event::MouseEventKind::Down(native_button),
                            event.modifiers,
                        );
                        view.queue_input(input, input_routing::Action::Down(event.clone()), cx);
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(move |view, event: &MouseUpEvent, _, cx| {
                        let input = mouse_event(
                            view.metrics,
                            event.position,
                            crossterm::event::MouseEventKind::Up(native_button),
                            event.modifiers,
                        );
                        view.queue_input(input, input_routing::Action::Up(event.clone()), cx);
                    }),
                );
        }
        if frame.is_none() {
            root = root.child(div().text_color(rgb(0xcccccc)).child("Opening workspace…"));
        }
        self.media.begin_frame();
        let now = std::time::Instant::now();
        let mut animation_deadline = None;
        let mut visible_animations = Vec::new();
        let mut painted_images = Vec::new();
        if let Some(frame) = &frame {
            for path in &frame.metadata_paths {
                self.media.get(path, 1);
            }
            for (pane_id, _) in &frame.pane_areas {
                for pane in frame.media.iter().filter(|pane| pane.pane == *pane_id) {
                    let area = pane.body;
                    let content = self.media.get(&pane.path, pane.page);
                    let mut layer = div()
                        .absolute()
                        .left(px(area.x as f32 * metrics.width))
                        .top(px(area.y as f32 * metrics.height))
                        .w(px(area.width as f32 * metrics.width))
                        .h(px(area.height as f32 * metrics.height))
                        .overflow_hidden()
                        .bg(rgb(background));
                    layer = match content {
                        Some(Ok(page)) => {
                            let area = self.media_area(pane);
                            let view = self
                                .viewports
                                .entry((pane.pane, pane.path.clone()))
                                .or_insert_with(|| viewport::Viewport::new(pane.page));
                            view.show_page(pane.page);
                            view.show_source(&page);
                            if let Some(animation) = &page.animation {
                                let visible =
                                    animation::visible(pane.body, &frame.occluders(pane.pane));
                                if visible {
                                    visible_animations.push((pane.pane, pane.path.clone()));
                                }
                                if let Some(deadline) = view.playback.update(
                                    animation,
                                    now,
                                    !visible || view.selection.is_some(),
                                ) {
                                    animation_deadline = Some(
                                        animation_deadline
                                            .map_or(deadline, |old: std::time::Instant| {
                                                old.min(deadline)
                                            }),
                                    );
                                }
                            }
                            view.clamp([page.width, page.height], area);
                            let (origin, size) = view.geometry([page.width, page.height], area);
                            let raster = page.frame(view.playback.frame).clone();
                            painted_images.push(raster.clone());
                            layer = layer.child(
                                img(raster)
                                    .absolute()
                                    .left(px(origin[0]))
                                    .top(px(origin[1]))
                                    .w(px(size[0]))
                                    .h(px(size[1])),
                            );
                            let mut detail_error = None;
                            if pane
                                .path
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                                && let Some(detail) = media::Detail::visible(
                                    origin,
                                    size,
                                    area,
                                    window.scale_factor(),
                                    [page.width, page.height],
                                )
                            {
                                match self.media.detail(&pane.path, pane.page, detail) {
                                    Some(Ok(sharp)) => {
                                        let (origin, size) = detail.geometry(origin, size);
                                        painted_images.push(sharp.image.clone());
                                        layer = layer.child(
                                            img(sharp.image.clone())
                                                .absolute()
                                                .left(px(origin[0]))
                                                .top(px(origin[1]))
                                                .w(px(size[0]))
                                                .h(px(size[1])),
                                        );
                                    }
                                    Some(Err(error)) => {
                                        detail_error =
                                            Some(format!("PDF detail unavailable: {error}"))
                                    }
                                    None => {}
                                }
                            }
                            for bounds in view.selected_bounds(&page) {
                                layer = layer.child(
                                    div()
                                        .absolute()
                                        .left(px(origin[0] + bounds[0] * size[0]))
                                        .top(px(origin[1] + bounds[1] * size[1]))
                                        .w(px((bounds[2] - bounds[0]) * size[0]))
                                        .h(px((bounds[3] - bounds[1]) * size[1]))
                                        .bg(rgba(0x66aaff55))
                                        .border_1()
                                        .border_color(rgba(0x99ccffaa)),
                                );
                            }
                            let scale =
                                viewport::Viewport::fit_scale([page.width, page.height], area)
                                    * view.zoom;
                            let note = if !view.message.is_empty() {
                                view.message.as_str()
                            } else {
                                detail_error
                                    .as_deref()
                                    .or(page.text_error.as_deref())
                                    .unwrap_or("")
                            };
                            layer.child(
                                div()
                                    .absolute()
                                    .bottom(px(0.))
                                    .left(px(0.))
                                    .text_size(px(metrics.font_size * 0.8))
                                    .text_color(rgb(foreground))
                                    .bg(rgba((background << 8) | 0xdd))
                                    .child(
                                        if pane
                                            .path
                                            .extension()
                                            .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                                        {
                                            format!(
                                                "Page {} · {:.0}%  {}",
                                                pane.page,
                                                scale * 100.,
                                                note
                                            )
                                        } else {
                                            format!("{:.0}%  {}", scale * 100., note)
                                        },
                                    ),
                            )
                        }
                        Some(Err(error)) => {
                            let key = (pane.pane, pane.path.clone());
                            if let Some(view) = self.viewports.get_mut(&key) {
                                view.show_failure(pane.page);
                            }
                            layer.child(div().text_color(rgb(0xff8888)).child(error))
                        }
                        None => {
                            layer.child(div().text_color(rgb(foreground)).child("Loading media…"))
                        }
                    };
                    root = root.child(layer);
                }
                root = self.preview_layers(frame, *pane_id, root, &mut painted_images);
            }
        }
        self.media.end_frame();
        for (key, view) in &mut self.viewports {
            if !visible_animations.contains(key) {
                view.playback.suspend();
            }
        }
        for image in self.painted_images.drain(..) {
            if !painted_images.iter().any(|current| current.id == image.id) {
                let _ = window.drop_image(image);
            }
        }
        self.painted_images = painted_images;
        self.schedule_animation(animation_deadline, window, cx);
        let pointer_surfaces: Vec<_> = frame.as_ref().map_or_else(Vec::new, |frame| {
            let media = frame.media.iter().map(|pane| pointer::Surface {
                body: pane.body,
                target: pointer::Target::Media {
                    pane: pane.pane,
                    path: pane.path.clone(),
                    page: pane.page,
                    source: self
                        .viewports
                        .get(&(pane.pane, pane.path.clone()))
                        .filter(|view| view.page == pane.page)
                        .and_then(viewport::Viewport::source),
                },
            });
            let previews = frame.previews.iter().map(|pane| pointer::Surface {
                body: pane.body,
                target: pointer::Target::Preview(preview::Target {
                    pane: pane.pane,
                    source: pane.document.source,
                    generation: pane.document.generation,
                }),
            });
            media.chain(previews).collect()
        });
        let bindings = frame
            .as_ref()
            .map(|frame| frame.pointer_bindings.clone())
            .unwrap_or_default();
        let entity = cx.entity();
        let bridge = self.bridge.clone();
        let focus = self.focus.clone();
        let mut surface = root.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    window.handle_input(
                        &focus,
                        ElementInputHandler::new(bounds, entity.clone()),
                        cx,
                    );
                    if let Some(frame) = &frame {
                        cells::paint_cells(
                            frame,
                            bounds.origin,
                            metrics,
                            &mut glyphs.borrow_mut(),
                            window,
                            cx,
                        );
                        if frame.attachment != bridge.attachment.load(Ordering::Acquire) {
                            return;
                        }
                        let previous_attachment = bridge
                            .painted_attachment
                            .swap(frame.attachment, Ordering::AcqRel);
                        *bridge.blocked_media.lock().unwrap() = MediaInputMask {
                            metrics,
                            blocked: if frame.media_input {
                                Vec::new()
                            } else {
                                frame.media.iter().map(|pane| pane.body).collect()
                            },
                        };
                        *bridge.painted_pane_areas.lock().unwrap() = frame.pane_areas.clone();
                        *bridge.painted_media.lock().unwrap() = if frame.media_input {
                            frame.media.clone()
                        } else {
                            Vec::new()
                        };
                        *bridge.painted_pointer_surfaces.lock().unwrap() = pointer_surfaces.clone();
                        *bridge.painted_pointer_bindings.lock().unwrap() =
                            frame.pointer_bindings.clone();
                        *bridge.painted_window_bindings.lock().unwrap() =
                            frame.window_bindings.clone();
                        *bridge.painted_preview_bindings.lock().unwrap() =
                            frame.preview_bindings.clone();
                        *bridge.painted_preview_target.lock().unwrap() =
                            preview::Target::from_frame(frame);
                        let previous =
                            std::mem::replace(&mut *bridge.presented.lock().unwrap(), frame.id);
                        if previous != frame.id || previous_attachment != frame.attachment {
                            let _ = bridge.input.try_send(NativeInput {
                                attachment: frame.attachment,
                                // The envelope is consumed before event conversion.
                                event: Event::FocusGained,
                                presented: frame.id,
                                presentation_only: true,
                                pointer_target: None,
                                pointer_bindings: frame.pointer_bindings.clone(),
                                window_bindings: frame.window_bindings.clone(),
                                preview_bindings: frame.preview_bindings.clone(),
                                preview_target: preview::Target::from_frame(frame),
                                routing_serial: 0,
                            });
                        }
                    }
                },
            )
            .absolute()
            .size_full(),
        );
        if self.bridge.input.overflowed() {
            let mut banner = div()
                .absolute()
                .top(px(0.))
                .right(px(0.))
                .bg(rgb(0x8b1a1a))
                .text_color(rgb(0xffffff))
                .px_2()
                .child(pointer::overflow_hint(&bindings));
            for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
                let bindings = bindings.clone();
                banner = banner.on_mouse_down(
                    button,
                    cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                        let physical = mouse_event(
                            view.metrics,
                            event.position,
                            crossterm::event::MouseEventKind::Down(
                                input_routing::native_pointer_button(event.button),
                            ),
                            event.modifiers,
                        );
                        if pointer::dismiss_overflow(&view.bridge.input, &bindings, physical) {
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }),
                );
            }
            surface = surface.child(banner);
        }
        surface
    }
}

fn modifiers(value: gpui::Modifiers) -> KeyModifiers {
    let mut modifiers = KeyModifiers::empty();
    if value.control {
        modifiers |= KeyModifiers::CONTROL;
    }
    if value.alt {
        modifiers |= KeyModifiers::ALT;
    }
    if value.shift {
        modifiers |= KeyModifiers::SHIFT;
    }
    if value.platform {
        modifiers |= KeyModifiers::SUPER;
    }
    modifiers
}
/// The character Windows assigns to AltGr with this key, if any.
///
/// Windows reports AltGr as Ctrl+Alt, and GPUI then supplies the character the
/// layout gives that combination: on a Polish layout AltGr-z is "ż". That is
/// typed text, as it is in a terminal, not a Ctrl-Alt chord. A layout with no
/// character there supplies none, and the chord stays a chord.
fn altgr_text(key: &Keystroke) -> Option<&String> {
    if cfg!(windows) && key.modifiers.control && key.modifiers.alt && !key.modifiers.platform {
        key.key_char.as_ref()
    } else {
        None
    }
}
/// The text a key press types by itself, when the press belongs to the
/// platform's text input.
///
/// On Windows a key press becomes text only if the window leaves it
/// unhandled: the system then combines a dead key with the letter after it,
/// and lets an input method compose. A press that types a character is
/// therefore not forwarded as a key. The text that comes back is forwarded
/// instead; see [`committed_text`]. Chords, named keys and Space stay keys.
fn platform_text<'a>(key: &'a Keystroke, translated: &KeyEvent) -> Option<&'a str> {
    // Ctrl and Alt together are AltGr, which types a character as well.
    if !cfg!(windows) || key.modifiers.platform || key.modifiers.control != key.modifiers.alt {
        return None;
    }
    match translated.code {
        KeyCode::Char(character) if character != ' ' => key.key_char.as_deref(),
        _ => None,
    }
}
/// The input event for text the platform committed.
///
/// Text that is exactly what the pending key press types by itself is that
/// key press, with its modifiers and repeat state. On Windows any other
/// single character was composed, by a dead key, an input method or Caps
/// Lock, and is forwarded as a key too, so that it acts as one outside Insert
/// mode: `f` followed by a composed `é` finds `é`. Longer text is pasted.
fn committed_text(pending: Option<(KeyEvent, String)>, text: &str) -> Option<Event> {
    if text.len() > runyte::input::MAX_TEXT_INPUT_BYTES {
        return None;
    }
    if let Some((key, typed)) = pending
        && typed == text
    {
        return Some(Event::Key(key));
    }
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) if cfg!(windows) && !character.is_control() => {
            let modifiers = if character.is_uppercase() {
                KeyModifiers::SHIFT
            } else {
                KeyModifiers::NONE
            };
            Some(Event::Key(KeyEvent::new(
                KeyCode::Char(character),
                modifiers,
            )))
        }
        _ => Some(Event::Paste(text.to_owned())),
    }
}
fn translate_key(key: &Keystroke) -> Option<KeyEvent> {
    let mut held = key.modifiers;
    let code = match key.key.as_str() {
        "enter" => KeyCode::Enter,
        "escape" => KeyCode::Esc,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "insert" => KeyCode::Insert,
        "tab" if key.modifiers.shift => KeyCode::BackTab,
        "tab" => KeyCode::Tab,
        "space" => KeyCode::Char(' '),
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        value if value.starts_with('f') && value[1..].parse::<u8>().is_ok() => {
            KeyCode::F(value[1..].parse().ok()?)
        }
        _ => {
            let text = if let Some(text) = altgr_text(key) {
                held.control = false;
                held.alt = false;
                text
            } else if key.modifiers.control || key.modifiers.alt || key.modifiers.platform {
                &key.key
            } else {
                key.key_char.as_ref().unwrap_or(&key.key)
            };
            let mut chars = text.chars();
            let ch = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            KeyCode::Char(if key.modifiers.shift && ch.is_ascii_lowercase() {
                ch.to_ascii_uppercase()
            } else {
                ch
            })
        }
    };
    Some(KeyEvent::new(code, modifiers(held)))
}
/// Lines the host scrolls for one scroll event.
const LINES_PER_SCROLL_EVENT: f32 = 3.0;
/// Lines GPUI reports for one wheel notch: three on Linux and by default on
/// Windows, about one on macOS. One notch sends one scroll event, as in a
/// terminal.
const WHEEL_LINES_PER_NOTCH: f32 = if cfg!(target_os = "macos") { 1.0 } else { 3.0 };
/// A pause after which a leftover fraction no longer belongs to the gesture.
/// Linux GPUI reports no touch phases, so this ends a gesture there.
const SCROLL_GESTURE_GAP: std::time::Duration = std::time::Duration::from_millis(500);

/// Turns fractional scroll deltas (touchpads, high-resolution wheels, pixel
/// scrolling) into whole host scroll events, carrying the remainder forward
/// within a gesture.
#[derive(Default, Debug)]
struct ScrollAccumulator {
    policy: Option<[Option<runyte::keymap::pointer_actions::Action>; 4]>,
    /// Pending scroll events per axis; positive scrolls left or up.
    events: Point<f32>,
    last: Option<std::time::Instant>,
}
/// Touchpad pixels that count as one wheel notch of zoom: three rows at the
/// default 15-point font. Fixed rather than read from the live cell size, so a
/// touchpad zooms at the same speed at every font size, as a wheel does.
const ZOOM_PIXELS_PER_NOTCH: f32 = 60.0;

/// A wheel or touchpad delta as zoom notches, independent of the font size.
fn zoom_notches(delta: ScrollDelta) -> f32 {
    match delta {
        ScrollDelta::Lines(lines) => lines.y / WHEEL_LINES_PER_NOTCH,
        ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / ZOOM_PIXELS_PER_NOTCH,
    }
}

impl ScrollAccumulator {
    fn set_policy(&mut self, policy: [Option<runyte::keymap::pointer_actions::Action>; 4]) {
        if self.policy.is_some_and(|previous| previous != policy) {
            self.events = Point::default();
            self.last = None;
        }
        self.policy = Some(policy);
    }

    /// The delta in scroll events, and whether it is mainly vertical. The axis
    /// is judged on the raw delta: cells are narrower than they are tall, so
    /// converted horizontal motion would outweigh the same vertical motion.
    fn delta(delta: ScrollDelta, metrics: CellMetrics) -> (Point<f32>, bool) {
        match delta {
            ScrollDelta::Lines(lines) => (
                lines.map(|lines| lines / WHEEL_LINES_PER_NOTCH),
                lines.y.abs() >= lines.x.abs(),
            ),
            ScrollDelta::Pixels(pixels) => (
                point(
                    f32::from(pixels.x) / metrics.width / LINES_PER_SCROLL_EVENT,
                    f32::from(pixels.y) / metrics.height / LINES_PER_SCROLL_EVENT,
                ),
                pixels.y.abs() >= pixels.x.abs(),
            ),
        }
    }

    /// Adds a delta measured in scroll events and returns the events now due
    /// on the dominant axis. Reversing an axis, or a pause longer than
    /// `SCROLL_GESTURE_GAP`, discards its remainder.
    fn push(
        &mut self,
        (delta, vertical): (Point<f32>, bool),
        now: std::time::Instant,
    ) -> Option<(crossterm::event::MouseEventKind, usize)> {
        use crossterm::event::MouseEventKind::*;
        if self
            .last
            .replace(now)
            .is_some_and(|last| now.duration_since(last) > SCROLL_GESTURE_GAP)
        {
            self.events = Point::default();
        }
        let (remainder, delta, kinds) = if vertical && delta.y != 0. {
            (&mut self.events.y, delta.y, (ScrollUp, ScrollDown))
        } else if delta.x != 0. {
            (&mut self.events.x, delta.x, (ScrollLeft, ScrollRight))
        } else {
            return None;
        };
        if *remainder * delta < 0. {
            *remainder = 0.;
        }
        *remainder += delta;
        // The tolerance keeps summed fractions such as thirty 0.1-line steps
        // from falling just short of a whole event.
        let events = (remainder.abs() + 1e-3).floor().copysign(*remainder);
        *remainder -= events;
        let kind = if events > 0. { kinds.0 } else { kinds.1 };
        (events != 0.).then(|| (kind, (events.abs() as usize).min(20)))
    }
}

/// Whether the platform, not the editor, owns this key as "close the window".
///
/// On Windows Alt-F4 closes a window only when the application leaves the key
/// unhandled, so that the system turns it into a close request. That request
/// reaches the editor as the same guarded quit the title bar's button makes.
fn closes_platform_window(keystroke: &Keystroke) -> bool {
    cfg!(windows)
        && keystroke.key == "f4"
        && keystroke.modifiers.alt
        && !keystroke.modifiers.control
        && !keystroke.modifiers.shift
        && !keystroke.modifiers.platform
}

fn mouse_event(
    metrics: CellMetrics,
    position: Point<Pixels>,
    kind: crossterm::event::MouseEventKind,
    mods: gpui::Modifiers,
) -> Event {
    Event::Mouse(crossterm::event::MouseEvent {
        kind,
        column: (f32::from(position.x) / metrics.width).max(0.) as u16,
        row: (f32::from(position.y) / metrics.height).max(0.) as u16,
        modifiers: modifiers(mods),
    })
}

fn color(color: Color, default: u32) -> Hsla {
    rgb(rgb_value(color, default)).into()
}

/// Resolves a cell colour to RGB; `Reset` takes the given default.
fn rgb_value(color: Color, default: u32) -> u32 {
    match color {
        Color::Rgb(r, g, b) => (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
        Color::Reset => default,
        Color::Indexed(index) if index >= 232 => {
            let v = 8 + u32::from(index - 232) * 10;
            v * 0x010101
        }
        Color::Indexed(index) if index >= 16 => {
            let i = index - 16;
            let part = |v: u8| if v == 0 { 0 } else { 55 + u32::from(v) * 40 };
            (part(i / 36) << 16) | (part(i / 6 % 6) << 8) | part(i % 6)
        }
        value => {
            let i = match value {
                Color::Black => 0,
                Color::Red => 1,
                Color::Green => 2,
                Color::Yellow => 3,
                Color::Blue => 4,
                Color::Magenta => 5,
                Color::Cyan => 6,
                Color::Gray => 7,
                Color::DarkGray => 8,
                Color::LightRed => 9,
                Color::LightGreen => 10,
                Color::LightYellow => 11,
                Color::LightBlue => 12,
                Color::LightMagenta => 13,
                Color::LightCyan => 14,
                Color::White => 15,
                Color::Indexed(i) => usize::from(i),
                _ => 7,
            };
            [
                0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5,
                0x7f7f7f, 0xff0000, 0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
            ][i]
        }
    }
}
// Composition is kept locally until committed, so it cannot execute modal
// commands or leave partial edits in the host's transaction history.
impl EntityInputHandler for NativeView {
    fn text_for_range(
        &mut self,
        range: std::ops::Range<usize>,
        actual: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        *actual = Some(range.clone());
        String::from_utf16(
            &self
                .composition
                .encode_utf16()
                .skip(range.start)
                .take(range.len())
                .collect::<Vec<_>>(),
        )
        .ok()
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.composition.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }
    fn marked_text_range(
        &self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        (!self.composition.is_empty()).then(|| 0..self.composition.encode_utf16().count())
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.pending_text_key = None;
        self.composition.clear();
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composition.clear();
        if let Some(event) = committed_text(self.pending_text_key.take(), text) {
            self.queue_input(event, input_routing::Action::Direct, cx);
        }
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        text: &str,
        _: Option<std::ops::Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A composition began, so the pending key press became part of it.
        self.pending_text_key = None;
        if text.len() <= 4096 {
            self.composition = text.to_owned();
        }
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let metrics = self.metrics;
        let cursor = self.frame.as_ref()?.cursor.unwrap_or_default();
        Some(Bounds::new(
            bounds.origin
                + point(
                    px(cursor.x as f32 * metrics.width),
                    px(cursor.y as f32 * metrics.height),
                ),
            size(px(metrics.width), px(metrics.height)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[cfg(test)]
#[path = "tests/input.rs"]
mod tests;
