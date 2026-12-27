# Runyte UI vocabulary

These names are the register of record for documentation, source comments,
frontend protocol fields, and help text. Any future extension API must inherit
them, regardless of which extensibility direction is chosen.

- **Runyte screen** — the complete terminal surface owned by Runyte.
- **Startup presentation** — the stable, document-free Runyte screen shown by
  an editor or ide launch while its initial editor state is built. It says
  `Opening workspace…` and is replaced once by the first complete editor frame;
  it never previews unhighlighted document text or changes layout while work is
  pending.
- **Session host wait** — the Runyte screen of a Unix client that has waited two
  seconds for a session host to start or to answer, and is attached to none,
  usually while switching sessions. It names the destination, and Esc or Ctrl-C
  stops the wait. The client draws it itself, without a theme or an editor.
- **Startup refusal** — a diagnostic retained in the native window until close
  when startup cannot continue. It is presentation only, with no replacement
  editor or workspace services. Invalid configuration uses default presentation
  settings; it never changes the requested mode.
- **Editor area** — the part of the screen above the two global lines. It
  contains every pane and overlay.
- **Pane** — one view of one buffer. Splits create panes; buffers may be shared
  by several panes. The active pane keeps the theme background; inactive panes
  use a derived ground halfway between it and the overlay ground. With focus mode
  enabled, `focus.inactive_theme` can select a complete alternate palette for
  inactive panes, including their titles and borders. Shared UI keeps the main
  theme. Private bundled protocol version 99 carries the resolved alternate palette.
- **Directory tree sidebar** — a persistent navigation surface at the left of
  the editor area. It has its own focus and selected path, retains the last
  ordinary pane for focus restoration, and reserves width before
  the pane layout is calculated. It is neither a pane nor a buffer. Its title is
  `[dir tree]`; the root row names the workspace directory. Direct action keys
  apply individual filesystem operations, with deletion alone asking `y/N` on
  the interaction line. Tab toggles a dimmed bottom legend separated by a rule.
  Pane focus motions cross its boundary, and its right border can be resized.
  File opening and splitting use temporary numbered pane titles when several
  destination panes exist. Tree search uses `tree search (regex):` on the
  interaction line and selects matching visible entry names. Closing the focused
  tree with `:q`, `:wc`, or `:close` hides the sidebar and restores pane focus.
  `gw` dims tree rows and replaces visible entry markers with jump labels;
  completing a label selects its path without opening it.
- **Pane border** — the frame delimiting a pane in `editor.pane_style: framed`
  (the default). `compact` replaces it with a tinted title strip, no outer or
  bottom borders, and one shared vertical separator owned by the tile on its
  right. A lower pane's title strip separates stacked panes and is their resize
  target; reclaimed body cells never resize a boundary. The directory tree
  owns its existing right separator. Active titles are bold and accent-colored;
  body focus colors are unchanged. Overlay frames are independent.
  Private bundled protocol version 97 carries compact chrome and separator
  ownership explicitly, independently of the body rectangle (which Zen may
  center). Both frontends use the same prepared body geometry.
- **Pane drop outline** — a temporary thick accent outline during an Alt-left-drag
  or Shift-Alt-left-drag,
  showing the area the dragged pane would occupy on release. The interior stays
  visible. A layout-edge target spans that whole edge, a pane-edge target splits
  its destination, and a pane-middle target exchanges complete contents.
  Shift-Alt-drag extends the pane in place to a neighbouring pane's far edge;
  the outline shows its enlarged rectangle. Neighbours shrink or close as with
  `:wc`, and adjacent panes fill gaps left by closures. Buffers and terminal
  sessions survive. The modifiers at the press choose the gesture until release.
  `EditorSnapshot.pane_drop` carries only the optional rectangle; the editor
  owns hit testing and the move. Private bundled-client protocol version 80
  carries this field for both terminal and desktop attachments.
- **Resize preview** — the keyboard-owned layout draft opened by `:resize`,
  and by `:merge` in a merge-only form: plain directions absorb neighbours,
  no edge is selected, and the interaction line names the panes that close.
  Shift-Alt-drag, `:resize`'s Shift+direction and `:merge` share one
  extension geometry and status vocabulary ("merge").
  Labelled tiles replace pane content; the active tile is tinted and a thick
  edge with a handle identifies the selected boundary. Every surviving tile
  reflects the draft, including secondary effects of extensions. The status
  line teaches effective controls and the interaction line keeps Apply/Cancel
  beside dimensions and feedback. Live pane views and PTY sizes stay unchanged
  until Enter. Escape, a geometry/layout change or attachment change discards
  the draft. Private bundled-client protocol version 95 carries the draft
  tiles, selected edge and effective legend in `EditorSnapshot.resize`.
- **Pane title** — structural buffer identity in the pane's top border or compact title strip, such as
  `[file] path`, `[explorer] path`, `[notifications]`, or `[log]`, plus `[+]`,
  `[STALE]`, and `[RO]`, in that order, and finally `[zen]`, `[zen-left]`,
  `[zen-right]` or `[fullscreen]` while the pane is the maximized one.
  `[STALE]` means the path a buffer
  projects no longer agrees with the baseline Runyte accepted: an ordinary
  file's bytes, or the entries an explorer's directory lists. It is
  independent of `[+]`, which means the buffer text differs from its baseline.
  The first markers describe the buffer; the last describes how this pane is
  presented, and is absent in an ordinary layout. Private bundled protocol
  version 108 carries the two side-aligned Zen values. On Windows, file and
  explorer titles show ordinary drive or UNC spelling for ordinary names;
  verbatim spelling stays visible for names that need it. This affects
  presentation only, not the stored path identity.
- **Pane body** — the drawable content below the title, excluding any frame or shared separator. For terminals in
  Zen, this is the terminal screen, capped at `editor.zen_width` and placed in
  the centre (`:zen`) or against the left or right side of the interior
  (`:zen-left`, `:zen-right`); the remaining interior cells are blank margins.
- **Gutter** — the left part of a pane body reserved for line numbers,
  soft-wrap continuation markers, syntax-fold markers, Git change marks, and
  its separator rule.
- **Content padding** — presentation-only blank cells between the gutter and
  an aligned generated page. Padding is not buffer text and has no buffer
  coordinates.
- **Buffer viewport** — the part of the pane body in which visible buffer rows
  are projected. Editable buffers accept changes there; read-only buffers use
  the same viewport without accepting mutations. A row may carry muted,
  presentation-only hints before or after its text. Explorer file details are
  a prefix and symlink targets are a suffix; neither changes buffer coordinates
  or becomes editable text. A pane scrolls within an overwide explorer prefix
  independently before scrolling buffer text, keeping every metadata field
  reachable without assigning the prefix document coordinates.
- **Primary caret** — the caret at the primary selection. In a multi-selection
  it keeps its mode or pending-replacement colour; other carets use the theme's
  secondary caret colour. Changing which selection is primary moves that
  colour to the new primary caret without changing the ranges.
- **Native cursor** — the cursor of the terminal a frontend runs in, as opposed
  to a caret painted into a cell. A prompt, a filter or the focused directory
  tree always uses it. With `editor.native_cursor`, off by default, it also
  stands in for the active pane's primary caret in buffers and integrated
  terminals, while no prompt, list, dialog or focused tree takes the keyboard.
  Completion, signature, hover and key hints are passive and leave it there,
  unless they cover its cell. The cell under it is then drawn as the text it
  is, selected or not; secondary carets stay painted. Where it does not apply,
  the caret is painted. Runyte sends no cursor shape. Desktop windows have no
  native cursor and paint every caret.
