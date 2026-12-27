// SPDX-License-Identifier: MPL-2.0

//! The changes tree as the sidebar of the agent review.
//!
//! The sidebar shows one tree. In the review it is this one, and the commands,
//! the pointer and the labels that act on "the sidebar" come here. Whether the
//! sidebar is shown and focused is state of the arrangement, so both trees use
//! the same two fields in [`DirectoryTree`](crate::directory_tree::DirectoryTree).
//!
//! The hunks of an expanded file are listed by a worker thread. A frame only
//! shows what has arrived, and a row says that the hunks are being read until
//! then.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Result;

use super::{
    App, BufferKind, EditorCommand, Mode, PromptKind, Rect, directory_tree::wrap_words,
    review_comparison::ChosenComparison, review_snapshots::ReviewSnapshots,
};
use crate::{
    changes_tree::{ChangesRow, ChangesRowKind, ChangesTree, FileHunks},
    diff_view::MAX_DIFF_BYTES,
    fs_plan::EntryKind,
    git::{
        ChangeSet, ChangeSize, ChangedEntry, ChangedFile, ChangesComparison, GitError,
        GitOperation, GitRequestId, NewSide, Repository, ReviewBase, ReviewBaseSource,
        short_branch, short_commit,
    },
    review_hunks::{HunkReader, HunkRequest, NewText},
    snapshot::{DirectoryTreeRowSnapshot, DirectoryTreeSnapshot, RowSize, escape_tree_controls},
};

/// The most characters of a reason that a row shows.
const NOTE_CHARACTERS: usize = 200;

/// One of the two texts of a file whose hunks are being listed.
enum HunkText {
    /// Git was asked for it.
    Asked(ReviewBaseSource),
    /// The text, and whether Git takes a CRLF in the file on disk as the LF
    /// that this text has.
    Known(Arc<str>, bool),
}

/// The newest read of a file's hunks that has no answer yet.
struct HunkRead {
    generation: u64,
    old: HunkText,
    /// `None` for the file on disk, which the worker reads.
    new: Option<HunkText>,
    /// Whether Git was asked how the old text compares with a file.
    against_file: bool,
    /// Whether the worker has the texts, and nothing is awaited from Git.
    submitted: bool,
}

/// The changed files of a review, for the worktree they were read from.
#[derive(Default)]
pub(super) struct ReviewChanges {
    pub(super) tree: ChangesTree,
    /// What the tree compares, and the choice of something else.
    pub(super) compared: ChosenComparison,
    /// The snapshots of the working trees that the person took.
    pub(super) snapshots: ReviewSnapshots,
    /// The repository of the project that all of this belongs to.
    repository: Option<Repository>,
    /// Another worktree of that repository, which the review reads in place
    /// of the one that the project is in. `None` reads the project's own.
    worktree: Option<Repository>,
    /// The request for the worktrees to choose one from.
    pub(super) worktrees: Option<GitRequestId>,
    /// A file to select when the changes have been read.
    select: Option<PathBuf>,
    /// Lists the hunks of expanded files. It starts with the first of them.
    reader: Option<HunkReader>,
    /// The reads of hunks that have no answer yet, and the texts that they
    /// still wait for from Git.
    reading: HashMap<PathBuf, HunkRead>,
    /// Counts the reads, so the answer to an earlier one is dropped.
    generation: u64,
}

#[cfg(test)]
impl ReviewChanges {
    /// Whether the worker that lists hunks has started.
    pub(super) fn lists_hunks(&self) -> bool {
        self.reader.is_some()
    }

    /// How many files wait for their hunks.
    pub(super) fn awaited_hunks(&self) -> usize {
        self.reading.len()
    }
}

impl App {
    pub(super) fn apply_change_set(&mut self, changes: Result<ChangeSet, GitError>) {
        self.forget_changes_of_another_repository();
        match changes {
            Ok(changes) => {
                let tree = &mut self.review.changes.tree;
                let listed = tree
                    .expanded_files()
                    .filter_map(|path| tree.changes()?.get(path).cloned())
                    .collect::<Vec<_>>();
                tree.replace(changes);
                if let Some(path) = self.review.changes.select.take() {
                    self.review.changes.tree.reveal(&path);
                }
                self.review_changes_arrived();
                // The hunks of an expanded file are as old as its entry. The
                // file in the open diff has them from the diff.
                for before in listed {
                    let changes = self.review.changes.tree.changes();
                    let now = changes.and_then(|changes| changes.get(&before.path));
                    if now.is_some_and(|now| *now != before)
                        && self.review_diff_texts(&before.path).is_none()
                    {
                        self.read_hunks(&before.path);
                    }
                }
            }
            Err(error) => self.review.changes.tree.fail(error.to_string()),
        }
    }

