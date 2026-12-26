// SPDX-License-Identifier: MPL-2.0

//! The diff of the one file open in the agent review.
//!
//! What Git, the file on disk and the comparison worker report is only stored
//! when it arrives. [`App::settle_review_diff`] turns it into buffers, panes
//! and positions, once for each frame and only while the review is visible, so
//! an update never touches the panes of the parked arrangement.

use std::{
    collections::HashMap,
    ffi::OsString,
    ops::RangeInclusive,
    path::{Path, PathBuf},
    sync::Arc,
};

use super::{
    App, Axis, Buffer, GeneratedViewIdentity, Pane, diff_work, movement::selection_is_deliberate,
    view_position::ViewPosition,
};
use crate::{
    diff::Side,
    diff_view::{DiffSession, DiffSide, MAX_DIFF_BYTES},
    feedback::{UnifiedSelection, unified_selection},
    git::{ChangedEntry, ChangedFile, GitOperation, Repository, ReviewBase, ReviewBaseSource},
    review_diff::{ReviewComparison, TextDifference},
    review_file::{ReviewContent, ReviewFileWatch, ReviewTarget},
    selection::{Range, Selection},
};

/// The fewest columns in which two panes side by side are readable.
const SIDE_BY_SIDE_WIDTH: u16 = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DiffForm {
    SideBySide,
    Unified,
}

/// What the diff area shows. This decides its panes and their buffers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Shape {
    /// A short text, in the right side's buffer.
    Message,
    Diff(DiffForm),
}

/// The buffers of the diff. Buffer numbers are never reused, so the next file
/// gets the same ones.
#[derive(Clone, Copy, Debug, Default)]
struct DiffBuffers {
    left: Option<usize>,
    right: Option<usize>,
    unified: Option<usize>,
}

/// A place in a file, independent of the form it is read in.
#[derive(Clone, Copy, Debug)]
struct Place {
    side: Side,
    line: usize,
    column: usize,
    /// Rows of the view above that line.
    above: usize,
}

/// One side's text, or why there is none to compare.
type SideText = Result<Arc<str>, String>;

/// Lines of the reviewed file as rows of the diff show them.
pub(super) struct ReviewedLines {
    /// The file the lines are in. The old side of a renamed file has the
    /// old name.
    pub(super) path: PathBuf,
    /// Zero-based.
    pub(super) first: usize,
    pub(super) last: usize,
    /// Which text the lines come from.
    pub(super) source: String,
    /// Whether `text` is rows of the unified diff instead of lines of the
    /// file.
    pub(super) diff: bool,
    pub(super) text: String,
}

struct OpenDiff {
    repository: Repository,
    /// Relative to the repository.
    path: PathBuf,
    original_path: Option<PathBuf>,
    entry: ChangedEntry,
    mode_changed: bool,
    base: Option<String>,
    source: Option<ReviewBaseSource>,
    /// Whether the text of `source` still has to be asked for.
    ask: bool,
    old: Option<SideText>,
    new: Option<SideText>,
    /// Git takes a CRLF on disk as the LF it stores.
    converted: bool,
    old_absent: bool,
    new_absent: bool,
    /// `old`, `new` or what is known of the file changed and wasn't shown yet.
    changed: bool,
    comparing: bool,
    /// Something new waits because the person is using what is shown.
    held: bool,
    /// A comparison that waits until it may be shown.
    ready: Option<Box<ReviewComparison>>,
    shown: Option<Box<ReviewComparison>>,
    shape: Shape,
    /// One pane, or the left and the right one.
    panes: Vec<usize>,
    /// Where the reader is, or was in this file before.
    place: Option<Place>,
}

impl OpenDiff {
    /// The file on disk, and the one its old text comes from.
    fn file_paths(&self) -> Vec<PathBuf> {
        std::iter::once(&self.path)
            .chain(&self.original_path)
            .map(|path| self.repository.workdir().join(path))
            .collect()
    }

    fn describe(&mut self, file: &ReviewedFile) {
        self.original_path.clone_from(&file.original_path);
        self.entry = file.entry;
        self.mode_changed = file.mode_changed;
        self.base.clone_from(&file.base);
        if self.source != file.source {
            self.source.clone_from(&file.source);
            self.ask = true;
        }
        self.changed = true;
    }
}

/// What the change set says about a path, or can be said without it.
struct ReviewedFile {
    original_path: Option<PathBuf>,
    entry: ChangedEntry,
    mode_changed: bool,
    base: Option<String>,
    source: Option<ReviewBaseSource>,
}

#[derive(Default)]
pub(super) struct ReviewDiff {
    open: Option<OpenDiff>,
    watch: Option<ReviewFileWatch>,
    buffers: DiffBuffers,
    /// The pane that shows the next diff when none is open.
    area: Option<usize>,
    /// The form the person chose.
    form: Option<DiffForm>,
    places: HashMap<PathBuf, Place>,
    /// Counts the opened files, so a comparison of an earlier one is dropped.
    generation: u64,
}

impl ReviewDiff {
    pub(super) fn comparing(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.comparing)
    }

    pub(super) fn receive_comparison(
        &mut self,
        generation: u64,
        comparison: Box<ReviewComparison>,
    ) -> bool {
        match &mut self.open {
            Some(open) if generation == self.generation => {
                open.comparing = false;
                open.ready = Some(comparison);
                true
            }
            _ => false,
        }
    }

    /// Lets a test say what the file has instead of the disk.
    #[cfg(test)]
    pub(super) fn stop_watching(&mut self) {
        self.watch = None;
    }

    fn receive_file(&mut self) -> bool {
        let content = self.watch.as_mut().and_then(ReviewFileWatch::take);
        content.is_some_and(|content| self.receive_content(content))
    }

    pub(super) fn receive_content(&mut self, content: ReviewContent) -> bool {
        let Some(open) = &mut self.open else {
            return false;
        };
        open.new_absent = content == ReviewContent::Absent;
        open.new = Some(match content {
            ReviewContent::Text(text) => Ok(text),
            ReviewContent::Absent => Ok("".into()),
            ReviewContent::Binary => Err(BINARY.to_owned()),
            ReviewContent::TooLarge => Err(too_large()),
            ReviewContent::NotAFile => Err(
                "This path is a link or another special file, or leads out of the \
                     repository."
                    .to_owned(),
            ),
            ReviewContent::Unreadable(reason) => Err(format!("This file can't be read: {reason}")),
        });
        open.changed = true;
        true
    }

    fn receive_base(&mut self, path: &Path, source: &ReviewBaseSource, base: ReviewBase) {
        let Some(open) = &mut self.open else {
            return;
        };
        if open.path != path || open.source.as_ref() != Some(source) {
            return;
        }
        open.old_absent = base == ReviewBase::Absent;
        open.converted = matches!(base, ReviewBase::ConvertedText(_));
        open.old = Some(match base {
            ReviewBase::Text(text) | ReviewBase::ConvertedText(text) => Ok(text.into()),
            ReviewBase::Absent => Ok("".into()),
            ReviewBase::Binary => Err(BINARY.to_owned()),
            ReviewBase::TooLarge => Err(too_large()),
            ReviewBase::Filtered(filter) => Err(format!(
                "Git stores this file through the content filter \"{filter}\", so its old text \
                 can't be compared with the file."
            )),
            ReviewBase::Unreadable(reason) => {
                Err(format!("The old text of this file can't be read: {reason}"))
            }
        });
        open.changed = true;
    }
}

