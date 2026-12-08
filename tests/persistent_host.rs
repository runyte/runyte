// SPDX-License-Identifier: MPL-2.0
#![cfg(unix)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use runyte::{
    app::FrameGeometry,
    input::{InputEvent, KeyCode, KeyStroke, Modifiers},
    layout::Rect,
    protocol::{HostFrame, SnapshotRow},
    test_support::TestRuntimeRoot,
    workspace::ABBREVIATED_WORKSPACE_ID,
    workspace::lifecycle::{HostStartup, start_detached_host},
    workspace::transport::{ClientRequest, HostResponse, LocalClient, LocalEndpoint, LocalServer},
};

/// A private runtime, cache, and host catalog for the processes owned by one
/// test. Endpoint keys separate project sockets, but session names and catalog
/// publication also take locks below these shared roots, so concurrently
/// running tests must not share them.
struct TestSandbox {
    runtime: TestRuntimeRoot,
    cache: PathBuf,
}

impl TestSandbox {
    fn new() -> Self {
        let runtime = TestRuntimeRoot::new("persist").unwrap();
        let cache = runtime.create_private_dir("cache").unwrap();
        fs::create_dir_all(cache.join("runyte")).unwrap();
        fs::write(cache.join("runyte/config.yaml"), "lsp:\n  enable: false\n").unwrap();
        Self { runtime, cache }
    }

    fn runtime_dir(&self) -> &Path {
        self.runtime.path()
    }

    fn cache_dir(&self) -> &Path {
        &self.cache
    }

    fn runyte(&self, executable: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(executable);
        // Attach to the fixture's workspace, independently of the terminal
        // from which cargo was launched.
        command
            .env_remove(runyte::workspace::parent::ENVIRONMENT)
            .envs(runyte::test_support::state_environment(
                std::path::Path::new(&(self.cache_dir())),
            ))
            .env("XDG_CONFIG_HOME", self.cache_dir())
            .env(
                "RUNYTE_ALL_HOSTS_DIR",
                self.runtime.join("runyte/all-hosts"),
            )
            .env("RUNYTE_TEST_SUPERVISOR_PID", std::process::id().to_string());
        command
    }

    fn bundled_runyte(&self) -> Command {
        self.runyte(Path::new(env!("CARGO_BIN_EXE_runyte")))
    }

    fn host_startup(
        &self,
        executable: impl Into<PathBuf>,
        description: &'static str,
    ) -> HostStartup {
        HostStartup::new(executable, description)
            .with_envs(runyte::test_support::state_environment(
                std::path::Path::new(&(self.cache_dir())),
            ))
            .with_env("XDG_CONFIG_HOME", self.cache_dir())
            .with_env("XDG_RUNTIME_DIR", self.runtime_dir())
            .with_env(
                "RUNYTE_ALL_HOSTS_DIR",
                self.runtime.join("runyte/all-hosts"),
            )
    }

    fn run_cli(&self, root: &Path, arguments: &[&str]) -> std::process::Output {
        self.bundled_runyte()
            .args(arguments)
            .current_dir(root)
            .env("XDG_RUNTIME_DIR", self.runtime_dir())
            .env("XDG_CACHE_HOME", self.cache_dir())
            .output()
            .unwrap()
    }
}

