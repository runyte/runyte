// SPDX-License-Identifier: MPL-2.0

#![cfg(unix)]

use std::{
    fs,
    io::Read,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

use runyte::{
    test_support::TestRuntimeRoot,
    workspace::{
        lifecycle::{HostStartup, start_detached_host},
        transport::LocalEndpoint,
    },
};

/// How long a fixture waits for what must happen. It bounds a hang, not how
/// fast a loaded machine has to be: publishing a host syncs several files, and
/// a busy CI disk has held every process in this suite up for over ten seconds.
const EVENTUALLY_TIMEOUT: Duration = Duration::from_secs(60);
const EVENTUALLY_INTERVAL: Duration = Duration::from_millis(25);

struct ChildGuard(Option<Child>);

/// A workspace host and the file its stderr goes to. A file rather than a
/// pipe, so that it can be read while the host runs.
struct TestHost {
    child: ChildGuard,
    project: PathBuf,
    stderr: PathBuf,
}

impl TestHost {
    fn id(&self) -> u32 {
        self.child.0.as_ref().unwrap().id()
    }

    fn exited(&mut self) -> Option<std::process::ExitStatus> {
        self.child.0.as_mut().unwrap().try_wait().unwrap()
    }

    fn stopped_successfully(mut self) -> bool {
        self.child.0.take().unwrap().wait().unwrap().success()
    }

    /// What a failed wait reports about this host.
    fn seen(&mut self) -> String {
        let exited = self.exited();
        format!(
            "host {} for {}: exit {exited:?}, stderr {:?}",
            self.id(),
            self.project.display(),
            fs::read_to_string(&self.stderr)
        )
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn sandbox() -> TestRuntimeRoot {
    TestRuntimeRoot::new("bulk").unwrap()
}

#[test]
fn bulk_fixtures_ignore_parent_configuration_for_hosts_and_cli() {
    let root = sandbox();
    let parent_config = root.create_private_dir("parent-config").unwrap();
    fs::create_dir_all(parent_config.join("runyte")).unwrap();
    fs::write(parent_config.join("runyte/config.yaml"), "editor: [\n").unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stop_all_then_clean_manages_the_complete_workspace_inventory",
            "--nocapture",
        ])
        .envs(runyte::test_support::state_environment(
            std::path::Path::new(&(parent_config)),
        ))
        .env("XDG_CONFIG_HOME", parent_config)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "isolated bulk fixtures failed: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn inventory_registrations(root: &Path) -> Vec<PathBuf> {
    fs::read_dir(root.join("all-hosts"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect()
}

fn sole_inventory_registration(root: &Path) -> PathBuf {
    let registrations = inventory_registrations(root);
    assert_eq!(
        registrations.len(),
        1,
        "one test host must publish exactly one owner-wide registration"
    );
    registrations.into_iter().next().unwrap()
}

fn cli_command(directory: &Path, runtime: &Path, cache: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_runyte"));
    // An inherited integrated-terminal context must not redirect attachments
    // away from the workspace owned by this fixture.
    command
        .env_remove(runyte::workspace::parent::ENVIRONMENT)
        .args(args)
        .current_dir(directory)
        .env("XDG_RUNTIME_DIR", runtime)
        .env("XDG_CACHE_HOME", cache)
        .envs(runyte::test_support::state_environment(
            std::path::Path::new(&(cache)),
        ))
        .env("XDG_CONFIG_HOME", cache)
        .env(
            "RUNYTE_ALL_HOSTS_DIR",
            cache.parent().unwrap().join("all-hosts"),
        )
        .env("RUNYTE_TEST_SUPERVISOR_PID", std::process::id().to_string());
    command
}

fn run_cli(directory: &Path, runtime: &Path, cache: &Path, args: &[&str]) -> Output {
    cli_command(directory, runtime, cache, args)
        .output()
        .unwrap()
}

fn spawn_host(project: &Path, runtime: &Path, cache: &Path) -> TestHost {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let stderr = cache.parent().unwrap().join(format!(
        "host-{}.stderr",
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let child = cli_command(project, runtime, cache, &["--serve"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    TestHost {
        child: ChildGuard(Some(child)),
        project: project.to_path_buf(),
        stderr,
    }
}

/// Waits until `hosts` are listed as running in their namespace and returns
/// that listing, or `None` where sockets cannot be created. A host that exits
/// instead fails at once, with what it wrote.
fn wait_until_running(
    directory: &Path,
    runtime: &Path,
    cache: &Path,
    hosts: &mut [&mut TestHost],
) -> Option<String> {
    let projects = hosts
        .iter()
        .map(|host| host.project.canonicalize().unwrap().display().to_string())
        .collect::<Vec<_>>();
    let listed = wait_for_listing(directory, runtime, cache, |output| {
        projects.iter().all(|project| {
            output
                .lines()
                .any(|row| row.contains(project) && row.contains("running"))
        }) || hosts.iter_mut().any(|host| host.exited().is_some())
    });
    if hosts
        .iter_mut()
        .any(|host| socket_creation_is_unavailable(host))
    {
        return None;
    }
    Some(listed.unwrap_or_else(|seen| {
        let hosts = hosts.iter_mut().map(|host| host.seen()).collect::<Vec<_>>();
        panic!("workspace hosts did not become running; {seen}; {hosts:#?}")
    }))
}

/// Lists sessions until `ready` accepts what was printed. Otherwise returns
/// what the last listing said and how long the listings took.
fn wait_for_listing(
    directory: &Path,
    runtime: &Path,
    cache: &Path,
    mut ready: impl FnMut(&str) -> bool,
) -> Result<String, String> {
    let started = Instant::now();
    let mut listings = 0;
    let mut slowest = Duration::ZERO;
    loop {
        let listing_started = Instant::now();
        let listing = run_cli(directory, runtime, cache, &["--session-list"]);
        listings += 1;
        slowest = slowest.max(listing_started.elapsed());
        let output = String::from_utf8_lossy(&listing.stdout);
        if ready(&output) && listing.status.success() {
            return Ok(output.into_owned());
        }
        if started.elapsed() >= EVENTUALLY_TIMEOUT {
            return Err(format!(
                "{listings} listings in {:?}, the slowest {slowest:?}; the last: {}, stdout {output:?}, stderr {:?}",
                started.elapsed(),
                listing.status,
                String::from_utf8_lossy(&listing.stderr)
            ));
        }
        thread::sleep(EVENTUALLY_INTERVAL);
    }
}

fn socket_creation_is_unavailable(host: &mut TestHost) -> bool {
    if host.exited().is_none() {
        return false;
    }
    let stderr = fs::read_to_string(&host.stderr).unwrap();
    assert!(
        stderr.contains("Operation not permitted"),
        "workspace host exited unexpectedly: {}",
        host.seen()
    );
    true
}

fn process_exists(pid: u32) -> bool {
    // SAFETY: signal zero does not deliver a signal and `pid` came from this
    // test's own freshly spawned child.
    (unsafe { libc::kill(pid as libc::pid_t, 0) }) == 0
        || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

fn process_is_running(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        // A detached child is reparented when the helper dies. Minimal test
        // init processes do not necessarily reap it promptly, so a zombie is
        // proof that the host exited even while signal-zero still finds it.
        return stat
            .rsplit_once(") ")
            .and_then(|(_, suffix)| suffix.chars().next())
            .is_some_and(|state| state != 'Z' && state != 'X');
    }
    process_exists(pid)
}

#[test]
#[ignore = "subprocess helper for detached-host supervision"]
fn detached_host_supervision_helper() {
    let Some(root) = std::env::var_os("RUNYTE_SUPERVISION_HELPER_ROOT").map(PathBuf::from) else {
        return;
    };
    let runtime = root.join("runtime");
    let cache = root.join("cache");
    let project = root.join("project");
    let canonical = project.canonicalize().unwrap();
    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &canonical.join(".runyte"),
        &canonical,
        Some(&runtime),
    )
    .unwrap();
    let environment = cli_command(&project, &runtime, &cache, &[])
        .get_envs()
        .filter_map(|(key, value)| Some((key.to_owned(), value?.to_owned())))
        .collect::<Vec<_>>();
    // Supervision is what this fixture is about, not how fast a host starts.
    let startup = HostStartup::new(env!("CARGO_BIN_EXE_runyte"), "supervised")
        .with_envs(environment)
        .with_start_limit(EVENTUALLY_TIMEOUT);
    let executor = tokio::runtime::Runtime::new().unwrap();
    executor
        .block_on(start_detached_host(&endpoint, startup))
        .unwrap();
    // Host readiness is observed independently by the parent through the
    // endpoint. This marker says only that the helper has finished launching
    // and is parked for the kill.
    fs::write(root.join("helper.ready"), b"ready").unwrap();
    loop {
        thread::park();
    }
}

#[test]
fn detached_host_exits_and_unpublishes_when_its_test_runner_is_killed() {
    let root = sandbox();
    let runtime = root.join("runtime");
    let cache = root.join("cache");
    let project = root.join("project");
    fs::create_dir_all(project.join(".runyte")).unwrap();
    fs::create_dir_all(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();

    let mut helper = ChildGuard(Some(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "detached_host_supervision_helper",
                "--nocapture",
            ])
            .env_remove(runyte::workspace::parent::ENVIRONMENT)
            .env("RUNYTE_SUPERVISION_HELPER_ROOT", root.as_os_str())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    let project_display = project.canonicalize().unwrap().display().to_string();
    let deadline = Instant::now() + EVENTUALLY_TIMEOUT;
    let mut last_listing = None;
    let running = loop {
        let listing = run_cli(&root, &runtime, &cache, &["--session-list"]);
        let running = listing.status.success()
            && String::from_utf8_lossy(&listing.stdout).contains(&project_display)
            && String::from_utf8_lossy(&listing.stdout).contains("running");
        if running {
            break true;
        }
        last_listing = Some(listing);
        if helper.0.as_mut().unwrap().try_wait().unwrap().is_some() {
            let mut stderr = String::new();
            helper
                .0
                .as_mut()
                .unwrap()
                .stderr
                .as_mut()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
            if stderr.contains("Operation not permitted") {
                return;
            }
            panic!("supervision helper exited before starting its host: {stderr}");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break false;
        }
        thread::sleep(EVENTUALLY_INTERVAL.min(remaining));
    };
    if !running {
        let status = helper.0.as_mut().unwrap().try_wait().unwrap();
        let mut stderr = String::new();
        if status.is_some() {
            helper
                .0
                .as_mut()
                .unwrap()
                .stderr
                .as_mut()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
        }
        if stderr.contains("Operation not permitted") {
            let _ = helper.0.take().unwrap().wait();
            return;
        }
        panic!(
            "supervised host did not publish its endpoint: {status:?}: {stderr}; \
             last listing: {last_listing:?}"
        );
    }

    let endpoint = LocalEndpoint::discover_in_tree_with_runtime(
        &project.join(".runyte"),
        &project.canonicalize().unwrap(),
        Some(&runtime),
    )
    .unwrap();
    let metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(endpoint.metadata()).unwrap()).unwrap();
    let endpoint_directory = endpoint.socket().parent().unwrap().to_path_buf();
    let inventory_registration = sole_inventory_registration(&root);
    let host_pid = metadata["pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
        .expect("detached host endpoint did not contain a valid PID");

    let marker = root.join("helper.ready");
    let deadline = Instant::now() + EVENTUALLY_TIMEOUT;
    loop {
        if fs::read(&marker).is_ok_and(|value| value == b"ready") {
            break;
        }
        if helper.0.as_mut().unwrap().try_wait().unwrap().is_some() {
            let mut stderr = String::new();
            helper
                .0
                .as_mut()
                .unwrap()
                .stderr
                .as_mut()
                .unwrap()
                .read_to_string(&mut stderr)
                .unwrap();
            panic!("supervision helper exited before parking: {stderr}");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            panic!("supervision helper did not park after its host started");
        }
        thread::sleep(EVENTUALLY_INTERVAL.min(remaining));
    }

    helper.0.as_mut().unwrap().kill().unwrap();
    let _ = helper.0.take().unwrap().wait();
    let deadline = Instant::now() + EVENTUALLY_TIMEOUT;
    loop {
        let listing = run_cli(
            &root,
            &runtime,
            &cache,
            &["--session-list", "--include-hidden"],
        );
        let output = String::from_utf8_lossy(&listing.stdout);
        let row_is_stopped = output
            .lines()
            .find(|line| line.contains(&project.display().to_string()))
            .is_none_or(|line| line.contains("stopped"));
        if !process_is_running(host_pid) && row_is_stopped && !inventory_registration.exists() {
            assert!(
                !endpoint_directory.exists(),
                "retired test host left its private endpoint directory"
            );
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        thread::sleep(EVENTUALLY_INTERVAL.min(remaining));
    }

    let listing = run_cli(
        &root,
        &runtime,
        &cache,
        &["--session-list", "--include-hidden"],
    );
    let process_state = fs::read_to_string(format!("/proc/{host_pid}/stat")).ok();
    // SAFETY: the marker was written by this test's helper for its own host.
    let _ = unsafe { libc::kill(host_pid as libc::pid_t, libc::SIGKILL) };
    panic!(
        "test-scoped host survived its supervising test process; state={process_state:?}; \
         listing={:?}; stderr={:?}",
        String::from_utf8_lossy(&listing.stdout),
        String::from_utf8_lossy(&listing.stderr)
    );
}

#[test]
fn child_guard_reaps_a_test_host_during_panic_unwinding() {
    let root = sandbox();
    let runtime = root.join("runtime");
    let cache = root.join("cache");
    let project = root.join("project");
    fs::create_dir_all(project.join(".runyte")).unwrap();
    fs::create_dir_all(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
    let mut host = spawn_host(&project, &runtime, &cache);
    if wait_until_running(&root, &runtime, &cache, &mut [&mut host]).is_none() {
        return;
    }
    let pid = host.id();
    let inventory_registration = sole_inventory_registration(&root);

    let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = host.child;
        panic!("exercise ChildGuard during unwinding");
    }));
    assert!(unwound.is_err());
    assert!(!process_exists(pid));

    // The abrupt kill cannot run host cleanup. Scanning the explicit inventory
    // retires only the conclusively stale row and leaves no live process.
    let listing = run_cli(
        &root,
        &runtime,
        &cache,
        &["--session-list", "--include-hidden"],
    );
    assert!(listing.status.success());
    assert!(!inventory_registration.exists());
}

#[test]
fn stop_all_then_clean_manages_the_complete_workspace_inventory() {
    let root = sandbox();
    let runtime = root.join("runtime");
    let cache = root.join("cache");
    fs::create_dir_all(&runtime).unwrap();
    fs::set_permissions(&runtime, fs::Permissions::from_mode(0o700)).unwrap();
    let first = root.join("first");
    let second = root.join("second");
    for project in [&first, &second] {
        fs::create_dir_all(project.join(".runyte")).unwrap();
    }

    let mut first_host = spawn_host(&first, &runtime, &cache);
    let mut second_host = spawn_host(&second, &runtime, &cache);
    let first_display = first.canonicalize().unwrap().display().to_string();
    let second_display = second.canonicalize().unwrap().display().to_string();
    let Some(listing) = wait_until_running(
        &root,
        &runtime,
        &cache,
        &mut [&mut first_host, &mut second_host],
    ) else {
        return;
    };
    assert_eq!(listing.matches("running").count(), 2, "{listing}");

    let stopped = run_cli(&root, &runtime, &cache, &["--session-stop-all"]);
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    assert!(
        String::from_utf8(stopped.stdout)
            .unwrap()
            .contains("stopped 2 sessions")
    );
    assert!(first_host.stopped_successfully());
    assert!(second_host.stopped_successfully());

    let listing = wait_for_listing(&root, &runtime, &cache, |output| {
        [&first_display, &second_display].iter().all(|project| {
            output
                .lines()
                .any(|row| row.contains(*project) && row.contains("stopped"))
        })
    })
    .expect("stopped sessions remained in recent history");
    assert_eq!(listing.matches("stopped").count(), 2, "{listing}");

    let cleared = run_cli(&root, &runtime, &cache, &["--session-clean"]);
    assert!(
        cleared.status.success(),
        "{}",
        String::from_utf8_lossy(&cleared.stderr)
    );
    assert!(
        String::from_utf8(cleared.stdout)
            .unwrap()
            .contains("forgot 2 stopped sessions")
    );
    let listing = run_cli(&root, &runtime, &cache, &["--session-list"]);
    assert!(listing.status.success());
    let listing = String::from_utf8(listing.stdout).unwrap();
    assert!(!listing.contains(&first_display), "{listing}");
    assert!(!listing.contains(&second_display), "{listing}");
}

#[test]
fn include_hidden_lists_and_stops_hosts_outside_the_current_environment() {
    let root = sandbox();
    let first_runtime = root.join("runtime-one");
    let second_runtime = root.join("runtime-two");
    let first_cache = root.join("cache-one");
    let second_cache = root.join("cache-two");
    for runtime in [&first_runtime, &second_runtime] {
        fs::create_dir_all(runtime).unwrap();
        fs::set_permissions(runtime, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let first = root.join("first");
    let second = root.join("second");
    for project in [&first, &second] {
        fs::create_dir_all(project.join(".runyte")).unwrap();
    }

    let mut first_host = spawn_host(&first, &first_runtime, &first_cache);
    let mut second_host = spawn_host(&second, &second_runtime, &second_cache);
    let first_display = first.canonicalize().unwrap().display().to_string();
    let second_display = second.canonicalize().unwrap().display().to_string();
    for (runtime, cache, host) in [
        (&first_runtime, &first_cache, &mut first_host),
        (&second_runtime, &second_cache, &mut second_host),
    ] {
        if wait_until_running(&root, runtime, cache, &mut [host]).is_none() {
            return;
        }
    }

    let local = run_cli(&root, &first_runtime, &first_cache, &["--session-list"]);
    let local = String::from_utf8(local.stdout).unwrap();
    assert!(local.contains(&first_display), "{local}");
    assert!(!local.contains(&second_display), "{local}");

    let all = run_cli(
        &root,
        &first_runtime,
        &first_cache,
        &["--session-list", "--include-hidden"],
    );
    assert!(
        all.status.success(),
        "{}",
        String::from_utf8_lossy(&all.stderr)
    );
    let all = String::from_utf8(all.stdout).unwrap();
    assert!(all.contains(&first_display), "{all}");
    assert!(all.contains(&second_display), "{all}");

    let stopped_local = run_cli(&root, &first_runtime, &first_cache, &["--session-stop-all"]);
    assert!(
        stopped_local.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped_local.stderr)
    );
    assert!(first_host.stopped_successfully());
    assert!(
        second_host.exited().is_none(),
        "current-namespace stop reached the other namespace"
    );

    let stopped = run_cli(
        &root,
        &first_runtime,
        &first_cache,
        &["--session-stop-all", "--include-hidden"],
    );
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    assert!(second_host.stopped_successfully());
}

#[test]
fn identical_workspace_hosts_remain_isolated_until_an_explicit_owner_wide_stop() {
    let root = sandbox();
    let first_runtime = root.join("runtime-one");
    let second_runtime = root.join("runtime-two");
    let first_cache = root.join("cache-one");
    let second_cache = root.join("cache-two");
    for runtime in [&first_runtime, &second_runtime] {
        fs::create_dir_all(runtime).unwrap();
        fs::set_permissions(runtime, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let project = root.join("project");
    fs::create_dir_all(project.join(".runyte")).unwrap();
    let display = project.canonicalize().unwrap().display().to_string();

    let mut first_host = spawn_host(&project, &first_runtime, &first_cache);
    let mut second_host = spawn_host(&project, &second_runtime, &second_cache);
    for (runtime, cache, host) in [
        (&first_runtime, &first_cache, &mut first_host),
        (&second_runtime, &second_cache, &mut second_host),
    ] {
        if wait_until_running(&root, runtime, cache, &mut [host]).is_none() {
            return;
        }
    }

    let inventory_rows = fs::read_dir(root.join("all-hosts"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect::<Vec<_>>();
    assert_eq!(inventory_rows.len(), 2);
    assert_ne!(inventory_rows[0].file_name(), inventory_rows[1].file_name());

    let listed = run_cli(
        &root,
        &first_runtime,
        &first_cache,
        &["--session-list", "--include-hidden"],
    );
    assert!(
        listed.status.success(),
        "{}",
        String::from_utf8_lossy(&listed.stderr)
    );
    assert_eq!(
        String::from_utf8(listed.stdout)
            .unwrap()
            .lines()
            .filter(|line| line.contains(&display) && line.contains("running"))
            .count(),
        2
    );

    let stopped = run_cli(
        &root,
        &first_runtime,
        &first_cache,
        &["--session-stop-all", "--include-hidden"],
    );
    assert!(
        stopped.status.success(),
        "{}",
        String::from_utf8_lossy(&stopped.stderr)
    );
    assert!(first_host.stopped_successfully());
    assert!(second_host.stopped_successfully());
}
