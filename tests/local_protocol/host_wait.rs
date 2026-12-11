// SPDX-License-Identifier: MPL-2.0

//! Waiting for a session host that takes long to start, from the command line
//! and from an attached client.
//!
//! A test holds the lock a host takes before it publishes its endpoint, so that
//! the host starts, but cannot finish until the test lets it. Or it suspends a
//! host that has published, so that this accepts connections and answers none.

use super::*;
use runyte::workspace::transport::{FeatureGroup, LocalServer, PROTOCOL_VERSION, ServerEvent};
use std::{
    io::Write as _,
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
};

const COMMAND_LINE_NOTICE: &str = "waiting for the session host; press Ctrl-C to stop waiting";
const CLIENT_NOTICE: &str = "Waiting for the session host of";
const CLIENT_HINT: &str = "Press Esc or Ctrl-C to stop waiting.";
/// Ctrl-w a, which visits running sessions only.
const PREVIOUS_SESSION: &[u8] = b"\x17a";
/// Beside the limit, a client has five seconds to attach, and a last chance.
const PAST_A_LIMIT_OF_ONE_SECOND: Duration = Duration::from_secs(9);
const START_LIMIT: &str = "RUNYTE_TEST_HOST_START_LIMIT";
const ENTER_ALTERNATE_SCREEN: &str = "\u{1b}[?1049h";

fn endpoint(root: &Path) -> LocalEndpoint {
    LocalEndpoint::discover_in_tree_with_runtime(
        &root.join(".runyte"),
        root,
        Some(test_runtime_dir()),
    )
    .unwrap()
}

/// Keeps any host of one project from publishing its endpoint.
struct HeldHost(File);

impl HeldHost {
    fn new(root: &Path) -> Self {
        let registry = test_runtime_dir().join("runyte/hosts");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&registry)
            .unwrap();
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(registry.join(format!(".host-{}.lock", endpoint(root).id())))
            .unwrap();
        // SAFETY: the descriptor is live and owned by `lock`.
        assert_eq!(unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX) }, 0);
        Self(lock)
    }

    fn release(self) {}
}

impl Drop for HeldHost {
    fn drop(&mut self) {
        // Unlocked rather than only closed: a child another test is forking
        // holds a copy of the descriptor until it execs.
        // SAFETY: the descriptor is live and owned by this value.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// Keeps a process from running until this is dropped.
pub(super) struct Suspended(u32);

impl Suspended {
    pub(super) fn new(pid: u32) -> Self {
        // SAFETY: `pid` names a process this test started and has not reaped.
        assert_eq!(unsafe { libc::kill(pid as libc::pid_t, libc::SIGSTOP) }, 0);
        Self(pid)
    }
}

impl Drop for Suspended {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { libc::kill(self.0 as libc::pid_t, libc::SIGCONT) };
    }
}

/// A host that is already running.
async fn running_host(root: &Path) -> ChildGuard {
    start_host_opening(root, &endpoint(root), None)
        .await
        .expect("this test needs sockets, which the others here need too")
}

/// Whether the host of one project answers with or without a terminal. `false`
/// also when it does not answer in time: one that was suspended first has the
/// connections of other tests' hosts to serve, and refuses some if they last.
async fn is_attached(root: &Path, expected: bool) -> bool {
    let Ok(mut control) = try_connect_control(&endpoint(root)).await else {
        return false;
    };
    if control.send(&ClientRequest::Health).await.is_err() {
        return false;
    }
    let health = tokio::time::timeout(HOST_RESPONSE_TIMEOUT, control.recv()).await;
    matches!(
        health,
        Ok(Ok(Some(HostResponse::Health { interactive_attached, .. })))
            if interactive_attached == expected
    )
}

async fn wait_for_attachment(root: &Path, expected: bool) {
    let deadline = Instant::now() + ASYNC_STATE_TIMEOUT;
    while !is_attached(root, expected).await {
        assert!(
            Instant::now() < deadline,
            "{} never had an attachment: {expected}",
            root.display()
        );
        tokio::time::sleep(ASYNC_STATE_POLL_INTERVAL).await;
    }
}

/// A `runyte` command in one project, with fixture-owned storage, and with more
/// time for its host than any disk should need.
fn runyte_in(root: &Path) -> Command {
    let mut command = bundled_runyte();
    command
        .current_dir(root)
        .env("XDG_RUNTIME_DIR", test_runtime_dir())
        .env("XDG_CACHE_HOME", test_cache_dir())
        .env(START_LIMIT, "120");
    command
}

/// Waits until a command says in `errors`, its standard error, that it waits.
pub(super) async fn wait_for_command_line_notice(errors: &Path) {
    let deadline = Instant::now() + ASYNC_STATE_TIMEOUT;
    while !fs::read_to_string(errors)
        .unwrap_or_default()
        .contains(COMMAND_LINE_NOTICE)
    {
        assert!(Instant::now() < deadline, "the wait was never explained");
        tokio::time::sleep(ASYNC_STATE_POLL_INTERVAL).await;
    }
}

/// The host that `client` has started for a project and is waiting for.
async fn host_of(client: &mut Child, root: &Path) -> u32 {
    let project = format!("--detached-host --project-root {} ", root.display());
    let deadline = Instant::now() + ASYNC_STATE_TIMEOUT;
    loop {
        let processes = Command::new("ps")
            .args(["-axwwo", "pid=,ppid=,command="])
            .output()
            .unwrap();
        let host = String::from_utf8_lossy(&processes.stdout)
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                let pid = fields.next()?.parse().ok()?;
                let parent: u32 = fields.next()?.parse().ok()?;
                (parent == client.id() && line.contains(&project)).then_some(pid)
            });
        if let Some(host) = host {
            return host;
        }
        if let Some(status) = client.try_wait().unwrap() {
            panic!("the client exited before it started a host: {status}");
        }
        assert!(Instant::now() < deadline, "the client started no host");
        tokio::time::sleep(ASYNC_STATE_POLL_INTERVAL).await;
    }
}

