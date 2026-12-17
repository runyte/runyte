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
    parser.add_argument("--cases", nargs="+", choices=["vim-defaults-off", "vim-defaults-on", "vim-preset"],
                        default=["vim-defaults-off", "vim-defaults-on"],
                        help="vim-preset compares keys.preset: vim with the candidate's default keys")
    parser.add_argument("--baseline-defaults", action="store_true",
                        help="the baseline predates keys.preset: null and needs keys.defaults: false")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    baseline, candidate = args.baseline.resolve(), args.candidate.resolve()
    here = Path(__file__).resolve().parent
    source = (here.parent / "tests/fixtures/keymap/vim-acceptance.yaml").read_text()
    # The same keys in the format the baseline binary reads.
    baseline_source = (here / "vim-acceptance-0.5.yaml").read_text()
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

        # The acceptance fixtures compare binaries, each given the keys in the
        # format it reads. The shipped preset is new, so its baseline is the
        # candidate binary with the default Runyte keys.
        def on(text):
            return text.replace("preset: null", "preset: runyte")
        cases = {"vim-defaults-off": (source, None, baseline_source),
                 "vim-defaults-on": (on(source), None, on(baseline_source)),
                 "vim-preset": ("keys:\n  preset: vim", "", None)}

        def sample(case, kind, index):
            text, default_keys, baseline_text = cases[case]
            if kind == "baseline":
                text = default_keys if default_keys is not None else baseline_text
            if kind == "baseline" and args.baseline_defaults:
                text = text.replace("preset: null", "defaults: false").replace("preset: runyte", "defaults: true")
            (config / "config.yaml").write_text(text + "\nlsp: {enable: false}\n")
            if kind == "miss":
                marker.unlink(missing_ok=True)
            before = list(os.getloadavg()) if hasattr(os, "getloadavg") else None
            stamp = marker.stat().st_mtime_ns if kind == "hit" else None
            binary = baseline if kind == "baseline" and default_keys is None else candidate
            measured = editions.terminal_sample(str(binary), env, fixture, "editor")
            if kind in ["miss", "hit"]:
                assert marker.is_file(), "configuration did not record clean verification"
            if kind == "hit":
                assert marker.stat().st_mtime_ns == stamp, "cache hit rewrote the marker"
            return {"case": case, "kind": kind, "round": index, "load": before, **measured}

        for case in args.cases:
            sample(case, "miss", -1)
            sample(case, "hit", -1)
            for index in range(args.runs):
                order = ["baseline", "miss", "hit"] if index % 2 == 0 else ["miss", "hit", "baseline"]
                for kind in order:
                    samples.append(sample(case, kind, index))
                print(f"{args.profile} {case}: {index + 1}/{args.runs}", flush=True)
    result = {"platform": platform.platform(), "machine": platform.machine(), "profile": args.profile,
              # Only the acceptance fixtures run the baseline binary.
              "baseline_commit": "3125a4fc7eafe3c8fc2201b698ee1b0db8a393a7"
              if set(args.cases) - {"vim-preset"} else None,
              "baseline_sha256": digest(baseline),
              "candidate_sha256": digest(candidate), "runs": args.runs, "samples": samples,
              "cases": args.cases,
              "contract": "Launch until a visible edit, subsequently verified by saving exact contents; ordinary CLI binaries, editor mode. "
                          "The vim-preset baseline is the candidate binary with default keys."}
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    for case in args.cases:
        values = {kind: statistics.median(row["ready_to_edit"] for row in samples if row["case"] == case and row["kind"] == kind)
                  for kind in ["baseline", "miss", "hit"]}
        print(case, json.dumps(values), "miss change %", (values["miss"] / values["baseline"] - 1) * 100)


if __name__ == "__main__":
    main()
