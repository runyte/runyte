// SPDX-License-Identifier: MPL-2.0

//! The tree of changed files in an agent review.
//!
//! It looks and moves like the [directory tree](crate::directory_tree), but
//! it is built from a [`ChangeSet`] and never reads the disk, because a
//! deleted file is not there to be read. It holds only paths that changed.
//!
//! A file can be expanded to list its hunks. The tree is given them, as it is
//! given the change set.
//!
//! Nothing here opens a file or moves the selection to a change by itself.
//! The selection moves when the person moves it, and otherwise only when the
//! row it is on has gone.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};

use crate::{
    git::{ChangeSet, ChangedFile},
    review_hunks::ListedHunk,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangesRowKind {
    Directory {
        expanded: bool,
    },
    /// The index of the file in the change set.
    File(usize),
    /// One hunk of the expanded file above it.
    Hunk {
        /// The index of the file in the change set.
        file: usize,
        /// The index of the hunk in the file's list.
        hunk: usize,
    },
    /// What an expanded file says in place of hunks: that they are being
    /// read, or why there are none. The index is the file's.
    Note(usize),
    /// How many untracked files the change set left out.
    Omitted(usize),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangesRow {
    /// Relative to the repository. A hunk and a note have the path of their
    /// file. Absent for the row that only counts.
    pub path: Option<PathBuf>,
    /// The name to show. Directories with nothing in them but one more
    /// directory share a row, so this can have several parts. Empty for a
    /// hunk and a note, whose text comes from the file's hunks.
    pub label: PathBuf,
    pub depth: usize,
    pub kind: ChangesRowKind,
}

impl ChangesRow {
    /// The row's place below its file: the index of a hunk, or the one place
    /// a note has.
    fn part(&self) -> Option<usize> {
        match self.kind {
            ChangesRowKind::Hunk { hunk, .. } => Some(hunk),
            ChangesRowKind::Note(_) => Some(usize::MAX),
            _ => None,
        }
    }

    /// A path that names this row and no other, for code that tells the rows
    /// of a sidebar apart by their paths. A hunk and a note add a part to the
    /// path of their file that starts with a NUL character, which no path in
    /// a repository can contain. It is never looked up on disk.
    pub fn token(&self) -> Option<PathBuf> {
        let path = self.path.as_ref()?;
        Some(match self.part() {
            None => path.clone(),
            Some(usize::MAX) => path.join("\0"),
            Some(hunk) => path.join(format!("\0{hunk}")),
        })
    }

    fn is(&self, other: &Self) -> bool {
        self.path == other.path && self.part() == other.part()
    }
}

/// What an expanded file lists below itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FileHunks {
    /// Nothing was read yet.
    Reading,
    Listed(Vec<ListedHunk>),
    /// Why the file has no lines to compare, in a few words.
    None(String),
}

#[derive(Default)]
struct Directory {
    directories: BTreeMap<OsString, Directory>,
    files: BTreeMap<OsString, usize>,
}

#[derive(Default)]
pub struct ChangesTree {
    changes: Option<ChangeSet>,
    /// Why the last read failed. The rows are then those of the read before.
    error: Option<String>,
    /// Directories start expanded, because everything in the tree changed.
    /// A closed one stays closed while its files come and go.
    collapsed: HashSet<PathBuf>,
    /// The expanded files and their hunks. A file stays expanded while it is
    /// in the change set.
    hunks: HashMap<PathBuf, FileHunks>,
    rows: Vec<ChangesRow>,
    selected: usize,
    pub scroll: usize,
    pub viewport_rows: usize,
    search: Option<regex::Regex>,
}

impl ChangesTree {
    /// `None` until the first read has answered.
    pub fn changes(&self) -> Option<&ChangeSet> {
        self.changes.as_ref()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn rows(&self) -> &[ChangesRow] {
        &self.rows
    }

    /// The selected row, absent only while there are no rows.
    pub fn selected(&self) -> Option<usize> {
        (!self.rows.is_empty()).then_some(self.selected)
    }

    /// The file of the selected row: the row's own, or the one that the
    /// selected hunk or note belongs to.
    pub fn selected_file(&self) -> Option<&ChangedFile> {
        match self.rows.get(self.selected)?.kind {
            ChangesRowKind::File(index)
            | ChangesRowKind::Hunk { file: index, .. }
            | ChangesRowKind::Note(index) => self.changes.as_ref()?.files.get(index),
            ChangesRowKind::Directory { .. } | ChangesRowKind::Omitted(_) => None,
        }
    }

    pub fn selected_hunk(&self) -> Option<&ListedHunk> {
        self.hunk_of(self.rows.get(self.selected)?)
    }

    /// The hunk that a row shows.
    pub fn hunk_of(&self, row: &ChangesRow) -> Option<&ListedHunk> {
        let ChangesRowKind::Hunk { hunk, .. } = row.kind else {
            return None;
        };
        match self.hunks.get(row.path.as_ref()?)? {
            FileHunks::Listed(hunks) => hunks.get(hunk),
            FileHunks::Reading | FileHunks::None(_) => None,
        }
    }

    /// What an expanded file lists. `None` for a file that isn't expanded.
    pub fn hunks(&self, path: &Path) -> Option<&FileHunks> {
        self.hunks.get(path)
    }

    pub fn expanded_files(&self) -> impl Iterator<Item = &Path> {
        self.hunks.keys().map(PathBuf::as_path)
    }

    /// Gives an expanded file its hunks. The selection stays on its row. If
    /// that row is a hunk of this file, the selection goes to the hunk with
    /// the same changed lines, or else to the nearest one.
    pub fn set_hunks(&mut self, path: &Path, hunks: FileHunks) {
        let Some(listed) = self.hunks.get_mut(path) else {
            return;
        };
        let before = std::mem::replace(listed, hunks);
        if *listed == before {
            return;
        }
        let old_selected = self.selected;
        let old = self.rows.get(old_selected).cloned();
        self.rebuild();
        let Some(old) = old else {
            return;
        };
        let below = old.path.as_deref() == Some(path) && old.part().is_some();
        let selected = if below {
            let recognized = match (&before, self.hunks.get(path), old.kind) {
                (
                    FileHunks::Listed(before),
                    Some(FileHunks::Listed(now)),
                    ChangesRowKind::Hunk { hunk, .. },
                ) => before.get(hunk).and_then(|hunk| hunk.recognize(now)),
                _ => None,
            };
            // Without a hunk to go to, the first row below the file is next.
            let first = self
                .rows
                .iter()
                .position(|row| row.path == old.path && row.part().is_some());
            first.map(|first| first + recognized.unwrap_or(0))
        } else {
            self.rows.iter().position(|row| row.is(&old))
        };
        self.keep_in_place(old_selected, selected.unwrap_or(old_selected));
        self.select_row(self.selected);
    }

    /// Takes a new change set. The selection stays on its path and on its
    /// place in the window. If the path is gone, the selection goes to the
    /// next old row that is still there, or else to the one before.
    pub fn replace(&mut self, changes: ChangeSet) {
        self.error = None;
        if self.changes.as_ref() == Some(&changes) {
            return;
        }
        let old_rows = std::mem::take(&mut self.rows);
        let old_selected = self.selected;
        self.hunks.retain(|path, _| changes.get(path).is_some());
        self.changes = Some(changes);
        self.rebuild();
        let found = |row: &ChangesRow| self.rows.iter().position(|new| new.is(row));
        let selected = old_rows
            .get(old_selected..)
            .and_then(|following| following.iter().find_map(found))
            .or_else(|| {
                let preceding = old_rows.get(..old_selected)?;
                preceding.iter().rev().find_map(found)
            })
            .unwrap_or(0);
        self.keep_in_place(old_selected, selected);
    }

    pub fn fail(&mut self, error: String) {
        self.error = Some(error);
    }

    /// Forgets everything that belongs to one repository.
    pub fn clear(&mut self) {
        *self = Self {
            viewport_rows: self.viewport_rows,
            ..Self::default()
        };
    }

    /// Selects a file's row and opens the directories above it. Returns
    /// whether the file is in the tree.
    pub fn reveal(&mut self, path: &Path) -> bool {
        if self
            .changes
            .as_ref()
            .is_none_or(|changes| changes.get(path).is_none())
        {
            return false;
        }
        for directory in path.ancestors().skip(1) {
            self.collapsed.remove(directory);
        }
        self.rebuild();
        self.select_path(path);
        true
    }

    pub fn select_row(&mut self, row: usize) {
        self.selected = row.min(self.rows.len().saturating_sub(1));
    }

    pub fn select_relative(&mut self, amount: isize) {
        self.select_row(self.selected.saturating_add_signed(amount));
    }

    pub fn select_first(&mut self) {
        self.select_row(0);
    }

    pub fn select_last(&mut self) {
        self.select_row(usize::MAX);
    }

    pub fn select_parent(&mut self) {
        let Some(depth) = self.rows.get(self.selected).map(|row| row.depth) else {
            return;
        };
        if let Some(parent) = self.rows[..self.selected]
            .iter()
            .rposition(|row| row.depth < depth)
        {
            self.selected = parent;
        }
    }

    pub fn select_first_child(&mut self) {
        if self.selected_expanded() {
            self.select_relative(1);
        }
    }

    pub fn selected_is_directory(&self) -> bool {
        self.rows
            .get(self.selected)
            .is_some_and(|row| matches!(row.kind, ChangesRowKind::Directory { .. }))
    }

    /// Whether the selected row is an open directory or a file that lists
    /// its hunks.
    pub fn selected_expanded(&self) -> bool {
        self.rows
            .get(self.selected)
            .is_some_and(|row| match row.kind {
                ChangesRowKind::Directory { expanded } => expanded,
                ChangesRowKind::File(_) => {
                    let path = row.path.as_ref();
                    path.is_some_and(|path| self.hunks.contains_key(path))
                }
                _ => false,
            })
    }

    pub fn collapse_selected(&mut self) {
        self.set_expanded(false);
    }

    /// Opens the selected directory, or lists the hunks of the selected
    /// file. Returns the file whose hunks have to be read for that.
    pub fn expand_selected(&mut self) -> Option<PathBuf> {
        self.set_expanded(true)
    }

    /// Like [`expand_selected`](Self::expand_selected) for a closed row.
    pub fn toggle_selected(&mut self) -> Option<PathBuf> {
        self.set_expanded(!self.selected_expanded())
    }

    /// Selects the next row whose name matches, starting after the selection
    /// and continuing from the other end. An empty pattern repeats the last.
    pub fn search(&mut self, pattern: &str) -> Result<bool> {
        if !pattern.is_empty() {
            self.search = Some(
                regex::RegexBuilder::new(pattern)
                    .case_insensitive(true)
                    .build()?,
            );
        }
        self.search_next(true)
    }

    pub fn search_next(&mut self, forward: bool) -> Result<bool> {
        let Some(pattern) = self.search.as_ref() else {
            bail!("tree search pattern is empty");
        };
        let count = self.rows.len();
        let found = (1..=count)
            .map(|step| {
                if forward {
                    (self.selected + step) % count
                } else {
                    (self.selected + count - step) % count
                }
            })
            .find(|index| {
                let text = self.search_text(&self.rows[*index]);
                text.is_some_and(|text| pattern.is_match(&text))
            });
        if let Some(index) = found {
            self.selected = index;
        }
        Ok(found.is_some())
    }

    /// Scrolls no further than needed to show the selection in a window of
    /// `rows` rows.
    pub fn fit(&mut self, rows: usize) {
        self.viewport_rows = rows;
        let last = self.rows.len().saturating_sub(rows);
        self.scroll = self
            .scroll
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(rows))
            .min(last);
    }

    /// What a search compares with its pattern: the name of a directory or
    /// a file, and what the row of a hunk says.
    fn search_text(&self, row: &ChangesRow) -> Option<String> {
        match row.kind {
            ChangesRowKind::Directory { .. } | ChangesRowKind::File(_) => {
                Some(row.label.to_string_lossy().into_owned())
            }
            ChangesRowKind::Hunk { .. } => self.hunk_of(row).map(ListedHunk::label),
            ChangesRowKind::Note(_) | ChangesRowKind::Omitted(_) => None,
        }
    }

    fn set_expanded(&mut self, expanded: bool) -> Option<PathBuf> {
        let row = self.rows.get(self.selected)?;
        let kind = row.kind;
        let path = row.path.clone()?;
        let mut unread = None;
        match kind {
            ChangesRowKind::Directory { .. } if expanded => {
                self.collapsed.remove(&path);
            }
            ChangesRowKind::Directory { .. } => {
                self.collapsed.insert(path);
            }
            ChangesRowKind::File(index) if expanded => {
                // The row's path is put together again from its parts. The
                // file is named as the change set spells it.
                let path = &self.changes.as_ref()?.files.get(index)?.path;
                if !self.hunks.contains_key(path) {
                    self.hunks.insert(path.clone(), FileHunks::Reading);
                    unread = Some(path.clone());
                }
            }
            ChangesRowKind::File(_) => {
                self.hunks.remove(&path);
            }
            _ => return None,
        }
        // The rows above a directory or a file stay, so its own index does
        // too.
        self.rebuild();
        unread
    }

    /// Selects the row of a directory or a file, if it has one.
    pub fn select_path(&mut self, path: &Path) {
        if let Some(row) = self
            .rows
            .iter()
            .position(|row| row.path.as_deref() == Some(path) && row.part().is_none())
        {
            self.selected = row;
        }
    }

    /// Selects the row that a [token](ChangesRow::token) names, if it is
    /// still there.
    pub fn select_token(&mut self, token: &Path) {
        if let Some(row) = self
            .rows
            .iter()
            .position(|row| row.token().as_deref() == Some(token))
        {
            self.selected = row;
        }
    }

    fn keep_in_place(&mut self, old_selected: usize, selected: usize) {
        let offset = old_selected.saturating_sub(self.scroll);
        self.selected = selected;
        self.scroll = selected.saturating_sub(offset);
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        let Some(changes) = &self.changes else {
            return;
        };
        let mut root = Directory::default();
        for (index, file) in changes.files.iter().enumerate() {
            let mut directory = &mut root;
            for part in file.path.parent().into_iter().flat_map(Path::iter) {
                directory = directory.directories.entry(part.to_owned()).or_default();
            }
            if let Some(name) = file.path.file_name() {
                directory.files.insert(name.to_owned(), index);
            }
        }
        let state = (&self.collapsed, &self.hunks);
        append(&root, Path::new(""), 0, state, &mut self.rows);
        if changes.omitted > 0 {
            self.rows.push(ChangesRow {
                path: None,
                label: PathBuf::new(),
                depth: 0,
                kind: ChangesRowKind::Omitted(changes.omitted),
            });
        }
    }
}

/// Directories come before files, and names are in the directory tree's order.
/// An expanded file is followed by its hunks, or by one row in their place.
fn append(
    directory: &Directory,
    path: &Path,
    depth: usize,
    state: (&HashSet<PathBuf>, &HashMap<PathBuf, FileHunks>),
    rows: &mut Vec<ChangesRow>,
) {
    let (collapsed, hunks) = state;
    for (name, mut child) in &directory.directories {
        let mut label = PathBuf::from(name);
        while child.files.is_empty() && child.directories.len() == 1 {
            let (name, only) = child.directories.iter().next().expect("one directory");
            label.push(name);
            child = only;
        }
        let path = path.join(&label);
        let expanded = !collapsed.contains(&path);
        rows.push(ChangesRow {
            path: Some(path.clone()),
            label,
            depth,
            kind: ChangesRowKind::Directory { expanded },
        });
        if expanded {
            append(child, &path, depth + 1, state, rows);
        }
    }
    for (name, index) in &directory.files {
        let path = path.join(name);
        rows.push(ChangesRow {
            path: Some(path.clone()),
            label: name.into(),
            depth,
            kind: ChangesRowKind::File(*index),
        });
        let Some(listed) = hunks.get(&path) else {
            continue;
        };
        let count = match listed {
            FileHunks::Listed(hunks) => hunks.len(),
            FileHunks::Reading | FileHunks::None(_) => 0,
        };
        let kinds = (0..count).map(|hunk| ChangesRowKind::Hunk { file: *index, hunk });
        let note = (count == 0).then_some(ChangesRowKind::Note(*index));
        rows.extend(kinds.chain(note).map(|kind| ChangesRow {
            path: Some(path.clone()),
            label: PathBuf::new(),
            depth: depth + 1,
            kind,
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        diff::Side,
        git::{ChangeSize, ChangedEntry, FileState},
    };

    fn changes(paths: &[&str]) -> ChangeSet {
        let mut files = paths
            .iter()
            .map(|path| ChangedFile {
                path: path.into(),
                original_path: None,
                state: FileState::Modified,
                entry: ChangedEntry::File,
                old_object: None,
                new_object: None,
                mode_changed: false,
                size: ChangeSize::Unknown,
            })
            .collect::<Vec<_>>();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        ChangeSet {
            base: None,
            snapshot: None,
            new_side: crate::git::NewSide::WorkingTree,
            files,
            omitted: 0,
        }
    }

    fn tree(paths: &[&str]) -> ChangesTree {
        let mut tree = ChangesTree::default();
        tree.replace(changes(paths));
        tree
    }

    /// Each row as its indentation, a sign for a directory, and its name. A
    /// hunk is `@` and what its row says, and a note is in brackets.
    fn shown(tree: &ChangesTree) -> Vec<String> {
        tree.rows()
            .iter()
            .map(|row| {
                let sign = match row.kind {
                    ChangesRowKind::Directory { expanded: true } => "- ",
                    ChangesRowKind::Directory { expanded: false } => "+ ",
                    ChangesRowKind::File(_) => "",
                    ChangesRowKind::Hunk { .. } => "@",
                    ChangesRowKind::Note(_) => "",
                    ChangesRowKind::Omitted(_) => "more ",
                };
                let label = match (
                    row.kind,
                    tree.hunks(row.path.as_deref().unwrap_or(row.label.as_path())),
                ) {
                    (ChangesRowKind::Hunk { .. }, _) => tree.hunk_of(row).unwrap().label(),
                    (ChangesRowKind::Note(_), Some(FileHunks::Reading)) => "[reading]".into(),
                    (ChangesRowKind::Note(_), Some(FileHunks::None(reason))) => {
                        format!("[{reason}]")
                    }
                    (ChangesRowKind::Note(_), _) => "[nothing]".into(),
                    _ => row.label.to_string_lossy().replace('\\', "/"),
                };
                format!("{}{sign}{label}", "  ".repeat(row.depth))
            })
            .collect()
    }

    fn hunk(line: usize, changed: u64) -> ListedHunk {
        ListedHunk {
            line,
            start: (Side::Right, line),
            added: 1,
            removed: 0,
            symbol: None,
            changed,
        }
    }

    fn listed(hunks: &[(usize, u64)]) -> FileHunks {
        FileHunks::Listed(
            hunks
                .iter()
                .map(|(line, changed)| hunk(*line, *changed))
                .collect(),
        )
    }

    fn selected_line(tree: &ChangesTree) -> Option<usize> {
        tree.selected_hunk().map(|hunk| hunk.line)
    }

    fn selected(tree: &ChangesTree) -> String {
        tree.rows()[tree.selected().unwrap()]
            .path
            .as_ref()
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    }

    const PATHS: [&str; 5] = [
        "README.md",
        "docs/guide/one.md",
        "src/app/a.rs",
        "src/app/b.rs",
        "src/lib.rs",
    ];

    #[test]
    fn directories_come_first_and_single_chains_share_a_row() {
        assert_eq!(
            shown(&tree(&PATHS)),
            [
                "- docs/guide",
                "  one.md",
                "- src",
                "  - app",
                "    a.rs",
                "    b.rs",
                "  lib.rs",
                "README.md",
            ]
        );
    }

    #[test]
    fn every_file_keeps_its_place_in_the_change_set() {
        let tree = tree(&PATHS);
        let files = tree
            .rows()
            .iter()
            .filter_map(|row| match row.kind {
                ChangesRowKind::File(index) => Some((row.path.clone().unwrap(), index)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(files.len(), PATHS.len());
        for (path, index) in files {
            assert_eq!(tree.changes().unwrap().files[index].path, path);
        }
    }

    #[test]
    fn movement_follows_the_visible_rows() {
        let mut tree = tree(&PATHS);
        assert_eq!(selected(&tree), "docs/guide");
        tree.select_relative(-3);
        assert_eq!(selected(&tree), "docs/guide");
        tree.select_first_child();
        assert_eq!(selected(&tree), "docs/guide/one.md");
        tree.select_last();
        assert_eq!(selected(&tree), "README.md");
        tree.select_relative(5);
        assert_eq!(selected(&tree), "README.md");
        assert!(tree.reveal(Path::new("src/app/b.rs")));
        assert_eq!(
            tree.selected_file().unwrap().path,
            Path::new("src/app/b.rs")
        );
        tree.select_parent();
        assert_eq!(selected(&tree), "src/app");
        assert!(tree.selected_file().is_none());
        tree.select_parent();
        tree.select_parent();
        assert_eq!(selected(&tree), "src");
    }

    #[test]
    fn a_closed_directory_stays_closed_until_it_or_a_file_in_it_is_opened() {
        let mut tree = tree(&PATHS);
        tree.select_row(2);
        tree.collapse_selected();
        assert_eq!(selected(&tree), "src");
        assert_eq!(
            shown(&tree),
            ["- docs/guide", "  one.md", "+ src", "README.md"]
        );
        tree.select_first_child();
        assert_eq!(selected(&tree), "src");

        tree.replace(changes(&["src/lib.rs", "src/new.rs"]));
        assert_eq!(shown(&tree), ["+ src"]);
        assert!(tree.reveal(Path::new("src/new.rs")));
        assert_eq!(shown(&tree), ["- src", "  lib.rs", "  new.rs"]);
        assert_eq!(selected(&tree), "src/new.rs");
        tree.select_first();
        tree.toggle_selected();
        assert_eq!(shown(&tree), ["+ src"]);
        tree.toggle_selected();
        assert_eq!(shown(&tree).len(), 3);
    }

    #[test]
    fn an_update_keeps_the_selected_path_and_its_place_in_the_window() {
        let mut tree = tree(&PATHS);
        tree.reveal(Path::new("src/app/b.rs"));
        tree.fit(3);
        let place = tree.selected().unwrap() - tree.scroll;

        let mut more = PATHS.to_vec();
        more.extend(["docs/guide/two.md", "docs/guide/three.md"]);
        tree.replace(changes(&more));
        assert_eq!(selected(&tree), "src/app/b.rs");
        assert_eq!(tree.selected().unwrap() - tree.scroll, place);
    }

    #[test]
    fn a_row_that_has_gone_gives_the_selection_to_the_next_one() {
        let mut tree = tree(&PATHS);
        tree.reveal(Path::new("src/app/a.rs"));
        tree.replace(changes(&["README.md", "src/app/b.rs", "src/lib.rs"]));
        assert_eq!(selected(&tree), "src/app/b.rs");
        // Nothing follows README.md, so the row before it is next.
        tree.reveal(Path::new("README.md"));
        tree.replace(changes(&["src/app/b.rs", "src/lib.rs"]));
        assert_eq!(selected(&tree), "src/lib.rs");
        tree.replace(changes(&[]));
        assert_eq!(tree.selected(), None);
        tree.select_relative(1);
        tree.select_parent();
        tree.toggle_selected();
        assert!(!tree.reveal(Path::new("src/lib.rs")));
        tree.replace(changes(&["a"]));
        assert_eq!(selected(&tree), "a");
    }

    #[test]
    fn a_failed_read_keeps_the_rows_and_the_next_one_clears_the_error() {
        let mut tree = tree(&PATHS);
        assert!(ChangesTree::default().changes().is_none());
        tree.fail("too many changes".into());
        assert_eq!(tree.error(), Some("too many changes"));
        assert_eq!(tree.rows().len(), 8);
        tree.replace(changes(&PATHS));
        assert_eq!(tree.error(), None);
        tree.clear();
        assert!(tree.changes().is_none() && tree.rows().is_empty());
    }

    #[test]
    fn search_goes_around_and_repeats() {
        let mut tree = tree(&PATHS);
        assert!(tree.search_next(true).is_err());
        assert!(tree.search(r"\.RS$").unwrap());
        assert_eq!(selected(&tree), "src/app/a.rs");
        assert!(tree.search("").unwrap());
        assert_eq!(selected(&tree), "src/app/b.rs");
        assert!(tree.search_next(false).unwrap());
        assert!(tree.search_next(false).unwrap());
        assert_eq!(selected(&tree), "src/lib.rs");
        assert!(!tree.search("nothing has this name").unwrap());
        assert_eq!(selected(&tree), "src/lib.rs");
        assert!(tree.search("(").is_err());
        assert!(!ChangesTree::default().search("a").unwrap());
    }

    #[test]
    fn files_left_out_are_counted_in_a_last_row_that_opens_nothing() {
        let mut set = changes(&["a"]);
        set.omitted = 7;
        let mut tree = ChangesTree::default();
        tree.replace(set);
        tree.select_last();
        let row = &tree.rows()[tree.selected().unwrap()];
        assert_eq!((row.kind, &row.path), (ChangesRowKind::Omitted(7), &None));
        assert!(tree.selected_file().is_none());
        assert!(!tree.search("^$").unwrap());
    }

    #[test]
    fn a_file_opens_to_its_hunks_and_closes_again() {
        let lib = Path::new("src/lib.rs");
        let mut tree = tree(&PATHS);
        assert!(tree.reveal(lib));
        assert!(!tree.selected_expanded());
        assert_eq!(tree.expand_selected().as_deref(), Some(lib));
        assert!(tree.selected_expanded() && !tree.selected_is_directory());
        // It is open already, so there is nothing more to read.
        assert_eq!(tree.expand_selected(), None);
        assert_eq!(
            shown(&tree)[6..],
            ["  lib.rs", "    [reading]", "README.md"]
        );
        tree.select_first_child();
        assert_eq!(tree.selected_file().unwrap().path, lib);
        assert_eq!(selected_line(&tree), None);

        tree.set_hunks(lib, listed(&[(4, 1), (40, 2)]));
        assert_eq!(
            shown(&tree)[6..],
            ["  lib.rs", "    @5", "    @41", "README.md"]
        );
        // The row that said so gives the selection to the first hunk.
        assert_eq!(selected_line(&tree), Some(4));
        tree.select_relative(1);
        assert_eq!(selected_line(&tree), Some(40));
        assert_eq!(tree.selected_file().unwrap().path, lib);
        assert!(!tree.selected_expanded());
        assert_eq!(tree.expand_selected(), None);
        tree.select_parent();
        assert_eq!(
            (selected(&tree).as_str(), selected_line(&tree)),
            ("src/lib.rs", None)
        );

        tree.collapse_selected();
        assert!(!tree.selected_expanded());
        assert_eq!(shown(&tree).len(), 8);
        // Hunks that arrive for a closed file are dropped.
        tree.set_hunks(lib, listed(&[(1, 1)]));
        assert_eq!(shown(&tree).len(), 8);
        assert_eq!(tree.toggle_selected().as_deref(), Some(lib));
        tree.set_hunks(lib, FileHunks::None("binary file".into()));
        assert_eq!(shown(&tree)[7], "    [binary file]");
        tree.set_hunks(lib, listed(&[]));
        assert_eq!(shown(&tree)[7], "    [nothing]");
        assert_eq!(tree.toggle_selected(), None);
        assert_eq!(tree.expanded_files().count(), 0);
    }

    #[test]
    fn the_selection_stays_on_its_hunk_when_the_list_changes() {
        let a = Path::new("a.rs");
        let mut tree = tree(&["a.rs", "b.rs"]);
        tree.expand_selected();
        tree.set_hunks(a, listed(&[(4, 1), (40, 2), (80, 3)]));
        tree.select_row(2);
        assert_eq!(selected_line(&tree), Some(40));

        // A hunk above it is new and its own lines moved down.
        tree.set_hunks(a, listed(&[(1, 9), (4, 1), (44, 2), (84, 3)]));
        assert_eq!(selected_line(&tree), Some(44));
        // It has gone, so the nearest one is next.
        tree.set_hunks(a, listed(&[(1, 9), (84, 3)]));
        assert_eq!(selected_line(&tree), Some(84));
        // The same list again changes nothing.
        tree.select_row(1);
        tree.set_hunks(a, listed(&[(1, 9), (84, 3)]));
        assert_eq!(selected_line(&tree), Some(1));
        // Without hunks, the row in their place is.
        tree.set_hunks(a, listed(&[]));
        let row = &tree.rows()[tree.selected().unwrap()];
        assert_eq!(row.kind, ChangesRowKind::Note(0));
        tree.set_hunks(a, FileHunks::None("binary file".into()));
        assert_eq!(tree.selected(), Some(1));

        // A row below the file keeps the selection and its place in the
        // window while the hunks above it come and go.
        tree.select_last();
        tree.fit(2);
        let place = tree.selected().unwrap() - tree.scroll;
        tree.set_hunks(a, listed(&[(1, 1), (2, 2), (3, 3)]));
        assert_eq!(
            (selected(&tree).as_str(), selected_line(&tree)),
            ("b.rs", None)
        );
        assert_eq!(tree.selected().unwrap() - tree.scroll, place);
        tree.select_first();
        tree.set_hunks(a, listed(&[(7, 7)]));
        assert_eq!(tree.selected(), Some(0));
    }

    #[test]
    fn a_new_change_set_keeps_the_open_files_and_the_selected_hunk() {
        let lib = Path::new("src/lib.rs");
        let mut tree = tree(&PATHS);
        tree.reveal(lib);
        tree.expand_selected();
        tree.set_hunks(lib, listed(&[(4, 1), (40, 2)]));
        tree.select_relative(2);
        let mut more = PATHS.to_vec();
        more.push("docs/guide/two.md");
        tree.replace(changes(&more));
        assert_eq!(selected_line(&tree), Some(40));
        assert_eq!(tree.expanded_files().collect::<Vec<_>>(), [lib]);

        // A file that is no change any more is closed when it comes back.
        tree.replace(changes(&["README.md", "src/app/a.rs"]));
        assert_eq!(selected(&tree), "README.md");
        assert!(tree.hunks(lib).is_none());
        tree.replace(changes(&PATHS));
        assert_eq!(shown(&tree).len(), 8);
    }

    #[test]
    fn a_search_finds_what_the_row_of_a_hunk_says() {
        let a = Path::new("a.rs");
        let mut tree = tree(&["a.rs", "b.rs"]);
        tree.expand_selected();
        let mut named = hunk(4, 1);
        named.symbol = Some("parse_header".into());
        tree.set_hunks(a, FileHunks::Listed(vec![named, hunk(40, 2)]));
        assert!(tree.search("HEADER").unwrap());
        assert_eq!(selected_line(&tree), Some(4));
        assert!(tree.search("^41$").unwrap());
        assert_eq!(selected_line(&tree), Some(40));
        tree.set_hunks(a, FileHunks::None("binary file".into()));
        assert!(!tree.search("binary").unwrap());
    }

    #[test]
    fn every_row_but_the_count_has_a_token_of_its_own() {
        let mut set = changes(&["a.rs", "b.rs"]);
        set.omitted = 3;
        let mut tree = ChangesTree::default();
        tree.replace(set);
        tree.expand_selected();
        tree.set_hunks(Path::new("a.rs"), listed(&[(4, 1), (40, 2)]));
        tree.select_last();
        tree.select_relative(-1);
        tree.expand_selected();
        let tokens = tree
            .rows()
            .iter()
            .map(ChangesRow::token)
            .collect::<Vec<_>>();
        assert_eq!(tokens.len(), 6);
        assert_eq!(tokens[5], None);
        for (index, token) in tokens[..5].iter().enumerate() {
            let token = token.as_ref().unwrap();
            assert_eq!(
                tokens
                    .iter()
                    .flatten()
                    .filter(|other| *other == token)
                    .count(),
                1
            );
            tree.select_token(token);
            assert_eq!(tree.selected(), Some(index));
        }
        // The path of a file selects the file and not a hunk of it.
        tree.select_last();
        tree.select_path(Path::new("a.rs"));
        assert_eq!(tree.selected(), Some(0));
        tree.select_token(Path::new("gone.rs"));
        assert_eq!(tree.selected(), Some(0));
    }

    #[test]
    fn the_window_scrolls_only_as_far_as_the_selection_needs() {
        let mut tree = tree(&PATHS);
        tree.fit(4);
        assert_eq!(tree.scroll, 0);
        tree.select_row(5);
        tree.fit(4);
        assert_eq!(tree.scroll, 2);
        tree.select_row(3);
        tree.fit(4);
        assert_eq!(tree.scroll, 2);
        tree.select_row(0);
        tree.fit(4);
        assert_eq!(tree.scroll, 0);
        tree.select_last();
        tree.fit(20);
        assert_eq!(tree.scroll, 0);
    }
}