struct ChildGuard(Option<Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn bounded_output(mut child: Child, description: &str) -> std::process::Output {
    let deadline = Instant::now() + HOST_RESPONSE_TIMEOUT;
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let output = child.wait_with_output().unwrap();
            panic!(
                "{description} did not exit within five seconds\nstdout: {}\nstderr: {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn git(root: &Path, arguments: &[&str]) {
    let status = Command::new("git")
        .args(arguments)
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success());
}

fn assert_cli_success(output: &std::process::Output) {
    assert!(
        output.status.success(),
        "command failed with {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn project() -> PathBuf {
    static NEXT_PROJECT: AtomicU64 = AtomicU64::new(0);
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let sequence = NEXT_PROJECT.fetch_add(1, Ordering::Relaxed);
    let root = Path::new("/tmp").join(format!("ryt-p-{}-{unique}-{sequence}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("note.txt"), "base\n").unwrap();
    git(&root, &["init", "--quiet"]);
    git(&root, &["config", "user.name", "Runyte Test"]);
    git(&root, &["config", "user.email", "runyte@example.invalid"]);
    git(&root, &["add", "note.txt"]);
    git(&root, &["commit", "--quiet", "-m", "base"]);
    root.canonicalize().unwrap()
}

/// A project directory with neither marker discovery looks for, standing in
/// for a plain directory a person confirmed at the non-Git prompt.
fn plain_project() -> PathBuf {
    let root = project();
    fs::remove_dir_all(root.join(".git")).unwrap();
    root
}

const HOST_RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
const EDITOR_STATE_TIMEOUT: Duration = Duration::from_secs(30);
const EDITOR_STATE_POLL: Duration = Duration::from_millis(250);
const TERMINAL_STATE_TIMEOUT: Duration = Duration::from_secs(30);
const TERMINAL_STATE_POLL: Duration = Duration::from_millis(250);

async fn response(client: &mut LocalClient) -> HostResponse {
    tokio::time::timeout(HOST_RESPONSE_TIMEOUT, client.recv())
        .await
        .expect("host response timed out")
        .unwrap()
        .expect("host disconnected")
}

async fn semantic_response_after(
    client: &mut LocalClient,
    mut first: Option<HostResponse>,
    waiting_for: &str,
) -> HostResponse {
    tokio::time::timeout(HOST_RESPONSE_TIMEOUT, async {
        loop {
            let response = match first.take() {
                Some(response) => response,
                None => client
                    .recv()
                    .await
                    .unwrap_or_else(|error| {
                        panic!("host response failed while {waiting_for}: {error}")
                    })
                    .unwrap_or_else(|| panic!("host disconnected while {waiting_for}")),
            };
            if !matches!(
                response,
                HostResponse::Frame { .. }
                    | HostResponse::TerminalDamage { .. }
                    | HostResponse::EditorDamage { .. }
            ) {
                return response;
            }
        }
    })
    .await
    .unwrap_or_else(|error| panic!("host response timed out while {waiting_for}: {error}"))
}

async fn await_detached(
    client: &mut LocalClient,
    first: Option<HostResponse>,
    waiting_for: &str,
) -> Option<Vec<u8>> {
    match semantic_response_after(client, first, waiting_for).await {
        HostResponse::Detached { directory_bytes } => directory_bytes,
        response => panic!("expected host detach while {waiting_for}, got {response:?}"),
    }
}

async fn detach(client: &mut LocalClient, waiting_for: &str) -> Option<Vec<u8>> {
    client.send(&ClientRequest::Detach).await.unwrap();
    await_detached(client, None, waiting_for).await
}

async fn connect_interactive_when_available(
    endpoint: &LocalEndpoint,
    geometry: FrameGeometry,
) -> (LocalClient, HostResponse) {
    let deadline = Instant::now() + EDITOR_STATE_TIMEOUT;
    loop {
        let last_observation = match LocalClient::connect(endpoint, geometry, true).await {
            Ok(mut client) => {
                match tokio::time::timeout(HOST_RESPONSE_TIMEOUT, client.recv()).await {
                    Ok(Ok(Some(welcome @ HostResponse::Welcome { .. }))) => {
                        return (client, welcome);
                    }
                    Ok(Ok(Some(response))) => format!("host replied {response:?}"),
                    Ok(Ok(None)) => "host disconnected".to_owned(),
                    Ok(Err(error)) => format!("receive failed: {error:#}"),
                    Err(error) => format!("welcome timed out: {error}"),
                }
            }
            Err(error) => format!("connect failed: {error:#}"),
        };
        assert!(
            Instant::now() < deadline,
            "interactive attachment was not released after {EDITOR_STATE_TIMEOUT:?}: \
             {last_observation}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn wait_for_session_preview(
    client: &mut LocalClient,
    waiting_for: &str,
    matches: impl Fn(&runyte::protocol::SessionPreview) -> bool,
) -> runyte::protocol::SessionPreview {
    let deadline = Instant::now() + TERMINAL_STATE_TIMEOUT;
    loop {
        client.send(&ClientRequest::SessionPreview).await.unwrap();
        let preview = match response(client).await {
            HostResponse::SessionPreview { preview } => preview,
            response => panic!("expected session preview while {waiting_for}, got {response:?}"),
        };
        if matches(&preview) {
            return preview;
        }
        assert!(
            Instant::now() < deadline,
            "session preview did not show {waiting_for} after {TERMINAL_STATE_TIMEOUT:?}; \
             last preview: {preview:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn shutdown(client: &mut LocalClient, request: ClientRequest) {
    client.send(&request).await.unwrap();
    let response = tokio::time::timeout(HOST_RESPONSE_TIMEOUT, async {
        loop {
            match client.recv().await.unwrap() {
                Some(
                    HostResponse::Frame { .. }
                    | HostResponse::TerminalDamage { .. }
                    | HostResponse::EditorDamage { .. },
                ) => {}
                response => return response,
            }
        }
    })
    .await
    .expect("host shutdown timed out");
    assert!(
        matches!(response, Some(HostResponse::ShuttingDown) | None),
        "expected host shutdown, got {response:?}"
    );
}

async fn send_input(client: &mut LocalClient, event: impl Into<InputEvent>) -> HostResponse {
    let event: InputEvent = event.into();
    client
        .send(&ClientRequest::Input {
            presented_frame: None,
            event: event.into(),
            repeated: false,
        })
        .await
        .unwrap();
    response(client).await
}

fn geometry() -> FrameGeometry {
    FrameGeometry {
        screen: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 24,
        },
        editor: Rect {
            x: 0,
            y: 0,
            width: 80,
            height: 22,
        },
        status: Rect {
            x: 0,
            y: 22,
            width: 80,
            height: 1,
        },
        message: Rect {
            x: 0,
            y: 23,
            width: 80,
            height: 1,
        },
    }
}

async fn wait_for_endpoint(child: &mut ChildGuard, endpoint: &LocalEndpoint) -> bool {
    // A published host answers Welcome only once its startup services are
    // running, which takes longer when a whole suite starts hosts at once on
    // a small macOS runner. The client's own wait in `workspace::lifecycle`
    // allows 15 seconds, so a shorter budget here fails hosts the product
    // accepts. This one only bounds a hang: a busy CI disk can hold up
    // publication for ten seconds.
    let deadline = Instant::now() + EDITOR_STATE_TIMEOUT;
    loop {
        if endpoint.metadata().exists() {
            let handshake = tokio::time::timeout(Duration::from_millis(100), async {
                let mut client = LocalClient::connect(endpoint, geometry(), false).await?;
                client.recv().await
            })
            .await;
            match handshake {
                Ok(Ok(Some(HostResponse::Welcome { .. }))) => return true,
                Ok(Ok(Some(response))) => {
                    panic!("host returned {response:?} during its readiness handshake")
                }
                Ok(Ok(None) | Err(_)) | Err(_) => {}
            }
        }
        if child.0.as_mut().unwrap().try_wait().unwrap().is_some() {
            let output = child.0.take().unwrap().wait_with_output().unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            // The macOS test sandbox can specifically deny Unix-socket bind.
            // False never represents a readiness timeout: those still fail
            // below, and every other child exit panics with its diagnostics.
            if stderr.contains("Operation not permitted") {
                return false;
            }
            panic!("host exited before endpoint discovery: {}", stderr);
        }
        assert!(
            Instant::now() < deadline,
            "host did not complete a readiness handshake; endpoint published: {}",
            endpoint.metadata().exists()
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn process_is_running(pid: u32) -> bool {
    // SAFETY: signal zero only asks the kernel whether this positive process
    // identifier is still observable; it does not deliver a signal.
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

async fn wait_for_process_exit(pid: u32) {
    let deadline = Instant::now() + HOST_RESPONSE_TIMEOUT;
    while process_is_running(pid) {
        assert!(
            Instant::now() < deadline,
            "host process {pid} did not exit before fixture cleanup"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn frame_text(response: &HostResponse) -> String {
    let HostResponse::Frame { frame } = response else {
        panic!("expected frame, got {response:?}")
    };
    editor_frame_text(frame)
}

fn editor_frame_text(frame: &HostFrame) -> String {
    frame
        .editor
        .panes
        .iter()
        .flat_map(|pane| &pane.rows)
        .filter_map(|row| match row {
            SnapshotRow::Text(row) => Some(
                row.runs
                    .iter()
                    .map(|run| run.text.as_str())
                    .collect::<String>(),
            ),
            SnapshotRow::Placeholder | SnapshotRow::Padding | SnapshotRow::Filler => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn frame_diagnostic(frame: Option<&HostFrame>) -> String {
    frame.map_or_else(
        || "last complete frame: none".to_owned(),
        |frame| {
            format!(
                "last complete frame id: {:?}, active buffer: {:?}, revision: {:?}, text:\n{}",
                frame.id,
                frame.active_buffer,
                frame.active_revision,
                editor_frame_text(frame),
            )
        },
    )
}

/// Waits for an observable editor transition without attributing a frame to
/// the input that happened to precede it on the transport.
///
/// Visual responses are asynchronous and replaceable. The response already
/// received by the caller can therefore be current, or it can be an older
/// frame or terminal damage. Resynchronization converges either case on a
/// complete snapshot while the absolute deadline bounds the whole state wait.
async fn wait_for_editor_frame(
    client: &mut LocalClient,
    first: HostResponse,
    waiting_for: &str,
    matches: impl Fn(&HostFrame) -> bool,
) -> HostFrame {
    let deadline = Instant::now() + EDITOR_STATE_TIMEOUT;
    let mut pending = Some(first);
    let mut last_complete = None;
    let mut next_resynchronize = Instant::now();

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "editor state timed out after {EDITOR_STATE_TIMEOUT:?} while {waiting_for}; {}",
            frame_diagnostic(last_complete.as_ref()),
        );

        let message = if let Some(message) = pending.take() {
            message
        } else {
            match tokio::time::timeout(remaining.min(EDITOR_STATE_POLL), client.recv()).await {
                Ok(Ok(Some(message))) => message,
                Ok(Ok(None)) => panic!(
                    "host disconnected while {waiting_for}; {}",
                    frame_diagnostic(last_complete.as_ref()),
                ),
                Ok(Err(error)) => panic!(
                    "host protocol failed while {waiting_for}: {error}; {}",
                    frame_diagnostic(last_complete.as_ref()),
                ),
                Err(_) if Instant::now() < deadline => {
                    client.send(&ClientRequest::Resynchronize).await.unwrap();
                    next_resynchronize = Instant::now() + EDITOR_STATE_POLL;
                    continue;
                }
                Err(_) => panic!(
                    "editor state timed out after {EDITOR_STATE_TIMEOUT:?} while {waiting_for}; {}",
                    frame_diagnostic(last_complete.as_ref()),
                ),
            }
        };

        match message {
            HostResponse::Frame { frame } => {
                if matches(&frame) {
                    return *frame;
                }
                last_complete = Some(*frame);
            }
            HostResponse::TerminalDamage { .. } | HostResponse::EditorDamage { .. } => {}
            response => panic!(
                "unexpected host response while {waiting_for}: {response:?}; {}",
                frame_diagnostic(last_complete.as_ref()),
            ),
        }

        if Instant::now() >= next_resynchronize {
            client.send(&ClientRequest::Resynchronize).await.unwrap();
            next_resynchronize = Instant::now() + EDITOR_STATE_POLL;
        }
    }
}

fn terminal_frame_text(response: &HostResponse) -> String {
    let HostResponse::Frame { frame } = response else {
        return String::new();
    };
    frame
        .editor
        .panes
        .iter()
        .filter_map(|pane| pane.terminal.as_ref())
        .flat_map(|terminal| &terminal.rows)
        .map(|row| {
            row.iter()
                .filter(|cell| cell.width != 0)
                .map(|cell| cell.character)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn terminal_wire_frame_text(frame: &runyte::protocol::HostFrame) -> String {
    terminal_frame_text(&HostResponse::Frame {
        frame: Box::new(frame.clone()),
    })
}

async fn frame_containing(
    client: &mut LocalClient,
    current: &mut Option<runyte::protocol::HostFrame>,
    damage_count: &mut usize,
    needle: &str,
) -> runyte::protocol::HostFrame {
    frame_matching(client, current, damage_count, |frame| {
        terminal_wire_frame_text(frame).contains(needle)
    })
    .await
    .unwrap_or_else(|| {
        let last_frame = current.as_ref().map(|frame| frame.id);
        let last_screen = current
            .as_ref()
            .map(terminal_wire_frame_text)
            .unwrap_or_else(|| "<no complete terminal frame>".to_owned());
        panic!(
            "terminal frame never contained {needle:?}; last frame: {last_frame:?}; \
             damage messages: {damage_count}; last screen:\n{last_screen}"
        )
    })
}

/// Waits for terminal-owned state without weakening the host response budget.
///
/// A loaded scheduler can delay the external program even while the host is
/// responsive. Polling with `Resynchronize` makes that distinction observable:
/// every poll must still receive a host response within five seconds, while
/// the terminal process gets a separate bounded deadline to change its state.
async fn frame_matching(
    client: &mut LocalClient,
    current: &mut Option<runyte::protocol::HostFrame>,
    damage_count: &mut usize,
    matches: impl Fn(&runyte::protocol::HostFrame) -> bool,
) -> Option<runyte::protocol::HostFrame> {
    let deadline = Instant::now() + TERMINAL_STATE_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let message =
            match tokio::time::timeout(remaining.min(TERMINAL_STATE_POLL), client.recv()).await {
                Ok(response) => response
                    .unwrap()
                    .expect("host disconnected while waiting for terminal state"),
                Err(_) => {
                    client.send(&ClientRequest::Resynchronize).await.unwrap();
                    response(client).await
                }
            };
        match message {
            HostResponse::Frame { frame } => *current = Some(*frame),
            HostResponse::TerminalDamage { damage } => {
                *damage_count += 1;
                if !current.as_mut().is_some_and(|frame| damage.apply(frame)) {
                    client.send(&ClientRequest::Resynchronize).await.unwrap();
                }
            }
            HostResponse::EditorDamage { damage } => {
                if !current.as_mut().is_some_and(|frame| damage.apply(frame)) {
                    client.send(&ClientRequest::Resynchronize).await.unwrap();
                }
            }
            HostResponse::Error { message } => {
                panic!("host rejected a request while waiting for terminal state: {message}")
            }
            HostResponse::Refused { message } => {
                panic!("host refused a request while waiting for terminal state: {message}")
            }
            response => {
                panic!("unexpected host response while waiting for terminal state: {response:?}")
            }
        }
        if current.as_ref().is_some_and(&matches) {
            return current.clone();
        }
    }
}

async fn next_complete_frame(client: &mut LocalClient) -> runyte::protocol::HostFrame {
    loop {
        match response(client).await {
            HostResponse::Frame { frame } => return *frame,
            HostResponse::TerminalDamage { .. } => {
                client.send(&ClientRequest::Resynchronize).await.unwrap();
            }
            HostResponse::EditorDamage { .. } => {
                client.send(&ClientRequest::Resynchronize).await.unwrap();
            }
            _ => {}
        }
    }
}

/// Returns a current semantic frame after startup services have settled.
///
/// A frame is an optimistic-concurrency token. Using the first one while Git
/// discovery is still running lets its completion make an immediate command
/// stale before the host reads it.
async fn next_idle_frame(client: &mut LocalClient) -> runyte::protocol::HostFrame {
    loop {
        let frame = next_complete_frame(client).await;
        if frame.editor.status.long_running_action.is_none() {
            return frame;
        }
    }
}

/// Invokes a semantic command against the newest frame until the optimistic
/// concurrency check accepts it. Ambient services may publish another frame
/// after the caller observed one but before the host reads the request.
async fn invoke_when_current(
    client: &mut LocalClient,
    command: &str,
    frame: runyte::protocol::HostFrame,
) -> HostResponse {
    invoke_with_argument_when_current(client, command, None, frame).await
}

async fn invoke_with_argument_when_current(
    client: &mut LocalClient,
    command: &str,
    argument: Option<&str>,
    mut frame: runyte::protocol::HostFrame,
) -> HostResponse {
    let deadline = Instant::now() + EDITOR_STATE_TIMEOUT;
    loop {
        client
            .send(&ClientRequest::Invoke {
                command: runyte::protocol::CommandRequest {
                    name: command.to_owned(),
                    argument: argument.map(str::to_owned),
                    frame: frame.id,
                    buffer: frame.active_buffer,
                    revision: frame.active_revision,
                },
            })
            .await
            .unwrap();
        loop {
            match response(client).await {
                HostResponse::Frame { .. }
                | HostResponse::TerminalDamage { .. }
                | HostResponse::EditorDamage { .. } => {}
                HostResponse::Error { message } if message.starts_with("stale editor frame:") => {
                    assert!(
                        Instant::now() < deadline,
                        "editor frames stayed stale while invoking {command}: {message}"
                    );
                    client.send(&ClientRequest::Resynchronize).await.unwrap();
                    frame = next_complete_frame(client).await;
                    break;
                }
                response @ (HostResponse::CommandResult { .. } | HostResponse::Detached { .. }) => {
                    return response;
                }
                response => panic!("expected {command} result, got {response:?}"),
            }
        }
    }
}

fn selection_count(response: &HostResponse) -> usize {
    let HostResponse::Frame { frame } = response else {
        panic!("expected frame, got {response:?}")
    };
    frame.editor.status.selection_count
}

/// A host started without targets is what `runyte -a` attaches to when no
/// session is running yet, so the first client must find the same front page a
/// bare standalone launch opens.
#[tokio::test]
async fn a_targetless_host_starts_on_the_about_page() {
    let sandbox = TestSandbox::new();
    let root = project();
    let executable = env!("CARGO_BIN_EXE_runyte");
    let child = sandbox
        .runyte(executable)
        .arg("--serve")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let mut client = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut client).await,
        HostResponse::Welcome { .. }
    ));
    let first = response(&mut client).await;
    let frame = wait_for_editor_frame(
        &mut client,
        first,
        "waiting for the about page on a targetless host",
        |frame| editor_frame_text(frame).contains("A fast modal terminal editor for focused work."),
    )
    .await;
    assert!(
        editor_frame_text(&frame).contains("Getting around"),
        "{}",
        editor_frame_text(&frame)
    );

    shutdown(&mut client, ClientRequest::Shutdown).await;
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn detach_reattach_preserves_live_editor_and_refuses_a_second_tui() {
    let sandbox = TestSandbox::new();
    let root = project();
    let executable = env!("CARGO_BIN_EXE_runyte");
    let child = sandbox
        .runyte(executable)
        .arg("--serve")
        .arg("note.txt")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let mut first = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    let host_pid = match response(&mut first).await {
        HostResponse::Welcome { pid, .. } => pid,
        response => panic!("expected welcome, got {response:?}"),
    };
    let _initial = response(&mut first).await;

    let mut second = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut second).await,
        HostResponse::Refused { message } if message.contains("already attached")
    ));

    let _ = send_input(
        &mut first,
        KeyStroke::new(KeyCode::Char('i'), Modifiers::NONE),
    )
    .await;
    let edited = send_input(&mut first, InputEvent::Text("word word ".to_owned())).await;
    wait_for_editor_frame(
        &mut first,
        edited,
        "inserting text before detach",
        |frame| editor_frame_text(frame).contains("word word base"),
    )
    .await;
    let _ = send_input(&mut first, KeyStroke::new(KeyCode::Escape, Modifiers::NONE)).await;
    let _ = send_input(&mut first, KeyStroke::plain(KeyCode::Char('b'))).await;
    first
        .send(&ClientRequest::Input {
            presented_frame: None,
            event: InputEvent::from(KeyStroke::plain(KeyCode::Char('*'))).into(),
            repeated: false,
        })
        .await
        .unwrap();
    assert_eq!(
        detach(&mut first, "detaching the edited client").await,
        None
    );

    let mut reattached = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut reattached).await,
        HostResponse::Welcome { pid, .. } if pid == host_pid
    ));
    let frame = response(&mut reattached).await;
    assert!(frame_text(&frame).contains("word word base"));
    assert_eq!(selection_count(&frame), 2);
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "base\n");
    let _ = send_input(&mut reattached, KeyStroke::plain(KeyCode::Char('y'))).await;
    drop(reattached);
    let (mut after_disconnect, welcome) =
        connect_interactive_when_available(&endpoint, geometry()).await;
    assert!(matches!(
        welcome,
        HostResponse::Welcome { pid, .. } if pid == host_pid
    ));
    let _ = response(&mut after_disconnect).await;
    let pasted = send_input(&mut after_disconnect, KeyStroke::plain(KeyCode::Char('p'))).await;
    wait_for_editor_frame(
        &mut after_disconnect,
        pasted,
        "pasting the yank after reconnecting",
        |frame| editor_frame_text(frame).matches("word").count() >= 4,
    )
    .await;
    assert_eq!(
        detach(&mut after_disconnect, "detaching the reconnected client").await,
        None
    );

    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    control.send(&ClientRequest::SessionPreview).await.unwrap();
    let preview = match response(&mut control).await {
        HostResponse::SessionPreview { preview } => preview,
        response => panic!("expected semantic session preview, got {response:?}"),
    };
    assert_eq!(preview.layout_panes, 1);
    assert!(preview.panes[0].active);
    assert!(preview.panes[0].title.ends_with("note.txt"));
    assert!(
        preview.panes[0]
            .lines
            .iter()
            .any(|line| line.contains("word word")),
        "{preview:?}"
    );
    control.send(&ClientRequest::ListBuffers).await.unwrap();
    let dirty = match response(&mut control).await {
        HostResponse::Buffers { buffers } => buffers
            .into_iter()
            .filter(|buffer| buffer.dirty && !buffer.closed)
            .map(|buffer| buffer.id)
            .collect::<Vec<_>>(),
        response => panic!("expected buffers before shutdown, got {response:?}"),
    };
    for buffer in dirty {
        control
            .send(&ClientRequest::SaveBuffer { buffer })
            .await
            .unwrap();
        assert!(matches!(
            response(&mut control).await,
            HostResponse::Saved { buffer: saved, .. } if saved == buffer
        ));
    }
    shutdown(&mut control, ClientRequest::Shutdown).await;
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    assert!(!endpoint.metadata().exists());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn tutorial_persistent_lesson_completes_across_a_real_client_reattachment() {
    let sandbox = TestSandbox::new();
    let root = project();
    let executable = env!("CARGO_BIN_EXE_runyte");
    let child = sandbox
        .runyte(executable)
        .arg("--serve")
        .arg("note.txt")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let mut first = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut first).await,
        HostResponse::Welcome { .. }
    ));
    let _ = response(&mut first).await;
    let _ = send_input(&mut first, KeyStroke::plain(KeyCode::Char(':'))).await;
    let _ = send_input(&mut first, InputEvent::Text("tutorial sessions".to_owned())).await;
    let tutorial = send_input(&mut first, KeyStroke::plain(KeyCode::Enter)).await;
    let _tutorial = wait_for_editor_frame(
        &mut first,
        tutorial,
        "waiting for the persistent-session tutorial lesson",
        |frame| {
            let text = editor_frame_text(frame);
            text.contains("PERSISTENT SESSIONS") && text.contains("persistent tutorial token")
        },
    )
    .await;

    let _ = send_input(&mut first, KeyStroke::plain(KeyCode::Char(':'))).await;
    let _ = send_input(&mut first, InputEvent::Text("detach".to_owned())).await;
    let first_response = send_input(&mut first, KeyStroke::plain(KeyCode::Enter)).await;
    assert_eq!(
        await_detached(
            &mut first,
            Some(first_response),
            "detaching from the tutorial"
        )
        .await,
        None
    );

    let mut reattached = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut reattached).await,
        HostResponse::Welcome { .. }
    ));
    let completed = response(&mut reattached).await;
    let _completed = wait_for_editor_frame(
        &mut reattached,
        completed,
        "waiting for the tutorial to complete after reattachment",
        |frame| {
            let text = editor_frame_text(frame);
            text.contains("NEXT STEPS") && text.contains("persistent tutorial token")
        },
    )
    .await;

    shutdown(&mut reattached, ClientRequest::ForceShutdown).await;
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn terminal_pid_output_and_input_survive_detach_disconnect_and_reattach() {
    let sandbox = TestSandbox::new();
    let root = project();
    let executable = env!("CARGO_BIN_EXE_runyte");
    let child = sandbox
        .runyte(executable)
        .arg("--serve")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let mut client = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    let host_pid = match response(&mut client).await {
        HostResponse::Welcome { pid, .. } => pid,
        other => panic!("expected welcome, got {other:?}"),
    };
    let frame = next_idle_frame(&mut client).await;
    let mut damage_count = 0;
    let command = "/bin/sh -c 'printf \"token:%s\\n\" \"$$\"; sleep 0.2; printf \"detached\\n\"; while IFS= read -r line; do printf \"reply:%s\\n\" \"$line\"; done'";
    let outcome =
        invoke_with_argument_when_current(&mut client, "terminal", Some(command), frame).await;
    assert!(
        matches!(outcome, HostResponse::CommandResult { .. }),
        "expected terminal command result, got {outcome:?}"
    );
    let mut current = None;
    let first = frame_containing(&mut client, &mut current, &mut damage_count, "token:").await;
    let token = terminal_wire_frame_text(&first)
        .lines()
        .find(|line| line.contains("token:"))
        .unwrap()
        .trim()
        .to_owned();
    client.send(&ClientRequest::Health).await.unwrap();
    let initial_line_activity = match semantic_response_after(
        &mut client,
        None,
        "reading terminal line activity through the attached client",
    )
    .await
    {
        HostResponse::Health {
            terminal_line_activity_unix_seconds: Some(activity),
            live_terminals: 1,
            ..
        } => activity,
        response => panic!("expected attached terminal activity health, got {response:?}"),
    };

    assert_eq!(
        detach(&mut client, "detaching the terminal client").await,
        None
    );
    let mut detached_control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut detached_control).await,
        HostResponse::Welcome { .. }
    ));
    wait_for_session_preview(
        &mut detached_control,
        "terminal output produced while detached",
        |preview| {
            preview
                .panes
                .iter()
                .flat_map(|pane| &pane.lines)
                .any(|line| line.contains("detached"))
        },
    )
    .await;
    drop(detached_control);

    let mut resized = geometry();
    resized.screen.width = 96;
    resized.editor.width = 96;
    resized.status.width = 96;
    resized.message.width = 96;
    let mut reattached = LocalClient::connect(&endpoint, resized, true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut reattached).await,
        HostResponse::Welcome { pid, .. } if pid == host_pid
    ));
    let mut current = None;
    let detached =
        frame_containing(&mut reattached, &mut current, &mut damage_count, "detached").await;
    let detached_text = terminal_wire_frame_text(&detached);
    assert!(detached_text.contains(&token));

    reattached.send(&ClientRequest::Health).await.unwrap();
    let before_reply = match semantic_response_after(
        &mut reattached,
        None,
        "reading detached line activity after reattachment",
    )
    .await
    {
        HostResponse::Health {
            terminal_line_activity_unix_seconds: Some(activity),
            live_terminals: 1,
            ..
        } => activity,
        response => panic!("expected reattached terminal activity health, got {response:?}"),
    };
    assert!(before_reply >= initial_line_activity);
    // Health uses whole Unix seconds. Put the reply in a later second so the
    // assertion proves the completed input/output line advanced host state.
    tokio::time::sleep(Duration::from_millis(1_100)).await;

    reattached
        .send(&ClientRequest::Input {
            presented_frame: None,
            event: InputEvent::Text("hello\n".to_owned()).into(),
            repeated: false,
        })
        .await
        .unwrap();
    let replied = frame_containing(
        &mut reattached,
        &mut current,
        &mut damage_count,
        "reply:hello",
    )
    .await;
    assert!(terminal_wire_frame_text(&replied).contains(&token));
    reattached.send(&ClientRequest::Health).await.unwrap();
    let after_reply = match semantic_response_after(
        &mut reattached,
        None,
        "reading completed reply line activity through the attached client",
    )
    .await
    {
        HostResponse::Health {
            terminal_line_activity_unix_seconds: Some(activity),
            live_terminals: 1,
            ..
        } => activity,
        response => panic!("expected advanced terminal activity health, got {response:?}"),
    };
    assert!(after_reply > before_reply);

    // Losing the socket is a detach too. The same terminal remains protected.
    drop(reattached);
    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    let _ = response(&mut control).await;
    let deadline = Instant::now() + EDITOR_STATE_TIMEOUT;
    loop {
        control.send(&ClientRequest::Health).await.unwrap();
        let health = response(&mut control).await;
        if let HostResponse::Health {
            interactive_attached: false,
            live_terminals: 1,
            terminal_sessions: 1,
            terminal_line_activity_unix_seconds: Some(activity),
            ..
        } = health
            && activity == after_reply
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "socket loss was not observed after {EDITOR_STATE_TIMEOUT:?}; last health: {health:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    drop(control);

    let refused = sandbox.run_cli(&root, &["--session-stop"]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("live terminal"));
    let refused_restart = sandbox.run_cli(&root, &["--session-restart"]);
    assert!(!refused_restart.status.success());
    assert!(String::from_utf8_lossy(&refused_restart.stderr).contains("live terminal"));
    assert_cli_success(&sandbox.run_cli(&root, &["--session-stop", "--force"]));
    assert!(child.0.take().unwrap().wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn hidden_terminal_output_while_detached_is_unread_after_reattach() {
    let sandbox = TestSandbox::new();
    let root = project();
    let child = sandbox
        .bundled_runyte()
        .arg("--serve")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let mut client = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut client).await,
        HostResponse::Welcome { .. }
    ));
    let initial = next_idle_frame(&mut client).await;
    // The host must acknowledge detach before the child can emit output.
    // A startup delay races with opening the document on a busy runner.
    let terminal_command = "/bin/sh -c 'while [ ! -e emit-hidden-output ]; do sleep 0.01; done; printf \"hidden-unread\\033]2;hidden-ready\\007\"; sleep 30'";
    let outcome =
        invoke_with_argument_when_current(&mut client, "terminal", Some(terminal_command), initial)
            .await;
    assert!(
        matches!(outcome, HostResponse::CommandResult { .. }),
        "expected terminal command result, got {outcome:?}"
    );
    let mut current = None;
    let mut damage_count = 0;
    let terminal_frame = frame_matching(&mut client, &mut current, &mut damage_count, |frame| {
        frame
            .editor
            .panes
            .iter()
            .any(|pane| pane.terminal.is_some())
    })
    .await
    .expect("terminal pane never opened");
    // Opening the pane's document hides the terminal without making this
    // persistence test depend on the 1.2-second `Space t q` prefix deadline.
    // Prefix expiry under scheduler contention belongs to key-hint behavior;
    // the state needed here is only a live terminal with no attached view.
    let outcome =
        invoke_with_argument_when_current(&mut client, "open", Some("note.txt"), terminal_frame)
            .await;
    assert!(
        matches!(outcome, HostResponse::CommandResult { .. }),
        "expected open command result, got {outcome:?}"
    );
    current = None;
    frame_matching(&mut client, &mut current, &mut damage_count, |frame| {
        frame
            .editor
            .panes
            .iter()
            .all(|pane| pane.terminal.is_none())
    })
    .await
    .expect("terminal pane never became hidden");
    assert_eq!(
        detach(&mut client, "detaching with a hidden terminal").await,
        None
    );
    fs::write(root.join("emit-hidden-output"), "continue").unwrap();
    let mut detached_control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut detached_control).await,
        HostResponse::Welcome { .. }
    ));
    wait_for_session_preview(
        &mut detached_control,
        "the hidden terminal's processed output marker",
        |preview| {
            preview
                .other_resources
                .iter()
                .any(|resource| resource.contains("hidden-ready"))
        },
    )
    .await;
    drop(detached_control);

    let mut reattached = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut reattached).await,
        HostResponse::Welcome { .. }
    ));
    let frame = next_idle_frame(&mut reattached).await;
    let outcome = invoke_when_current(&mut reattached, "terminals", frame).await;
    assert!(
        matches!(outcome, HostResponse::CommandResult { .. }),
        "expected terminals command result, got {outcome:?}"
    );
    let first = response(&mut reattached).await;
    let manager = wait_for_editor_frame(
        &mut reattached,
        first,
        "waiting for the terminal manager",
        |frame| {
            frame
                .overlays
                .iter()
                .any(|overlay| overlay.title.starts_with("Terminals — "))
        },
    )
    .await;
    let terminals = manager
        .overlays
        .iter()
        .find(|overlay| overlay.title.starts_with("Terminals — "))
        .unwrap();
    assert!(
        terminals
            .rows
            .iter()
            .any(|row| row.trailing_detail.contains("unread")),
        "detached output was marked viewed without an attached observer"
    );

    // Keep a visual response deliberately in flight before shutdown. The
    // interactive protocol multiplexes replaceable frames with semantic
    // replies, so shutdown must drain this frame before its acknowledgement.
    reattached
        .send(&ClientRequest::Resynchronize)
        .await
        .unwrap();
    shutdown(&mut reattached, ClientRequest::ForceShutdown).await;
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn detach_reattach_preserves_notification_history_and_unread_state() {
    let sandbox = TestSandbox::new();
    let root = plain_project();
    fs::create_dir(root.join(".runyte")).unwrap();
    let executable = env!("CARGO_BIN_EXE_runyte");
    let child = sandbox
        .runyte(executable)
        .arg("--serve")
        .arg("note.txt")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let mut first = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut first).await,
        HostResponse::Welcome { .. }
    ));
    let startup = next_idle_frame(&mut first).await;
    assert!(matches!(
        invoke_when_current(&mut first, "notifications", startup).await,
        HostResponse::CommandResult { .. }
    ));
    first.send(&ClientRequest::Resynchronize).await.unwrap();
    let first_baseline_response = response(&mut first).await;
    let baseline = wait_for_editor_frame(
        &mut first,
        first_baseline_response,
        "waiting for startup notifications to be acknowledged",
        |frame| frame.editor.status.notification_counts.errors == 0,
    )
    .await;

    let missing = root.join("missing-notification-marker");
    let outcome = invoke_with_argument_when_current(
        &mut first,
        "cd",
        Some(&missing.to_string_lossy()),
        baseline,
    )
    .await;
    assert!(
        matches!(
            outcome,
            HostResponse::CommandResult {
                outcome: runyte::protocol::CommandOutcome::UserError(ref message),
            } if message.contains("missing-notification-marker")
        ),
        "the missing-directory command did not return its own error: {outcome:?}"
    );
    first.send(&ClientRequest::Resynchronize).await.unwrap();
    let first_failure_response = response(&mut first).await;
    let failed = wait_for_editor_frame(
        &mut first,
        first_failure_response,
        "waiting for the missing-directory notification",
        |frame| frame.editor.status.notification_counts.errors > 0,
    )
    .await;
    assert!(failed.editor.status.notification_counts.errors > 0);
    assert_eq!(
        detach(&mut first, "detaching after a failed command").await,
        None
    );

    let mut reattached = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut reattached).await,
        HostResponse::Welcome { .. }
    ));
    let retained = next_idle_frame(&mut reattached).await;
    assert!(retained.editor.status.notification_counts.errors > 0);

    assert!(matches!(
        invoke_when_current(&mut reattached, "notifications", retained).await,
        HostResponse::CommandResult { .. }
    ));
    reattached.send(&ClientRequest::ListBuffers).await.unwrap();
    let notification_buffer = match semantic_response_after(
        &mut reattached,
        None,
        "listing buffers after opening notifications",
    )
    .await
    {
        HostResponse::Buffers { buffers } => buffers
            .into_iter()
            .find(|buffer| !buffer.closed && buffer.name == "[notifications]")
            .expect("the notifications command did not open its buffer"),
        response => panic!("expected buffers after opening notifications, got {response:?}"),
    };
    reattached
        .send(&ClientRequest::ReadBuffer {
            buffer: notification_buffer.id,
        })
        .await
        .unwrap();
    let notifications =
        match semantic_response_after(&mut reattached, None, "reading the retained notifications")
            .await
        {
            HostResponse::Buffer { buffer } => buffer.text,
            response => panic!("expected retained notification contents, got {response:?}"),
        };
    assert!(
        notifications.contains("ERROR") && notifications.contains("missing-notification-marker"),
        "the command's notification was not retained:\n{notifications}"
    );

    reattached
        .send(&ClientRequest::Resynchronize)
        .await
        .unwrap();
    let first_acknowledged_response = response(&mut reattached).await;
    let acknowledged = wait_for_editor_frame(
        &mut reattached,
        first_acknowledged_response,
        "waiting for the notification history to be acknowledged",
        |frame| frame.editor.status.notification_counts.errors == 0,
    )
    .await;
    assert_eq!(acknowledged.editor.status.notification_counts.errors, 0);
    assert_eq!(
        detach(&mut reattached, "detaching after reading notifications").await,
        None
    );

    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    shutdown(&mut control, ClientRequest::Shutdown).await;
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    fs::remove_dir_all(root).unwrap();
}