    /// The repository that the review reads: the worktree that the person
    /// chose, and the one that the project is in until they choose another.
    ///
    /// Everything that the review reads or names goes through here: the
    /// changes, the hunks, the texts of a diff, the file that a diff follows
    /// and the snapshots. A worktree that was chosen for a repository that
    /// the project has left is not read.
    pub(super) fn reviewed_repository(&self) -> Option<&Repository> {
        let project = self.git.repository()?;
        Some(self.reviewed_worktree().unwrap_or(project))
    }

    /// The worktree that the review reads, if it is another one than the
    /// project's own.
    pub(super) fn reviewed_worktree(&self) -> Option<&Repository> {
        let changes = &self.review.changes;
        let current = changes.repository.as_ref() == self.git.repository();
        changes.worktree.as_ref().filter(|_| current)
    }

    /// Makes the review read another worktree, or the project's own with
    /// `None`, and says whether that is a change.
    ///
    /// What was read from the worktree before is put away: the rows of the
    /// tree, the hunks that are being listed, the comparison and the open
    /// diff. The snapshots of each worktree stay, and so does the terminal.
    pub(super) fn set_reviewed_worktree(
        &mut self,
        worktree: Option<Repository>,
        comparison: ChangesComparison,
    ) -> bool {
        self.forget_changes_of_another_repository();
        let changes = &mut self.review.changes;
        if changes.worktree == worktree {
            return false;
        }
        changes.worktree = worktree;
        changes.tree.clear();
        changes.reading.clear();
        changes.select = None;
        changes.compared = ChosenComparison::starting_with(comparison);
        // The open diff is of a file in the worktree before. The panes of a
        // review that isn't shown are put right when it is shown again,
        // which notices that the worktree is another one.
        self.settle_review_diff();
        if self.reviewing() {
            self.close_review_diff();
        }
        self.forget_review_places();
        true
    }

    pub(super) fn forget_changes_of_another_repository(&mut self) {
        let repository = self.git.repository();
        if self.review.changes.repository.as_ref() != repository {
            let repository = repository.cloned();
            self.review.changes.tree.clear();
            self.review.changes.reading.clear();
            self.review.changes.repository = repository;
            // A worktree of the repository before is none of this one.
            self.review.changes.worktree = None;
            self.review.changes.worktrees = None;
            self.forget_review_comparison();
            self.review.changes.snapshots.forget_all();
        }
    }

    /// Starts listing the hunks of an expanded file. They arrive later, from
    /// the texts of the open diff if the file is in it, and otherwise from
    /// the same two places as the texts of its diff: the old text from Git,
    /// and the new one from the file on disk, the index or a commit.
    pub(super) fn read_hunks(&mut self, path: &Path) {
        if self.review.changes.tree.hunks(path).is_none() {
            return;
        }
        if self.reviewed_repository().is_none() {
            return;
        }
        let file = self.reviewed_file(path);
        let against_file = file.new_side == NewSide::WorkingTree;
        let absent = || HunkText::Known("".into(), false);
        let changes = &mut self.review.changes;
        changes.generation += 1;
        let generation = changes.generation;
        let read = HunkRead {
            generation,
            // A file that one side doesn't have is compared with no text.
            old: file.source.clone().map_or_else(absent, HunkText::Asked),
            new: match (&file.new_side, &file.new_source) {
                (NewSide::WorkingTree, _) => None,
                (_, Some(source)) => Some(HunkText::Asked(source.clone())),
                (_, None) => Some(absent()),
            },
            against_file,
            submitted: false,
        };
        changes.reading.insert(path.to_path_buf(), read);
        if file.entry != ChangedEntry::File {
            self.note_hunks(path, generation, "not a text file");
            return;
        }
        if let Some((old, new)) = self.review_diff_texts(path) {
            if let Some(read) = self.review.changes.reading.get_mut(path) {
                read.submitted = true;
            }
            self.submit_hunks(path, generation, old, NewText::Text(new));
            return;
        }
        for source in [file.source, file.new_source].into_iter().flatten() {
            self.ask_for_hunk_text(path, source, against_file);
        }
        self.submit_known_hunk_texts(path);
    }