- **Global status line** — the first global row below the editor area. It owns
  mode, workspace directory, active-buffer state, cursor/progress, selection
  count, Git/LSP summaries, long-running action progress, and unread
  notification counts. Its leftmost mode label follows the current mode's
  caret role; the rest of the row keeps the ordinary theme background. The
  cursor position is prefixed with `↪` while `editor.soft_wrap` is enabled;
  the marker matches the gutter's soft-wrap continuation arrow. It reports the
  general setting even when `editor.always_wrap_rendered_markdown` independently
  wraps a rendered page. The pane title,
  not this row, owns active-buffer identity.
  Active-buffer state includes `[+]`, `[STALE]`, and `[RO]` with the same
  meanings and order as the pane title. The directory is the workspace root;
  a working directory elsewhere follows it as `(cd: …)`, relative below the
  root and absolute outside it.
  The session word after the mode is `ide`, `mux`, or `editor`. Editor
  mode has no workspace, so its directory is labelled `Directory:`
  rather than `Workspace:`; the frontend chooses the word, not the snapshot.
  A long-running background action temporarily replaces the ordinary fields
  with its action name, target or query, elapsed time, optional cancellation
  hint, and a rotating spinner directly beside that text at the right edge.
  Workspace search uses `Searching workspace`; Git mutations name their
  operation. The interaction line remains independent and available for input
  and action results while this progress is visible.
- **Interaction line** — the final global row. It is reserved for an active
  prompt, pending key sequence, or the last action echo. Character-taking
  bindings retain the typed keys and identify the next operand, including both
  stages of surround replacement. Jump labels report their next key and final
  outcome. Ordinary notifications never replace it. During workspace opening,
  a startup warning or error also owns action feedback until a user action
  replaces it; the workspace echo cannot cover it. The host supplies the same
  startup/attachment echo to both frontends. Transport reconnects preserve the
  current echo.
- **Overlay** — a temporary surface drawn over the editor area, such as a
  picker, key hints, completion, or a confirmation. An overlay is not a pane
  and does not retarget a buffer. Overlay snapshots carry semantic rows rather
  than resolved terminal layout. In particular, a key-hint snapshot does not
  carry a column count: each frontend chooses one, two, or three columns from
  its live geometry with the shared key-hint layout rule.
- **Buffer** — an editor object that participates in normal movement,
  selection, search, splits, copying, jump history, help, and buffer management
  even when its contents are generated or read-only. Ordinary buffers remain
  until explicitly closed; clean special buffers have bounded recent-view
  lifetime.
- **Special buffer** — a buffer whose contents Runyte assembles instead of
  reading them as ordinary file text. It remains a buffer, not a menu: normal
  movement, selection, search, splits, copying, jump history, help, and buffer
  management all apply, and it may add actions for the object or rows it
  represents. Read-only state and the presence of a path do not define the
  category. Runyte retains the eight most recently active clean special buffers
  across pane switches; activating a ninth retires the least recently used one
  once it is detached. A visible special buffer is never evicted out from
  under its pane, and a dirty one remains open and discoverable until saved or
  discarded. The editable
  explorer and commit-message buffer are special;
  pathless scratch text is not. The complete scoped set is `Media`, `PdfPages`, `Directory`,
  `Settings`, `GitStatus`, `GitBranches`, `GitConflicts`, `GitWorktrees`, `GitComparison`,
  `GitRevisionDiff`, `GitNetwork`, `GitLog`, `GitBlame`,
  `GitStash`, `WorkspaceSearch`, `Help`, `CommitMessage`, and `Diff` in
  `BindingScope`. `BindingScope::Markdown` is deliberately not in that set: it
  covers every Markdown document as well as the page rendered from one, so an
  ordinary file would otherwise be counted as a view of the editor's own. The notification buffer, the diagnostic-log buffer, and the
  about page are special too, but use the global scope because they have no
  actions of their own yet. The Windows `[drives]` list, which an explorer
  shows above a drive root, is a read-only generated page with no directory
  behind it. It uses the `Directory` scope so the explorer's open and parent
  keys reach it; the explorer's other actions are refused there. Generated help and about pages may carry semantic
  colour spans for headings, commands, keys, paths, links, and technical
  literals. Those spans are presentation metadata over ordinary buffer
  character offsets: they add no markup characters, actions, or alternate
  coordinates. The `[config]` buffer uses the same semantic spans for setting
  names (`function`) and saved values (`constant`), with normal text for
  descriptions. Its columns are setting, saved value, and description; the
  first two take their content widths with two-space gaps, and descriptions
  have no inserted line breaks or trailing padding. Each setting is one logical
  line. Ordinary soft wrapping and horizontal scrolling apply per pane without
  rewriting the shared document. Saved indentation overrides appear directly
  below their parent setting and retain semantic language/pattern identities.
  Enter edits either kind of row; Tab offers override creation on width/style
  defaults and removal on override rows. Language choice uses a searchable
  picker, file patterns use a text prompt, and values use the existing numeric
  prompt or choice list. Value prompts identify inheritance and its source;
  pattern inheritance is contextual because different files can inherit
  different language values.
- **Rendered page** — a generated read-only buffer holding a document as it is
  meant to be read rather than as it is written. `?` renders the active
  Markdown document into one and returns from it to the source; both stay open,
  and the page is regenerated from the buffer, so it shows unsaved work. A
  pane's buffer history records which of the two it last showed, and opening
  the document by name returns to that one; positional requests open the
  source. The page lives exactly as long as its document: it closes with it
  and is not subject to detached special-buffer retention. Its
  markers are absent because they were never written into it: nothing is
  concealed, and a row and a column in the page mean what they say. Like every
  generated page it carries semantic colour spans over ordinary buffer offsets,
  and the frontend draws terminal attributes — bold, italic, underline, and
  strikethrough — from the `markup.*` scopes in those spans rather than from
  anything Markdown-specific.
  Rendered tables retain cell ranges beside that text. With soft wrap enabled,
  their pane-local geometry places multiple cell fragments on each visual row,
  with padding and repeated separators supplied by presentation. The same
  geometry maps movement, pointer input, highlights, and jump labels to stable
  character offsets. Extra row rules carry no selectable text; logical
  selections and yank retain buffer order. Columns that cannot fit their
  minimum widths overflow horizontally without disabling prose wrapping.
- **Pane-backed filterable list** — a bounded-lifetime special buffer whose
  stable rows are actions or destinations. Filtering is an operation on the
  view; the list otherwise speaks normal Runyte and does not permanently own
  printable input.
