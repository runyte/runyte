// SPDX-License-Identifier: MPL-2.0

use std::collections::HashMap;

mod expand;
mod resize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Layout {
    Pane(usize),
    Split {
        axis: Axis,
        /// Share of the available extent assigned to `first`, scaled across
        /// the full `u16` range for cell-accurate resizing on wide terminals.
        ratio: u16,
        first: Box<Layout>,
        second: Box<Layout>,
    },
}

const RATIO_SCALE: u16 = u16::MAX;
const DEFAULT_RATIO: u16 = RATIO_SCALE / 2 + 1;
const MIN_DRAWABLE_EXTENT: u16 = 3;

/// One of the two sides of an extent along an axis: left or top for
/// `Start`, right or bottom for `End`.
///
/// Moving a pane names the side it lands on; resizing names the side of a
/// subtree that moved while the rest of it stayed still.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edge {
    Start,
    End,
}

impl Layout {
    pub fn split(&mut self, pane: usize, new_pane: usize, axis: Axis) -> bool {
        match self {
            Self::Pane(id) if *id == pane => {
                *self = Self::Split {
                    axis,
                    ratio: DEFAULT_RATIO,
                    first: Box::new(Self::Pane(pane)),
                    second: Box::new(Self::Pane(new_pane)),
                };
                true
            }
            Self::Pane(_) => false,
            Self::Split { first, second, .. } => {
                first.split(pane, new_pane, axis) || second.split(pane, new_pane, axis)
            }
        }
    }

