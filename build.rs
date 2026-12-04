// SPDX-License-Identifier: MPL-2.0

use std::{env, fs, path::PathBuf};

fn main() {
    build_identity();
    let directory = PathBuf::from("docs/user-guide");
    println!("cargo:rerun-if-changed=docs/user-guide");
    let index = fs::read_to_string(directory.join("README.md")).expect("user guide index");
    let chapters: Vec<_> = index
        .lines()
        .filter_map(|line| line.strip_prefix("- ["))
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
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("user-guide.md"),
        guide,
    )
    .expect("assembled user guide");
}

// Git metadata is watched explicitly: a commit-only change must invalidate a
// marker even if none of the Rust sources or embedded guide files changed.
fn build_identity() {
    use std::process::Command;
    fn git(args: &[&str]) -> Option<String> {
        let output = Command::new("git").args(args).output().ok()?;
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
            if let Some(path) = git(&["rev-parse", "--git-path", name]) {
                println!("cargo:rerun-if-changed={path}");
            }
        }
        if let Some(reference) = git(&["symbolic-ref", "-q", "HEAD"])
            && let Some(path) = git(&["rev-parse", "--git-path", &reference])
        {
            println!("cargo:rerun-if-changed={path}");
        }
        if let Some(commit) = git(&["rev-parse", "--verify", "HEAD"]) {
            identity.push('+');
            identity.push_str(&commit);
        }
    }
    println!("cargo:rerun-if-changed=.git");
    println!("cargo:rustc-env=RUNYTE_BUILD_ID={identity}");
    println!(
        "cargo:rustc-env=RUNYTE_BUILD_TARGET={}",
        env::var("TARGET").expect("build target")
    );
}
