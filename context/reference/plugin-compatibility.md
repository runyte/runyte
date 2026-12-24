# Plugin compatibility register

Stable support starts at Runyte **0.3.0**, with the public protocol `runyte-1`.
The normative public policy and range/negotiation semantics live in
[docs/plugins/compatibility.md](../../docs/plugins/compatibility.md).

Before 1.0, each `0.X` line preserves plugin compatibility across patches.
A breaking change requires an explicit new minor boundary. After 1.0, use
SemVer: compatible additions/deprecation increment minor, fixes increment patch,
and incompatible changes increment major. The release runbook remains the
authority for branch, version-only commits, publish flags and push/tag order.

The initial transition removes both experimental protocols and regenerates the
maintainer's configuration. Experimental clients are not compatibility targets.
Freeze the first stable client/schema/fixtures and the migrated ru-time artifact;
from that baseline forward, retain older stable profiles as regression evidence.

Required release evidence includes native Linux/macOS conformance, immutable
external-plugin pins, base-profile old-schema/client checks, behavior beyond
registration, all ordinary gates and the existing coverage floor. Moving-head
external checks are advisory. No skip, mutable reference, previous-commit CI
result or temporary candidate build authorizes publication of the release commit.

Compatibility includes wire and semantic behavior: messages, commands, explicit
targets and revisions, transactional edits/undo, save outcomes, event ordering,
permissions, lifecycle, cancellation and resource limits. Schema-only validation
does not establish these guarantees. A change must assess the affected contract
and add meaningful regression coverage at its behavior boundary.

Implementation and initial validation are tracked in
[the completed transition plan](../plans/completed/PLAN_STABLE_PLUGINS.md).
Its lifecycle closure records delivered implementation, not certification of
unverified release gates. This register does not establish registry publication.

The external agent context transport adds the negotiated
`runyte.context.v1` profile on a separate, natively granted local transport:
a Unix socket on Linux/macOS or a named pipe on Windows. The published Python
client supports Unix sockets; the built-in Rust MCP adapter supports both.
Its schema and independently vendorable Python client live in
`docs/plugins/runyte-context-1.schema.json` and `docs/plugins/context_client.py`.
`docs/plugins/check_context.py` verifies closed request shapes, old-transport
denial, scoped admission, response identity and uncertain mutation outcomes.
No frozen `compatibility/v1/` artifact or immutable inventory pin changes for
this addition; those continue to test ordinary stable process applications.

The explicit **0.4.0** boundary changes editor launch modes: `--persistent` is
removed, and `--init DIRECTORY` creates a workspace and exits. The retained
ru-time 0.3 revision (`4e586d9`) remains pinned with its `<0.4.0` range; the
0.4 gate verifies that it rejects the new host before registration. The new
ru-time revision (`3e33230`) initializes its test workspace separately and
launches with `--ide` or `--mux`; its native suite is required for 0.4. Both
revisions vendor the same unchanged `runyte-1` Python client and schema, which
are recorded as separate release-line profiles in the immutable inventory.
Development CI stages a 0.4.0 candidate from the current source without
editing its checkout. Release CI must use the exact 0.4.0 package version and
source commit under the release runbook.

The bundled examples and MCP adapter admit both 0.3 and 0.4 hosts with
`>=0.3.0, <0.5.0`; their wire contract is unchanged. `terminal.list` entries
gained additive `number` and `title` fields; the adapter's `#N` lookup needs
them and, against a host that omits them, says so in `searches` and falls back
to text matching. The documented
configuration examples, the admission error's suggestion (`RECOMMENDED_RANGE`),
the benchmark harness and the in-crate context fixtures use the same range.
`STABLE_RANGE` stays `>=0.3.0, <0.4.0` because it is the acknowledgement in the
shared wire fixtures. Native example registration
and the two-client MCP suite run against the staged 0.4 host in CI. The MCP
fixture initializes its temporary workspaces before launching ide or mux.

The optional `input-path-completion` feature adds `completion: "local-path"`
to text fields in native prompts and forms. Hosts require negotiation before
accepting the property; plugins omit it for older hosts. This changes neither
the `runyte-1` epoch nor the frozen base schema/client fixtures. Native path
selection edits the field only; submission and validation retain their existing
authority and revision checks.

## 0.5 keymap boundary

The 0.5 configuration break retains `runyte-1`: action names, programs and mode
properties are editor configuration, not new plugin wire fields. No wire/schema
break was identified in the 0.4.5-to-stage-7d audit. Selection semantics still
expose native operative spans. A mode with linewise extent projects whole-row
content spans even if its reversible anchor/caret are inside the row; consumers
must use the reported spans rather than reconstructing them from endpoints.
The existing inclusive/half-open characterwise and explicit-line rules remain.
`linewise_raw_caret_projects_plugin_search_filter_and_preview_content` in
`src/app/tests/editing.rs` covers that projection alongside the native consumers.