- **Picker overlay** — a transient choose-one overlay. Printable input filters
  candidates, Enter accepts the selected candidate, and Escape, `Ctrl-c`, or
  an initial effective leader (bare Space by default) cancels the request.
  The document outline indents names two spaces per parent level, capped at
  32 spaces. Filtering preserves that source hierarchy and the muted parent
  breadcrumbs; indentation is presentation only, excluded from search text.
  Every overlay that owns its own typed query — the project finder in all
  three scopes and the filterable
  result lists alike — draws that query on the first line under its title,
  and draws it whether or not anything has been typed: an empty query line
  reads a muted invitation such as `> type to filter`, so accepting rows
  stand on the same screen row before and after the first character. The
  query is never also carried in the title, which keeps the surface name, the
  counts, and the action hints. Whether the line is drawn is a property of
  the surface rather than of the text it happens to hold, so the snapshot
  states it as the overlay's input: a surface that owns no input, such as a
  completion showing its filter or the key-hint menu showing a pending
  stroke, draws only the text it has. The counts in a picker's header
  — how many candidates matched, out of how many are on hand, written
  `140/570 matched` — are paced rather than live: they change at most once a
  second, whether a background scan or the reader's own typing moved them,
  and nothing releases that interval early. A header says nothing about
  whether a scan is running, and an attached client's overlay header carries
  the same counts and the same silence: one paced state, published into a
  snapshot rather than drawn. Scanner and ranker progress arrives far faster
  than a header can be read, and the counts sit inside the title, so every
  digit they gain or lose also moves the words after them. The rows are paced
  on a shorter clock of their own: a ranked answer waits until the list under
  the reader is a quarter-second old, so typing does not turn the whole list
  over on every keystroke. Pacing holds an answer back from the reader, never from
  the reader's own keys — every picker key but a query edit reads the list
  and publishes the newest answer before it runs, and a header offers `Enter`
  only where publishing what is held would leave rows that can be opened — and both clocks come due
  without an event to carry them, so an event loop asks the editor how long
  it has to wait and comes back for them. Once a project/content finder
  query contains text, Space remains its term separator. The **project
  finder** is one picker with two Tab-switched modes over the same three source
  kinds. A finder also has a **scan scope**: the root it walks and whether it
  reads the ignore files it finds. The scope belongs to the picker rather than
  to one scan, because a mode switch and a content re-scan both restart the
  walk on the reader's behalf. Several keys open the same overlay over
  several scopes — the project's ignore-aware files, every file the project
  holds, every file under a typed path that need not be inside the workspace,
  and the ignore-aware files under the directory an explorer is showing — so a
  finder that is not the ordinary project one names its scope in the title
  rather than looking identical to the one that is. A scope is two facts, and
  the title carries whichever of them is not the ordinary one: `all files`
  says the ignore files were not consulted, and a path says the walk began
  somewhere other than the project root. So an unfiltered finder at the
  project root reads `all files`, an ignore-aware one below or outside it
  reads that root's path, and one that is both reads `all files in <path>`.
  Editor mode has no project root, so its finders always name the
  directory they cover — `<path>` or `all files in <path>` — because that
  directory follows the active file or explorer. **Name mode** merges files, open buffers, and terminal sessions by
  resource identity. **Content mode** merges file lines, authoritative
  in-memory buffer lines including pathless buffers, and decoded retained
  terminal rows. Matching characters are emphasized in the content detail
  column, including on the selected row and in attached-client snapshots. The
  preview column shows a content match as a numbered snippet around the
  matching row with the matched text highlighted, and does so for an open
  buffer or a terminal row exactly as for a file on disk. The frontend fits
  that snippet to the live preview height, keeping the match visible and
  filling the column where retained context permits. Up to 512 context lines
  travel with the preview, so resizing needs no fresh source read. The
  query and `Ctrl-t` preview preference survive the switch; modes are not
  separate overlays or separate stops in a picker cycle. Query text and its
  caret are immediate editor-owned state; filesystem discovery, file ranking,
  live-resource matching, result merging, and disk previews advance outside
  input handling and are tagged with the query revision. The previous rows stay
  visible while a new revision ranks — a query keystroke does not blank the
  list for the length of a round trip — but cannot be accepted, and an older
  result or preview never replaces the current revision. Content search keeps
  that promise across the re-scan its own corpus forces. A content scan
  collects the lines one query matches, so a query the entries on hand cannot
  answer is re-walked rather than re-ranked; that walk waits for the query to
  stop moving, so a burst of typing costs one of them rather than one per
  character, and until it runs the rows narrow in memory against what the
  last walk collected. The corpus a walk replaces is kept for one generation
  so the rows ranked against it stay readable — a row names the scan it
  belongs to and is read through that, never through the table that replaced
  it — and while the new walk is still running an answer with no rows is
  taken as not having found any yet rather than as the query having none.
  The flush a finished scan asks for is the exception: that one is the
  answer, empty or not. A file match is
  an index into one scan's entry table and is read only together with that
  scan, so a restarted scan retires the rows ranked against the table it
  replaced rather than resolving their indices in the new one. A live terminal
  is read on a slow interval rather than on each chunk its child writes: the
  finder is a list to be read, so it holds still while a build or a test run
  scrolls, and its rows are current as of the last interval rather than of the
  last write. A refresh reads only what the child has added since, so results
  already found stay put rather than being dropped and found again, and a
  resize counts as a change because narrowing rewrites every retained line the
  finder has read. In name mode a terminal contributes its title, command, and
  activity rather than its output, so a refresh that finds the item it already
  held changes nothing and is not ranked: writing alone does not move the
  list. No frame is drawn between a refresh dropping a terminal's
  rows and finding them again: that state is a hole rather than an answer. A
  content result from a terminal is numbered by its place in the child's whole
  output, which does not change as bounded history scrolls or is evicted,
  rather than by its retained row.
- **Context overlay** — temporary information or assistance tied to the source
  under the caret, such as hover documentation, completion, or a signature.
  It leaves the source pane active and declares its own bounds and dismissal
  or scrolling behavior.
- **Confirmation overlay** — a pending prepared operation that must be fully
  inspectable before it can be accepted. It names the accept and cancel actions
  and cancellation changes nothing. Ordinary decisions accept Enter. One
  exact-text input row is reserved for a destructive operation whose target
  lacks another durable reference, or for acknowledging that an in-place
  working-tree change will continue beneath a live terminal job; Enter accepts
  only when that row matches the target-specific acknowledgment it names.
- **Interaction-line prompt** — ownership of the interaction line for one
  short scalar value until Enter accepts or Escape cancels it.
- **Input overlay** — a bounded input surface used when editing a value needs
  choices, preview, or inline validation. It owns input until save or cancel,
  but is not a buffer.
- **Control** — a prompt, picker, action menu, confirmation, popup, pane
  preview, or the desktop window's own input: what the code calls a UI owner
  (`keymap::ui::Owner`). A control is not a mode. While it is open it reads
  keys from its **control table**, one of 38 built-in tables under
  `key-tables` that belong to the editor and inherit only each other; a
  table can serve several controls of one kind. User-facing text says
  control and control table, never UI owner.
- **Completing prompt** — an interaction-line prompt whose typed value is
  matched against the filesystem as it is edited, offering its rows in a
  bounded hint list above the line. The rows are a completion of the value
  being typed, not a choose-one request, so the prompt keeps the interaction
  line and Enter still accepts what was typed rather than what is selected.
  The palette's path arguments and the finder-path prompt behind `Space / p`
  are the two of these; both spell `~`, a relative path, and a trailing
  separator the same way, and both take `Tab` as accept. The hint list is
  assistance attached to the line it completes rather than a surface to look
  into: it is anchored to the bottom left of the editor area, sized to the
  rows it holds and to the width they need rather than to a share of the
  editor, and it carries no query line of its own, because the interaction
  line one row below it is the query. A row shows the entry's own name — the
  part completion would add — with the base already typed implied rather than
  repeated, and its detail column says only what the name does not: the
  resolved path appears where `~` or a relative prefix was expanded, and not
  where the typed spelling was already absolute. What the row shows is a
  rendering decision; the spelling `Tab` inserts does not change with it. The
  finder-path prompt is titled `Choose path for finder`, and the palette's
  variant serves every path-argument command by naming the one it is
  completing. A frontend tells this assistance from a choose-one overlay out
  of the snapshot alone, because it is published as its own overlay kind.

Runyte selects among these surfaces by task lifetime and interaction, not by
the renderer that is most convenient or by whether the content looks like
rows in a rectangle. Navigable results belong in buffers; immediate
choose-one requests belong in pickers; source-tied assistance belongs in
context overlays; pending operations belong in confirmations; and only short
scalar input belongs solely on the interaction line.