const BINARY: &str = "This is a binary file.";

fn too_large() -> String {
    let limit = MAX_DIFF_BYTES / 1024 / 1024;
    format!("This file is larger than {limit} MiB, which is too large to compare.")
}

/// Why a changed path has no text to compare, whatever it contains.
fn special(entry: ChangedEntry) -> Option<&'static str> {
    match entry {
        ChangedEntry::File => None,
        ChangedEntry::SymbolicLink => Some("This is a symbolic link."),
        ChangedEntry::Submodule => Some("This is a submodule. Its commit changed."),
        ChangedEntry::Repository => {
            Some("This is another Git repository. Its files are not part of this one.")
        }
    }
}

impl App {
    /// Takes what background readers of the file system have for the views,
    /// and says whether anything changed.
    pub(crate) fn poll_followed_files(&mut self) -> bool {
        let tree = self.directory_tree.poll();
        let hunks = self.receive_hunks();
        self.review.diff.receive_file() || tree || hunks
    }

    pub(super) fn receive_review_base(&mut self, operation: &GitOperation, base: ReviewBase) {
        if let GitOperation::ReviewBase { path, source, .. } = operation {
            // The diff and the hunks of the tree each know what they asked.
            self.receive_hunk_base(path, source, &base);
            self.review.diff.receive_base(path, source, base);
        }
    }

    /// Opens the diff of the file selected in the changes tree, at the
    /// selected hunk if one is.
    pub(super) fn open_selected_change(&mut self) {
        let tree = &self.review.changes.tree;
        let Some(path) = tree.selected_file().map(|file| file.path.clone()) else {
            self.action_failed("select a file to open its changes");
            return;
        };
        let start = tree.selected_hunk().map(|hunk| hunk.start);
        self.open_review_diff(path, start);
    }

    /// Shows the diff of a file. `start` is a line to go to. Without one the
    /// diff opens where the reader was in the file, or at its first change.
    pub(super) fn open_review_diff(&mut self, path: PathBuf, start: Option<(Side, usize)>) {
        let Some(repository) = self.git.repository().cloned() else {
            self.action_failed("this project has no Git repository");
            return;
        };
        // One more row above than the unchanged lines before a change. In
        // the unified form that row is the hunk's own line, unless removed
        // lines come before the first added one.
        let start = start.map(|(side, line)| Place {
            side,
            line,
            column: 0,
            above: crate::review_diff::CONTEXT_LINES + 1,
        });
        if self.review.diff.open.as_ref().is_some_and(|open| {
            open.path == path && open.repository == repository && self.review_panes_intact()
        }) {
            // Asking again may help where Git was busy.
            if let Some(open) = &mut self.review.diff.open
                && matches!(open.old, Some(Err(_)))
            {
                open.ask = true;
            }
            if let Some(open) = &mut self.review.diff.open
                && start.is_some()
            {
                open.place = start;
                self.restore_review_place();
            }
            self.focus_review_diff();
            self.settle_review_diff();
            return;
        }
        // The next diff takes the panes of the one before, so they don't
        // close and open again for each file.
        let taken = self
            .review
            .diff
            .open
            .as_ref()
            .filter(|_| self.review_panes_intact())
            .map(|open| (open.shape, open.panes.clone()));
        self.end_review_diff();
        let file = self.reviewed_file(&path);
        let reading = taken.is_none();
        let (shape, panes) =
            taken.unwrap_or_else(|| (Shape::Message, vec![self.review_diff_area()]));
        let place = start.or_else(|| self.review.diff.places.get(&path).copied());
        let diff = &mut self.review.diff;
        diff.generation += 1;
        diff.watch
            .get_or_insert_with(|| ReviewFileWatch::new(self.directory_tree.wake()))
            .watch(Some(ReviewTarget {
                root: repository.workdir().to_path_buf(),
                path: path.clone(),
                limit: MAX_DIFF_BYTES,
            }));
        let mut open = OpenDiff {
            repository,
            path,
            original_path: None,
            entry: ChangedEntry::File,
            mode_changed: false,
            base: None,
            source: None,
            ask: true,
            old: None,
            new: None,
            converted: false,
            old_absent: false,
            new_absent: false,
            changed: false,
            comparing: false,
            held: false,
            ready: None,
            shown: None,
            shape,
            panes,
            place,
        };
        open.describe(&file);
        diff.open = Some(open);
        self.prepare_review_buffers();
        if reading {
            self.show_review_message("Reading…");
        }
        self.maximized = None;
        self.focus_review_diff();
        self.settle_review_diff();
    }

    /// What the change set says of a path. A file that isn't in it is the
    /// same as in the commit.
    fn reviewed_file(&self, path: &Path) -> ReviewedFile {
        let changes = self.review.changes.tree.changes();
        let base = changes.and_then(|changes| changes.base.clone());
        let listed =
            changes.and_then(|changes| changes.files.iter().find(|file| file.path == path));
        match listed {
            Some(ChangedFile {
                original_path,
                entry,
                mode_changed,
                old_object,
                ..
            }) => ReviewedFile {
                original_path: original_path.clone(),
                entry: *entry,
                mode_changed: *mode_changed,
                base,
                source: old_object.clone().map(ReviewBaseSource::Object),
            },
            None => ReviewedFile {
                original_path: None,
                entry: ChangedEntry::File,
                mode_changed: false,
                source: base.clone().map(ReviewBaseSource::Commit),
                base,
            },
        }
    }

