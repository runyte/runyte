// SPDX-License-Identifier: MPL-2.0

//! What becomes of a starting host: its own time limit, an interrupt, and the
//! hosts of other clients.

use std::future::Future;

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
    assert_eq!(
        error,
        "fixture workspace host did not answer within 2 seconds and was stopped"
    );
    ended(host.pid().await).await;
    assert_eq!(published_pid(&endpoint), Some(std::process::id()));
}

#[tokio::test]
async fn the_limit_stops_a_published_host_that_never_answers() {
    let (root, endpoint) = endpoint("start-unanswered");
    let Some(_server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let host = StandIn::new(&root, "exec sleep 60\n");
    let (outcome, ()) = tokio::join!(
        start_detached_host(&endpoint, host.startup(&root, LIMIT)),
        async { publish_as(&endpoint, host.pid().await) },
    );
    let error = outcome.unwrap_err().to_string();
    assert!(error.ends_with("and was stopped"), "{error}");
    ended(host.pid().await).await;
}

/// A host can publish so late that nobody has had time to ask it anything.
#[tokio::test]
async fn the_limit_leaves_a_host_that_has_only_just_published() {
    let (root, endpoint) = endpoint("start-late");
    let Some(_server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let host = StandIn::new(&root, "exec sleep 60\n");
    let mut starting = StartingHost {
        child: ReapedChild::new(
            Command::new(&host.executable).spawn().unwrap(),
            ChildReaper::new().unwrap(),
        )
        .unwrap(),
        endpoint: &endpoint,
        previous: None,
        unanswered: false,
        settled: false,
    };
    let _cleanup = LeftRunning(host.pid().await);
    publish_as(&endpoint, host.pid().await);
    // The deadline cuts this attempt short, so it proves nothing.
    assert!(!starting.answers(Instant::now()).await);
    assert!(!starting.expire());
    drop(starting);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(process_is_alive(host.pid().await).unwrap());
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

#[tokio::test]
async fn a_child_that_exits_is_reported_at_once_beside_a_host_that_was_already_there() {
    let (root, endpoint) = endpoint("start-occupied");
    let Some(_server) = bind_or_skip(&endpoint).await else {
        return;
    };
    let host = StandIn::new(&root, "printf 'already running' >&2\nexit 3\n");
    let started = Instant::now();
    let error = start_detached_host(&endpoint, host.startup(&root, PATIENCE))
        .await
        .unwrap_err()
        .to_string();
    assert!(started.elapsed() < PATIENCE / 2, "{:?}", started.elapsed());
    assert_eq!(
        error,
        "fixture workspace host exited with exit status: 3: already running"
    );
}
