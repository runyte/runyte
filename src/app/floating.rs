// SPDX-License-Identifier: MPL-2.0

//! Pane placement is independent of its buffer or terminal identity.
use super::{App, Axis, Layout, MaximizedView, Pane, Rect, TerminalId};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct FloatingPane {
    pub pane: usize,
    pub bounds: Rect,
    pub visible: bool,
    pub maximized: Option<MaximizedView>,
}

#[derive(Default)]
pub(super) struct FloatingPanes {
    /// Back to front; creation order is the never-reused pane id.
    pub panes: Vec<FloatingPane>,
    pub terminals: Vec<TerminalId>,
    pub terminal_panes: std::collections::HashMap<TerminalId, usize>,
    pub last_terminal: Option<TerminalId>,
    pub editor: Rect,
    pub drag: Option<FloatingDrag>,
    /// The floats one hide-all put away together, back to front, and the one
    /// that had focus, so showing them again restores that arrangement
    /// without also bringing back floats hidden one at a time.
    pub stashed: Vec<usize>,
    pub stashed_focus: Option<usize>,
}

pub(super) fn clamp(mut bounds: Rect, area: Rect) -> Rect {
    bounds.width = bounds.width.max(3).min(area.width);
    bounds.height = bounds.height.max(3).min(area.height);
    bounds.x = bounds
        .x
        .max(area.x)
        .min(area.x.saturating_add(area.width - bounds.width));
    bounds.y = bounds
        .y
        .max(area.y)
        .min(area.y.saturating_add(area.height - bounds.height));
    bounds
}

impl App {
    pub(super) fn is_floating(&self, pane: usize) -> bool {
        self.floating.panes.iter().any(|float| float.pane == pane)
    }

    pub(crate) fn visible_pane_ids(&self) -> Vec<usize> {
        let mut ids = Vec::new();
        if let Some(maximized) = self.maximized {
            ids.push(maximized.pane);
        } else {
            self.layout.panes(&mut ids);
        }
        ids.extend(
            self.floating
                .panes
                .iter()
                .filter(|f| f.visible)
                .map(|f| f.pane),
        );
        ids
    }

    pub(super) fn floating_bounds(&self) -> Rect {
        let area = self.floating.editor;
        let width = area.width.saturating_mul(4) / 5;
        let height = area.height.saturating_mul(4) / 5;
        clamp(
            Rect {
                x: area.x + (area.width - width) / 2,
                y: area.y + (area.height - height) / 2,
                width,
                height,
            },
            area,
        )
    }

    pub(super) fn add_floating_placement(&mut self, pane: usize, bounds: Rect) {
        self.floating.panes.push(FloatingPane {
            pane,
            bounds,
            visible: true,
            maximized: None,
        });
        self.areas.insert(pane, bounds);
    }

    pub(super) fn raise_float(&mut self, pane: usize) {
        if let Some(index) = self.floating.panes.iter().position(|f| f.pane == pane) {
            let mut float = self.floating.panes.remove(index);
            float.visible = true;
            self.floating.panes.push(float);
            if let Some(id) = self.terminal_of_pane(pane) {
                if !self.floating.terminals.contains(&id) {
                    self.floating.terminals.push(id);
                }
                self.floating.last_terminal = Some(id);
                self.floating.terminal_panes.insert(id, pane);
            }
        }
    }

    pub(super) fn focus_placement(&mut self, pane: usize) {
        let previous = self.active_pane;
        let terminal_input = self.unbound_key_policy()
            == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            && self.active_terminal().is_some();
        self.activate_pane(pane);
        self.finish_pane_focus(previous, terminal_input);
    }

    pub(super) fn cycling_pane_ids(&self) -> Vec<usize> {
        let mut ids = Vec::new();
        if let Some(maximized) = self.maximized {
            ids.push(maximized.pane);
        } else {
            self.layout.panes(&mut ids);
        }
        let mut floating: Vec<_> = self
            .floating
            .panes
            .iter()
            .filter(|f| f.visible)
            .map(|f| f.pane)
            .collect();
        floating.sort_unstable();
        ids.extend(floating);
        ids
    }

    /// Opens a centred float showing what the active pane shows, as a split
    /// would, and focuses it. The primitive the floating scratchpad and
    /// floating terminal are built from: they replace its content next.
    pub(super) fn open_floating_pane(&mut self) {
        let pane = self.duplicate_pane(self.active_pane);
        self.add_floating_placement(pane, self.floating_bounds());
        self.focus_placement(pane);
    }

