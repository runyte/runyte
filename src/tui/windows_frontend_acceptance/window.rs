// SPDX-License-Identifier: MPL-2.0
//! A desktop window as the frontend of a real native host.
//!
//! The window is a scripted double: it records what the client draws into it
//! and plays back the input a person would type. Everything behind it is real:
//! the host process, its pipe, and the client loop that a window shares with
//! the console.
//!
//! The double also stands in for the part of a window that shows media. It
//! counts the pages of a PDF it is asked to show, turns a page, reports its
//! viewport and closes a preview, and it records the view requests the host
//! sends it. What the pixels look like is the window's own affair and is not
//! checked here.

use super::*;
use crate::{
    app::App,
    cli::window::{WindowEvents, WindowFrontend, WindowSurface},
    clipboard::SystemClipboard,
    input::InputEvent,
    key_hints::KeyHintState,
    media::{ViewAction, ViewRequest},
    protocol::encode_path,
    snapshot::MediaSnapshot,
    ui::TerminalColorDepth,
    workspace::{FrameId, HostFrame, WorkspaceHost},
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use std::{
    collections::VecDeque,
    future::Future,
    io,
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicU64, AtomicUsize},
    },
};

const WINDOW_PARENT: &str = "cli::windows_frontend_acceptance::window::window_parent_fixture";
const TYPED: &str = "typed in a window";
/// The serial the scripted window asks the host to answer.
const BARRIER: u64 = 7;
const PDF: &str = "paper.pdf";
const IMAGE: &str = "photo.png";
/// The pages the scripted window finds in the PDF.
const PAGES: usize = 3;
/// What a console shows in place of a media pane.
const CONSOLE_MEDIA: &str = "Media viewing needs the Runyte window";

/// What the last frame drawn into the window showed.
#[derive(Clone, Default)]
struct Shown {
    /// The media pane, if a pane shows an image or a PDF.
    media: Option<(usize, MediaSnapshot)>,
    /// The pane with a document preview and the capture it shows.
    preview: Option<(usize, u64)>,
}

impl Shown {
    fn media_named(&self, name: &str) -> Option<&MediaSnapshot> {
        self.media
            .as_ref()
            .map(|(_, media)| media)
            .filter(|media| media.path.file_name().is_some_and(|file| file == name))
    }
}

/// The last request the host sent for `name`, as a zoom key produces.
fn zoom_request(name: &str) -> Option<ViewRequest> {
    RECORDED
        .actions
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|request| request.path.file_name().is_some_and(|file| file == name))
        .filter(|request| request.action == ViewAction::ZoomIn)
        .cloned()
}

/// What the client did to the window, shared by its surface and its events.
#[derive(Default)]
struct Recorded {
    attachments: AtomicUsize,
    drawn: AtomicUsize,
    last_drawn: Mutex<Option<FrameId>>,
    shown: Mutex<Shown>,
    /// View requests the host sent, with the frame each one named.
    actions: Mutex<Vec<ViewRequest>>,
    /// What the window did in its media and preview panes and has yet to say.
    outgoing: Mutex<Vec<ClientRequest>>,
    /// Which of the fixture's two window attachments is running.
    second_window: AtomicBool,
    resized: Mutex<Option<(u16, u16)>>,
    barrier_asked: AtomicBool,
    barrier_answered: AtomicU64,
    close_requested: AtomicBool,
    close_taken: AtomicBool,
}

static RECORDED: std::sync::LazyLock<Recorded> = std::sync::LazyLock::new(Recorded::default);

struct ScriptedWindow;
static WINDOW: ScriptedWindow = ScriptedWindow;