    /// Asks Git for one text of a file whose hunks are being listed.
    fn ask_for_hunk_text(&mut self, path: &Path, source: ReviewBaseSource, against_file: bool) {
        let Some(repository) = self.reviewed_repository().cloned() else {
            return;
        };
        let operation = GitOperation::ReviewBase {
            repository: repository.clone(),
            path: path.to_path_buf(),
            source: source.clone(),
            against_file,
            limit: MAX_DIFF_BYTES,
        };
        let base = if self.ports.git_service.is_some() {
            match self.request_git_for_action(operation, None) {
                Some(_) => return,
                None => ReviewBase::Unreadable("Git is busy".to_owned()),
            }
        } else if let Some(git) = self.ports.git.as_deref() {
            git.review_base(&repository, path, &source, against_file, MAX_DIFF_BYTES)
                .unwrap_or_else(|error| ReviewBase::Unreadable(error.to_string()))
        } else {
            ReviewBase::Unreadable("Git is unavailable".to_owned())
        };
        self.receive_hunk_base(path, &source, against_file, &base);
    }

    /// Takes a text from Git that the hunks of a file wait for. Both sides
    /// wait for the same object where a file was only renamed.
    pub(super) fn receive_hunk_base(
        &mut self,
        path: &Path,
        source: &ReviewBaseSource,
        against_file: bool,
        base: &ReviewBase,
    ) {
        let Some(read) = self.review.changes.reading.get_mut(path) else {
            return;
        };
        // An answer for another comparison is too late.
        if read.against_file != against_file || read.submitted {
            return;
        }
        let generation = read.generation;
        let text: Result<(Arc<str>, bool), String> = match base {
            ReviewBase::Text(text) => Ok((text.as_str().into(), false)),
            ReviewBase::ConvertedText(text) => Ok((text.as_str().into(), true)),
            ReviewBase::Absent => Ok(("".into(), false)),
            ReviewBase::Binary => Err("binary file".to_owned()),
            ReviewBase::TooLarge => Err("too large to compare".to_owned()),
            ReviewBase::Filtered(_) => Err("stored through a content filter".to_owned()),
            ReviewBase::Unreadable(reason) => Err(format!("can't be read: {reason}")),
        };
        let mut awaited = false;
        let mut failed = None;
        for side in [Some(&mut read.old), read.new.as_mut()]
            .into_iter()
            .flatten()
        {
            if matches!(&*side, HunkText::Asked(asked) if asked == source) {
                awaited = true;
                match &text {
                    Ok((text, converted)) => *side = HunkText::Known(Arc::clone(text), *converted),
                    Err(reason) => failed = Some(reason.clone()),
                }
            }
        }
        match failed {
            Some(reason) => self.note_hunks(path, generation, &reason),
            None if awaited => self.submit_known_hunk_texts(path),
            None => {}
        }
    }

    /// Gives the two texts of a file to the worker, once Git has answered
    /// for each that it was asked for.
    fn submit_known_hunk_texts(&mut self, path: &Path) {
        let Some(root) = self.reviewed_repository().map(Repository::workdir) else {
            return;
        };
        let root = root.to_path_buf();
        let changes = &mut self.review.changes;
        let Some(read) = changes.reading.get_mut(path) else {
            return;
        };
        if read.submitted {
            return;
        }
        let HunkText::Known(old, converted) = &read.old else {
            return;
        };
        let new = match &read.new {
            None => NewText::Disk {
                root,
                limit: MAX_DIFF_BYTES,
                converted: *converted,
            },
            Some(HunkText::Known(new, _)) => NewText::Text(Arc::clone(new)),
            Some(HunkText::Asked(_)) => return,
        };
        let (old, generation) = (Arc::clone(old), read.generation);
        read.submitted = true;
        self.submit_hunks(path, generation, old, new);
    }

    fn submit_hunks(&mut self, path: &Path, generation: u64, old: Arc<str>, new: NewText) {
        let wake = self.directory_tree.wake();
        let registry = Arc::clone(&self.registry);
        let changes = &mut self.review.changes;
        let reader = changes
            .reader
            .get_or_insert_with(|| HunkReader::new(wake, registry));
        reader.read(HunkRequest {
            path: path.to_path_buf(),
            generation,
            old,
            new,
        });
    }