    pub(super) fn new_float(&mut self) {
        self.open_floating_pane();
        self.open_scratch_buffer();
    }

    /// Hides every visible float, or shows the floats last hidden together.
    ///
    /// With nothing stashed, every hidden float comes back; with no float at
    /// all, a scratch float is created, so the key always produces something.
    pub(super) fn toggle_all_floats(&mut self) {
        if self.floating.panes.iter().any(|f| f.visible) {
            self.hide_all_floats();
            return;
        }
        if self.floating.panes.is_empty() {
            self.new_float();
            return;
        }
        let stashed: Vec<usize> = std::mem::take(&mut self.floating.stashed)
            .into_iter()
            .filter(|pane| self.is_floating(*pane))
            .collect();
        let focus = self.floating.stashed_focus.take();
        let showing = if stashed.is_empty() {
            self.floating.panes.iter().map(|f| f.pane).collect()
        } else {
            stashed
        };
        for &pane in &showing {
            self.raise_float(pane);
            if let Some(float) = self.floating.panes.iter().find(|f| f.pane == pane) {
                self.areas.insert(pane, float.bounds);
            }
        }
        let target = focus
            .filter(|pane| showing.contains(pane))
            .or_else(|| showing.last().copied())
            .expect("at least one float to show");
        self.focus_placement(target);
    }

    pub(super) fn toggle_float(&mut self) {
        if self.is_floating(self.active_pane) {
            self.hide_float(self.active_pane);
        } else if let Some(pane) = self.floating.panes.last().map(|f| f.pane) {
            self.focus_placement(pane);
        } else {
            self.new_float();
        }
    }

    pub(super) fn hide_float(&mut self, pane: usize) {
        let Some(float) = self.floating.panes.iter_mut().find(|f| f.pane == pane) else {
            self.action_failed("the active pane is docked");
            return;
        };
        float.visible = false;
        float.maximized = None;
        self.areas.remove(&pane);
        // Hidden on its own, it no longer belongs to the group `Ctrl-w p`
        // brings back.
        self.floating.stashed.retain(|other| *other != pane);
        if self.active_pane == pane {
            let visible = self.visible_pane_ids();
            let target = self
                .previously_focused_pane
                .filter(|id| visible.contains(id))
                .or_else(|| {
                    visible
                        .iter()
                        .copied()
                        .max_by_key(|id| self.pane_focus_rank(*id))
                });
            if let Some(target) = target {
                self.focus_placement(target);
            }
        }
    }

    pub(super) fn hide_all_floats(&mut self) {
        // The floats visible now join those an earlier hide-all put away and
        // that are still hidden, so showing one float in between and hiding
        // all again does not lose the rest of the group. Back to front.
        let stashed = &self.floating.stashed;
        let group: Vec<usize> = self
            .floating
            .panes
            .iter()
            .filter(|f| f.visible || stashed.contains(&f.pane))
            .map(|f| f.pane)
            .collect();
        if self.floating.panes.iter().any(|f| f.visible) {
            self.floating.stashed_focus = self
                .is_floating(self.active_pane)
                .then_some(self.active_pane);
        }
        self.floating.stashed = group;
        for float in &mut self.floating.panes {
            float.visible = false;
            float.maximized = None;
        }
        let target = self
            .visible_pane_ids()
            .into_iter()
            .max_by_key(|id| self.pane_focus_rank(*id));
        if let Some(target) = target {
            self.focus_placement(target);
        }
    }

    pub(super) fn float_active_pane(&mut self) {
        let pane = self.active_pane;
        if self.is_floating(pane) {
            self.raise_float(pane);
            return;
        }
        self.layout = if let Some(rest) = self.layout.clone().without(pane) {
            rest
        } else {
            let replacement = self.next_pane;
            self.next_pane += 1;
            self.buffers.push(crate::buffer::Buffer::scratch());
            self.syntax.push(None);
            self.panes
                .insert(replacement, Pane::new(self.buffers.len() - 1));
            self.record_pane_opened(replacement);
            Layout::Pane(replacement)
        };
        if self.maximized.is_some_and(|m| m.pane == pane) {
            self.maximized = None;
        }
        self.add_floating_placement(pane, self.floating_bounds());
        self.raise_float(pane);
    }