    pub fn without(self, pane: usize) -> Option<Self> {
        match self {
            Self::Pane(id) => (id != pane).then_some(Self::Pane(id)),
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => match (first.without(pane), second.without(pane)) {
                (Some(first), Some(second)) => Some(Self::Split {
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(node), None) | (None, Some(node)) => Some(node),
                (None, None) => None,
            },
        }
    }

    /// Takes `pane` out of wherever it sits and lays it along one whole side
    /// of the layout, spanning everything else across `axis`.
    ///
    /// Everything left behind keeps its shape and its proportions; only the
    /// new outermost boundary is placed, by the same slot count equalizing
    /// uses, so the moved pane is as wide (or tall) as one level column of
    /// what it now sits beside. Returns false, leaving the layout untouched,
    /// when the pane is absent, alone, or already lies along that side.
    pub fn move_to_edge(&mut self, pane: usize, axis: Axis, edge: Edge) -> bool {
        if !self.contains(pane) || self.spans_edge(pane, axis, edge) {
            return false;
        }
        let Some(rest) = self.clone().without(pane) else {
            return false;
        };
        self.replace_if_reshaped(rest.with_pane_along(pane, axis, edge))
    }

    /// This layout with `pane` laid along one whole side of it.
    fn with_pane_along(self, pane: usize, axis: Axis, edge: Edge) -> Self {
        let rest_slots = self.slots(axis);
        let (first, second, ratio) = match edge {
            Edge::Start => (Self::Pane(pane), self, ratio_for_equal_slots(1, rest_slots)),
            Edge::End => (self, Self::Pane(pane), ratio_for_equal_slots(rest_slots, 1)),
        };
        Self::Split {
            axis,
            ratio,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    /// Lays a pane that is not in the layout along one whole side of it, as
    /// [`Self::move_to_edge`] does for one that is. Returns false, leaving
    /// the layout untouched, when the pane is already in it.
    pub fn insert_at_edge(&mut self, pane: usize, axis: Axis, edge: Edge) -> bool {
        if self.contains(pane) {
            return false;
        }
        *self = self.clone().with_pane_along(pane, axis, edge);
        true
    }

    /// Splits `target` in two for a pane that is not in the layout, with the
    /// pane on its `edge` side along `axis`, as [`Self::move_beside`] does
    /// for one that is. Returns false, leaving the layout untouched, when
    /// the pane is already in it or the target is not.
    pub fn insert_beside(&mut self, pane: usize, target: usize, axis: Axis, edge: Edge) -> bool {
        if self.contains(pane) || !self.split(target, pane, axis) {
            return false;
        }
        if edge == Edge::Start {
            self.swap_children_of(target, pane);
        }
        true
    }

    /// A chain of splits along this axis can expose a pane at the whole edge
    /// without placing it directly beneath the root of the tree.
    fn spans_edge(&self, pane: usize, axis: Axis, edge: Edge) -> bool {
        match self {
            Self::Pane(id) => *id == pane,
            Self::Split {
                axis: split_axis,
                first,
                second,
                ..
            } if *split_axis == axis => match edge {
                Edge::Start => first.spans_edge(pane, axis, edge),
                Edge::End => second.spans_edge(pane, axis, edge),
            },
            _ => false,
        }
    }

    /// Takes `pane` out of wherever it sits and splits `target` in two, with
    /// `pane` on its `edge` side along `axis`.
    ///
    /// This is the split a new pane would get, so the two share the target's
    /// old area evenly. Returns false, leaving the layout untouched, when
    /// either pane is absent, they are the same pane, or `pane` already sits
    /// there.
    pub fn move_beside(&mut self, pane: usize, target: usize, axis: Axis, edge: Edge) -> bool {
        if pane == target || !self.contains(pane) || !self.contains(target) {
            return false;
        }
        let Some(mut moved) = self.clone().without(pane) else {
            return false;
        };
        if !moved.split(target, pane, axis) {
            return false;
        }
        if edge == Edge::Start {
            moved.swap_children_of(target, pane);
        }
        self.replace_if_reshaped(moved)
    }

    /// Installs `moved` unless it arranges the panes exactly as they already
    /// are, so a move that changes nothing also leaves every ratio alone.
    fn replace_if_reshaped(&mut self, moved: Self) -> bool {
        if self.same_shape(&moved) {
            return false;
        }
        *self = moved;
        true
    }

    /// Whether two trees place the same panes in the same splits, whatever
    /// their ratios.
    fn same_shape(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pane(left), Self::Pane(right)) => left == right,
            (
                Self::Split {
                    axis: left_axis,
                    first: left_first,
                    second: left_second,
                    ..
                },
                Self::Split {
                    axis: right_axis,
                    first: right_first,
                    second: right_second,
                    ..
                },
            ) => {
                left_axis == right_axis
                    && left_first.same_shape(right_first)
                    && left_second.same_shape(right_second)
            }
            _ => false,
        }
    }

    /// Reverses the split whose children are exactly the panes `first` and
    /// `second`, in that order.
    fn swap_children_of(&mut self, first: usize, second: usize) {
        let Self::Split {
            first: left,
            second: right,
            ..
        } = self
        else {
            return;
        };
        if matches!((&**left, &**right), (Self::Pane(a), Self::Pane(b)) if *a == first && *b == second)
        {
            std::mem::swap(left, right);
            return;
        }
        left.swap_children_of(first, second);
        right.swap_children_of(first, second);
    }

    pub fn panes(&self, output: &mut Vec<usize>) {
        match self {
            Self::Pane(id) => output.push(*id),
            Self::Split { first, second, .. } => {
                first.panes(output);
                second.panes(output);
            }
        }
    }

    pub fn rectangles(&self, area: Rect, output: &mut HashMap<usize, Rect>) {
        match self {
            Self::Pane(id) => {
                output.insert(*id, area);
            }
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let (first_area, second_area) = split_areas(area, *axis, *ratio);
                first.rectangles(first_area, output);
                second.rectangles(second_area, output);
            }
        }
    }