async fn host_ended(pid: u32) {
    let deadline = Instant::now() + ASYNC_STATE_TIMEOUT;
    while process_is_running(pid) {
        assert!(
            Instant::now() < deadline,
            "the interrupted start left its host running: {}",
            live_process_state(pid)
        );
        tokio::time::sleep(ASYNC_STATE_POLL_INTERVAL).await;
    }
}

fn signal(client: &Child, signal: libc::c_int) {
    // SAFETY: `client.id()` names this test's live child process.
    assert_eq!(unsafe { libc::kill(client.id() as libc::pid_t, signal) }, 0);
}

fn press(terminal: &mut File, keys: &[u8]) {
    terminal.write_all(keys).unwrap();
    terminal.flush().unwrap();
}

fn stop_session(root: &Path) {
    let stopped = runyte_in(root)
        .args(["--session-stop", "--force"])
        .output()
        .unwrap();
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
}

fn assert_same_terminal(actual: &libc::termios, expected: &libc::termios) {
    assert_eq!(actual.c_iflag, expected.c_iflag);
    assert_eq!(actual.c_oflag, expected.c_oflag);
    assert_eq!(actual.c_lflag, expected.c_lflag);
}

#[tokio::test]
async fn interrupting_one_slow_start_stops_its_host_and_lets_another_client_have_the_session() {
    let root = project();
    let held = HeldHost::new(&root);
    let (client, mut terminal, initial) =
        spawn_in_pty_with_initial_termios(runyte_in(&root).arg("--mux"));
    let mut client = ChildGuard(Some(client));
    let output = capture_terminal_output(&terminal);
    let host = host_of(client.0.as_mut().unwrap(), &root).await;
    let (other, mut other_terminal) = spawn_in_pty(runyte_in(&root).arg("--mux"));
    let mut other = ChildGuard(Some(other));
    let other_output = capture_terminal_output(&other_terminal);
    host_of(other.0.as_mut().unwrap(), &root).await;

    wait_for_terminal_screen(&output, COMMAND_LINE_NOTICE).await;
    press(&mut terminal, b"\x03");
    let status = wait_child(client.0.as_mut().unwrap()).await;
    assert_eq!(status.code(), Some(128 + libc::SIGINT));
    assert_same_terminal(&terminal_attributes(terminal.as_raw_fd()), &initial);
    let raw = terminal_output_at_exit(&output).await;
    assert!(!raw.contains(ENTER_ALTERNATE_SCREEN), "{raw:?}");
    host_ended(host).await;

    held.release();
    wait_for_terminal_screen(&other_output, "(Git root)").await;
    type_colon_command(&mut other_terminal, "detach");
    assert!(wait_child(other.0.as_mut().unwrap()).await.success());
    stop_session(&root);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_slow_wait_keeps_its_notice_out_of_standard_output_and_obeys_a_signal() {
    let root = project();
    let _held = HeldHost::new(&root);
    let notice = root.with_extension("stderr");
    let mut client = ChildGuard(Some(
        runyte_in(&root)
            .args(["--wait", "note.txt"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(File::create(&notice).unwrap()))
            .spawn()
            .unwrap(),
    ));
    let host = host_of(client.0.as_mut().unwrap(), &root).await;
    wait_for_command_line_notice(&notice).await;
    signal(client.0.as_ref().unwrap(), libc::SIGTERM);
    let status = wait_child(client.0.as_mut().unwrap()).await;
    assert_eq!(status.code(), Some(128 + libc::SIGTERM));
    let mut stdout = String::new();
    let mut pipe = client.0.as_mut().unwrap().stdout.take().unwrap();
    pipe.read_to_string(&mut stdout).unwrap();
    assert_eq!(stdout, "");
    host_ended(host).await;
    assert!(!endpoint(&root).metadata().exists());
    fs::remove_file(notice).unwrap();
    fs::remove_dir_all(root).unwrap();
}

/// A client attached to one project, about to switch to another.
struct Switching {
    root: PathBuf,
    destination: PathBuf,
    /// Keeps the destination's host from finishing its start.
    held: Option<HeldHost>,
    client: ChildGuard,
    terminal: File,
    initial: libc::termios,
    output: SharedTerminalCapture,
}

impl Switching {
    async fn new() -> Self {
        let (root, destination) = (project(), project());
        let held = HeldHost::new(&destination);
        let mut client = runyte_in(&root);
        client.arg("--mux");
        Self::with(root, destination, Some(held), client).await
    }

    async fn with(
        root: PathBuf,
        destination: PathBuf,
        held: Option<HeldHost>,
        mut client: Command,
    ) -> Self {
        let (client, terminal, initial) = spawn_in_pty_with_initial_termios(&mut client);
        let output = capture_terminal_output(&terminal);
        wait_for_terminal_screen(&output, "(Git root)").await;
        Self {
            root,
            destination,
            held,
            client: ChildGuard(Some(client)),
            terminal,
            initial,
            output,
        }
    }

    /// Waits until the client is attached to one project, and to no other.
    async fn arrives_at(&mut self, root: &Path) {
        wait_for_attachment(root, true).await;
        self.see("R U N Y T E").await;
    }

    fn ask_for_destination(&mut self) {
        type_colon_command(
            &mut self.terminal,
            &format!("session-attach {}", self.destination.display()),
        );
    }

    /// Switches, and returns the host this starts for the destination.
    async fn switch(&mut self) -> u32 {
        self.ask_for_destination();
        self.host().await
    }

    async fn host(&mut self) -> u32 {
        host_of(self.client.0.as_mut().unwrap(), &self.destination).await
    }

    async fn see(&self, text: &str) {
        wait_for_terminal_screen(&self.output, text).await;
    }

    async fn detach(&mut self) {
        type_colon_command(&mut self.terminal, "detach");
        assert!(wait_child(self.client.0.as_mut().unwrap()).await.success());
    }

    fn clean_up(self) {
        stop_session(&self.root);
        fs::remove_dir_all(self.root).unwrap();
        fs::remove_dir_all(self.destination).unwrap();
    }
}

#[tokio::test]
async fn interrupting_a_slow_switch_stops_its_host_and_returns_to_the_source() {
    for interrupt in [b"\x1b", b"\x03"] {
        let mut switching = Switching::new().await;
        let host = switching.switch().await;
        switching.see(CLIENT_NOTICE).await;
        switching.see(CLIENT_HINT).await;
        press(&mut switching.terminal, interrupt);
        switching.see("stopped waiting for the session host").await;
        host_ended(host).await;
        assert!(!endpoint(&switching.destination).metadata().exists());
        // The source takes input again, and a second try is possible.
        let host = switching.switch().await;
        switching.see(CLIENT_NOTICE).await;
        press(&mut switching.terminal, interrupt);
        switching.see("stopped waiting for the session host").await;
        host_ended(host).await;
        switching.detach().await;
        switching.clean_up();
    }
}

#[tokio::test]
async fn a_slow_switch_arrives_without_the_keys_typed_while_it_was_shown() {
    let mut switching = Switching::new().await;
    switching.switch().await;
    // Before the wait is shown, and while it is. Delivered to the destination,
    // either would detach the client.
    type_colon_command(&mut switching.terminal, "detach");
    switching.see(CLIENT_NOTICE).await;
    type_colon_command(&mut switching.terminal, "detach");
    let size = libc::winsize {
        ws_row: 20,
        ws_col: 60,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: the descriptor is live, and `size` outlives the call.
    assert_eq!(
        unsafe { libc::ioctl(switching.terminal.as_raw_fd(), libc::TIOCSWINSZ, &size) },
        0
    );
    switching.output.screen.lock().unwrap().resize(60, 20);
    tokio::time::sleep(Duration::from_millis(200)).await;
    switching.see(CLIENT_HINT).await;
    let Switching {
        root,
        destination,
        held,
        mut client,
        mut terminal,
        output,
        ..
    } = switching;
    held.unwrap().release();
    wait_for_terminal_screen(&output, "R U N Y T E").await;
    let mut control = connect_control(&endpoint(&destination)).await;
    wait_for_interactive_attachment(
        &mut control,
        client.0.as_mut().unwrap(),
        None,
        "the switch arrived",
        Some(&output),
    )
    .await;
    drop(control);
    type_colon_command(&mut terminal, "detach");
    assert!(wait_child(client.0.as_mut().unwrap()).await.success());
    for root in [root, destination] {
        stop_session(&root);
        fs::remove_dir_all(root).unwrap();
    }
}

#[tokio::test]
async fn a_signal_ends_a_client_that_is_switching_without_waiting_for_the_host() {
    let mut switching = Switching::new().await;
    let host = switching.switch().await;
    signal(switching.client.0.as_ref().unwrap(), libc::SIGTERM);
    let status = wait_child(switching.client.0.as_mut().unwrap()).await;
    assert_eq!(status.code(), Some(128 + libc::SIGTERM));
    assert_same_terminal(
        &terminal_attributes(switching.terminal.as_raw_fd()),
        &switching.initial,
    );
    host_ended(host).await;
    switching.clean_up();
}

/// `runyte -a` in an integrated terminal asks the outer client to switch, and
/// must hear that the person there changed their mind.
#[tokio::test]
async fn interrupting_a_slow_handoff_tells_the_shell_that_asked_for_it() {
    let mut switching = Switching::new().await;
    let result = switching.root.join("attach-result");
    let script = format!(
        "{} -a {} 2> {}; printf done > {}; exec /bin/cat",
        parent_shell_quote(Path::new(env!("CARGO_BIN_EXE_runyte"))),
        parent_shell_quote(&switching.destination),
        parent_shell_quote(&switching.root.join("attach-error")),
        parent_shell_quote(&result),
    );
    type_colon_command(
        &mut switching.terminal,
        &format!(
            "terminal /bin/sh -c {}",
            parent_shell_quote(Path::new(&script))
        ),
    );
    let host = switching.host().await;
    switching.see(CLIENT_NOTICE).await;
    press(&mut switching.terminal, b"\x1b");
    assert_eq!(parent_shell_result(&result).await, "done");
    let error = fs::read_to_string(switching.root.join("attach-error")).unwrap();
    assert!(
        error.contains("stopped waiting for the session host"),
        "{error}"
    );
    host_ended(host).await;
    switching.client.0.as_mut().unwrap().kill().unwrap();
    wait_child(switching.client.0.as_mut().unwrap()).await;
    switching.clean_up();
}

/// A busy host is no reason to fail a launch, which would abort the commit of a
/// Git that has Runyte as its editor, for example.
#[tokio::test]
async fn a_launch_for_a_busy_host_waits_past_the_limit_until_it_is_interrupted() {
    let root = project();
    let mut host = running_host(&root).await;
    let suspended = Suspended::new(host.0.as_ref().unwrap().id());
    let launch = |arguments: &[&str]| {
        let (client, terminal) =
            spawn_in_pty(runyte_in(&root).args(arguments).env(START_LIMIT, "1"));
        let output = capture_terminal_output(&terminal);
        (ChildGuard(Some(client)), terminal, output)
    };
    let (mut interrupted, mut terminal, output) = launch(&["--mux"]);
    wait_for_terminal_screen(&output, COMMAND_LINE_NOTICE).await;
    press(&mut terminal, b"\x03");
    let status = wait_child(interrupted.0.as_mut().unwrap()).await;
    assert_eq!(status.code(), Some(128 + libc::SIGINT));

    let (mut client, mut terminal, output) = launch(&["--mux"]);
    wait_for_terminal_screen(&output, COMMAND_LINE_NOTICE).await;
    tokio::time::sleep(PAST_A_LIMIT_OF_ONE_SECOND).await;
    assert_eq!(client.0.as_mut().unwrap().try_wait().unwrap(), None);
    drop(suspended);
    wait_for_terminal_screen(&output, "(Git root)").await;
    type_colon_command(&mut terminal, "detach");
    assert!(wait_child(client.0.as_mut().unwrap()).await.success());
    wait_for_attachment(&root, false).await;

    let suspended = Suspended::new(host.0.as_ref().unwrap().id());
    let (mut client, mut terminal, output) = launch(&["--wait", "note.txt"]);
    wait_for_terminal_screen(&output, COMMAND_LINE_NOTICE).await;
    tokio::time::sleep(PAST_A_LIMIT_OF_ONE_SECOND).await;
    assert_eq!(client.0.as_mut().unwrap().try_wait().unwrap(), None);
    drop(suspended);
    wait_for_terminal_screen(&output, "note.txt").await;
    wait_for_attachment(&root, true).await;
    type_colon_command(&mut terminal, "wbc");
    assert!(wait_child(client.0.as_mut().unwrap()).await.success());
    stop_session(&root);
    wait_child(host.0.as_mut().unwrap()).await;
    fs::remove_dir_all(root).unwrap();
}

/// How a host greets a control connection, from a test that stands in for one.
fn welcome() -> HostResponse {
    HostResponse::Welcome {
        protocol: PROTOCOL_VERSION,
        pid: std::process::id(),
        features: vec![
            FeatureGroup::Control,
            FeatureGroup::Buffers,
            FeatureGroup::Wait,
        ],
        host_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// The first event a stand-in host was waiting for.
async fn event_of<T>(
    server: &mut LocalServer,
    mut awaited: impl FnMut(ServerEvent) -> Option<T>,
) -> T {
    let found = async {
        loop {
            let event = server.recv().await.expect("the host stopped listening");
            if let Some(found) = awaited(event) {
                return found;
            }
        }
    };
    tokio::time::timeout(ASYNC_STATE_TIMEOUT, found)
        .await
        .expect("the host did not hear what it was waiting for")
}

/// The same host, when it becomes busy only after it was found running.
#[tokio::test]
async fn attaching_at_launch_waits_past_the_limit_until_it_is_interrupted() {
    let root = project();
    let mut server = LocalServer::bind(&endpoint(&root)).await.unwrap();
    let serving = tokio::spawn(async move {
        let mut connections = Vec::new();
        while let Some(event) = server.recv().await {
            let ServerEvent::Connected {
                interactive,
                responses,
                ..
            } = event
            else {
                continue;
            };
            if !interactive {
                let _ = responses.send(welcome()).await;
            }
            connections.push(responses);
        }
    });
    let (client, mut terminal) = spawn_in_pty(runyte_in(&root).arg("--mux").env(START_LIMIT, "1"));
    let mut client = ChildGuard(Some(client));
    let output = capture_terminal_output(&terminal);
    wait_for_terminal_screen(&output, CLIENT_HINT).await;
    tokio::time::sleep(PAST_A_LIMIT_OF_ONE_SECOND).await;
    assert_eq!(client.0.as_mut().unwrap().try_wait().unwrap(), None);
    press(&mut terminal, b"\x1b");
    let status = wait_child(client.0.as_mut().unwrap()).await;
    assert_eq!(status.code(), Some(1));
    let raw = terminal_output_at_exit(&output).await;
    assert!(
        raw.contains("stopped waiting for the session host"),
        "{raw:?}"
    );
    serving.abort();
    let _ = serving.await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_switch_to_a_host_that_does_not_answer_can_be_interrupted_and_tried_again() {
    let (root, destination) = (project(), project());
    let mut host = running_host(&destination).await;
    let pid = host.0.as_ref().unwrap().id();
    let mut client = runyte_in(&root);
    client.arg("--mux");
    let mut switching = Switching::with(root.clone(), destination.clone(), None, client).await;
    // Both sessions have been visited, so that each is the other's previous one.
    switching.ask_for_destination();
    switching.arrives_at(&destination).await;
    press(&mut switching.terminal, PREVIOUS_SESSION);
    switching.arrives_at(&root).await;

    let suspended = Suspended::new(pid);
    for running_only in [false, true] {
        if running_only {
            press(&mut switching.terminal, PREVIOUS_SESSION);
        } else {
            switching.ask_for_destination();
        }
        switching.see(CLIENT_NOTICE).await;
        switching.see(CLIENT_HINT).await;
        press(&mut switching.terminal, b"\x1b");
        switching.see("stopped waiting for the session host").await;
        wait_for_attachment(&root, true).await;
    }
    // While it deals with the clients that have gone, it refuses another.
    drop(suspended);
    switching.ask_for_destination();
    let deadline = Instant::now() + ASYNC_STATE_TIMEOUT;
    while !is_attached(&root, false).await {
        assert!(
            Instant::now() < deadline,
            "the client never left the source"
        );
        if switching.output.screen_text().contains("already attached") {
            switching.ask_for_destination();
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    switching.arrives_at(&destination).await;

    press(&mut switching.terminal, PREVIOUS_SESSION);
    switching.arrives_at(&root).await;
    let suspended = Suspended::new(pid);
    switching.ask_for_destination();
    switching.see(CLIENT_NOTICE).await;
    host.0.as_mut().unwrap().kill().unwrap();
    wait_child(host.0.as_mut().unwrap()).await;
    std::mem::forget(suspended);
    switching.see("cannot attach to the session of").await;
    switching.detach().await;
    switching.clean_up();
}

/// Once the shell has been told that its switch failed, it must not happen.
#[tokio::test]
async fn a_handoff_to_a_host_that_does_not_answer_fails_and_stays_where_it_was() {
    let (root, destination) = (project(), project());
    let mut source = running_host(&root).await;
    let mut host = running_host(&destination).await;
    let mut client = runyte_in(&root);
    client.arg("--mux").env(START_LIMIT, "5");
    let mut switching = Switching::with(root.clone(), destination.clone(), None, client).await;
    let suspended = Suspended::new(host.0.as_ref().unwrap().id());
    let result = root.join("attach-result");
    let error = root.join("attach-error");
    let script = format!(
        "{} -a {} 2> {}; printf %s $? > {}; exec /bin/cat",
        parent_shell_quote(Path::new(env!("CARGO_BIN_EXE_runyte"))),
        parent_shell_quote(&destination),
        parent_shell_quote(&error),
        parent_shell_quote(&result),
    );
    type_colon_command(
        &mut switching.terminal,
        &format!(
            "terminal /bin/sh -c {}",
            parent_shell_quote(Path::new(&script))
        ),
    );
    switching.see(CLIENT_NOTICE).await;
    assert_eq!(parent_shell_result(&result).await, "1");
    let error = fs::read_to_string(error).unwrap();
    assert!(error.contains("gave no answer within 5 seconds"), "{error}");
    wait_for_attachment(&root, true).await;
    drop(suspended);
    // It may first take the client that has gone for an attached one.
    wait_for_attachment(&destination, false).await;
    wait_for_attachment(&root, true).await;
    switching.client.0.as_mut().unwrap().kill().unwrap();
    wait_child(switching.client.0.as_mut().unwrap()).await;
    stop_session(&destination);
    wait_child(host.0.as_mut().unwrap()).await;
    switching.clean_up();
    wait_child(source.0.as_mut().unwrap()).await;
}

/// The notice about it goes to the source's host, which limits its length.
#[tokio::test]
async fn a_switch_that_fails_with_a_lot_to_say_returns_to_the_source() {
    let (root, destination) = (project(), project());
    // A configuration reserves the directory it is in.
    let directory = test_cache_dir().join("a-lot-to-say");
    fs::create_dir(&directory).unwrap();
    let config = directory.join("config.yaml");
    fs::write(&config, "lsp:\n  enable: false\n").unwrap();
    let mut client = runyte_in(&root);
    client.arg("--mux").arg("--config").arg(&config);
    let mut switching = Switching::with(root, destination, None, client).await;
    // The destination's host reads this, and quotes all of it in its error.
    fs::write(&config, "x".repeat(60_000)).unwrap();
    switching.ask_for_destination();
    switching.see("workspace host exited with").await;
    switching.detach().await;
    fs::remove_dir_all(directory).unwrap();
    switching.clean_up();
}

/// What ends a command that waits for an edit in the session of the integrated
/// terminal it runs in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Loss {
    Signal,
    Launcher,
    Terminal,
}

/// Waits as [`wait_child`] does for a wait client that `case` should have
/// ended. One that is still running reports where it is stuck: its process
/// state, on macOS a one-second sample of its threads, and what it wrote to a
/// terminal the test still holds.
async fn wait_client_exit(
    child: &mut Child,
    case: &str,
    terminal: Option<&mut File>,
    scratch: &Path,
) -> ExitStatus {
    let exited = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
    if let Ok(status) = exited {
        return status;
    }
    let pid = child.id();
    let mut report = format!(
        "wait client did not exit after {case}:\n{}",
        live_process_state(pid)
    );
    #[cfg(target_os = "macos")]
    {
        let sample = scratch.join("wait-client.sample.txt");
        let sampled = Command::new("sample")
            .args([pid.to_string().as_str(), "1", "-mayDie", "-file"])
            .arg(&sample)
            .output();
        let text = fs::read_to_string(&sample)
            .unwrap_or_else(|error| format!("sample unavailable: {error}; {sampled:?}"));
        report.push_str("\nsample:\n");
        for line in text.lines().take(250) {
            report.push_str(line);
            report.push('\n');
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = scratch;
    if let Some(terminal) = terminal {
        // SAFETY: the descriptor belongs to `terminal` for this whole block.
        let flags = unsafe { libc::fcntl(terminal.as_raw_fd(), libc::F_GETFL) };
        // SAFETY: as above; only the file status flags change.
        if flags != -1
            && unsafe {
                libc::fcntl(
                    terminal.as_raw_fd(),
                    libc::F_SETFL,
                    flags | libc::O_NONBLOCK,
                )
            } != -1
        {
            let mut output = Vec::new();
            let mut chunk = [0; 4096];
            while output.len() < 16 * 1024 {
                match terminal.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => output.extend_from_slice(&chunk[..read]),
                }
            }
            report.push_str("\nterminal output:\n");
            report.push_str(&String::from_utf8_lossy(&output));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("{report}");
}

#[tokio::test]
async fn a_parent_wait_without_an_answer_ends_with_what_started_it() {
    let root = project();
    let mut server = LocalServer::bind(&endpoint(&root)).await.unwrap();
    let context = runyte::workspace::parent::ParentLaunch::new(endpoint(&root).metadata())
        .unwrap()
        .context(runyte::terminal::TerminalId::from_raw(1));
    for welcomed in [false, true] {
        for loss in [Loss::Signal, Loss::Launcher, Loss::Terminal] {
            let mut launcher = ChildGuard(Some(Command::new("sleep").arg("120").spawn().unwrap()));
            let mut command = runyte_in(&root);
            isolate_runyte_children(&mut command);
            command
                .args(["--wait", "note.txt"])
                .env(runyte::workspace::parent::ENVIRONMENT, &context)
                .env(
                    "RUNYTE_TEST_WAIT_PARENT_PID",
                    launcher.0.as_ref().unwrap().id().to_string(),
                );
            let (client, terminal, _) = spawn_in_pty_with_terminal_ownership(&mut command, false);
            let mut client = ChildGuard(Some(client));
            // A client that ends prints its error, with a backtrace when
            // RUST_BACKTRACE is set, and blocks once that fills a PTY nobody
            // reads; Darwin's PTY holds far less than Linux's. The drain keeps
            // its own copy of the terminal, so a case that loses the terminal
            // goes without one.
            let _drain = (loss != Loss::Terminal).then(|| capture_terminal_output(&terminal));

            // The hosts of other tests ask about this session too.
            let process = Some(client.0.as_ref().unwrap().id());
            let (connection, responses) = event_of(&mut server, |event| match event {
                ServerEvent::Connected {
                    id,
                    peer_process,
                    responses,
                    ..
                } if peer_process == process => Some((id, responses)),
                _ => None,
            })
            .await;
            if welcomed {
                responses.send(welcome()).await.unwrap();
                event_of(&mut server, |event| {
                    matches!(
                        event,
                        ServerEvent::Request {
                            id,
                            request: ClientRequest::ParentWait { .. },
                        } if id == connection
                    )
                    .then_some(())
                })
                .await;
            }
            let mut terminal = Some(terminal);
            match loss {
                Loss::Signal => signal(client.0.as_ref().unwrap(), libc::SIGTERM),
                Loss::Launcher => {
                    launcher.0.as_mut().unwrap().kill().unwrap();
                    wait_child(launcher.0.as_mut().unwrap()).await;
                }
                Loss::Terminal => drop(terminal.take()),
            }
            let status = wait_client_exit(
                client.0.as_mut().unwrap(),
                &format!("{loss:?}, welcomed {welcomed}"),
                terminal.as_mut(),
                &root,
            )
            .await;
            let expected = if loss == Loss::Signal {
                128 + libc::SIGTERM
            } else {
                1
            };
            assert_eq!(status.code(), Some(expected), "{loss:?}, {welcomed}");

            // Which is when a host cancels what the connection asked for.
            drop(responses);
            event_of(&mut server, |event| {
                matches!(event, ServerEvent::Disconnected { id } if id == connection).then_some(())
            })
            .await;
        }
    }
    drop(server);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn a_wait_whose_client_leaves_before_the_answer_is_cancelled() {
    let root = project();
    let mut host = running_host(&root).await;
    let mut leaving = connect_control(&endpoint(&root)).await;
    let suspended = Suspended::new(host.0.as_ref().unwrap().id());
    let file = root.join("note.txt");
    leaving
        .send(&ClientRequest::CreateWait {
            paths: vec![encode_path(&file)],
        })
        .await
        .unwrap();
    drop(leaving);
    drop(suspended);

    let mut control = connect_control(&endpoint(&root)).await;
    let deadline = Instant::now() + ASYNC_STATE_TIMEOUT;
    loop {
        control.send(&ClientRequest::ListBuffers).await.unwrap();
        let HostResponse::Buffers { buffers } =
            receive_response(&mut control, "listing buffers").await
        else {
            panic!("expected buffers");
        };
        let opened = buffers
            .into_iter()
            .filter_map(|buffer| buffer.path_bytes)
            .any(|path| decode_path(path).unwrap() == file);
        control.send(&ClientRequest::Health).await.unwrap();
        let health = receive_response(&mut control, "asking for waits").await;
        let HostResponse::Health {
            pending_wait_requests,
            ..
        } = health
        else {
            panic!("expected health: {health:?}");
        };
        if opened && pending_wait_requests == 0 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "opened: {opened}, waiting: {pending_wait_requests}"
        );
        tokio::time::sleep(ASYNC_STATE_POLL_INTERVAL).await;
    }
    stop_session(&root);
    wait_child(host.0.as_mut().unwrap()).await;
    fs::remove_dir_all(root).unwrap();
}