    /// Whether a path is a file with text, and where its old text is in Git.
    pub(super) fn review_base_source(
        &self,
        path: &Path,
    ) -> (ChangedEntry, Option<ReviewBaseSource>) {
        let file = self.reviewed_file(path);
        (file.entry, file.source)
    }

    /// The old and the new text that the open diff shows, if it is the diff
    /// of this file.
    pub(super) fn review_diff_texts(&self, path: &Path) -> Option<(Arc<str>, Arc<str>)> {
        let open = self.review.diff.open.as_ref()?;
        let shown = open.shown.as_ref()?;
        (open.path == path && self.git.repository() == Some(&open.repository))
            .then(|| shown.texts())
    }

    /// Lists the hunks of the open file again, if the tree shows them. They
    /// follow the diff, which follows the file.
    fn list_hunks_of_open_diff(&mut self) {
        if let Some(path) = self.review.diff.open.as_ref().map(|open| open.path.clone()) {
            self.read_hunks(&path);
        }
    }

    /// Follows a new change set, such as the one after a commit.
    pub(super) fn review_changes_arrived(&mut self) {
        let Some(path) = self.review.diff.open.as_ref().map(|open| open.path.clone()) else {
            return;
        };
        let file = self.reviewed_file(&path);
        if let Some(open) = &mut self.review.diff.open {
            open.describe(&file);
        }
    }

    /// The pane for the next diff, made above everything else if the person
    /// has closed the one before.
    fn review_diff_area(&mut self) -> usize {
        let arranged = self.arranged_pane_ids();
        let terminal = self.review.terminal_pane;
        let placeholder = GeneratedViewIdentity::AgentReview;
        let area = self
            .review
            .diff
            .area
            .filter(|pane| arranged.contains(pane) && self.terminal_of_pane(*pane).is_none())
            .or_else(|| {
                arranged.iter().copied().find(|pane| {
                    Some(*pane) != terminal
                        && self.terminal_of_pane(*pane).is_none()
                        && self.buffers[self.panes[pane].buffer].generated_view_identity()
                            == Some(&placeholder)
                })
            });
        let area = area.unwrap_or_else(|| self.new_review_diff_area());
        self.review.diff.area = Some(area);
        area
    }

    fn ask_for_review_base(&mut self) {
        let Some(open) = &mut self.review.diff.open else {
            return;
        };
        if !std::mem::take(&mut open.ask) {
            return;
        }
        let Some(source) = open.source.clone() else {
            open.old = Some(Ok("".into()));
            open.old_absent = true;
            open.changed = true;
            return;
        };
        let operation = GitOperation::ReviewBase {
            repository: open.repository.clone(),
            path: open.path.clone(),
            source: source.clone(),
            limit: MAX_DIFF_BYTES,
        };
        let path = open.path.clone();
        let base = if self.ports.git_service.is_some() {
            match self.request_git_for_action(operation, None) {
                Some(_) => return,
                None => ReviewBase::Unreadable("Git is busy. Open the file again.".to_owned()),
            }
        } else if let Some(git) = self.ports.git.as_deref() {
            let repository = &self.review.diff.open.as_ref().expect("open").repository;
            git.review_base(repository, &path, &source, MAX_DIFF_BYTES)
                .unwrap_or_else(|error| ReviewBase::Unreadable(error.to_string()))
        } else {
            ReviewBase::Unreadable("Git is unavailable".to_owned())
        };
        self.review.diff.receive_base(&path, &source, base);
    }

    /// Shows what arrived since the last frame, and notices when the person
    /// has closed the diff or put something else in its place.
    pub(super) fn settle_review_diff(&mut self) {
        if !self.reviewing() {
            return;
        }
        let Some(open) = &self.review.diff.open else {
            return;
        };
        let moved = self.git.repository() != Some(&open.repository);
        if !self.follow_review_panes() {
            return;
        }
        if moved {
            self.close_review_diff();
            return;
        }
        self.restore_review_buffers();
        self.note_review_place();
        self.ask_for_review_base();
        let in_use = self.review_diff_is_in_use();
        let Some(open) = &mut self.review.diff.open else {
            return;
        };
        open.held = false;
        if open.changed && !open.comparing {
            open.changed = false;
            let texts = match (special(open.entry), &open.old, &open.new) {
                (Some(special), ..) => Some(Err(special.to_owned())),
                (None, Some(Err(reason)), _) | (None, _, Some(Err(reason))) => {
                    Some(Err(reason.clone()))
                }
                (None, Some(Ok(_)), Some(Ok(_))) if open.old_absent && open.new_absent => {
                    Some(Err("This file is no longer there.".to_owned()))
                }
                (None, Some(Ok(old)), Some(Ok(new))) => {
                    let new = if open.converted && new.contains("\r\n") {
                        new.replace("\r\n", "\n").into()
                    } else {
                        Arc::clone(new)
                    };
                    Some(Ok((Arc::clone(old), new)))
                }
                _ => None,
            };
            match texts {
                None => {}
                Some(Err(reason)) => {
                    open.ready = None;
                    if in_use {
                        open.changed = true;
                        open.held = true;
                        self.title_review_buffers();
                    } else {
                        self.show_review_message(&reason);
                    }
                    return;
                }
                Some(Ok((left, right))) => self.compare_review_texts(left, right),
            }
        }
        self.apply_ready_comparison();
        self.title_review_buffers();
    }

    fn compare_review_texts(&mut self, left: Arc<str>, right: Arc<str>) {
        let generation = self.review.diff.generation;
        let Some(open) = &mut self.review.diff.open else {
            return;
        };
        let before = open.shown.as_ref().map(|shown| shown.texts());
        if before
            .as_ref()
            .is_some_and(|before| before.0 == left && before.1 == right)
        {
            open.ready = None;
            return;
        }
        if left.len().max(right.len()) > diff_work::ASYNC_DIFF_THRESHOLD {
            open.comparing = true;
            self.diff_worker.submit(diff_work::Request::Review {
                generation,
                left,
                right,
                before,
            });
        } else {
            let comparison = ReviewComparison::new(left, right, before.as_ref());
            open.ready = Some(Box::new(comparison));
        }
    }

