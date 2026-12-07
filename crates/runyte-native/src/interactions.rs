// SPDX-License-Identifier: MPL-2.0

use super::{
    MediaPane, NativeView,
    media::Page,
    viewport::{Selection, Viewport},
};
use gpui::{Context, MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollWheelEvent};
use runyte::media::ViewAction;
use std::sync::Arc;

impl NativeView {
    fn media_at(&self, position: Point<Pixels>) -> Option<MediaPane> {
        if self
            .bridge
            .painted_attachment
            .load(std::sync::atomic::Ordering::Acquire)
            != self
                .bridge
                .attachment
                .load(std::sync::atomic::Ordering::Acquire)
        {
            return None;
        }
        let [x, y] = [f32::from(position.x), f32::from(position.y)];
        let owner = super::pane_at(
            &self.bridge.painted_pane_areas.lock().unwrap(),
            x / self.metrics.width,
            y / self.metrics.height,
        );
        self.bridge
            .painted_media
            .lock()
            .unwrap()
            .iter()
            .find(|pane| {
                if owner != Some(pane.pane) {
                    return false;
                }
                let area = pane.body;
                x >= area.x as f32 * self.metrics.width
                    && x < (area.x + area.width) as f32 * self.metrics.width
                    && y >= area.y as f32 * self.metrics.height
                    && y < (area.y + area.height) as f32 * self.metrics.height
            })
            .cloned()
    }
    fn local(&self, pane: &MediaPane, position: Point<Pixels>) -> [f32; 2] {
        [
            f32::from(position.x) - pane.body.x as f32 * self.metrics.width,
            f32::from(position.y) - pane.body.y as f32 * self.metrics.height,
        ]
    }
    pub(super) fn media_area(&self, pane: &MediaPane) -> [f32; 2] {
        [
            pane.body.width as f32 * self.metrics.width,
            pane.body.height as f32 * self.metrics.height,
        ]
    }
    pub(super) fn focus_media(&self, pane: &MediaPane, delta: i32) {
        let mut requests = self.bridge.media_pointer.lock().unwrap();
        if requests.len() < 256 {
            requests.push((
                self.bridge
                    .painted_attachment
                    .load(std::sync::atomic::Ordering::Acquire),
                pane.pane,
                pane.path.clone(),
                delta,
            ));
        }
        drop(requests);
        let (w, h) = *self.bridge.dimensions.lock().unwrap();
        self.send(crossterm::event::Event::Resize(w, h));
    }
    pub(super) fn media_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        input: &super::NativeInput,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .bridge
            .blocked_media
            .lock()
            .unwrap()
            .blocks(event.position)
        {
            return true;
        }
        let Some(pane) = self.media_at(event.position) else {
            return false;
        };
        use runyte::keymap::pointer_actions::Action;
        let Some(pointer) = super::pointer::event(input) else {
            return true;
        };
        let action = [
            Action::MediaPan,
            Action::MediaRegion,
            Action::MediaAutoSelect,
        ]
        .into_iter()
        .find(|action| input.pointer_bindings.press(*action, pointer));
        let toggle = event.click_count == 2
            && input
                .pointer_bindings
                .press(Action::MediaToggleZoom, pointer);
        if action.is_none() && !toggle {
            return true;
        }
        self.focus_media(&pane, 0);
        let Some(Ok(page)) = self.media.get(&pane.path, pane.page) else {
            return true;
        };
        let area = self.media_area(&pane);
        let point = self.local(&pane, event.position);
        let view = self
            .viewports
            .entry((pane.pane, pane.path.clone()))
            .or_insert_with(|| Viewport::new(pane.page));
        view.show_page(pane.page);
        view.show_source(&page);
        view.begin_pointer(
            action,
            toggle,
            point,
            super::viewport::PointerSurface {
                page: &page,
                area,
                pdf: pane
                    .path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")),
            },
        );
        cx.notify();
        true
    }
    pub(super) fn media_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .bridge
            .blocked_media
            .lock()
            .unwrap()
            .blocks(event.position)
        {
            for view in self.viewports.values_mut() {
                view.drag = None;
            }
            return true;
        }
        let Some(key) = self
            .viewports
            .iter()
            .find(|(_, view)| view.drag.is_some())
            .map(|(key, _)| key.clone())
        else {
            return false;
        };
        let pane = self
            .bridge
            .painted_media
            .lock()
            .unwrap()
            .iter()
            .find(|pane| (pane.pane, &pane.path) == (key.0, &key.1))
            .cloned();
        let Some(pane) = pane else {
            self.viewports.get_mut(&key).unwrap().drag = None;
            return true;
        };
        let Some(Ok(page)) = self.media.get(&pane.path, pane.page) else {
            return true;
        };
        let area = self.media_area(&pane);
        let point = self.local(&pane, event.position);
        let view = self.viewports.get_mut(&key).unwrap();
        view.show_source(&page);
        if event.pressed_button.is_none() {
            view.drag = None;
            return true;
        }
        view.move_pointer(point, &page, area);
        cx.notify();
        true
    }
    pub(super) fn media_mouse_up(
        &mut self,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut dragged = false;
        for view in self.viewports.values_mut() {
            dragged |= view.drag.take().is_some();
        }
        if dragged {
            cx.notify();
        }
        dragged
            || self.media_at(position).is_some()
            || self.bridge.blocked_media.lock().unwrap().blocks(position)
    }
    pub(super) fn media_scroll(
        &mut self,
        event: &ScrollWheelEvent,
        input: &super::NativeInput,
        cx: &mut Context<Self>,
    ) -> bool {
        if self
            .bridge
            .blocked_media
            .lock()
            .unwrap()
            .blocks(event.position)
        {
            return true;
        }
        let Some(pane) = self.media_at(event.position) else {
            return false;
        };
        let Some(Ok(page)) = self.media.get(&pane.path, pane.page) else {
            return true;
        };
        use runyte::keymap::pointer_actions::{Action, Trigger};
        let Some(pointer) = super::pointer::event(input) else {
            return true;
        };
        let Some(action) = [
            Action::MediaZoom,
            Action::MediaHorizontal,
            Action::MediaScroll,
        ]
        .into_iter()
        .find(|action| {
            input
                .pointer_bindings
                .matches(*action, Trigger::Wheel, pointer.modifiers)
        }) else {
            return true;
        };
        // Zoom counts wheel notches so its speed is the same at every font
        // size; panning follows the pointer in pixels.
        let delta = if action == Action::MediaZoom {
            gpui::point(0., super::zoom_notches(event.delta))
        } else {
            event
                .delta
                .pixel_delta(gpui::px(self.metrics.height))
                .map(f32::from)
        };
        let area = self.media_area(&pane);
        let point = self.local(&pane, event.position);
        let view = self
            .viewports
            .entry((pane.pane, pane.path.clone()))
            .or_insert_with(|| Viewport::new(pane.page));
        view.show_page(pane.page);
        view.show_source(&page);
        let pages = view.pointer_scroll(
            action,
            [delta.x, delta.y],
            point,
            super::viewport::PointerSurface {
                page: &page,
                area,
                pdf: pane
                    .path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf")),
            },
            &input.pointer_bindings,
        );
        if pages != 0 {
            self.focus_media(&pane, pages);
        }
        cx.notify();
        true
    }
    pub(super) fn apply_media_requests(&mut self, cx: &mut Context<Self>) {
        let requests = self.bridge.media_requests.lock().unwrap().ready(
            self.frame.as_deref(),
            self.bridge
                .attachment
                .load(std::sync::atomic::Ordering::Acquire),
        );
        if !requests.is_empty() {
            cx.notify();
        }
        let mut waiting: Vec<super::media_views::Pending> = Vec::new();
        for request in requests {
            let frame = self.frame.as_ref().unwrap();
            let (attachment, frame, pane) = (
                frame.attachment,
                frame.id.unwrap(),
                frame
                    .media
                    .iter()
                    .find(|pane| pane.pane == request.pane && pane.path == request.path)
                    .cloned(),
            );
            let Some(pane) = pane else {
                // The pane left this media first, but may return to it.
                if let Some(view) = self.viewports.get_mut(&(request.pane, request.path)) {
                    view.apply_without_page(request.action);
                }
                continue;
            };
            // A view's requests apply in order, so one waiting for its page
            // holds back those after it.
            let blocked = waiting.iter().any(|pending| {
                pending.request.pane == request.pane && pending.request.path == request.path
            });
            let page = if blocked {
                None
            } else {
                self.media.get(&pane.path, request.page)
            };
            let page = match page {
                Some(Ok(page)) => page,
                // A failed page will not become ready by waiting.
                Some(Err(_)) => {
                    if let Some(view) = self.viewports.get_mut(&(pane.pane, pane.path)) {
                        if request.page == pane.page {
                            view.show_failure(request.page);
                        } else {
                            view.apply_without_page(request.action);
                        }
                    }
                    continue;
                }
                None => {
                    waiting.push(super::media_views::Pending {
                        attachment,
                        frame,
                        request,
                    });
                    continue;
                }
            };
            let area = self.media_area(&pane);
            let view = self
                .viewports
                .entry((pane.pane, pane.path.clone()))
                .or_insert_with(|| Viewport::new(pane.page));
            view.show_page(request.page);
            view.show_source(&page);
            if request.action != ViewAction::ClearSelection {
                view.message.clear();
            }
            view.apply(request.action, &page, area);
            if request.action == ViewAction::CopySelection {
                copy_selection(
                    view,
                    &page,
                    &mut self.image_clipboard,
                    &self.frame.as_ref().unwrap().pointer_bindings,
                    cx,
                );
            }
        }
        self.bridge.media_requests.lock().unwrap().defer(waiting);
    }

    /// Tells the editor which media views have changed. This runs before any
    /// input is forwarded, so what the pointer did is known by the time the
    /// next key is decided.
    pub(super) fn report_media_views(&mut self) {
        let attachment = self
            .bridge
            .attachment
            .load(std::sync::atomic::Ordering::Acquire);
        let Some(frame) = self
            .frame
            .as_ref()
            .filter(|frame| frame.attachment == attachment)
        else {
            return;
        };
        if frame.media.is_empty() && self.reported_views.is_empty() {
            return;
        }
        let requests = self.bridge.media_requests.lock().unwrap();
        let views = frame
            .media
            .iter()
            .map(|pane| {
                let view = self.viewports.get(&(pane.pane, pane.path.clone()));
                runyte::media::ViewReport {
                    pane: pane.pane,
                    path: pane.path.clone(),
                    page: view.map_or(pane.page, |view| view.page),
                    revision: requests.applied(pane.pane, &pane.path),
                    state: view
                        .map(|view| view.state(self.media_area(pane)))
                        .unwrap_or_default()
                        .into_reportable(),
                }
            })
            .collect();
        drop(requests);
        let changed = self.reported_views.update(attachment, views);
        let mut queue = self.bridge.media_views.lock().unwrap();
        for report in changed {
            super::media_views::queue_report(&mut queue, attachment, report);
        }
    }
}