    /// Says in place of hunks why a file has none.
    fn note_hunks(&mut self, path: &Path, generation: u64, reason: &str) {
        let changes = &mut self.review.changes;
        if changes.reading.get(path).map(|read| read.generation) == Some(generation) {
            changes.reading.remove(path);
            let reason = reason.chars().take(NOTE_CHARACTERS).collect();
            changes.tree.set_hunks(path, FileHunks::None(reason));
        }
    }

    /// Takes the hunks that the worker has listed, and says whether the tree
    /// changed.
    pub(super) fn receive_hunks(&mut self) -> bool {
        let answers = match &mut self.review.changes.reader {
            Some(reader) => reader.take(),
            None => return false,
        };
        let mut changed = false;
        for (path, generation, answer) in answers {
            let changes = &mut self.review.changes;
            if changes.reading.get(&path).map(|read| read.generation) != Some(generation) {
                continue;
            }
            match answer {
                Ok(hunks) => {
                    changes.reading.remove(&path);
                    changes.tree.set_hunks(&path, FileHunks::Listed(hunks));
                }
                Err(reason) => self.note_hunks(&path, generation, &reason),
            }
            changed = true;
        }
        changed
    }

    /// Makes the active file the selected one, now or once the changes have
    /// been read. A file that didn't change leaves the selection alone.
    pub(super) fn select_active_file_when_read(&mut self) {
        if self.active_terminal().is_some() {
            return;
        }
        self.review.changes.select = self
            .active_buffer()
            .path
            .as_deref()
            .and_then(|path| {
                path.strip_prefix(self.reviewed_repository()?.workdir())
                    .ok()
            })
            .map(Path::to_path_buf);
    }