impl WindowFrontend for ScriptedWindow {
    fn acknowledge_input_barrier(&self, serial: u64) {
        RECORDED.barrier_answered.store(serial, Ordering::Release);
    }
    fn launch(
        &self,
        _: Box<dyn FnOnce() -> anyhow::Result<()> + Send>,
        _: usize,
    ) -> anyhow::Result<()> {
        unreachable!("the fixture runs the client directly")
    }
    fn system_clipboard(&self) -> Option<Box<dyn SystemClipboard>> {
        None
    }
    fn surface(&self) -> io::Result<Box<dyn WindowSurface>> {
        Ok(Box::new(ScriptedSurface))
    }
    fn events(&self) -> Box<dyn WindowEvents> {
        Box::new(ScriptedEvents::new())
    }
    fn dimensions(&self) -> (u16, u16) {
        (100, 30)
    }
    fn take_close_request(&self) -> bool {
        let requested = RECORDED.close_requested.swap(false, Ordering::AcqRel);
        if requested {
            RECORDED.close_taken.store(true, Ordering::Release);
        }
        requested
    }
    fn begin_attachment(&self) {
        RECORDED.attachments.fetch_add(1, Ordering::AcqRel);
        // Nothing a previous session drew is on screen any more.
        *RECORDED.last_drawn.lock().unwrap() = None;
        *RECORDED.shown.lock().unwrap() = Shown::default();
        RECORDED.outgoing.lock().unwrap().clear();
    }
    fn update_media(&self, _: &mut App) {}
    fn update_media_views(&self, _: &mut App) {}
    fn capture_media(&self, _: &HostFrame, _: &mut App, _: &KeyHintState) {}
    fn render_frame(
        &self,
        _: &mut ratatui::Frame<'_>,
        _: &App,
        _: &HostFrame,
        _: TerminalColorDepth,
    ) {
    }
    fn attached_media_requests(&self, frame: &HostFrame) -> Vec<ClientRequest> {
        let mut requests = std::mem::take(&mut *RECORDED.outgoing.lock().unwrap());
        // A window counts the pages of each PDF it shows and says so until
        // the session agrees.
        for media in frame
            .editor
            .panes
            .iter()
            .filter_map(|pane| pane.media.as_ref())
        {
            if crate::media::is_pdf(&media.path) && media.pages != PAGES {
                requests.push(ClientRequest::MediaPages {
                    path: encode_path(&media.path),
                    pages: PAGES,
                });
            }
        }
        requests
    }
    fn receive_media_action(&self, _: FrameId, request: ViewRequest) {
        RECORDED.actions.lock().unwrap().push(request);
    }
}

struct ScriptedSurface;

