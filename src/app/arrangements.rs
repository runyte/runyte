// SPDX-License-Identifier: MPL-2.0

//! The person's panes and the agent review as two arrangements of panes.
//!
//! One arrangement is visible. Its layout, floating panes, focus and mode are
//! the fields of [`App`], so code that works on "the panes" keeps working on
//! what the person sees. The other one is parked in [`AgentReview`].
//!
//! The panes of both stay in `App::panes`: an edit has to move the selections
//! of a parked pane too, and pane numbers are never reused. Code that goes
//! through `panes` therefore has to choose. To keep a pane's state valid it
//! uses all of them. To decide what the person sees or means, or to count or
//! remove panes, it uses [`App::arranged_pane_ids`].

use super::{
    App, Axis, Buffer, ContentAlignment, GeneratedViewIdentity, Layout, MaximizedPane, Mode, Pane,
    Rect, TerminalId, binding_modes::ActiveMode, changes_tree::ReviewChanges, feedback::Feedback,
    floating::FloatingPanes, live_diff::ReviewDiff,
};

/// The share of the height above the review's terminal, on the scale of
/// [`Layout::Split`].
const DIFF_SHARE: u16 = u16::MAX / 3 * 2;
/// The fewest rows in which a diff and a terminal are both usable.
const MIN_HEIGHT_FOR_TERMINAL: u16 = 15;

const EMPTY_REVIEW: &str = "Choose a change to review.\n";

/// What belongs to one arrangement and not to its panes.
struct Arrangement {
    layout: Layout,
    floating: FloatingPanes,
    maximized: Option<MaximizedPane>,
    active_pane: usize,
    previously_focused_pane: Option<usize>,
    mode: Mode,
    binding_mode: Option<ActiveMode>,
    tree_visible: bool,
    tree_focused: bool,
    tree_previous_mode: Mode,
    tree_previous_binding_mode: Option<String>,
    tree_width: Option<(usize, u16)>,
}

impl Arrangement {
    fn contains(&self, pane: usize) -> bool {
        self.layout.contains(pane) || self.floating.panes.iter().any(|float| float.pane == pane)
    }
}

#[derive(Default)]
pub(super) struct AgentReview {
    /// Whether the review is the visible arrangement.
    visible: bool,
    /// The arrangement that isn't visible. `None` until the first review.
    parked: Option<Arrangement>,
    /// The pane below the diff that shows an agent's terminal.
    pub(super) terminal_pane: Option<usize>,
    /// The terminal that comes back when the person shows the area again.
    hidden_terminal: Option<TerminalId>,
    /// The share of the height above the terminal, as the person left it.
    diff_share: Option<u16>,
    pub(super) diff: ReviewDiff,
    pub(super) changes: ReviewChanges,
    pub(super) feedback: Feedback,
}

impl App {
    pub(crate) fn reviewing(&self) -> bool {
        self.review.visible
    }

    /// Every pane of the visible arrangement, also the hidden floating ones
    /// and those behind a maximized pane.
    pub(crate) fn arranged_pane_ids(&self) -> Vec<usize> {
        let mut ids = Vec::new();
        self.layout.panes(&mut ids);
        ids.extend(self.floating.panes.iter().map(|float| float.pane));
        ids
    }

    pub(crate) fn arranged_panes(&self) -> impl Iterator<Item = (usize, &Pane)> {
        self.arranged_pane_ids()
            .into_iter()
            .filter_map(|id| Some((id, self.panes.get(&id)?)))
    }

    pub(super) fn is_parked(&self, pane: usize) -> bool {
        self.review
            .parked
            .as_ref()
            .is_some_and(|parked| parked.contains(pane))
    }

    /// A pane that names the parked arrangement, if there is one.
    pub(super) fn parked_pane(&self) -> Option<usize> {
        Some(self.review.parked.as_ref()?.active_pane)
    }

    /// The panes of the arrangement that `pane` is in, without `pane`.
    pub(super) fn panes_beside(&self, pane: usize) -> impl Iterator<Item = &Pane> {
        let parked = self.is_parked(pane);
        self.panes
            .iter()
            .filter(move |(id, _)| **id != pane && self.is_parked(**id) == parked)
            .map(|(_, pane)| pane)
    }

    /// The pane that `accept` holds for, first in the visible arrangement and
    /// then in the parked one.
    pub(super) fn find_pane(&self, accept: impl Fn(&Pane) -> bool) -> Option<usize> {
        self.panes
            .iter()
            .filter(|(_, pane)| accept(pane))
            .map(|(id, _)| *id)
            .min_by_key(|id| (self.is_parked(*id), *id))
    }

