// SPDX-License-Identifier: MPL-2.0

//! Waiting for a session host that takes long to start, from the command line
//! and from an attached client.
//!
//! Each test holds the lock a host takes before it publishes its endpoint, so
//! that the host starts, but cannot finish until the test lets it.

use super::*;
use std::{
    io::Write as _,
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
};

const COMMAND_LINE_NOTICE: &str = "waiting for the session host; press Ctrl-C to stop waiting";
const CLIENT_NOTICE: &str = "Waiting for the session host of";
const CLIENT_HINT: &str = "Press Esc or Ctrl-C to stop waiting.";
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

/// A `runyte` command in one project, with fixture-owned storage.
fn runyte_in(root: &Path) -> Command {
    let mut command = bundled_runyte();
    command
        .current_dir(root)
        .env("XDG_RUNTIME_DIR", test_runtime_dir())
        .env("XDG_CACHE_HOME", test_cache_dir());
    command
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
    let deadline = Instant::now() + ASYNC_STATE_TIMEOUT;
    while !fs::read_to_string(&notice)
        .unwrap()
        .contains(COMMAND_LINE_NOTICE)
    {
        assert!(Instant::now() < deadline, "the wait was never explained");
        tokio::time::sleep(ASYNC_STATE_POLL_INTERVAL).await;
    }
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

/// A client attached to one project, about to switch to another whose host
/// cannot finish starting.
struct Switching {
    root: PathBuf,
    destination: PathBuf,
    held: HeldHost,
    client: ChildGuard,
    terminal: File,
    initial: libc::termios,
    output: SharedTerminalCapture,
}

impl Switching {
    async fn new() -> Self {
        let root = project();
        let destination = project();
        let held = HeldHost::new(&destination);
        let (client, terminal, initial) =
            spawn_in_pty_with_initial_termios(runyte_in(&root).arg("--mux"));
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

    /// Switches, and returns the destination's host.
    async fn switch(&mut self) -> u32 {
        type_colon_command(
            &mut self.terminal,
            &format!("session-attach {}", self.destination.display()),
        );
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
    held.release();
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
