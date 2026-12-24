// SPDX-License-Identifier: MPL-2.0

//! What becomes of a starting host: its own time limit, an interrupt, and the
//! hosts of other clients.

use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
};

use super::{
    tests::{bind_or_skip, endpoint, welcome},
    *,
};
use crate::{
    test_support::{TestRuntimeRoot, user_environment},
    workspace::transport::{LocalServer, ServerEvent},
};

const PATIENCE: Duration = Duration::from_secs(20);
/// Long enough for many whole handshake attempts, which tests cut short.
const LIMIT: Duration = Duration::from_secs(2);
const RECORD_PID: &str = "printf '%s\\n' \"$$\" > \"$0.new\"\nmv \"$0.new\" \"$0.pid\"\n";

/// A program started as a host, which records its process ID and then follows
/// `behavior` instead of publishing an endpoint.
struct StandIn {
    executable: PathBuf,
}

impl StandIn {
    fn new(root: &TestRuntimeRoot, behavior: &str) -> Self {
        let executable = root.join("host");
        std::os::unix::fs::symlink(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/fixtures/stand-in"),
            &executable,
        )
        .unwrap();
        fs::write(
            executable.with_extension("behavior"),
            format!("{RECORD_PID}{behavior}"),
        )
        .unwrap();
        Self { executable }
    }

    fn startup(&self, root: &TestRuntimeRoot, limit: Duration) -> HostStartup {
        HostStartup::new(&self.executable, "fixture")
            .with_envs(user_environment(root.path()))
            .with_start_limit(limit)
    }

    async fn pid(&self) -> u32 {
        eventually("the stand-in recorded its process ID", || {
            fs::read_to_string(self.executable.with_extension("pid"))
                .ok()?
                .trim()
                .parse()
                .ok()
        })
        .await
    }
}

/// What an unanswering host's client is told.
fn unanswered_error(endpoint: &LocalEndpoint, pid: u32) -> String {
    format!(
        "session host (process {pid}) gave no answer within 2 seconds; \
         end it if it does not recover (left running: {})",
        endpoint.project_root().display()
    )
}

/// Ends a stand-in that a start is expected to leave running.
struct LeftRunning(u32);

impl Drop for LeftRunning {
    fn drop(&mut self) {
        // SAFETY: this names the stand-in this test started.
        unsafe { libc::kill(self.0 as libc::pid_t, libc::SIGKILL) };
    }
}

async fn eventually<T>(expected: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(Instant::now() < deadline, "not in time: {expected}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn ended(pid: u32) {
    eventually("the stand-in ended and was reaped", || {
        (!process_is_alive(pid).unwrap()).then_some(())
    })
    .await;
}

/// Makes a silent server's endpoint name the stand-in, as though that had
/// published it.
fn publish_as(endpoint: &LocalEndpoint, pid: u32) {
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(endpoint.metadata()).unwrap()).unwrap();
    metadata["pid"] = pid.into();
    fs::write(endpoint.metadata(), serde_json::to_vec(&metadata).unwrap()).unwrap();
}

/// Interrupts a start once `ready` has happened.
async fn interrupt(start: impl Future<Output = Result<()>>, ready: impl Future<Output = ()>) {
    tokio::select! {
        started = start => panic!("the start ended by itself: {started:?}"),
        () = ready => {}
    }
}

#[tokio::test]
async fn interrupting_a_start_stops_a_host_that_has_not_published() {
    let (root, endpoint) = endpoint("start-interrupted");
    let host = StandIn::new(&root, "exec sleep 60\n");
    interrupt(
        start_detached_host(&endpoint, host.startup(&root, PATIENCE)),
        async {
            host.pid().await;
        },
    )
    .await;
    ended(host.pid().await).await;
    assert!(!endpoint.metadata().exists());
}