    /// Commands that act on the sidebar while it shows the changes.
    pub(super) fn handle_changes_tree_command(&mut self, command: EditorCommand) -> Result<bool> {
        use EditorCommand as Command;
        let focused = self.directory_tree.focused;
        let tree = &mut self.review.changes.tree;
        let page = isize::try_from(tree.viewport_rows).unwrap_or(isize::MAX);
        match command {
            Command::ToggleDirectoryTree => {
                if self.directory_tree.visible {
                    self.hide_directory_tree();
                } else {
                    self.directory_tree.visible = true;
                }
            }
            Command::FocusDirectoryTree => {
                self.maximized = None;
                self.directory_tree.visible = true;
                self.select_active_file_when_read();
                if let Some(path) = self.review.changes.select.take() {
                    self.review.changes.tree.reveal(&path);
                }
                self.enter_directory_tree();
            }
            Command::DirectoryTreeClose => self.leave_directory_tree(),
            Command::CloseWindow if focused => self.hide_directory_tree(),
            Command::GotoWord if focused => self.label_tree_entries(),
            Command::DirectoryTreeUp => tree.select_relative(-1),
            Command::DirectoryTreeDown => tree.select_relative(1),
            Command::DirectoryTreeCollapse => tree.collapse_selected(),
            Command::DirectoryTreeSelectParent => tree.select_parent(),
            Command::DirectoryTreeExpand => {
                if let Some(path) = tree.expand_selected() {
                    self.read_hunks(&path);
                }
            }
            Command::DirectoryTreeSelectFirstChild => tree.select_first_child(),
            Command::DirectoryTreeFirst => tree.select_first(),
            Command::DirectoryTreeLast => tree.select_last(),
            Command::DirectoryTreePageUp => tree.select_relative(-page),
            Command::DirectoryTreePageDown => tree.select_relative(page),
            Command::HalfPageUp if focused => tree.select_relative(-(page / 2).max(1)),
            Command::HalfPageDown if focused => tree.select_relative((page / 2).max(1)),
            Command::GotoWindowTop if focused => tree.select_row(tree.scroll),
            Command::GotoWindowCenter if focused => {
                tree.select_row(tree.scroll + tree.viewport_rows / 2);
            }
            Command::GotoWindowBottom if focused => {
                tree.select_row(tree.scroll + tree.viewport_rows.saturating_sub(1));
            }
            Command::DirectoryTreeSearch => {
                self.open_step_prompt(command, PromptKind::DirectoryTreeSearch);
            }
            Command::DirectoryTreeSearchNext | Command::DirectoryTreeSearchPrevious => {
                let found = tree.search_next(command == Command::DirectoryTreeSearchNext);
                self.report_tree_search(found);
            }
            Command::DirectoryTreeOpen => {
                self.open_selected_change();
            }
            Command::DirectoryTreeRefresh => self.refresh_git(),
            Command::ShowHelp if focused => {
                self.open_help();
                self.leave_directory_tree();
                self.set_editing_role(Mode::Normal);
            }
            Command::ExtendByCount | Command::GotoCountedLine if focused => {}
            Command::DirectoryTreeNew
            | Command::DirectoryTreeRename
            | Command::DirectoryTreeMove
            | Command::DirectoryTreeDelete
            | Command::DirectoryTreeLegend
            | Command::DirectoryTreeVertical
            | Command::DirectoryTreeHorizontal
            | Command::DirectoryTreePane1
            | Command::DirectoryTreePane2
            | Command::DirectoryTreePane3
            | Command::DirectoryTreePane4
            | Command::DirectoryTreePane5
            | Command::DirectoryTreePane6
            | Command::DirectoryTreePane7
            | Command::DirectoryTreePane8
            | Command::DirectoryTreePane9 => self.refuse_in_changes_tree(command),
            _ if focused => {
                if crate::keymap::admission::TREE_PASSES.contains(&command) {
                    if matches!(
                        command,
                        Command::ToggleFullscreen
                            | Command::ToggleZen
                            | Command::ToggleZenLeft
                            | Command::ToggleZenRight
                    ) {
                        self.leave_directory_tree();
                    }
                    return Ok(false);
                }
                self.refuse_in_changes_tree(command);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn refuse_in_changes_tree(&mut self, command: EditorCommand) {
        self.action_failed(format!(
            "{} does not apply to the changes tree",
            command.metadata().description.to_lowercase()
        ));
    }

    /// The selected path of the tree in the sidebar, empty if there is none.
    pub(super) fn sidebar_selection(&self) -> PathBuf {
        if !self.reviewing() {
            return self.directory_tree.selected.clone();
        }
        let tree = &self.review.changes.tree;
        tree.selected()
            .and_then(|row| tree.rows()[row].token())
            .unwrap_or_default()
    }

    pub(super) fn sidebar_entry_expanded(&self) -> bool {
        if self.reviewing() {
            self.review.changes.tree.selected_expanded()
        } else {
            self.directory_tree.selected_expanded()
        }
    }

    pub(super) fn sidebar_entry_is_directory(&self) -> bool {
        if self.reviewing() {
            self.review.changes.tree.selected_is_directory()
        } else {
            self.directory_tree.kind(&self.directory_tree.selected) == Some(EntryKind::Directory)
        }
    }

    /// Selects a path that the sidebar showed, if it still has a row. In the
    /// changes tree it is the token of a row.
    pub(super) fn select_sidebar_entry(&mut self, path: &Path) {
        if self.reviewing() {
            self.review.changes.tree.select_token(path);
        } else if self
            .directory_tree
            .rows()
            .iter()
            .any(|row| row.path == path)
        {
            self.directory_tree.selected = path.to_path_buf();
        }
    }

    pub(super) fn toggle_sidebar_entry(&mut self) {
        if self.reviewing() {
            if let Some(path) = self.review.changes.tree.toggle_selected() {
                self.read_hunks(&path);
            }
        } else {
            let show_hidden = self
                .directory_tree
                .show_hidden(self.config.editor.show_hidden_files);
            self.directory_tree.toggle_selected(show_hidden);
        }
    }

    pub(super) fn move_in_sidebar(&mut self, rows: isize) {
        if self.reviewing() {
            self.review.changes.tree.select_relative(rows);
        } else {
            self.directory_tree.select_relative(rows);
        }
    }

    pub(super) fn search_sidebar(&mut self, pattern: &str) -> Result<bool> {
        if self.reviewing() {
            self.review.changes.tree.search(pattern)
        } else {
            self.directory_tree.search(pattern)
        }
    }

    /// Fits the tree into its area, and returns the tokens of the shown rows.
    /// Only the last row can be without one, so the tokens are in row order.
    pub(super) fn prepare_changes_tree(&mut self, area: Rect) -> Vec<PathBuf> {
        self.forget_changes_of_another_repository();
        let height = self.tree_body_height(area);
        let tree = &mut self.review.changes.tree;
        tree.fit(height);
        tree.rows()
            .iter()
            .skip(tree.scroll)
            .take(height)
            .filter_map(ChangesRow::token)
            .collect()
    }

    /// The rows that can have a label, the selected row and the scroll offset.
    pub(super) fn changes_tree_labels(&self) -> (Vec<(PathBuf, usize)>, usize, usize) {
        let tree = &self.review.changes.tree;
        let rows = tree
            .rows()
            .iter()
            .filter_map(|row| Some((row.token()?, row.depth)))
            .collect();
        (rows, tree.selected().unwrap_or(0), tree.scroll)
    }

    /// Why the shown changes are not the current ones.
    pub(super) fn changes_tree_footer(&self, area: Rect) -> Vec<String> {
        let tree = &self.review.changes.tree;
        let Some(error) = tree.error().filter(|_| !tree.rows().is_empty()) else {
            return Vec::new();
        };
        if area.height < 5 {
            return Vec::new();
        }
        let mut lines = wrap_words(&escape_tree_controls(error), area);
        // Half of the area at most: the rows matter more than a long reason.
        lines.truncate(usize::from(area.height / 2).saturating_sub(2).max(1));
        lines
    }

    /// What an empty tree says in place of rows.
    fn empty_changes_tree(&self) -> String {
        let tree = &self.review.changes.tree;
        if let Some(error) = tree.error() {
            return escape_tree_controls(error);
        }
        if self.git.repository().is_none() {
            return "This project has no Git repository.".to_owned();
        }
        let Some(changes) = tree.changes() else {
            return "Reading changes…".to_owned();
        };
        let base = changes.base.as_deref().map(short_commit);
        match (self.review.changes.compared.current(), base) {
            (ChangesComparison::Uncommitted, Some(base)) => {
                format!("No uncommitted changes since {base}")
            }
            (ChangesComparison::Uncommitted, None) => "No files yet".to_owned(),
            (ChangesComparison::Staged, Some(base)) => format!("No staged changes since {base}"),
            (ChangesComparison::Staged, None) => "Nothing is staged".to_owned(),
            (ChangesComparison::SinceBranch(reference), base) => {
                let branch = escape_tree_controls(short_branch(reference));
                // The commit is the one where the current branch left it.
                match base {
                    Some(base) => format!("No changes since {branch} ({base})"),
                    None => format!("No changes since {branch}"),
                }
            }
            (ChangesComparison::Commit(commit), _) => {
                format!("The commit {} changes no files", short_commit(commit))
            }
            (ChangesComparison::SinceSnapshot(snapshot), _) => {
                format!("No changes since {} ({})", snapshot.name(), snapshot.time)
            }
        }
    }

    pub(crate) fn changes_tree_snapshot(&self, area: Rect) -> DirectoryTreeSnapshot {
        let tree = &self.review.changes.tree;
        let focused = self.directory_tree.focused;
        let jumping = focused && self.jump.is_some();
        let height = self.tree_body_height(area);
        let (total_rows, rows) = if tree.rows().is_empty() {
            let mut lines = wrap_words(&self.empty_changes_tree(), area);
            lines.truncate(height);
            let rows = lines.into_iter().map(message_row).collect::<Vec<_>>();
            (rows.len(), rows)
        } else {
            let selected = tree.selected();
            let rows = tree
                .rows()
                .iter()
                .enumerate()
                .skip(tree.scroll)
                .take(height)
                .map(|(index, row)| {
                    let mut shown = self.changes_row(row);
                    shown.selected = selected == Some(index);
                    if jumping {
                        let token = row.token();
                        let offset = self
                            .directory_tree_jump_paths
                            .iter()
                            .position(|path| Some(path) == token.as_ref())
                            .map(|index| index * 2);
                        shown.jump_label = std::array::from_fn(|cell| {
                            self.jump.as_ref()?.label_at(offset? + cell)
                        });
                    }
                    shown
                })
                .collect();
            (tree.rows().len(), rows)
        };
        DirectoryTreeSnapshot {
            jump_active: jumping,
            area,
            focused,
            title: self.changes_tree_title(),
            total_rows,
            selected: tree.selected(),
            rows,
            legend: self.tree_legend(area),
        }
    }

    /// The title names the comparison, after the worktree if the review
    /// reads another one than the project's own.
    fn changes_tree_title(&self) -> String {
        let compared = escape_tree_controls(&self.review.changes.compared.label());
        match self.reviewed_worktree_name() {
            Some(worktree) => format!("[changes: {worktree} · {compared}]"),
            None => format!("[changes: {compared}]"),
        }
    }

    fn changes_row(&self, row: &ChangesRow) -> DirectoryTreeRowSnapshot {
        let mut shown = message_row(escape_tree_controls(&slashes(&row.label)));
        shown.path = row.path.clone();
        shown.depth = row.depth.min(128);
        match row.kind {
            ChangesRowKind::Directory { expanded } => {
                shown.kind = EntryKind::Directory;
                shown.expanded = expanded;
            }
            ChangesRowKind::Omitted(count) => {
                shown.label = format!("{count} more untracked files");
            }
            ChangesRowKind::Hunk { .. } => {
                if let Some(hunk) = self.review.changes.tree.hunk_of(row) {
                    shown.label = escape_tree_controls(&hunk.label());
                    shown.size = RowSize::Lines {
                        added: hunk.added,
                        removed: hunk.removed,
                    };
                }
            }
            ChangesRowKind::Note(_) => {
                let tree = &self.review.changes.tree;
                match row.path.as_deref().and_then(|path| tree.hunks(path)) {
                    Some(FileHunks::Listed(_)) => shown.label = "no changed lines".to_owned(),
                    Some(FileHunks::None(reason)) => {
                        shown.label = escape_tree_controls(reason);
                        shown.error = Some(shown.label.clone());
                    }
                    Some(FileHunks::Reading) | None => {
                        shown.label = "reading…".to_owned();
                        shown.loading = true;
                    }
                }
            }
            ChangesRowKind::File(index) => {
                let changes = self.review.changes.tree.changes();
                let Some(file) = changes.and_then(|changes| changes.files.get(index)) else {
                    return shown;
                };
                if let Some(original) = &file.original_path {
                    let original = if original.parent() == file.path.parent() {
                        original.file_name().map(Path::new).unwrap_or(original)
                    } else {
                        original
                    };
                    shown.label =
                        escape_tree_controls(&format!("{} ← {}", shown.label, slashes(original)));
                }
                shown.status = Some(file.state.marker());
                shown.size = row_size(file);
                shown.unsaved = self.has_unsaved_edits(&file.path);
            }
        }
        shown
    }

    fn has_unsaved_edits(&self, path: &Path) -> bool {
        let Some(repository) = self.reviewed_repository() else {
            return false;
        };
        let path = repository.workdir().join(path);
        self.buffers.iter().enumerate().any(|(index, buffer)| {
            buffer.dirty
                && buffer.kind == BufferKind::File
                && !self.closed_buffers.contains(&index)
                && buffer.path.as_deref() == Some(&path)
        })
    }
}

fn message_row(label: String) -> DirectoryTreeRowSnapshot {
    DirectoryTreeRowSnapshot {
        jump_label: [None; 2],
        path: None,
        label,
        status: None,
        size: RowSize::None,
        unsaved: false,
        depth: 0,
        kind: EntryKind::File,
        expanded: false,
        loading: false,
        error: None,
        selected: false,
    }
}

fn row_size(file: &ChangedFile) -> RowSize {
    let label = |text: &str| RowSize::Label(text.to_owned());
    match (file.entry, file.size) {
        (ChangedEntry::SymbolicLink, _) => label("link"),
        (ChangedEntry::Submodule, _) => label("submodule"),
        (ChangedEntry::Repository, _) => label("repository"),
        (ChangedEntry::File, ChangeSize::Binary) => label("binary"),
        (ChangedEntry::File, ChangeSize::Lines(lines))
            if file.mode_changed && lines.added == 0 && lines.removed == 0 =>
        {
            label("mode")
        }
        (ChangedEntry::File, ChangeSize::Lines(lines)) => RowSize::Lines {
            added: lines.added,
            removed: lines.removed,
        },
        (ChangedEntry::File, ChangeSize::Unknown) => RowSize::None,
    }
}

/// A repository path the way Git writes it, on every system.
fn slashes(path: &Path) -> String {
    path.iter()
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
