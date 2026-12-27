<!-- SPDX-License-Identifier: MPL-2.0 -->
# Process boundaries and extension tiers

This is the register of record for choosing a process boundary in Runyte.
The terminal and desktop editions share the editor and its public extension
contracts. Edition is a packaging choice, not an authority grant.

## Internal helpers

Helpers are private engines started by Runyte, not entry points for third-party
integrations. Their wire is tied to the exact Runyte build: there is no version
range or compatibility promise. The owning frontend supplies bounded input and
receives bounded results; a helper has no editor command, buffer mutation or
context-grant authority. Process isolation and resource limits contain crashes,
hangs and resource exhaustion; they are not an operating-system sandbox.

The required launch convention is an argument vector, never a shell, from the
running edition executable: `runyte --helper <role> [role arguments…]`. Engines
that parse untrusted input or can exhaust time or memory run in a killable child
with resource limits and its own process group. Link a new helper into the
edition executable that needs it. An engine may run in-process only when it
handles no untrusted input and cannot block or exhaust the editor. A separate
executable is permitted only for a different code-signing identity, sandbox
profile or architecture; record that reason here before adding it.

The desktop edition owns two helper roles:

| Role | Engine and direction | Transport and bounds | Source |
| --- | --- | --- | --- |
| `pdf` | Runyte starts Hayro for a page or visible-region refinement | Path and render arguments in; bounded JSON header and RGBA bytes out over stdout. Regular input files up to 128 MiB, at most 10,000 pages, 8,388,608 raster pixels, 8 MiB header. Each invocation has a 15-second wall deadline and CPU limit; address space is 1 GiB on Linux and initial mappings plus 1 GiB on macOS. | `crates/runyte-native/src/pdf.rs`, `crates/runyte-native/src/media.rs` |
| `preview` | Runyte starts Blitz for captured document text | JSON requests on stdin; bounded metadata and RGBA replies on stdout; stderr capture is bounded. Captures and copied text admit 1 MiB each; JSON requests and reply headers admit 6.25 MiB each. Assets, raster dimensions and output bytes have separate limits. An optional theme palette travels as sRGB channels with at most 64 syntax scopes. Requests have a five-second wall deadline and Linux has a 2 GiB address-space limit. | `crates/runyte-native/src/preview.rs`, `src/document_preview.rs`, `crates/runyte-preview/src/` |

The detailed rendering and asset limits live in
[native window](desktop-edition.md) and
[document preview](native-document-preview.md). Poppler is an external fallback
program, not a bundled internal helper.

Both roles run from the desktop executable through
`crates/runyte-native/src/helper.rs`. Linux uses `/proc/self/exe` to retain the
running build after an on-disk update. Other systems (and Linux without procfs)
compare the captured executable identity before spawning and request a restart
if it changed or became unreadable. All helper streams are piped, stderr is
retained up to 4 KiB while excess bytes are drained, and process groups are
killed before their leaders are reaped. PDF restart errors bypass Poppler fallback.