    /// Moves the shared boundary of an aligned pair, or the nearest split
    /// separating panes with unequal spans, by an exact number of
    /// screen cells within `area`.
    ///
    /// Positive deltas grow the subtree containing `first_pane`; negative
    /// deltas grow the subtree containing `second_pane`. When the split is at
    /// least six cells wide/high, both children retain the three cells needed
    /// by viewport preparation.
    pub fn resize_between_cells(
        &mut self,
        first_pane: usize,
        second_pane: usize,
        area: Rect,
        delta: i16,
    ) -> bool {
        if let Some(result) = self.resize_aligned_segment(first_pane, second_pane, area, delta) {
            return result;
        }
        match self {
            Self::Pane(_) => false,
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let first_has_first = first.contains(first_pane);
                let first_has_second = first.contains(second_pane);
                let second_has_first = second.contains(first_pane);
                let second_has_second = second.contains(second_pane);
                if first_has_first && second_has_second {
                    move_boundary(area, *axis, ratio, first, second, i32::from(delta));
                    true
                } else if first_has_second && second_has_first {
                    move_boundary(area, *axis, ratio, first, second, -i32::from(delta));
                    true
                } else if first_has_first && first_has_second {
                    let (first_area, _) = split_areas(area, *axis, *ratio);
                    first.resize_between_cells(first_pane, second_pane, first_area, delta)
                } else if second_has_first && second_has_second {
                    let (_, second_area) = split_areas(area, *axis, *ratio);
                    second.resize_between_cells(first_pane, second_pane, second_area, delta)
                } else {
                    false
                }
            }
        }
    }

    /// Gives every pane the same width, and then every pane sharing a column
    /// the same height, without moving a pane in the tree.
    ///
    /// Each boundary is placed by how many pane-wide slots lie on either side
    /// of it along its own axis. A split along that axis needs as many slots
    /// as its two children need together; a split across it needs as many as
    /// its hungrier child, because both children occupy the same slots rather
    /// than separate ones. One pane beside a stack of two therefore puts the
    /// boundary a third of the way along, which is what leaves the three of
    /// them equal.
    ///
    /// A ratio is a share of its parent's extent, so this needs no area: the
    /// same tree equalizes to the same shape at every terminal size.
    pub fn equalize(&mut self) {
        let Self::Split {
            axis,
            ratio,
            first,
            second,
        } = self
        else {
            return;
        };
        *ratio = ratio_for_equal_slots(first.slots(*axis), second.slots(*axis));
        first.equalize();
        second.equalize();
    }

    /// How many pane-wide slots this subtree occupies along `axis`.
    fn slots(&self, axis: Axis) -> u32 {
        match self {
            Self::Pane(_) => 1,
            Self::Split {
                axis: split_axis,
                first,
                second,
                ..
            } if *split_axis == axis => first.slots(axis).saturating_add(second.slots(axis)),
            Self::Split { first, second, .. } => first.slots(axis).max(second.slots(axis)),
        }
    }

    pub(crate) fn contains(&self, pane: usize) -> bool {
        match self {
            Self::Pane(candidate) => *candidate == pane,
            Self::Split { first, second, .. } => first.contains(pane) || second.contains(pane),
        }
    }

    /// Rewrites the descendant ratios so that every boundary inside this
    /// subtree keeps the screen position it had while the subtree's extent
    /// along `axis` changed from `old_extent` to `new_extent`.
    ///
    /// `edge` names the side of the subtree that moved. Everything anchored
    /// to the opposite side stays put, so the whole change is absorbed by the
    /// one child touching `edge`, and only that child recurses into a further
    /// adjustment. Perpendicular splits give both children the full extent
    /// along `axis`, so both of them see the same change.
    fn preserve_boundaries(&mut self, axis: Axis, old_extent: u16, new_extent: u16, edge: Edge) {
        if old_extent == new_extent {
            return;
        }
        let Self::Split {
            axis: split_axis,
            ratio,
            first,
            second,
        } = self
        else {
            return;
        };
        if *split_axis != axis {
            first.preserve_boundaries(axis, old_extent, new_extent, edge);
            second.preserve_boundaries(axis, old_extent, new_extent, edge);
            return;
        }
        if old_extent < 2 || new_extent < 2 {
            return;
        }
        let old_first = split_extent(old_extent, *ratio);
        let old_second = old_extent - old_first;
        let held = match edge {
            Edge::End => i32::from(old_first),
            Edge::Start => i32::from(new_extent) - i32::from(old_second),
        };
        *ratio = ratio_for_first_extent(
            new_extent,
            held,
            first.minimum_extent(axis),
            second.minimum_extent(axis),
        );
        let new_first = split_extent(new_extent, *ratio);
        if old_first != new_first {
            first.preserve_boundaries(axis, old_first, new_first, edge);
        }
        let new_second = new_extent - new_first;
        if old_second != new_second {
            second.preserve_boundaries(axis, old_second, new_second, edge);
        }
    }

    /// Smallest extent this subtree can occupy when only `edge` moves and
    /// every existing boundary inside it stays fixed.
    fn minimum_preserved_extent(&self, axis: Axis, old_extent: u16, edge: Edge) -> u16 {
        let Self::Split {
            axis: split_axis,
            ratio,
            first,
            second,
        } = self
        else {
            return MIN_DRAWABLE_EXTENT;
        };
        if *split_axis != axis {
            return first
                .minimum_preserved_extent(axis, old_extent, edge)
                .max(second.minimum_preserved_extent(axis, old_extent, edge));
        }

        let old_first = split_extent(old_extent, *ratio);
        let old_second = old_extent - old_first;
        match edge {
            Edge::Start => {
                old_second.saturating_add(first.minimum_preserved_extent(axis, old_first, edge))
            }
            Edge::End => {
                old_first.saturating_add(second.minimum_preserved_extent(axis, old_second, edge))
            }
        }
    }

    fn minimum_extent(&self, axis: Axis) -> u16 {
        match self {
            Self::Pane(_) => MIN_DRAWABLE_EXTENT,
            Self::Split {
                axis: split_axis,
                first,
                second,
                ..
            } if *split_axis == axis => first
                .minimum_extent(axis)
                .saturating_add(second.minimum_extent(axis)),
            Self::Split { first, second, .. } => {
                first.minimum_extent(axis).max(second.minimum_extent(axis))
            }
        }
    }
}

