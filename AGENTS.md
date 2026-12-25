# Runyte agent guide

## Project

Runyte is a fast modal terminal editor written in Rust, inspired by Helix and
built on its selection-first model. The editor is the project; keep it first
when weighing a change.

The keymap is close to Helix but has drifted deliberately, most of all in
search and macros. `context/reference/helix-keymap-v1.md` is the register of
record for what matches and what does not; do not describe Runyte as
Helix-compatible without checking it.

Before making substantial changes, read `README.md`, the relevant part of
`docs/user-guide/README.md`, and `context/README.md`. Then load only the development
records relevant to the task:

- `context/plans/README.md` explains the plan lifecycle and routes to the
  retained architecture records.
- `context/reference/process-boundaries.md` is required when adding a helper,
  a plugin capability, a context operation, or any other process boundary.
- `context/reference/helix-keymap-v1.md` is required when changing editor
  commands, bindings, help, or key hints.
- `context/reference/ui-vocabulary.md` is required when changing buffers,
  panes, lists, pickers, prompts, overlays, or frontend snapshots.
- `context/reference/terminal-compatibility-v1.md` is required when changing
  terminal emulation or PTY behavior.
- `context/reference/startup-performance.md` records measured startup and idle
  cost over time. Consult it when changing startup ordering, document loading,
  syntax parsing, or anything that runs on a timer; the harness that produces
  it is `benchmarks/`.