    /// Shows a finished comparison, unless the person is using the text.
    fn apply_ready_comparison(&mut self) {
        let in_use = self.review_diff_is_in_use();
        let Some(open) = &mut self.review.diff.open else {
            return;
        };
        // The one being computed says where the rows on screen went, so
        // nothing else may be shown before it.
        if open.comparing || in_use {
            open.held = in_use && open.ready.is_some();
            return;
        }
        let Some(comparison) = open.ready.take() else {
            return;
        };
        let message = match comparison.difference {
            _ if open.shown.is_some() => None,
            TextDifference::Lines => None,
            TextDifference::LineBreaks => Some("Only the line endings changed.".to_owned()),
            TextDifference::None if open.mode_changed => {
                Some("Only the file mode changed.".to_owned())
            }
            TextDifference::None => Some(match open.base.as_deref() {
                Some(base) => format!("This file no longer differs from {}.", short(base)),
                None => "This file has no text.".to_owned(),
            }),
        };
        match message {
            Some(message) => self.show_review_message(&message),
            None => self.show_review_comparison(comparison),
        }
    }

    /// Whether the text of the diff has to stay as it is for now. What the
    /// person selected must not change under them, and neither must the text
    /// that a search prompt or jump labels hold positions of.
    fn review_diff_is_in_use(&self) -> bool {
        self.review.diff.open.as_ref().is_some_and(|open| {
            open.shown.is_some()
                && open.panes.iter().any(|id| {
                    let aimed = *id == self.active_pane
                        && !self.directory_tree.focused
                        && (self.search_preview.is_some() || self.jump.is_some());
                    aimed
                        || self.panes.get(id).is_some_and(|pane| {
                            selection_is_deliberate(&self.buffers[pane.buffer], &pane.selection)
                        })
                })
        })
    }

    fn show_review_message(&mut self, message: &str) {
        self.save_review_place();
        let Some(open) = &mut self.review.diff.open else {
            return;
        };
        open.shown = None;
        self.shape_review_diff(Shape::Message);
        let text = format!("{message}\n");
        let buffer = self.review.diff.buffers.right.expect("prepared");
        if self.buffers[buffer].to_string() != text {
            self.buffers[buffer].replace_virtual_text(&text);
            self.reset_review_positions(buffer);
        }
        self.title_review_buffers();
    }

    fn show_review_comparison(&mut self, comparison: Box<ReviewComparison>) {
        let form = self.review_form();
        let Some(open) = &mut self.review.diff.open else {
            return;
        };
        let before = open.shown.replace(comparison);
        let paths = open.file_paths();
        match before {
            Some(before) => self.move_review_texts(&before),
            None => {
                self.write_review_texts();
                self.shape_review_diff(Shape::Diff(form));
                self.restore_review_place();
                let reading = !self.directory_tree.focused
                    && self
                        .review
                        .diff
                        .open
                        .as_ref()
                        .is_some_and(|open| open.panes.contains(&self.active_pane));
                if reading {
                    self.focus_review_diff();
                }
            }
        }
        // The file may be another one by now, under the same name.
        for buffer in self.review_buffers() {
            self.follow_file_privacy(buffer, &paths);
        }
        self.link_review_sides();
        self.list_hunks_of_open_diff();
    }

    /// Puts the texts into the buffers without regard for positions.
    fn write_review_texts(&mut self) {
        let Some(shown) = self
            .review
            .diff
            .open
            .as_ref()
            .and_then(|open| open.shown.as_ref())
        else {
            return;
        };
        let buffers = self.review.diff.buffers;
        for (buffer, text) in [
            (buffers.left, &*shown.left),
            (buffers.right, &*shown.right),
            (buffers.unified, unified_text(shown)),
        ] {
            self.buffers[buffer.expect("prepared")].replace_virtual_text(text);
        }
    }

    /// Replaces the texts and keeps every caret, view and remembered position
    /// at the text it was at.
    fn move_review_texts(&mut self, before: &ReviewComparison) {
        let buffers = self.review.diff.buffers;
        let slots = [
            (buffers.left.expect("prepared"), Some(Side::Left)),
            (buffers.right.expect("prepared"), Some(Side::Right)),
            (buffers.unified.expect("prepared"), None),
        ];
        let coordinates = |buffer: &Buffer, range: &Range| {
            [range.anchor, range.head].map(|offset| {
                let offset = offset.min(buffer.len_chars());
                let row = buffer.offset_to_row(offset);
                (row, offset - buffer.line_to_offset(row))
            })
        };
        let mut views = Vec::new();
        let mut jumps = Vec::new();
        for (slot, _) in &slots {
            let buffer = &self.buffers[*slot];
            for (id, pane) in &mut self.panes {
                if pane.buffer == *slot {
                    let ranges = pane.selection.ranges().iter();
                    let ranges = ranges.map(|range| coordinates(buffer, range));
                    views.push((
                        *slot,
                        *id,
                        ranges.collect::<Vec<_>>(),
                        ViewPosition::capture(pane),
                    ));
                }
                pane.jumps.map_selections(*slot, |selection| {
                    let ranges = selection.ranges().iter();
                    jumps.push(ranges.map(|range| coordinates(buffer, range)).collect());
                    selection.clone()
                });
            }
        }
        self.write_review_texts();
        let Some(now) = self
            .review
            .diff
            .open
            .as_ref()
            .and_then(|open| open.shown.as_ref())
        else {
            return;
        };
        let follow = |side: Option<Side>, row: usize| match side {
            Some(side) => now.follow_side(side, row),
            None => now.follow_unified(&before.unified, row),
        };
        let side_of = |slot: usize| {
            let found = slots.iter().find(|(buffer, _)| *buffer == slot);
            found.and_then(|(_, side)| *side)
        };
        let buffers = &self.buffers;
        let resolve = |slot: usize, ranges: Vec<[(usize, usize); 2]>, primary: usize| {
            let buffer = &buffers[slot];
            let side = side_of(slot);
            let ranges = ranges.into_iter().map(|ends| {
                let [anchor, head] = ends.map(|(row, column)| {
                    let row = follow(side, row).min(buffer.last_row());
                    buffer.line_to_offset(row) + column.min(buffer.line_len(row))
                });
                Range::new(anchor, head)
            });
            Selection::new(ranges.collect(), primary)
        };
        for (slot, id, ranges, view) in views {
            let pane = self.panes.get_mut(&id).expect("pane exists");
            // The caret keeps its height in the view, which keeps what is
            // being read in place also where the first row has gone.
            let old_caret = ranges[view.selection.primary_index()][1].0;
            let selection = resolve(slot, ranges, view.selection.primary_index());
            let caret = buffers[slot].offset_to_row(selection.primary().head);
            let scroll_row = if (view.scroll_row..=view.scroll_row + VIEW_ROWS).contains(&old_caret)
            {
                caret.saturating_sub(old_caret - view.scroll_row)
            } else {
                follow(side_of(slot), view.scroll_row)
            };
            ViewPosition {
                selection,
                scroll_row: scroll_row.min(buffers[slot].last_row()),
                scroll_wrap: 0,
                scroll_col: view.scroll_col,
            }
            .restore(pane);
        }
        let mut jumps = jumps.into_iter();
        for (slot, _) in &slots {
            for pane in self.panes.values_mut() {
                pane.jumps.map_selections(*slot, |selection| {
                    let ranges = jumps.next().expect("one for each jump");
                    resolve(*slot, ranges, selection.primary_index())
                });
            }
        }
    }