fn split_areas(area: Rect, axis: Axis, ratio: u16) -> (Rect, Rect) {
    match axis {
        Axis::Horizontal => {
            let first_width = split_extent(area.width, ratio);
            (
                Rect {
                    width: first_width,
                    ..area
                },
                Rect {
                    x: area.x + first_width,
                    width: area.width - first_width,
                    ..area
                },
            )
        }
        Axis::Vertical => {
            let first_height = split_extent(area.height, ratio);
            (
                Rect {
                    height: first_height,
                    ..area
                },
                Rect {
                    y: area.y + first_height,
                    height: area.height - first_height,
                    ..area
                },
            )
        }
    }
}

fn extent(area: Rect, axis: Axis) -> u16 {
    match axis {
        Axis::Horizontal => area.width,
        Axis::Vertical => area.height,
    }
}

fn split_extent(total: u16, ratio: u16) -> u16 {
    if total < 2 {
        return total;
    }
    ((u32::from(total) * u32::from(ratio) / u32::from(RATIO_SCALE)) as u16).clamp(1, total - 1)
}

/// Moves one split's own boundary by `delta` cells and then holds every
/// other boundary in the two subtrees where it already was.
///
/// A ratio is a share of its parent's extent, so moving this boundary
/// rescales both children's areas and would otherwise drag every nested
/// boundary along with it. Dragging one edge is meant to move that edge
/// alone, so the children re-derive their ratios against their new extents.
fn move_boundary(
    area: Rect,
    axis: Axis,
    ratio: &mut u16,
    first: &mut Layout,
    second: &mut Layout,
    delta: i32,
) {
    let total = extent(area, axis);
    if total < 2 {
        return;
    }
    let old_first = split_extent(total, *ratio);
    let old_second = total - old_first;
    *ratio = ratio_for_first_extent(
        total,
        i32::from(old_first) + delta,
        first.minimum_preserved_extent(axis, old_first, Edge::End),
        second.minimum_preserved_extent(axis, old_second, Edge::Start),
    );
    let new_first = split_extent(total, *ratio);
    // The first child's own start edge and the second child's own end edge
    // are the outer sides of `area`, which did not move; the boundary between
    // them is the one that did.
    first.preserve_boundaries(axis, old_first, new_first, Edge::End);
    second.preserve_boundaries(axis, old_second, total - new_first, Edge::Start);
}

/// The ratio placing the boundary at `desired` cells from the start of a
/// `total`-cell extent, keeping each side at its subtree's minimum.
fn ratio_for_first_extent(
    total: u16,
    desired: i32,
    first_minimum: u16,
    second_minimum: u16,
) -> u16 {
    let (minimum, maximum) = if total >= first_minimum.saturating_add(second_minimum) {
        (first_minimum, total - second_minimum)
    } else {
        (1, total - 1)
    };
    let desired = desired.clamp(i32::from(minimum), i32::from(maximum)) as u16;
    // `split_extent` floors. The ceiling here chooses the smallest ratio that
    // maps back to the requested cell boundary.
    ((u32::from(desired) * u32::from(RATIO_SCALE)).div_ceil(u32::from(total)))
        .clamp(1, u32::from(RATIO_SCALE - 1)) as u16
}