#[tokio::test]
async fn interrupting_a_start_leaves_a_published_host_to_its_other_clients() {
    let (root, endpoint) = endpoint("start-published");
    let Some(_server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let host = StandIn::new(&root, "exec sleep 60\n");
    interrupt(
        start_detached_host(&endpoint, host.startup(&root, PATIENCE)),
        async { publish_as(&endpoint, host.pid().await) },
    )
    .await;
    let _cleanup = LeftRunning(host.pid().await);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(process_is_alive(host.pid().await).unwrap());
}

#[tokio::test]
async fn the_limit_stops_the_child_and_leaves_an_unanswering_host_it_did_not_start() {
    let (root, endpoint) = endpoint("start-foreign");
    let Some(_server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let host = StandIn::new(&root, "exec sleep 60\n");
    let started = Instant::now();
    let error = start_detached_host(&endpoint, host.startup(&root, LIMIT))
        .await
        .unwrap_err()
        .to_string();
    // The number of attempts no longer matters, only the time they take.
    let elapsed = started.elapsed();
    assert!((LIMIT..LIMIT * 4).contains(&elapsed), "{elapsed:?}");
    assert_eq!(error, unanswered_error(&endpoint, std::process::id()));
    ended(host.pid().await).await;
    assert!(endpoint.metadata().exists());
}

/// Other clients may be using it, whatever this one can tell.
#[tokio::test]
async fn the_limit_leaves_a_published_host_that_never_answers() {
    let (root, endpoint) = endpoint("start-unanswered");
    let Some(_server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let host = StandIn::new(&root, "printf 'still busy' >&2\nexec sleep 60\n");
    let (outcome, _cleanup) = tokio::join!(
        start_detached_host(&endpoint, host.startup(&root, LIMIT)),
        async {
            let pid = host.pid().await;
            publish_as(&endpoint, pid);
            LeftRunning(pid)
        },
    );
    let pid = host.pid().await;
    assert_eq!(
        outcome.unwrap_err().to_string(),
        unanswered_error(&endpoint, pid) + ": still busy"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(process_is_alive(pid).unwrap());
}

#[tokio::test]
async fn interrupting_a_restart_leaves_the_replacement_to_start() {
    let (root, endpoint) = endpoint("start-replacement");
    let host = StandIn::new(&root, "exec sleep 60\n");
    let mut cleanup = None;
    interrupt(
        start_replacement_host(&endpoint, host.startup(&root, PATIENCE)),
        async { cleanup = Some(LeftRunning(host.pid().await)) },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(process_is_alive(cleanup.unwrap().0).unwrap());
}

/// A client that was suspended while its host recovered finds its time gone, and
/// the host in use by others.
#[test]
fn a_client_suspended_past_its_limit_reaches_a_host_that_answers_by_then() {
    let (root, endpoint) = endpoint("start-suspended");
    let host = StandIn::new(&root, "exec sleep 60\n");
    let answering = AtomicBool::new(false);
    // Long enough for the stand-in to run before it.
    let limit = Duration::from_secs(5);
    std::thread::scope(|scope| {
        let (bound, is_bound) = std::sync::mpsc::channel();
        let (finished, mut is_finished) = tokio::sync::oneshot::channel::<()>();
        let server = {
            let (endpoint, answering) = (&endpoint, &answering);
            scope.spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async {
                    let mut server = bind_or_skip(endpoint).await;
                    bound.send(server.is_some()).unwrap();
                    let Some(server) = server.as_mut() else {
                        return;
                    };
                    let mut unanswered = Vec::new();
                    loop {
                        let client = tokio::select! {
                            _ = &mut is_finished => return,
                            client = connected(server) => client,
                        };
                        if answering.load(Ordering::SeqCst) {
                            welcome(&client).await;
                        }
                        unanswered.push(client);
                    }
                });
            })
        };
        if is_bound.recv().unwrap() {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            // Nothing in this thread runs while it sleeps, the start included.
            let (outcome, cleanup) = runtime.block_on(async {
                tokio::join!(
                    start_detached_host(&endpoint, host.startup(&root, limit)),
                    async {
                        let pid = host.pid().await;
                        publish_as(&endpoint, pid);
                        answering.store(true, Ordering::SeqCst);
                        std::thread::sleep(limit);
                        LeftRunning(pid)
                    }
                )
            });
            outcome.unwrap();
            assert!(process_is_alive(cleanup.0).unwrap());
        }
        drop(finished);
        server.join().unwrap();
    });
}

#[tokio::test]
async fn an_attachment_has_the_same_limit_and_the_same_last_chance() {
    let (_root, endpoint) = endpoint("attach-limit");
    // One that has passed, with the minimum still to come.
    let (asked, limit) = (Instant::now(), Duration::from_millis(100));
    let error = answer_within::<()>(&endpoint, asked, limit, std::future::pending())
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("session host gave no answer within 0.1 seconds (left running: /"),
        "{error}"
    );
    let suspended = async {
        std::thread::sleep(MINIMUM_ATTACH_TIME);
        tokio::time::sleep(Duration::from_millis(10)).await;
        Ok(7)
    };
    let answer = answer_within(&endpoint, asked, limit, suspended).await;
    assert_eq!(answer.unwrap(), 7);
}

/// Or the host that took that long to start would never be attached to.
#[tokio::test]
async fn an_attachment_after_a_start_that_took_up_the_limit_still_gets_time() {
    let (_root, endpoint) = endpoint("attach-minimum");
    let slow = async {
        tokio::time::sleep(LIFECYCLE_IO_TIMEOUT * 2).await;
        Ok(7)
    };
    let asked = Instant::now();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let answer = answer_within(&endpoint, asked, Duration::from_millis(50), slow).await;
    assert_eq!(answer.unwrap(), 7);
}

/// Unlike a start, or a switch.
#[tokio::test]
async fn a_launch_waits_for_a_busy_host_as_long_as_that_takes() {
    let (_root, endpoint) = endpoint("busy");
    let Some(mut server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let busy = async {
        let client = connected(&mut server).await;
        tokio::time::sleep(LIFECYCLE_IO_TIMEOUT * 3).await;
        welcome(&client).await;
        std::future::pending::<()>().await
    };
    tokio::select! {
        connected = connect_control_unhurried(&endpoint) => drop(connected.unwrap()),
        () = busy => unreachable!(),
    }
}

/// Waits for a connecting client. A probe that says nothing is not one.
async fn connected(server: &mut LocalServer) -> super::super::transport::ResponseSender {
    loop {
        match server.recv().await.expect("the server keeps listening") {
            ServerEvent::Connected { responses, .. } => return responses,
            _ => continue,
        }
    }
}

/// Publishing precedes answering. The client that lost the race sees its own
/// child exit in between, which is no reason to fail.
#[tokio::test]
async fn a_start_that_lost_its_race_waits_for_the_winner_to_answer() {
    let (root, endpoint) = endpoint("start-race");
    let host = StandIn::new(
        &root,
        "while [ ! -f \"$0.published\" ]; do sleep 0.01; done\nexit 1\n",
    );
    let start = start_detached_host(&endpoint, host.startup(&root, PATIENCE));
    let winner = async {
        host.pid().await;
        let mut server = bind_or_skip(&endpoint).await?;
        fs::write(host.executable.with_extension("published"), []).unwrap();
        ended(host.pid().await).await;
        // Four whole attempts, at least two of them after the child's exit.
        let mut unanswered = Vec::new();
        for _ in 0..4 {
            unanswered.push(connected(&mut server).await);
        }
        loop {
            welcome(&connected(&mut server).await).await;
        }
        #[allow(unreachable_code)]
        Some(())
    };
    tokio::select! {
        started = start => started.unwrap(),
        skipped = winner => assert!(skipped.is_none()),
    }
}

/// The host may be one that an interrupted start left behind, for example.
#[tokio::test]
async fn a_start_beside_a_host_that_was_already_there_waits_for_it_to_answer() {
    let (root, endpoint) = endpoint("start-occupied");
    let Some(mut server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let host = StandIn::new(&root, "printf 'already running' >&2\nexit 3\n");
    let start = start_detached_host(&endpoint, host.startup(&root, PATIENCE));
    let other = async {
        host.pid().await;
        ended(host.pid().await).await;
        let mut unanswered = Vec::new();
        for _ in 0..4 {
            unanswered.push(connected(&mut server).await);
        }
        loop {
            welcome(&connected(&mut server).await).await;
        }
    };
    tokio::select! {
        started = start => started.unwrap(),
        () = other => unreachable!(),
    }
}

#[tokio::test]
async fn a_child_that_exits_is_reported_at_once_beside_what_a_dead_host_left() {
    let (root, endpoint) = endpoint("start-remains");
    let Some(_server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let mut dead = Command::new("true").spawn().unwrap();
    dead.wait().unwrap();
    publish_as(&endpoint, dead.id());
    let host = StandIn::new(&root, "printf 'cannot start' >&2\nexit 3\n");
    let started = Instant::now();
    let error = start_detached_host(&endpoint, host.startup(&root, PATIENCE))
        .await
        .unwrap_err()
        .to_string();
    assert!(started.elapsed() < PATIENCE / 2, "{:?}", started.elapsed());
    assert_eq!(
        error,
        "fixture workspace host exited with exit status: 3: cannot start"
    );
}