    /// Gives the diff area the panes that `shape` needs, each with its buffer.
    fn shape_review_diff(&mut self, shape: Shape) {
        let Some(open) = &self.review.diff.open else {
            return;
        };
        let mut panes = open.panes.clone();
        let wanted = shape == Shape::Diff(DiffForm::SideBySide);
        if wanted && panes.len() == 1 && !self.is_floating(panes[0]) {
            let right = self.duplicate_pane(panes[0]);
            self.layout.split(panes[0], right, Axis::Horizontal);
            panes.push(right);
        } else if !wanted && panes.len() == 2 {
            let kept = if self.active_pane == panes[0] { 0 } else { 1 };
            let removed = panes[1 - kept];
            panes = vec![panes[kept]];
            self.remove_pane(removed);
        }
        let shape = match shape {
            Shape::Diff(_) if panes.len() == 1 => Shape::Diff(DiffForm::Unified),
            shape => shape,
        };
        self.review.diff.area = Some(panes[0]);
        if let Some(open) = &mut self.review.diff.open {
            open.panes.clone_from(&panes);
            open.shape = shape;
        }
        for (pane, buffer) in panes.into_iter().zip(self.shape_buffers(shape)) {
            let pane = self.panes.get_mut(&pane).expect("pane exists");
            if pane.buffer != buffer || pane.terminal.is_some() {
                pane.retarget(buffer);
                pane.replace_selection(Selection::point(0));
                pane.scroll_row = 0;
                pane.scroll_wrap = 0;
                pane.scroll_col = 0;
                pane.preserve_scroll = false;
            }
        }
        self.place_panes(self.floating.editor);
    }

    fn shape_buffers(&self, shape: Shape) -> Vec<usize> {
        let buffers = self.review.diff.buffers;
        match shape {
            Shape::Message => vec![buffers.right],
            Shape::Diff(DiffForm::Unified) => vec![buffers.unified],
            Shape::Diff(DiffForm::SideBySide) => vec![buffers.left, buffers.right],
        }
        .into_iter()
        .flatten()
        .collect()
    }

    /// The form the person chose, or the one that fits.
    fn review_form(&self) -> DiffForm {
        let width = self.review.diff.open.as_ref().map_or(0, |open| {
            let areas = open.panes.iter().filter_map(|pane| self.areas.get(pane));
            areas.map(|area| area.width).sum::<u16>()
        });
        self.review
            .diff
            .form
            .unwrap_or(if width >= SIDE_BY_SIDE_WIDTH {
                DiffForm::SideBySide
            } else {
                DiffForm::Unified
            })
    }

    /// Scrolls the two sides together.
    fn link_review_sides(&mut self) {
        let buffers = self.review.diff.buffers;
        let (Some(left), Some(right)) = (buffers.left, buffers.right) else {
            return;
        };
        self.diffs
            .retain(|session| !session.has_buffer(left) && !session.has_buffer(right));
        let Some(open) = &self.review.diff.open else {
            return;
        };
        let ([left_pane, right_pane], Some(shown)) = (&open.panes[..], &open.shown) else {
            return;
        };
        self.diffs.push(DiffSession::aligned(
            DiffSide {
                pane: *left_pane,
                buffer: left,
            },
            DiffSide {
                pane: *right_pane,
                buffer: right,
            },
            shown.alignment.clone(),
            (
                self.buffers[left].revision(),
                self.buffers[right].revision(),
            ),
        ));
    }

    fn review_buffers(&self) -> Vec<usize> {
        let buffers = self.review.diff.buffers;
        [buffers.left, buffers.right, buffers.unified]
            .into_iter()
            .flatten()
            .collect()
    }

    /// Makes the three buffers be about the open file, and forgets every
    /// position in the file they were about.
    fn prepare_review_buffers(&mut self) {
        let Some(open) = &self.review.diff.open else {
            return;
        };
        let path = open.repository.workdir().join(&open.path);
        let paths = open.file_paths();
        let buffers = self.review.diff.buffers;
        let slots = [
            (buffers.left, Some(Side::Left)),
            (buffers.right, Some(Side::Right)),
            (buffers.unified, None),
        ];
        let [left, right, unified] = slots.map(|(slot, side)| {
            let identity = GeneratedViewIdentity::AgentReviewFile {
                path: path.clone(),
                side,
            };
            let buffer = match slot.filter(|slot| !self.closed_buffers.contains(slot)) {
                Some(buffer) => buffer,
                None => {
                    self.buffers.push(match side {
                        Some(_) => Buffer::virtual_text_identified(identity.clone(), "", ""),
                        None => Buffer::virtual_diff_identified(identity.clone(), "", ""),
                    });
                    self.syntax.push(None);
                    self.buffers.len() - 1
                }
            };
            if self.buffers[buffer].generated_view_identity() != Some(&identity) {
                self.buffers[buffer].retarget_virtual(identity);
                self.buffers[buffer].replace_virtual_text("");
                self.forget_buffer_positions(buffer);
            }
            self.follow_file_privacy(buffer, &paths);
            Some(buffer)
        });
        self.review.diff.buffers = DiffBuffers {
            left,
            right,
            unified,
        };
    }

    /// Whether a buffer holds a side or the unified text of the open diff.
    /// One that isn't on screen is needed again as soon as the form changes.
    pub(super) fn is_open_review_buffer(&self, buffer: usize) -> bool {
        let diff = &self.review.diff;
        let buffers = diff.buffers;
        diff.open.is_some()
            && [buffers.left, buffers.right, buffers.unified].contains(&Some(buffer))
    }

