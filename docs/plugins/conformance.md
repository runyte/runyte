# Application conformance and release checks

Conformance checks a plugin's public messages and behavior under refusal,
cancellation and disconnect. A schema-valid message alone cannot establish that
the plugin owns a handle, observed the current revision or has foreground
authority. Use the [authoring guide](authoring.md) for installation and the
[application contract](applications.md) for operation semantics.

## Run checks without a TUI or account

From a clean checkout, create a disposable development environment:

```sh
plugin_checks="$(mktemp -d "${TMPDIR:-/tmp}/runyte-plugin-checks.XXXXXX")"
python3 -m venv "$plugin_checks/venv"
plugin_python="$plugin_checks/venv/bin/python"
"$plugin_python" -m pip install jsonschema==4.23.0
"$plugin_python" docs/plugins/check_schema.py
"$plugin_python" docs/plugins/check_applications.py
```

`check_schema.py` checks the stable schema and the uppercase example.
`check_applications.py` checks stable fixtures and actual example processes,
including local file-manager requests and memory-provider messages. It supplies
public host messages itself; it does not connect to a running editor. Keep the
schema, SDK, examples and checks from the same checkout.

The separate external context profile has its own schema and standard-library
client. Run `python3 docs/plugins/check_context.py` with the same development
environment. Its fake Unix hosts cover admission, ownership, scope denial,
strict requests, response identity, deadlines and uncertain writes without an
agent account or network access. Local Unix socket access is required. The
ordinary schema rejects context authentication and terminal-read requests.
The frozen stable process-plugin fixtures remain unchanged.

Run the remaining SDK/controller checks:

```sh
for check in jobs writer observations validation models queries processes handoffs activity state \
             remote_provider downloads uploads upload_review remote_status \
             remote_operations media media_review
do
  "$plugin_python" "docs/plugins/check_${check}.py"
done
```

The transport fixtures additionally need their pinned development dependencies:

```sh
"$plugin_python" -m pip install -r docs/plugins/requirements-sftp.txt \
  -r docs/plugins/requirements-ftp-test.txt
for check in sftp_ui sftp ftp_ui ftp
do
  "$plugin_python" "docs/plugins/check_${check}.py"
done
```

These fixtures create temporary keys, certificates, passwords and files and run
loopback servers. They need local socket access. They do not use personal SSH
configuration, service accounts or a live FTP server. Paramiko is a plugin-side
SFTP dependency. The shipped FTP/FTPS transport uses the Python standard library.
Its test-server packages are development dependencies.

Install mpv separately, then run the real local-media checks. Null audio/video
outputs let them run without a display or audio device:

```sh
"$plugin_python" docs/plugins/check_mpv_backend.py
```

The checker uses `mpv` on `PATH`, or the `MPV` environment variable for an explicit
executable. It reports skipped real-backend cases if mpv is absent. A skip is not
evidence of playback, quietness or process cleanup. The Node example has its own
check and needs an installed Node.js runtime:

```sh
"$plugin_python" docs/plugins/check_node.py
```

The Node checker also accepts an explicit `NODE` executable and reports skips
when no runtime is available. Record those skips rather than treating them as
another language's successful conformance run.

The [todo showcase](todo/README.md) has matching Python, Rust and C checks.
Install its C/json-c build dependencies, then compile the native variants before
running the suite:

```sh
python3 docs/plugins/todo/build.py
"$plugin_python" docs/plugins/check_todo.py --require-all
```

Set `RUNYTE_TODO_BIN_DIR` to the output directory when using `build.py --output`.
The checker runs each program against the same public-wire scenarios. Compiled
variants that have not been built are skipped unless `--require-all` is supplied.
The Rust example is an independent Cargo package and is outside the editor's
canonical workspace coverage. Its behavior is measured by these process tests.

Once the Python dependencies, mpv and Node are installed and the todo variants built, run every checked-in
`check_*.py` suite through the central entry point:

```sh
"$plugin_python" docs/plugins/check_all.py --require-backends
```

The runner discovers suites in filename order and stops at the first failure.
`--require-backends` refuses missing mpv, Node or compiled todo variants instead of accepting backend
skips. Without this option, individual suites report their own skips.

Those suites supply host messages themselves. To start every example in a real
persistent host instead, build the editor and run the ignored registration test:

```sh
RUNYTE_EXAMPLE_PYTHON="$plugin_python" \
  cargo test --locked --test persistent_host plugin_examples -- --ignored
```

It configures each example with its documented capabilities, at most eight per
host, and requires `:plugins` to report every one `Running` and still running a
second later. It needs Paramiko in that Python environment, `node` on `PATH` or
in `RUNYTE_EXAMPLE_NODE`, and the todo variants under `target/todo-showcase` or
`RUNYTE_TODO_SHOWCASE`. It fails when a top-level example program is missing
from its list. Registration proves the editor accepts the example; it exercises
no command.

### Immutable compatibility gates

Required Linux/macOS jobs retain the existing conformance, real-example startup,
Rust behavior and coverage checks. `plugin-inventory` verifies full source SHAs,
file digests and vendored provenance in
[`hosts-and-clients.json`](compatibility/hosts-and-clients.json). Each retained
external plugin whose range includes the candidate runs its standard suite and
explicitly named native tests in a required matrix cell. A retained plugin
outside that range must refuse the candidate before registration. A fresh
isolated interpreter prevents the current SDK
from substituting for the vendored one; the runner checks the loaded SDK origin
and enables ru-time’s pinned-schema wire checks only for this gate. A missing
binary, missing test or skipped native test fails that cell. `check_frozen.py` also validates old plugin frames against the current
schema and current base host frames against every retained schema, then exercises
each immutable SDK's negotiation and ignored-field behavior.

