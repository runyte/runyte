# Development plans

[GitHub Issues](https://github.com/runyte/runyte/issues) tracks requests,
priorities, and delivery status. Keep substantial designs here when their
architecture, constraints, or implementation sequence benefit from versioned
review alongside the code. A routine issue does not need a plan. Link a plan to
its tracking issue when one exists, and link the plan from the issue when
publishing it. Keep detailed design and implementation checklists in the plan;
keep user-facing progress and resolution on GitHub.

Plans are grouped by their relationship to the current editor:

- `active/` contains approved work that is still being designed or built.
- `proposed/` contains designs that require an explicit decision before work
  begins.
- `completed/` records implemented architecture whose rationale remains useful.
- `superseded/` contains plans whose unfinished work was replaced by a later
  decision.

Empty lifecycle directories are omitted and created only when needed.

Completed plans are decision records, not a second user guide. Current behavior
belongs in `README.md`, `docs/user-guide/README.md`, the source, and the relevant file
under `context/reference/`. When those disagree with a historical plan, the
current sources take precedence.

Current desktop ownership, supported behavior and measurements are recorded in
[the desktop edition reference](../reference/desktop-edition.md), with the
[document preview reference](../reference/native-document-preview.md) retaining
its rendering and asset limits.

The retained completed records cover:

- [Key tables](completed/PLAN_KEY_TABLES.md): one input-to-action format for
  keys, controls and the pointer, with key tables, key variables, menu titles,
  control tables and `pointer` regions in place of `modes`, `keys.bind`,
  `keys.ui`, `keys.pointer` and `rebind`, for 0.6
  ([#329](https://github.com/runyte/runyte/issues/329),
  [PR #335](https://github.com/runyte/runyte/pull/335)). Archived 2026-12-17;
  duplicate YAML keys ([#337](https://github.com/runyte/runyte/issues/337))
  and sequences in the desktop controls
  ([#338](https://github.com/runyte/runyte/issues/338)) remain.

- [Verified keymap cache](completed/PLAN_VERIFIED_KEYMAP_CACHE.md): a bounded
  per-user marker that lets later processes trust a keymap whose mode flow was
  verified clean for the same build and configuration
  ([#203](https://github.com/runyte/runyte/issues/203)). Archived 2026-12-06.

- [Vim-style preset](completed/PLAN_VIM_PRESET.md): the embedded
  `keys.preset: vim` with Visual-block, exclusive motions, counted edits and
  Insert commands, verified against Vim in an acceptance table
  ([#182](https://github.com/runyte/runyte/issues/182)). Archived 2026-12-06;
  reload timing with the preset was not measured.

- [Floating panes](completed/PLAN_FLOATING_PANES.md): docked or floating
  placement for every buffer type and terminal, hidden floats, floating
  terminal cycling, and keyboard move and resize
  ([#193](https://github.com/runyte/runyte/issues/193)). Archived 2026-12-06.

- [Composable key bindings](completed/PLAN_COMPOSABLE_KEY_BINDINGS.md): atomic
  actions with one descriptor each, bindings as programs in one table keyed by
  mode, conditional steps, configurable macros, modes defined by presets with
  inheritance and hooks, the built-in keymap as an embedded YAML preset, and a
  Vim-style acceptance preset. Implemented for 0.5; archived 2026-11-28. Release gates remain separate.

- [MCP read and write permissions](completed/PLAN_MCP_READ_WRITE_PERMISSIONS.md):
  implemented per-workspace Read/Write grants and guarded terminal input;
  later refined with combined write-and-submit and protection for recent
  physical typing. Archived on 2026-11-26;

- [Runyte MCP skill and durable agent channels](completed/PLAN_AGENT_CHANNEL_SKILL_AND_STORAGE.md):
  delivered skill, installer, SQLite foundation and opt-in live trial. Closed
  on 2026-11-26 with remaining user tests and general durable-channel deployment
  explicitly deferred; nudges were superseded by terminal writes. The SQLite
  trial and its storage were removed on 2026-12-08;

- [Terminal and desktop editions](completed/PLAN_EDITIONS_AND_EXTENSIONS.md):
  shared Cargo workspace, desktop helpers, edition packaging and automated
  macOS signing/notarization. The maintainer accepted macOS behavior on
  2026-11-26, closing the remaining manual gate;

- [Flexible startup](completed/PLAN_FLEXIBLE_STARTUP.md): the configured mode for
  graphical launches, a home workspace whose state lives outside `~`, a
  per-user out-of-tree state directory, clearer no-workspace refusals and a
  startup echo of the chosen workspace
  ([#71](https://github.com/runyte/runyte/issues/71));

- [Per-terminal scrollback and stable review](completed/PLAN_TERMINAL_SCROLLBACK.md):
  configurable history depth per terminal, frozen native review independent of
  history limits, and separate external context retention ([#62](https://github.com/runyte/runyte/issues/62));

- [Configurable UI actions](completed/PLAN_CONFIGURABLE_UI_ACTIONS.md): shared,
  scoped keyboard and pointer actions, structural input boundaries, captured
  native ownership, and effective bindings across terminal and native surfaces
  ([#46](https://github.com/runyte/runyte/issues/46), [PR #47](https://github.com/runyte/runyte/pull/47));

- [Agent channel](completed/PLAN_AGENT_CHANNEL.md): the implemented
  workspace-scoped conversation through `runyte mcp`, with verified participant
  identity, direct messages, unread indicators and the person's read-only view
  ([#29](https://github.com/runyte/runyte/issues/29), item 5). Follow-up work is
  recorded in the completed MCP skill and durable-channel plan above;
- [Aligned indentation and document overrides](completed/PLAN_INDENTATION_OVERRIDES.md):
  shared per-buffer indentation, aligned Backspace, and configurable language
  and ordered file-pattern overrides through the settings page;

- [Git merges, conflicts, and network view](completed/PLAN_GIT_MERGES_CONFLICTS_AND_NETWORK.md):
  reviewed branch merges with separate commit approval, single-branch fetching,
  transactional conflict resolution, and a bounded navigable commit graph;
- [Git-style network routing and readable commit timestamps](completed/PLAN_GIT_NETWORK_ROUTING.md):
  continuous colored paths, connector rows, compacting lanes, explicit commit
  row identities, and author-local date/time in shared commit detail;
- [Editing commands and action bindings](completed/PLAN_EDITING_AND_ACTION_BINDINGS.md):
  outer-edge line extension, independent mode-specific action sequences,
  preserved open-line indentation, and optional bracket and quote auto-closing;
- [Directory tree sidebar](completed/PLAN_DIRECTORY_TREE_SIDEBAR.md): a narrow
  left navigation surface with staged filesystem changes and one reviewed plan
  across directories;
- [Directory tree interactions](completed/PLAN_DIRECTORY_TREE_INTERACTIONS.md):
  direct file actions, a footer legend, numbered opening and split destinations,
  pane focus integration, and configurable mouse/command resizing;
- [Elixir language support](completed/PLAN_ELIXIR_LANGUAGE_SUPPORT.md): a statically
  linked grammar, local scope repairs, Markdown injection, and explicit limits
  on dedicated structural features;
- [Windows Phase 1](completed/PLAN_WINDOWS_PHASE1.md): native standalone editing,
  file management, console input, text clipboard and ConPTY terminal sessions,
  with native Windows CI and Linux/macOS regression acceptance;
- [Windows Phase 2](completed/PLAN_WINDOWS_PHASE2.md): native Git, private
  storage, language services, shell filters, image paste, system opening,
  `--wait`, `:quit-here`, persistent sessions, plugins and context access, with
  the tagged Windows release. The native session catalog, parent routing and
  stopped-name designs are retained beside it as
  [`WINDOWS_CATALOG_SERVICE.md`](completed/WINDOWS_CATALOG_SERVICE.md),
  [`WINDOWS_PARENT_ROUTING.md`](completed/WINDOWS_PARENT_ROUTING.md) and
  [`WINDOWS_STOPPED_NAMES.md`](completed/WINDOWS_STOPPED_NAMES.md);
- [Database viewer UX and full-value inspection](completed/PLAN_DBVIEWER_UX_AND_FULL_VALUES.md):
  grouped actions, explicit view identity, labelled top metadata and on-demand
  complete-value documents through compatible `runyte-1` extensions;
- [Database viewer interactive browsing](completed/PLAN_DBVIEWER_INTERACTIVE_BROWSING.md):
  connection forms, contextual navigation, access modes, query guidance,
  interactive filters, JSON inspection and transaction management for ru-dbviewer;
- [Stable plugin compatibility](completed/PLAN_STABLE_PLUGINS.md): release-range
  declarations, a stable application contract, a clean experimental cutover and
  reproducible compatibility gates using ru-time as an external plugin;

- [Agent workspace context](completed/PLAN_AGENT_WORKSPACE_CONTEXT.md): bounded
  context reads, separately granted buffer edits, and individually approved
  terminal text proposals across authorized live workspaces. Terminal insertion
  does not submit commands.

- [Plugin applications](completed/PLAN_PLUGIN_APPLICATIONS.md): an experimental
  epoch 2 API for native application views, explicit editor operations, remote
  documents, asynchronous jobs and managed backends, with Linux performance
  acceptance and Linux/macOS CI validation;
- [Experimental process plugins](completed/PLAN_MINIMAL_PLUGINS.md): captured
  invoking context, namespaced runtime commands, revision-checked selected-text
  transactions, bounded observations, host ownership and explicit enablement;

- [Document readiness before syntax parsing](completed/PLAN_ASYNC_INITIAL_SYNTAX.md):
  deferred initial/full parsing, bounded background work, edits before a tree is
  available, command readiness, worker-owned retirement, and non-blocking quit;
- [Session and open-destination navigation](completed/PLAN_SESSION_NAVIGATION.md):
  the persistent-session strip, mixed Navigator, directory opening, parent-terminal
  handoffs and external-editor waits, and remote destination inventories;
- [Filesystem-plan data safety](completed/PLAN_FS_PLAN_DATA_SAFETY.md): atomic
  destination collision protection, safe rollback, and recoverable staging,
  validated on native Linux and macOS. Full hostile-process filesystem
  confinement remains deferred;
- `PLAN_KEY_REMAPPING.md`: a bounded `keys` section that remaps default
  bindings, advertised aliases, and the application and window prefixes into
  the one keymap read by dispatch and every live teaching surface;
- `PLAN_V4_EDITOR_CORE.md`: the rope, transaction, selection, syntax, LSP, and
  directory-buffer foundation;
- `PLAN_V8_ASYNC_WORKSPACE_GIT.md`: asynchronous services, persistent
  workspaces, the private local protocol, `--wait`, and Git workflows;
- `PLAN_COHERENT_UI_SURFACES.md`: the buffer, list, picker, prompt, and overlay
  contracts;
- `PLAN_INTEGRATED_TERMINAL.md`: host-owned terminal sessions and their
  process-lifetime persistence boundary;
- `PLAN_PERSISTENT_SESSION_TERMINOLOGY.md`: the distinction between workspace
  scope and persistent-session lifecycle commands; and
- `PLAN_THEME_CONSTRUCTION.md`: uniform family registration behind the shared
  theme-definition and resolution contract.

Read only the plans relevant to the part of the editor being changed.