The macOS application launcher runs one external program before the editor
exists: the account's login shell, asked once for its environment
(`src/login_environment.rs`). It is not a helper and has no wire beyond
`env -0` output between random delimiters: null stdin and stderr, its own
process group, 2 MiB of stdout and a 3-second deadline, after which the group
is killed and the inherited environment stays in use. Its values are never
logged. The packaging guide's
[login shell environment](../../contrib/packaging/README.md#login-shell-environment)
section records which variables keep their inherited value.

## Plugins: `runyte-1`

This is a public extension surface. Runyte starts explicitly configured plugin
programs with argument vectors, using newline-delimited JSON over stdin/stdout.
Third-party programs negotiate the stable protocol, supported Runyte release
ranges, features and configured capability grants. The host enforces authority,
captured targets, revisions and resource ownership; a plugin does not inherit
private frontend or context permissions.

Messages are limited to 1 MiB including the newline. Request, queue, resource
and lifecycle bounds are part of the public contract. Use
[the plugin documentation](../../docs/plugins.md) and
[compatibility register](plugin-compatibility.md) for the complete versioning,
authority and bounds rules rather than defining another contract here.
Wire values and workers live in `src/plugin.rs` and `src/plugin/`; host admission
and result application live in `src/workspace/host/plugins.rs` and the adjacent
`plugin_*.rs` modules, with native workflows in `src/app/plugin_*.rs`.

## Context profile: `runyte.context.v1`, and `runyte mcp`

This is a public extension surface for external agents connecting into Runyte.
It uses a separately authenticated, owner-private Unix socket or Windows named
pipe, enabled by a native grant, or a configured default, for an exact
workspace. It negotiates the `runyte-1` envelope, a supported release range and
the `runyte.context.v1` feature; ordinary plugin grants cannot authorize it.

The person grants an identity, per exact workspace, Read (terminal and editor
reads and the agent channel) and optionally Write (buffer edits, terminal writes
and Enter), toggled and revoked natively at any time. Readers negotiate
capabilities within the grant. The host checks peer ownership, credentials and
negotiated scopes for reads, revision-checked buffer edits and terminal writes,
and rechecks the live grant before every delayed Enter. Grants remain native
editor actions, with one second source: the per-user configuration may name
default grants (`mcp.default_grants`), trusted like the rest of that file,
applied at host start only where the workspace has no grant or revocation
record, and never including Write. Applying a changed grant disconnects that
identity's readers; the endpoint stays while any identity is granted. Frames are
at most 2 MiB; readers, outstanding requests, snapshots, retained bytes and
waiting Enters have independent quotas.

The standard private context store may be inside the exact captured account
home when that home is the workspace root, including a VCS root. Startup,
remembered grants, publication and MCP discovery use the same captured store
policy; an explicit `RUNYTE_CONTEXT_HOME` keeps the outside-workspace rule.
The store is excluded from file finding and workspace search, and its buffers,
panes and retained snapshots are unavailable through context reads and edits.
Accepted private file identity remains private after a path is renamed or
unlinked. A bounded, descriptor-relative identity inventory also filters
hardlink aliases while they are observable. This is a Runyte API boundary,
not a same-account process sandbox or terminal-output redaction.

[`runyte mcp`](../../docs/mcp.md) adapts MCP over stdio to this same context
transport. An external client starts the adapter; the adapter connects to
granted hosts and gains no additional authority. Its twelve-tool catalog is
distinct from the fuller context operation catalog. The agent channel
(`agent_channel`, feature `runyte.context.channel.v1`) lets readers of one host
exchange messages; the host verifies a participant's terminal from the
capability Runyte handed that terminal's children and the connecting process's
session, and treats every message as untrusted text. A participant whose
terminal cannot be verified has none; nothing binds one by hand.

Terminal writes (`terminal_write`, feature `runyte.context.terminal.write.v1`)
are the one path by which a reader's bytes reach a terminal, and the only key
they can press is Enter. Text is one bounded line without controls, queued
behind other input. Nothing is typed, and no Enter accepted, while the person
has typed, pasted or undone a paste in that terminal during the last ten
seconds (`context.typing_quiet_ms`); the request fails as `busy`, and the
agent is told to wait, read the terminal again and decide afresh. Pointer
reports do not count as typing. A line may carry its own Enter (`enter`,
feature `runyte.context.terminal.submit.v1`): the host writes a carriage
return once the line's delivery is acknowledged in full and one settling pass
has run, only if the input generation captured after queueing the line is
unchanged. The line's own echo is output and does not drop it; any physical
input (pointer reports included, where the program asked for them) or other
reader's text does. A line not written within four seconds is withdrawn with
its Enter, or leaves it `stale` if writing had begun. A separate Enter names the terminal read
revision the agent looked at; the host refuses a stale revision, shows
`[Enter pending]` in the pane title, and after one settling pass writes a
carriage return only if the read revision and the input generation are both
unchanged. Either kind also needs the reader to still hold Write, the same
frontend to be attached and the terminal to be live. This replaced channel
nudges and native terminal bindings (removed together with reviewed terminal
proposals; see
[the plan](../plans/completed/PLAN_MCP_READ_WRITE_PERMISSIONS.md)): the earlier
rule that terminal text never submits Enter is now that it never carries Enter
as a byte. A five-second visible delay before every Enter preceded the
typing rule; the read-before-write discipline is now the agent's, stated in
the MCP tool descriptions, and the host enforces only that it does not type
over the person.
Write lets an agent run commands in shells and answer other agents' prompts; it
is meant to be granted for a job and revoked afterwards, and the grant dialog
says so. Implementation: `src/workspace/host/context_input.rs` and the input
generation in `src/terminal/mod.rs`.

The
[context contract](../../docs/plugins/context.md) defines the profile and its
bounds, and the MCP guide defines adapter discovery and usage.
Implementation: `src/workspace/context/`, `src/workspace/host/context.rs`,
`context_reads.rs` and `context_input.rs` beside it, `src/app/context_access.rs`,
and `src/mcp.rs` / `src/mcp/`.

## Private client/host protocol

Bundled Runyte clients connect to persistent-session hosts over owner-private
local Unix sockets or Windows named pipes. A client may start its host. The
same private wire serves terminal and window attachments, lifecycle operations
and `--wait`. It is not an extension surface and has no third-party compatibility
promise.

Workspace storage and endpoint placement are distinct. Out-of-tree workspace
state retains its placement discriminator through bounded host metadata,
subprocess launch and reconstruction. Unix sockets prefer a fitting private
runtime directory and otherwise use a short owner-private endpoint namespace
keyed by the selected state root and unchanged workspace ID. State selectors
also join context discovery's captured environment fingerprint, so hosts from
different fixture/state environments do not become visible to one another.
Storage safety reservations are captured once per startup and reused during
application construction; endpoint discovery does not authorize arbitrary
state paths or bypass private-directory admission.

Admission matches the Runyte library version and the private protocol's
handshake requirements. Terminal and desktop builds of the same version must
interoperate. Host-side behavior must not depend on the host's edition for
features rendered by the current client: a desktop window can attach to a host
built as the terminal edition. Attachment capabilities describe that client.

The host owns editor state and validates connection roles, attachment ownership,
revisions and native input authority. This privileged bundled-client wire is
not interchangeable with scoped context access. Frames, queues, path counts,
text, transactions and connection lifetimes are bounded by the private DTOs and
transport. Source: `src/protocol/`, `src/workspace/transport.rs` and its transport
support modules, and `src/workspace/host/`.

Private protocol version 78 adds `InputBarrier`: an interactive client receives
a correlated complete frame prepared after the preceding input. The window
uses this acknowledgment when routing keys between document preview and editor
commands. Adjacent compatible drags coalesce; keys, text commits and pointer
input retain their original presentation identity. Acknowledgments wait for
whole-frame publication, including finder refills. The queue retains at most
256 physical inputs, 8 MiB of text and one outstanding barrier. Keys also keep
their repeat kind. Host-owned input can drain on frame arrival without waiting
for GPU painting; active preview navigation also requires prepared local state.
A new frame alone is not an input acknowledgment, and queued keys cannot
approve a prompt they were not physically presented with.

Private protocol version 80 adds the optional `pane_drop` rectangle to editor
frames for the pane drop outline during Alt-drag, plus an attachment-owned
`CancelPointer` request for focus-loss cancellation. The host owns the gesture
and layout mutation; bundled frontends render the rectangle and report lost
pointer capture. Cancellation clears the gesture and outline without applying
a drop. Matching client and host protocol versions are required.

Private protocol version 96 adds an optional `working_directory` to the status
frame, `arrive_in_working_directory` to `SwitchWorkspace`, and the
interactive-only `SetWorkingDirectory` request that finishes a `:cd` across
persistent sessions on Unix. The host accepts only a directory inside its own
workspace. Windows native switching does not carry the directory.

An ide `:cd` into another workspace is not a process boundary of its own: after
the editor has ended, `cli/workspace_relaunch` replaces the process with the
same executable and `--ide --project-root`, on Unix by `exec` so the launching
shell and any `--cwd-file` handoff are undisturbed. Only launch options cross,
never editor state, and the workspace it names was validated before the editor
stopped. Windows waits on a successor for a console editor and hands over for a
window.

Private protocol version 92 adds a `workspace_open` boolean to `Hello`.
Version 91 is used by the parallel preview change ([#78](https://github.com/runyte/runyte/pull/78));
matching builds of this opening-intent contract require version 92.
Only an interactive client may set it. Deliberate launch, attachment and
workspace switching request a host-owned workspace echo; transport-only
reconnections leave it false. The host retains discovery origin and decides
whether to describe starting or attaching a persistent session. The internal
`RUNYTE_STARTUP_WORKSPACE_ORIGIN` handoff contains the exact workspace identity
and one fixed origin spelling (at most 64 bytes); mismatches are ignored;
host launchers clear inherited values and pass their captured origin. It is
read only by a dedicated detached host and is stripped from terminal child
environments. Matching protocol versions are required.

Private protocol version 103 adds an optional `attachment` to `Health`: the
interactive attachment's connection id, whether it is a window, and for a window
whether it has confirmed a frame with `FrameDrawn`. The host accepts a
confirmation only for a frame it sent to that attachment; attaching again
starts over, and detaching removes the value. Roles are unchanged: any client
may ask for `Health`, and only the interactive one may confirm a frame. The
value carries no path, mode or text, and no frame number, which would tell
anyone polling how active the session is. `runyte --session-list --json` is the
public form; its fields are documented in the user guide, and the wire behind
it stays private.

Private protocol version 104 moves the choice of what a media key does from the
window to the host. Each `MediaAction` carries an increasing `revision`, and the
interactive-only `MediaView` reports what one media pane shows: its page, zoom,
actual-size zoom and whether anything is selected, with the last revision that
state includes. The host accepts a report only if it includes the latest request
made for that pane and path; until then it uses its own prediction. A page is
1–10,000, and zooms are finite and within 0.000001–1,000,000. The state is read
when a key is dispatched and never drawn, so a report publishes no frame. The
window sends changed reports before the input that follows them. Every
attachment starts from fitted, unselected pages. `MediaBack` and the `MoveUp`,
`MoveDown` and `Back` actions are gone; `ClearSelection` is new.

Private protocol version 105 lets `EditorDamage` carry an edit. Besides the
changed rows and status, it holds the active buffer's revision, a pane's title
when that changed, and every overlay when any of them changed. It still applies
only to the exact frame it names. A change to the active buffer, mode, layout,
viewport, window shortcuts, a terminal, media or preview pane, or more than half
of the rows is sent as a complete frame, as is anything replacing an undelivered
one. An input acknowledgment can overtake an older update; the client ignores an
update no newer than the frame it shows.

Private protocol version 106 carries `editor.native_cursor`, a live host
setting, in the editor snapshot. While it is on, the row holding the primary
caret also names what the caret's cell shows without it, so a terminal client
can leave the caret out and show its own cursor there. That value travels with
the row in complete frames and in editor damage; a change of the setting takes a
complete frame. A desktop window ignores both.

Private protocol version 109 extends the sidebar's tree rows for the changes
tree of an agent review. A row's path is now optional, and a row can carry a
status letter, a size (added and removed lines, or a label of at most 64 bytes)
and whether an open buffer of that file has unsaved changes. The host prepares
these values; a client only draws them. The review adds no request of its own:
its keys and commands arrive as ordinary input, and its diffs are ordinary
panes and buffers.

An agent review starts no process beyond Git, which runs through the same
bounded runner as other Git reads. Its commands never write the index: the
comparison sets `diff.autoRefreshIndex=false`, because `--no-optional-locks`
does not cover that write and an agent may be using Git at the same time.
External diff programs and text conversions are off. Listing the changes can
still run a content filter that the repository configures, as `git status`
does. Runyte never applies such a filter itself: the diff of a filtered file
names the filter instead. The file under review is read by one worker thread
(`src/review_file.rs`) that never follows links or leaves the working tree.
The hunks that the changes tree lists for an expanded file come from a second
worker thread (`src/review_hunks.rs`), which reads the file through the same
function under the same rules and the same size limit, compares it with the
old text from Git, and parses the new text for the names around the changes.
Neither thread starts a process, and a frame waits for neither.

The other comparisons of a review (staged changes, changes since a branch, one
commit) use the same commands with other sides, and the same rule about the
index. The Git service resolves a comparison to object IDs before each read. A
branch name comes from Git's own list, is checked to be a full reference name
of a branch, and is given to `rev-parse` after `--end-of-options`. The commands
that compare and read (`merge-base`, `diff`, `rev-list`, `ls-tree`, `cat-file`)
receive object IDs only. The lists of branches and commits to choose from are read by the Git
service as well, and no comparison adds a process, a thread or a protocol
value. Where both texts of a diff are in Git, no file is read or watched.

A snapshot of the working tree is the one thing a review writes, and only when
the person asks for it. The Git service copies the index of the repository to a
file in a new private directory under the temporary directory, with an ordinary
read and write, and gives the copy the modification time of the index. With a
newer time Git would take a file for unchanged that was edited in the second
it was added in. The service then runs `git add --update`, `git update-index --add --remove
--replace -z --stdin` and `git write-tree` with `GIT_INDEX_FILE` set to that
copy. The provider sets the variable for these commands only, after it has
removed the inherited one like every other inherited Git variable. The commands
write objects into the object database and nothing else: the index of the
repository, the working tree, the references and the stash stay as they are,
also while another program holds `index.lock`. No reference is made for the
tree, so Git's garbage collection removes the objects later. The directory with
the copy is removed on every path, also after a failure.

The paths of untracked files reach `update-index`, `check-attr` and
`hash-object` through standard input, so no name is read as an option or a
pattern. Before anything is written, Runyte lists the untracked files, leaves
out embedded repositories, files over 4 MiB, files whose path has a `filter`
attribute, files under `.runyte/` and files that are no regular files, and
refuses the snapshot above 2,000 files or 64 MiB. Git still runs the content
filter of a tracked file, as `git add` does. The writing commands get
`core.safecrlf=false`, `core.splitIndex=false` and `core.fsmonitor=false`, so
that no line ending stops them, no shared index file is written into the
repository and no file system monitor is started. A comparison with a snapshot
names the tree by its object ID, checks first with `cat-file -e` that Git still
has it, and uses one `hash-object --stdin-paths` without `-w` to tell whether
files outside the index still have the content of the snapshot. The service
does not count a snapshot as a mutation, because no read reports anything
different after it, and never shares one request between two callers.

A review of another worktree of the same repository adds no process, thread or
protocol value. Its changes are read by the Git service with the same commands
as those of the project's worktree, run in that worktree, as a request of its
own beside the refresh of the project. No file system monitor is started for
that worktree. The file of the open diff is read and watched by the same worker
thread, which is given the root of that worktree and never follows links or
leaves it. When Runyte is about to ask Git to remove the reviewed worktree, the
review goes back to the project's own worktree first, and the interface thread
waits once, for at most half a second, until that worker has stopped watching
the directory. The watcher closes its handle on a thread of its own, a moment
later. A handle inside the directory can keep Git from removing it on Windows.

## Choosing a tier

- Third-party code belongs in a plugin or a context client, according to who
  starts the connection and which authority it needs.
- An engine isolated inside Runyte belongs in an internal helper.
- Raster frames and GPU resources never travel over `runyte-1`, whose JSON
  messages have a 1 MiB limit.
- A new public wire requires its own plan. The private client/host wire is not
  a shortcut to extending a public contract.

Private protocol version 82 removes the `ContextReview` overlay layout that
version 81 added for terminal proposal reviews, which no longer exist. Matching
client and host protocol versions are required.

Private protocol version 93 adds `OpenLaunchTargets` for a graphical mux
frontend's initial file arguments. The exact-root handshake, active interactive
connection, native-media capability and first-request allowance all apply.
Control and inactive connections cannot open this payload. Any other request
or malformed frame consumes the initial allowance. The whole payload is
validated before opening: 1–32 absolute platform paths of at most 32 KiB each,
with optional nonzero, representable one-based line and column values. The
existing 8 MiB frame bound and queue limits remain unchanged. A successful
request publishes an `InputBarrier` complete frame with reserved startup serial
zero, before physical input begins. The client consumes launch targets on its
first attachment attempt and never replays an uncertain send, reconnect or
workspace switch. Native opening preserves caret and media semantics; a later
filesystem failure can leave already opened buffers in the host and is shown
as a retained frontend error. This remains a private bundled-client operation,
not a plugin or external-context capability.

The macOS exec boundary additionally carries `--graphical-cwd` as a native
argument alongside the graphical marker, before any user `--` separator.
It accepts only an absolute, NUL-free path of at most 32 KiB and requires the
marked window invocation. This records caller-relative file meaning while the
launcher itself starts the editor in the account home. User argument bytes and
path encoding are preserved.