fn copy_selection(
    view: &mut Viewport,
    page: &Arc<Page>,
    clipboard: &mut Option<arboard::Clipboard>,
    bindings: &runyte::keymap::pointer_actions::Bindings,
    cx: &mut Context<NativeView>,
) {
    if let Some(text) = view.selected_text(page) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        view.message = "Copied PDF text".into();
    } else if let Some(Selection::Region(a, b)) = view.selection {
        let result = (|| -> anyhow::Result<()> {
            let image = crop_frame_rgba(page, view.playback.frame, a, b)?;
            if clipboard.is_none() {
                *clipboard = Some(arboard::Clipboard::new()?);
            }
            clipboard.as_mut().unwrap().set_image(arboard::ImageData {
                width: image.width() as usize,
                height: image.height() as usize,
                bytes: std::borrow::Cow::Owned(image.into_raw()),
            })?;
            Ok(())
        })();
        view.message = match result {
            Ok(()) => "Copied image region".into(),
            Err(error) => format!("Copy failed: {error}"),
        };
    } else {
        let action = runyte::keymap::pointer_actions::Action::MediaRegion;
        view.message = if bindings.is_default(action) {
            "Select PDF text or Shift-drag an image region first".into()
        } else {
            format!(
                "Select PDF text or use {} to select an image region first",
                bindings.label(action)
            )
        };
    }
}

