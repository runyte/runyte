## Project layout

This chapter is for people who want to read or change Runyte's source code. It
gives a map of the main files. The repository's `AGENTS.md` describes each part
in more detail, and the [contributing guide](../../CONTRIBUTING.md) explains
how to send a change.
Which Helix bindings Runyte matches, which it changes, and which it leaves
out is recorded in `context/reference/helix-keymap-v1.md`.

```text
src/
  app.rs          editor state, shared application types, and startup coordination
  app/            editor-level Git, workspace, pane, input, editing, terminal,
                  search, syntax, file, picker, settings, and LSP workflows
  buffer.rs       rope-backed buffers, file I/O, and transactional undo
  clipboard.rs    testable operating-system clipboard adapters
  text.rs         rope storage, character offsets, and transactions
  selection.rs    multi-range selections over character offsets
  grapheme.rs     user-perceived characters (grapheme clusters) and their widths
  syntax/         tree-sitter highlighting and the bundled grammar table
  lsp/            asynchronous language-server transport and typed events
  git/            Git commands, Git buffers, diffs, and status tracking
  terminal/       PTYs, terminal emulation, scrollback, and terminal sessions
  workspace/      workspaces, the persistent session host, and attaching to it
  protocol/       private, versioned messages between Runyte's own client and host
  command.rs      editor commands and shared display metadata
  headless.rs     a test interface that drives the editor without a screen
  snapshot.rs     editor and overlay snapshots that the frontends draw
  config.rs       YAML settings and theme resolution
  directory_buffer.rs
                  editable directory listings
  fs_plan.rs      confirmed filesystem plans, conflicts, trash, and application
  diff.rs         line correspondence shared by Git and side-by-side comparison
  diff_view.rs    live paired-buffer comparison state and aligned scrolling
  hash.rs         stable content hashing used by buffers, Git, and transport
  path_safety.rs  canonical project-boundary checks
  external_open.rs
                  binary detection and the remembered programs that open them
  file_picker.rs  fuzzy matching, ignore-aware discovery, and text previews
  finder.rs       buffer and terminal ranking merged into the file scan
  picker.rs       the shared filterable list behind pickers
  help.rs         each buffer type's help text (key tables come from the keymap)
  jump_labels.rs  proximity-ranked one- and two-key `gw` labels and narrowing
  key_hints.rs    the key hint popup, read from the keymap
  keymap.rs       declarative bindings and sequence lookup
  layout.rs       recursive split tree
  notification.rs notification history and the [notifications] buffer
  media.rs        image and PDF detection and display operations
  document_preview.rs
                  document preview captures, independent of the rendering engine
  ui.rs           Ratatui widgets and editor frame composition
  wrap.rs         Unicode cell-aware visual-line and soft-wrap geometry
  plugin.rs, plugin/
                  plugin processes and the extension interface
  mcp.rs, mcp/    the built-in `runyte mcp` server for AI agents
  cli.rs, cli/    shared CLI, event loop, and terminal lifecycle
  main.rs         terminal edition entry point
crates/
  runyte-native/  GPUI window, clipboard, media/PDF workers and helper lifecycle
  runyte-preview/ isolated document rendering engine
  runyte-desktop/ desktop executable and early helper dispatch
```

Runyte draws each frame into Ratatui's in-memory grid of cells. Ratatui
compares it with the previous frame and sends only the cells that changed to
the terminal. When nothing happens, the event loop waits, so an unchanged
screen is neither rebuilt nor redrawn.

<!-- navigation -->
[Contents](README.md) · [Previous: Migrating to 0.5](migrating-to-0.5.md) · [Next: License](license.md)