    /// Makes a hidden buffer of the open diff again that the person closed,
    /// as from the buffer list.
    fn restore_review_buffers(&mut self) {
        let closed = self.review_buffers();
        if !closed.iter().any(|slot| self.closed_buffers.contains(slot)) {
            return;
        }
        self.prepare_review_buffers();
        let Some(shown) = self
            .review
            .diff
            .open
            .as_ref()
            .and_then(|open| open.shown.as_ref())
        else {
            return;
        };
        let buffers = self.review.diff.buffers;
        for (buffer, text) in [
            (buffers.left, &*shown.left),
            (buffers.right, &*shown.right),
            (buffers.unified, unified_text(shown)),
        ] {
            // The ones that stayed keep their text and every position in it.
            if let Some(buffer) = buffer.filter(|buffer| !closed.contains(buffer)) {
                self.buffers[buffer].replace_virtual_text(text);
            }
        }
        self.title_review_buffers();
    }

    /// Drops what panes remember of a buffer that is about something else now.
    fn forget_buffer_positions(&mut self, buffer: usize) {
        for pane in self.panes.values_mut() {
            pane.jumps.forget(buffer);
            pane.saved_view_positions.remove(&buffer);
            pane.selection_history.remove(&buffer);
            pane.buffer_history.retain(|previous| *previous != buffer);
            pane.destination_history
                .retain(|other| *other != super::OpenDestination::Buffer(buffer));
            if pane.buffer == buffer {
                pane.syntax_history.clear();
                pane.folds.clear();
            }
        }
        self.reset_review_positions(buffer);
    }

    fn reset_review_positions(&mut self, buffer: usize) {
        for pane in self.panes.values_mut().filter(|pane| pane.buffer == buffer) {
            pane.replace_selection(Selection::point(0));
            pane.scroll_row = 0;
            pane.scroll_wrap = 0;
            pane.scroll_col = 0;
        }
    }

    fn title_review_buffers(&mut self) {
        let Some(open) = &self.review.diff.open else {
            return;
        };
        let path = crate::git::display_path(&open.path);
        let old_path = open.original_path.as_deref().unwrap_or(&open.path);
        let old_path = crate::git::display_path(old_path);
        let base = open.base.as_deref().map_or("no commit", short);
        let note = match &open.shown {
            _ if open.held => " [changed]",
            Some(shown) => match shown.difference {
                TextDifference::Lines => "",
                TextDifference::LineBreaks => " [line endings only]",
                TextDifference::None => " [no changes]",
            },
            None => "",
        };
        let left = if open.old_absent {
            format!("[not in {base}]")
        } else {
            format!("[{base} {old_path}]")
        };
        let right = match open.shape {
            Shape::Message => format!("[{path}]"),
            Shape::Diff(_) if open.new_absent => format!("[deleted {path}]{note}"),
            Shape::Diff(_) => format!("[on disk {path}]{note}"),
        };
        let unified = format!("[{base} → on disk {path}]{note}");
        let buffers = self.review.diff.buffers;
        for (buffer, name) in [
            (buffers.left, left),
            (buffers.right, right),
            (buffers.unified, unified),
        ] {
            let Some(buffer) = buffer else { continue };
            if self.buffers[buffer].display_name() != name {
                self.buffers[buffer].rename_virtual(name);
            }
        }
    }

    /// Where the reader is, taken from the pane of the diff they used last.
    fn review_place(&self) -> Option<Place> {
        let open = self.review.diff.open.as_ref()?;
        let shown = open.shown.as_ref()?;
        let pane = open
            .panes
            .iter()
            .copied()
            .max_by_key(|pane| self.pane_focus_rank(*pane))?;
        self.place_in_pane(shown, self.panes.get(&pane)?)
    }

    fn place_in_pane(&self, shown: &ReviewComparison, pane: &Pane) -> Option<Place> {
        let buffer = &self.buffers[pane.buffer];
        let caret = pane.selection.primary().head.min(buffer.len_chars());
        let row = buffer.offset_to_row(caret);
        let column = caret - buffer.line_to_offset(row);
        let above = row.saturating_sub(pane.scroll_row);
        let buffers = self.review.diff.buffers;
        let (side, line, column) = if Some(pane.buffer) == buffers.unified {
            let (side, line) = shown.unified_line(row)?;
            // The first column says what the row is.
            (side, line, column.saturating_sub(1))
        } else if Some(pane.buffer) == buffers.left {
            (Side::Left, row, column)
        } else if Some(pane.buffer) == buffers.right {
            (Side::Right, row, column)
        } else {
            return None;
        };
        Some(Place {
            side,
            line,
            column,
            above,
        })
    }

    fn note_review_place(&mut self) {
        let place = self.review_place();
        if let Some(open) = &mut self.review.diff.open
            && place.is_some()
        {
            open.place = place;
        }
    }

    fn save_review_place(&mut self) {
        self.note_review_place();
        let diff = &mut self.review.diff;
        if let Some(open) = &diff.open
            && let Some(place) = open.place
        {
            diff.places.insert(open.path.clone(), place);
        }
    }

    /// Goes to where the reader was in this file, or to its first change.
    fn restore_review_place(&mut self) {
        let Some(open) = &self.review.diff.open else {
            return;
        };
        let Some(shown) = &open.shown else {
            return;
        };
        let place = open.place;
        let start = place.unwrap_or(Place {
            side: Side::Right,
            line: shown.first_change(),
            column: 0,
            above: crate::review_diff::CONTEXT_LINES,
        });
        let targets = match open.panes[..] {
            [unified] => {
                // Without a place the header of the first change is the start.
                let row = if place.is_some() {
                    shown.unified_row(start.side, start.line)
                } else {
                    0
                };
                vec![(unified, row, start.column + 1)]
            }
            [left, right] => {
                let facing = shown.facing_line(start.side, start.line);
                match start.side {
                    Side::Left => vec![(left, start.line, start.column), (right, facing, 0)],
                    Side::Right => vec![(left, facing, 0), (right, start.line, start.column)],
                }
            }
            _ => return,
        };
        for (pane, row, column) in targets {
            let Some(pane) = self.panes.get_mut(&pane) else {
                continue;
            };
            let buffer = &self.buffers[pane.buffer];
            let row = row.min(buffer.last_row());
            let column = column.min(buffer.line_len(row).saturating_sub(1));
            ViewPosition {
                selection: Selection::point(buffer.line_to_offset(row) + column),
                scroll_row: row.saturating_sub(start.above),
                scroll_wrap: 0,
                scroll_col: 0,
            }
            .restore(pane);
        }
    }

