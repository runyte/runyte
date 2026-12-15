// SPDX-License-Identifier: MPL-2.0

//! Reversible keyboard placement, sharing docked drop operations with Alt-drag.
use super::pane_drag::PaneDrop;
use super::{App, Axis, Edge, InputEvent, Layout, Rect};
use crate::keymap::ui::{Action, Owner};
use crate::snapshot::{PaneSnapshot, ResizePaneSnapshot, ResizeSnapshot};

pub(super) struct PlacementPreview {
    pane: usize,
    editor: Rect,
    original_layout: Layout,
    original_bounds: Rect,
    bounds: Rect,
    moving: bool,
    floating: bool,
    edge: usize,
    drops: Vec<(PaneDrop, Rect)>,
    selected: Option<usize>,
    history: Vec<(Rect, Option<usize>)>,
    attachment: u64,
    original_floats: Vec<super::floating::FloatingPane>,
    original_maximized: Option<super::MaximizedPane>,
}

impl PlacementPreview {
    pub(super) fn moving(&self) -> bool {
        self.moving
    }

    /// What a preview places, apart from where it would put it: the pane,
    /// whether it floats and moves, and the bounds and screen it was opened
    /// over. A step changes none of it; a preview that no longer matches the
    /// live layout closes (`validate_placement_preview`).
    pub(super) fn identity(&self) -> String {
        format!(
            "{} {} {} {:?} {:?}",
            self.pane, self.moving, self.floating, self.original_bounds, self.editor
        )
    }

    /// What the steps of a preview change, for tests.
    #[cfg(test)]
    pub(super) fn describe(&self) -> String {
        format!(
            "bounds={:?} edge={} drop={:?} undo={}",
            self.bounds,
            self.edge,
            self.selected,
            self.history.len()
        )
    }
}

impl App {
    pub(super) fn begin_placement_preview(&mut self, moving: bool) {
        let floating = self.is_floating(self.active_pane);
        if !floating && self.maximized.is_some() {
            self.action_failed("Leave fullscreen or Zen before moving a docked pane");
            return;
        }
        let Some(bounds) = self.areas.get(&self.active_pane).copied() else {
            self.action_failed("Pane layout is not ready");
            return;
        };
        if self.maximized_view(self.active_pane).is_some() {
            self.action_failed("Leave fullscreen or Zen before changing this pane's geometry");
            return;
        }
        let mut drops = Vec::new();
        if !floating {
            let mut ids = Vec::new();
            self.layout.panes(&mut ids);
            let area =
                super::enclosing_area(ids.iter().filter_map(|id| self.areas.get(id).copied()))
                    .unwrap_or(bounds);
            for (axis, edge) in [
                (Axis::Horizontal, Edge::Start),
                (Axis::Horizontal, Edge::End),
                (Axis::Vertical, Edge::Start),
                (Axis::Vertical, Edge::End),
            ] {
                let mut layout = self.layout.clone();
                if layout.move_to_edge(self.active_pane, axis, edge) {
                    let mut areas = std::collections::HashMap::new();
                    layout.rectangles(area, &mut areas);
                    drops.push((PaneDrop::Edge { axis, edge }, areas[&self.active_pane]));
                }
            }
            for target in ids.into_iter().filter(|id| *id != self.active_pane) {
                for (axis, edge) in [
                    (Axis::Horizontal, Edge::Start),
                    (Axis::Horizontal, Edge::End),
                    (Axis::Vertical, Edge::Start),
                    (Axis::Vertical, Edge::End),
                ] {
                    let mut layout = self.layout.clone();
                    if layout.move_beside(self.active_pane, target, axis, edge) {
                        let mut areas = std::collections::HashMap::new();
                        layout.rectangles(area, &mut areas);
                        drops.push((
                            PaneDrop::Beside { target, axis, edge },
                            areas[&self.active_pane],
                        ));
                    }
                }
                if let Some(area) = self.areas.get(&target) {
                    drops.push((PaneDrop::Swap { target }, *area));
                }
            }
        }
        self.dismiss_popups();
        self.reset_program_input();
        self.set_placement_preview(PlacementPreview {
            pane: self.active_pane,
            editor: self.floating.editor,
            original_layout: self.layout.clone(),
            original_bounds: bounds,
            bounds,
            moving,
            floating,
            edge: 0,
            drops,
            selected: None,
            history: Vec::new(),
            attachment: self.plugins.attachment_generation,
            original_floats: self.floating.panes.clone(),
            original_maximized: self.maximized,
        });
    }

