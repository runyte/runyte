#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Compare demonstrated terminal editing with uncached, cold and warm keymaps."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import tempfile

import editions
import startup


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--profile", choices=["debug", "release"], required=True)
    parser.add_argument("--runs", type=int, default=10)
    parser.add_argument("--json", type=Path, required=True)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    baseline, candidate = args.baseline.resolve(), args.candidate.resolve()
    source = (Path(__file__).resolve().parents[1] / "tests/fixtures/keymap/vim-acceptance.yaml").read_text()
    samples = []
    with tempfile.TemporaryDirectory(prefix="runyte-keymap-readiness-") as temporary:
        root = Path(temporary)
        roots = {name: root / name for name in ["config", "cache", "state", "home", "runtime", "data"]}
        for path in roots.values():
            path.mkdir(mode=0o700)
        config = roots["config"] / "runyte"
        config.mkdir(mode=0o700)
        fixture = root / "fixture.txt"
        fixture.write_text(startup.DOCUMENT_TEXT + "\n")
        env = {"XDG_CONFIG_HOME": str(roots["config"]), "XDG_CACHE_HOME": str(roots["cache"]),
               "XDG_STATE_HOME": str(roots["state"]), "XDG_DATA_HOME": str(roots["data"]),
               "HOME": str(roots["home"]), "XDG_RUNTIME_DIR": str(roots["runtime"]),
               "RUNYTE_ALL_HOSTS_DIR": str(roots["state"] / "hosts"),
               "RUNYTE_CONTEXT_HOME": str(roots["cache"] / "context"),
               "RUNYTE_TEST_STATE_HOME": str(roots["state"] / "runyte"),
               "RUNYTE_TEST_ACCOUNT_HOME": str(roots["home"]),
               "RUNYTE_TEST_LOCAL_APP_DATA": str(roots["home"]),
               "RUNYTE_TEST_SOCKET_HOME": str(roots["state"])}
        marker = roots["cache"] / "runyte/keymaps/verified"

        def sample(case, kind, index):
            if kind == "miss":
                marker.unlink(missing_ok=True)
            before = list(os.getloadavg()) if hasattr(os, "getloadavg") else None
            stamp = marker.stat().st_mtime_ns if kind == "hit" else None
            measured = editions.terminal_sample(str(baseline if kind == "baseline" else candidate), env, fixture, "editor")
            if kind in ["miss", "hit"]:
                assert marker.is_file(), "configuration did not record clean verification"
            if kind == "hit":
                assert marker.stat().st_mtime_ns == stamp, "cache hit rewrote the marker"
            return {"case": case, "kind": kind, "round": index, "load": before, **measured}

        for case, text in [("vim-defaults-off", source), ("vim-defaults-on", source.replace("defaults: false", "defaults: true"))]:
            (config / "config.yaml").write_text(text + "\nlsp: {enable: false}\n")
            sample(case, "miss", -1)
            sample(case, "hit", -1)
            for index in range(args.runs):
                order = ["baseline", "miss", "hit"] if index % 2 == 0 else ["miss", "hit", "baseline"]
                for kind in order:
                    samples.append(sample(case, kind, index))
                print(f"{args.profile} {case}: {index + 1}/{args.runs}", flush=True)
    result = {"platform": platform.platform(), "machine": platform.machine(), "profile": args.profile,
              "baseline_commit": "3125a4fc7eafe3c8fc2201b698ee1b0db8a393a7", "baseline_sha256": digest(baseline),
              "candidate_sha256": digest(candidate), "runs": args.runs, "samples": samples,
              "contract": "Launch until a visible edit, subsequently verified by saving exact contents; ordinary CLI binaries, editor mode."}
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    for case in ["vim-defaults-off", "vim-defaults-on"]:
        values = {kind: statistics.median(row["ready_to_edit"] for row in samples if row["case"] == case and row["kind"] == kind)
                  for kind in ["baseline", "miss", "hit"]}
        print(case, json.dumps(values), "miss change %", (values["miss"] / values["baseline"] - 1) * 100)


if __name__ == "__main__":
    main()