    pub(super) fn dock_active_pane(&mut self) {
        let pane = self.active_pane;
        if !self.is_floating(pane) {
            self.action_failed("the active pane is already docked");
            return;
        }
        let mut docked = Vec::new();
        self.layout.panes(&mut docked);
        let target = docked
            .into_iter()
            .max_by_key(|id| self.pane_focus_rank(*id))
            .unwrap();
        self.leave_floating();
        self.layout.split(target, pane, Axis::Horizontal);
        self.maximized = None;
    }

    /// Takes the active pane out of the floating panes, for a caller that
    /// places it in the docked layout.
    pub(super) fn leave_floating(&mut self) {
        let pane = self.active_pane;
        self.floating.panes.retain(|f| f.pane != pane);
        if let Some(id) = self.active_terminal() {
            self.floating.terminals.retain(|other| *other != id);
            self.floating.terminal_panes.remove(&id);
        }
    }

    pub(super) fn new_floating_terminal(&mut self) {
        if self.is_editor_mode() {
            self.mark_unavailable(crate::service_health::EDITOR_MODE_REASON);
            return;
        }
        self.open_floating_pane();
        self.open_terminal(None);
        if let Some(id) = self.active_terminal() {
            if !self.floating.terminals.contains(&id) {
                self.floating.terminals.push(id);
            }
            self.floating.last_terminal = Some(id);
        }
    }

    pub(super) fn restore_floating_terminal(&mut self, id: TerminalId) {
        let existing = self.panes.iter().find_map(|(pane, content)| {
            (content.terminal == Some(id) && self.is_floating(*pane)).then_some(*pane)
        });
        if let Some(pane) = existing {
            self.focus_placement(pane);
        } else {
            let bounds = self
                .floating
                .terminal_panes
                .get(&id)
                .and_then(|pane| self.floating.panes.iter().find(|f| f.pane == *pane))
                .map(|f| f.bounds);
            self.open_floating_pane();
            if let Some(bounds) = bounds {
                let float = self.floating.panes.last_mut().unwrap();
                float.bounds = clamp(bounds, self.floating.editor);
                self.areas.insert(float.pane, float.bounds);
            }
            self.show_terminal(id);
            self.raise_float(self.active_pane);
        }
    }

    pub(super) fn toggle_floating_terminal(&mut self) {
        if self.is_floating(self.active_pane) && self.active_terminal().is_some() {
            self.hide_float(self.active_pane);
            return;
        }
        let id = self
            .floating
            .last_terminal
            .filter(|id| self.terminals.get(*id).is_some() && self.floating.terminals.contains(id))
            .or_else(|| {
                self.floating
                    .terminals
                    .iter()
                    .rev()
                    .copied()
                    .find(|id| self.terminals.get(*id).is_some())
            });
        if let Some(id) = id {
            self.restore_floating_terminal(id);
        } else {
            self.new_floating_terminal();
        }
    }

    /// Removes the floating panes of a terminal that has ended, in both
    /// arrangements.
    pub(super) fn remove_terminal_float(&mut self, id: TerminalId) {
        self.remove_arranged_terminal_float(id);
        if let Some(parked) = self.parked_pane() {
            self.in_arrangement_of(parked, |app| app.remove_arranged_terminal_float(id));
        }
    }

    fn remove_arranged_terminal_float(&mut self, id: TerminalId) {
        let panes: Vec<_> = self
            .floating
            .panes
            .iter()
            .filter(|f| self.terminal_of_pane(f.pane) == Some(id))
            .map(|f| f.pane)
            .collect();
        for pane in panes {
            self.remove_pane(pane);
        }
        self.floating.terminals.retain(|other| *other != id);
        self.floating.terminal_panes.remove(&id);
        if self.floating.last_terminal == Some(id) {
            self.floating.last_terminal = None;
        }
    }

    pub(super) fn next_floating_terminal(&mut self) {
        self.floating
            .terminals
            .retain(|id| self.terminals.get(*id).is_some());
        let ids = &self.floating.terminals;
        if ids.is_empty() {
            self.status("No floating terminals");
            return;
        }
        let current = self.active_terminal().or(self.floating.last_terminal);
        let next = current
            .and_then(|id| ids.iter().position(|other| *other == id))
            .map_or(0, |index| (index + 1) % ids.len());
        self.restore_floating_terminal(ids[next]);
    }
}