    pub(super) fn validate_placement_preview(&mut self, editor: Rect) {
        let valid = self.placement_preview.as_ref().is_none_or(|p| {
            p.attachment == self.plugins.attachment_generation
                && p.original_floats == self.floating.panes
                && p.original_maximized == self.maximized
                && p.editor == editor
                && p.pane == self.active_pane
                && p.original_layout == self.layout
                && self.areas.get(&p.pane) == Some(&p.original_bounds)
                && self.is_floating(p.pane) == p.floating
        });
        if !valid {
            self.placement_preview = None;
            self.status("Geometry preview cancelled: layout changed");
        }
    }

    pub(super) fn handle_placement_input(&mut self, input: InputEvent) {
        self.validate_placement_preview(self.floating.editor);
        let InputEvent::Key(key) = input else {
            return;
        };
        let Some(owner) = self
            .placement_preview
            .as_ref()
            .and(self.pane_geometry_owner())
        else {
            return;
        };
        self.placement_step(self.control_lookup(owner, key));
    }

    /// Runs one action of the placement preview. Its bounds and destination
    /// change with every step; it stays the same preview.
    pub(super) fn placement_step(&mut self, action: Option<Action>) {
        self.validate_placement_preview(self.floating.editor);
        if self.placement_preview.is_none() {
            return;
        }
        match action {
            Some(Action::Cancel) => {
                self.placement_preview = None;
                self.status("Geometry preview cancelled");
            }
            Some(Action::Accept) => {
                let preview = self.placement_preview.take().expect("validated preview");
                if preview.floating {
                    if let Some(float) = self
                        .floating
                        .panes
                        .iter_mut()
                        .find(|f| f.pane == preview.pane)
                    {
                        float.bounds = preview.bounds;
                    }
                } else if let Some(index) = preview.selected {
                    let mut ids = Vec::new();
                    self.layout.panes(&mut ids);
                    let area = super::enclosing_area(
                        ids.iter().filter_map(|id| self.areas.get(id).copied()),
                    )
                    .unwrap_or(preview.editor);
                    self.drop_pane(preview.pane, Some(preview.drops[index].0), area);
                } else {
                    self.status("Pane kept in its original placement");
                    return;
                }
                self.status("Pane geometry applied");
            }
            action => self.move_placement(action),
        }
    }

