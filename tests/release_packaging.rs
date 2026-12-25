// SPDX-License-Identifier: MPL-2.0

use std::{collections::HashSet, fs, path::Path, process::Command};

fn repository_files_below(root: &Path, directory: &Path, files: &mut Vec<String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            // Cargo excludes nested packages, including their build artifacts,
            // even when the parent's include patterns cover the directory.
            if !path.join("Cargo.toml").is_file() {
                repository_files_below(root, &path, files);
            }
        } else {
            files.push(
                path.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

#[test]
fn cargo_metadata_declares_the_editor_binary() {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let package = metadata["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|package| package["name"] == "runyte")
        .unwrap();
    assert_eq!(package["default_run"], "runyte");
    let mut binaries = package["targets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|target| {
            target["kind"]
                .as_array()
                .unwrap()
                .iter()
                .any(|kind| kind == "bin")
        })
        .map(|target| target["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    binaries.sort_unstable();
    assert_eq!(binaries, ["runyte"]);
}

#[test]
fn published_crate_contains_the_runtime_inputs_and_not_repository_context() {
    let output = Command::new(env!("CARGO"))
        .args(["package", "--list", "--locked", "--allow-dirty"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let files = String::from_utf8(output.stdout).unwrap().replace('\\', "/");
    let files = files.lines().collect::<HashSet<_>>();
    for required in [
        "build.rs",
        "Cargo.lock",
        "Cargo.toml",
        "LICENSE",
        "NOTICE",
        "README.md",
        "THIRD_PARTY_NOTICES.md",
        "config.example.yaml",
        "resources/logo/ascii/logo.txt",
        "resources/key-tables/presets/runyte.yaml",
        "resources/key-tables/presets/vim.yaml",
    ] {
        assert!(files.contains(required), "crate omits {required}");
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut runtime_sources = Vec::new();
    repository_files_below(root, &root.join("src"), &mut runtime_sources);
    runtime_sources.retain(|path| !path.starts_with("src/app/tests/"));
    repository_files_below(root, &root.join("docs"), &mut runtime_sources);
    repository_files_below(root, &root.join("licenses"), &mut runtime_sources);
    for required in runtime_sources {
        assert!(files.contains(required.as_str()), "crate omits {required}");
    }
    assert!(
        files.iter().all(|path| !path.starts_with("context/")),
        "development context leaked into the crate: {files:?}"
    );
    assert!(
        files.iter().all(|path| !path.starts_with("tests/")),
        "repository-only tests leaked into the crate: {files:?}"
    );
    assert!(
        files
            .iter()
            .all(|path| !path.starts_with("docs/plugins/todo/rust/")),
        "the independent Rust plugin package leaked into the editor crate: {files:?}"
    );
    assert!(
        files.iter().all(|path| !path.starts_with("src/app/tests/")),
        "in-source repository tests leaked into the crate: {files:?}"
    );
}

#[test]
fn ci_enforces_the_committed_dependency_graph() {
    let workflow =
        fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/ci.yml"))
            .unwrap();
    let workflow: serde_yaml::Value = serde_yaml::from_str(&workflow).unwrap();
    let jobs = workflow["jobs"].as_mapping().unwrap();
    for (job, command) in [
        (
            "gates",
            "cargo clippy --all-targets --locked -- -D warnings",
        ),
        (
            "gates",
            "cargo llvm-cov --locked --package runyte --no-report",
        ),
        (
            "macos",
            "cargo llvm-cov --locked --package runyte --no-report",
        ),
        (
            "performance",
            "cargo test --release --locked --features startup-timing --test performance -- --ignored --test-threads=1",
        ),
        (
            "performance",
            "cargo test --release --locked --test syntax incremental_reparse_is_far_cheaper_than_a_full_parse -- --ignored --exact --test-threads=1",
        ),
        ("floor", "cargo build --release --locked"),
        ("msrv", "cargo +1.89 check -p runyte --all-targets --locked"),
    ] {
        let steps = jobs[serde_yaml::Value::from(job)]["steps"]
            .as_sequence()
            .unwrap();
        let has_command = steps.iter().any(|step| {
            if step["run"].as_str() == Some(command) {
                return true;
            }
            if step["uses"].as_str() != Some("./.ci-tools/.github/actions/core-coverage") {
                return false;
            }
            let action = fs::read_to_string(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(".github/actions/core-coverage/action.yml"),
            )
            .unwrap();
            let action: serde_yaml::Value = serde_yaml::from_str(&action).unwrap();
            action["runs"]["steps"]
                .as_sequence()
                .unwrap()
                .iter()
                .any(|step| step["run"].as_str() == Some(command))
        });
        assert!(has_command, "CI job {job} omits locked command: {command}");
    }
}

#[test]
fn binary_release_is_tag_bound_native_and_narrowly_privileged() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/release.yml");
    let source = fs::read_to_string(path).unwrap();
    let workflow: serde_yaml::Value = serde_yaml::from_str(&source).unwrap();

    assert_eq!(workflow["permissions"]["contents"], "read");
    assert_eq!(
        workflow["jobs"]["publish"]["permissions"]["contents"],
        "write"
    );
    assert_eq!(
        workflow["on"]["workflow_dispatch"]["inputs"]["tag"]["required"],
        true
    );
    assert_eq!(
        workflow["concurrency"]["group"],
        "binary-release-${{ github.event_name == 'workflow_dispatch' && inputs.tag || github.ref_name }}"
    );
    assert_eq!(workflow["concurrency"]["cancel-in-progress"], false);

    assert_eq!(
        workflow["jobs"]["build"]["strategy"]["matrix"]["include"],
        "${{ fromJSON(needs.validate.outputs.targets) }}"
    );
    let retained = source
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("targets='")
                .and_then(|line| line.strip_suffix('\''))
        })
        .unwrap();
    let entries: Vec<serde_json::Value> = serde_json::from_str(retained).unwrap();
    let matrix = entries
        .iter()
        .map(|entry| {
            (
                entry["target"].as_str().unwrap(),
                entry["runner"].as_str().unwrap(),
            )
        })
        .collect::<HashSet<_>>();
    assert_eq!(
        matrix,
        HashSet::from([
            ("x86_64-unknown-linux-gnu", "ubuntu-22.04"),
            ("aarch64-unknown-linux-gnu", "ubuntu-22.04-arm"),
            ("x86_64-apple-darwin", "macos-15-intel"),
            ("aarch64-apple-darwin", "macos-15"),
        ])
    );
    assert!(source.contains("if test -f src/terminal/pty_windows.rs; then"));
    assert!(source.contains("if test -f crates/runyte-desktop/Cargo.toml; then"));
    assert!(source.contains("expected=\"$expected (terminal edition)\""));
    assert!(source.contains(r#"{"target":"x86_64-pc-windows-msvc","runner":"windows-latest"}"#));

    let macos = &workflow["jobs"]["macos-desktop"];
    assert_eq!(macos["runs-on"], "macos-15");
    assert!(
        workflow["jobs"]["publish"]["needs"]
            .as_sequence()
            .unwrap()
            .contains(&serde_yaml::Value::from("macos-desktop"))
    );
    assert!(workflow["jobs"]["publish"]["if"].as_str().unwrap().contains(
        "&& (needs['macos-desktop'].result == 'success' || (needs.validate.outputs.desktop != 'true' && needs['macos-desktop'].result == 'skipped'))"
    ));
    let macos_steps = macos["steps"].as_sequence().unwrap();
    assert!(
        macos_steps
            .iter()
            .any(|step| step["env"]["MACOSX_DEPLOYMENT_TARGET"] == "11.0")
    );
    let step = |name: &str| {
        macos_steps
            .iter()
            .find(|step| step["name"] == name)
            .unwrap_or_else(|| panic!("macOS desktop job has no step {name:?}"))
    };
    // A historical tag keeps its unsigned app out of the release.
    let unsigned = step("Upload a historical tag's unsigned app");
    assert_eq!(
        unsigned["if"],
        "needs.validate.outputs.macos_signed != 'true'"
    );
    assert!(
        !unsigned["with"]["name"]
            .as_str()
            .unwrap()
            .starts_with("release-")
    );
    assert!(
        unsigned["with"]["path"]
            .as_str()
            .unwrap()
            .ends_with("-unsigned.app.zip")
    );
    assert!(
        source.contains(
            "python3 contrib/packaging/sign_macos.py app --help | grep -q -- '--keychain'"
        )
    );
    // Only one step receives the signing secrets, and the keychain they are
    // loaded into is removed whatever happens after it.
    let secret_steps: Vec<_> = macos_steps
        .iter()
        .filter(|step| serde_yaml::to_string(step).unwrap().contains("secrets."))
        .collect();
    assert_eq!(secret_steps.len(), 1);
    assert_eq!(
        secret_steps[0]["name"],
        "Load the Developer ID identity into a temporary keychain"
    );
    assert_eq!(source.matches("${{ secrets.").count(), 5);
    assert!(
        step("Remove the temporary signing keychain")["if"]
            .as_str()
            .unwrap()
            .starts_with("always() && ")
    );
    let signed = step("Upload the signed app archive and disk image");
    assert_eq!(signed["with"]["name"], "release-macos-desktop");
    let signed_paths = signed["with"]["path"].as_str().unwrap();
    assert!(signed_paths.contains("-universal-apple-darwin.tar.xz"));
    assert!(signed_paths.contains("/Runyte-${{ needs.validate.outputs.version }}.dmg"));

    // The Windows desktop archive is built only from a tag that has the
    // launcher, and a release waits for it when it is.
    let windows_desktop = &workflow["jobs"]["windows-desktop"];
    assert_eq!(windows_desktop["runs-on"], "windows-latest");
    assert_eq!(
        windows_desktop["if"],
        "needs.validate.outputs.windows_desktop == 'true'"
    );
    assert!(source.contains(
        "grep -q 'windows_subsystem = \"windows\"' crates/runyte-desktop/src/app_launcher.rs"
    ));
    assert!(
        workflow["jobs"]["publish"]["needs"]
            .as_sequence()
            .unwrap()
            .contains(&serde_yaml::Value::from("windows-desktop"))
    );
    assert!(workflow["jobs"]["publish"]["if"].as_str().unwrap().contains(
        "&& (needs['windows-desktop'].result == 'success' || (needs.validate.outputs.windows_desktop != 'true' && needs['windows-desktop'].result == 'skipped'))"
    ));
    let windows_steps = windows_desktop["steps"].as_sequence().unwrap();
    let windows_step = |name: &str| {
        windows_steps
            .iter()
            .find(|step| step["name"] == name)
            .unwrap_or_else(|| panic!("Windows desktop job has no step {name:?}"))
    };
    assert!(
        windows_step("Build desktop executables from the release tag")["run"]
            .as_str()
            .unwrap()
            .lines()
            .any(|line| line.trim()
                == "cargo build --release --locked -p runyte-desktop --features app-launcher --bins")
    );
    let accepted = windows_step("Package and accept the extracted desktop archive")["run"]
        .as_str()
        .unwrap();
    assert!(accepted.contains("contrib/packaging/package.py windows"));
    assert!(accepted.contains("Expand-Archive"));
    assert!(accepted.contains("contrib/packaging/check_package.py"));
    assert!(accepted.contains("--window"));
    let uploaded = windows_step("Upload accepted desktop archive");
    assert_eq!(uploaded["with"]["name"], "release-windows-desktop");
    assert!(
        uploaded["with"]["path"]
            .as_str()
            .unwrap()
            .ends_with("-x86_64-pc-windows-msvc.zip")
    );
    assert!(
        source
            .contains("test -f \"dist/runyte-desktop-${RELEASE_TAG}-x86_64-pc-windows-msvc.zip\"")
    );

    assert!(source.contains("cargo build --release --locked --target \"$TARGET\""));
    assert!(source.contains("${TERMINAL_PREFIX}-${RELEASE_TAG}-${TARGET}.tar.xz"));
    assert!(
        source.contains(
            "sha256sum runyte-*.tar.xz runyte-*.zip Runyte-*.dmg | sort -k2 > SHA256SUMS"
        )
    );
    assert!(
        source
            .lines()
            .any(|line| line.trim() == "terminal_prefix=runyte")
    );
    assert!(source.contains("terminal_prefix=runyte-terminal"));
    assert!(source.contains("Compress-Archive -LiteralPath $packageDir"));
    // Every archive provides runed beside runyte: a link where the format
    // holds one, a copy in the Windows zip.
    assert!(source.contains(r#"ln -s runyte "$package_dir/runed""#));
    assert!(source.contains(r#"(Join-Path $packageDir "runed.exe")"#));
    assert!(source.contains("gh release upload \"$RELEASE_TAG\" dist/* --clobber"));
    assert!(!source.contains("${{ inputs.tag }}"));
    for required in [
        "README.md",
        "LICENSE",
        "NOTICE",
        "THIRD_PARTY_NOTICES.md",
        "config.example.yaml",
        "cp -R licenses",
        "docs/user-guide.md",
        r#"cp -R docs/user-guide "$package_dir/docs/user-guide""#,
        r#"Copy-Item -Recurse -LiteralPath docs/user-guide -Destination "$packageDir/docs/user-guide""#,
    ] {
        assert!(source.contains(required), "archive omits {required}");
    }

    for action in source
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("- uses: "))
    {
        let (_, revision) = action
            .split_once('@')
            .unwrap_or_else(|| panic!("action is not pinned: {action}"));
        let revision = revision.split_whitespace().next().unwrap();
        assert_eq!(revision.len(), 40, "action is not SHA-pinned: {action}");
        assert!(
            revision.bytes().all(|byte| byte.is_ascii_hexdigit()),
            "action is not SHA-pinned: {action}"
        );
    }
}

#[test]
fn editor_help_hides_internal_options_and_uses_workspace_modes() {
    let root = runyte::test_support::TestRuntimeRoot::new("help").unwrap();
    // `--cwd-file` is an internal detail of the `runyte()` shell function
    // documented in README.md, not something anyone should pass by hand, so
    // it must not appear in the discoverable `OPTIONS:` list. `--help` must
    // still say that :quit-here exists and how to enable it, just without
    // naming the flag.
    let output = Command::new(env!("CARGO_BIN_EXE_runyte"))
        .arg("--help")
        .envs(runyte::test_support::state_environment(
            std::path::Path::new(&(root.join("config"))),
        ))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--init DIRECTORY"));
    assert!(!help.contains("-i, --init"));
    assert!(!help.contains("--cwd-file"));
    assert!(!help.contains("--project-root"));
    assert!(!help.contains("--detached-host"));
    assert!(!help.contains("--attach"));
    assert!(!help.contains("--window"));
    assert!(help.ends_with(
        "Terminal edition. For the desktop edition, see https://github.com/runyte/runyte#editions\n"
    ));
    for spelling in [
        "--list-workspaces",
        "--shutdown-workspace",
        "--restart-workspace",
        "--name-workspace",
        "--rename-workspace",
        "--list-hosts",
        "--shutdown-host",
        "--restart-host",
        "--name-host",
        "--rename-host",
        "--workspace-list",
        "--wls",
        "--workspace-stop",
        "--wst",
        "--workspace-stop-all",
        "--workspace-clear-all",
        "--workspace-restart",
        "--workspace-name",
        "--workspace-rename",
    ] {
        assert!(!help.contains(spelling), "help still contains {spelling}");
    }
    assert!(help.contains("--ide"));
    assert!(help.contains("--mux"));
    assert!(help.contains("-l, --session-list"));
    assert!(help.contains("--include-hidden"));
    assert!(help.contains("--session-clean"));
    assert!(!help.contains("--all-namespaces"));
    assert!(!help.contains("--session-start"));
    assert!(!help.contains("--session-clear-all"));
    assert!(help.contains("-s, --session-stop [WORKSPACE]"));
    assert!(help.contains("--session-rename WORKSPACE NAME"));
    assert!(help.contains("-f, --force"));
    // `host` and `client` are internal roles, not the vocabulary a reader is
    // given. The one exception is `host.log`: that is the actual file name a
    // persistent session's diagnostic log has on disk, and help has to name a
    // path somebody can open.
    let prose = help.replace("host.log", "");
    assert!(!prose.contains("host"));
    assert!(!prose.contains("client"));
    assert!(help.contains(":quit-here"));
    assert!(help.contains("runyte()"));
    assert!(help.contains("README.md"));
}

#[test]
fn cwd_file_option_still_works_though_undocumented() {
    // Hiding --cwd-file from --help must not stop it from working: the
    // documented runyte() shell function still passes it on every invocation.
    // --session-list accepts and ignores the option (see the comment above
    // its handling in src/cli.rs), so it exercises the flag end to end
    // without needing a running host.
    //
    // Isolate the process from the real XDG runtime/cache directories, as
    // tests/persistent_host.rs does, so this never touches the person's own
    // workspace registry.
    let root = runyte::test_support::TestRuntimeRoot::new("cwd-file-help").unwrap();
    let runtime_dir = root.create_private_dir("runtime").unwrap();
    let cache_dir = root.create_private_dir("cache").unwrap();
    let config_dir = root.create_private_dir("config").unwrap();
    let cwd_file = root.join("cwd");

    let output = Command::new(env!("CARGO_BIN_EXE_runyte"))
        .args(["--cwd-file", cwd_file.to_str().unwrap(), "--session-list"])
        .env("XDG_RUNTIME_DIR", &runtime_dir)
        .env("XDG_CACHE_HOME", &cache_dir)
        .envs(runyte::test_support::state_environment(
            std::path::Path::new(&(&config_dir)),
        ))
        .env("XDG_CONFIG_HOME", &config_dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // --session-list never writes to the handoff file.
    assert!(!cwd_file.exists() || fs::read(&cwd_file).unwrap().is_empty());
}

#[test]
fn documented_shell_wrapper_avoids_zsh_read_only_parameters() {
    let guide = runyte::manual::USER_GUIDE;
    assert!(guide.contains("local runyte_tmp runyte_cwd runyte_exit"));
    assert!(!guide.contains("local tmp cwd status"));
    assert!(!guide.contains("status=$?"));
}

#[test]
fn terminal_version_and_window_refusal_identify_the_edition() {
    let root = runyte::test_support::TestRuntimeRoot::new("edition-cli").unwrap();
    let run = |arg| {
        Command::new(env!("CARGO_BIN_EXE_runyte"))
            .arg(arg)
            .envs(runyte::test_support::state_environment(
                std::path::Path::new(&(root.join("config"))),
            ))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .output()
            .unwrap()
    };
    let version = run("--version");
    assert!(version.status.success());
    assert_eq!(
        String::from_utf8(version.stdout).unwrap(),
        format!("runyte {} (terminal edition)\n", runyte::VERSION)
    );
    let window = run("--window");
    assert!(!window.status.success());
    assert!(String::from_utf8(window.stderr).unwrap().contains("--window is part of the Runyte desktop edition; this is the terminal edition. See https://github.com/runyte/runyte#editions"));
}