    fn focus_review_diff(&mut self) {
        let Some(open) = &self.review.diff.open else {
            return;
        };
        let pane = match (&open.panes[..], open.place) {
            ([left, _], Some(place)) if place.side == Side::Left => *left,
            (panes, _) => *panes.last().expect("a diff has a pane"),
        };
        self.activate_pane(pane);
    }

    fn review_panes_intact(&self) -> bool {
        self.review.diff.open.as_ref().is_some_and(|open| {
            let arranged = self.arranged_pane_ids();
            open.panes
                .iter()
                .zip(self.shape_buffers(open.shape))
                .all(|(pane, buffer)| arranged.contains(pane) && self.shows(*pane, buffer))
        })
    }

    fn shows(&self, pane: usize, buffer: usize) -> bool {
        self.panes
            .get(&pane)
            .is_some_and(|pane| pane.buffer == buffer && pane.terminal.is_none())
    }

    /// Whether the diff is still on screen. It ends when the person puts
    /// something else in one of its panes.
    fn follow_review_panes(&mut self) -> bool {
        let Some(open) = &self.review.diff.open else {
            return false;
        };
        let shape = open.shape;
        let compared = open.shown.is_some();
        let arranged = self.arranged_pane_ids();
        let mut found = Vec::new();
        for (pane, buffer) in open.panes.iter().zip(self.shape_buffers(shape)) {
            // Exchanging two panes moves what they show to the other one.
            let shown = std::iter::once(pane)
                .chain(arranged.iter().filter(|id| !open.panes.contains(id)))
                .chain(&open.panes)
                .copied()
                .find(|id| arranged.contains(id) && self.shows(*id, buffer));
            found.push(shown);
        }
        if found.iter().all(Option::is_some) {
            let panes = found.into_iter().flatten().collect::<Vec<_>>();
            if let Some(open) = &mut self.review.diff.open {
                open.panes = panes;
            }
            // `:diff-off` ended the comparison of the two sides.
            let ended = shape == Shape::Diff(DiffForm::SideBySide)
                && compared
                && !self
                    .review
                    .diff
                    .buffers
                    .right
                    .is_some_and(|right| self.diffs.iter().any(|diff| diff.has_buffer(right)));
            if ended {
                self.close_review_diff();
            }
            return !ended;
        }
        let replaced = open
            .panes
            .iter()
            .copied()
            .find(|pane| arranged.contains(pane) && !found.contains(&Some(*pane)));
        let survivor = found.iter().flatten().next().copied();
        match (replaced, survivor) {
            // Something else was opened in one pane, which is the area now.
            (Some(replaced), survivor) => {
                self.end_review_diff();
                self.review.diff.area = Some(replaced);
                if let Some(survivor) = survivor {
                    self.remove_pane(survivor);
                }
                false
            }
            // One of the two panes was closed, as by "only this pane".
            (None, Some(survivor)) => {
                self.review.diff.form = Some(DiffForm::Unified);
                if let Some(open) = &mut self.review.diff.open {
                    open.panes = vec![survivor];
                }
                self.show_review_in_form(DiffForm::Unified);
                true
            }
            (None, None) => {
                self.end_review_diff();
                false
            }
        }
    }

    fn show_review_in_form(&mut self, form: DiffForm) {
        self.restore_review_buffers();
        self.shape_review_diff(Shape::Diff(form));
        self.restore_review_place();
        self.link_review_sides();
        self.title_review_buffers();
    }

    /// Stops following the file. The panes stay as they are.
    fn end_review_diff(&mut self) {
        self.save_review_place();
        let diff = &mut self.review.diff;
        let Some(open) = diff.open.take() else {
            return;
        };
        diff.area = open.panes.first().copied();
        if let Some(watch) = &mut diff.watch {
            watch.watch(None);
        }
        let buffers = self.review_buffers();
        self.diffs
            .retain(|session| !buffers.iter().any(|buffer| session.has_buffer(*buffer)));
    }

    /// Closes the diff and shows the page that says to choose a change.
    pub(super) fn close_review_diff(&mut self) {
        if self.review.diff.open.is_none() {
            return;
        }
        self.shape_review_diff(Shape::Message);
        self.end_review_diff();
        let page = self.review_page();
        let own = self.review_buffers();
        if let Some(pane) = self
            .review
            .diff
            .area
            .and_then(|pane| self.panes.get_mut(&pane))
        {
            pane.retarget(page);
            pane.buffer_history.retain(|buffer| !own.contains(buffer));
            pane.replace_selection(Selection::point(0));
            pane.scroll_row = 0;
            pane.preserve_scroll = false;
        }
        self.status("closed the diff");
    }

    /// Closes the diff if `pane` is one of its panes.
    pub(super) fn close_review_diff_in(&mut self, pane: usize) -> bool {
        let owned = self.reviewing()
            && self
                .review
                .diff
                .open
                .as_ref()
                .is_some_and(|open| open.panes.contains(&pane))
            && self.review_panes_intact();
        if owned {
            if self.maximized.is_some_and(|shown| shown.pane == pane) {
                self.maximized = None;
            }
            self.close_review_diff();
        }
        owned
    }

    /// Switches between side by side and unified.
    pub(super) fn toggle_review_form(&mut self) {
        // The person may have closed its panes since the last frame.
        self.settle_review_diff();
        let Some(open) = self.review.diff.open.as_ref().filter(|_| self.reviewing()) else {
            self.action_failed("open a change in the agent review first");
            return;
        };
        let Shape::Diff(form) = open.shape else {
            self.action_failed("this change has no text to compare");
            return;
        };
        let form = match form {
            DiffForm::SideBySide => DiffForm::Unified,
            DiffForm::Unified => DiffForm::SideBySide,
        };
        if form == DiffForm::SideBySide && open.panes.iter().any(|pane| self.is_floating(*pane)) {
            self.action_failed("a floating pane has no room beside it; the diff stays unified");
            return;
        }
        self.maximized = None;
        self.review.diff.form = Some(form);
        self.note_review_place();
        self.show_review_in_form(form);
        self.status(match form {
            DiffForm::SideBySide => "diff side by side",
            DiffForm::Unified => "unified diff",
        });
    }