    /// The steps that change the preview rather than closing it.
    fn move_placement(&mut self, action: Option<Action>) {
        let preview = self.placement_preview.as_mut().expect("validated preview");
        match action {
            Some(Action::Next | Action::Previous) if !preview.moving => {
                preview.edge =
                    (preview.edge + if action == Some(Action::Next) { 1 } else { 3 }) % 4;
            }
            Some(Action::Back) => {
                if let Some((bounds, selected)) = preview.history.pop() {
                    preview.bounds = bounds;
                    preview.selected = selected;
                }
            }
            Some(
                direction @ (Action::MoveLeft
                | Action::MoveRight
                | Action::MoveUp
                | Action::MoveDown),
            ) => {
                let (dx, dy) = match direction {
                    Action::MoveLeft => (-1, 0),
                    Action::MoveRight => (1, 0),
                    Action::MoveUp => (0, -1),
                    _ => (0, 1),
                };
                if preview.floating {
                    let before = preview.bounds;
                    let mut b = before;
                    if preview.moving {
                        b.x = (i32::from(b.x) + dx).max(0) as u16;
                        b.y = (i32::from(b.y) + dy).max(0) as u16;
                    } else {
                        match preview.edge {
                            0 => b.width = (i32::from(b.width) + dx).max(3) as u16,
                            1 => b.height = (i32::from(b.height) + dy).max(3) as u16,
                            2 if dx != 0
                                && (dx < 0 && b.x > preview.editor.x || dx > 0 && b.width > 3) =>
                            {
                                b.x = (i32::from(b.x) + dx) as u16;
                                b.width = (i32::from(b.width) - dx) as u16;
                            }
                            3 if dy != 0
                                && (dy < 0 && b.y > preview.editor.y || dy > 0 && b.height > 3) =>
                            {
                                b.y = (i32::from(b.y) + dy) as u16;
                                b.height = (i32::from(b.height) - dy) as u16;
                            }
                            _ => {}
                        }
                    }
                    preview.bounds = super::floating::clamp(b, preview.editor);
                    if preview.bounds != before {
                        if preview.history.len() == 256 {
                            preview.history.remove(0);
                        }
                        preview.history.push((before, preview.selected));
                    }
                } else if !preview.drops.is_empty() {
                    // Stable destination traversal makes every Alt-drag target reachable,
                    // including overlapping swap and beside previews. The original
                    // placement is one more stop, between the last destination and the
                    // first, so cycling can return to it and Enter then keeps it.
                    let forward = dx > 0 || dy > 0;
                    let last = preview.drops.len() - 1;
                    let next = match (preview.selected, forward) {
                        (None, true) => Some(0),
                        (None, false) => Some(last),
                        (Some(i), true) => (i < last).then_some(i + 1),
                        (Some(i), false) => i.checked_sub(1),
                    };
                    if preview.history.len() == 256 {
                        preview.history.remove(0);
                    }
                    preview.history.push((preview.bounds, preview.selected));
                    preview.selected = next;
                    preview.bounds = next.map_or(preview.original_bounds, |i| preview.drops[i].1);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn placement_snapshot(&self, panes: &[PaneSnapshot]) -> Option<ResizeSnapshot> {
        let p = self.placement_preview.as_ref()?;
        let label = |action| {
            self.keymap.ui().label(
                if p.moving {
                    Owner::PaneMove
                } else {
                    Owner::PaneResize
                },
                action,
            )
        };
        let mut tiles: Vec<_> = panes
            .iter()
            .map(|pane| ResizePaneSnapshot {
                area: if pane.pane_id == p.pane {
                    p.bounds
                } else {
                    pane.area
                },
                title: pane.title.name.clone(),
                active: pane.pane_id == p.pane,
            })
            .collect();
        // The draft's outline must remain visible over all other pane previews.
        tiles.sort_by_key(|pane| pane.active);
        let selected_edge = if p.moving {
            Some(p.bounds)
        } else {
            Some(match p.edge {
                0 => Rect {
                    x: p.bounds.x + p.bounds.width.saturating_sub(1),
                    width: 1,
                    ..p.bounds
                },
                1 => Rect {
                    y: p.bounds.y + p.bounds.height.saturating_sub(1),
                    height: 1,
                    ..p.bounds
                },
                2 => Rect {
                    width: 1,
                    ..p.bounds
                },
                _ => Rect {
                    height: 1,
                    ..p.bounds
                },
            })
        };
        Some(ResizeSnapshot {
            fade: 255,
            panes: tiles,
            selected_edge,
            controls: format!(
                "{}/{}/{}/{} {}{} · {} undo",
                label(Action::MoveLeft),
                label(Action::MoveDown),
                label(Action::MoveUp),
                label(Action::MoveRight),
                if p.moving { "move" } else { "resize" },
                if p.moving {
                    String::new()
                } else {
                    format!(" · {} edge", label(Action::Next))
                },
                label(Action::Back)
            ),
            decisions: format!(
                "{} apply · {} cancel",
                label(Action::Accept),
                label(Action::Cancel)
            ),
            detail: format!(
                "{} · {} × {}",
                if p.moving && !p.floating && p.selected.is_none() {
                    "Original placement"
                } else if p.moving {
                    "Move pane"
                } else {
                    ["Right edge", "Bottom edge", "Left edge", "Top edge"][p.edge]
                },
                p.bounds.width,
                p.bounds.height
            ),
        })
    }
}