- [GitHub Issues](https://github.com/runyte/runyte/issues) is the primary
  backlog. `context/issues/` retains existing local reports pending migration,
  deferred design problems, and searchable historical diagnoses. See Issues
  below for the transition rules.

Historical plans explain decisions but are not a second source of current
behavior. The source, user guide, and current reference documents take
precedence where later work refined a completed plan.

Repository-local skills live in `skills/`; read the relevant skill's `SKILL.md` when using one.

## Terminology

- A **workspace** is the project-root editor scope used in both standalone and
  persistent modes.
- A **persistent session** is the durable local host attachment and retained
  editor state associated with one workspace.
- A **terminal session** is one integrated PTY and child process owned by the
  editor. Use `persistent session` or `terminal session` in prose whenever the
  shorter word would be ambiguous.
- User-facing lifecycle commands use the `session` namespace. Keep workspace
  terminology for project roots, workspace identity and selectors,
  `workspace.mode`, `WorkspaceHost`, and workspace switching.
- A **buffer type** is the kind of content a pane shows: text, terminal,
  directory, directory tree, media, a Git list, settings and so on. Older code
  calls it a view or binding scope (`BindingScope`); user-facing text says
  buffer type.
- A **mode** is a persistent input state with its own key bindings, such as
  Normal, Select, Insert or Replace. A **submode** is a short-lived mode
  entered for a few keys and left automatically, such as an operator-pending
  mode. Keep *mode* for the persistent states.
- In key bindings, an **action** is one semantic operation with a descriptor,
  a **program** is a bounded list of steps a binding runs, a **macro** is a
  sequence of keys replayed through the keymap, and a **preset** is a
  complete set of modes and bindings. See
  `context/plans/completed/PLAN_COMPOSABLE_KEY_BINDINGS.md`.
- A **key table** is a named set of bindings under `key-tables`, written input
  first. A table the editor can be in is a mode; the others are shared tables
  such as `modal` and `typing`, the list tables, and the 38 built-in **control
  tables** of prompts, menus and other **controls**, which the code calls UI
  owners. A **key variable** under `keys.variables` names a key sequence, such
  as `Leader`. See `context/plans/completed/PLAN_KEY_TABLES.md`.

## Storage boundary

Keep repository development context and runtime workspace state separate:

- `context/` is Git-tracked development context: plans, references, historical
  issue records, and durable project decisions belong here. New issue tracking
  belongs on GitHub.
- `.runyte/` is Git-ignored editor runtime state used by the optional
  persistent session host and its local transport/lock files. Explicit
  out-of-tree workspace storage uses the same runtime layout beneath a
  per-user state root; placement policy belongs to `project_root`, and
  `workspace_state::StateLocation` preserves the chosen storage identity.
- `.runyte/cache/images/` holds images pasted with `Ctrl-v`. They exist to
  compose a prompt for an AI agent in the current session, or one resumed a
  day or two later, and they are scratch rather than project content. A
  tracked document must not depend on one: the directory is not committed, so
  a clone resolves nothing in it, and a file there may be gone by the time
  anyone looks. Nothing in the repository should be written expecting these
  images to survive. They are as disposable as the rest of `.runyte/`, and
  anything durable a reader would miss belongs in the project proper instead.
- Never put runtime state under `context/`.
- Never put credentials, secrets, private model reasoning, or unrestricted
  tool output in tracked context.

`AGENTS.md` is the canonical repository guidance. `CLAUDE.md` points to this
file; do not maintain a second copy.

## Issues

[GitHub Issues](https://github.com/runyte/runyte/issues) is the source of truth
for new bugs, feature requests, priorities, and issue status. Search existing
open and closed issues before creating a report. Do not mirror GitHub issues
in `context/issues/` or require a local resolution record for a GitHub fix.
Suspected security vulnerabilities follow `SECURITY.md`, not the public tracker.

Read the issue and its discussion before implementing it. Link the issue from
the fixing pull request or commit. The resolution should explain the cause,
resulting behavior, regression coverage, and any known limitations in the pull
request or issue discussion. Use a closing reference only when the change fully
resolves the issue; partial work should link it and state what remains. Do not
close an issue merely because a fix exists in a local working tree.

Keep code, tests, and relevant documentation together. There is no mandatory
second commit for a resolution record. Durable architecture decisions and
cross-cutting constraints belong in `context/reference/` or a development plan
when useful; routine fixes need no additional context document. Plans follow
`context/plans/README.md` and link their tracking issues rather than maintaining
a competing backlog.

### Existing local records

Files directly under `context/issues/` remain open reports until migrated or
resolved. Check these as well as GitHub when reviewing outstanding work during
the transition. Do not bulk migrate or delete them as a side effect of fixing
an unrelated issue. When migrating a report, preserve its reproduction,
constraints, technical examples, and unresolved questions in the GitHub issue,
and replace the local report with a short link to that issue so existing links
keep working. The linked GitHub issue then owns status; the local file is only
a pointer. Creating or updating GitHub content must be within the user's
authorized task; if access or authorization is unavailable, prepare the report
in the handoff rather than inventing an issue number or claiming it was posted.

If an existing local report is fixed before migration, move it to `resolved/`
and record the diagnosis, tests, and limitations alongside the fix. Preserve
the report's technical details. A fixing PR link may identify the change; do
not create an extra commit solely to insert the current commit's own hash.
An empty local file is a placeholder whose report has not been written yet;
ask for it instead of guessing.

Files under `deferred/` are confirmed problems, but they are **not open
implementation issues**. Their existing analysis explains why a local fix was
not safe or sufficient. Do not implement or move one in response to a broad
request such as "resolve all remaining issues"; resume it only when the user
explicitly authorizes the deferred work and any required architecture or
design decision has been made. Migration to GitHub must preserve that deferred
status and the conditions for resuming work; migration is not approval.

Keep `context/issues/resolved/` as searchable history. Existing `commit:`
identifiers point to the original public implementation; `legacy_commit:`
identifiers are provenance from private history and do not resolve in the
public Git graph. Preserve these identifiers and do not add new legacy ones.
Update a historical diagnosis only when a later change makes it misleading,
linking the later issue or PR without replacing the original provenance.

### Report quality

Write reports and durable records in neutral technical language: observed and
expected behavior, reproduction, and constraints. Preserve exact keys,
examples, errors, and code blocks, but remove personal paths and conversational
instructions from repository records and migration drafts. Do not rewrite
someone else's GitHub report merely to enforce a house style.

Sanitizing a path is not finished until the identifiers derived from it are
sanitized too. A workspace ID is the unsalted SHA-256 of the project root, so
publishing one beside a redacted path hands a reader the preimage to confirm.
Recompute such values from the redacted path rather than keeping the originals,
in tests and fixtures as much as in prose.

## Releasing

When asked to bump the version and publish to crates.io, follow
`context/reference/releasing.md` exactly. It is the register of record for the
version scheme, the branch a release is cut from, the publish flags, tagging,
and the order of the push. Do not infer any of those from the commit history.

## Architecture

- `src/app.rs`: editor state, shared application types, and startup coordination.
- `src/app/`: editor-level workflow coordination for commands, key dispatch,
  panes, editing, Git, persistent sessions, terminals, search, files, pickers,
  settings, syntax, and language services. Lower-level feature ownership stays
  in the dedicated modules listed below.
- `src/buffer.rs`: rope-backed buffers, file I/O, and transactional undo.
  `src/buffer/provider.rs` keeps remote document identity and accepted text separate
  from local paths; provider documents remain ordinary editable buffers.
- `src/text.rs`: rope storage, character offsets, and transactions. Every
  buffer mutation goes through a transaction; nothing writes text directly.
- `src/selection.rs`: normalized multi-range selections over offsets.
- `src/grapheme.rs`: user-perceived characters (extended grapheme clusters).
  Offsets stay `char` offsets, but carets rest only on cluster starts and
  every layout path measures a cluster whole with the same width the cell
  buffer uses, so emoji sequences neither split nor misalign. Searches are
  bounded so hostile runs of marks stay cheap.
- `src/syntax/`: tree-sitter highlighting. The only module aware of
  `tree-house`; everything above it sees `Scope` values and character offsets.
  Grammars are statically linked, not loaded from disk.
- `src/lsp/`: language server client. The only module that names `lsp-types`;
  other code uses the types `src/lsp/mod.rs` re-exports.
  All JSON-RPC lives in one Tokio task; the editor holds a non-blocking
  handle and drains events from the main loop, so no language server can
  stall rendering or input.
- `src/plugin.rs`: bounded stable extension wire values and the external
  process worker. `src/app/plugin_provider_overwrite.rs` owns native approval of captured
  best-effort remote saves; only physical frontend input can approve them.
  `src/app/plugin_workflows.rs` coordinates runtime command
  metadata and captured invocations; `src/workspace/host/plugins.rs` owns process
  lifecycle, explicit-target result application, and buffer observations.
  `src/plugin/filesystem.rs` prepares bounded local operations off the editor
  loop; `src/workspace/host/plugin_filesystem.rs` owns their handles and results,
  and `src/app/plugin_filesystem.rs` coordinates native confirmation ownership.
  `src/plugin/provider.rs` defines transport-neutral resource values;
  `src/workspace/host/plugin_providers.rs` owns bounded provider reads, reconciliation
  and remote document publication. `src/workspace/host/plugin_provider_writes.rs`
  owns staged conditional uploads and uncertain outcomes; `src/app/plugin_providers.rs`
  captures native save intents and deferred close actions. The
  extension contract lives in `docs/plugins.md`, separately from private bundled
  client DTOs and the headless testing facade.
- `src/headless.rs`: a frontend-independent, test-oriented facade over semantic
  editor commands, transactions, text, selections, and snapshots. It is not an
  RPC or plugin contract.
- `src/snapshot.rs`: owned, presentation-neutral editor and overlay snapshots.
  Frontends render these semantic values without inspecting live editor state.
- `src/protocol/`: private, versioned, bounded DTOs used only by bundled local
  clients. Core workspace values do not serialize themselves.
- `src/picker.rs`: the shared filterable result list behind symbol,
  reference, diagnostic, and code-action pickers.
- `src/pipe.rs`: bounded plain-text shell filter execution and process cleanup.
  `src/app/pipe.rs` captures native selection-filter requests;
  `src/workspace/host/pipe.rs` owns workers and revision-checked transactional
  results across persistent-session attachment changes.
- `src/file_picker.rs`: the ignore-aware background file scan, its fuzzy
  matcher, and file previews. It never invokes `git`, `fd`, `find`, or an
  external fuzzy finder.
- `src/finder.rs`: the in-memory half of the project finder. Open buffers and
  terminals are already editor state, so this module ranks them and merges
  their scores into the file scanner's list rather than walking the
  filesystem for them. `Space f` opens the result; buffer search lives on
  `s` and `/`.
- `src/command.rs`: editor command identities and metadata.
- `src/content_alignment.rs`: where a generated read-only page's content sits
  in the pane showing it, as an indent and a row offset recomputed from live
  geometry. Presentation only: no offset in the buffer moves, so a row and a
  column mean the same thing at every pane size. Knows nothing about buffers,
  panes, or drawing.
- `src/login_environment.rs`: the environment an interactive login shell
  reports, captured once by the macOS application launcher before it starts
  the editor, so a LaunchServices launch sees what a shell launch would.
  Bounded, delimited, killed at a deadline, never logged, and non-fatal.
- `src/hash.rs`: small stable SHA-256 utility used by core persistence and
  identity code.
- `src/private_storage.rs`: descriptor-relative private runtime files for logs,
  pasted images, and LSP permission records.
- `src/verified_keymaps.rs`: bounded private clean-flow markers. Production CLI
  explicitly injects storage; constructors, headless APIs and benchmarks default
  to no store. Reload retains the injected store, and test stores use temporary
  directories. Only raw-clean verification across every candidate and both
  fast-pane variants can record a marker.
- `src/lsp_trust.rs`: bounded, per-user, exact-workspace LSP permission records.
- `src/path_safety.rs`: canonical project-path containment checks shared by
  editor integrations.
- `src/pasted_image.rs`: where an image pasted from the clipboard is kept and
  what the document calls it — the workspace cache directory, the name taken
  from the image's own content hash, and the numbered `[Image N](…)` reference.
  Knows nothing about buffers, panes, or the clipboard the bytes came from.
- `src/diff.rs`: the one line diff. Two slices of lines in, a run-by-run
  correspondence out, plus the aligned row space in which matching lines sit
  level. Knows nothing about Git, buffers, or panes; the Git gutter and the
  side-by-side view are both readings of the same alignment, so they cannot
  disagree about what changed.
- `src/diff_view.rs`: a live comparison of two buffers — which panes and
  buffers are the two sides, the cached alignment, and the single aligned row
  both viewports start from. It takes buffer ids rather than paths, so any
  producer of a buffer can be a side.
- `src/directory_buffer.rs`: editable directory projections and hidden entry
  identities.
- `src/directory_listing.rs`: recently read directory listings, kept so that
  completing a path does not re-read the same directory for every keystroke
  and every redraw. A listing is reused only while the directory's own
  modification time says nothing has changed in it. Knows nothing about
  buffers, panes, or what makes a name worth offering.
- `src/drive_list.rs`: the Windows drive list an explorer shows above a drive
  root — the mounted letters read from the logical-drive bitmask without
  opening any drive, the list's text, and which paths are a drive root. Knows
  nothing about buffers or panes.
- `src/fs_plan.rs`: confirmed filesystem plans, conflict detection, trash,
  and cycle-safe application.
- `src/external_open.rs`: binary detection, the platform cache of programs
  chosen for binary files, and the detached spawn that hands one over. Knows
  nothing about buffers or drawing.
- `src/git/`: the only module that runs `git`. Argument vectors, never a
  shell; bounded output; structured errors. `tracker.rs` caches each open
  file's staged text so line marks are recomputed in memory rather than by a
  process per keystroke.
- `src/terminal/`: live terminal session ownership, PTY integration, escape
  parsing, emulation, bounded scrollback, and presentation cells. A terminal
  is pane content, not a buffer, and nothing above this module handles escape
  sequences.
- `src/keymap.rs`: the single declarative source of truth for key execution.
- `src/keymap/validate.rs`: effective-scope validation shared by built-in and
  configured keymaps.
- `src/keymap/configured.rs`: bounded, non-fatal compilation and rollback for
  the `keys` configuration section.
- `src/key_spelling.rs`: live rendering of authored default key spellings for
  help, tutorials, and actionable messages.
- `src/key_hints.rs`: presentation-neutral key-discovery state.
- `src/help.rs`: the hand-written overview each view opens its help window
  with, chosen from the mode and the binding scope. The key table below it
  still comes from the registry; only the prose lives here.
- `src/jump_labels.rs`: two-character `goto-word` labels and the narrowing
  their keystrokes perform. Knows nothing about drawing or about what makes
  an offset worth labelling.
- `src/text_object.rs`: the `m i`/`m a` objects read from characters alone —
  words, paragraphs, and the bounded balanced-pair scan delimiter objects fall
  back to without a syntax tree. Knows nothing about syntax trees, buffers, or
  selections.
- `src/word_class.rs`: which neighbouring characters read as one word, for every
  word motion, text object, word deletion, word search and jump label in editors
  and terminal review. Knows nothing about motions or identifiers; completion,
  rename and the word index do not read it.
- `src/media.rs`: native media classification and presentation operations;
  media projections have no editable file identity.
- `src/document_preview.rs`: bounded, engine-independent text captures.
  `src/app/presentation.rs` owns capture and dismissal state; the host retains
  captures across frontend attachment changes.
- `crates/runyte-native/`: desktop GPUI window, cell composition, native input,
  clipboard, media workers, PDF helpers and document-preview presentation.
  `crates/runyte-desktop/` supplies the executable and passes the window adapter to the
  shared `src/cli.rs` and `src/cli/` startup and event loops. Preview engine
  dependencies stay in `crates/runyte-preview`, linked into the desktop executable.
  `crates/runyte-native/src/helper.rs` owns same-build helper launch, executable
  identity checks, bounded stderr and process-group cleanup.
  Ownership and limits live in `context/reference/desktop-edition.md`
  and `context/reference/native-document-preview.md`.
- `src/ui.rs`: Ratatui rendering.
- `src/workspace/`: workspace identity and state plus the optional persistent
  session host, bounded local protocol, attachment transport, and lifecycle.
- `src/workspace/context/`: the separately authenticated, bounded external
  context profile, private grants, local transport and live endpoint discovery.
  `src/workspace/host/context.rs` owns admission and the read/write grant;
  `context_reads.rs` owns connection-scoped reads and revision-checked edits;
  `context_input.rs` owns terminal writes and the delayed, revision-checked
  agent Enter. `src/app/context_access.rs` owns the native grant dialog.
  `src/workspace/context/channel.rs` is the agent channel's bounded, in-memory
  conversation; `src/workspace/host/context_channel.rs` serves it, verifies
  participants' terminals and renders `[agent channel]`.
  `src/mcp.rs` and `src/mcp/` implement the built-in `runyte mcp` stdio adapter;
  the host remains the authorization boundary. This is the supported MCP
  integration, with twelve tools. Pane, selection, viewport and snapshot operations
  remain part of the host context protocol, outside the MCP tool catalog.
  MCP acceptance tests and editor/PTY fixtures live in `tests/mcp/`. Terminal
  text never carries Enter; Enter is a separate, guarded request.
- `src/main.rs`: thin terminal-edition entry point into the shared CLI.

Key dispatch, help, and hints must continue to read from the same keymap
registry.

## Working conventions

- Preserve unrelated user changes and inspect `git status` before editing.
- Keep changes focused and add tests at the behavior boundary being changed.
- Treat the enforced total line-coverage floor in
  `context/reference/test-coverage.md` as a repository invariant. Every change
  must keep the canonical `cargo llvm-cov --locked --package runyte` result at or
  above that baseline on each first-class target it can affect. Add meaningful
  behavior coverage when needed; never lower the floor to accommodate a
  regression. Update the CI threshold, README badge, and coverage register
  together whenever the floor is raised.
- Use temporary directories for storage tests; tests must not write into the
  repository's `context/` or `.runyte/`, nor into the person's configuration,
  platform cache directories, per-user state directories, or account home.
  `external_open::cache_root` returns `None` under `cfg!(test)`, which protects
  unit tests inside `src/` but **not** integration tests under `tests/`: those
  link a normally-compiled library and can reach the real cache directory. A
  test that switches themes must point `app.config_path` at a temporary file
  through `note_loaded_config`; one that answers an "open with" prompt must
  point `app.programs` at a temporary directory, as `tests/key_hints.rs`
  already does. Keep environment-derived paths injectable for that reason.
- Direct `App` constructors in integration tests link a normally compiled
  library. Wrap their configuration with `test_support::isolated_startup_config`
  (or provide explicit fixture-owned `StartupSafety`) so storage reservation
  capture cannot resolve real user roots. The headless isolated constructor
  supplies reservations from its caller-owned project root. This does not
  replace the separate configuration and program-cache injections above.
- Every subprocess fixture that launches an editor or persistent-session host
  must isolate configuration, cache, state, runtime and account-home paths in
  its command builder, including launches through shells or helper processes.
  Rust fixtures use `test_support::user_environment` or `isolate_user_paths`;
  existing configuration builders can pair `state_environment` with their
  other fixture-owned selectors. Non-Rust builders supply the same selectors.
  In debug fixtures, `RUNYTE_TEST_STATE_HOME` selects the application state
  root across platforms, including macOS where production ignores
  `XDG_STATE_HOME`; pair it consistently with fixture `XDG_STATE_HOME`.
  Account paths use `RUNYTE_TEST_ACCOUNT_HOME` and
  `RUNYTE_TEST_LOCAL_APP_DATA`. Release builds ignore these fixture overrides.
  Pass an explicit temporary `--config` when particular settings are needed.
  Do not rely on the runner's environment or mutate process-global environment
  variables in a concurrent test binary.
- Never run a file a test wrote. Writing an executable leaves a descriptor
  open, a concurrent fork elsewhere in the binary inherits it, and the exec is
  then refused with `ETXTBSY` on a loaded machine and nowhere else. Sleeping,
  syncing, retrying, or renaming changes the odds rather than the ownership.
  `src/fixtures/stand-in` is the checked-in executable for this: link to it
  under whatever name the test needs and put the behavior beside the link in a
  `<program>.behavior` data file, which it sources.
- Keep source files MPL-2.0 compatible and retain existing SPDX headers.
- Keep the list of dependencies as short as possible. Adding one, including a
  development or build dependency, requires the maintainer's approval first.
  When a task gives the opportunity, look for dependencies that could be
  removed and propose them.

Before handing off a Rust change, run:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

When a change can affect the desktop edition, also run:

```sh
cargo clippy -p runyte-native -p runyte-desktop -p runyte-preview --all-targets -- -D warnings
cargo test -p runyte-native -p runyte-desktop -p runyte-preview
```

An agent runs these through `contrib/agent cargo`, as described below.

## Parallel agent work

Compiling and testing this workspace is what exhausts a machine: linking the
debug test binaries takes gigabytes of memory, their output takes tens of
gigabytes of disk, and two builds at once can stall the machine. Reading code,
reasoning, and running external oracles cost little. Work spread over several
agents runs the second kind in parallel and builds one at a time.

- One orchestrating agent talks to the person. It splits the work, dispatches
  subagents, reviews their commits, merges into `dev`, pushes, opens pull
  requests, and writes issues and comments. It gathers the subagents' design
  questions and puts them to the person together. Subagents report to the
  orchestrator; they do not push, merge, or write on GitHub, and they keep
  their slot until the orchestrator says their branch is merged.
- A task moves through research, implementation, build and test, review, and
  merge. Research (the issue and its discussion, the code, oracles such as
  `vim --clean`, a written plan with its open questions) runs no build, so
  research and editing may run in parallel freely. Every cargo command goes
  through `contrib/agent cargo …`, which waits for the build lock shared by
  all of the person's sessions on the machine and applies the limits in
  `.agents/machine.env`; `cargo fmt` compiles nothing and does not wait. Run
  it in the background when the wait could outlast a command timeout.
  `contrib/agent status` shows who holds the lock and which slots are in use.
  However the runner ends, whether by a signal, a kill, or a harness timeout,
  every process left in the build's process group is killed before the lock is
  free; one that starts a session of its own, as terminal sessions and
  persistent-session hosts do, may run on. Cargo reads its input from
  `/dev/null`, so the runner is for non-interactive commands.
  Worktrees run the main checkout's copy of `contrib/agent`.
- `.agents/` is Git-ignored and holds this machine's agent state:
  `machine.env`, the target directories, and the worktree slots. When
  `.agents/machine.env` is missing, run `contrib/agent init`, show the person
  the values it measured, and start no parallel work until they accept or
  adjust them.
- Implementation happens in a worktree slot, `.agents/worktrees/slot-N`,
  claimed with `contrib/agent slot N <branch>` and freed with
  `contrib/agent release N` once the branch is merged; `release` keeps a
  branch that the main checkout's branch (`dev`) does not contain. The
  orchestrator assigns slots. Subagents build only in their slot; the
  orchestrator builds the integrated `dev` in the main checkout. Never use
  `git stash`: all worktrees share one stash.
- Each worktree builds into its own directory under `.agents/target`: `main`
  for the main checkout and `wt-<name>` for the others, after git's own unique
  name for the worktree. Never point two worktrees at one target directory:
  cargo identifies this workspace's crates by their path inside the
  workspace, so it can treat another worktree's binaries as up to date and run
  them. A slot keeps its name, so its build output is reused from task to
  task, and disk use grows with the worktrees that build: the slots and the
  main checkout.
- Tasks that change the same files run in sequence. Frequent collisions are
  `resources/key-tables/presets/vim.yaml`, `src/app/movement.rs`, the action descriptor
  lists, and the action inventory counts in `src/app/tests/commands.rs` and
  `src/key_hints.rs`. Merges into `dev` are fast-forward and one at a time; a
  branch based on an older `dev` rebases and passes its checks again before
  review.
- Iterate with targeted tests. Run the full checks above once per branch, and
  the desktop checks once on the integrated `dev`.
- Keep scratch output small. `RUNYTE_AGENT_TMP` in `machine.env` records
  whether `/tmp` is backed by memory.