impl WindowSurface for ScriptedSurface {
    fn resize(&mut self, area: ratatui::layout::Rect) -> io::Result<()> {
        *RECORDED.resized.lock().unwrap() = Some((area.width, area.height));
        Ok(())
    }
    fn draw(&mut self, _: &mut dyn FnMut(&mut ratatui::Frame<'_>)) -> io::Result<()> {
        unreachable!("an attached client draws host frames only")
    }
    fn draw_host_frame(&mut self, snapshot: &HostFrame, _: TerminalColorDepth) -> io::Result<()> {
        let panes = &snapshot.editor.panes;
        *RECORDED.shown.lock().unwrap() = Shown {
            media: panes
                .iter()
                .find_map(|pane| Some((pane.pane_id, pane.media.clone()?))),
            preview: panes
                .iter()
                .find_map(|pane| Some((pane.pane_id, pane.preview.as_ref()?.generation))),
        };
        *RECORDED.last_drawn.lock().unwrap() = Some(snapshot.id);
        RECORDED.drawn.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
}

/// One step of what the person at the window does, or of what the window
/// does on its own.
enum Step {
    /// The window has shown a frame.
    Presented,
    Key(KeyCode),
    /// The save is on disk and the frame asked for after it has arrived.
    Saved,
    /// The window shows a frame this holds for.
    Shows(fn(&Shown) -> bool),
    /// The window did something in a media or preview pane, to tell the host.
    Window(fn(&Shown) -> ClientRequest),
    /// The host asked the window to zoom the named file.
    Zoomed(&'static str),
    /// The person closes the window.
    Close,
}

fn typed(text: &str) -> impl Iterator<Item = Step> + '_ {
    text.chars()
        .map(|character| Step::Key(KeyCode::Char(character)))
}

fn command(text: &str) -> impl Iterator<Item = Step> + '_ {
    std::iter::once(Step::Key(KeyCode::Char(':')))
        .chain(typed(text))
        .chain([Step::Key(KeyCode::Enter)])
}

/// The first window edits and saves, opens and closes a preview, reads a PDF
/// and leaves an image on screen.
fn first_window() -> VecDeque<Step> {
    let mut steps = VecDeque::from([Step::Presented, Step::Key(KeyCode::Char('i'))]);
    steps.extend(typed(TYPED));
    steps.push_back(Step::Key(KeyCode::Esc));
    steps.extend(command("w"));
    steps.push_back(Step::Saved);

    steps.extend(command("preview"));
    steps.push_back(Step::Shows(|shown| shown.preview.is_some()));
    steps.push_back(Step::Window(|shown| {
        let (pane, generation) = shown.preview.unwrap();
        ClientRequest::DismissDocumentPreview { pane, generation }
    }));
    steps.push_back(Step::Shows(|shown| shown.preview.is_none()));

    steps.extend(command(&format!("open {PDF}")));
    // Showing the PDF is what lets the window count its pages.
    steps.push_back(Step::Shows(|shown| shown.media_named(PDF).is_some()));
    steps.push_back(Step::Shows(|shown| {
        shown
            .media_named(PDF)
            .is_some_and(|media| media.pages == PAGES && media.page == 1)
    }));
    // The wheel turns a page.
    steps.push_back(Step::Window(|shown| {
        let (pane, media) = shown.media.as_ref().unwrap();
        ClientRequest::MediaNavigate {
            pane: *pane,
            path: encode_path(&media.path),
            delta: 1,
        }
    }));
    steps.push_back(Step::Shows(|shown| {
        shown.media_named(PDF).is_some_and(|media| media.page == 2)
    }));
    // A key zooms: the editor asks the window, which reports the new view.
    steps.push_back(Step::Key(KeyCode::Char('+')));
    steps.push_back(Step::Zoomed(PDF));
    steps.push_back(Step::Window(|_| {
        let request = zoom_request(PDF).unwrap();
        ClientRequest::MediaView {
            pane: request.pane,
            path: encode_path(&request.path),
            page: request.page,
            revision: request.revision,
            zoom: 1.25,
            actual_zoom: Some(1.25),
            selected: false,
        }
    }));

    steps.extend(command(&format!("open {IMAGE}")));
    steps.push_back(Step::Shows(|shown| shown.media_named(IMAGE).is_some()));
    steps.push_back(Step::Close);
    steps
}

/// The second window finds the image a console could not show and zooms it.
fn second_window() -> VecDeque<Step> {
    VecDeque::from([
        Step::Shows(|shown| shown.media_named(IMAGE).is_some()),
        Step::Key(KeyCode::Char('+')),
        Step::Zoomed(IMAGE),
        Step::Close,
    ])
}

struct ScriptedEvents {
    steps: VecDeque<Step>,
    acknowledgement: bool,
    /// The last key delivered is one the window wants a frame after.
    barrier: bool,
    saved: PathBuf,
}

impl ScriptedEvents {
    fn new() -> Self {
        let steps = if RECORDED.second_window.load(Ordering::Acquire) {
            second_window()
        } else {
            first_window()
        };
        Self {
            steps,
            acknowledgement: false,
            barrier: false,
            saved: root().join("project/note.txt"),
        }
    }

