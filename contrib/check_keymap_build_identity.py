#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Exercise the production build script in a tiny disposable Cargo package."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

SOURCE = Path(__file__).resolve().parents[1]


def run(args, cwd, env):
    return subprocess.check_output(args, cwd=cwd, env=env, text=True).strip()


def main():
    with tempfile.TemporaryDirectory(prefix="runyte-build-identity-") as temporary:
        root = Path(temporary)
        project = root / "project"
        project.mkdir()
        (project / "src").mkdir()
        (project / "docs/user-guide").mkdir(parents=True)
        (project / "docs/user-guide/README.md").write_text("# Guide\n")
        (project / "Cargo.toml").write_text('[package]\nname="identity-probe"\nversion="1.2.3"\nedition="2024"\n')
        (project / "src/main.rs").write_text('fn main() { println!("{}", env!("RUNYTE_BUILD_ID")); }\n')
        shutil.copyfile(SOURCE / "build.rs", project / "build.rs")
        env = dict(os.environ, CARGO_TARGET_DIR=str(root / "target"), GIT_CONFIG_GLOBAL=os.devnull,
                   GIT_CONFIG_NOSYSTEM="1", GIT_AUTHOR_NAME="Fixture", GIT_AUTHOR_EMAIL="fixture@example.invalid",
                   GIT_COMMITTER_NAME="Fixture", GIT_COMMITTER_EMAIL="fixture@example.invalid")
        cargo = ["cargo", "run", "--quiet", "--offline"]
        package_env = dict(env, CARGO_TARGET_DIR=str(root / "package-target"))
        assert run(cargo, project, package_env) == "1.2.3"
        package_executable = root / "package-target/debug" / ("identity-probe.exe" if os.name == "nt" else "identity-probe")
        previous = package_executable.stat().st_mtime_ns
        assert run(cargo, project, package_env) == "1.2.3"
        assert package_executable.stat().st_mtime_ns == previous, "packaged sources caused a no-op rebuild"
        run(["git", "init", "-q"], project, env)
        run(["git", "add", "."], project, env)
        run(["git", "commit", "-qm", "fixture"], project, env)
        first = run(["git", "rev-parse", "HEAD"], project, env)
        assert run(cargo, project, env) == f"1.2.3+{first}"
        run(["git", "commit", "--allow-empty", "-qm", "commit only"], project, env)
        second = run(["git", "rev-parse", "HEAD"], project, env)
        assert second != first
        assert run(cargo, project, env) == f"1.2.3+{second}"
        executable = root / "target/debug" / ("identity-probe.exe" if os.name == "nt" else "identity-probe")
        previous = executable.stat().st_mtime_ns
        assert run(cargo, project, env) == f"1.2.3+{second}"
        assert executable.stat().st_mtime_ns == previous, "unchanged Cargo invocation rebuilt the executable"

        worktree = root / "worktree"
        run(["git", "worktree", "add", "-qb", "linked", str(worktree)], project, env)
        assert run(cargo, worktree, env) == f"1.2.3+{second}"
        run(["git", "pack-refs", "--all"], worktree, env)
        assert run(cargo, worktree, env) == f"1.2.3+{second}"
        previous = executable.stat().st_mtime_ns
        assert run(cargo, worktree, env) == f"1.2.3+{second}"
        assert executable.stat().st_mtime_ns == previous, "packed refs caused a no-op rebuild"
        run(["git", "commit", "--allow-empty", "-qm", "linked commit only"], worktree, env)
        third = run(["git", "rev-parse", "HEAD"], worktree, env)
        assert run(cargo, worktree, env) == f"1.2.3+{third}"
        run(["git", "checkout", "--detach", first], worktree, env)
        assert run(cargo, worktree, env) == f"1.2.3+{first}"
        # A package nested inside somebody else's checkout has no Git identity.
        packaged = project / "packaged"
        shutil.copytree(worktree, packaged, ignore=shutil.ignore_patterns(".git"))
        assert run(cargo, packaged, dict(env, CARGO_TARGET_DIR=str(root / "nested-package-target"))) == "1.2.3"
        (packaged / ".git").write_text("gitdir: nonexistent-checkout-metadata\n")
        assert run(cargo, packaged, dict(env, CARGO_TARGET_DIR=str(root / "invalid-git-target"))) == ""
        print("build identity: package fallback, commit-only changes, linked worktree, packed refs, detached HEAD and unavailable identity passed")


if __name__ == "__main__":
    main()