Evidence at stage 7d head `c7949608` (2026-11-28):

- [CI run 46178417514](https://github.com/runyte/runyte/actions/runs/46178417514)
  passed plugin conformance and both frozen plugin profiles on Linux and macOS.
- `ru-time-v1` at `4e586d9316a9a3d675818e0cc75ede0c19001e0d` verifies refusal
  outside its acknowledged `<0.4.0` range; that is an admission check, not a
  successful plugin workload on the new host.
- `ru-time-v1-04` at `3e33230c42af57c0749b5f0d7c13dd31cf5ea254` runs its native
  workload under `>=0.4.0, <0.5.0`. Both retain the frozen base client/schema.

These cells used the checkout's **0.4.5** package version: CI's candidate floor
was still `0.4.0`, so candidate preparation selected exact mode. They establish
regression evidence for the new implementation, not admission or publication
approval for 0.5.0. Bundled examples and the MCP adapter also still acknowledge
`>=0.3.0, <0.5.0` at this audit point.

### Plugin binding admission audit

`plugins[].bindings` retains its physical-key syntax, eight-key limit, Normal/
Select role targeting, and all-or-nothing registration validation. Plugin
commands remain external, last-only actions; they are not configured programs.
The default Runyte preset retains both editing roles. Named modes adapt global
bindings to the available role roots and view bindings to plugin-specific child
modes. Existing editor-key/prefix collisions and same-owner plugin collisions
remain errors.

Decision 67 preserves 0.4.5 plugin admission rules while supporting presets that
omit Select: both global and view bindings skip absent text roles. Global plugin
keys and plugin view keys cannot shadow one another, including prefix conflicts,
regardless of plugin owner or registration order. This restriction applies only
to plugin registration; user/preset named-mode inheritance remains available.
Concrete host registration tests in `src/workspace/host/tests/plugin_aliases.rs`
cover default/no-Select presets and global/view collisions in both orders.
Plugin binding syntax and admission are otherwise unchanged.

The 0.5 boundary preparation widens the bundled examples, MCP adapter,
recommended author range, documented configuration, benchmark harness and
in-crate context fixtures to `>=0.3.0, <0.6.0`. `STABLE_RANGE` remains
`>=0.3.0, <0.4.0`: it records the frozen shared wire fixture acknowledgement,
not a recommendation for newly authored plugins. Stage 8a2 keeps CI on
the 0.4.0 candidate floor (currently the exact 0.4.5 checkout).

Both retained ru-time revisions have explicit pre-registration rejection
scenarios using a synthetic 0.5 hello, in addition to the normal native checks.
These tests exercise real pinned plugin processes, not a 0.5 host workload. The guard requiring at least one accepting immutable
plugin profile remains: rejection-only cells cannot certify release compatibility.
A new external ru-time revision admitting 0.5 requires separate maintainer
authorization, followed by an additional immutable inventory entry. Existing
pins, client/schema bytes and hashes are unchanged. Stage 8a3 adds that accepting pin and switches the CI candidate to 0.5.0
together, as recorded below. This does not claim exact 0.5 release acceptance.

Stage 8b must run the required native cells against the exact versioned release
commit. A `<0.5.0` declaration continues to reject 0.5; protocol compatibility
does not override a plugin's acknowledged range. The
[release runbook](releasing.md) remains the publication gate. This statement
records the assessed contract and its evidence limits, not a completed release.


### Stage 8a3 candidate acceptance

The authorized external update is merged in
[ru-time PR #1](https://github.com/runyte/ru-time/pull/1) at `76b12172b6675679ea01cff1ca685429d4db4700`.
Its [required CI run](https://github.com/runyte/ru-time/actions/runs/46244619021)
passed the standard-library suites on Python 3.10 and 3.14 on Linux and macOS;
its required native tests passed for the immutable 0.4.0 floor and the 0.5.0
candidate at Runyte `4dc2cd0e71442530a94f30039fdcaf0dc15c4186` on both platforms.
The floor also runs native acceptance under both Python endpoints. As part of
stage 8b after publication, ru-time must re-pin its newest host to the exact
0.5.0 release commit in `exact` mode and pass its native matrix again.

`python-v1-05` and `ru-time-v1-05` append this acceptance line with
`>=0.4.0, <0.6.0`. Every earlier inventory row and frozen artifact remains
unchanged; the SDK and schema hashes match the existing profiles. All three CI
candidate jobs now stage 0.5.0 together with this accepting pin. Both retained
older plugins reject the actual candidate version before registration; the new
pin runs its full native workload. The accepting-profile guard remains required.
The supplementary synthetic-hello CI flag from 8a2 is no longer needed because
the retained rejection checks now use the actual 0.5 candidate version.

This is candidate evidence, not exact-release acceptance or authorization to
publish. Stage 8b remains on hold for the maintainer's explicit release decision.
No package version, tag or publication changes are part of 8a3.

## 0.6 keymap boundary

The 0.6 key tables (plan `PLAN_KEY_TABLES.md`, stage 6b) let a configuration
bind a plugin command by its full name, `plugin.<id>.<command>`, with an
optional `arg`, in the editor's Normal and Select tables. This is host
configuration, not a wire change: no message, field, feature, schema or fixture
changes, `runyte-1` is unchanged, and the registration acknowledgement carries
the same values with or without such entries.

- The name is resolved when the key is pressed, through the same captured
  invocation, preflight, argument parsing, quotas and revisions as the
  palette. A configuration naming a plugin command loads whether or not the
  plugin runs. While it does not, the key reports the plugin's state and runs
  none of its steps; it never reaches another binding.
- A table entry naming a command, in a table some mode reads, counts as an
  explicit binding, as a `plugins[].bindings` entry does: the command's
  negotiated `default_binding` and its primary `Enter` are not installed while
  the entry exists. A plugin cannot observe this. Where an entry gives the
  same keys to the same command alone, in a table a registered key would be
  placed in, the registered key yields to it there and stays elsewhere. `plugins[].bindings` keeps its syntax, admission and
  all-or-nothing registration rules.
- Aliases are refused in tables, since the plugin chooses them and they can
  collide or change between versions.
- Physical-input authority, which decides native handoff on Windows, is
  carried only by the first step of an editor binding, as it already was in
  list and merge review programs. A plugin command after another step, or run
  from a repeated or replayed key, is submitted without it.
- Commands of plugin views keep their keys in `plugins[].bindings`, which
  scopes them to the view; per-plugin view tables are deferred.

Coverage: `src/app/tests/plugin_table_commands.rs` (admission, dispatch,
physical authority, hints, help, copy and export) and
`src/workspace/host/tests/plugin_table_commands.rs` (real processes through
start, stop, restart and refusal; default keys turned off and back on reload).

### The 0.6 range

The 0.6 boundary preparation widens the same sites the 0.5 preparation did to
`>=0.3.0, <0.7.0`: the bundled examples and their checks, the MCP adapter's
`SUPPORTED_HOSTS`, `RECOMMENDED_RANGE`, the documented configuration, the
benchmark harness and the in-crate context fixtures. `STABLE_RANGE` and the
retained SDK, schema and shared range fixture bytes are unchanged; the
candidate preparation below only appends inventory profiles.
`src/plugin/tests/compatibility.rs`
and `docs/plugins/check_context.py` pin the new boundary: 0.6.0 and 0.6.99 are
admitted, 0.7.0 is refused.

### 0.6 candidate acceptance preparation

The authorized ru-time update in
[ru-time PR #3](https://github.com/runyte/ru-time/pull/3), pinned at
`9b79bca238506ab645cad8e27b4f867f06af3f29`, declares
`>=0.4.0, <0.7.0`. `python-v1-06` and `ru-time-v1-06` append this range to the
immutable inventory, retaining the same SDK source, schema and fixture bytes.
Every earlier inventory row, source pin and hash is unchanged.

All three plugin CI jobs now select the 0.6.0 candidate together with that
accepting pin. The three older plugin pins reject the actual 0.6 host version
before registration, including the retained 0.5 pin; the new pin must run its
full native workload. The guard requiring at least one accepting immutable
profile remains: rejection-only cells cannot certify compatibility.

ru-time's own native matrix retains the 0.4.0 floor and tests a 0.6.0 candidate
from Runyte `d9a00db3e515c5766166837abdf838447f16b120`. Local Linux checks passed
its standard-library and schema suites and both native tests against that
candidate and an existing 0.5.0 host. Required Linux/macOS CI must still pass
the immutable floor/newest matrix and Runyte's complete frozen-plugin matrix.

This is candidate preparation, not exact-release acceptance or authorization
to publish. The package version remains unchanged. The final 0.6 release
commit must pass the release runbook's exact-mode gates; after publication,
ru-time must re-pin its newest host to that release commit and rerun its matrix.
Existing installations must regenerate their plugin configuration to admit
0.6 and restart persistent hosts; widening the plugin's authored range does
not widen an older configured range.