    /// The client's loop drops this future whenever the host speaks first and
    /// asks again, as it does with a real window. A step is therefore taken
    /// only at the moment its event is returned, never before a wait.
    async fn advance(&mut self) -> Option<io::Result<Event>> {
        self.acknowledgement = false;
        self.barrier = false;
        loop {
            let reached = match self.steps.front() {
                Some(Step::Key(code)) => {
                    let code = *code;
                    self.steps.pop_front();
                    self.barrier = code == KeyCode::Enter;
                    return Some(Ok(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
                }
                Some(Step::Close) => {
                    self.steps.pop_front();
                    RECORDED.close_requested.store(true, Ordering::Release);
                    return Some(Ok(Event::FocusGained));
                }
                Some(Step::Presented) => RECORDED.last_drawn.lock().unwrap().is_some(),
                Some(Step::Saved) => {
                    RECORDED.barrier_answered.load(Ordering::Acquire) == BARRIER
                        && fs::read_to_string(&self.saved).is_ok_and(|text| text.contains(TYPED))
                }
                Some(Step::Shows(holds)) => holds(&RECORDED.shown.lock().unwrap()),
                Some(Step::Zoomed(name)) => zoom_request(name).is_some(),
                Some(Step::Window(act)) => {
                    let request = act(&RECORDED.shown.lock().unwrap());
                    RECORDED.outgoing.lock().unwrap().push(request);
                    true
                }
                // A window that asked to close delivers nothing more; the
                // host's answer to the detach ends the attachment.
                None => std::future::pending().await,
            };
            if reached {
                // The window says that it presented what it was sent, which
                // is also when the client collects what the window did.
                self.steps.pop_front();
                self.acknowledgement = true;
                return Some(Ok(Event::FocusGained));
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

impl WindowEvents for ScriptedEvents {
    fn input_barrier(&self) -> u64 {
        if self.barrier {
            RECORDED.barrier_asked.store(true, Ordering::Release);
            BARRIER
        } else {
            0
        }
    }
    fn next(&mut self) -> Pin<Box<dyn Future<Output = Option<io::Result<Event>>> + '_>> {
        Box::pin(self.advance())
    }
    fn defer_frame(&mut self, _: bool, _: &mut bool) -> bool {
        false
    }
    fn presented_frame(&self, _: Option<FrameId>) -> Option<FrameId> {
        *RECORDED.last_drawn.lock().unwrap()
    }
    fn is_presentation_acknowledgement(&self) -> bool {
        self.acknowledgement
    }
    fn accepts_input(&self, _: &WorkspaceHost, _: &InputEvent, _: bool) -> bool {
        true
    }
}

/// A window attaches to a running host, edits and saves through it, shows a
/// preview, a PDF and an image, and detaches when it is closed, leaving the
/// host running. A console attached next gets the terminal's view of the
/// image, and a second window shows it again.
#[test]
fn window_frontend_edits_through_a_native_host_and_detaches_on_close() {
    let root = TestRuntimeRoot::new("native-window-frontend").unwrap();
    // Closing this job ends the fixture and its host even if the fixture
    // reaches its deadline and cannot run its own cleanup.
    let raw_job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    assert!(!raw_job.is_null(), "{}", io::Error::last_os_error());
    let job = unsafe { OwnedHandle::from_raw_handle(raw_job) };
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    assert_ne!(
        unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        },
        0,
        "{}",
        io::Error::last_os_error()
    );
    let log = fs::File::create(root.join("fixture.log")).unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", WINDOW_PARENT, "--ignored", "--nocapture"])
        .env(ROOT_ENV, root.path())
        .envs(crate::test_support::state_environment(Path::new(
            &(root.join("config")),
        )))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("RUNYTE_CONTEXT_HOME", root.join("context"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("RUNYTE_ALL_HOSTS_DIR", root.join("inventory"))
        .env_remove("XDG_RUNTIME_DIR")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();
    let mut child = OwnedChild(child);
    assert_ne!(
        unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.0.as_raw_handle()) },
        0,
        "{}",
        io::Error::last_os_error()
    );
    fs::write(root.join("fixture-admitted"), b"ready").unwrap();
    let status = await_child(&mut child, Instant::now() + Duration::from_secs(120));
    let log = fs::read_to_string(root.join("fixture.log")).unwrap();
    assert!(status.success(), "{log}");
    crate::cli::assert_one_test_passed(&log);
}

#[test]
#[ignore = "reexecuted with private storage, an owned native host and no console"]
fn window_parent_fixture() {
    let root = root();
    let deadline = Instant::now() + TIMEOUT;
    while !root.join("fixture-admitted").exists() {
        assert!(
            Instant::now() < deadline,
            "fixture was not admitted to its job"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let project = root.join("project");
    fs::create_dir(&project).unwrap();
    fs::create_dir_all(root.join("config")).unwrap();
    fs::write(root.join("config/config.yaml"), "lsp:\n  enable: false\n").unwrap();
    let file = project.join("note.txt");
    fs::write(&file, "original\n").unwrap();
    // Media is recognised by name. The scripted window renders nothing, so
    // the content of these files is never decoded.
    fs::write(project.join(PDF), b"%PDF fixture").unwrap();
    fs::write(project.join(IMAGE), b"\x89PNG fixture").unwrap();

    let host_log = fs::File::create(root.join("host.log")).unwrap();
    let host = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", HOST, "--ignored", "--nocapture"])
        .current_dir(&project)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(host_log.try_clone().unwrap())
        .stderr(host_log)
        .spawn()
        .unwrap();
    let mut host = OwnedChild(host);
    let deadline = Instant::now() + TIMEOUT;
    while !ready_record(&root).exists() {
        assert!(
            host.0.try_wait().unwrap().is_none(),
            "host exited before publication: {}",
            fs::read_to_string(root.join("host.log")).unwrap()
        );
        assert!(
            Instant::now() < deadline,
            "host did not publish: {}",
            fs::read_to_string(root.join("host.log")).unwrap()
        );
        thread::sleep(Duration::from_millis(15));
    }
    let metadata = read_metadata(&root);
    metadata.validate().unwrap();

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut termination = TerminationSignals::new().unwrap();
    // This process has no console: a window attachment must not need one.
    let mut attach_window = || {
        runtime
            .block_on(async {
                tokio::time::timeout(
                    TIMEOUT,
                    windows_frontend::attach_exact_to_window(&metadata, &mut termination, &WINDOW),
                )
                .await
                .unwrap_or_else(|_| {
                    let shown = RECORDED.shown.lock().unwrap().clone();
                    panic!(
                        "the window attachment did not end: {} frames drawn, barrier asked {}, \
                         close taken {}, file {:?}, media {:?}, preview {:?}, requests {:?}",
                        RECORDED.drawn.load(Ordering::Acquire),
                        RECORDED.barrier_asked.load(Ordering::Acquire),
                        RECORDED.close_taken.load(Ordering::Acquire),
                        fs::read_to_string(&file),
                        shown.media,
                        shown.preview,
                        RECORDED.actions.lock().unwrap()
                    )
                })
            })
            .unwrap()
    };
    attach_window();

    assert_eq!(
        fs::read_to_string(&file).unwrap().replace("\r\n", "\n"),
        format!("{TYPED}original\n")
    );
    assert_eq!(RECORDED.attachments.load(Ordering::Acquire), 1);
    // The zoom key reached the window as a request for the page it showed.
    let zoom = zoom_request(PDF).expect("the window was asked to zoom the PDF");
    assert_eq!(zoom.page, 2);
    assert!(RECORDED.close_taken.swap(false, Ordering::AcqRel));

    // The session outlives the window. A console attached to it has no pane
    // for the image and says what would show it.
    let mut console = Console::spawn(&project, FRONTEND, 100);
    console.until_screen(CONSOLE_MEDIA);
    console.detach();
    console.exit("FRONTEND_DONE");

    // A window attached after the console shows the image again, and the
    // editor asks it to zoom as it asked the first one.
    RECORDED.actions.lock().unwrap().clear();
    RECORDED.second_window.store(true, Ordering::Release);
    attach_window();
    assert_eq!(RECORDED.attachments.load(Ordering::Acquire), 2);
    assert!(zoom_request(IMAGE).is_some());
    assert_eq!(*RECORDED.resized.lock().unwrap(), Some((100, 30)));
    assert!(RECORDED.drawn.load(Ordering::Acquire) >= 2);
    assert!(RECORDED.barrier_asked.load(Ordering::Acquire));
    assert_eq!(RECORDED.barrier_answered.load(Ordering::Acquire), BARRIER);
    assert!(RECORDED.close_taken.load(Ordering::Acquire));
    // Closing a window detaches it. The session it showed keeps running.
    assert!(
        host.0.try_wait().unwrap().is_none(),
        "closing the window stopped the host: {}",
        fs::read_to_string(root.join("host.log")).unwrap()
    );
    let stopped = runtime.block_on(shutdown_host(&metadata)).unwrap();
    runtime.block_on(await_host_stopped(&stopped)).unwrap();
}