#[cfg(test)]
pub(super) fn crop_rgba(page: &Page, a: [f32; 2], b: [f32; 2]) -> anyhow::Result<image::RgbaImage> {
    crop_frame_rgba(page, 0, a, b)
}

pub(super) fn crop_frame_rgba(
    page: &Page,
    frame: usize,
    a: [f32; 2],
    b: [f32; 2],
) -> anyhow::Result<image::RgbaImage> {
    let width = page.width as u32;
    let height = page.height as u32;
    let x = (a[0].min(b[0]).clamp(0., 1.) * width as f32).floor() as u32;
    let y = (a[1].min(b[1]).clamp(0., 1.) * height as f32).floor() as u32;
    let right = (a[0].max(b[0]).clamp(0., 1.) * width as f32).ceil() as u32;
    let bottom = (a[1].max(b[1]).clamp(0., 1.) * height as f32).ceil() as u32;
    anyhow::ensure!(right > x && bottom > y, "selection is empty");
    let pixels = page
        .frame(frame)
        .as_bytes(0)
        .ok_or_else(|| anyhow::anyhow!("image pixels unavailable"))?;
    let mut region = image::RgbaImage::new(right - x, bottom - y);
    for (dx, dy, pixel) in region.enumerate_pixels_mut() {
        let offset = (((dy + y) * width + dx + x) * 4) as usize;
        *pixel = image::Rgba([
            pixels[offset + 2],
            pixels[offset + 1],
            pixels[offset],
            pixels[offset + 3],
        ]);
    }
    Ok(region)
}
