#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Alternating fresh-process baseline, verification miss and hit samples."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile
import time


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--profile", choices=["debug", "release"], required=True)
    parser.add_argument("--runs", type=int, default=10)
    parser.add_argument("--json", type=Path, required=True)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    binary = args.binary.resolve()
    samples = []
    with tempfile.TemporaryDirectory(prefix="runyte-verified-probe-") as temporary:
        directory = Path(temporary) / "keymaps"

        def sample(kind, index):
            if kind == "miss":
                (directory / "verified").unlink(missing_ok=True)
            argv = [str(binary)]
            argv += ["--verification-baseline"] if kind == "baseline" else ["--verified-cache", str(directory)]
            before = list(os.getloadavg()) if hasattr(os, "getloadavg") else None
            started = time.monotonic()
            output = subprocess.check_output(argv, text=True, timeout=180)
            rows = [json.loads(line) for line in output.splitlines()]
            return {"kind": kind, "round": index, "load": before,
                    "elapsed_seconds": time.monotonic() - started, "cases": rows}

        # A discarded miss/hit pair warms code and filesystem caches. Verification
        # markers alone are removed between measured pairs; every run is a child.
        sample("miss", -1)
        sample("hit", -1)
        for index in range(args.runs):
            order = ["baseline", "miss", "hit"] if index % 2 == 0 else ["miss", "hit", "baseline"]
            for kind in order:
                samples.append(sample(kind, index))
                print(f"{args.profile}: round {index + 1}/{args.runs} {kind}", flush=True)
    with binary.open("rb") as stream:
        binary_hash = hashlib.file_digest(stream, "sha256").hexdigest()
    result = {"platform": platform.platform(), "machine": platform.machine(),
              "profile": args.profile, "runs": args.runs,
              "binary_sha256": binary_hash,
              "samples": samples,
              "limitations": "Synchronous compilation/construction/reload, not frontend readiness. Load is recorded; no claim of an idle host."}
    args.json.parent.mkdir(parents=True, exist_ok=True)
    args.json.write_text(json.dumps(result, indent=2) + "\n")
    for case in samples[0]["cases"]:
        name = case["case"]
        medians = {}
        for kind in ["baseline", "miss", "hit"]:
            rows = [row for sample_ in samples if sample_["kind"] == kind for row in sample_["cases"] if row["case"] == name]
            medians[kind] = {field: round(statistics.median(row[field] for row in rows) / 1e6, 3)
                             for field in ["app_ns", "app_flow_ns", "compile_ns", "reload_ns"]}
        print(name, json.dumps(medians))


if __name__ == "__main__":
    main()