#[derive(Clone, Copy)]
pub(super) struct FloatingDrag {
    pane: usize,
    bounds: Rect,
    editor: Rect,
    column: u16,
    row: u16,
    edges: [bool; 4], // left, top, right, bottom; no edges means movement
    button: super::PointerButton,
}

impl App {
    pub(super) fn handle_floating_pointer(
        &mut self,
        event: super::PointerEvent,
        view: &super::PreparedView,
    ) -> bool {
        use super::{PointerButton, PointerEventKind as Kind};
        use crate::keymap::pointer_actions::Action;
        // A pane being placed in the docked layout is followed there, also
        // while the pointer crosses a floating pane.
        if matches!(self.pointer_drag, Some(super::PointerDrag::MovePane { .. })) {
            return false;
        }
        if let Some(drag) = self.floating.drag {
            match event.kind {
                Kind::Drag(button) if button == drag.button => {
                    if drag.editor != view.geometry.editor {
                        self.floating.drag = None;
                        return true;
                    }
                    let dx = i32::from(event.column) - i32::from(drag.column);
                    let dy = i32::from(event.row) - i32::from(drag.row);
                    let mut b = drag.bounds;
                    if drag.edges.iter().any(|edge| *edge) {
                        let right = i32::from(b.x) + i32::from(b.width);
                        let bottom = i32::from(b.y) + i32::from(b.height);
                        if drag.edges[0] {
                            b.x = (i32::from(b.x) + dx).clamp(i32::from(drag.editor.x), right - 3)
                                as u16;
                            b.width = (right - i32::from(b.x)) as u16;
                        }
                        if drag.edges[1] {
                            b.y = (i32::from(b.y) + dy).clamp(i32::from(drag.editor.y), bottom - 3)
                                as u16;
                            b.height = (bottom - i32::from(b.y)) as u16;
                        }
                        if drag.edges[2] {
                            b.width = (i32::from(b.width) + dx).max(3) as u16;
                        }
                        if drag.edges[3] {
                            b.height = (i32::from(b.height) + dy).max(3) as u16;
                        }
                    } else {
                        b.x = (i32::from(b.x) + dx).max(0) as u16;
                        b.y = (i32::from(b.y) + dy).max(0) as u16;
                    }
                    if let Some(float) =
                        self.floating.panes.iter_mut().find(|f| f.pane == drag.pane)
                    {
                        float.bounds = clamp(b, drag.editor);
                    }
                }
                Kind::Up(button) if button == drag.button => {
                    self.pane_pointer_owned = false;
                    self.floating.drag = None;
                }
                _ => {}
            }
            return true;
        }
        let Some(pane) =
            super::pointer_pane(view, event.column, event.row).filter(|id| self.is_floating(*id))
        else {
            return false;
        };
        let Some(prepared) = view.pane(pane) else {
            return false;
        };
        let bounds = prepared.area;
        let border = !super::rect_contains(prepared.body, event.column, event.row);
        let Kind::Down(button) = event.kind else {
            return border;
        };
        let resize = self.keymap.pointer().press(Action::Resize, event);
        let moving = self.keymap.pointer().press(Action::PaneMove, event);
        let title = event.row == bounds.y
            && event.column > bounds.x
            && event.column + 1 < bounds.x + bounds.width;
        let edges = [
            event.column == bounds.x,
            event.row == bounds.y,
            event.column + 1 == bounds.x + bounds.width,
            event.row + 1 == bounds.y + bounds.height,
        ];
        if moving {
            // The pane-move gesture places a pane in the docked layout,
            // whether it starts on a docked pane or on a floating one.
            self.begin_floating_dock(pane, button);
            return true;
        }
        if (resize && border) || (title && button == PointerButton::Left) {
            self.activate_pane_from_pointer(pane);
            if self.maximized_view(pane).is_none() && bounds.width >= 3 && bounds.height >= 3 {
                self.pane_pointer_owned = true;
                self.pane_pointer_button = Some(button);
                self.floating.drag = Some(FloatingDrag {
                    pane,
                    bounds,
                    editor: view.geometry.editor,
                    column: event.column,
                    row: event.row,
                    edges: if title { [false; 4] } else { edges },
                    button,
                });
            }
            return true;
        }
        if border {
            self.activate_pane_from_pointer(pane);
        }
        border
    }
}