The **committed comparison** is a retained special buffer opened from a branch
or worktree row's `Tab d` action. It lists changed paths at two captured commits,
with current on the left and selected on the right. Wide panes show both paths
and a changes column; narrow panes combine paths, with renames shown as
`old → new`. Its rows retain typed file identities independently of the text.
The summary totals and per-file signed counts use `change_added` and
`change_removed`; paths and other labels retain their usual colors.
Patches and temporary paired splits read those same commits, and closing them
returns to the file list's selected row and scroll position. Explicit refresh
captures new tips. Committed patches and split sides have a separate binding
scope so their help and actions do not offer index mutations.

`Space g l` and `Space g f` are the reference pair. `Space g l` opens a
retained Git-log special buffer because commit history benefits from ordinary
browsing, search, and splits. `Space g f` opens a picker because fuzzy typing
resolves one immediate commit choice. Enter from either surface opens the same
retained commit-detail special buffer.

Modal result lists, choice overlays, action menus, and confirmations use the
effective leader (bare Space by default) as a symmetric dismissal key through
their existing cancellation paths. Exact-text confirmations keep the space bar
as literal input, because the durable path they ask for may contain one.
Interaction-line prompts are not overlays and retain ordinary space entry.

Native single-line input rejects control-containing literal text atomically.
The rejection preserves text, cursor and selected result. Feedback appears in
the existing overlay or completion guidance without removing confirmation
context; an interaction-line prompt with no overlay gets a small feedback panel
above the interaction line. Feedback never replaces the editable prompt text or
echoes the rejected value, and the next input clears it. Command and search
submission also rejects controls in prefilled values. Multiline buffer and
terminal input retain their literal-text behavior.

The `:plugins` surface is a manager for configured owners. Its filtered rows
retain disabled and failed entries; the selected row's preview reports lifecycle,
grants, work and diagnostics. Enter or Tab opens a finite lifecycle action list,
whose Back action returns to the manager's prior filter and selection. Refreshes
retain configured identity, while actions retain the generation they were opened
for and cannot silently target a replacement process.

Provider `:reload` uses the **Reload remote document** choice overlay when local
edits or an uncertain save need a decision. Its three rows are **Reload remote
text**, **Keep local edits and use remote baseline**, and **Cancel**, initially
selected. The overlay contains only decision metadata; the host retains the
prepared remote text. Physical Enter accepts the selected row. Dismissal or a
changed document, provider, pane, or attachment cancels without adopting it.
Clean provider documents accept a fresh reload without opening this overlay.

## Row selection

Every surface that draws a list of rows — picker overlay, pane-backed
filterable list, command palette, contextual action menu, completion — says
which row is selected the same way. The vocabulary is three separable
signals, and each one answers a different question.

- **Selection marker** — `▸ ` in the accent colour, in a two-column
  **selection gutter** at the start of the row. Every row of a
  marker-using list pays for the gutter whether or not it is selected, so a
  label never shifts sideways as the selection moves. It answers *which row*
  at a glance, and it survives a theme whose selection ground is low in
  contrast.
- **Selection ground** — the `selection` colour, run across the row from the
  gutter to the far edge of the surface, including the detail column and the
  empty space past the last character. It answers *how far the row reaches*.
  A row is one line: content too wide for the surface is truncated, never
  wrapped, so the ground always squares off a single rectangle. A row may
  declare one short trailing-detail column that stays pinned to the visible
  right edge while overlong identity text in its middle is clipped; the
  session manager's paired last-active age and terminal-output status are the
  reference use: both final semantic columns occupy the pinned run, so clipping
  identity columns cannot separate or hide either one.
- **Row emphasis** — the colours a row assigns to its own parts: the matched
  characters of a fuzzy query, the active parameter of a signature, a
  command's name in the theme's `command` colour against its muted
  category, an action's mnemonic label against its muted description. It answers *what about this
  row*, and the other two signals never repaint it. The selection therefore
  contributes a background and no foreground, so a row's columns still read
  as columns while it is selected.

Two consequences follow from the last point and are easy to get wrong.
Ratatui applies a list's highlight style over the finished row as a patch, so
any foreground set there silently erases emphasis underneath it; give the
highlight a background only. And a row dimmed for dormancy is exempt from
dimming while it is selected, which has to be written out where the row's
colours are chosen, because the selection ground no longer repaints it back
to legibility on its own.

The contextual action menu reads across four columns, padded to the widest
entry in the open menu so they line up down it: the mnemonic, one lower-case
word naming the action, the scope it acts on (`row` or `buffer`), and the
sentence explaining it. The mnemonic is the row label, drawn in the
foreground colour; the other three are the muted detail. Only the widths
follow the actions on offer. The scope column is drawn even where every
action in a menu shares one scope, because the four columns have to mean the
same thing in every view that opens the menu. And because a truncated column
has stopped lining up with anything, the menu takes the width its widest row
needs rather than a fixed share of the editor area.

Caret-anchored context overlays — completion, signature, hover — are the one
deliberate exception, and they omit only the marker. They are narrow by
design and sit against the source text they describe, where two borrowed
columns cost more than the marker adds; the selection ground alone says which
candidate is selected.

## Command discovery

The `:` palette is a contextual list: it offers only the commands that can
run in the active view, and a command that cannot is absent rather than
dimmed. One rule covers every restriction — platform, mode, frontend, the
service capability a command needs, and the target its view must supply
(`CommandContext`, evaluated from the active pane's content, so a pane
showing a terminal or native media has no text document). A palette row
therefore never carries an availability clause, and the row's detail names
other spellings only when the command has some.

Explicit invocation is separate from discovery. Every registered name and
alias still resolves; Enter on one the palette leaves out closes the palette,
echoes the reason as command feedback in the interaction line, and changes no
other editor state. The palette is closed because, with the row absent, nothing
on screen could otherwise say why Enter did nothing. Argument rows — path hints and plugin IDs — follow the same
availability as the command they complete. A palette selection belongs to
the command chosen rather than to its row: when rows shift while the palette
is open the selection follows that command, and if it has gone, completion
refuses instead of taking the row's new occupant.

Key hints and help keep their own presentation, dimming by capability with a
reason, and the manual still documents the full registry. A key hint has 44
cells. It shows the action's registry description, or the shorter wording in
`src/command/descriptor/hints.rs` where the description does not fit. An
unavailable action keeps its wording and adds the reason after ` · `, in full or
shortened, as in `Open the changed-file list · no Git`. Every action in the
preset's menus needs a wording that fits beside its reason; an action without
one shows its capitalized name.

## Key legend

A filterable list may carry a **key legend**: one or more dimmed lines of
`key label` entries separated by ` · `, pinned to the bottom of the overlay
below the rows and the preview, and set apart from them by one blank line.
The legend is where a list names every key beyond the ones needed to use it
at all; the title keeps only those, as `Enter <verb> · Tab actions · Esc close`.
The session manager is the first list with a legend.

- **Registry-backed.** The list's own keys are `Mode::List` bindings in the
  keymap registry: the generic list keys in the global scope, and a list's
  chords in a scope of its own (`BindingScope::SessionManager`) that inherits
  the generic keys rather than the editor's. Dispatch and the legend both
  read them there, so the legend cannot name a key the list does not answer.
  Printable filter text and the empty-filter session digits are the list's
  fixed grammar, not bindings; the other list keys, Enter included, are
  entries of `list` or `session-manager` and may be sequences of up to four
  keys.
- **Current state only.** An entry appears only while its key acts: `Delete
  clear filter` only while there is a filter, `1-9 attach` only while the
  filter is empty in a persistent editor, `Ctrl-t preview` only on a list with
  a preview, and a chord whose command is unavailable (a persistent-session
  chord in an ide-mode editor, Git worktrees outside a repository) not at all.
- **One spelling per command.** Each command is named by its primary
  binding; the arrow and paging keys that reach the same moves are platform
  spellings and are left out. Paired commands share an entry:
  `Ctrl-n/Ctrl-p move`, `Ctrl-d/Ctrl-u page`, `Home/End first/last`.