    /// Runs `change` as if the arrangement of `pane` were the visible one, for
    /// something that happens to a pane the person doesn't see. What the
    /// person is in the middle of stays as it is.
    pub(super) fn in_arrangement_of<T>(
        &mut self,
        pane: usize,
        change: impl FnOnce(&mut Self) -> T,
    ) -> T {
        if !self.is_parked(pane) {
            return change(self);
        }
        let grammar = std::mem::take(&mut self.grammar);
        let jump = self.jump.take();
        let completion = self.completion.take();
        let signature = self.signature.take();
        let hover = self.hover.take();
        let submode_return = self.submode_return.take();
        let command_mode = self.command_mode.take();
        let line_select = self.line_select.take();
        let prompt_selection = self.prompt_selection.take();
        let replace_session = self.replace_session.take();
        let append_insert = self.append_insert.take();
        let counted_insert = self.counted_insert.take();
        let block_insert = self.block_insert.take();
        let visual_block = self.visual_block.take();
        let insert_mark_pending = std::mem::take(&mut self.insert_mark_pending);
        self.exchange_arrangements();
        let result = change(self);
        self.exchange_arrangements();
        self.grammar = grammar;
        self.jump = jump;
        self.completion = completion;
        self.signature = signature;
        self.hover = hover;
        self.submode_return = submode_return;
        self.command_mode = command_mode;
        self.line_select = line_select;
        self.prompt_selection = prompt_selection;
        self.replace_session = replace_session;
        self.append_insert = append_insert;
        self.counted_insert = counted_insert;
        self.block_insert = block_insert;
        self.visual_block = visual_block;
        self.insert_mark_pending = insert_mark_pending;
        result
    }

    /// Swaps the visible arrangement with the parked one, and nothing else.
    fn exchange_arrangements(&mut self) {
        use std::mem::swap;
        let Some(parked) = self.review.parked.as_mut() else {
            return;
        };
        swap(&mut self.layout, &mut parked.layout);
        swap(&mut self.floating, &mut parked.floating);
        swap(&mut self.maximized, &mut parked.maximized);
        swap(&mut self.active_pane, &mut parked.active_pane);
        swap(
            &mut self.previously_focused_pane,
            &mut parked.previously_focused_pane,
        );
        swap(&mut self.mode, &mut parked.mode);
        swap(&mut self.binding_mode, &mut parked.binding_mode);
        swap(&mut self.directory_tree.visible, &mut parked.tree_visible);
        swap(&mut self.directory_tree.focused, &mut parked.tree_focused);
        swap(
            &mut self.directory_tree_previous_mode,
            &mut parked.tree_previous_mode,
        );
        swap(
            &mut self.directory_tree_previous_binding_mode,
            &mut parked.tree_previous_binding_mode,
        );
        swap(
            &mut self.directory_tree.width_override,
            &mut parked.tree_width,
        );
        // The screen is the same for both.
        self.floating.editor = parked.floating.editor;
        self.review.visible = !self.review.visible;
    }

    /// Goes to the review, or back from it.
    pub(super) fn toggle_agent_review(&mut self) {
        if self.reviewing() {
            self.leave_agent_review();
            return;
        }
        if let Some(reason) = self.agent_review_unavailable() {
            self.action_failed(reason);
            return;
        }
        let terminal = self.active_terminal();
        self.select_active_file_when_read();
        if self.review.parked.is_none() {
            self.review.parked = Some(self.new_review_arrangement());
        }
        self.switch_arrangement();
        // A review opened from something else shows the terminal that feedback
        // went to, unless the review shows one or the person hid it.
        let terminal = terminal.or_else(|| {
            let free =
                self.review_terminal_area().is_none() && self.review.hidden_terminal.is_none();
            self.remembered_feedback_recipient().filter(|_| free)
        });
        if let Some(terminal) = terminal {
            self.show_review_terminal(terminal, false);
        }
        self.request_git_refresh();
        self.status("agent review");
    }

    pub(super) fn leave_agent_review(&mut self) {
        if self.reviewing() {
            self.switch_arrangement();
            self.status("left the agent review");
        }
    }

    /// Why a review can't be opened. Going back is always possible.
    pub(super) fn agent_review_unavailable(&self) -> Option<String> {
        if self.reviewing() {
            None
        } else if self.is_editor_mode() {
            Some(crate::service_health::EDITOR_MODE_REASON.to_owned())
        } else {
            self.git_project_unavailable()
        }
    }

    fn new_review_arrangement(&mut self) -> Arrangement {
        let page = self.review_page();
        let pane = self.new_pane(page);
        Arrangement {
            layout: Layout::Pane(pane),
            floating: FloatingPanes::default(),
            maximized: None,
            active_pane: pane,
            previously_focused_pane: None,
            mode: Mode::Normal,
            binding_mode: None,
            tree_visible: true,
            tree_focused: true,
            tree_previous_mode: Mode::Normal,
            tree_previous_binding_mode: None,
            tree_width: None,
        }
    }