const LOST_CLIENT_TITLE: &str = "Client connection lost";

async fn serve_plain_project(
    sandbox: &TestSandbox,
) -> Option<(PathBuf, ChildGuard, LocalEndpoint)> {
    serve_note(sandbox, None).await
}

async fn serve_note(
    sandbox: &TestSandbox,
    note: Option<&str>,
) -> Option<(PathBuf, ChildGuard, LocalEndpoint)> {
    let root = plain_project();
    if let Some(note) = note {
        fs::write(root.join("note.txt"), note).unwrap();
    }
    fs::create_dir(root.join(".runyte")).unwrap();
    let child = sandbox
        .runyte(env!("CARGO_BIN_EXE_runyte"))
        .arg("--serve")
        .arg("note.txt")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return None;
    }
    Some((root, child, endpoint))
}

/// Attaches, opens `:notifications`, returns its text, and detaches.
async fn read_notifications(endpoint: &LocalEndpoint) -> String {
    let (mut client, _welcome) = connect_interactive_when_available(endpoint, geometry()).await;
    let frame = next_idle_frame(&mut client).await;
    assert!(matches!(
        invoke_when_current(&mut client, "notifications", frame).await,
        HostResponse::CommandResult { .. }
    ));
    client.send(&ClientRequest::ListBuffers).await.unwrap();
    let buffer = match semantic_response_after(&mut client, None, "listing buffers").await {
        HostResponse::Buffers { buffers } => buffers
            .into_iter()
            .find(|buffer| !buffer.closed && buffer.name == "[notifications]")
            .expect("the notifications command did not open its buffer"),
        response => panic!("expected buffers, got {response:?}"),
    };
    client
        .send(&ClientRequest::ReadBuffer { buffer: buffer.id })
        .await
        .unwrap();
    let text = match semantic_response_after(&mut client, None, "reading notifications").await {
        HostResponse::Buffer { buffer } => buffer.text,
        response => panic!("expected notification contents, got {response:?}"),
    };
    assert_eq!(detach(&mut client, "detaching after reading").await, None);
    text
}