- **Rows first.** When the overlay is too short for its rows and the legend,
  the blank line goes first and then the whole legend, before any row is
  hidden. The legend never scrolls the list.

## Notifications

A **notification** is retained feedback that should remain inspectable after
the action or service event that created it. Runyte assigns `ERROR`, `WARNING`,
or `INFO` severity at the producer boundary. Assigning a severity does not by
itself mean a successful operation should create a notification; silent
successes and routine polling remain silent.

Severity describes the condition behind the feedback, independently of
whether the requested action completed:

- `INFO` means Runyte and its dependencies are operating normally. It includes
  expected context refusals, unavailable actions, and empty results such as a
  search pattern that was not found.
- `WARNING` means an action was refused to protect data or preserve a
  consistency boundary, or it completed with a condition that needs review.
  A read-only save and a save refused because the file changed on disk are the
  reference cases.
- `ERROR` means Runyte or an external dependency failed to perform work it was
  expected to perform. Failed Git commands, host operations, file I/O, and
  language-server protocol failures are the reference cases.

An interaction-line outcome may therefore say `failed` while its retained
notification is `INFO`: the former describes the requested action, while the
latter describes system health and urgency.

Notifications enter the workspace-lifetime **notification center** without
stealing focus. `:notifications` and `:not` project the complete retained
history into the single read-only `[notifications]` buffer. The global status
line shows unacknowledged counts; opening the buffer acknowledges the entries
then retained. The center belongs to editor state, so a persistent session
host retains it across TUI detach/reattach, but it is never written to disk.
The configured history limit bounds entries; independent 1 MiB per-entry and
8 MiB per-workspace payload limits bound memory. Truncation is explicit in the
retained text. A notification buffer is materialized only while one is open.

A persistent host retains one `WARNING` from source `Session`, titled `Client
connection lost`, for each interactive attachment that ends without being asked
to. Ending on purpose is the recorded exception, so an unrecognised path errs
towards a notice: an explicit detach, a quit, a delivered session switch and a
wait-owned client whose wait has finished stay quiet, as do control clients. A
switch counts as delivered only once its connection has finished writing the
handoff, not when the reply is queued. The decision belongs to `workspace::departure` and is made once, at the connection's
final event, so a failure and the closure that follows it cannot both report.
Its reason comes from the closed `TransportFailureCause` set rather than from
error text; without one the notice says the cause is unknown, because a closed
connection does not distinguish a crash from a killed or hung-up client.

## Diagnostic log

A **diagnostic log** is the durable local file the process that owns `App`
writes lifecycle records to. It is a fourth surface beside the interaction
line, the notification center, and the service-health report, and it answers a
different question from all three: what happened, in order, including after the
process that saw it is gone. It is neither a notification surface nor an audit
trail, and an actionable failure still reaches the person through the ordinary
surfaces whether or not a record was written.

Ownership follows editor-state ownership. An ide-mode editor owns
`standalone-<pid>.log`; a persistent host owns `host.log`. Both sit beneath the
resolved runtime workspace state root, normally `.runyte/`, never under
Git-tracked context. Editor mode has no state root and keeps no log
unless it was started with an explicit `--log PATH`. A client never appends to a host's file and never forwards
records over the local protocol.

`:log-open` projects the owning process's file into the single read-only
`[log]` buffer, following the generated-page vocabulary above: it is an
ordinary buffer with normal movement, selection, search, splits, jump history,
and buffer management, and it uses the global binding scope because it has no
row actions of its own. It is a point-in-time projection, re-read by running
the command again rather than refreshed in place, and it opens the log of the
process that holds the workspace — in mux mode, the host's.

The `log` row of the service-health report names the owner role, the active
level, the resolved path, and any logger initialization or write failure. In
mux mode those are host facts, so a newly attached client sees how the
process holding its workspace is actually logging rather than the flags its own
launch carried.

## Workspace LSP permission

The first-open LSP permission question is a **choice overlay** whose column
header names the canonical workspace root. Its preview explains that language
servers may execute project code, the scope of permission, and how to change
the decision later. Choice explanations use a bold heading and short paragraphs
with the same inset from the divider, wrapping to at most 72 cells. It reuses
the shared choice rows, selection marker, preview, and dismissal behavior.
`:lsp-trust` opens the same surface later.
The persistent host owns both the decision and overlay; attached clients
render its existing semantic snapshot. This permission governs language
servers and does not claim to sandbox all workspace features.
Unavailable permission storage replaces the remembered choices with **Keep
LSP disabled for now** and **Allow LSP once**. Storage errors appear in the
overlay message with their full details in the preview. A failed save keeps
the overlay open with these temporary choices; the initial selection returns
to the temporary refusal. That refusal does not change a remembered decision.

## Session strip and Navigator

The **session manager** is titled `Sessions · Enter open · Tab actions · Esc
close` and carries a key legend. Its Tab menu lists the selected row's actions
first and then, under a non-selectable **Manager** heading, the manager-wide
**Open directory…**, **Open destinations** (running rows only), and **Git
worktrees**, each with its chord as a pinned trailing column. An entry whose
command is unavailable is drawn unavailable with the reason and refuses
without closing the manager; a chord refuses the same way.

The **session manager** keeps each displayed row's identity across catalog
polls, previews, action menus, and rename or number prompts. Separate live
publications for one project remain separate rows even when their visible path
and workspace ID match. A pending menu confirmation or prompt for a replaced
publication refuses and asks the user to choose again; its path or name cannot
redirect the action. Unix and stopped rows retain project identity. The Windows
manager reads rows from its owned native service. In a persistent editor, Enter
or Tab > Open visits a selected compatible running publication or starts the
selected stopped row through its exact identity. An ide-mode editor retains a
control-only manager. If refresh loses
the selected publication key, the manager requires explicit row movement before
another action. The menu also offers Rename, Renumber, Close, and confirmed
Force close for compatible running rows, only Force close for incompatible
running rows, or Rename and Forget for stopped rows. Global `:session-clean`
is distinct from selected-row actions. The manager marks the exact current
publication and accepts digits for numbered running rows while its filter is
empty. Explorer `Tab s`, the manager
directory chooser, a terminal's validated reported directory, and Git worktree
open/create visit or start an exact directory's session through the native
handoff. The chooser's recent-root rows are the exception: each is frozen from
one catalog row when the chooser opens and opens that row's exact identity,
like the manager, never its path or cached name. Direct `-a`
attachment uses the host's exact publication. The Windows strip uses the bound
host's exact publication for current emphasis and click comparison, keeping
same-project publications distinct. It observes the native catalog asynchronously
on attachment and while the editor is active.

The **session strip** is one optional global row above the editor area; panes
and overlays remain inside the editor area and the two bottom global lines
retain their roles. `workspace.session_strip` is `auto`, `always`, or `hidden`;
zen hides it. Entries are running persistent-session identities in manager
order, with optional number, stable name, current emphasis and a trailing
`…N` count of omitted entries, which elides rather than adds so that it stays
distinct from an entry's own `+` marker. Unnumbered hosts remain eligible.
Left-clicking a visible entry switches to its running persistent session; the
current entry, unused space, and overflow count are inert. Prompts and overlays
retain input ownership. Labels and hit bounds share one cell layout, and the
prepared frame retains the target identity so refreshed rows cannot redirect
a click.
Unread and bell attention follow terminal viewing acknowledgments; unknown
health does not mean stopped.
Every entry renders exactly one state marker, keeping entry widths stable
across state changes: `?` for unknown health before `!` for a bell before `+`
for unread output before `·` for a quiet session.
Attachment requests a fresh asynchronous observation instead of waiting for
the host's retained polling deadline. Cached rows remain while it runs, and
an older in-flight observation cannot replace them after reattachment.

