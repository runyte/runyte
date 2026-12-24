// SPDX-License-Identifier: MPL-2.0

use std::{env, fs, path::PathBuf};

fn main() {
    build_identity();
    let directory = PathBuf::from("docs/user-guide");
    println!("cargo:rerun-if-changed=docs/user-guide");
    let index = fs::read_to_string(directory.join("README.md")).expect("user guide index");
    let chapters: Vec<_> = index
        .lines()
        // An indented entry belongs to the chapter above it.
        .filter_map(|line| line.trim_start().strip_prefix("- ["))
        .map(|line| {
            line.split_once("](")
                .expect("chapter link")
                .1
                .trim_end_matches(')')
        })
        .collect();
    let mut guide = String::from("# Runyte user guide\n\n");
    for chapter in &chapters {
        let source = fs::read_to_string(directory.join(chapter)).expect("user guide chapter");
        let mut body = source
            .split("<!-- navigation -->")
            .next()
            .unwrap()
            .trim_end()
            .to_owned();
        for target in &chapters {
            body = body.replace(&format!("]({target}#"), "](#");
        }
        body = body
            .replace("](../../", "](https://github.com/runyte/runyte/blob/main/")
            .replace(
                "](../",
                "](https://github.com/runyte/runyte/blob/main/docs/",
            );
        guide.push_str(&body);
        guide.push_str("\n\n");
    }
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("user-guide.md");
    if fs::read_to_string(&output).ok().as_deref() != Some(&guide) {
        fs::write(output, guide).expect("assembled user guide");
    }
}

// Git metadata is watched explicitly: a commit-only change must invalidate a
// marker even if none of the Rust sources or embedded guide files changed.
fn build_identity() {
    use std::process::Command;
    fn git(args: &[&str]) -> Option<String> {
        let output = Command::new("git")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_COMMON_DIR")
            .env_remove("GIT_INDEX_FILE")
            .args(args)
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
    let version = env::var("CARGO_PKG_VERSION").expect("package version");
    let mut identity = version;
    // Packaged sources may be unpacked inside an unrelated checkout. Only a
    // Git directory/file belonging to this package enables commit identity.
    if PathBuf::from(".git").exists() {
        for name in ["HEAD", "packed-refs"] {
            if let Some(path) = git(&["rev-parse", "--git-path", name])
                && PathBuf::from(&path).exists()
            {
                println!("cargo:rerun-if-changed={path}");
            }
        }
        if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"])
            && let Some(path) = git(&["rev-parse", "--git-path", &reference])
        {
            let reference = PathBuf::from(&path);
            if reference.exists() {
                println!("cargo:rerun-if-changed={path}");
            } else if let Some(parent) = reference.ancestors().skip(1).find(|path| path.exists()) {
                // Packing removes the loose ref; a later commit recreates it.
                // A missing-file watch makes Cargo rebuild on every invocation.
                println!("cargo:rerun-if-changed={}", parent.display());
            }
        }
        if let Some(commit) = git(&["rev-parse", "--verify", "HEAD"]) {
            identity.push('+');
            identity.push_str(&commit);
        } else {
            // A checkout with unreadable identity is not a packaged release.
            // Disable markers rather than sharing a version-only identity.
            identity.clear();
        }
    }
    // A linked worktree uses a file; watch its presence so relocating packaged
    // sources cannot retain absolute Git metadata paths from the old checkout.
    // Ordinary checkouts already watch .git/HEAD and refs: do not recursively
    // watch their entire object database and index on every Cargo invocation.
    if PathBuf::from(".git").is_file() {
        println!("cargo:rerun-if-changed=.git");
    } else if !PathBuf::from(".git").exists() {
        // Packaged sources have no Git metadata to watch. Missing-file watches
        // force perpetual rebuilds. Refresh discovery on compiler/source edits
        // as well, in case this packaged tree is later made into a checkout.
        for path in ["src", "Cargo.toml", "Cargo.lock"] {
            if PathBuf::from(path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
    println!("cargo:rustc-env=RUNYTE_BUILD_ID={identity}");
    println!(
        "cargo:rustc-env=RUNYTE_BUILD_TARGET={}",
        env::var("TARGET").expect("build target")
    );
}