    /// The page the diff area shows while no change is open.
    pub(super) fn review_page(&mut self) -> usize {
        let identity = GeneratedViewIdentity::AgentReview;
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index)
                && buffer.generated_view_identity() == Some(&identity))
            .then_some(index)
        });
        existing.unwrap_or_else(|| {
            self.buffers.push(
                Buffer::virtual_text_identified(identity, "[agent review]", EMPTY_REVIEW)
                    .aligned(ContentAlignment::default()),
            );
            self.syntax.push(None);
            self.buffers.len() - 1
        })
    }

    fn new_pane(&mut self, buffer: usize) -> usize {
        let pane = self.next_pane;
        self.next_pane += 1;
        self.panes.insert(pane, Pane::new(buffer));
        self.record_pane_opened(pane);
        pane
    }

    fn switch_arrangement(&mut self) {
        let Some(arriving) = self.review.parked.as_ref().map(|parked| parked.active_pane) else {
            return;
        };
        self.end_pane_interactions(arriving);
        self.exchange_arrangements();
        self.directory_tree.covered = self.reviewing();
        if !self.reviewing() && self.directory_tree.visible {
            let show_hidden = self
                .directory_tree
                .show_hidden(self.config.editor.show_hidden_files);
            self.directory_tree.show(show_hidden);
        } else {
            self.directory_tree.sync_monitor();
        }
        self.place_panes(self.floating.editor);
        if !self.directory_tree.focused {
            if let Some(terminal) = self.active_terminal() {
                self.note_terminal_focused(terminal);
                self.settle_terminal_focus(terminal);
            } else if self.accepts_text_input() {
                // The mode was kept for a terminal that has ended meanwhile.
                self.set_editing_role(Mode::Normal);
            }
        }
        self.note_destination_activation();
    }

    /// Ends what belongs to this moment and not to an arrangement. Typing in a
    /// document ends too: coming back to one must not start editing it.
    fn end_pane_interactions(&mut self, arriving: usize) {
        self.cancel_program_on_focus_change(arriving);
        self.grammar.reset_prefix();
        self.cancel_pointer_drag();
        self.pane_resize = None;
        self.placement_preview = None;
        self.abandon_search_preview();
        self.dismiss_popups();
        self.jump = None;
        self.directory_tree_jump_paths.clear();
        self.line_select = None;
        if self.active_terminal().is_none()
            && (self.accepts_text_input() || self.visual_block.is_some())
        {
            self.enter_normal_mode();
        }
    }

    /// Makes the diff area above whatever the review shows.
    pub(super) fn new_review_diff_area(&mut self) -> usize {
        let page = self.review_page();
        let pane = self.new_pane(page);
        self.maximized = None;
        let below = std::mem::replace(&mut self.layout, Layout::Pane(pane));
        self.layout = Layout::Split {
            axis: Axis::Vertical,
            ratio: DIFF_SHARE,
            first: Box::new(Layout::Pane(pane)),
            second: Box::new(below),
        };
        self.place_panes(self.floating.editor);
        pane
    }

    /// The pane below the diff, if it shows a terminal or the feedback that
    /// is written in a terminal's place.
    fn review_terminal_area(&self) -> Option<usize> {
        self.review.terminal_pane.filter(|pane| {
            self.arranged_pane_ids().contains(pane)
                && (self.terminal_of_pane(*pane).is_some() || self.shows_feedback(*pane))
        })
    }

    /// The terminal the review shows below the diff, also while feedback
    /// covers it.
    pub(super) fn review_terminal(&self) -> Option<TerminalId> {
        let pane = self.review_terminal_area()?;
        self.terminal_of_pane(pane)
            .or_else(|| self.covered_terminal(pane, self.panes.get(&pane)?.buffer))
    }

    /// The pane in the terminal area's place, made below the diff when the
    /// review has none.
    pub(super) fn review_feedback_area(&mut self) -> usize {
        self.maximized = None;
        self.review_terminal_area()
            .unwrap_or_else(|| self.new_review_terminal_area())
    }

    fn new_review_terminal_area(&mut self) -> usize {
        let page = self.review_page();
        let pane = self.new_pane(page);
        let above = std::mem::replace(&mut self.layout, Layout::Pane(pane));
        self.layout = Layout::Split {
            axis: Axis::Vertical,
            ratio: self.review.diff_share.unwrap_or(DIFF_SHARE),
            first: Box::new(above),
            second: Box::new(Layout::Pane(pane)),
        };
        self.review.terminal_pane = Some(pane);
        // A program is told one size, so the area has its own first.
        self.place_panes(self.floating.editor);
        pane
    }

    pub(super) fn choose_review_terminal(&mut self, terminal: TerminalId) {
        if !self.reviewing() || self.terminals.get(terminal).is_none() {
            self.action_failed("that terminal is gone");
            return;
        }
        self.maximized = None;
        self.review.hidden_terminal = None;
        self.show_review_terminal(terminal, true);
    }

    /// Hides the terminal below the diff, or shows it again. Its program
    /// keeps running.
    pub(super) fn toggle_review_terminal(&mut self) {
        if !self.reviewing() {
            self.action_failed("open the agent review first");
            return;
        }
        // Feedback written where no terminal is shown has nothing to hide.
        let terminal = self.review_terminal();
        if let Some(pane) = self.review_terminal_area().filter(|_| terminal.is_some()) {
            if self.close_review_terminal_area(pane) {
                self.review.hidden_terminal = terminal;
                self.status("terminal hidden");
            } else {
                self.action_failed("this is the last pane of the review");
            }
            return;
        }
        let hidden = self
            .review
            .hidden_terminal
            .take()
            .filter(|terminal| self.terminals.get(*terminal).is_some());
        match hidden {
            Some(terminal) => self.choose_review_terminal(terminal),
            None => self.open_review_terminal_list(),
        }
    }

    /// Closes the area below the diff and remembers its share of the height
    /// for the next one.
    pub(super) fn close_review_terminal_area(&mut self, pane: usize) -> bool {
        self.review.diff_share = share_above(&self.layout, pane).or(self.review.diff_share);
        let closed = self.remove_pane(pane);
        if closed {
            self.review.terminal_pane = None;
        }
        closed
    }

    /// Shows a terminal below the diff, unless the review shows it already.
    /// On a screen too short for both it stays hidden, unless `asked` for.
    pub(super) fn show_review_terminal(&mut self, terminal: TerminalId, asked: bool) {
        if self
            .arranged_panes()
            .any(|(_, pane)| pane.terminal == Some(terminal))
        {
            return;
        }
        self.review.hidden_terminal = None;
        let pane = match self.review_terminal_area() {
            Some(pane) => pane,
            None => {
                let height = self.floating.editor.height;
                if !asked && (1..MIN_HEIGHT_FOR_TERMINAL).contains(&height) {
                    self.review.hidden_terminal = Some(terminal);
                    return;
                }
                self.new_review_terminal_area()
            }
        };
        self.move_terminal_to_pane(terminal, pane);
    }

    /// Closes the review's terminal area when the program in it has ended.
    pub(super) fn close_review_terminal(&mut self, terminal: TerminalId) {
        let Some(pane) = self.review.terminal_pane.filter(|pane| {
            self.panes
                .get(pane)
                .is_some_and(|pane| pane.terminal == Some(terminal))
        }) else {
            return;
        };
        if self.in_arrangement_of(pane, |app| app.remove_pane(pane)) {
            self.review.terminal_pane = None;
        }
    }

    /// Gives every pane of the visible arrangement its area, and returns the
    /// sidebar's.
    pub(super) fn place_panes(&mut self, editor: Rect) -> Option<Rect> {
        self.areas.clear();
        self.floating.editor = editor;
        let tree = (self.directory_tree.visible && self.maximized.is_none() && editor.width >= 36)
            .then(|| Rect {
                width: self.tree_width(editor.width),
                ..editor
            });
        let panes = tree.map_or(editor, |tree| Rect {
            x: editor.x.saturating_add(tree.width),
            width: editor.width.saturating_sub(tree.width),
            ..editor
        });
        if let Some(maximized) = self
            .maximized
            .filter(|maximized| self.panes.contains_key(&maximized.pane))
        {
            self.areas.insert(maximized.pane, editor);
        } else {
            self.layout.rectangles(panes, &mut self.areas);
        }
        for float in self.floating.panes.iter().filter(|float| float.visible) {
            let area = if float.maximized.is_some() {
                editor
            } else {
                super::floating::clamp(float.bounds, editor)
            };
            self.areas.insert(float.pane, area);
        }
        tree
    }
}

/// The share of the height that a pane at the bottom of a split leaves to
/// what is above it.
fn share_above(layout: &Layout, pane: usize) -> Option<u16> {
    let Layout::Split {
        axis,
        ratio,
        first,
        second,
    } = layout
    else {
        return None;
    };
    if *axis == Axis::Vertical && **second == Layout::Pane(pane) {
        return Some(*ratio);
    }
    share_above(first, pane).or_else(|| share_above(second, pane))
}