The **Navigator** is a picker overlay titled `Navigator`, described as `Open
buffers and terminals`, with workspace/session context. It holds only already
open resource identities, including scratch and retained special buffers and
running terminals. Its opening recent-activation order remains stable until
closed. Terminal output does not reorder it, and the picker does not extend
special-buffer lifetime. The buffer list (`Space b b`) and the terminal list
(`Space t t`, which also holds exited terminals retained with
`editor.auto_close_terminal: false`) are the same list over a
narrower scope. All three draw `*` for a destination a docked pane shows, or
`f` for one held only by floating panes (shown or hidden), a TYPE
cell coloured by kind from the `destination_*` theme keys, a NAME that is
shortened in the middle when too long, and a pinned STATE run holding `[+]`,
`[STALE]`, `[RO]`, `exited`, `unread` and `bell`; they carry a key legend and
open with the preview shown. Rendered Markdown pages use `[rendered]` as TYPE
and put the source name in NAME. A running terminal's number appears in its
pane title as `[terminal #<number>]`; an exited terminal holds no number and
its title reads `[terminal] <name>`. The number is the lowest one no running
terminal holds, so it is a label for what runs now, while panes, handoffs,
plugins and approvals keep the terminal's never-reused `TerminalId`.

Terminal previews in the Navigator, terminal list and name-mode Finder read
the selected terminal's current styled screen at frame time, independently of
pane review or scroll position. They never focus, resize or mark the terminal
viewed. Output updates the preview without reordering the list. Content-mode
Finder previews remain static numbered match snippets. By default, exited
terminals and their output are forgotten. With `editor.auto_close_terminal:
false`, future exited terminals retain their final screen in the terminal list
and name-mode Finder. Changing the setting does not discard already retained
terminal sessions.

Enter focuses an already-visible destination, preferring the active pane then
the most recently activated pane. Otherwise it uses the active pane. A Tab
**Bring into active pane** action is explicit; one PTY never gains two views.
A resource that closes while selected cannot redirect a pending Enter to a
replacement row. The session manager's selected-host inventory is a separate
navigable choose-one surface with enter/back interaction and explicit loading,
stopped, unsupported and failed states, rather than actions inside a preview.

## Syntax readiness

A document pane displays its authoritative editable text as soon as loading
finishes. Initial syntax completion contributes colours and command availability
without resetting the selection, viewport, wrapping, or undo history. Pending
syntax uses the ordinary text rendering path and introduces no loading overlay.
`Space x` and `mm` remain discoverable but dimmed until a current tree is present;
hints and an explicitly typed command distinguish `Syntax is still parsing` from
an unsupported language or failed parse, while the palette leaves the outline
out until it can run. Routine completion is silent. Language-service health
reports pending work or failure through the existing service-health surface.

## Plugins

Plugin commands use the colon palette and the existing keymap help and hints.
A second leading colon changes the same palette to **Plugin commands** and
filters out built-ins. Registered unique aliases display as `::name`; full
`:plugin.<id>.<command>` spellings remain available, including for commands whose
alias is absent or ambiguous. Completion preserves typed arguments, and removing
the second colon returns to the ordinary palette. Help, hints and argument prompts
prefer the active alias from the same runtime registry.
Both palettes leave out a runtime command its own invocation preflight would
refuse, so `:` and `::` share one applicability rule.
They introduce no new pane content or overlay. Acceptance and completion use
the interaction line; stale, closed and read-only results produce protective
warning notifications, process/protocol failures produce errors, and explicit
plugin stop is informational. Captured buffer targets never change focus when
results arrive. Generated help remains a snapshot of the view where it was
opened; reopening it uses the current registered bindings.

## Application views

Native application models materialize as retained read-only special
buffers. Their stable row identities are separate from text offsets; publication
preserves each pane's selection endpoints and viewport by identity. Application
views retain ordinary buffer navigation and management. Filtering is an explicit
registered action, while Tab opens a transient action picker from runtime command
metadata. Stable `runyte-1` feature `view-row-actions` allows each row to
replace the view-wide action restriction. The Tab picker uses the intersection
for selected data rows; header-only selections use the model-wide restriction.
The picker remains an overlay over the same buffer, not a separate navigation
level. Clean hidden views share normal special-buffer eviction; visible views
remain retained. Plugin stop preserves readable content labelled unavailable.

Plugin action pickers may contain **section headings**, non-selectable semantic
rows grouping their actions. Filtering removes empty sections; selection indexes
actions, while frontend snapshots include headings as presentation rows.
**View metadata** is an ordered set of explicitly labelled facts above a plugin
view's content, without actionable data-row identities. A **complete plugin
document** is one bounded read-only buffer; internal transfer chunks are not
user-visible pages or search/copy boundaries.

Application filesystem plans use the existing native filesystem confirmation.
Showing a plan requires a current foreground invocation and no competing input
surface. Detach, owner stop and source-buffer closure cancel the confirmation.
Acceptance applies the reviewed plan through ordinary filesystem reconciliation;
application plans preserve unsaved directory projections, including the active
explorer. Cancellation is delivered to the owner as a lifecycle event.

Application input reuses native input overlays, sized to their content with an
80-column preferred width. They center within the active pane when it has room,
otherwise within the editor area, and shrink to fit. A single text prompt shows
only its editing line and Enter/Escape hints; its label is not repeated as a list
row. Forms show labelled fields and a current editing line, with Tab/Shift-Tab or
arrows moving between fields. Choice hints appear only for a selected choice or
boolean field.
Secret fields are masked before snapshot production. Plugin text and secret
fields reject control characters and over-limit insertions atomically. Feedback
distinguishes controls, byte limits, character limits, and submission constraints
without echoing rejected input. Successful edits and field navigation clear the
feedback; submission checks the current values again.
Application pickers display filterable candidate rows using the shared matcher.
Negotiated local-path fields show path completion candidates in the same input
overlay while typing. Up/Down chooses a candidate and Tab inserts its literal
path; Shift-Tab returns to the previous form field. Enter retains form submission
and validation, while Escape cancels. Completion never opens or submits a file.
Opening competing native input cancels the application surface, as do detach and
owner/source closure.
Cancelled callbacks cannot reopen presentation without another foreground command.

## Agent context confirmations

`:mcp [identity]` opens **MCP permissions** for one identity and workspace;
`:context-access` remains an alias. It shows grant lifetime, connected reader
count and the most recent request metadata, with Reject selected. No-argument
opening prefers an existing grant; `n` cycles known identities without applying
pending choices. Two permission keys use plain-language labels: `1` **Read**
(buffers, terminals and history, the agent channel) and `2` **Write** (edit
buffers, type in terminals, press Enter). Nothing is preselected for an
undecided identity; turning Write on turns Read on, and turning Read off turns
Write off. Remember key `r` reflects the active grant; `x` revokes, the review
motions below scroll, Tab chooses, and Enter applies **Apply permissions**. Esc
closes without applying. These are local overlay keys.

The grant review is a scrolling native confirmation. Up/Down and Tab/Shift-Tab
always choose. The active Normal-mode registry supplies full-page, half-page and
file-boundary motions (Ctrl-b/f, Ctrl-u/d, gg/ge by default), with Home/End
aliases; pointer input neither scrolls nor approves. Every line must be
acknowledged from an actually displayed frontend frame before a fresh physical
action can apply, and a jump does not acknowledge the lines it passes. While
Apply is chosen before then, the overlay names the first unread line. Prepared
or dropped frames do not count, and once a frame for a new editor area has been
prepared, frames laid out for the earlier area stop counting. Key hints stay
hidden while a review is open so nothing covers a line being counted. Known
limitation: a frontend reports which frame it presented but not the size it
painted it at, so a frame prepared before a shrink, painted clipped and
acknowledged before the next frame is prepared still counts its lines. Closing
that needs the bundled protocol to carry the painted size. The bundled protocol
53 carries the frontend's presented frame with physical input. Repeats, macros,
pointer input, paste and semantic commands cannot approve. The overlay consumes
Enter.

