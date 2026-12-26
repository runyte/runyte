// SPDX-License-Identifier: MPL-2.0

//! The hunks of one changed file, as the changes tree of an agent review
//! lists them.
//!
//! They are a reading of the same two texts and the same line
//! [`Alignment`] as the diff of the file, so the tree and the diff name the
//! same changes, and a new, a deleted and a renamed file have hunks like any
//! other. Reading the file, comparing it and finding the names around the
//! changes happens on a worker thread, which starts with the first request.
//! This module knows nothing about buffers, panes or the tree.

use std::{
    collections::VecDeque,
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use tokio::sync::Notify;

use crate::{
    diff::{Alignment, Side, align_text},
    review_diff::{CONTEXT_LINES, hunks},
    review_file::{ReviewContent, ReviewTarget, read_review_file},
    syntax::{DocumentSyntax, Registry},
    text::Text,
};

/// The most characters of a name that a row shows.
const SYMBOL_CHARACTERS: usize = 80;

/// One hunk of a file, with what its row in the tree says.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ListedHunk {
    /// The first changed line of the new text, zero-based. Where lines were
    /// only removed, it is the line that stands in their place now.
    pub line: usize,
    /// Where the diff opens for this hunk: its first changed line, on the old
    /// side where the first change only removes lines.
    pub start: (Side, usize),
    pub added: usize,
    pub removed: usize,
    /// The innermost declaration or heading around `line`, if the syntax of
    /// the new text is known.
    pub symbol: Option<String>,
    /// Stands for the removed and the added lines. Two hunks that change the
    /// same lines in the same way have the same value, wherever they are.
    pub changed: u64,
}

impl ListedHunk {
    /// The line number as people count, and the name around it.
    pub fn label(&self) -> String {
        match &self.symbol {
            Some(symbol) => format!("{} {symbol}", self.line + 1),
            None => (self.line + 1).to_string(),
        }
    }

    /// The hunk of `hunks` that this one most likely is after an update: one
    /// with the same changed lines, the nearest of them if there are several,
    /// or else the nearest one of all.
    pub fn recognize(&self, hunks: &[Self]) -> Option<usize> {
        let nearest = |same: bool| {
            hunks
                .iter()
                .enumerate()
                .filter(|(_, hunk)| !same || hunk.changed == self.changed)
                .min_by_key(|(_, hunk)| hunk.line.abs_diff(self.line))
                .map(|(index, _)| index)
        };
        nearest(true).or_else(|| nearest(false))
    }
}

/// A declaration or a heading and the rows it covers, both ends included.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Symbol {
    pub first: usize,
    pub last: usize,
    pub name: String,
}

/// The declarations and headings of a text in source order, or none where
/// the language is unknown or the text doesn't parse.
pub fn symbols(path: &Path, source: &str, registry: &Registry) -> Vec<Symbol> {
    let text = Text::from_str(source);
    let outline = registry
        .language_for_document(Some(path), &text)
        .and_then(|language| DocumentSyntax::new(&text, language, registry))
        .and_then(|syntax| syntax.outline(&text, registry).ok());
    let Some(outline) = outline else {
        return Vec::new();
    };
    // Rows are counted as the comparison counts them: a line ends at a line
    // feed and nowhere else.
    let mut starts = vec![0];
    starts.extend(
        source
            .chars()
            .enumerate()
            .filter(|(_, character)| *character == '\n')
            .map(|(offset, _)| offset + 1),
    );
    let row = |offset: usize| starts.partition_point(|start| *start <= offset) - 1;
    outline
        .items
        .iter()
        .filter_map(|item| {
            let name = item.name.split_whitespace().collect::<Vec<_>>().join(" ");
            if name.is_empty() {
                return None;
            }
            let first = row(item.range.from);
            let last = row(item.range.to.saturating_sub(1).max(item.range.from));
            Some(Symbol {
                first,
                last,
                name: name.chars().take(SYMBOL_CHARACTERS).collect(),
            })
        })
        .collect()
}

