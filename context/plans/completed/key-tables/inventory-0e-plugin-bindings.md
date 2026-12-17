<!-- SPDX-License-Identifier: MPL-2.0 -->
### Stage 0e inventory: plugin bindings

Read at `dev` 03464cc3. Each statement is marked **[read]** when it was
verified in the source or tests, and **[assumed]** when it was inferred and not
checked.

#### 1. How `plugins[].bindings` works today

**Parsing.** `plugins` is `Vec<plugin::PluginConfig>` in `src/config.rs`. The
field is `bindings: BTreeMap<String, String>` in `src/plugin/boundary.rs`
(`PluginConfig`, `deny_unknown_fields`): local command name to one key
sequence. There is no list form, no per-mode form and no per-view form; one
command has at most one key sequence. **[read]**

- Configuration admission (`valid_config` in
  `src/workspace/host/plugin_manager.rs`) checks only that there are at most
  `MAX_COMMANDS` (64) entries. Key spellings are not parsed at load. **[read]**
- The keys are parsed at registration (`register_plugin_application` in
  `src/workspace/host/plugins.rs`) with `KeySequence::parse`, at most eight
  keys. A parse error, an over-long sequence, or an entry naming a command the
  plugin did not register (`binding refers to unregistered plugin command`)
  refuses the whole registration. **[read]**
- A changed plugin entry, including only its `bindings`, restarts that plugin on
  `:config-reload`, because the manager compares the whole `PluginConfig`
  (`reconcile_plugin_configuration`, `record.configured == *config`). **[read]**

**Which key a command gets.** One expression in `register_plugin_application`
chooses, in order: the `plugins[].bindings` entry; else the command's
negotiated `default_binding`; else `Enter` if the command is `primary`; else
none. So an explicit entry replaces both the default and the primary `Enter`.
`default_binding` requires the negotiated `view-default-bindings` feature and
`context: view`, at most 128 bytes and eight keys. **[read]**

**Modes and buffer types.** `App::plugin_keymaps` (`src/app/plugin_workflows.rs`)
makes one `Binding` per bound command with modes `[Normal, Select]` and target
`BindingTarget::Plugin(runtime id)`. **[read]**

- A command with `context: view` gets `BindingScope::Plugin(owner)`, where
  `owner` is the runtime instance number from `next_plugin_owner`, not the
  configured ID. `named::plugin_bindings` (`src/keymap/named.rs`) synthesizes
  child modes `plugin-<owner>-normal` and `plugin-<owner>-select`, each
  inheriting the Normal or Select role mode of the `text` buffer type, and puts
  the view keys there. Their names are recorded in `Tables::plugin_modes`. A
  person's mode with such a name makes registration fail
  (`plugin mode name … is reserved`). **[read]**
- Any other command is copied into the Normal and Select role mode of every
  buffer type except merge review and the session manager. **[read]**
- A preset without Select skips the missing role (decision 67,
  `context/reference/plugin-compatibility.md`). **[read]**
- The active scope is `BindingScope::Plugin(owner)` only while the active
  buffer is a view that a live instance still owns (`key_binding_scope` in
  `src/app/presentation.rs`). A stopped plugin's view falls back to the `text`
  scope. **[read]**

**Validation.** `Keymap::with_plugin_bindings` (`src/keymap.rs`) and
`named::plugin_bindings` refuse:

- a first key `1`–`9` with no modifier, or a later key that the grammar-prefix
  control owns (counts and cancellation);