There is no confirmation for what an agent with Write types: the grant is the
approval. A terminal where an agent's Enter waits out its delay adds
`[Enter pending]` to its title after `[N unread]` and before `[exited]`; like the
unread marker it is presentation, never part of the MCP `title`.

## Agent channel page

`:agent-channel` opens `[agent channel]`, a generated read-only page of the
workspace host's agent channel: a header, the participants with their nickname,
provider, task, terminal label, location, MCP identity, client and UUID, then
the newest 200 entries with local times, direct messages marked as such and the
person able to read them all. The host re-renders the open page whenever the
channel changes; nothing on it is editable or selects an action. A terminal pane
whose verified, connected participant has unread messages adds `[N unread]` to
its title after its other markers except `[Enter pending]`, and before
`[exited]`. The marker is
presentation: the MCP `title` of a terminal never includes it.

## Commit network

`[git network]` is a retained read-only special buffer, opened with `Space g n`.
Its header identifies the captured scope and graph page. Each commit occupies
one row with a six-character hash, grapheme-aware initials, rectangular ASCII
paths, a branch label, captured refs, and subject. Branch labels share the
commit path's color. HEAD keeps its separate emphasis. Rows never wrap.

`*` marks a commit and `+` marks a parent connection. Horizontal `-` segments
cross unrelated vertical `|` paths without joining; vertical strokes keep their
path colors. Horizontal segments use the destination path's color, with the
nearest endpoint supplying the color of shared segments. Four repeating theme
roles color paths independently of column number. Surviving paths never shift
columns; completed paths leave reusable holes.

Branch names are captured-tip labels propagated along first-parent paths, not
historical branch ownership. Symbolic HEAD is preferred over local branches,
then cached remote branches; tags do not name paths. Shared history keeps the
existing destination path's name and color. Unknown path names fall back to
`[in dev]` for membership in one local branch or `[in dev, ...]` for several.
Prefer the current local branch if it contains the commit, otherwise the branch
with the newest tip committer timestamp, breaking ties by branch name. Remote
branches and tags do not count toward containment. If neither a path name nor
local containment is known, display `[?]`. Containment uses a separate bounded
capture of local branches regardless of graph scope; incomplete evidence does
not invent names or uniqueness. Names, membership, geometry, and colors survive
page continuation and cached replay.

Every row after the header names a commit, and Enter opens full detail using its
full object ID even when six-character hashes collide. Closing detail restores
the original page, selection, and viewport. Refresh preserves the selected OID;
page activation follows the new caret, while redraws preserve viewport positions.
Tab actions select all cached refs, HEAD, or an exact captured ref. ASCII is the
only graph rendering; no glyph toggle is registered.

The graph retains 200 commits per page, at most 50 pages and 16 lanes. Existing
parent paths still connect at lane capacity; omitted new parents are identified
by abbreviated IDs in overflow notes. Unplaced commits, shallow boundaries,
stale generations, and graph limits remain explicit. Work runs on demand rather
than on an idle timer.

Commit detail shared by the log and network displays `Author-time:` as
`YYYY-MM-DD HH:MM` in the commit author's original timezone.

Private bundled-client protocol version 70 adds the text-role values `GitHash`,
`GitHead`, `GitLane0`, `GitLane1`, `GitLane2` and `GitLane3`. These carry muted
hashes, emphasized HEAD labels and the four repeating lane theme roles; graph
geometry remains ordinary text. The public plugin contract is unchanged.


Native Git merge reviews are management overlays rather than buffers. Their
semantic `GitMergeReview` layout has a scrollable body, optional exact-branch
acknowledgment input, and a pinned Approve/Cancel or Back/Cancel footer. Initial
focus is Cancel; details retain the root selection and scroll and have no
approval authority. Small terminals stack the footer actions when needed.
`GitConflictFile` and `GitConflictMarkdown` are ordinary document contexts,
with only contextual Tab actions added; the latter retains Markdown commands.
The private bundled-client protocol version 71 adds this overlay kind/layout.

Relative line numbers (`editor.relative_line_numbers`, off by default) show
document-line distances from each pane's primary cursor. Its own line retains
the absolute number; wrapped continuations retain arrows and folded document
lines count toward distances. `editor.line_numbers` still controls gutter
number visibility. Private bundled-client protocol version 73 carries the
per-pane document-row origin, including when the cursor is outside the viewport.

## Experimental native frontend

The optional GPUI window renders the same Runyte screen as a grid of logical
pixel cells. A **media projection** is a read-only generated buffer with an
explicit source path separate from its text save identity. Titles identify
PDF documents with `[pdf]` and images with `[image]`. Overlays and key hints
remain above the media surface; image placeholder text is not a user-facing
page, and opening a hint does not enter a PDF's page buffer.

A **PDF page buffer** is the document's read-only list of pages, one logical
row per page. Escape from a displayed PDF page enters the page buffer at its
current page. Ordinary buffer cursor motions, counts and search choose a row;
Enter displays that page. This is a buffer, not a filterable picker overlay.
Escape from the page buffer opens the source directory with the PDF selected.
Images have no page buffer: Escape opens their source directory directly.
Escape dismisses an existing overlay or pending sequence and clears an active
media selection before performing these navigation transitions. `Space e`
opens the source directory directly and focuses its file for both media types.

Native media zoom, pan and pixel/text selection are pane-local presentation
state. Extracted PDF text selection and image-region selection do not change
the page buffer's rows or the underlying read-only file.
Animated GIF/WebP playback is also pane-local: a region selection freezes its
displayed frame for copying, and clearing that selection resumes playback.

The native media surface owns pixel selection and clipboard actions; its scoped
overrides are intentional and validated alongside other owned input surfaces.
Ordinary text-buffer scopes still cannot shadow global keys. The PDF page buffer
uses ordinary text navigation and a contextual Enter action to display a page.

## Native media across frontend attachments

Image and PDF projections remain host-owned read-only buffers. Pane snapshots
carry their local path, selected page, page count, and whether the pane displays
the PDF page buffer. The window decodes and composites media locally. Terminal
clients preserve `[image]` / `[pdf]` titles and display
`MEDIA UNSUPPORTED IN THE TERMINAL MODE` in a media surface's body; the PDF page
buffer remains ordinary selectable text. The attached frontend declares its
media capability at the handshake, which controls subsequent binary opening.

Native window font size is `editor.font_size` in the settings page, measured
in logical pixels (8–48, default 15). Saving it selects the next window's
starting size. Ctrl-plus/minus changes only the current window; cell drawing,
mouse coordinates, media bounds, IME caret bounds, and PTY geometry use the
same scaled metrics. Contextual help appends the reserved window controls
from `keymap::native_window`.


The **document preview** is a native frontend surface over a pane's
source buffer, not a rendered-page buffer or a browser pane. A bounded capture
contains selected text or the entire current buffer. Engine types, raster,
scroll and document-text selection belong to the native frontend and its helper.
The source buffer keeps its editing state. See the
[preview lifecycle](../../crates/runyte-preview/README.md).

## Focus fading

