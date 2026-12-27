// SPDX-License-Identifier: MPL-2.0

//! The file open in an agent review, as it is on disk.
//!
//! An open buffer keeps its text when the file changes and is marked
//! `[STALE]`, which protects edits. A review needs the opposite: a read-only
//! copy that follows the file while an agent writes it. This is separate from
//! [`file_monitor`](crate::file_monitor) because its rules are stricter. A
//! review opens paths that nobody typed, so a path that is a link or leads out
//! of the repository is never read, and neither is a file too large to compare.
//!
//! One file is watched at a time. Reading happens on a worker thread, which
//! starts with the first file.

use std::{
    ffi::OsString,
    fs, io,
    io::Read as _,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use notify::{RecursiveMode, Watcher as _};
use tokio::sync::Notify;

const DEBOUNCE: Duration = Duration::from_millis(150);
/// The longest a change waits for the writing to pause, so a file that is
/// written without a pause still shows progress.
const LONGEST_DELAY: Duration = Duration::from_secs(1);
/// Covers lost notifications, and a directory that doesn't exist yet.
const RECONCILE_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewContent {
    Text(Arc<str>),
    /// Nothing is there, as for a deleted file.
    Absent,
    Binary,
    TooLarge,
    /// A link, a directory or another special file, or a path that a link
    /// leads out of the repository.
    NotAFile,
    Unreadable(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewTarget {
    /// The working tree's root.
    pub root: PathBuf,
    /// Relative to the root.
    pub path: PathBuf,
    /// The most bytes to read.
    pub limit: usize,
}

/// Reads a file of the working tree without following links.
pub fn read_review_file(target: &ReviewTarget) -> ReviewContent {
    let path = target.root.join(&target.path);
    let unreadable = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ReviewContent::Absent,
        _ => ReviewContent::Unreadable(error.to_string()),
    };
    if let Err(refused) = check(target, &path) {
        return refused;
    }
    let mut file = match crate::path_safety::open_regular_file(&path, false) {
        Ok(file) => file,
        Err(error) => return unreadable(error),
    };
    // Opening follows links, and the path may have become one since it was
    // checked.
    if let Err(refused) = check(target, &path) {
        return refused;
    }
    let mut content = Vec::new();
    if let Err(error) = (&mut file)
        .take(target.limit as u64 + 1)
        .read_to_end(&mut content)
    {
        return unreadable(error);
    }
    if content.len() > target.limit {
        return ReviewContent::TooLarge;
    }
    if crate::external_open::is_binary(&content, true) {
        return ReviewContent::Binary;
    }
    match String::from_utf8(content) {
        Ok(text) => ReviewContent::Text(text.into()),
        Err(_) => ReviewContent::Binary,
    }
}

fn check(target: &ReviewTarget, path: &Path) -> Result<(), ReviewContent> {
    let metadata = fs::symlink_metadata(path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ReviewContent::Absent,
        _ => ReviewContent::Unreadable(error.to_string()),
    })?;
    if !metadata.file_type().is_file()
        || crate::path_safety::ensure_within_root(&target.root, path).is_err()
    {
        return Err(ReviewContent::NotAFile);
    }
    if metadata.len() > target.limit as u64 {
        return Err(ReviewContent::TooLarge);
    }
    Ok(())
}

enum Message {
    Watch(u64, Option<ReviewTarget>),
    /// Follow nothing, and say when the directory is no longer watched.
    Release(mpsc::SyncSender<()>),
    Changed,
    Stop,
}

/// The longest that [`ReviewFileWatch::release`] waits for the worker, which
/// may be reading a file at that moment.
const RELEASE_WAIT: Duration = Duration::from_millis(500);

/// The worker's two ends: what it is told, and what it read, with the
/// generation of the request it answers.
type Worker = (Sender<Message>, Receiver<(u64, ReviewContent)>);

/// Follows one file. A caller learns through the shared `wake` that
/// [`take`](Self::take) has something.
pub struct ReviewFileWatch {
    wake: Arc<Notify>,
    worker: Option<Worker>,
    generation: u64,
    target: Option<ReviewTarget>,
}

impl ReviewFileWatch {
    pub fn new(wake: Arc<Notify>) -> Self {
        Self {
            wake,
            worker: None,
            generation: 0,
            target: None,
        }
    }

    pub fn target(&self) -> Option<&ReviewTarget> {
        self.target.as_ref()
    }

    /// Follows another file, or none. The content arrives like every later
    /// change, and nothing about the file before it arrives any more.
    pub fn watch(&mut self, target: Option<ReviewTarget>) {
        if self.target == target {
            return;
        }
        self.generation += 1;
        self.target = target.clone();
        if self.worker.is_none() {
            if target.is_none() {
                return;
            }
            self.worker = Some(spawn(Arc::clone(&self.wake)));
        }
        if let Some((messages, _)) = &self.worker {
            let _ = messages.send(Message::Watch(self.generation, target));
        }
    }

    /// Follows no file, and returns when the worker has dropped the watcher
    /// of the directory, so that the directory can be removed. The watcher
    /// closes its handle on a thread of its own, a moment after it is
    /// dropped. The wait has a limit, and a worker that takes longer drops
    /// the watcher a little later.
    pub fn release(&mut self) {
        self.generation += 1;
        self.target = None;
        let Some((messages, _)) = &self.worker else {
            return;
        };
        let (done, released) = mpsc::sync_channel(1);
        if messages.send(Message::Release(done)).is_ok() {
            let _ = released.recv_timeout(RELEASE_WAIT);
        }
    }

    /// The newest content of the watched file, if it changed.
    pub fn take(&mut self) -> Option<ReviewContent> {
        let (_, results) = self.worker.as_ref()?;
        let mut newest = None;
        while let Ok((generation, content)) = results.try_recv() {
            if generation == self.generation && self.target.is_some() {
                newest = Some(content);
            }
        }
        newest
    }
}

impl Drop for ReviewFileWatch {
    fn drop(&mut self) {
        // The watcher holds a sender too, so closing ours ends nothing.
        if let Some((messages, _)) = &self.worker {
            let _ = messages.send(Message::Stop);
        }
    }
}

fn spawn(wake: Arc<Notify>) -> Worker {
    let (messages, receiver) = mpsc::channel();
    let (sender, results) = mpsc::channel();
    let own = messages.clone();
    thread::Builder::new()
        .name("runyte-review-file".to_owned())
        .spawn(move || run_worker(own, receiver, sender, wake))
        .expect("review file thread must start");
    (messages, results)
}

/// What the worker knows of the file it follows.
struct Followed {
    generation: u64,
    target: ReviewTarget,
    /// The length and time at the last read, compared before reading again.
    seen: Option<(u64, Option<SystemTime>)>,
    sent: Option<ReviewContent>,
    /// The file just became shorter or went away, and is being read again.
    settling: bool,
    due: Option<Instant>,
    /// When the oldest change that wasn't read yet was noticed.
    changed: Option<Instant>,
    _watcher: Option<notify::RecommendedWatcher>,
}

impl Followed {
    fn new(generation: u64, target: ReviewTarget, messages: &Sender<Message>) -> Self {
        Self {
            generation,
            _watcher: watch_directory(&target, messages),
            target,
            seen: None,
            sent: None,
            settling: false,
            due: Some(Instant::now()),
            changed: None,
        }
    }

    fn note_change(&mut self, now: Instant) {
        let latest = *self.changed.get_or_insert(now) + LONGEST_DELAY;
        self.due = Some((now + DEBOUNCE).min(latest));
    }

    fn inspect(&self) -> Option<(u64, Option<SystemTime>)> {
        let metadata = fs::symlink_metadata(self.target.root.join(&self.target.path)).ok()?;
        Some((metadata.len(), metadata.modified().ok()))
    }

    /// Reads the file, and returns what should be shown now.
    fn read(&mut self) -> Option<ReviewContent> {
        self.due = None;
        self.changed = None;
        self.seen = self.inspect();
        let content = read_review_file(&self.target);
        if self.sent.as_ref() == Some(&content) {
            self.settling = false;
            return None;
        }
        // Many programs empty a file and then write it, or replace it. Showing
        // the moment in between would lose the reader's place.
        if !self.settling && is_shorter(self.sent.as_ref(), &content) {
            self.settling = true;
            self.due = Some(Instant::now() + DEBOUNCE);
            return None;
        }
        self.settling = false;
        self.sent = Some(content.clone());
        Some(content)
    }
}

fn is_shorter(old: Option<&ReviewContent>, new: &ReviewContent) -> bool {
    match (old, new) {
        (Some(ReviewContent::Text(old)), ReviewContent::Text(new)) => new.len() < old.len(),
        (Some(_), ReviewContent::Absent | ReviewContent::Unreadable(_)) => true,
        _ => false,
    }
}

fn run_worker(
    own: Sender<Message>,
    messages: Receiver<Message>,
    results: Sender<(u64, ReviewContent)>,
    wake: Arc<Notify>,
) {
    let mut followed = None::<Followed>;
    loop {
        let wait = match &followed {
            None => Duration::MAX,
            Some(file) => file.due.map_or(RECONCILE_INTERVAL, |due| {
                due.saturating_duration_since(Instant::now())
            }),
        };
        let message = if wait == Duration::MAX {
            messages.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            messages.recv_timeout(wait)
        };
        match message {
            Ok(Message::Watch(generation, target)) => {
                followed = target.map(|target| Followed::new(generation, target, &own));
                continue;
            }
            Ok(Message::Release(done)) => {
                // A dropped watcher closes its handle on the directory, on
                // a thread of its own.
                followed = None;
                let _ = done.send(());
                continue;
            }
            Ok(Message::Changed) => {
                if let Some(file) = &mut followed {
                    file.note_change(Instant::now());
                }
                // A due read must not wait behind further notifications.
                if followed
                    .as_ref()
                    .and_then(|file| file.due)
                    .is_none_or(|due| due > Instant::now())
                {
                    continue;
                }
            }
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let Some(file) = &mut followed else {
            continue;
        };
        if file.due.is_none() && file.inspect() == file.seen {
            continue;
        }
        if let Some(content) = file.read() {
            if results.send((file.generation, content)).is_err() {
                return;
            }
            wake.notify_one();
        }
    }
}

/// Watches the directory holding the file, where a replacement appears too.
fn watch_directory(
    target: &ReviewTarget,
    messages: &Sender<Message>,
) -> Option<notify::RecommendedWatcher> {
    let path = target.root.join(&target.path);
    let directory = path.parent()?.to_path_buf();
    let name: OsString = path.file_name()?.to_owned();
    let messages = messages.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let concerns = match &event {
            Err(_) => true,
            Ok(event) => {
                !event.kind.is_access()
                    && (event.paths.is_empty()
                        || event
                            .paths
                            .iter()
                            .any(|path| path.file_name() == Some(&name)))
            }
        };
        if concerns {
            let _ = messages.send(Message::Changed);
        }
    })
    .ok()?;
    watcher
        .watch(&directory, RecursiveMode::NonRecursive)
        .ok()?;
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!(
                "runyte-review-file-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(root.join("tree/directory")).unwrap();
            Self(root)
        }

        fn write(&self, path: &str, content: impl AsRef<[u8]>) {
            fs::write(self.0.join("tree").join(path), content).unwrap();
        }

        fn target(&self, path: &str) -> ReviewTarget {
            ReviewTarget {
                root: self.0.join("tree"),
                path: path.into(),
                limit: 16,
            }
        }

        fn read(&self, path: &str) -> ReviewContent {
            read_review_file(&self.target(path))
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn text(text: &str) -> ReviewContent {
        ReviewContent::Text(text.into())
    }

    /// The next content, or `None` when none comes for a while.
    fn next(watch: &mut ReviewFileWatch, wait: Duration) -> Option<ReviewContent> {
        let end = Instant::now() + wait;
        while Instant::now() < end {
            if let Some(content) = watch.take() {
                return Some(content);
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    }

    const SOON: Duration = Duration::from_secs(20);

    #[test]
    fn a_released_watch_lets_go_of_its_directory() {
        let fixture = Fixture::new();
        fixture.write("directory/text", "one");
        let mut watch = ReviewFileWatch::new(Arc::default());
        // Releasing a watch that follows nothing waits for nothing.
        watch.release();
        watch.watch(Some(fixture.target("directory/text")));
        assert_eq!(next(&mut watch, SOON), Some(text("one")));

        watch.release();
        assert_eq!(watch.target(), None);
        // The directory can go, and nothing more is said about its file.
        fs::remove_dir_all(fixture.0.join("tree")).unwrap();
        let end = Instant::now() + SOON;
        while fixture.0.join("tree").exists() {
            assert!(Instant::now() < end, "the directory is still there");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(next(&mut watch, Duration::from_millis(300)), None);

        // The watch follows another file afterwards.
        fs::create_dir_all(fixture.0.join("tree")).unwrap();
        fixture.write("text", "two");
        watch.watch(Some(fixture.target("text")));
        assert_eq!(next(&mut watch, SOON), Some(text("two")));
    }

    #[test]
    fn only_bounded_text_files_of_the_tree_are_read() {
        let fixture = Fixture::new();
        fixture.write("text", "sixteen bytes ab");
        fixture.write("long", "seventeen bytes a");
        fixture.write("binary", b"a\0b");
        fixture.write("latin", b"caf\xe9");
        fs::write(fixture.0.join("secret"), "secret").unwrap();
        assert_eq!(fixture.read("text"), text("sixteen bytes ab"));
        assert_eq!(fixture.read("long"), ReviewContent::TooLarge);
        assert_eq!(fixture.read("binary"), ReviewContent::Binary);
        assert_eq!(fixture.read("latin"), ReviewContent::Binary);
        assert_eq!(fixture.read("missing"), ReviewContent::Absent);
        assert_eq!(fixture.read("directory"), ReviewContent::NotAFile);
        assert_eq!(fixture.read("../secret"), ReviewContent::NotAFile);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        let tree = fixture.0.join("tree");
        fs::create_dir(fixture.0.join("outside")).unwrap();
        fs::write(fixture.0.join("outside/secret"), "secret").unwrap();
        fixture.write("text", "text");
        symlink("text", tree.join("inside")).unwrap();
        symlink(fixture.0.join("outside/secret"), tree.join("link")).unwrap();
        symlink(fixture.0.join("outside"), tree.join("linked")).unwrap();
        for path in ["inside", "link", "linked/secret"] {
            assert_eq!(fixture.read(path), ReviewContent::NotAFile, "{path}");
        }
    }

    #[test]
    fn changes_arrive_and_the_same_content_does_not() {
        let fixture = Fixture::new();
        fixture.write("file", "one");
        let mut watch = ReviewFileWatch::new(Arc::default());
        assert_eq!(watch.take(), None);
        watch.watch(Some(fixture.target("file")));
        assert_eq!(next(&mut watch, SOON), Some(text("one")));
        fixture.write("file", "two and more");
        assert_eq!(next(&mut watch, SOON), Some(text("two and more")));
        fixture.write("file", "two and more");
        assert_eq!(next(&mut watch, DEBOUNCE * 4), None);
        fs::remove_file(fixture.0.join("tree/file")).unwrap();
        assert_eq!(next(&mut watch, SOON), Some(ReviewContent::Absent));
        fixture.write("file", "again");
        assert_eq!(next(&mut watch, SOON), Some(text("again")));
    }

    #[test]
    fn another_file_replaces_the_one_before() {
        let fixture = Fixture::new();
        fixture.write("one", "one");
        fixture.write("two", "two");
        let mut watch = ReviewFileWatch::new(Arc::default());
        watch.watch(Some(fixture.target("one")));
        watch.watch(Some(fixture.target("two")));
        assert_eq!(next(&mut watch, SOON), Some(text("two")));
        fixture.write("one", "changed");
        assert_eq!(next(&mut watch, DEBOUNCE * 4), None);
        watch.watch(None);
        fixture.write("two", "changed");
        assert_eq!(next(&mut watch, DEBOUNCE * 4), None);
    }

    #[test]
    fn writing_without_a_pause_delays_a_read_only_so_long() {
        let fixture = Fixture::new();
        fixture.write("file", "text");
        let (messages, _receiver) = mpsc::channel();
        let mut file = Followed::new(1, fixture.target("file"), &messages);
        file.read();
        let start = Instant::now();
        for step in 0..40 {
            file.note_change(start + DEBOUNCE / 3 * step);
        }
        assert_eq!(file.due, Some(start + LONGEST_DELAY));
        file.read();
        file.note_change(start);
        assert_eq!(file.due, Some(start + DEBOUNCE));
    }

    #[test]
    fn a_shorter_file_is_shown_only_when_it_stays_short() {
        let fixture = Fixture::new();
        fixture.write("file", "a long text");
        let (messages, _receiver) = mpsc::channel();
        let mut file = Followed::new(1, fixture.target("file"), &messages);
        assert_eq!(file.read(), Some(text("a long text")));

        // Emptied and written again: the moment in between is not shown.
        fixture.write("file", "");
        assert_eq!(file.read(), None);
        assert!(file.due.is_some());
        fixture.write("file", "a longer text");
        assert_eq!(file.read(), Some(text("a longer text")));

        // Really emptied: the second read shows it.
        fixture.write("file", "");
        assert_eq!(file.read(), None);
        assert_eq!(file.read(), Some(text("")));
        assert!(file.due.is_none());

        // Emptied and restored: there is nothing new to show.
        fixture.write("file", "a text");
        assert_eq!(file.read(), Some(text("a text")));
        fixture.write("file", "");
        assert_eq!(file.read(), None);
        fixture.write("file", "a text");
        assert_eq!(file.read(), None);
        assert!(!file.settling && file.due.is_none());
    }
}