- a key or prefix that collides with any binding in the owner mode (configured,
  preset or another plugin's);
- a view key that shadows a global plugin key, or the reverse, in either
  registration order;
- a duplicate or prefix inside one owner.

`validate::with_input_policy` then runs over the whole candidate. Any failure
refuses the whole registration. Tests:
`src/workspace/host/tests/plugin_aliases.rs` (defaults, collisions, no-Select
presets, shadowing in both orders) and `src/workspace/host/tests/plugins.rs`
(`plugin_bindings_cannot_claim_grammar_counts_or_prefix_cancellation`). **[read]**

**Lifecycle.**

- Startup: plugins start after the configured keymap is compiled.
  `start_plugins` runs once from host service startup. Keys are installed only
  when a registration succeeds, through `install_plugin_keymaps`. **[read]**
- A plugin refused before registration (range, `api`, duplicate ID, more than
  eight enabled) never registers and contributes no keys. **[read]**
- Stop, crash or restart: the removal path in `src/workspace/host/plugins.rs`
  drops the instance's commands, re-resolves aliases and rebuilds with
  `plugin_keymaps`. `with_plugin_bindings` first strips every binding whose
  target is `BindingTarget::Plugin(_)`. A restart registers again from
  scratch. **[read]**
- `:config-reload`: `install_configured_keys` (`src/app/config_reload.rs`)
  compiles the new `keys`, then lays the keys of the plugins still running over
  it. If they collide, the whole new keys section is refused and the previous
  keymap stays. Plugin reconciliation (restart of changed entries) runs on the
  host's next turn, after the keys are installed. **[read]**

**Discovery.**

- Description: the plugin's presentation label, else
  `:<palette name> — <description>` (`plugin_keymaps`). `present_plugin_key_hints`
  and `plugin_binding_description` replace hint text with the live label.
  `src/help.rs` treats plugin descriptions as plugin-written text and escapes
  them. **[read]**
- `:describe-key` prints `Source: runtime plugin action <id>`
  (`src/app/action_discovery.rs`). **[read]**
- `:keymap-export` (`src/keymap/export.rs`) skips `plugin_modes` and every
  `BindingTarget::Plugin` binding. Its header says
  `Plugin registrations and bindings are excluded; retain plugins[].bindings separately.` **[read]**

**Wire.** Configured bindings never reach the plugin. The `registered`
acknowledgement carries commands, capabilities, features, the range and limits
only (`HostMessage::Registered`). `default_binding` is the only binding field on
the wire. **[read]**

#### 2. How a table names a built-in command today

- `actions::parse_action` → `actions::resolve_action` (`src/keymap/actions.rs`)
  resolves the name at configuration compile time. The order is: an
  `EditorCommand` by metadata name; else `command::parse_named_command`, which
  looks the name up in the static `COMMANDS` inventory (`resolve_command`). The
  `arg` is checked against the command's declared argument kind there and
  then. **[read]**
- Colon commands are admitted only where their `action_policy` allows (Normal
  and Select): `colon-only commands require normal or select mode`. **[read]**
- An unknown name gives `CommandParseError::Unknown`. That one entry is rejected
  and reported in the `Key bindings` notification; the rest loads. **[read]**
- Plugin names are never in `COMMANDS`. Plugin commands exist only in
  `App::plugins.commands` after registration, so
  `F12: plugin.case.uppercase` is rejected today as unknown. **[read]**
- `Action::Target(BindingTarget)` is documented as "Unparameterized colon or
  plugin target, resolved when the key executes". But `BindingTarget::Plugin`
  holds a runtime id allocated at registration, which is unknown at compile
  time and changes on every restart. **[read]**
- Resolution can be deferred. Dispatch already reaches plugins through one
  entry point: `CommandId::Plugin(id)` → `invoke_plugin_arguments` in
  `src/app/input.rs`. That function captures context and runs preflight at
  submission. A name resolved there, at the key press, instead of at compile
  time, needs no other change to dispatch. **[read]** The compiled keymap must
  carry a target that names the command rather than a runtime id.

#### 3. Design: binding a plugin command from a table

**Spelling.** Use the full command name without its colon:

```yaml
tables:
  normal:
    bind:
      F12: plugin.case.uppercase
      F11: { action: plugin.notes.open, arg: "inbox" }
```

- It follows the rule for built-in colon commands (bound by name without the
  colon): `:plugin.case.uppercase` becomes `plugin.case.uppercase`.
- It is stable. `<id>` is the configured ID, unique among configured entries
  (duplicates are refused), and `<command>` is the plugin's wire-local name.
- It cannot collide with a built-in. No built-in action or command name
  contains a dot, and registration already refuses a full name that
  `resolve_command` knows (**[read]**; dot absence was checked over string
  literals in `COMMANDS`, **[assumed]** for entries named by constants). The
  parser tests the `plugin.` prefix before the built-in lookup.
- `plugin.<id>.stop`, the host-provided stop command, is bindable the same way.
- Aliases (`::uppercase`) are **not** accepted in tables:
  - the plugin chooses them, not the configuration;
  - a collision switches them off while both claimants run;
  - they may change between plugin versions.

  The message for `::name` gives the full spelling.

**Compile time.**

- The name must match `plugin.<id>.<command>`, with both segments
  `plugin::valid_name`.
- `<id>` must name an entry in `plugins[]`, enabled or not, so that a typo is
  reported. The compiler receives the whole `Config` (`compile_configuration`),
  so this is available. **[read]**
- The command itself cannot be checked until registration.
- Admission matches colon commands: tables in the Normal or Select role, and
  shared tables only where a colon command would be admitted. Not list,
  control, insert or terminal-insert tables. The configured validator's
  reserved-key rules apply as to any entry.
- The entry compiles to a new target, `BindingTarget::PluginName(u32)`: an index
  into a list of full names kept in the `Keymap`, with the optional `arg` kept as
  text. The target stays `Copy`.
- A separate variant is preferred over reusing `BindingTarget::Plugin(u64)` with
  a reserved id range. `with_plugin_bindings` strips every `Plugin(_)` binding on
  each rebuild, and a shared variant would silently strip the person's
  entries. **[read]**
- About 42 match sites in about 18 files name `BindingTarget::Plugin` or
  `CommandId::Plugin`. Most need only a second arm. **[read]**

**Key press.** Resolve the name with `plugin_command_named`.

- Registered: build `CommandInvocation(CommandId::Plugin(id), OptionalText(arg))`
  and dispatch as today. Preflight, captured context, revisions, and view and
  row checks are unchanged.
- Not registered: consume the key. Report, as a user error, the plugin's state
  from `plugins.manager_entries`, for example:
  - `Plugin case is not running`;
  - `… is disabled`;
  - `… is starting`;
  - `… was refused: <reason>; see :plugins`;
  - `Plugin case has no command frobnicate`.
- The key does **not** fall through to the binding underneath. That would make
  the key's meaning depend on process state, and it would break prefix
  resolution.
- In editor mode (`runyte --editor`) the key is refused with the existing
  editor-mode reason, as `CommandId::Plugin` is today (`editor_mode_refusal`).

**Hints, help, describe-key.**

- The entry always appears; it is the person's binding.
- Registered: the label is the live presentation label or description, as
  today.
- Not registered: the label is the full name with a "not running" note.
  Whether the row is also dimmed is a presentation choice (decision P3).
- `:describe-key` gives the configuration path, as for any entry, plus the
  resolution state.

**Arguments.**

- `arg` is plain text, bounded as any `arg` (4096 bytes,
  `step::validate_action`).
- It is parsed against the plugin's declared schema at invocation
  (`plugin::arguments::parse`, quotes and count), exactly as palette text is.
  **[read]**
- At registration the host can check every table argument that names this
  plugin against the schema and post one notification. A bad argument does not
  refuse the registration.
- Today a key bound through `plugins[].bindings` to a command with arguments
  always fails with `Incorrect argument count`. **[read]**

**Defaults and the existing form.**

- A command named in any table counts as explicitly bound. Its
  `default_binding` and primary `Enter` are not installed. This extends today's
  rule "an explicit entry in the host configuration overrides it" (decision P2).
- A `plugins[].bindings` entry for the same command is still installed. Both
  forms are additive.
- Same key, same command, same owner: when a registration key and a table
  entry agree like this, it is not a collision and only the table entry is
  kept. This dedupe is needed because the keys install before plugins
  reconcile. Without it, moving `uppercase: F12` from `plugins[].bindings` to
  `tables.normal.bind.F12` would refuse the new keys section on reload while
  the old registration still holds F12. **[read]**: ordering in
  `src/app/config_reload.rs`.
- A different command on the same key keeps today's rule: the registration is
  refused.

**View commands and a table per plugin view.**

- A view command refuses outside its own view (`plugin_command_preflight`:
  `command requires an owned application view`). **[read]** Binding one in
  `normal` takes the key everywhere and works only in the view.
- To bind it properly, the view needs a table with a stable name. The
  synthesized `plugin-<owner>-…` names are unstable, because `owner` is a
  runtime counter. **[read]**
- Proposal (stage 6b-2): rename the synthesized tables to `plugin-<id>` for
  the Normal role and `plugin-<id>-select` for the Select role. This follows the
  preset's `<type>` / `<type>-select` pattern.
  - A person may add `bind` entries to them in `tables`, for any action and not
    only plugin commands. Other properties are fixed: the parent is the `text`
    role mode, as today.
  - The compiler creates such a table when the configuration names it.
    Registration adopts the table instead of refusing the name, and adds the
    plugin's view keys to it.
  - `BindingScope::Plugin(owner)` lookup maps the owner to its configured ID.
  - Table names starting with `plugin-` are reserved.
  - An ID ending in `-select` whose prefix is another configured ID makes
    `plugin-<a>-select` ambiguous. This is reported at load, and both tables
    stay inert.
  - While the plugin is not running, its view is not live, the scope is `text`
    and the table is simply inactive. **[read]**: `key_binding_scope`.
  - Registration-supplied view keys still may not shadow global plugin keys.
    A person's entries follow ordinary table inheritance, as the compatibility
    register already allows for configuration.
- If 6b-2 is not done, view commands stay bindable only through
  `plugins[].bindings`. That form already scopes them to the view.

**Programs.**

- A plugin command has no descriptor, so `can_continue` is false, and
  `Program::validate_paths` already requires that it end every program path
  (`prompt, background or plugin action must end every program path`). The new
  target inherits this. **[read]**
- Steps before it run synchronously. The plugin then captures pane, buffer,
  selection revision and view at submission, that is, the state those steps
  left. A step after a plugin command is refused at load; nothing waits for the
  asynchronous reply. This is well-defined.
- Physical approval. In list and review owners `owner_program.rs` clears
  `plugin_physical_input` after the first step ("a key press approves only what
  its first action asks"). **[read]** The editor-mode program path does not
  clear it: the only other writes are in `src/app/input.rs` and
  `src/app/plugin_interaction.rs`. **[read]**
  - No editor program can reach a plugin today, so nothing is exposed now.
  - With table entries, `Enter: [x, plugin.a.open]` would capture
    `native_handoff_allowed` (Windows) from the physical Enter in a later step.
  - 6b clears the flag after the first step in editor programs too, so a plugin
    command gets handoff authority only as the first action of a physical plain
    `Enter`. This keeps the plan's approval invariant.

#### 4. The existing form

- `plugins[].bindings` stays readable without ambiguity. It sits under a plugin
  entry, and its keys are local names of that plugin. No table syntax overlaps
  it.
- It **cannot** be flipped to key-first while still reading the old direction.
  In `bindings: {x: y}` either side can be a key or a command name. Flipping
  means a hard break with no detection, and the plan's D13 rejects that.
- Precedence, highest first:
  1. table entries, part of the configured keymap and validated at load;
  2. `plugins[].bindings`, installed at registration; collisions with (1) for a
     different command refuse the registration, as today;
  3. `default_binding` or primary `Enter`, only when the command is bound by
     neither (1) nor (2).
- Documentation recommendation:
  - Tables are the main form: input first, any table, arguments, programs,
    exported by `:keymap-export` and `:write-config`.
  - `plugins[].bindings` is a compact form that applies a key in Normal and
    Select of every buffer type, or in the plugin's views for view commands.
  - Change the example in `docs/plugins.md` and `docs/user-guide/plugins.md` to
    the table form, with one sentence on the old form.
  - Change the export header to say that registered plugin keys are excluded
    and that table entries naming plugin commands are exported.

#### 5. What must not change

- The `runyte-1` wire contract, schema, fixtures, `STABLE_RANGE` and the frozen
  profiles. Nothing in this design adds or changes a message or field.
  `default_binding` keeps its meaning. Only which host configuration counts as
  "explicit" grows, which a plugin cannot observe.
- Captured invocation context and revisions: unchanged. Capture still happens in
  `submit_plugin` at the key press.
- Physical-input approval for provider overwrites and native handoff: unchanged,
  and tightened for editor programs as above.
- Registration atomicity, alias resolution and preflight: unchanged.

The design touches **no process boundary** in the sense of
`context/reference/process-boundaries.md`: no helper, capability, context
operation or transport. It changes host-side configuration semantics only.
Stage 6b adds a short "0.6 keymap boundary" note to
`context/reference/plugin-compatibility.md`, next to the 0.5 audit, recording
two things: table entries count as explicit bindings, and the view tables are
renamed.

Outside 6b: the bundled examples and documented configuration declare
`runyte: ">=0.3.0, <0.6.0"` (**[read]**, `docs/plugins.md`), so a 0.6 host
refuses them before registration. Widening them is release work under the
compatibility register, not part of this plan.

Pre-existing behaviour, left unchanged: a negotiated default that collides with
a configured key refuses the whole registration
(`view_default_bindings_reject_global_commands_and_collisions`). **[read]**
Dropping only the colliding default would be a semantic change to a documented
rule and belongs in its own issue.

#### 6. Work breakdown for stage 6b

Depends on stage 2 (the `tables` parser). It edits `src/keymap/actions.rs`
(stage 4) and `src/keymap/export.rs` (stage 2), and `src/key_hints.rs`, a
frequent collision. So it runs after stage 4 is merged. It may run beside
stages 5 and 6, rebasing before merge.

**6b-1: plugin commands in tables (medium).**

- `src/keymap/actions.rs`: parse `plugin.<id>.<command>`, check `<id>` against
  `config.plugins`, apply colon admission, reject `::alias` with a hint.
- `src/keymap.rs`: `BindingTarget::PluginName`, the name list on `Keymap`,
  `name()` and `description()`.
- Second arms at the plugin match sites: `src/keymap/flow.rs`,
  `src/keymap/admission.rs`, `src/input_grammar.rs`, `src/command.rs`,
  `src/command/descriptor.rs`, `src/command/discovery.rs`, `src/help.rs`,
  `src/key_hints.rs`, `src/app/editor_mode.rs`, `src/app/owner_program.rs`,
  `src/app/language_workflows.rs`, `src/app/action_discovery.rs`.
- `src/app/input.rs`: resolve at dispatch, the not-running messages, and the
  physical-approval reset in editor programs.
- `src/app/plugin_workflows.rs`: label resolution, suppression of the default
  and primary `Enter` for table-bound commands, and dedupe of same-command
  keys.
- `src/workspace/host/plugins.rs`: registration-time argument and
  unknown-command notification.
- `src/keymap/named.rs`: dedupe in the collision check.
- `src/keymap/export.rs`: export the entries; new header.
- Docs: `docs/plugins.md`, `docs/user-guide/plugins.md`,
  `docs/user-guide/key-binding-basics.md` (one example);
  `context/reference/plugin-compatibility.md` note.
- The converter (stage 2) needs no rule: `plugins[].bindings` is still read.

**6b-2: stable plugin view tables (medium; optional, decision P1).**

- `src/keymap/named.rs`: `plugin-<id>` / `plugin-<id>-select` naming; adoption
  of configured tables; owner-to-ID map for `mode_for`.
- Reserved `plugin-` prefix and the ambiguity check in the table parser.
- `src/keymap/export.rs`: export the person's entries in these tables.
- Docs: the view-table paragraph in `docs/plugins.md`.

**Tests**, under the temporary-directory rules in `AGENTS.md`:

- Parser:
  - accepted full name;
  - unknown plugin ID;
  - bad segment;
  - `::alias` refused with the hint;
  - refused in insert, list and control tables;
  - `arg` bound.
- Dispatch:
  - a registered command runs with the captured context, through the host test
    harness (`src/workspace/host/tests/plugins.rs` style);
  - stopped, disabled, starting and refused plugins each report and consume the
    key;
  - no fall-through to a key underneath;
  - editor-mode refusal;
  - resolution follows a restart (new runtime id, same key).
- Defaults:
  - a table entry suppresses `default_binding` and primary `Enter`;
  - `plugins[].bindings` and a table entry for the same command coexist;
  - same key, same command, deduplicated;
  - a different command on the same key refuses the registration.
- Reload: moving a binding from `plugins[].bindings` to a table while the plugin
  runs installs the new keys section. Extends
  `a_keys_section_colliding_with_a_live_plugin_binding_is_refused_on_its_own` in
  `src/workspace/host/tests/plugin_configuration_reload.rs`.
- Programs:
  - `[x, plugin.a.b]` loads, `[plugin.a.b, x]` is refused;
  - the plugin step sees the selection after `x`;
  - on the approval path, a non-first plugin step does not receive
    `native_handoff_allowed` (a unit check of the flag, valid on every
    platform).
- Hints, help, describe-key and export: the label while running, the
  not-running label, and an export round trip of a table entry naming a plugin
  command.
- 6b-2: a view-table entry is active only in that plugin's view, inert while
  stopped, survives restart, is exported, and the reserved-name and ambiguity
  errors are reported.
- Wire: a test that the registration acknowledgement is byte-identical with
  and without table entries for the plugin.

#### 7. Assessment

Binding plugin commands from tables is safe and well-defined, with resolution
by name at the key press. Authority, capture and preflight are untouched; the
asynchronous step is already confined to the end of a program by existing
validation. It is more than a parser change: a new binding target touches
roughly 18 files, mostly trivially. It is still medium, not large. The part
that is genuinely new design is the stable table per plugin view (6b-2). It
can be deferred without loss, because view commands remain bindable through
`plugins[].bindings`, which already scopes them. The alternative of flipping
the direction inside `plugins[].bindings` is not recommended: it cannot coexist
with the old direction without ambiguity.

#### Decisions for the maintainer

- **P1.** Build stable per-plugin view tables (`plugin-<id>`,
  `plugin-<id>-select`, reserved `plugin-` prefix) in this plan, or leave view
  commands to `plugins[].bindings` for now.
- **P2.** A table entry naming a command suppresses its `default_binding` and
  primary `Enter` (recommended), or defaults stay additive.
- **P3.** While a plugin is not running, its table entries show in hints with a
  "not running" label (recommended), dimmed as well, or hidden. In every case
  the key reports and does not fall through.
- **P4.** Only the full name `plugin.<id>.<command>` is accepted; `::alias` is
  refused with a hint (recommended).