/// The hunks of two texts. `symbols` are those of the new text, in source
/// order.
pub fn list_hunks(
    left: &str,
    right: &str,
    alignment: &Alignment,
    symbols: &[Symbol],
) -> Vec<ListedHunk> {
    let left = left.lines().collect::<Vec<_>>();
    let right = right.lines().collect::<Vec<_>>();
    let mut runs = alignment.changed();
    hunks(alignment, CONTEXT_LINES)
        .into_iter()
        .map(|hunk| {
            let mut changed = std::hash::DefaultHasher::new();
            for run in runs.by_ref().take(hunk.changes) {
                for line in &left[run.left.clone()] {
                    ('-', line).hash(&mut changed);
                }
                for line in &right[run.right.clone()] {
                    ('+', line).hash(&mut changed);
                }
            }
            // Declarations nest, so the last one that starts at or before
            // the line and reaches it is the innermost.
            let symbol = symbols
                .iter()
                .rev()
                .find(|symbol| (symbol.first..=symbol.last).contains(&hunk.first_change))
                .map(|symbol| symbol.name.clone());
            ListedHunk {
                line: hunk.first_change,
                start: hunk.start,
                added: hunk.added,
                removed: hunk.removed,
                symbol,
                changed: changed.finish(),
            }
        })
        .collect()
}

/// Where the new text of a file comes from.
#[derive(Clone, Debug)]
pub enum NewText {
    /// The file in the working tree, read under the rules of a reviewed file.
    Disk {
        /// The working tree's root.
        root: PathBuf,
        /// The most bytes to read.
        limit: usize,
        /// Whether Git takes a CRLF in the file as the LF it stores.
        converted: bool,
    },
    /// A text that the diff of the file shows.
    Text(Arc<str>),
}

#[derive(Clone, Debug)]
pub struct HunkRequest {
    /// Relative to the working tree's root.
    pub path: PathBuf,
    /// Returned with the answer, so the caller can tell which request it is.
    pub generation: u64,
    pub old: Arc<str>,
    pub new: NewText,
}

/// The hunks of a file, or in a few words why it has no lines to compare.
pub type HunkAnswer = Result<Vec<ListedHunk>, String>;

impl HunkRequest {
    fn answer(&self, registry: &Registry) -> HunkAnswer {
        let new = match &self.new {
            NewText::Text(text) => Arc::clone(text),
            NewText::Disk {
                root,
                limit,
                converted,
            } => {
                let target = ReviewTarget {
                    root: root.clone(),
                    path: self.path.clone(),
                    limit: *limit,
                };
                match read_review_file(&target) {
                    ReviewContent::Text(text) if *converted && text.contains("\r\n") => {
                        text.replace("\r\n", "\n").into()
                    }
                    ReviewContent::Text(text) => text,
                    ReviewContent::Absent => "".into(),
                    ReviewContent::Binary => return Err("binary file".to_owned()),
                    ReviewContent::TooLarge => return Err("too large to compare".to_owned()),
                    ReviewContent::NotAFile => return Err("not a regular file".to_owned()),
                    ReviewContent::Unreadable(reason) => {
                        return Err(format!("can't be read: {reason}"));
                    }
                }
            }
        };
        let alignment = align_text(&self.old, &new);
        let symbols = if alignment.is_equal() {
            Vec::new()
        } else {
            symbols(&self.path, &new, registry)
        };
        Ok(list_hunks(&self.old, &new, &alignment, &symbols))
    }
}

/// The worker's two ends: the requests, and each answer with the path and
/// the generation of its request.
type Worker = (Sender<HunkRequest>, Receiver<(PathBuf, u64, HunkAnswer)>);

/// Lists hunks off the caller's thread. A caller learns through the shared
/// `wake` that [`take`](Self::take) has something.
pub struct HunkReader {
    wake: Arc<Notify>,
    registry: Arc<Registry>,
    worker: Option<Worker>,
}

impl HunkReader {
    pub fn new(wake: Arc<Notify>, registry: Arc<Registry>) -> Self {
        Self {
            wake,
            registry,
            worker: None,
        }
    }