    /// Opens the real file at the line under the caret, in place of the diff.
    /// Jumping back opens the diff again.
    pub(super) fn open_reviewed_file(&mut self) {
        let active = self.active_pane;
        let Some(open) = self
            .review
            .diff
            .open
            .as_ref()
            .filter(|_| self.reviewing() && self.review_panes_intact())
        else {
            self.action_failed("open a change in the agent review first");
            return;
        };
        if special(open.entry).is_some() || open.new_absent {
            self.action_failed("this change has no file to open");
            return;
        }
        let path = open.repository.workdir().join(&open.path);
        let place = open.shown.as_ref().and_then(|shown| {
            let place = self
                .panes
                .get(&active)
                .and_then(|pane| self.place_in_pane(shown, pane))
                .or(open.place)?;
            Some(match place.side {
                Side::Right => (place.line, place.column),
                Side::Left => (shown.facing_line(Side::Left, place.line), 0),
            })
        });
        let pane = if open.panes.contains(&active) {
            active
        } else {
            *open.panes.last().expect("a diff has a pane")
        };
        self.activate_pane(pane);
        if let Err(error) = self.open_document(path) {
            self.action_failed(error.to_string());
            return;
        }
        if self.review_panes_intact() {
            // It isn't a text file, and was refused or opened elsewhere.
            return;
        }
        if let Some((line, column)) = place {
            let buffer = self.active_buffer();
            let row = line.min(buffer.last_row());
            let offset = buffer.line_to_offset(row) + column.min(buffer.line_len(row));
            let offset = buffer.clamp_offset(offset, false);
            let pane = self.active_mut();
            pane.replace_selection(Selection::point(offset));
            pane.preserve_scroll = false;
        }
        self.settle_review_diff();
    }

    /// What rows of one of the diff's buffers show of the reviewed file.
    /// `None` when they show no line of it: a hunk header alone, a short
    /// text in place of a diff, or a buffer the diff doesn't own.
    pub(super) fn reviewed_lines(
        &self,
        buffer: usize,
        rows: RangeInclusive<usize>,
    ) -> Option<ReviewedLines> {
        let open = self.review.diff.open.as_ref()?;
        let shown = open
            .shown
            .as_ref()
            .filter(|_| open.shape != Shape::Message)?;
        let buffers = self.review.diff.buffers;
        let (side, first, last, unified_rows) = if Some(buffer) == buffers.unified {
            // Without a changed line the buffer holds a sentence, not rows.
            if shown.difference != TextDifference::Lines {
                return None;
            }
            match unified_selection(&shown.unified, rows)? {
                UnifiedSelection::Side { side, first, last } => (side, first, last, None),
                UnifiedSelection::Diff {
                    first_row,
                    last_row,
                    side,
                    first,
                    last,
                } => (side, first, last, Some(first_row..=last_row)),
            }
        } else if Some(buffer) == buffers.left {
            (Side::Left, *rows.start(), *rows.end(), None)
        } else if Some(buffer) == buffers.right {
            (Side::Right, *rows.start(), *rows.end(), None)
        } else {
            return None;
        };
        let commit = open.base.as_deref().map_or_else(
            || "no commit".to_owned(),
            |base| format!("commit {}", short(base)),
        );
        let diff = unified_rows.is_some();
        let (text, last, source) = match unified_rows {
            Some(rows) => {
                let text = lines(&shown.unified.text, rows);
                (text, last, format!("{commit} → working tree"))
            }
            None => {
                let file = match side {
                    Side::Left => &shown.left,
                    Side::Right => &shown.right,
                };
                // The row after the last line break is no line of the file.
                let last = last.min(file.lines().count().checked_sub(1)?);
                let source = match side {
                    Side::Left => commit,
                    Side::Right => "working tree".to_owned(),
                };
                (lines(file, first..=last), last, source)
            }
        };
        if text.is_empty() {
            return None;
        }
        let path = match side {
            Side::Left => open.original_path.as_ref().unwrap_or(&open.path),
            Side::Right => &open.path,
        };
        Some(ReviewedLines {
            path: open.repository.workdir().join(path),
            first,
            last,
            source,
            diff,
            text,
        })
    }

    /// Follows the file again when a jump or the buffer list leads back to a
    /// diff that has ended.
    pub(super) fn resume_review_diff(&mut self) {
        if !self.reviewing() || self.active_terminal().is_some() {
            return;
        }
        let Some(GeneratedViewIdentity::AgentReviewFile { path, side }) =
            self.active_buffer().generated_view_identity()
        else {
            return;
        };
        // While a diff is open this is one more view of its text.
        if self.review.diff.open.is_some() {
            return;
        }
        let relative = self
            .git
            .repository()
            .and_then(|repository| path.strip_prefix(repository.workdir()).ok())
            .map(git_spelling);
        let caret = self.cursor_position();
        let place = side.map(|side| Place {
            side,
            line: caret.row,
            column: caret.col,
            above: crate::review_diff::CONTEXT_LINES,
        });
        if let Some(relative) = relative {
            if let Some(place) = place {
                self.review.diff.places.insert(relative.clone(), place);
            }
            self.review.diff.area = Some(self.active_pane);
            self.open_review_diff(relative, None);
        }
    }
}

/// More rows than a view has. A caret further from the first row is outside.
const VIEW_ROWS: usize = 500;

/// A path inside the repository as Git writes it. Windows separates the same
/// path differently once it has been joined with a directory.
pub(super) fn git_spelling(relative: &Path) -> PathBuf {
    let mut path = OsString::new();
    for component in relative.components() {
        if !path.is_empty() {
            path.push("/");
        }
        path.push(component);
    }
    path.into()
}

fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// The given lines of a text, each ending in a line feed.
fn lines(text: &str, rows: RangeInclusive<usize>) -> String {
    text.lines()
        .skip(*rows.start())
        .take(rows.end().saturating_sub(*rows.start()) + 1)
        .flat_map(|line| [line, "\n"])
        .collect()
}

/// A comparison without a changed line has no rows, and an empty page would
/// look like a mistake.
fn unified_text(shown: &ReviewComparison) -> &str {
    match shown.difference {
        TextDifference::Lines => &shown.unified.text,
        TextDifference::LineBreaks => "Only the line endings differ.\n",
        TextDifference::None => "Nothing differs.\n",
    }
}