[ru-time](https://github.com/runyte/ru-time) supplies the first external baseline:
commands, notes/provider save, prompt cancellation, timer activity, plugin restart,
retained documents and persistent detach/reattach. Host tests additionally cover
transactional edits/undo, stale revisions, observations/event barriers, command
and job cancellation, bounded shutdown and rejection before registration.
[`ranges.json`](compatibility/ranges.json) is shared by Rust, the SDK and ru-time
for bounds, malformed declarations, prereleases, build metadata and subsets.
Actual ru-time subprocess tests reject hosts outside its declared range.

The separate moving-head ru-time job stays advisory. It can reveal future work.
It cannot replace a retained profile or authorize a release. Adding a new release
profile preserves older profiles as rejection evidence and requires at least one
accepted frozen plugin for each candidate. Runyte owns within-range host
regressions, ru-time owns new plugin regressions and support-floor claims, and
fetch/build failures are infrastructure failures rather than compatibility success.

For development CI before the 0.5.0 release commit, `candidate.py` stages an
isolated source tree and lets Cargo update only the root version to 0.5.0. It
records this construction as `bootstrap-candidate`; at 0.5.0 or later it uses
the exact checkout. This candidate is development evidence only. To reproduce
native acceptance, run the commands below in the candidate source directory
printed by the tool, retaining an absolute `CARGO_TARGET_DIR`:

```sh
python3 docs/plugins/compatibility/candidate.py --candidate-version 0.5.0 --destination /tmp/runyte-candidate
python3 docs/plugins/compatibility/check_inventory.py --verify-upstream
python3 docs/plugins/compatibility/check_frozen.py
```

Stage 8a3 adds the authorized immutable `ru-time-v1-05` pin alongside the 0.5
candidate floor. The retained 0.3 and 0.4 pins reject the actual candidate version
before registration; the new pin runs its native suite. The requirement for at
least one accepting profile remains; rejection alone cannot certify 0.5. See the
[boundary register](../../context/reference/plugin-compatibility.md#stage-8a3-candidate-acceptance)
for the external source revision and evidence limits.

The checker needs `jsonschema`. External execution additionally takes `--checkout`,
`--host-bin` and `--host-version`. It verifies the external checkout before running
it. Pins must be publicly fetchable before CI/release acceptance. The
first actual release and later compatible releases extend the plugin's independent
oldest/newest host inventory. Exact-release-commit CI is required before publishing,
as specified in [the release runbook](../../context/reference/releasing.md).

For changes to Runyte, run the host and worker tests as well:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo llvm-cov --locked --workspace
```

The [CI workflow](../../.github/workflows/ci.yml) is the executable list of
automated checks. The [coverage register](../../context/reference/test-coverage.md)
defines the canonical measurement and current floor. Python and Node execution
are not included in Rust line coverage. CI schedules the complete plugin runner
and canonical coverage on Linux and macOS; a configured job is not evidence
that its current run or native acceptance has passed.

## What each layer proves

| Layer | Checks | Does not establish |
| --- | --- | --- |
| JSON Schema Draft 2020-12 | Message direction, variants, required fields, value shapes and declared structural bounds | Stream framing, exact encoded byte limits, ownership, current revisions or successful side effects |
| Public-wire example tests | Handshake and correlation against deterministic host messages; concrete example behavior | An actual editor's admission, foreground rules or shutdown implementation |
| SDK/controller tests | Bounded dispatch, cancellation races, baseline ordering, staging and local state machines | Real network protocol behavior or native rendering |
| Real transport/helper fixtures | Local SSH/FTP/TLS/mpv behavior, binary bytes, protocol faults and child cleanup | Every server, codec, output device or operating system |
| Runyte host/App/worker tests | Ownership, quotas, revision fences, native input semantics, cleanup and editor-state effects | Every terminal backend or measured startup/idle performance |
| Native and performance acceptance | Actual attachment/input/rendering, process lifetime and measured activity | A portable result unless repeated on each required platform/backend |

Use the schema's `$defs.hostMessage` and `$defs.pluginMessage` when checking one
direction. The schema root accepts either direction. Every line still needs a
UTF-8 byte-length check including its newline. Schema string lengths do not count
JSON escape expansion or guarantee a complete encoded frame fits. Implement
bounded decoding before retaining large containers, including staged model JSON.
Unknown plugin envelope fields and malformed structural messages can end a
connection. Unsupported methods are ordinary errors.

## Conformance matrix

The following maps implemented groups to checked-in tests. File links identify
where behavior is exercised, not a claim that a particular machine has run it.
Companion review files add fault/race cases to several groups.

| Group | Public/example checks | Host or App behavior checks |
| --- | --- | --- |
| Protocol negotiation, IDs, registration and bounded worker delivery | [check_schema.py](check_schema.py), [check_applications.py](check_applications.py), [check_node.py](check_node.py) | [worker tests](../../src/plugin/tests/worker.rs), [application tests](../../src/workspace/host/tests/plugin_applications.rs), [example registration](../../tests/persistent_host/plugin_examples.rs) |
| SDK output backpressure, local deadlines, cancellation and EOF | [check_writer.py](check_writer.py) uses actual full/broken pipes and a live example process | [worker tests](../../src/plugin/tests/worker.rs) cover host-side bounded delivery |
| Native views, staged models, patches and immutable reads | [check_models.py](check_models.py), [check_applications.py](check_applications.py) | [model tests](../../src/workspace/host/tests/plugin_models.rs), [model review](../../src/workspace/host/tests/plugin_model_review.rs) |
| Optional row actions and legacy fallback | [feature negotiation](check_compatibility.py), [schemas](check_schema.py), unchanged [Node](check_node.py) and [todo](check_todo.py) examples | [selection/menu admission](../../src/app/tests/plugin_view_queries.rs), [model and patch negotiation](../../src/workspace/host/tests/plugin_models.rs), [model bounds](../../src/plugin/tests/view_models.rs) |
| Queries, viewport metadata and accepted actions | [check_queries.py](check_queries.py) | [query tests](../../src/workspace/host/tests/plugin_view_queries.rs), [query review](../../src/workspace/host/tests/plugin_view_query_review.rs) |
| Subscription baseline/order/coalescing/resynchronization | [check_observations.py](check_observations.py) | [host observations](../../src/workspace/host/tests/plugin_observations.rs), [registry tests](../../src/plugin/tests/observation.rs) |
| Text, snapshots and selections | [check_applications.py](check_applications.py) covers structural fixtures | [application tests](../../src/workspace/host/tests/plugin_applications.rs) exercise live targets and revision fences |
| Local document open/create/save/close | [check_applications.py](check_applications.py) | [documents](../../src/workspace/host/tests/plugin_documents.rs), [document jobs](../../src/workspace/host/tests/plugin_document_jobs.rs) |
| Prompt/pick/confirm/form and revision-bound validation | [check_validation.py](check_validation.py), file-manager wire case in [check_applications.py](check_applications.py) | [interaction](../../src/workspace/host/tests/plugin_interaction.rs), [validation](../../src/workspace/host/tests/plugin_validation.rs), [privacy/races](../../src/workspace/host/tests/plugin_validation_review.rs) |
| Optional local path completion | [field schema](check_schema.py), ru-dbviewer wire and native connection tests | [negotiation](../../src/workspace/host/tests/plugin_interaction.rs), [literal paths, root identity, bounds and validation](../../src/app/tests/plugin_validation.rs), [field kinds](../../src/plugin/tests/interaction_validation.rs) |
| Local metadata and confirmed filesystem mutations | [check_applications.py](check_applications.py) | [stat](../../src/workspace/host/tests/plugin_filesystem_stat.rs), [recursive bounds](../../src/workspace/host/tests/plugin_filesystem_recursive.rs), [apply](../../src/workspace/host/tests/plugin_filesystem_apply.rs) |
| Sealed binary download publication | [check_downloads.py](check_downloads.py), actual adapter wire cases in [check_sftp.py](check_sftp.py) / [check_ftp.py](check_ftp.py) | [staging](../../src/workspace/host/tests/plugin_staging.rs), [private staging storage](../../src/plugin/tests/staging.rs) |
| Provider reads, conditional/confirmed writes and unknown outcomes | [check_remote_provider.py](check_remote_provider.py), memory-provider cases in [check_applications.py](check_applications.py) | [reads](../../src/workspace/host/tests/plugin_providers.rs), [writes](../../src/workspace/host/tests/plugin_provider_writes.rs), [weak overwrite](../../src/workspace/host/tests/plugin_provider_overwrite.rs) |
| Remote inspect, conservative rebind and native reload recovery | [check_applications.py](check_applications.py) validates inspection wire shapes | [inspect](../../src/workspace/host/tests/plugin_provider_inspect.rs), [rebind](../../src/workspace/host/tests/plugin_provider_rebind.rs), [recovery](../../src/workspace/host/tests/plugin_recovery.rs), [worker accounting](../../src/workspace/host/tests/plugin_recovery_review.rs) |
| SSH host verification, FTPS, remote namespace operations and upload promotion | [check_sftp.py](check_sftp.py), [check_ftp.py](check_ftp.py), [check_remote_operations.py](check_remote_operations.py), [check_uploads.py](check_uploads.py), [upload review](check_upload_review.py) | Native approval reuses existing interaction/job contracts; remote side effects stay plugin-side |
| Managed binary helpers and process-group lifetime | [check_processes.py](check_processes.py) | [host processes](../../src/workspace/host/tests/plugin_processes.rs), [runtime](../../src/plugin/tests/process_runtime.rs) |
| Terminal/system handoffs and notifications | [check_handoffs.py](check_handoffs.py) | [handoffs](../../src/workspace/host/tests/plugin_handoffs.rs), [notifications](../../src/workspace/host/tests/plugin_notifications.rs) |
| Finite jobs, activity leases and owner stop/restart | [check_jobs.py](check_jobs.py), [check_applications.py](check_applications.py), [check_activity.py](check_activity.py) | [activity](../../src/workspace/host/tests/plugin_activity.rs), [manager](../../src/workspace/host/tests/plugin_manager.rs), [worker-slot review](../../src/workspace/host/tests/plugin_manager_review.rs) |
| Stable application views and job completion across repeated real attachments | Checked-in stand-in behavior fixture; no Python/Node dependency | [persistent attachment regression](../../tests/persistent_host/plugin_stable.rs) |
| Settings schemas and conditional private state | [check_state.py](check_state.py) | [settings](../../src/workspace/host/tests/plugin_settings.rs), [state](../../src/workspace/host/tests/plugin_state.rs) |
| Media playlist, controls, cancellation and paused quietness | [check_mpv_backend.py](check_mpv_backend.py), [check_media.py](check_media.py), [media review](check_media_review.py) | Reuses managed-helper/activity contracts; real mpv remains an external dependency |

## Dynamic preconditions to test in an application

Exercise the success path and these refusals against a host or a faithful test
port. An all-valid-fixtures test alone is insufficient:

- Foreign, closed and old-generation handles must not affect live resources.
  Text/model/query/selection revisions have distinct meanings. Undo to identical
  text can still make a captured edit stale.
- Change focus, type, detach or close a target between preparation and completion.
  Background publication must not steal focus, and a fresh native confirmation
  must authorize the exact immutable candidate that will be applied.
- Cancel before an issued-handle response is processed, during work, and just
  before success delivery. Keep bounded early-cancellation records. Do not release
  a helper or memory reservation until its actual owner has finished with it.
- Fill queues and quotas, delay replies and stall readers. Refusals must preserve
  previous model/text/baseline, and cleanup must not wait behind unbounded output.
- Close the connection during a remote mutation. Distinguish a proven no-change
  rejection from an unknown outcome. Restarting or reading matching bytes is not
  proof that a previous remote operation cannot commit later.
- Stop and restart owners while work is queued. Old callbacks must not publish
  into the replacement, replay commands or reuse its handles. Detach alone must
  not create a second worker, connection or player.
- Test secret input, malformed helper output and unusual Unicode. Secrets must
  not appear in models, snapshots, errors, state or protocol diagnostics.
- After a job, cancellation or pause settles, check that no periodic publication,
  renewal or polling continues without an active reason.

## Acceptance evidence and release checks

Keep test results specific: checkout/commit, command, target OS/architecture,
dependency versions, passed/skipped cases and fixture type. Temporary native
smoke scripts or local logs are not reproducible conformance artifacts unless
their harness is checked in. The matrix above is a coverage map, not a release
certificate or a complete automated adversarial cross-product.

The [completed plan](../../context/plans/completed/PLAN_PLUGIN_APPLICATIONS.md)
records Linux application performance acceptance and passing Linux/macOS CI at
`8b0000a`, including native macOS tests, lifecycle stress, all 26 plugin suites
and canonical line coverage of 91.65%. This closes the implementation plan's
validation gate. Subsequent releases still require their own passing checks.
The compatibility promise starts with the first stable release. These results do not establish behavior
with every terminal backend or portable performance timings. Pure controller
tests and null-output mpv fixtures also do not establish audible playback quality
or behavior with every video/output device.

Spotify and YouTube service access is optional, account-dependent validation.
See the [service adapter guide](media-services.md). Passing local tests does not
grant API access, demonstrate live service playback or supply an inline video
renderer. Binary remote fixtures similarly do not make best-effort FTP/SFTP
checks into atomic compare-and-swap.