    /// Asks for the hunks of a file. A later request for the same file
    /// replaces one that the worker hasn't started.
    pub fn read(&mut self, request: HunkRequest) {
        let (requests, _) = self.worker.get_or_insert_with(|| {
            let (requests, receiver) = mpsc::channel();
            let (sender, answers) = mpsc::channel();
            let wake = Arc::clone(&self.wake);
            let registry = Arc::clone(&self.registry);
            thread::Builder::new()
                .name("runyte-review-hunks".to_owned())
                .spawn(move || run_worker(&receiver, &sender, &wake, &registry))
                .expect("review hunks thread must start");
            (requests, answers)
        });
        // The worker ends only with this reader.
        let _ = requests.send(request);
    }

    /// The answers that arrived, oldest first.
    pub fn take(&mut self) -> Vec<(PathBuf, u64, HunkAnswer)> {
        match &self.worker {
            Some((_, answers)) => answers.try_iter().collect(),
            None => Vec::new(),
        }
    }
}

fn run_worker(
    requests: &Receiver<HunkRequest>,
    answers: &Sender<(PathBuf, u64, HunkAnswer)>,
    wake: &Notify,
    registry: &Registry,
) {
    let mut waiting = VecDeque::new();
    loop {
        if waiting.is_empty() {
            match requests.recv() {
                Ok(request) => waiting.push_back(request),
                Err(_) => return,
            }
        }
        waiting.extend(requests.try_iter());
        let Some(request) = waiting.pop_front() else {
            continue;
        };
        if waiting.iter().any(|later| later.path == request.path) {
            continue;
        }
        let answer = request.answer(registry);
        if answers
            .send((request.path, request.generation, answer))
            .is_err()
        {
            return;
        }
        wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(left: &str, right: &str) -> Vec<ListedHunk> {
        list_hunks(left, right, &align_text(left, right), &[])
    }

    fn numbered(count: usize) -> Vec<String> {
        (1..=count).map(|line| line.to_string()).collect()
    }

    fn text(lines: &[String]) -> String {
        lines.iter().map(|line| format!("{line}\n")).collect()
    }

    #[test]
    fn each_hunk_has_its_first_changed_line_and_its_counts() {
        let old = numbered(30);
        let mut new = old.clone();
        new[3] = "four".into();
        new.insert(4, "more".into());
        new.drain(20..22);
        let hunks = listed(&text(&old), &text(&new));
        let shown = hunks
            .iter()
            .map(|hunk| (hunk.label(), hunk.start, hunk.added, hunk.removed))
            .collect::<Vec<_>>();
        assert_eq!(
            shown,
            [
                ("4".to_owned(), (Side::Right, 3), 2, 1),
                ("21".to_owned(), (Side::Left, 19), 0, 2),
            ]
        );
        assert!(listed("same\n", "same\n").is_empty());
    }

    #[test]
    fn new_and_deleted_files_have_one_hunk() {
        let added = listed("", "a\nb\n");
        assert_eq!(added.len(), 1);
        assert_eq!((added[0].line, added[0].start), (0, (Side::Right, 0)));
        assert_eq!((added[0].added, added[0].removed), (2, 0));
        let deleted = listed("a\nb\n", "");
        assert_eq!(deleted.len(), 1);
        assert_eq!((deleted[0].line, deleted[0].start), (0, (Side::Left, 0)));
        assert_eq!((deleted[0].added, deleted[0].removed), (0, 2));
    }

    #[test]
    fn a_hunk_is_recognized_by_its_changed_lines_and_then_by_its_place() {
        let old = numbered(60);
        let mut first = old.clone();
        first[10] = "x".into();
        first[30] = "y".into();
        first[50] = "x".into();
        let before = listed(&text(&old), &text(&first));
        assert_eq!(before.len(), 3);
        // Two hunks change their line to the same text. Their old lines
        // differ, so they are told apart.
        assert_ne!(before[0].changed, before[2].changed);

        // Lines above move every hunk, and the second one changes.
        let mut second = first.clone();
        second[30] = "z".into();
        second.splice(0..0, ["a".to_owned(), "b".to_owned()]);
        let after = listed(&text(&old), &text(&second));
        assert_eq!(after.len(), 4);
        assert_eq!(before[0].recognize(&after), Some(1));
        assert_eq!(before[2].recognize(&after), Some(3));
        // Its lines are not the same any more, so the nearest one it is.
        assert_eq!(before[1].recognize(&after), Some(2));
        assert_eq!(before[1].recognize(&[]), None);

        // Of two hunks with the same lines, the nearer one is taken.
        let twice = listed("a\nb\n", "a\n");
        let mut far = twice[0].clone();
        far.line = 40;
        let mut near = twice[0].clone();
        near.line = 12;
        let mut here = twice[0].clone();
        here.line = 15;
        assert_eq!(here.recognize(&[far, near]), Some(1));
    }

    #[test]
    fn a_hunk_names_the_innermost_declaration_around_it() {
        let registry = Registry::new();
        // Far enough apart for a hunk each: a comment in row 5, the method's
        // body in row 13 and the function's body in row 25.
        let between = "// between\n".repeat(8);
        let old = format!(
            "struct Size {{\n    width: u16,\n}}\n{between}impl Size {{\n    fn area(&self) -> u16 {{\n        \
             self.width\n    }}\n}}\n{between}fn main() {{\n    println!(\"one\");\n}}\n"
        );
        let mut rows = old.lines().map(str::to_owned).collect::<Vec<_>>();
        rows[5] = "// changed".into();
        rows[13] = "        self.width * 2".into();
        rows[25] = "    println!(\"two\");".into();
        let new = text(&rows);
        let found = symbols(Path::new("src/size.rs"), &new, &registry);
        assert!(found.iter().any(|symbol| symbol.name == "main"));
        let hunks = list_hunks(&old, &new, &align_text(&old, &new), &found);
        let labels = hunks.iter().map(ListedHunk::label).collect::<Vec<_>>();
        assert_eq!(labels, ["6", "14 area", "26 main"]);
        // A text in no known language has line numbers only.
        assert!(symbols(Path::new("notes.unknown"), &new, &registry).is_empty());
    }

    #[test]
    fn the_worker_reads_the_file_and_answers_with_the_generation() {
        let root = std::env::temp_dir().join(format!(
            "runyte-review-hunks-{}-{:?}",
            std::process::id(),
            thread::current().id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        #[cfg(windows)]
        let root = crate::windows_fs::ordinary_working_directory(&root).unwrap();
        std::fs::write(root.join("a.txt"), "one\r\nTWO\r\nthree\r\n").unwrap();
        std::fs::write(root.join("b.bin"), [0, 159, 146, 150]).unwrap();
        let mut reader = HunkReader::new(Arc::new(Notify::new()), Arc::new(Registry::new()));
        let request = |path: &str, generation, converted| HunkRequest {
            path: path.into(),
            generation,
            old: "one\ntwo\nthree\n".into(),
            new: NewText::Disk {
                root: root.clone(),
                limit: 1024,
                converted,
            },
        };
        reader.read(request("a.txt", 1, true));
        reader.read(request("b.bin", 2, false));
        reader.read(request("gone.txt", 3, false));
        reader.read(HunkRequest {
            path: "shown.txt".into(),
            generation: 4,
            old: "a\n".into(),
            new: NewText::Text("a\n".into()),
        });
        let mut answers = Vec::new();
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while answers.len() < 4 {
            assert!(std::time::Instant::now() < limit, "{answers:?}");
            thread::sleep(std::time::Duration::from_millis(5));
            answers.extend(reader.take());
        }
        std::fs::remove_dir_all(root).unwrap();
        let counts = |answer: &HunkAnswer| {
            let hunks = answer.as_ref().unwrap();
            hunks
                .iter()
                .map(|hunk| (hunk.line, hunk.added, hunk.removed))
                .collect::<Vec<_>>()
        };
        assert_eq!(answers[0].0, Path::new("a.txt"));
        assert_eq!((answers[0].1, counts(&answers[0].2)), (1, vec![(1, 1, 1)]));
        assert_eq!(answers[1].2, Err("binary file".to_owned()));
        // A file that is not there has no lines, so all old ones are removed.
        assert_eq!((answers[2].1, counts(&answers[2].2)), (3, vec![(0, 0, 3)]));
        assert_eq!((answers[3].1, counts(&answers[3].2)), (4, vec![]));
    }
}