/// The ratio that hands `first` its share of `first + second` equal slots.
///
/// Every subtree occupies at least one slot, so the total is never zero.
fn ratio_for_equal_slots(first: u32, second: u32) -> u16 {
    let total = u64::from(first) + u64::from(second);
    // `split_extent` floors, so the ceiling here is what lands the boundary
    // on the intended cell rather than one short of it.
    (u64::from(first) * u64::from(RATIO_SCALE))
        .div_ceil(total)
        .clamp(1, u64::from(RATIO_SCALE - 1)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_layout_allocates_all_panes() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Vertical));
        let mut areas = HashMap::new();
        layout.rectangles(
            Rect {
                width: 100,
                height: 40,
                ..Rect::default()
            },
            &mut areas,
        );
        assert_eq!(areas[&0].width, 50);
        assert_eq!(areas[&1].height, 20);
        assert_eq!(areas[&2].y, 20);
    }

    #[test]
    fn removing_a_pane_collapses_its_split() {
        let layout = Layout::Split {
            axis: Axis::Horizontal,
            ratio: DEFAULT_RATIO,
            first: Box::new(Layout::Pane(0)),
            second: Box::new(Layout::Pane(1)),
        };
        assert!(matches!(layout.without(1), Some(Layout::Pane(0))));
    }

    #[test]
    fn resizing_changes_only_the_split_that_separates_the_pair() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Vertical));
        assert!(layout.resize_between_cells(
            1,
            2,
            Rect {
                width: 100,
                height: 40,
                ..Rect::default()
            },
            1,
        ));

        let mut areas = HashMap::new();
        layout.rectangles(
            Rect {
                width: 100,
                height: 40,
                ..Rect::default()
            },
            &mut areas,
        );
        assert_eq!(areas[&0].width, 50);
        assert_eq!(areas[&1].height, 21);
        assert_eq!(areas[&2].height, 19);
    }

    #[test]
    fn resize_ratio_is_bounded_so_both_sides_remain_visible() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.resize_between_cells(
            0,
            1,
            Rect {
                width: 10,
                height: 4,
                ..Rect::default()
            },
            i16::MAX,
        ));
        let mut areas = HashMap::new();
        layout.rectangles(
            Rect {
                width: 10,
                height: 4,
                ..Rect::default()
            },
            &mut areas,
        );
        assert_eq!(areas[&0].width, 7);
        assert_eq!(areas[&1].width, 3);
    }

    #[test]
    fn resizing_tracks_cells_at_narrow_and_wide_extents() {
        for width in [20, 80, 2_000] {
            let mut layout = Layout::Pane(0);
            assert!(layout.split(0, 1, Axis::Horizontal));
            let area = Rect {
                width,
                height: 10,
                ..Rect::default()
            };
            assert!(layout.resize_between_cells(0, 1, area, 1));
            let mut areas = HashMap::new();
            layout.rectangles(area, &mut areas);
            assert_eq!(areas[&0].width, width / 2 + 1);
            assert_eq!(areas[&1].width, width / 2 - 1);
        }
    }

    #[test]
    fn resizing_a_stacked_boundary_leaves_the_other_boundaries_where_they_were() {
        // Three panes stacked vertically. Dragging the boundary between the
        // top and middle panes must resize those two only; the middle-to-
        // bottom boundary keeps its row.
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Vertical));
        assert!(layout.split(1, 2, Axis::Vertical));
        let area = Rect {
            width: 80,
            height: 60,
            ..Rect::default()
        };
        let mut before = HashMap::new();
        layout.rectangles(area, &mut before);

        assert!(layout.resize_between_cells(0, 1, area, 5));
        let mut after = HashMap::new();
        layout.rectangles(area, &mut after);

        assert_eq!(after[&0].height, before[&0].height + 5);
        assert_eq!(after[&1].height, before[&1].height - 5);
        assert_eq!(after[&2].y, before[&2].y);
        assert_eq!(after[&2].height, before[&2].height);
    }

    #[test]
    fn resizing_a_stacked_boundary_stops_at_the_adjacent_pane_minimum() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Vertical));
        assert!(layout.split(1, 2, Axis::Vertical));
        let area = Rect {
            width: 80,
            height: 60,
            ..Rect::default()
        };
        let mut before = HashMap::new();
        layout.rectangles(area, &mut before);

        assert!(layout.resize_between_cells(0, 1, area, i16::MAX));
        let mut after = HashMap::new();
        layout.rectangles(area, &mut after);

        assert_eq!(after[&1].height, MIN_DRAWABLE_EXTENT);
        assert_eq!(after[&2], before[&2]);
        assert_eq!(after[&0].height, before[&2].y - MIN_DRAWABLE_EXTENT);
    }

    #[test]
    fn preserving_boundaries_does_not_rewrite_an_unchanged_subtree() {
        fn bottom_split_ratio(layout: &Layout) -> u16 {
            let Layout::Split { second: lower, .. } = layout else {
                panic!("expected the top split");
            };
            let Layout::Split { second: bottom, .. } = lower.as_ref() else {
                panic!("expected the middle split");
            };
            let Layout::Split { ratio, .. } = bottom.as_ref() else {
                panic!("expected the bottom split");
            };
            *ratio
        }

        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Vertical));
        assert!(layout.split(1, 2, Axis::Vertical));
        assert!(layout.split(2, 3, Axis::Vertical));
        let area = Rect {
            width: 80,
            height: 60,
            ..Rect::default()
        };
        let ratio_before = bottom_split_ratio(&layout);

        assert!(layout.resize_between_cells(0, 1, area, 5));

        assert_eq!(bottom_split_ratio(&layout), ratio_before);
    }

    #[test]
    fn resizing_a_side_by_side_boundary_leaves_the_other_boundaries_where_they_were() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Horizontal));
        let area = Rect {
            width: 120,
            height: 40,
            ..Rect::default()
        };
        let mut before = HashMap::new();
        layout.rectangles(area, &mut before);

        assert!(layout.resize_between_cells(1, 2, area, -4));
        let mut after = HashMap::new();
        layout.rectangles(area, &mut after);

        assert_eq!(after[&0].width, before[&0].width);
        assert_eq!(after[&1].width, before[&1].width - 4);
        assert_eq!(after[&2].width, before[&2].width + 4);
        assert_eq!(after[&2].x, before[&2].x - 4);
    }

    #[test]
    fn resizing_holds_boundaries_nested_across_the_perpendicular_axis() {
        // The second column is split into two rows, then split again into
        // three. Widening the first column must not disturb any row.
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Vertical));
        assert!(layout.split(2, 3, Axis::Vertical));
        let area = Rect {
            width: 100,
            height: 60,
            ..Rect::default()
        };
        let mut before = HashMap::new();
        layout.rectangles(area, &mut before);

        assert!(layout.resize_between_cells(0, 1, area, 7));
        let mut after = HashMap::new();
        layout.rectangles(area, &mut after);

        assert_eq!(after[&0].width, before[&0].width + 7);
        for pane in [1, 2, 3] {
            assert_eq!(after[&pane].y, before[&pane].y);
            assert_eq!(after[&pane].height, before[&pane].height);
            assert_eq!(after[&pane].width, before[&pane].width - 7);
        }
    }

    #[test]
    fn repeated_single_cell_resizes_do_not_drift_the_far_boundary() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Vertical));
        assert!(layout.split(1, 2, Axis::Vertical));
        let area = Rect {
            width: 80,
            height: 47,
            ..Rect::default()
        };
        let mut before = HashMap::new();
        layout.rectangles(area, &mut before);

        for _ in 0..9 {
            assert!(layout.resize_between_cells(0, 1, area, 1));
        }
        let mut after = HashMap::new();
        layout.rectangles(area, &mut after);

        assert_eq!(after[&0].height, before[&0].height + 9);
        assert_eq!(after[&2].y, before[&2].y);
        assert_eq!(after[&2].height, before[&2].height);
    }

    #[test]
    fn resize_preserves_nested_descendant_minimums_and_handles_minimum_delta() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(0, 2, Axis::Horizontal));
        let area = Rect {
            width: 30,
            height: 10,
            ..Rect::default()
        };
        assert!(layout.resize_between_cells(0, 1, area, i16::MIN));
        let mut areas = HashMap::new();
        layout.rectangles(area, &mut areas);
        assert_eq!(areas[&0].width, 7);
        assert_eq!(areas[&2].width, 3);
        assert_eq!(areas[&1].width, 20);

        assert!(layout.resize_between_cells(1, 0, area, i16::MIN));
        areas.clear();
        layout.rectangles(area, &mut areas);
        assert!(areas[&0].width >= 3);
        assert!(areas[&2].width >= 3);
        assert_eq!(areas[&1].width, 3);
    }

    fn areas_of(layout: &Layout, width: u16, height: u16) -> HashMap<usize, Rect> {
        let mut areas = HashMap::new();
        layout.rectangles(
            Rect {
                width,
                height,
                ..Rect::default()
            },
            &mut areas,
        );
        areas
    }

    /// One pane across the top and two side by side beneath it.
    fn wide_top_over_two_columns() -> Layout {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Vertical));
        assert!(layout.split(1, 2, Axis::Horizontal));
        layout
    }

    #[test]
    fn moving_a_lower_pane_to_the_left_edge_spans_the_full_height() {
        let mut layout = wide_top_over_two_columns();
        assert!(layout.move_to_edge(1, Axis::Horizontal, Edge::Start));

        let areas = areas_of(&layout, 100, 40);
        assert_eq!(
            areas[&1],
            Rect {
                x: 0,
                y: 0,
                width: 50,
                height: 40
            }
        );
        // What was left behind keeps its own stacking beside the moved pane.
        assert_eq!((areas[&0].x, areas[&0].y, areas[&0].height), (50, 0, 20));
        assert_eq!((areas[&2].x, areas[&2].y, areas[&2].height), (50, 20, 20));
    }

    #[test]
    fn moving_to_an_edge_beside_two_columns_takes_a_level_third() {
        let mut layout = wide_top_over_two_columns();
        assert!(layout.move_to_edge(0, Axis::Horizontal, Edge::End));

        let areas = areas_of(&layout, 90, 30);
        for pane in [1, 2, 0] {
            assert_eq!(areas[&pane].width, 30, "pane {pane}");
            assert_eq!(areas[&pane].height, 30, "pane {pane}");
        }
        assert_eq!(areas[&0].x, 60);
    }

    #[test]
    fn moving_to_the_bottom_edge_spans_the_full_width() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Horizontal));
        assert!(layout.move_to_edge(1, Axis::Vertical, Edge::End));

        let areas = areas_of(&layout, 80, 40);
        assert_eq!(
            areas[&1],
            Rect {
                x: 0,
                y: 20,
                width: 80,
                height: 20
            }
        );
        assert_eq!((areas[&0].width, areas[&2].width), (40, 40));
    }

    #[test]
    fn moving_a_pane_already_along_that_edge_keeps_every_ratio() {
        let mut layout = wide_top_over_two_columns();
        assert!(layout.move_to_edge(1, Axis::Horizontal, Edge::Start));
        let area = Rect {
            width: 100,
            height: 40,
            ..Rect::default()
        };
        assert!(layout.resize_between_cells(1, 0, area, 10));
        let before = areas_of(&layout, 100, 40);

        assert!(!layout.move_to_edge(1, Axis::Horizontal, Edge::Start));
        assert_eq!(areas_of(&layout, 100, 40), before);
    }

    #[test]
    fn moving_an_edge_pane_in_nested_parallel_splits_preserves_ratios() {
        for axis in [Axis::Horizontal, Axis::Vertical] {
            for edge in [Edge::Start, Edge::End] {
                let mut layout = Layout::Pane(0);
                assert!(layout.split(0, 1, axis));
                assert!(layout.split(0, 2, axis));
                assert!(layout.split(1, 3, axis));
                let pane = if edge == Edge::Start { 0 } else { 3 };
                let before = areas_of(&layout, 120, 60);
                assert!(!layout.move_to_edge(pane, axis, edge));
                assert_eq!(areas_of(&layout, 120, 60), before);
            }
        }
    }

    #[test]
    fn moving_a_lone_or_absent_pane_to_an_edge_is_refused() {
        let mut layout = Layout::Pane(0);
        assert!(!layout.move_to_edge(0, Axis::Horizontal, Edge::Start));
        assert!(matches!(layout, Layout::Pane(0)));

        let mut layout = wide_top_over_two_columns();
        assert!(!layout.move_to_edge(7, Axis::Vertical, Edge::End));
        assert!(layout.same_shape(&wide_top_over_two_columns()));
    }

    #[test]
    fn moving_beside_a_pane_splits_that_pane_on_the_named_side() {
        let mut layout = wide_top_over_two_columns();
        assert!(layout.move_beside(0, 2, Axis::Vertical, Edge::End));
        let areas = areas_of(&layout, 100, 40);
        assert_eq!((areas[&1].x, areas[&1].height), (0, 40));
        assert_eq!((areas[&2].x, areas[&2].y, areas[&2].height), (50, 0, 20));
        assert_eq!((areas[&0].x, areas[&0].y, areas[&0].height), (50, 20, 20));

        let mut layout = wide_top_over_two_columns();
        assert!(layout.move_beside(0, 1, Axis::Horizontal, Edge::Start));
        let areas = areas_of(&layout, 100, 40);
        assert_eq!((areas[&0].x, areas[&0].width), (0, 25));
        assert_eq!((areas[&1].x, areas[&1].width), (25, 25));
        assert_eq!((areas[&2].x, areas[&2].width), (50, 50));
        for pane in [0, 1, 2] {
            assert_eq!(areas[&pane].height, 40, "pane {pane}");
        }
    }

    #[test]
    fn moving_beside_itself_or_where_it_already_sits_is_refused() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        let area = Rect {
            width: 100,
            height: 10,
            ..Rect::default()
        };
        assert!(layout.resize_between_cells(0, 1, area, 15));
        let before = areas_of(&layout, 100, 10);

        assert!(!layout.move_beside(1, 1, Axis::Horizontal, Edge::Start));
        assert!(!layout.move_beside(1, 0, Axis::Horizontal, Edge::End));
        assert!(!layout.move_beside(1, 9, Axis::Horizontal, Edge::End));
        assert_eq!(areas_of(&layout, 100, 10), before);

        assert!(layout.move_beside(1, 0, Axis::Horizontal, Edge::Start));
        assert_eq!(areas_of(&layout, 100, 10)[&1].x, 0);
    }

    #[test]
    fn equalizing_levels_a_row_of_columns() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Horizontal));
        let area = Rect {
            width: 90,
            height: 30,
            ..Rect::default()
        };
        assert!(layout.resize_between_cells(0, 1, area, 20));

        layout.equalize();
        let mut areas = HashMap::new();
        layout.rectangles(area, &mut areas);
        for pane in [0, 1, 2] {
            assert_eq!(areas[&pane].width, 30, "pane {pane}");
            assert_eq!(areas[&pane].height, 30, "pane {pane}");
        }
    }

    #[test]
    fn equalizing_levels_each_column_against_its_own_rows() {
        // One column on the left, two stacked panes in the middle column, and
        // three stacked in the right one.
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Horizontal));
        assert!(layout.split(1, 3, Axis::Vertical));
        assert!(layout.split(2, 4, Axis::Vertical));
        assert!(layout.split(4, 5, Axis::Vertical));

        layout.equalize();
        let area = Rect {
            width: 90,
            height: 60,
            ..Rect::default()
        };
        let mut areas = HashMap::new();
        layout.rectangles(area, &mut areas);
        for pane in 0..=5 {
            assert_eq!(areas[&pane].width, 30, "pane {pane}");
        }
        assert_eq!(areas[&0].height, 60);
        for pane in [1, 3] {
            assert_eq!(areas[&pane].height, 30, "pane {pane}");
        }
        for pane in [2, 4, 5] {
            assert_eq!(areas[&pane].height, 20, "pane {pane}");
        }
    }

    #[test]
    fn equalizing_keeps_a_pane_that_spans_the_full_width_spanning_it() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Vertical));
        assert!(layout.split(1, 2, Axis::Horizontal));
        let area = Rect {
            width: 80,
            height: 40,
            ..Rect::default()
        };
        assert!(layout.resize_between_cells(1, 2, area, 15));

        layout.equalize();
        let mut areas = HashMap::new();
        layout.rectangles(area, &mut areas);
        assert_eq!(
            areas[&0].width, 80,
            "the arrangement into columns is unchanged"
        );
        assert_eq!(areas[&0].height, 20);
        assert_eq!(areas[&1].width, 40);
        assert_eq!(areas[&2].width, 40);
        assert_eq!(areas[&1].height, 20);
        assert_eq!(areas[&2].height, 20);
    }

    #[test]
    fn equalizing_an_already_level_layout_changes_nothing() {
        let mut layout = Layout::Pane(0);
        assert!(layout.split(0, 1, Axis::Horizontal));
        assert!(layout.split(1, 2, Axis::Vertical));
        let area = Rect {
            width: 100,
            height: 40,
            ..Rect::default()
        };
        let mut before = HashMap::new();
        layout.rectangles(area, &mut before);

        layout.equalize();
        let mut after = HashMap::new();
        layout.rectangles(area, &mut after);
        assert_eq!(before, after);
    }

    #[test]
    fn equalizing_a_single_pane_is_a_no_op() {
        let mut layout = Layout::Pane(7);
        layout.equalize();
        assert!(matches!(layout, Layout::Pane(7)));
    }
}