Focus fading is presentation-only blending of pane-body foreground, background,
and underline colors toward the pane ground. Active buffer panes use distance
in display rows from the primary caret. Active terminal panes retain full opacity
regardless of cursor visibility, cursor position, or review mode. Inactive buffer
and terminal panes use uniform opacity. Chrome and overlays are unaffected.
Native color-emoji bitmaps bypass these
style colors and do not fade; this is a documented limitation.
Private bundled protocol version 98 carries optional focus tuning in the editor
snapshot. A change requires a full frame; existing pane/cursor updates continue
to carry the current anchor. The toggle remains in the workspace host across
frontend detach/attach but is not saved across host restarts.

### List close confirmation

`list-close-target` captures a buffer, terminal, or persistent-session identity.
Its choice overlay uses the existing action-list presentation and the
`list-close` UI owner. Cancel is initially selected. Dirty buffers offer Save and
close or Discard changes and close; clean buffers offer Close buffer. Terminal
and persistent-session choices say Stop terminal and Stop persistent session.
The message names the captured resource and consequences. Remapped selection,
acceptance and cancellation keys are rendered from the same UI registry.

Action discovery uses the shared **Actions** picker with an **inspect** primary
action and a **Current buffer type and mode** filter. Selecting a row opens the
read-only `[key discovery]` buffer; it does not execute the action. Describe key
uses a cancellable input capture and opens that same generated buffer. Opening
the result leaves directory-tree input focus. Details are bounded projections
of the captured keymap; omitted bindings are counted explicitly.

The status line's editing-mode label comes from the effective mode's
`display-name` property, defaulting to its mode name. The bundled preset keeps
`NOR`, `SEL`, `INS` and `REP`. Private bundled protocol version 100 carries this
resolved label alongside the retained editing-role styling value, so attached
terminal and desktop frontends use the same label.

## Arrangements and the agent review

An **arrangement** is a set of panes with its split layout, floating panes,
focus, mode, maximized pane and directory-tree visibility. There are two: the
**person's arrangement** and the **agent review**. One is visible and the other
is **parked**. A parked arrangement keeps all of its panes; an edit still moves
their selections, and a program that ends still leaves them. Pane lists, pane
counts, `pane-only`, `pane-close` and the pane markers in the open list use the
visible arrangement only. Clients and agents are told about its panes only.

A terminal can have one pane in each arrangement. Its size is that of the pane
in the visible arrangement, and going from one to the other resizes it once.
The **terminal area** is the review's pane below the diff. It shows the terminal
the review was opened from, and it closes when that program ends.
`agent-review-terminal` shows another one there, and
`agent-review-hide-terminal` hides the area or shows it again.

The **comparison** of a review is what its changes tree compares, chosen with
`agent-review-compare`: **Uncommitted** (`HEAD` and the working tree, the
default), **Staged** (`HEAD` and the index), **Since a branch** (the merge base
of `HEAD` and that branch, and the working tree), **One commit** (its first
parent and the commit) or **Since a snapshot** (the snapshot and the working
tree). Each has an **old side** and a **new side**. The title of the tree
names it: `[changes: uncommitted]`, `[changes: staged]`,
`[changes: since main]`, `[changes: commit 1a2b3c4]`,
`[changes: since snapshot 3 (14:32)]`. A comparison that Git can't make is
**refused** with the reason, and the current one stays.

The **reviewed worktree** is the worktree whose changes a review reads: the
one of the project, or another worktree of the same repository chosen with
`agent-review-worktree` or, in the worktree list, `git-review-worktree`. The
tree, the hunks, the diff, the comparison and the snapshots are of the reviewed
worktree. The title names another worktree by the last part of its path:
`[changes: diff-trailing · since main]`. The project's Git state is always that
of its own worktree.

A **snapshot** is the working tree as it was when the person ran
`agent-review-snapshot`: every tracked file as it was on disk, and the
untracked files that Git doesn't ignore. It is a tree object that no reference
names, so Git's garbage collection removes it in time. A snapshot is named by
its **number**, which counts the snapshots of the repository in the session,
across its worktrees,
and the time it was taken: `snapshot 3`, `Since snapshot 3 (14:32)`. Untracked
files that it doesn't hold are **left out**, and the notice of the snapshot
counts them. The session **remembers** a snapshot while it offers it as a
comparison, and **forgets** it after a week, when five newer ones of the same
worktree exist, or in another repository. A snapshot whose objects Git has removed is **gone**: the
tree then compares uncommitted changes again.

The **diff area** shows the diff of one file, side by side or unified, or a
short text in its place. The old side is an object read from Git. The new side
of a comparison with the working tree is a **disk projection**: a read-only
copy that follows the file, where an ordinary buffer would keep its text and be
marked `[STALE]`. Its title is `[on disk path]`. The new side of the other
comparisons is an object read from Git too, titled `[staged path]` or with the
short id of the commit, and no file is watched for it. The old side of a
comparison with a snapshot is titled `[snapshot 3 path]`. A diff has at most
three buffers, which are used again for the next file. An update waits while
text is selected in the diff, and the title then ends in `[changed]`. The diff
**ends** when something else is shown in one of its panes, and the next one
opens in that pane.

The **changes tree** is the sidebar of the review. A file in it can be
**expanded** like a directory, and then lists its hunks below itself. A **hunk
row** has the number of the hunk's first changed line in the new text, the
**enclosing name** (the innermost declaration or heading of the outline around
that line, where the language is known) and the added and removed lines. The
hunks are those of the diff: the same two texts, the same alignment and the
same three unchanged lines around a change. A **note row** stands in place of
hunks: `reading…` until they arrive, `no changed lines`, or a short reason
such as `binary file`. A hunk is **recognized** after an update by its changed
lines, and otherwise the nearest one takes its place. Hunk rows and note rows
are rows of the sidebar like any other for the selection, the search and jump
labels, and they carry the path of their file.

The **feedback buffer** is the one editable text of a session that is pasted
into a terminal. `agent-feedback` adds an **entry** to it: a line with the path,
the line numbers and the **source label** (`working tree`, `staged`,
`commit <short id>`, `snapshot <number>`, `unsaved`, or both sides, such as
`commit <short id> → working tree`, for rows of a unified diff),
the quoted lines in a code fence, and an empty line for the comment. It is no
file and no scratch buffer: it starts from no text, shows `[+]` while it holds
any, never counts as unsaved work, and is put away, not closed, by `:q`. In the
review it is shown in the terminal area, over the terminal there. Elsewhere it
opens in a split. `agent-feedback-show` shows it there without adding an entry,
and in the buffer itself **puts it away**: the pane shows the terminal it
covered again, a split or a terminal area that was made for the buffer closes,
and any other pane jumps back to what it showed before. The text stays.

The **recipient** is the terminal `agent-feedback-send` pastes into: the one
the terminal area shows or has under the feedback buffer, else the
**remembered recipient**, which is the terminal that last received feedback
and whose program still runs. The title is `[feedback] → #2 claude` with the
recipient's number and name, or `[feedback] → sending asks which terminal`
when a list of the running terminals will be shown. Sending never presses
Enter.

## Floating panes

A **docked pane** belongs to the split layout. A **floating pane** has an
independent rectangle above that layout, retains content and geometry while
hidden, and always has a full frame regardless of compact style. Floating is
placement, not a buffer type or terminal-session identity. The Navigator and
terminal list offer **Float**; explicit **Bring into active pane** moves a
terminal without creating another PTY view. Native dialogs remain above panes.

Pane snapshots are ordered back-to-front, with docked panes first and visible
floats afterwards. Pointer ownership is determined by the topmost whole pane
rectangle, including its frame. Native media and document previews follow the
same order and do not capture input through covering text panes.
Private bundled protocol 101 requires floating-aware composition; the public
plugin contract is unchanged. The host retains placement across frontend
attachments, but cancelled geometry drafts do not survive attachment changes.
