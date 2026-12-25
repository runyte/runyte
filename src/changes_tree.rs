// SPDX-License-Identifier: MPL-2.0

//! The tree of changed files in an agent review.
//!
//! It looks and moves like the [directory tree](crate::directory_tree), but
//! it is built from a [`ChangeSet`] and never reads the disk, because a
//! deleted file is not there to be read. It holds only paths that changed.
//!
//! Nothing here opens a file or moves the selection to a change by itself.
//! The selection moves when the person moves it, and otherwise only when the
//! row it is on has gone.

use std::{
    collections::{BTreeMap, HashSet},
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyhow::{Result, bail};

use crate::git::{ChangeSet, ChangedFile};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangesRowKind {
    Directory {
        expanded: bool,
    },
    /// The index of the file in the change set.
    File(usize),
    /// How many untracked files the change set left out.
    Omitted(usize),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChangesRow {
    /// Relative to the repository. Absent for the row that only counts.
    pub path: Option<PathBuf>,
    /// The name to show. Directories with nothing in them but one more
    /// directory share a row, so this can have several parts.
    pub label: PathBuf,
    pub depth: usize,
    pub kind: ChangesRowKind,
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

    pub fn selected_file(&self) -> Option<&ChangedFile> {
        match self.rows.get(self.selected)?.kind {
            ChangesRowKind::File(index) => self.changes.as_ref()?.files.get(index),
            ChangesRowKind::Directory { .. } | ChangesRowKind::Omitted(_) => None,
        }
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
        self.changes = Some(changes);
        self.rebuild();
        let found = |row: &ChangesRow| self.rows.iter().position(|new| new.path == row.path);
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

    pub fn selected_expanded(&self) -> bool {
        self.rows
            .get(self.selected)
            .is_some_and(|row| row.kind == ChangesRowKind::Directory { expanded: true })
    }

    pub fn collapse_selected(&mut self) {
        self.set_expanded(false);
    }

    pub fn expand_selected(&mut self) {
        self.set_expanded(true);
    }

    pub fn toggle_selected(&mut self) {
        self.set_expanded(!self.selected_expanded());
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
                let row = &self.rows[*index];
                row.path.is_some() && pattern.is_match(&row.label.to_string_lossy())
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

    fn set_expanded(&mut self, expanded: bool) {
        if !self.selected_is_directory() {
            return;
        }
        let Some(path) = self.rows[self.selected].path.clone() else {
            return;
        };
        if expanded {
            self.collapsed.remove(&path);
        } else {
            self.collapsed.insert(path);
        }
        // The rows above a directory stay, so its own index does too.
        self.rebuild();
    }

    /// Selects the row of a path, if it has one.
    pub fn select_path(&mut self, path: &Path) {
        if let Some(row) = self
            .rows
            .iter()
            .position(|row| row.path.as_deref() == Some(path))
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
        append(&root, Path::new(""), 0, &self.collapsed, &mut self.rows);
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
fn append(
    directory: &Directory,
    path: &Path,
    depth: usize,
    collapsed: &HashSet<PathBuf>,
    rows: &mut Vec<ChangesRow>,
) {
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
            append(child, &path, depth + 1, collapsed, rows);
        }
    }
    for (name, index) in &directory.files {
        rows.push(ChangesRow {
            path: Some(path.join(name)),
            label: name.into(),
            depth,
            kind: ChangesRowKind::File(*index),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{ChangeSize, ChangedEntry, FileState};

    fn changes(paths: &[&str]) -> ChangeSet {
        let mut files = paths
            .iter()
            .map(|path| ChangedFile {
                path: path.into(),
                original_path: None,
                state: FileState::Modified,
                entry: ChangedEntry::File,
                old_object: None,
                mode_changed: false,
                size: ChangeSize::Unknown,
            })
            .collect::<Vec<_>>();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        ChangeSet {
            base: None,
            files,
            omitted: 0,
        }
    }

    fn tree(paths: &[&str]) -> ChangesTree {
        let mut tree = ChangesTree::default();
        tree.replace(changes(paths));
        tree
    }

    /// Each row as its indentation, a sign for a directory, and its name.
    fn shown(tree: &ChangesTree) -> Vec<String> {
        tree.rows()
            .iter()
            .map(|row| {
                let sign = match row.kind {
                    ChangesRowKind::Directory { expanded: true } => "- ",
                    ChangesRowKind::Directory { expanded: false } => "+ ",
                    ChangesRowKind::File(_) => "",
                    ChangesRowKind::Omitted(_) => "more ",
                };
                let label = row.label.to_string_lossy().replace('\\', "/");
                format!("{}{sign}{label}", "  ".repeat(row.depth))
            })
            .collect()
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