/// The notice is retained at the connection's final event, which a new
/// attachment can overtake.
async fn await_lost_client_notice(endpoint: &LocalEndpoint) -> String {
    let deadline = Instant::now() + EDITOR_STATE_TIMEOUT;
    loop {
        let text = read_notifications(endpoint).await;
        if text.contains(LOST_CLIENT_TITLE) {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "no lost-client notice was retained:\n{text}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Closes an interactive attachment without detaching, as a dead client does.
async fn lose_attachment(endpoint: &LocalEndpoint) {
    let (mut client, _welcome) = connect_interactive_when_available(endpoint, geometry()).await;
    next_idle_frame(&mut client).await;
    drop(client);
}

/// Identical consecutive notices collapse into one entry that says how often
/// it repeated, so an extra notice shows up as a repeat rather than a second
/// title. A quiet departure followed by one real loss must read as one event.
fn assert_exactly_one_loss(text: &str) {
    assert_eq!(text.matches(LOST_CLIENT_TITLE).count(), 1, "{text}");
    assert!(!text.contains("repeated"), "{text}");
    assert!(text.contains("WARNING"), "{text}");
}

#[tokio::test]
async fn only_an_unexplained_loss_is_retained_for_the_next_attachment() {
    let sandbox = TestSandbox::new();
    let Some((root, _child, endpoint)) = serve_plain_project(&sandbox).await else {
        return;
    };

    let (mut intentional, _welcome) =
        connect_interactive_when_available(&endpoint, geometry()).await;
    next_idle_frame(&mut intentional).await;
    assert_eq!(
        detach(&mut intentional, "an intentional detach").await,
        None
    );

    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    drop(control);

    let quiet = read_notifications(&endpoint).await;
    assert!(!quiet.contains(LOST_CLIENT_TITLE), "{quiet}");

    lose_attachment(&endpoint).await;
    let retained = await_lost_client_notice(&endpoint).await;
    assert_exactly_one_loss(&retained);
    assert!(retained.contains("cause is unknown"), "{retained}");

    let reread = read_notifications(&endpoint).await;
    assert_exactly_one_loss(&reread);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn detach_reattach_keeps_a_binding_waiting_for_its_prompt() {
    let sandbox = TestSandbox::new();
    fs::write(
        sandbox.cache_dir().join("runyte/config.yaml"),
        "lsp:\n  enable: false\nkeys:\n  bind:\n    normal:\n      F6: [{action: insert-text, arg: '<'}, search, cut-selection, {action: mode-enter, arg: normal}]\n      F7: [search, yank]\n",
    )
    .unwrap();
    let Some((root, mut child, endpoint)) = serve_note(&sandbox, Some("one two one\n")).await
    else {
        return;
    };

    let (mut first, _welcome) = connect_interactive_when_available(&endpoint, geometry()).await;
    next_idle_frame(&mut first).await;
    let _ = send_input(&mut first, KeyStroke::plain(KeyCode::Function(6))).await;
    let typed = send_input(&mut first, KeyStroke::plain(KeyCode::Char('o'))).await;
    wait_for_editor_frame(&mut first, typed, "opening the prompt", |frame| {
        editor_frame_text(frame).contains("<one two one")
    })
    .await;
    assert_eq!(detach(&mut first, "detaching at the prompt").await, None);

    // Another size, and then a client that is lost rather than detached.
    let mut narrow = geometry();
    for area in [
        &mut narrow.screen,
        &mut narrow.editor,
        &mut narrow.status,
        &mut narrow.message,
    ] {
        area.width = 50;
    }
    let (mut second, _welcome) = connect_interactive_when_available(&endpoint, narrow).await;
    next_idle_frame(&mut second).await;
    let typed = send_input(&mut second, KeyStroke::plain(KeyCode::Char('n'))).await;
    wait_for_editor_frame(&mut second, typed, "typing after a reattach", |frame| {
        frame.editor.status.interaction_line.ends_with("search: on")
    })
    .await;
    drop(second);

    let (mut third, _welcome) = connect_interactive_when_available(&endpoint, geometry()).await;
    next_idle_frame(&mut third).await;
    let _ = send_input(&mut third, KeyStroke::plain(KeyCode::Char('e'))).await;
    let accepted = send_input(&mut third, KeyStroke::plain(KeyCode::Enter)).await;
    wait_for_editor_frame(&mut third, accepted, "accepting the prompt", |frame| {
        editor_frame_text(frame).contains("< two ")
    })
    .await;
    let undone = send_input(&mut third, KeyStroke::plain(KeyCode::Char('u'))).await;
    wait_for_editor_frame(&mut third, undone, "undoing the binding", |frame| {
        let text = editor_frame_text(frame);
        text.contains("one two one") && !text.contains('<')
    })
    .await;

    // A binding waiting for its prompt does not hold up the host either.
    let _ = send_input(&mut third, KeyStroke::plain(KeyCode::Function(7))).await;
    let typed = send_input(&mut third, KeyStroke::plain(KeyCode::Char('o'))).await;
    wait_for_editor_frame(&mut third, typed, "waiting as the host stops", |frame| {
        frame.editor.status.interaction_line.ends_with("search: o")
    })
    .await;
    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    shutdown(&mut control, ClientRequest::Shutdown).await;
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    fs::remove_dir_all(root).unwrap();
}

/// The framed handshake a bundled interactive client sends, for fixtures that
/// have to misbehave at the socket in a way `LocalClient` will not.
fn interactive_hello(endpoint: &LocalEndpoint, geometry: FrameGeometry) -> Vec<u8> {
    let hello = ClientRequest::Hello {
        workspace_open: false,
        protocol: runyte::protocol::VERSION,
        directory_handoff: false,
        native_media: false,
        features: vec![
            runyte::protocol::FeatureGroup::Snapshots,
            runyte::protocol::FeatureGroup::Input,
            runyte::protocol::FeatureGroup::Buffers,
            runyte::protocol::FeatureGroup::Wait,
        ],
        project_root_bytes: runyte::protocol::encode_path(endpoint.project_root()),
        client_kind: runyte::protocol::ClientKind::Tui,
        client_version: env!("CARGO_PKG_VERSION").to_owned(),
        role: runyte::protocol::ClientRole::Interactive,
        geometry: geometry.into(),
    };
    let mut frame = serde_json::to_vec(&hello).unwrap();
    frame.push(b'\n');
    frame
}

#[tokio::test]
async fn a_client_that_stops_reading_times_out_into_one_retained_notice() {
    use tokio::io::AsyncWriteExt;

    // Paging through a screenful of text makes each update large, so a client
    // that keeps typing but never reads fills its socket and stalls the host.
    let line = "0123456789".repeat(32);
    let note = format!("{line}\n").repeat(2_000);
    let sandbox = TestSandbox::new();
    let Some((root, _child, endpoint)) = serve_note(&sandbox, Some(&note)).await else {
        return;
    };
    let (width, height) = (320, 100);
    let huge = FrameGeometry {
        screen: Rect {
            x: 0,
            y: 0,
            width,
            height,
        },
        editor: Rect {
            x: 0,
            y: 0,
            width,
            height: height - 2,
        },
        status: Rect {
            x: 0,
            y: height - 2,
            width,
            height: 1,
        },
        message: Rect {
            x: 0,
            y: height - 1,
            width,
            height: 1,
        },
    };

    let mut stalled = tokio::net::UnixStream::connect(endpoint.socket())
        .await
        .unwrap();
    stalled
        .write_all(&interactive_hello(&endpoint, huge))
        .await
        .unwrap();
    for page in 0..400 {
        let key = if page % 8 < 4 { 'f' } else { 'b' };
        let input = ClientRequest::Input {
            event: InputEvent::Key(KeyStroke::new(KeyCode::Char(key), Modifiers::CONTROL)).into(),
            repeated: false,
            presented_frame: None,
        };
        let mut message = serde_json::to_vec(&input).unwrap();
        message.push(b'\n');
        // The host reads and writes one connection in turn, so once its write
        // stalls this typing backs up until the stall budget closes the socket.
        if stalled.write_all(&message).await.is_err() {
            break;
        }
    }

    // Attaching is refused until the stall budget ends the silent attachment.
    let retained = await_lost_client_notice(&endpoint).await;
    assert_exactly_one_loss(&retained);
    assert!(retained.contains("timed out"), "{retained}");
    assert!(!retained.contains("cause is unknown"), "{retained}");
    drop(stalled);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_known_transport_failure_keeps_its_reason_and_no_payload() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let sandbox = TestSandbox::new();
    let Some((root, _child, endpoint)) = serve_plain_project(&sandbox).await else {
        return;
    };

    let frame = interactive_hello(&endpoint, geometry());
    let mut stream = tokio::net::UnixStream::connect(endpoint.socket())
        .await
        .unwrap();
    stream.write_all(&frame).await.unwrap();
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let mut welcome = String::new();
    reader.read_line(&mut welcome).await.unwrap();
    assert!(welcome.contains(r#""type":"welcome""#), "{welcome}");
    // A frame that ends inside itself, carrying text a notice must not echo.
    writer
        .write_all(br#"{"Input":{"secret-typed-text"#)
        .await
        .unwrap();
    // Half-close only. Closing the socket outright is a hang-up, which the
    // host reports without a cause: its next write breaks the pipe, and frames
    // left unread here turn the read of this frame into a reset.
    writer.shutdown().await.unwrap();

    // Keep draining frames until the host reads the truncated request and
    // closes the connection. Otherwise its initial frame can fill the socket
    // (especially on macOS), producing a write-stall notice instead.
    tokio::time::timeout(
        HOST_RESPONSE_TIMEOUT,
        tokio::io::copy(&mut reader, &mut tokio::io::sink()),
    )
    .await
    .expect("host did not close after the truncated request")
    .unwrap();

    let retained = await_lost_client_notice(&endpoint).await;
    assert_exactly_one_loss(&retained);
    assert!(
        retained.contains("invalid or truncated message"),
        "{retained}"
    );
    assert!(!retained.contains("cause is unknown"), "{retained}");
    assert!(!retained.contains("secret-typed-text"), "{retained}");
    drop(reader);
    drop(writer);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_delivered_workspace_switch_is_not_a_lost_client() {
    let sandbox = TestSandbox::new();
    let Some((root, _child, endpoint)) = serve_plain_project(&sandbox).await else {
        return;
    };
    let destination = plain_project();

    let (mut client, _welcome) = connect_interactive_when_available(&endpoint, geometry()).await;
    let frame = next_idle_frame(&mut client).await;
    let mut reply = invoke_with_argument_when_current(
        &mut client,
        "session-attach",
        Some(&destination.to_string_lossy()),
        frame,
    )
    .await;
    while !matches!(reply, HostResponse::SwitchWorkspace { .. }) {
        assert!(
            matches!(
                reply,
                HostResponse::CommandResult { .. }
                    | HostResponse::Frame { .. }
                    | HostResponse::TerminalDamage { .. }
                    | HostResponse::EditorDamage { .. }
            ),
            "expected a workspace switch, got {reply:?}"
        );
        reply = response(&mut client).await;
    }
    // A real client closes on receipt, without detaching.
    drop(client);

    lose_attachment(&endpoint).await;
    let retained = await_lost_client_notice(&endpoint).await;
    assert_exactly_one_loss(&retained);
    assert!(!retained.contains("session switch"), "{retained}");
    fs::remove_dir_all(root).unwrap();
    fs::remove_dir_all(destination).unwrap();
}

#[tokio::test]
async fn a_client_leaving_after_its_wait_ended_is_not_a_lost_client() {
    let sandbox = TestSandbox::new();
    let Some((root, _child, endpoint)) = serve_plain_project(&sandbox).await else {
        return;
    };

    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    control
        .send(&ClientRequest::CreateWait {
            paths: vec![runyte::protocol::encode_path(&root.join("note.txt"))],
        })
        .await
        .unwrap();
    let HostResponse::WaitCreated { token, .. } = response(&mut control).await else {
        panic!("expected the wait to be created");
    };

    let (mut waiting, _welcome) = connect_interactive_when_available(&endpoint, geometry()).await;
    waiting
        .send(&ClientRequest::AttachWait { token })
        .await
        .unwrap();
    let attached = semantic_response_after(&mut waiting, None, "attaching the wait").await;
    assert!(
        matches!(attached, HostResponse::WaitState { .. }),
        "{attached:?}"
    );

    control
        .send(&ClientRequest::CancelWait { token })
        .await
        .unwrap();
    let cancelled = semantic_response_after(&mut control, None, "cancelling the wait").await;
    assert!(
        matches!(cancelled, HostResponse::WaitState { .. }),
        "{cancelled:?}"
    );
    // A wait-owned client closes on its wait's outcome, without detaching.
    drop(waiting);
    drop(control);

    lose_attachment(&endpoint).await;
    assert_exactly_one_loss(&await_lost_client_notice(&endpoint).await);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_lost_client_is_retained_only_by_the_host_that_lost_it() {
    let sandbox = TestSandbox::new();
    let Some((root_a, child_a, endpoint_a)) = serve_plain_project(&sandbox).await else {
        return;
    };
    let Some((root_b, child_b, endpoint_b)) = serve_plain_project(&sandbox).await else {
        fs::remove_dir_all(root_a).unwrap();
        return;
    };

    let pid_a = child_a.0.as_ref().unwrap().id();
    let pid_b = child_b.0.as_ref().unwrap().id();
    lose_attachment(&endpoint_b).await;

    assert_exactly_one_loss(&await_lost_client_notice(&endpoint_b).await);
    let unaffected = read_notifications(&endpoint_a).await;
    assert!(!unaffected.contains(LOST_CLIENT_TITLE), "{unaffected}");
    assert!(
        process_is_running(pid_a),
        "the other host must keep running"
    );
    assert!(
        process_is_running(pid_b),
        "the affected host must keep running"
    );

    fs::remove_dir_all(root_a).unwrap();
    fs::remove_dir_all(root_b).unwrap();
}

#[tokio::test]
async fn killed_host_leaves_files_intact_and_its_endpoint_is_recoverable() {
    let sandbox = TestSandbox::new();
    let root = project();
    let executable = env!("CARGO_BIN_EXE_runyte");
    let spawn = || {
        sandbox
            .runyte(executable)
            .arg("--serve")
            .arg("note.txt")
            .current_dir(&root)
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", sandbox.cache_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    let mut first_host = ChildGuard(Some(spawn()));
    if !wait_for_endpoint(&mut first_host, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }
    let mut client = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    let _ = response(&mut client).await;
    let _ = response(&mut client).await;
    let _ = send_input(&mut client, KeyStroke::plain(KeyCode::Char('i'))).await;
    let _ = send_input(&mut client, InputEvent::Text("unsaved ".to_owned())).await;
    drop(client);
    first_host.0.as_mut().unwrap().kill().unwrap();
    first_host.0.as_mut().unwrap().wait().unwrap();
    first_host.0 = None;
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "base\n");

    let mut replacement = ChildGuard(Some(spawn()));
    assert!(wait_for_endpoint(&mut replacement, &endpoint).await);
    let mut control = None;
    for _ in 0..100 {
        match LocalClient::connect(&endpoint, geometry(), false).await {
            Ok(client) => {
                control = Some(client);
                break;
            }
            Err(_)
                if replacement
                    .0
                    .as_mut()
                    .unwrap()
                    .try_wait()
                    .unwrap()
                    .is_none() =>
            {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            Err(error) => panic!("replacement host did not recover its endpoint: {error:#}"),
        }
    }
    let mut control = control.expect("replacement host endpoint did not become ready");
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    shutdown(&mut control, ClientRequest::Shutdown).await;
    let status = tokio::task::spawn_blocking(move || replacement.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "base\n");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn sessions_list_rename_restart_and_resolve_by_id_name_or_directory() {
    let sandbox = TestSandbox::new();
    let root = project();
    let cwd_file = root.join("shell-cwd");
    fs::write(&cwd_file, []).unwrap();
    let cwd_file = cwd_file.to_str().unwrap();
    let executable = env!("CARGO_BIN_EXE_runyte");
    let spawn = || {
        sandbox
            .runyte(executable)
            .arg("--serve")
            .current_dir(&root)
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", sandbox.cache_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    let display_id = endpoint.id()[..12].to_owned();
    let listed_id = endpoint.id()[..ABBREVIATED_WORKSPACE_ID].to_owned();
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        % 1_000_000_007;
    let first_name = format!("managed-{unique}");
    let second_name = format!("restarted-{unique}");
    let third_name = format!("directory-{unique}");

    let mut original = ChildGuard(Some(spawn()));
    if !wait_for_endpoint(&mut original, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }
    assert_cli_success(&sandbox.run_cli(
        &root,
        &[
            "--cwd-file",
            cwd_file,
            "--session-rename",
            &display_id,
            &first_name,
        ],
    ));
    let listing = sandbox.run_cli(&root, &["--session-list"]);
    assert_cli_success(&listing);
    let listing = String::from_utf8(listing.stdout).unwrap();
    assert!(listing.contains("ID"));
    assert!(listing.contains("NAME"));
    assert!(listing.contains("DIRECTORY"));
    assert!(listing.contains(&listed_id), "{listing}");
    assert!(!listing.contains(endpoint.id()), "{listing}");
    assert!(listing.contains(&first_name));
    assert!(listing.contains(root.to_string_lossy().as_ref()));

    assert_cli_success(&sandbox.run_cli(&root, &["--session-rename", &first_name, &second_name]));
    assert_cli_success(&sandbox.run_cli(
        &root,
        &[
            "--session-rename",
            root.to_string_lossy().as_ref(),
            &third_name,
        ],
    ));
    assert_cli_success(&sandbox.run_cli(&root, &["--session-restart", &third_name]));
    let status = original.0.take().unwrap().wait().unwrap();
    assert!(status.success());
    let listing = sandbox.run_cli(&root, &["--cwd-file", cwd_file, "-l"]);
    assert_cli_success(&listing);
    let listing = String::from_utf8(listing.stdout).unwrap();
    assert!(listing.contains(&third_name));
    assert!(listing.contains(&listed_id), "{listing}");
    assert!(fs::read(cwd_file).unwrap().is_empty());

    // A host can remain live while its catalog rows are lost. Directory
    // selectors should still reach the endpoint owned by the project.
    for registry in [
        sandbox.runtime_dir().join("runyte/hosts"),
        sandbox.cache_dir().join("runyte/hosts"),
    ] {
        let registration = registry.join(format!("{}.json", endpoint.id()));
        let _ = fs::remove_file(registration);
    }

    assert_cli_success(
        &sandbox.run_cli(&root, &["--session-stop", root.to_string_lossy().as_ref()]),
    );
    for _ in 0..200 {
        if !endpoint.metadata().exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!endpoint.metadata().exists());

    let mut by_name = ChildGuard(Some(spawn()));
    assert!(wait_for_endpoint(&mut by_name, &endpoint).await);
    assert_eq!(
        endpoint.verify_for_connect().unwrap().name.as_deref(),
        Some(third_name.as_str())
    );
    assert_cli_success(&sandbox.run_cli(&root, &["--session-stop", &third_name]));
    assert!(by_name.0.take().unwrap().wait().unwrap().success());

    let mut by_id = ChildGuard(Some(spawn()));
    assert!(wait_for_endpoint(&mut by_id, &endpoint).await);
    assert_cli_success(&sandbox.run_cli(&root, &["--session-stop", &display_id]));
    assert!(by_id.0.take().unwrap().wait().unwrap().success());

    let stopped_listing = sandbox.run_cli(&root, &["--session-list"]);
    assert_cli_success(&stopped_listing);
    let stopped_listing = String::from_utf8(stopped_listing.stdout).unwrap();
    assert!(stopped_listing.contains("stopped"), "{stopped_listing}");
    assert!(
        !stopped_listing.contains('?'),
        "unavailable workspace fields should be blank: {stopped_listing}"
    );

    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_new_workspace_is_listed_and_resolved_by_its_default_directory_name() {
    let sandbox = TestSandbox::new();
    let root = project();
    let name = root.file_name().unwrap().to_str().unwrap().to_owned();
    let child = sandbox
        .bundled_runyte()
        .arg("--serve")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }
    assert_eq!(
        endpoint.verify_for_connect().unwrap().name.as_deref(),
        Some(name.as_str())
    );

    let listing = sandbox.run_cli(&root, &["-l"]);
    assert_cli_success(&listing);
    let listing = String::from_utf8(listing.stdout).unwrap();
    let row = listing
        .lines()
        .find(|line| line.contains(root.to_string_lossy().as_ref()))
        .unwrap_or_else(|| panic!("new workspace missing from listing:\n{listing}"));
    assert_eq!(row.split_whitespace().nth(1), Some(name.as_str()));

    assert_cli_success(&sandbox.run_cli(&root, &["--session-stop", &name]));
    assert!(child.0.take().unwrap().wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn restart_keeps_a_fallback_host_on_its_original_endpoint() {
    let sandbox = TestSandbox::new();
    let root = project();
    let cache = root.join("xdg-cache");
    let mut original = ChildGuard(Some(
        sandbox
            .bundled_runyte()
            .arg("--serve")
            .current_dir(&root)
            .env_remove("XDG_RUNTIME_DIR")
            .env("XDG_CACHE_HOME", &cache)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    let endpoint = LocalEndpoint::new(&root.join(".runyte"), &root).unwrap();
    if !wait_for_endpoint(&mut original, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let mut duplicate = ChildGuard(Some(
        sandbox
            .bundled_runyte()
            .arg("--serve")
            .current_dir(&root)
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", &cache)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    let mut duplicate_status = None;
    for _ in 0..200 {
        duplicate_status = duplicate.0.as_mut().unwrap().try_wait().unwrap();
        if duplicate_status.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let status = duplicate_status.expect("second endpoint accepted a duplicate project host");
    assert!(!status.success());
    duplicate.0.take();

    let selector = root.to_string_lossy();
    let restart = sandbox
        .bundled_runyte()
        .args(["--session-restart", selector.as_ref()])
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", &cache)
        .output()
        .unwrap();
    assert_cli_success(&restart);
    assert!(original.0.take().unwrap().wait().unwrap().success());
    let replacement_pid = endpoint.verify_for_connect().unwrap().pid;

    let shutdown = sandbox
        .bundled_runyte()
        .args(["--session-stop", selector.as_ref()])
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", &cache)
        .output()
        .unwrap();
    assert_cli_success(&shutdown);
    for _ in 0..200 {
        if !endpoint.metadata().exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(!endpoint.metadata().exists());
    // The endpoint is unpublished before the detached process flushes its
    // connections, diagnostic log, and registry cleanup. Wait for that
    // explicit process lifecycle boundary before deleting its project.
    wait_for_process_exit(replacement_pid).await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn an_exact_name_wins_over_another_hosts_id_prefix() {
    let sandbox = TestSandbox::new();
    let named_root = project();
    let prefixed_root = project();
    let endpoint = |root: &Path| {
        LocalEndpoint::discover_in_tree_with_runtime(
            &root.join(".runyte"),
            root,
            Some(sandbox.runtime_dir()),
        )
        .unwrap()
    };
    let named_endpoint = endpoint(&named_root);
    let prefixed_endpoint = endpoint(&prefixed_root);
    let name = &prefixed_endpoint.id()[..1];
    let spawn = |root: &Path| {
        ChildGuard(Some(
            sandbox
                .bundled_runyte()
                .arg("--serve")
                .current_dir(root)
                .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
                .env("XDG_CACHE_HOME", sandbox.cache_dir())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        ))
    };
    let mut named = spawn(&named_root);
    let mut prefixed = spawn(&prefixed_root);
    if !wait_for_endpoint(&mut named, &named_endpoint).await {
        fs::remove_dir_all(named_root).unwrap();
        fs::remove_dir_all(prefixed_root).unwrap();
        return;
    }
    assert!(wait_for_endpoint(&mut prefixed, &prefixed_endpoint).await);
    assert_cli_success(&sandbox.run_cli(
        &named_root,
        &["--session-rename", named_endpoint.id(), name],
    ));

    assert_cli_success(&sandbox.run_cli(&named_root, &["--session-stop", name]));
    assert!(named.0.take().unwrap().wait().unwrap().success());
    assert!(prefixed_endpoint.verify_for_connect().is_ok());
    assert_cli_success(
        &sandbox.run_cli(&prefixed_root, &["--session-stop", prefixed_endpoint.id()]),
    );
    assert!(prefixed.0.take().unwrap().wait().unwrap().success());

    fs::remove_dir_all(named_root).unwrap();
    fs::remove_dir_all(prefixed_root).unwrap();
}

#[tokio::test]
async fn an_unusable_cache_registry_falls_back_to_the_runtime_registry() {
    let sandbox = TestSandbox::new();
    let root = project();
    let unusable_cache = root.join("cache-is-a-file");
    fs::write(&unusable_cache, b"not a directory").unwrap();
    let mut host = ChildGuard(Some(
        sandbox
            .bundled_runyte()
            .arg("--serve")
            .current_dir(&root)
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", &unusable_cache)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut host, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    let listing = sandbox
        .bundled_runyte()
        .arg("--session-list")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", &unusable_cache)
        .output()
        .unwrap();
    assert_cli_success(&listing);
    assert!(
        String::from_utf8(listing.stdout)
            .unwrap()
            .contains(&endpoint.id()[..ABBREVIATED_WORKSPACE_ID])
    );

    let shutdown = sandbox
        .bundled_runyte()
        .arg("--session-stop")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", &unusable_cache)
        .output()
        .unwrap();
    assert_cli_success(&shutdown);
    assert!(host.0.take().unwrap().wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn session_list_json_reports_a_drawn_window_and_hosts_it_cannot_ask() {
    let sandbox = TestSandbox::new();
    let root = project();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    let mut host = ChildGuard(Some(
        sandbox
            .bundled_runyte()
            .arg("--serve")
            .current_dir(&root)
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", sandbox.cache_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    if !wait_for_endpoint(&mut host, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }
    assert_cli_success(&sandbox.run_cli(&root, &["--session-rename", endpoint.id(), "listed"]));
    let history = || fs::read(sandbox.cache_dir().join("runyte/workspaces.json")).ok();
    let before = history();
    let listed = |state: &str, attachment: serde_json::Value| {
        let deadline = Instant::now() + Duration::from_secs(15);
        let document = loop {
            let output = sandbox.run_cli(&root, &["--session-list", "--json"]);
            assert_cli_success(&output);
            assert_eq!(
                output.stdout.iter().filter(|byte| **byte == b'\n').count(),
                1
            );
            let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            // A running host may miss the listing's short limit on a busy
            // machine; only a host that stays silent is a failure.
            if state == "running"
                && document["sessions"][0]["state"] == "unresponsive"
                && Instant::now() < deadline
            {
                continue;
            }
            break document;
        };
        assert_eq!(
            document,
            serde_json::json!({
                "version": 1,
                "sessions": [{
                    "id": endpoint.id(),
                    "name": "listed",
                    "directory": root.canonicalize().unwrap(),
                    "state": state,
                    "attachment": attachment,
                }],
            })
        );
    };
    listed("running", serde_json::Value::Null);

    let mut window = LocalClient::connect_with_media(&endpoint, geometry(), true, false, true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut window).await,
        HostResponse::Welcome { .. }
    ));
    let frame = next_idle_frame(&mut window).await.id;
    window.send(&ClientRequest::Health).await.unwrap();
    let HostResponse::Health {
        attachment: Some(attachment),
        ..
    } = semantic_response_after(&mut window, None, "reading the attachment").await
    else {
        panic!("expected an attachment")
    };
    let attached =
        |drawn: bool| serde_json::json!({"id": attachment.id, "window": true, "drawn": drawn});
    listed("running", attached(false));

    window
        .send(&ClientRequest::FrameDrawn { frame })
        .await
        .unwrap();
    // The reply on this connection proves the confirmation was handled.
    window.send(&ClientRequest::Health).await.unwrap();
    assert!(matches!(
        semantic_response_after(&mut window, None, "confirming the drawn frame").await,
        HostResponse::Health { .. }
    ));
    listed("running", attached(true));

    // A paused host accepts connections, through the kernel, and answers none.
    let signal = |signal| {
        let pid = host.0.as_ref().unwrap().id() as libc::pid_t;
        // SAFETY: the fixture owns this unreaped child.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0);
    };
    signal(libc::SIGSTOP);
    listed("unresponsive", serde_json::Value::Null);
    signal(libc::SIGCONT);
    listed("running", attached(true));

    // The same host, published as if it spoke another protocol.
    let records = [
        endpoint.metadata().to_path_buf(),
        sandbox
            .runtime_dir()
            .join(format!("runyte/hosts/{}.json", endpoint.id())),
        sandbox
            .cache_dir()
            .join(format!("runyte/hosts/{}.json", endpoint.id())),
    ]
    .into_iter()
    .filter_map(|path| fs::read(&path).ok().map(|bytes| (path, bytes)))
    .collect::<Vec<_>>();
    for (path, bytes) in &records {
        let mut record: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        record["protocol"] = (runyte::protocol::VERSION - 1).into();
        fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
    }
    listed("incompatible", serde_json::Value::Null);
    for (path, bytes) in &records {
        fs::write(path, bytes).unwrap();
    }
    listed("running", attached(true));
    assert_eq!(
        history(),
        before,
        "listing for a program changed the history"
    );

    assert_cli_success(&sandbox.run_cli(&root, &["--session-stop", "listed"]));
    assert!(host.0.take().unwrap().wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}

/// Two callers may ask for a host at the same endpoint at once. The loser's
/// child exits immediately, because the winner already holds the endpoint's
/// identity lock, so a readiness poll that inspected the child before trying to
/// connect would report that race as a failure even though a host is serving.
#[tokio::test]
async fn racing_starts_for_one_workspace_both_reach_the_winning_host() {
    let sandbox = TestSandbox::new();
    let root = project();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    // Readiness belongs to the endpoint, not necessarily to the child that
    // this caller spawned. Record both child identities before exec so even
    // a caller whose child is still starting can be joined before teardown.
    let executables = ["first-host", "second-host"].map(|name| {
        let executable = sandbox.runtime_dir().join(name);
        std::os::unix::fs::symlink(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/stand-in"),
            &executable,
        )
        .unwrap();
        fs::write(
            executable.with_extension("behavior"),
            "printf '%s\\n' \"$$\" > \"$0.pid\"\nexec \"$RUNYTE_RACED_HOST\" \"$@\"\n",
        )
        .unwrap();
        executable
    });
    let startup = |executable: &Path| {
        sandbox
            .host_startup(executable, "raced")
            .with_env("RUNYTE_RACED_HOST", env!("CARGO_BIN_EXE_runyte"))
            .with_env("XDG_CACHE_HOME", sandbox.cache_dir())
            .with_envs(runyte::test_support::state_environment(
                std::path::Path::new(&(sandbox.cache_dir())),
            ))
            .with_env("XDG_CONFIG_HOME", sandbox.cache_dir())
    };

    let (first, second) = tokio::join!(
        start_detached_host(&endpoint, startup(&executables[0])),
        start_detached_host(&endpoint, startup(&executables[1])),
    );
    let outcome = first.and(second);
    let mut pids = Vec::new();
    for executable in &executables {
        let deadline = Instant::now() + HOST_RESPONSE_TIMEOUT;
        loop {
            if let Ok(text) = fs::read_to_string(executable.with_extension("pid"))
                && let Some(pid) = text
                    .strip_suffix('\n')
                    .and_then(|value| value.parse::<u32>().ok())
            {
                pids.push(pid);
                break;
            }
            assert!(
                Instant::now() < deadline,
                "racing host did not record its PID"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    if outcome.is_ok() {
        let winner = endpoint.verify_for_connect().unwrap().pid;
        assert!(pids.contains(&winner));
        // Keep the winner serving until the other child has failed its bind.
        // Otherwise a delayed child could publish a new host after the stop.
        for &pid in &pids {
            if pid != winner {
                wait_for_process_exit(pid).await;
            }
        }
    }

    // Shut the host down before asserting, so a failure cannot leave a stray
    // host holding this test's endpoint.
    let shutdown = sandbox.run_cli(&root, &["--session-stop"]);
    // ShuttingDown acknowledges the request, not process exit. Both children
    // must be reaped before their project or runtime storage is removed.
    for pid in pids {
        wait_for_process_exit(pid).await;
    }
    if outcome
        .as_ref()
        .is_err_and(|error| error.to_string().contains("Operation not permitted"))
    {
        fs::remove_dir_all(root).unwrap();
        return;
    }
    outcome.unwrap();
    assert_cli_success(&shutdown);
    fs::remove_dir_all(root).unwrap();
}

/// One attempt to reach a host may take two seconds. The time left to start it
/// is the limit when that is less.
#[tokio::test]
async fn a_host_that_does_not_answer_cannot_hold_a_start_past_its_limit() {
    let sandbox = TestSandbox::new();
    let root = project();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    // It accepts connections and says nothing.
    let _silent = match LocalServer::bind(&endpoint).await {
        Ok(server) => server,
        Err(error) if format!("{error:#}").contains("Operation not permitted") => return,
        Err(error) => panic!("{error:#}"),
    };
    let executable = sandbox.runtime_dir().join("stalled-host");
    std::os::unix::fs::symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/stand-in"),
        &executable,
    )
    .unwrap();
    fs::write(executable.with_extension("behavior"), "exec sleep 60\n").unwrap();
    let limit = Duration::from_millis(200);
    let started = Instant::now();
    let error = start_detached_host(
        &endpoint,
        sandbox
            .host_startup(&executable, "stalled")
            .with_start_limit(limit),
    )
    .await
    .unwrap_err()
    .to_string();
    let elapsed = started.elapsed();
    assert!(
        (limit..Duration::from_secs(2)).contains(&elapsed),
        "{elapsed:?}"
    );
    assert_eq!(
        error,
        "stalled workspace host did not answer within 0.2 seconds and was stopped"
    );
    fs::remove_dir_all(root).unwrap();
}

const PERSISTENT_LAUNCH_HELPER_ROOT: &str = "RUNYTE_PERSISTENT_LAUNCH_HELPER_ROOT";

#[test]
#[ignore = "subprocess helper for persistent_mode_starts_the_missing_workspace_before_it_reaches_a_terminal"]
fn persistent_launch_without_controlling_terminal_helper() {
    use std::os::unix::process::CommandExt as _;

    let Some(root) = std::env::var_os(PERSISTENT_LAUNCH_HELPER_ROOT).map(PathBuf::from) else {
        return;
    };
    // This helper is already a separate process, so changing its session does
    // not use a post-fork callback in the multithreaded test runner. The exec'd
    // client then has no /dev/tty for Crossterm to reopen.
    assert_ne!(
        unsafe { libc::setsid() },
        -1,
        "persistent launch helper could not detach its controlling terminal: {}",
        std::io::Error::last_os_error()
    );
    let error = Command::new(env!("CARGO_BIN_EXE_runyte"))
        .env_remove(runyte::workspace::parent::ENVIRONMENT)
        .arg("--mux")
        .current_dir(root)
        .exec();
    panic!("persistent launch helper could not exec Runyte: {error}");
}

/// `--mux` means "keep this workspace alive and show its TUI", which is
/// answerable whether or not one is running, so it starts the missing host
/// itself rather than failing at connect. This runs under the default
/// standalone `mode`, where the start used to be skipped entirely.
///
/// The helper starts a fresh session before it execs the client, so Crossterm
/// cannot reopen the test runner's `/dev/tty`. Entering raw mode therefore
/// fails after the host starts without taking over an interactive test run.
#[tokio::test]
async fn persistent_mode_starts_the_missing_workspace_before_it_reaches_a_terminal() {
    let sandbox = TestSandbox::new();
    let root = project();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();

    let persistent = bounded_output(
        sandbox
            .runyte(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "persistent_launch_without_controlling_terminal_helper",
                "--nocapture",
            ])
            .env(PERSISTENT_LAUNCH_HELPER_ROOT, &root)
            .current_dir(&root)
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", sandbox.cache_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
        "persistent launch helper",
    );
    let listing = sandbox.run_cli(&root, &["--session-list"]);

    // Stop before asserting, so a failing assertion cannot leave a stray host
    // holding this test's endpoint.
    let shutdown = sandbox.run_cli(&root, &["--session-stop"]);
    if persistent
        .stderr
        .windows("Operation not permitted".len())
        .any(|window| window == "Operation not permitted".as_bytes())
    {
        fs::remove_dir_all(root).unwrap();
        return;
    }
    assert_cli_success(&listing);
    let listed = String::from_utf8(listing.stdout).unwrap();
    assert!(
        listed.contains(&endpoint.id()[..ABBREVIATED_WORKSPACE_ID]) && listed.contains("running"),
        "--mux did not leave a running workspace\nlisting: {listed}\nstderr: {}",
        String::from_utf8_lossy(&persistent.stderr)
    );
    assert_cli_success(&shutdown);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn detached_host_keeps_the_requested_editor_directory_below_the_project_root() {
    let sandbox = TestSandbox::new();
    let root = project();
    let nested = root.join("nested");
    fs::create_dir(&nested).unwrap();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    let startup = sandbox
        .host_startup(env!("CARGO_BIN_EXE_runyte"), "nested")
        .with_working_directory(&nested)
        .with_env("XDG_CACHE_HOME", sandbox.cache_dir())
        .with_envs(runyte::test_support::state_environment(
            std::path::Path::new(&(sandbox.cache_dir())),
        ))
        .with_env("XDG_CONFIG_HOME", sandbox.cache_dir());
    if let Err(error) = start_detached_host(&endpoint, startup).await {
        if format!("{error:#}").contains("Operation not permitted") {
            fs::remove_dir_all(root).unwrap();
            return;
        }
        panic!("detached host did not start: {error:#}");
    }

    let mut client = LocalClient::connect_with_handoff(&endpoint, geometry(), true, true)
        .await
        .unwrap();
    let _ = response(&mut client).await;
    let frame = next_idle_frame(&mut client).await;
    let outcome = invoke_when_current(&mut client, "quit-here", frame).await;
    let detached_directory = match outcome {
        HostResponse::Detached { directory_bytes } => {
            directory_bytes.map(|path| runyte::workspace::transport::decode_path(path).unwrap())
        }
        HostResponse::CommandResult { .. } => {
            await_detached(&mut client, None, "waiting for quit-here to detach")
                .await
                .map(|path| runyte::workspace::transport::decode_path(path).unwrap())
        }
        response => panic!("expected quit-here result, got {response:?}"),
    };
    assert_eq!(detached_directory, Some(nested));

    let stopped = tokio::time::timeout(HOST_RESPONSE_TIMEOUT, async {
        while endpoint.metadata().exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    if stopped.is_err() {
        let _ = sandbox.run_cli(&root, &["--session-stop", "--force"]);
        panic!(":quit-here did not stop the persistent session");
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn detached_host_rejects_a_working_directory_outside_its_project_before_spawn() {
    let sandbox = TestSandbox::new();
    let root = project();
    let outside = root.with_extension("outside");
    fs::create_dir(&outside).unwrap();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    let startup = sandbox
        .host_startup(root.join("missing-runyte"), "outside")
        .with_working_directory(&outside);

    let error = start_detached_host(&endpoint, startup).await.unwrap_err();
    assert!(
        error
            .to_string()
            .contains("workspace host working directory")
    );
    assert!(error.to_string().contains("is outside project root"));
    assert!(!endpoint.metadata().exists());
    assert!(!endpoint.socket().exists());

    fs::remove_dir_all(outside).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn missing_startup_executable_is_diagnosed_as_a_replaced_client() {
    let sandbox = TestSandbox::new();
    let root = project();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    let missing = root.join("missing-runyte");

    let error = start_detached_host(&endpoint, HostStartup::new(&missing, "destination"))
        .await
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("cannot start destination workspace host"));
    assert!(message.contains(&missing.display().to_string()));
    assert!(message.contains("rebuilt, moved, or upgraded"), "{message}");

    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn an_existing_startup_target_keeps_the_generic_spawn_diagnosis() {
    let sandbox = TestSandbox::new();
    let root = project();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();

    let error = start_detached_host(&endpoint, HostStartup::new(&root, "destination"))
        .await
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("cannot start destination workspace host"));
    assert!(
        !message.contains("rebuilt, moved, or upgraded"),
        "{message}"
    );

    fs::remove_dir_all(root).unwrap();
}

/// A workspace whose root cannot be derived from the filesystem — no Git root
/// and no state directory — is resolved once, by the process that has a
/// terminal to ask on. A detached host is spawned with its stdin closed, so
/// rediscovering the project there would reach a prompt nothing can answer.
#[tokio::test]
async fn detached_host_serves_a_project_it_could_not_have_discovered() {
    let sandbox = TestSandbox::new();
    let root = plain_project();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    assert!(!root.join(".git").exists());
    assert!(!root.join(".runyte").exists());
    let startup = sandbox
        .host_startup(env!("CARGO_BIN_EXE_runyte"), "undiscoverable")
        .with_env("XDG_CACHE_HOME", sandbox.cache_dir())
        .with_envs(runyte::test_support::state_environment(
            std::path::Path::new(&(sandbox.cache_dir())),
        ))
        .with_env("XDG_CONFIG_HOME", sandbox.cache_dir());
    if let Err(error) = start_detached_host(&endpoint, startup).await {
        if format!("{error:#}").contains("Operation not permitted") {
            fs::remove_dir_all(root).unwrap();
            return;
        }
        panic!("detached host did not start: {error:#}");
    }

    let mut client = LocalClient::connect_with_handoff(&endpoint, geometry(), true, false)
        .await
        .unwrap();
    let _ = response(&mut client).await;
    let frame = response(&mut client).await;
    assert!(
        matches!(frame, HostResponse::Frame { .. }),
        "expected initial frame, got {frame:?}"
    );

    // The selector is given rather than left to the current directory: a
    // management command resolves its own project the same way the host would
    // have, and this one is deliberately standing in a directory that cannot
    // be resolved that way.
    assert_cli_success(&sandbox.run_cli(&root, &["--session-stop", root.to_str().unwrap()]));
    fs::remove_dir_all(root).unwrap();
}

/// `:quit-here` chooses a directory inside the host, while the file a shell
/// wrapper reads belongs to the client. The directory therefore has to travel
/// in a detach-shaped response even though a successful quit also stops the
/// host, and only for a client that said it can deliver one.
#[tokio::test]
async fn quit_here_reports_its_directory_to_a_handoff_capable_client() {
    let sandbox = TestSandbox::new();
    let root = project();
    fs::create_dir(root.join("nested")).unwrap();
    fs::write(root.join("nested/deep.txt"), "deep\n").unwrap();
    let child = sandbox
        .bundled_runyte()
        .arg("--serve")
        .arg("nested/deep.txt")
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    if !wait_for_endpoint(&mut child, &endpoint).await {
        fs::remove_dir_all(root).unwrap();
        return;
    }

    // A client without the capability is told the wrapper is required, and the
    // host stays attached rather than detaching with nothing to report.
    let mut plain = LocalClient::connect_with_handoff(&endpoint, geometry(), true, false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut plain).await,
        HostResponse::Welcome { .. }
    ));
    let frame = next_idle_frame(&mut plain).await;
    let outcome = match invoke_when_current(&mut plain, "quit-here", frame).await {
        HostResponse::CommandResult { outcome } => outcome,
        response => panic!("expected quit-here command result, got {response:?}"),
    };
    assert!(
        format!("{outcome:?}").contains("runyte()"),
        "unexpected quit-here outcome: {outcome:?}"
    );
    let plain_detached = detach(&mut plain, "detaching the client without handoff").await;
    assert_eq!(plain_detached, None);

    // A capable client receives the directory of the open file, not the root.
    let mut capable = LocalClient::connect_with_handoff(&endpoint, geometry(), true, true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut capable).await,
        HostResponse::Welcome { .. }
    ));
    let frame = next_idle_frame(&mut capable).await;
    assert!(matches!(
        invoke_when_current(&mut capable, "quit-here", frame).await,
        HostResponse::CommandResult { .. }
    ));
    let detached = await_detached(
        &mut capable,
        None,
        "waiting for the handoff-capable client to detach",
    )
    .await;
    assert_eq!(
        detached.map(|path| runyte::workspace::transport::decode_path(path).unwrap()),
        Some(root.join("nested"))
    );

    // The response performs the client-owned handoff, then the ordinary quit
    // lifecycle ends the clean persistent session.
    assert!(child.0.take().unwrap().wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn first_open_lsp_choice_is_host_owned_and_refusal_survives_restart() {
    use std::os::unix::fs::symlink;
    let sandbox = TestSandbox::new();
    let root = project();
    fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
    let server = sandbox.runtime.join("language-server");
    symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/stand-in"),
        &server,
    )
    .unwrap();
    // The checked-in stand-in sources <invoked-name>.behavior.
    fs::write(
        sandbox.runtime.join("language-server.behavior"),
        "printf started > lsp-started\nexit 1\n",
    )
    .unwrap();
    let config = sandbox.runtime.join("lsp.yaml");
    fs::write(
        &config,
        format!(
            "lsp:\n  enable: true\n  rust:\n    command: {}\n",
            server.display()
        ),
    )
    .unwrap();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    for first_visit in [true, false] {
        let process = sandbox
            .bundled_runyte()
            .args(["--serve", "--config"])
            .arg(&config)
            .arg("main.rs")
            .current_dir(&root)
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", sandbox.cache_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut child = ChildGuard(Some(process));
        assert!(wait_for_endpoint(&mut child, &endpoint).await);
        let mut client = LocalClient::connect(&endpoint, geometry(), true)
            .await
            .unwrap();
        assert!(matches!(
            response(&mut client).await,
            HostResponse::Welcome { .. }
        ));
        let initial = response(&mut client).await;
        let frame =
            wait_for_editor_frame(&mut client, initial, "workspace LSP permission", |frame| {
                frame
                    .overlays
                    .iter()
                    .any(|overlay| overlay.title == "Run language servers for this workspace?")
                    == first_visit
            })
            .await;
        assert!(!root.join("lsp-started").exists());
        if first_visit {
            assert_eq!(
                frame
                    .overlays
                    .iter()
                    .find(|overlay| overlay.title.starts_with("Run language servers"))
                    .unwrap()
                    .selected,
                Some(0)
            );
            let answer = send_input(&mut client, KeyStroke::plain(KeyCode::Enter)).await;
            wait_for_editor_frame(&mut client, answer, "remembered LSP refusal", |frame| {
                frame.overlays.is_empty()
            })
            .await;
        }
        // Detaching and reattaching retains the host's denied permission.
        detach(&mut client, "LSP permission detach").await;
        let (mut client, _) = connect_interactive_when_available(&endpoint, geometry()).await;
        let initial = response(&mut client).await;
        wait_for_editor_frame(&mut client, initial, "reattached LSP refusal", |frame| {
            frame.overlays.is_empty()
        })
        .await;
        assert!(!root.join("lsp-started").exists());
        if !first_visit {
            // A later, explicit temporary grant starts the configured process.
            for ch in ":lsp-trust".chars() {
                let _ = send_input(&mut client, KeyStroke::plain(KeyCode::Char(ch))).await;
            }
            let opened = send_input(&mut client, KeyStroke::plain(KeyCode::Enter)).await;
            wait_for_editor_frame(&mut client, opened, "LSP permission command", |frame| {
                frame
                    .overlays
                    .iter()
                    .any(|o| o.title.starts_with("Run language servers"))
            })
            .await;
            let _ = send_input(&mut client, KeyStroke::plain(KeyCode::Down)).await;
            let granted = send_input(&mut client, KeyStroke::plain(KeyCode::Enter)).await;
            wait_for_editor_frame(
                &mut client,
                granted,
                "LSP process launch after approval",
                |_| root.join("lsp-started").exists(),
            )
            .await;
        }
        shutdown(&mut client, ClientRequest::Shutdown).await;
        let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
            .await
            .unwrap()
            .unwrap();
        assert!(status.success());
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn plugin_completion_while_detached_and_reattachment_keep_one_process() {
    let sandbox = TestSandbox::new();
    let root = project();
    let program = sandbox.runtime.join("plugin-worker");
    std::os::unix::fs::symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/stand-in"),
        &program,
    )
    .unwrap();
    fs::write(sandbox.runtime.join("plugin-worker.behavior"), r#"
printf 'started\n' >> "$0.starts"
printf '%s\n' "$$" > "$0.pid"
read -r hello
printf '%s\n' '{"type":"register","version":"runyte-1","runyte":">=0.0.0, <18446744073709551615.0.0","name":"Detached text edit","required_features":[],"optional_features":[],"required_capabilities":["text"],"optional_capabilities":[],"commands":[{"name":"upper","description":"Uppercase selections","context":"buffer"}]}'
read -r registered
printf 'ready\n' > "$0.ready"
while read -r message; do
    case "$message" in
        *'"method":"command.invoke"'*)
            buffer=${message#*\"buffer\":\"}; buffer=${buffer%%\"*}
            revision=${message#*\"buffer_revision\":\"}; revision=${revision%%\"*}
            invocation=${message#*\"id\":\"}; invocation=${invocation%%\"*}
            printf 'invoked\n' > "$0.invoked"
            while [ ! -e "$0.release" ]; do sleep 0.01; done
            printf '{"type":"request","id":"p:1","method":"buffer.edit","params":{"buffer":"%s","expected_revision":"%s","changes":[{"from":0,"to":5,"text":"BASE\\n"}]}}\n' "$buffer" "$revision"
            ;;
        *'"type":"response","id":"p:1"'*)
            case "$message" in *'"error"'*) exit 2;; esac
            printf '{"type":"response","id":"%s","result":{}}\n' "$invocation"
            ;;
    esac
done
"#).unwrap();
    fs::write(sandbox.cache.join("runyte/config.yaml"), format!(
        "lsp:\n  enable: false\nplugins:\n  - id: case\n    enabled: true\n    api: runyte-1\n    runyte: \">=0.0.0, <18446744073709551615.0.0\"\n    capabilities: [text]\n    executable: {}\n    bindings:\n      upper: F12\n", program.display()
    )).unwrap();
    let child = sandbox
        .bundled_runyte()
        .args(["--serve", "note.txt"])
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    assert!(wait_for_endpoint(&mut child, &endpoint).await);
    let deadline = Instant::now() + HOST_RESPONSE_TIMEOUT;
    while !sandbox.runtime.join("plugin-worker.ready").exists() {
        assert!(Instant::now() < deadline, "plugin did not register");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mut first = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut first).await,
        HostResponse::Welcome { .. }
    ));
    let _ = response(&mut first).await;
    let _ = send_input(&mut first, KeyStroke::plain(KeyCode::Char('%'))).await;
    let _ = send_input(&mut first, KeyStroke::parse("F12").unwrap()).await;
    let deadline = Instant::now() + HOST_RESPONSE_TIMEOUT;
    while !sandbox.runtime.join("plugin-worker.invoked").exists() {
        assert!(Instant::now() < deadline, "plugin was not invoked");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    detach(&mut first, "detaching during plugin work").await;
    fs::write(sandbox.runtime.join("plugin-worker.release"), "continue").unwrap();
    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    wait_for_session_preview(&mut control, "plugin result while detached", |preview| {
        preview
            .panes
            .iter()
            .any(|pane| pane.lines.iter().any(|line| line.contains("BASE")))
    })
    .await;
    let (mut attached, _) = connect_interactive_when_available(&endpoint, geometry()).await;
    let frame = response(&mut attached).await;
    assert!(frame_text(&frame).contains("BASE"));
    assert_eq!(
        fs::read_to_string(sandbox.runtime.join("plugin-worker.starts")).unwrap(),
        "started\n"
    );
    let _ = send_input(&mut attached, KeyStroke::plain(KeyCode::Char('u'))).await;
    detach(&mut attached, "detaching after plugin undo").await;
    wait_for_session_preview(&mut control, "single-step plugin undo", |preview| {
        preview
            .panes
            .iter()
            .any(|pane| pane.lines.iter().any(|line| line.contains("base")))
    })
    .await;
    assert_cli_success(&sandbox.run_cli(&root, &["--session-stop"]));
    assert!(child.0.as_mut().unwrap().try_wait().unwrap().is_some());
    let plugin_pid: libc::pid_t = fs::read_to_string(sandbox.runtime.join("plugin-worker.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // Signal zero only observes the fixture's child: it must already be reaped.
    assert_eq!(unsafe { libc::kill(plugin_pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "base\n");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn pipe_completion_while_detached_and_reattachment_keep_one_invocation() {
    let sandbox = TestSandbox::new();
    let root = project();
    let program = sandbox.runtime.join("pipe-worker");
    std::os::unix::fs::symlink(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/stand-in"),
        &program,
    )
    .unwrap();
    fs::write(
        sandbox.runtime.join("pipe-worker.behavior"),
        r#"
printf 'started\n' >> "$0.starts"
printf 'invoked\n' > "$0.invoked"
while [ ! -e "$0.release" ]; do sleep 0.01; done
tr 'a-z' 'A-Z'
"#,
    )
    .unwrap();
    let child = sandbox
        .bundled_runyte()
        .args(["--serve", "note.txt"])
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    assert!(wait_for_endpoint(&mut child, &endpoint).await);
    let mut first = LocalClient::connect(&endpoint, geometry(), true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut first).await,
        HostResponse::Welcome { .. }
    ));
    let _ = response(&mut first).await;
    let _ = send_input(&mut first, KeyStroke::plain(KeyCode::Char('%'))).await;
    first.send(&ClientRequest::Resynchronize).await.unwrap();
    let selected = next_complete_frame(&mut first).await;
    let command = format!("'{}'", program.display());
    let result =
        invoke_with_argument_when_current(&mut first, "pipe", Some(&command), selected).await;
    assert!(matches!(result, HostResponse::CommandResult { .. }));
    let deadline = Instant::now() + HOST_RESPONSE_TIMEOUT;
    while !sandbox.runtime.join("pipe-worker.invoked").exists() {
        assert!(Instant::now() < deadline, "pipe was not invoked");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    detach(&mut first, "detaching during pipe work").await;
    fs::write(sandbox.runtime.join("pipe-worker.release"), "continue").unwrap();
    let mut control = LocalClient::connect(&endpoint, geometry(), false)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut control).await,
        HostResponse::Welcome { .. }
    ));
    wait_for_session_preview(&mut control, "pipe result while detached", |preview| {
        preview
            .panes
            .iter()
            .any(|pane| pane.lines.iter().any(|line| line.contains("BASE")))
    })
    .await;
    let (mut attached, _) = connect_interactive_when_available(&endpoint, geometry()).await;
    let frame = response(&mut attached).await;
    assert!(frame_text(&frame).contains("BASE"));
    assert_eq!(
        fs::read_to_string(sandbox.runtime.join("pipe-worker.starts")).unwrap(),
        "started\n"
    );
    let _ = send_input(&mut attached, KeyStroke::plain(KeyCode::Char('u'))).await;
    detach(&mut attached, "detaching after pipe undo").await;
    wait_for_session_preview(&mut control, "single-step pipe undo", |preview| {
        preview
            .panes
            .iter()
            .any(|pane| pane.lines.iter().any(|line| line.contains("base")))
    })
    .await;
    shutdown(&mut control, ClientRequest::Shutdown).await;
    let status = tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
        .await
        .unwrap()
        .unwrap();
    assert!(status.success());
    assert_eq!(fs::read_to_string(root.join("note.txt")).unwrap(), "base\n");
    fs::remove_dir_all(root).unwrap();
}

#[path = "persistent_host/plugin_examples.rs"]
mod plugin_examples;
#[path = "persistent_host/plugin_stable.rs"]
mod plugin_stable;

#[tokio::test]
async fn terminal_edition_host_accepts_preview_from_a_window_attachment() {
    let sandbox = TestSandbox::new();
    let root = project();
    let child = sandbox
        .bundled_runyte()
        .args(["--serve", "note.txt"])
        .current_dir(&root)
        .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
        .env("XDG_CACHE_HOME", sandbox.cache_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut child = ChildGuard(Some(child));
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        &root,
        Some(sandbox.runtime_dir()),
    )
    .unwrap();
    assert!(wait_for_endpoint(&mut child, &endpoint).await);
    let mut window = LocalClient::connect_with_media(&endpoint, geometry(), true, false, true)
        .await
        .unwrap();
    assert!(matches!(
        response(&mut window).await,
        HostResponse::Welcome { .. }
    ));
    let initial = next_complete_frame(&mut window).await;
    assert!(matches!(
        invoke_when_current(&mut window, "preview", initial).await,
        HostResponse::CommandResult { .. }
    ));
    window.send(&ClientRequest::Resynchronize).await.unwrap();
    let first = response(&mut window).await;
    let frame = wait_for_editor_frame(
        &mut window,
        first,
        "window preview served by a terminal-edition host",
        |frame| {
            frame.editor.panes.iter().any(|pane| {
                pane.preview.as_ref().is_some_and(|preview| {
                    runyte::document_preview::DocumentPreview::try_from(preview.clone())
                        .unwrap()
                        .text
                        == "base\n"
                })
            })
        },
    )
    .await;
    assert!(frame.editor.panes.iter().any(|pane| pane.preview.is_some()));
    // The correlation response must reflect earlier inputs, including an
    // ignored key, rather than an unrelated queued visual frame.
    for (serial, code, expected) in [
        (1, KeyCode::Char(':'), runyte::command::Mode::Command),
        (2, KeyCode::Escape, runyte::command::Mode::Normal),
        (3, KeyCode::Function(24), runyte::command::Mode::Normal),
    ] {
        window
            .send(&ClientRequest::Input {
                event: InputEvent::Key(KeyStroke::plain(code)).into(),
                repeated: false,
                presented_frame: Some(frame.id),
            })
            .await
            .unwrap();
        window
            .send(&ClientRequest::InputBarrier { serial })
            .await
            .unwrap();
        let mut acknowledged = false;
        for _ in 0..16 {
            if let HostResponse::InputBarrier {
                serial: received,
                frame: after,
            } = response(&mut window).await
            {
                assert_eq!(received, serial);
                let mode: runyte::command::Mode = after.editor.mode.into();
                assert_eq!(mode, expected);
                assert!(after.id > frame.id);
                acknowledged = true;
                break;
            }
        }
        assert!(acknowledged, "input barrier did not complete");
    }
    detach(&mut window, "window preview captured").await;
    let (mut terminal, _) = connect_interactive_when_available(&endpoint, geometry()).await;
    let initial = next_complete_frame(&mut terminal).await;
    let outcome = invoke_when_current(&mut terminal, "preview", initial).await;
    assert!(
        matches!(outcome, HostResponse::CommandResult {
        outcome: runyte::protocol::CommandOutcome::UserError(ref message)
    } if message == ":preview needs the Runyte window: use the desktop edition with --window"),
        "{outcome:?}"
    );
    shutdown(&mut terminal, ClientRequest::Shutdown).await;
    assert!(
        tokio::task::spawn_blocking(move || child.0.take().unwrap().wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    fs::remove_dir_all(root).unwrap();
}

/// Models the host's acknowledgement, early unpublication, and late cleanup
/// as separate barriers. The executable is this compiled test binary.
#[tokio::test]
#[ignore = "subprocess fixture"]
async fn delayed_stop_host_helper() {
    use runyte::workspace::transport::{LocalServer, PROTOCOL_VERSION, ServerEvent};
    let Some(root) = std::env::var_os("RUNYTE_STOP_FIXTURE_ROOT").map(PathBuf::from) else {
        return;
    };
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap());
    let endpoint =
        LocalEndpoint::discover_in_tree_with_runtime(&root.join(".runyte"), &root, Some(&runtime))
            .unwrap();
    let mut server = LocalServer::bind(&endpoint).await.unwrap();
    let mut clients = std::collections::HashMap::new();
    while let Some(event) = server.recv().await {
        match event {
            ServerEvent::Connected { id, responses, .. } => {
                if root.join("stale-metadata").exists() {
                    let mut metadata: serde_json::Value =
                        serde_json::from_slice(&fs::read(endpoint.metadata()).unwrap()).unwrap();
                    metadata["pid"] = std::process::id().into();
                    fs::write(endpoint.metadata(), serde_json::to_vec(&metadata).unwrap()).unwrap();
                }
                responses
                    .send(HostResponse::Welcome {
                        protocol: PROTOCOL_VERSION,
                        pid: std::process::id(),
                        features: vec![
                            runyte::protocol::FeatureGroup::Control,
                            runyte::protocol::FeatureGroup::Buffers,
                            runyte::protocol::FeatureGroup::Wait,
                        ],
                        host_version: env!("CARGO_PKG_VERSION").into(),
                    })
                    .await
                    .unwrap();
                clients.insert(id, responses);
            }
            ServerEvent::Request {
                id,
                request: ClientRequest::Health,
            } => {
                clients[&id]
                    .send(HostResponse::Health {
                        plugin_jobs: 0,
                        activity_leases: 0,
                        activities: Box::new([]),
                        protocol: PROTOCOL_VERSION,
                        pid: std::process::id(),
                        interactive_attached: false,
                        unsaved_buffers: 0,
                        open_buffers: 0,
                        pending_wait_requests: 0,
                        live_terminals: 0,
                        terminal_sessions: 0,
                        terminal_line_activity_unix_seconds: None,
                        unread_terminals: 0,
                        terminal_bell: false,
                        attachment: None,
                    })
                    .await
                    .unwrap();
            }
            ServerEvent::Request {
                id,
                request: ClientRequest::Shutdown | ClientRequest::ForceShutdown,
            } => {
                clients[&id].send(HostResponse::ShuttingDown).await.unwrap();
                endpoint.cleanup().unwrap();
                fs::write(root.join("acknowledged"), "").unwrap();
                let deadline = Instant::now() + Duration::from_secs(30);
                while !root.join("release").exists() {
                    assert!(
                        Instant::now() < deadline,
                        "cleanup barrier was not released"
                    );
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                fs::create_dir_all(root.join("late-state")).unwrap();
                fs::write(root.join("late-state/flushed"), "finished").unwrap();
                break;
            }
            _ => {}
        }
    }
}

#[tokio::test]
async fn session_stop_waits_past_acknowledgement_and_endpoint_cleanup() {
    for (force, all, timeout, replacement) in [
        (false, false, false, false),
        (true, false, false, false),
        (false, true, false, false),
        (true, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        let sandbox = TestSandbox::new();
        let root = project();
        let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
            &root.join(".runyte"),
            &root,
            Some(sandbox.runtime_dir()),
        )
        .unwrap();
        let mut host = ChildGuard(Some(
            sandbox
                .runyte(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--exact",
                    "delayed_stop_host_helper",
                    "--nocapture",
                ])
                .env("RUNYTE_STOP_FIXTURE_ROOT", &root)
                .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
                .env("XDG_CACHE_HOME", sandbox.cache_dir())
                .current_dir(&root)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        ));
        assert!(wait_for_endpoint(&mut host, &endpoint).await);
        if replacement {
            // Model the metadata/handshake boundary during replacement: the
            // metadata initially names a still-live old owner, but the control
            // connection is served by the new owner. Waiting on metadata would
            // incorrectly wait on this test process instead of the stopped host.
            fs::write(root.join("stale-metadata"), "").unwrap();
            let mut metadata: serde_json::Value =
                serde_json::from_slice(&fs::read(endpoint.metadata()).unwrap()).unwrap();
            metadata["pid"] = std::process::id().into();
            fs::write(endpoint.metadata(), serde_json::to_vec(&metadata).unwrap()).unwrap();
        }
        let mut command = sandbox.bundled_runyte();
        if all {
            command.args(["--session-stop-all", "--include-hidden"]);
        } else {
            command.arg("--session-stop").arg(&root);
        }
        command
            .env("XDG_RUNTIME_DIR", sandbox.runtime_dir())
            .env("XDG_CACHE_HOME", sandbox.cache_dir())
            .current_dir(&root)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if force {
            command.arg("--force");
        }
        let mut stop = ChildGuard(Some(command.spawn().unwrap()));
        let deadline = Instant::now() + HOST_RESPONSE_TIMEOUT;
        while !root.join("acknowledged").exists() {
            if stop.0.as_mut().unwrap().try_wait().unwrap().is_some() {
                let output = stop.0.take().unwrap().wait_with_output().unwrap();
                panic!(
                    "stop exited before request: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            assert!(
                Instant::now() < deadline,
                "stop request never reached fixture"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!endpoint.metadata().exists());
        // Give the CLI an opportunity to return incorrectly while cleanup is
        // held. Release and reap the fixture even when the assertion will fail.
        tokio::time::sleep(Duration::from_millis(250)).await;
        let returned_early = stop.0.as_mut().unwrap().try_wait().unwrap().is_some();
        if timeout {
            let deadline = Instant::now() + Duration::from_secs(20);
            while stop.0.as_mut().unwrap().try_wait().unwrap().is_none() {
                assert!(
                    Instant::now() < deadline,
                    "stop did not bound its shutdown wait"
                );
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        fs::write(root.join("release"), "").unwrap();
        let output = bounded_output(stop.0.take().unwrap(), "session stop");
        let host_exited = host.0.as_mut().unwrap().try_wait().unwrap().is_some();
        assert!(host.0.take().unwrap().wait().unwrap().success());
        assert_eq!(
            fs::read_to_string(root.join("late-state/flushed")).unwrap(),
            "finished"
        );
        fs::remove_dir_all(&root).unwrap();
        if timeout {
            assert!(!output.status.success());
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("accepted the stop but was still exiting after 15 seconds")
            );
        } else {
            assert_cli_success(&output);
            assert!(host_exited, "session stop returned before the host exited");
        }
        assert!(
            !returned_early,
            "session stop returned before host cleanup (force={force})"
        );
    }
}
