// SPDX-License-Identifier: MPL-2.0

//! Bounded semantic action bindings layered over the resolved keymap.

use super::mode_graph::{EditingRole, ModeGraph, ModeId};
use super::{
    Binding, BindingAvailability, BindingNamespace, BindingScope, BindingTarget, KeySequence,
    Keymap, validate,
};
use crate::command::{self, CommandId, CommandInvocation, EditorCommand, Mode};
use crate::input::KeyCode;
use serde_yaml::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Bound the work and storage of configured assignments across all mode files.
pub const MAX_BINDINGS: usize = 65_536;
const MAX_ACTIONS: usize = super::program::MAX_STEPS;

#[cfg(test)]
thread_local! {
    static TEST_MAX_BINDINGS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The assignment limit in force. Unit tests may lower it on their own thread
/// with [`with_max_bindings`], so the boundary is checked without compiling
/// tens of thousands of assignments; release builds always use
/// [`MAX_BINDINGS`].
pub(super) fn max_bindings() -> usize {
    #[cfg(test)]
    if let Some(limit) = TEST_MAX_BINDINGS.get() {
        return limit;
    }
    MAX_BINDINGS
}

/// Runs `f` with the assignment limit lowered to `limit` on this thread only.
///
/// Each test runs on its own thread, so concurrent tests never see another
/// test's limit. Integration tests and benchmarks link the normally compiled
/// library and always see [`MAX_BINDINGS`].
#[cfg(test)]
pub(crate) fn with_max_bindings<T>(limit: usize, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<usize>);
    impl Drop for Restore {
        fn drop(&mut self) {
            TEST_MAX_BINDINGS.set(self.0);
        }
    }
    let _restore = Restore(TEST_MAX_BINDINGS.replace(Some(limit)));
    f()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    /// The grammar supplies a count or a subsequent character, as for a default key.
    Editor(EditorCommand),
    Invocation(CommandInvocation),
    /// Unparameterized colon or plugin target, resolved when the key executes.
    Target(BindingTarget),
}

impl Action {
    pub fn can_continue(&self) -> bool {
        let parameters = match self {
            Self::Invocation(invocation) => invocation.parameters(),
            _ => &command::InvocationParameters::None,
        };
        self.target()
            .id()
            .descriptor()
            .is_some_and(|d| d.can_continue(parameters))
    }

    pub fn target(&self) -> BindingTarget {
        match self {
            Self::Target(target) => *target,
            Self::Editor(command) => BindingTarget::Editor(*command),
            Self::Invocation(invocation) => match invocation.id() {
                CommandId::Editor(command) => BindingTarget::Editor(command),
                CommandId::Colon(command) => BindingTarget::Colon(command),
                CommandId::Plugin(id) => BindingTarget::Plugin(id),
                CommandId::PluginName(name) => BindingTarget::PluginName(name),
            },
        }
    }
}

pub fn editor_modes(command: EditorCommand) -> Vec<Mode> {
    command.action_policy().global_binding_modes.to_vec()
}

/// Unparameterized continuation, shared with discovery.
pub fn can_continue(target: BindingTarget) -> bool {
    Action::Target(target).can_continue()
}

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => "normal",
        Mode::Select => "select",
        Mode::Insert => "insert",
        Mode::Replace => "replace",
        Mode::Command => "command",
        Mode::List => "list",
    }
}

pub(super) fn mode_slice(mode: Mode) -> &'static [Mode] {
    match mode {
        Mode::Normal => &[Mode::Normal],
        Mode::Select => &[Mode::Select],
        Mode::Insert => &[Mode::Insert],
        Mode::Replace => &[Mode::Replace],
        Mode::Command => &[Mode::Command],
        Mode::List => &[Mode::List],
    }
}

pub(super) fn parse_action(
    value: &Value,
    mode: Mode,
    bypass_global_admission: bool,
) -> Result<(Action, String), String> {
    if value
        .as_mapping()
        .is_some_and(|m| m.contains_key("command") || m.contains_key("argument"))
    {
        return Err(super::step::SYNTAX_HINT.into());
    }
    let step: super::step::StepDef = serde_yaml::from_value(value.clone())
        .map_err(|error| format!("{error}; {}", super::step::SYNTAX_HINT))?;
    match step {
        super::step::StepDef::Name(name) => {
            resolve_action(&name, None, mode, bypass_global_admission)
        }
        super::step::StepDef::Action(step) => resolve_action(
            &step.action,
            step.arg.as_deref(),
            mode,
            bypass_global_admission,
        ),
        super::step::StepDef::Conditional(_) => {
            Err("expected one action, not a conditional program".into())
        }
    }
}

pub(super) fn resolve_action(
    name: &str,
    argument: Option<&str>,
    mode: Mode,
    bypass_global_admission: bool,
) -> Result<(Action, String), String> {
    super::step::validate_action(name, argument).map_err(str::to_owned)?;
    if let Some(plugin) = command::PluginCommandName::parse_action(name) {
        let plugin = plugin?;
        if !bypass_global_admission && !matches!(mode, Mode::Normal | Mode::Select) {
            return Err(command::PluginCommandName::refused_in(
                name,
                &format!("{} mode", mode_name(mode)),
            )
            .expect("a plugin command's name"));
        }
        // Looked up when the key is pressed: the plugin need not run now.
        let action = match argument {
            None => Action::Target(BindingTarget::PluginName(plugin)),
            Some(argument) => Action::Invocation(
                CommandInvocation::from_parts(
                    CommandId::PluginName(plugin),
                    command::InvocationParameters::OptionalText(Some(argument.into())),
                    command::CommandExecutionContext::default(),
                )
                .map_err(|error| error.to_string())?,
            ),
        };
        let label = match argument {
            Some(argument) => format!("{name} {argument}"),
            None => name.to_owned(),
        };
        return Ok((action, label));
    }
    // A palette spelling of a built-in command: the binding names it bare.
    if let Some(rest) = name.strip_prefix(':')
        && (EditorCommand::ALL
            .iter()
            .any(|command| command.metadata().name == rest)
            || command::resolve_command(rest).is_some())
    {
        return Err(format!("write {rest:?} without the colon"));
    }
    let editor = EditorCommand::ALL
        .iter()
        .copied()
        .find(|command| command.metadata().name == name);
    let action = if let Some(command) = editor {
        if !bypass_global_admission && !editor_modes(command).contains(&mode) {
            return Err(format!(
                "{name} is not a configurable {} action",
                mode_name(mode)
            ));
        }
        if let Some(argument) = argument.filter(|_| command.takes_character()) {
            let mut characters = argument.chars();
            let first = characters.next().ok_or("argument requires a character")?;
            let second = command
                .takes_second_character()
                .then(|| characters.next())
                .flatten();
            if characters.next().is_some() || (command.takes_second_character() && second.is_none())
            {
                return Err(if command.takes_second_character() {
                    "argument requires exactly two Unicode scalars (old, new)"
                } else {
                    "argument requires exactly one Unicode scalar"
                }
                .into());
            }
            let mut execution = command::CommandExecutionContext::default().with_character(first);
            if let Some(second) = second {
                execution = execution.with_second_character(second);
            }
            Action::Invocation(
                CommandInvocation::editor(command, execution).map_err(|e| e.to_string())?,
            )
        } else if let Some(argument) = argument.filter(|_| command.supplied_argument().is_some()) {
            command
                .supplied_argument()
                .unwrap()
                .validate(argument)
                .map_err(str::to_owned)?;
            Action::Invocation(
                CommandInvocation::from_parts(
                    CommandId::Editor(command),
                    command::InvocationParameters::OptionalText(Some(argument.into())),
                    command::CommandExecutionContext::default(),
                )
                .map_err(|error| error.to_string())?,
            )
        } else if let Some(argument) = argument {
            let spec = command::COMMANDS
                .iter()
                .find(|spec| spec.id == CommandId::Editor(command))
                .ok_or("this editor action does not take an argument")?;
            Action::Invocation(
                command::parse_named_command(spec.name, Some(argument))
                    .map_err(|error| error.to_string())?,
            )
        } else if matches!(
            command,
            EditorCommand::InsertText | EditorCommand::InsertCounted
        ) {
            return Err(format!("{} requires action/arg", command.metadata().name));
        } else {
            Action::Editor(command)
        }
    } else {
        let invocation =
            command::parse_named_command(name, argument).map_err(|error| error.to_string())?;
        if let CommandId::Editor(command) = invocation.id() {
            if !bypass_global_admission && !editor_modes(command).contains(&mode) {
                return Err(format!(
                    "{name} is not a configurable {} action",
                    mode_name(mode)
                ));
            }
        } else if let CommandId::Colon(command) = invocation.id()
            && !bypass_global_admission
            && !command.action_policy().global_binding_modes.contains(&mode)
        {
            return Err("colon-only commands require normal or select mode".into());
        }
        Action::Invocation(invocation)
    };
    let label = match argument {
        Some(argument) => format!(
            "{name} {}",
            argument
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t")
        ),
        None => name.to_owned(),
    };
    Ok((action, label))
}

#[derive(Clone)]
pub(super) struct Rule {
    pub mode: Mode,
    pub sequence: KeySequence,
    /// The keys as written, when they use a variable.
    pub authored: Option<super::variables::Authored>,
    pub source: String,
    pub program: super::program::Program,
    pub macro_binding: Option<super::macros::Binding>,
    pub description: String,
    /// The `when:` member: the condition the entry holds under.
    pub when: Option<super::program::EntryCondition>,
}

/// Keeps each namespace only in the modes where some binding still continues
/// it, so a prefix whose keys were all removed stops being advertised.
fn prune_namespaces(
    namespaces: Vec<BindingNamespace>,
    bindings: &[Binding],
) -> Vec<BindingNamespace> {
    namespaces
        .into_iter()
        .flat_map(|namespace| {
            namespace
                .modes
                .iter()
                .filter(|&&mode| {
                    bindings.iter().any(|binding| {
                        binding.visible_in(mode, namespace.scope)
                            && (binding.scope == BindingScope::Global
                                || binding.scope == namespace.scope)
                            && binding.sequence != namespace.sequence
                            && binding.sequence.starts_with(&namespace.sequence)
                    })
                })
                .map(|&mode| {
                    let mut copy = namespace.clone();
                    copy.modes = mode_slice(mode);
                    copy
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Removes stale alias advertisements, including ones whose destination is
/// now a sequence starting with the old command, and returns the bindings as
/// they were before.
fn drop_stale_aliases(bindings: &mut [Binding]) -> Vec<Binding> {
    let snapshot = bindings.to_vec();
    for binding in bindings {
        if let Some(alias) = &binding.alias {
            let valid = binding
                .alias_modes
                .unwrap_or(binding.modes)
                .iter()
                .all(|mode| {
                    snapshot.iter().any(|other| {
                        other.sequence == *alias
                            && other.visible_in(*mode, binding.scope)
                            && other.target == binding.target
                            && other.macro_binding == binding.macro_binding
                            && other.is_plain_action()
                            && (other.scope == binding.scope || other.scope == BindingScope::Global)
                    })
                });
            if !valid {
                binding.alias = None;
                binding.alias_modes = None;
                binding.alias_authored = None;
            }
        }
    }
    snapshot
}

fn has_configurable_target(binding: &Binding, mode: Mode) -> bool {
    binding.availability == BindingAvailability::Implemented
        && binding.sequence.len() <= 8
        && !is_reserved(mode, &binding.sequence)
        && match binding.target {
            BindingTarget::Plugin(_) | BindingTarget::PluginName(_) => false,
            // What `parse_action` decides for an editor action's bare name,
            // without searching the command inventory for it.
            BindingTarget::Editor(command) => editor_modes(command).contains(&mode),
            BindingTarget::Colon(_) => {
                parse_action(&Value::String(binding.target.name().into()), mode, false).is_ok()
            }
        }
}

/// Whether `binding` ends by entering the Normal-role mode `is_normal` names.
fn enters_normal(binding: &Binding, is_normal: impl Fn(&str) -> bool) -> bool {
    // A conditional leaf or an intermediate Normal entry is not an escape:
    // it may never execute, or a later step may immediately leave Normal.
    fn ends_normal(program: &super::program::Program, is_normal: &dyn Fn(&str) -> bool) -> bool {
        use super::program::Step;
        match program.steps().last() {
            Some(Step::Action(action) | Step::ActionWithOptions { action, .. }) => matches!(action,
                Action::Invocation(invocation)
                    if invocation.id() == CommandId::Editor(EditorCommand::ModeEnter)
                        && matches!(invocation.parameters(), command::InvocationParameters::OptionalText(Some(name)) if is_normal(name))
            ),
            Some(Step::If {
                then, otherwise, ..
            }) => ends_normal(then, is_normal) && ends_normal(otherwise, is_normal),
            None => false,
        }
    }
    ends_normal(&binding.program, &is_normal)
}

/// Whether `keys.preset: null` leaves `binding` out in `mode`. That is
/// every built-in global binding `bind` could put on the same key, and the
/// unimplemented ones that only answer with a message, since a keyboard of
/// someone's own should not advertise Runyte's plans. No key is kept for
/// being a particular key: the way-out checks say what a keymap without the
/// defaults needs, in text and in terminals. A buffer type's own keys in its
/// typing modes go as well (the terminal's `terminal-typing`), so every key
/// typed into a terminal reaches the program unless the person binds it;
/// its keys in other modes stay, as Markdown keeps `?`.
fn is_default(binding: &Binding, mode: Mode) -> bool {
    if binding.scope != BindingScope::Global
        && matches!(mode, Mode::Insert | Mode::Replace)
        && binding.is_active_in(mode)
    {
        return !matches!(
            binding.target,
            BindingTarget::Plugin(_) | BindingTarget::PluginName(_)
        );
    }
    binding.scope == BindingScope::Global
        && binding.is_active_in(mode)
        && if binding.availability == BindingAvailability::Implemented {
            has_configurable_target(binding, mode)
        } else {
            !matches!(
                binding.target,
                BindingTarget::Plugin(_) | BindingTarget::PluginName(_)
            ) && !is_reserved(mode, &binding.sequence)
        }
}

/// `keymap` without its defaults, for `keys.preset: null`; see
/// [`is_default`]. A built-in namespace is kept only where keys still begin
/// it: one whose keys are gone describes nothing, and keeping one would also
/// claim its key from a variable configured onto it. The leader and window
/// prefixes are no exception: `Leader` and `Window` are ordinary variables,
/// and a menu a configuration starts under one gets the title it gives.
pub(super) fn without_defaults(mut keymap: Keymap, prefixes: Prefixes) -> Keymap {
    let retained = specialized_defaults(&keymap, &prefixes);
    let original = std::mem::take(&mut keymap.bindings);
    let strip = |in_place: &HashSet<usize>| {
        let mut bindings = original
            .iter()
            .enumerate()
            .flat_map(|(index, binding)| {
                let dropped = BIND_MODES
                    .into_iter()
                    .filter(|&mode| is_default(binding, mode))
                    .collect::<Vec<_>>();
                if dropped.is_empty() {
                    return vec![binding.clone()];
                }
                if in_place.contains(&index) {
                    let mut whole = binding.clone();
                    whole.retained_default = true;
                    vec![whole]
                } else {
                    binding
                        .modes
                        .iter()
                        .filter(|mode| !dropped.contains(mode))
                        .map(|&mode| {
                            let mut copy = binding.clone();
                            copy.modes = mode_slice(mode);
                            copy
                        })
                        .collect::<Vec<_>>()
                }
            })
            .collect::<Vec<_>>();
        for (index, modes) in &retained.included {
            if in_place.contains(index) {
                continue;
            }
            let binding = &original[*index];
            let graph = &keymap.overrides.1.as_ref().expect("named graph").graph;
            let mut shared = binding.clone();
            shared.retained_default = true;
            shared.retained_modes = Some(
                modes
                    .iter()
                    .map(|&mode| graph.get(mode).expect("same graph").name().into())
                    .collect(),
            );
            bindings.push(shared);
        }
        bindings
    };
    // A key left in a shared table also reaches the modes that had their own
    // spelling of it, or left it out. Should one of those now see it, it is
    // copied to the modes that had it instead, and the result checked again.
    let mut in_place = retained.in_place.clone();
    keymap.bindings = loop {
        let bindings = strip(&in_place);
        let Some(tables) = keymap.overrides.1.as_ref() else {
            break bindings;
        };
        let mut leaked = HashSet::new();
        for &mode in &retained.recipients {
            let visible = tables
                .indices(&bindings, mode)
                .into_iter()
                .map(|index| &bindings[index])
                .filter(|binding| binding.retained_default)
                .map(|binding| (binding.binding_mode.as_deref(), &binding.sequence))
                .collect::<HashSet<_>>();
            for (index, modes) in &retained.included {
                let binding = &original[*index];
                if in_place.contains(index)
                    && !modes.contains(&mode)
                    && visible.contains(&(binding.binding_mode.as_deref(), &binding.sequence))
                {
                    leaked.insert(*index);
                }
            }
        }
        if leaked.is_empty() {
            break bindings;
        }
        in_place.retain(|index| !leaked.contains(index));
    };
    drop_stale_aliases(&mut keymap.bindings);
    if keymap.overrides.1.is_some() {
        super::named::drop_unreachable_aliases(&mut keymap);
    }
    keymap.namespaces = prune_namespaces(std::mem::take(&mut keymap.namespaces), &keymap.bindings);
    keymap.rebuild_lookup_index();
    keymap
}

/// The built-in keys a specialized buffer type inherits from the shared tables,
/// such as `modal`, kept so they outlast the defaults.
///
/// `keys.preset: null` empties the shared tables as well as Normal, Select,
/// Insert and Replace, and a directory listing or a Git page would be left with
/// only its handful of own keys: no movement, no command palette and no way
/// out. Each Normal and Select mode of a buffer type other than text keeps
/// what it inherited instead, unless it inherits a text mode, as Markdown does
/// from Normal and so follows what `bind` assigns there. A mode under another
/// such mode needs no copy of its own. Terminal typing reads its own tables,
/// as text does. The copies are what was effective in the mode, so they
/// never conflict with its own keys. `bind` replaces them through its named
/// table, and what it assigns or removes in the tables they came from, such as
/// `modal`, takes their place there as it would with the defaults.
/// As with the dropped defaults, a moved leader or window prefix may take a
/// key only a copy would use, and teaching entries for commands Runyte lacks
/// go with the rest. A copy that the moved prefix would respell onto one of the
/// mode's own keys is left out too, and so is one entering a role that a
/// buffer type reaching the mode no longer maps.
///
/// A key every recipient under a shared table keeps can stay whole in that
/// table when only recipients use it; see [`shared_tables`]. Otherwise each
/// recipient owns it logically, with one program shared by its recipient list.
fn specialized_defaults(keymap: &Keymap, prefixes: &Prefixes) -> Retained {
    let Some(tables) = keymap.overrides.1.as_ref() else {
        return Retained::default();
    };
    let graph = &tables.graph;
    let recipients = copy_recipients(tables);
    let mut included: HashMap<usize, Vec<ModeId>> = HashMap::new();
    for &mode in &recipients {
        let name = graph.get(mode).expect("same graph").name();
        let own = keymap
            .bindings
            .iter()
            .filter(|binding| binding.binding_mode.as_deref() == Some(name))
            .map(|binding| prefixes.respell(binding))
            .collect::<Vec<_>>();
        let kinds = tables
            .buffer_types
            .keys()
            .filter(|kind| {
                [EditingRole::Normal, EditingRole::Select]
                    .into_iter()
                    .filter_map(|role| graph.role_mode(kind, role))
                    .any(|role_mode| graph.chain(role_mode).any(|id| id == mode))
            })
            .collect::<Vec<_>>();
        let enterable = |binding: &Binding| {
            super::named::mode_entry_targets(binding)
                .into_iter()
                .all(|target| {
                    kinds
                        .iter()
                        .all(|kind| graph.entry_mode(kind, target).is_some())
                })
        };
        for index in tables.indices(&keymap.bindings, mode) {
            let binding = &keymap.bindings[index];
            let respelled = prefixes.respell(binding);
            if binding.binding_mode.as_deref() == Some(name)
                || binding.availability != BindingAvailability::Implemented
                || prefixes.taken(binding)
                || own
                    .iter()
                    .any(|own| own.starts_with(&respelled) || respelled.starts_with(own))
                || !enterable(binding)
                || !BIND_MODES
                    .into_iter()
                    .any(|editing| is_default(binding, editing))
            {
                continue;
            }
            included.entry(index).or_default().push(mode);
        }
    }
    let shared = shared_tables(tables, &recipients, &keymap.bindings);
    let mut included = included.into_iter().collect::<Vec<_>>();
    included.sort_unstable_by_key(|(index, _)| *index);
    let in_place = included
        .iter()
        .filter(|(index, _)| {
            keymap.bindings[*index]
                .binding_mode
                .as_deref()
                .and_then(|owner| graph.id(owner))
                .is_some_and(|owner| shared.contains(&owner))
        })
        .map(|(index, _)| *index)
        .collect();
    Retained {
        recipients,
        included,
        in_place,
    }
}

/// The built-in keys [`specialized_defaults`] keeps without the defaults.
#[derive(Default)]
struct Retained {
    /// The modes that keep them, from [`copy_recipients`].
    recipients: Vec<ModeId>,
    /// Each kept binding, by its index, and the recipients that keep it.
    included: Vec<(usize, Vec<ModeId>)>,
    /// The kept bindings that can stay whole in a shared table instead of
    /// being copied into every recipient: one table instead of a copy in
    /// each of some twenty buffer types keeps validation and mode-flow
    /// analysis as cheap as they are with the defaults.
    in_place: HashSet<usize>,
}

/// The modes that keep the built-in keys a specialized buffer type would
/// otherwise lose without the defaults: each Normal and Select mode of a
/// buffer type other than text that inherits no text mode, unless it inherits
/// another such mode.
pub(super) fn copy_recipients(tables: &super::named::Tables) -> Vec<ModeId> {
    let graph = &tables.graph;
    let text_roles = EditingRole::ALL
        .into_iter()
        .filter_map(|role| graph.role_mode("text", role))
        .collect::<HashSet<_>>();
    let mut recipients = Vec::new();
    for kind in tables.buffer_types.keys().filter(|kind| *kind != "text") {
        for role in [EditingRole::Normal, EditingRole::Select] {
            if let Some(mode) = graph.role_mode(kind, role)
                && !graph.chain(mode).any(|id| text_roles.contains(&id))
                && !recipients.contains(&mode)
            {
                recipients.push(mode);
            }
        }
    }
    let covered = recipients
        .iter()
        .copied()
        .filter(|&mode| {
            graph
                .chain(mode)
                .skip(1)
                .any(|ancestor| recipients.contains(&ancestor))
        })
        .collect::<Vec<_>>();
    recipients.retain(|mode| !covered.contains(mode));
    recipients
}

/// The shared tables, such as `modal`, that can keep their built-in keys
/// without the defaults because only the recipients use them: no text mode
/// inherits one, and every other mode under it, the table included, is under
/// a recipient or is never entered, being neither a role's mode nor a
/// built-in `mode-enter` target. What `bind` enters is known only later;
/// `named::split_shared_defaults` checks it.
fn shared_tables(
    tables: &super::named::Tables,
    recipients: &[ModeId],
    bindings: &[Binding],
) -> HashSet<ModeId> {
    // Imports are direct, so inheritance dominance cannot prove that a
    // shared table is reached only through a retained-default recipient.
    // Keep per-recipient retained rows instead, isolated from importers.
    if tables.graph.has_binding_imports() {
        return HashSet::new();
    }
    let graph = &tables.graph;
    let mut entered = tables
        .buffer_types
        .keys()
        .flat_map(|kind| {
            EditingRole::ALL
                .into_iter()
                .filter_map(|role| graph.role_mode(kind, role))
        })
        .collect::<HashSet<_>>();
    let targets = bindings
        .iter()
        .flat_map(|binding| super::named::program_entry_targets(&binding.program))
        .chain(graph.modes().flat_map(|(id, _)| {
            graph
                .after_each(id)
                .into_iter()
                .flat_map(super::named::program_entry_targets)
        }))
        .filter(|target| EditingRole::named(target).is_none())
        .filter_map(|target| graph.id(target))
        .collect::<Vec<_>>();
    entered.extend(targets);
    let text = EditingRole::ALL
        .into_iter()
        .filter_map(|role| graph.role_mode("text", role))
        .collect::<Vec<_>>();
    let mut shared = HashSet::new();
    for &recipient in recipients {
        for table in graph.chain(recipient).skip(1) {
            if shared.contains(&table) || text.iter().any(|&mode| inherits(graph, mode, table)) {
                continue;
            }
            let only_recipients = graph.modes().all(|(mode, _)| {
                !inherits(graph, mode, table)
                    || !entered.contains(&mode)
                    || graph
                        .chain(mode)
                        .take_while(|&id| id != table)
                        .any(|id| recipients.contains(&id))
            });
            if only_recipients {
                shared.insert(table);
            }
        }
    }
    shared
}

/// Whether `mode` is `table` or inherits it.
pub(super) fn inherits(graph: &ModeGraph, mode: ModeId, table: ModeId) -> bool {
    graph.chain(mode).any(|id| id == table)
}

/// The leader and window key the configuration moves, for the keys kept
/// without the defaults: each kept key as its written keys say once they
/// move, and the keys they now take. Only these two make a kept key give
/// way. Another variable that moves onto a kept key meets it under the
/// ordinary conflict and hidden-menu rules, which leave the override out
/// and say so, as under a preset.
#[derive(Clone, Debug, Default)]
pub(super) struct Prefixes {
    variables: super::variables::Variables,
    /// The keys of the leader or window key where the configuration moves it.
    moved: Vec<KeySequence>,
}

impl Prefixes {
    /// `variables` in effect over `preset`, the preset's own.
    pub(super) fn new(
        variables: &super::variables::Variables,
        preset: &super::variables::Variables,
    ) -> Self {
        let entries = [super::variables::LEADER, super::variables::WINDOW]
            .into_iter()
            .filter_map(|name| {
                let variable = variables.get(name)?;
                (preset.get(name)?.keys != variable.keys)
                    .then(|| (name.to_owned(), variable.keys.to_string()))
            })
            .collect::<Vec<_>>();
        let moved = entries
            .iter()
            .filter_map(|(name, _)| Some(variables.get(name)?.keys.clone()))
            .collect();
        let (variables, _) = preset.layer(&entries, true);
        Self { variables, moved }
    }

    /// `binding`'s keys once the leader and window key move, from the keys as
    /// written.
    fn respell(&self, binding: &Binding) -> KeySequence {
        binding
            .authored
            .as_ref()
            .and_then(|authored| self.variables.expand(authored.tokens()).ok())
            .unwrap_or_else(|| binding.sequence.clone())
    }

    /// Whether `binding`'s default keys begin with keys the moved leader or
    /// window key now takes, so that a copy of it would claim them.
    fn taken(&self, binding: &Binding) -> bool {
        self.moved
            .iter()
            .any(|keys| binding.sequence.starts_with(keys))
    }
}

/// Without the defaults, a built-in namespace can lose every global binding
/// under it while a special view's own keys still continue it, as the
/// terminal's `Ctrl-w v` does once the global pane moves are gone. Such a
/// namespace from `namespaces` is named again for those views alone, so help
/// and key hints still describe the prefix their keys begin.
pub(super) fn name_scoped_prefixes(
    mut keymap: Keymap,
    namespaces: &[BindingNamespace],
    defer_policy: bool,
) -> Keymap {
    let mut named = keymap.namespaces.clone();
    for namespace in namespaces {
        for &mode in namespace.modes {
            if named
                .iter()
                .any(|other| other.sequence == namespace.sequence && other.is_active_in(mode))
            {
                continue;
            }
            let mut scopes = Vec::new();
            for binding in &keymap.bindings {
                if binding.scope != BindingScope::Global
                    && binding.is_active_in(mode)
                    && binding.sequence != namespace.sequence
                    && binding.sequence.starts_with(&namespace.sequence)
                    && !scopes.contains(&binding.scope)
                {
                    scopes.push(binding.scope);
                }
            }
            for scope in scopes {
                let mut copy = namespace.clone();
                copy.scope = scope;
                copy.modes = mode_slice(mode);
                named.push(copy);
            }
        }
    }
    if named.len() > keymap.namespaces.len()
        && validate::with_input_policy(
            &keymap.bindings,
            &named,
            &keymap.context_actions,
            &keymap.overrides,
            (!defer_policy).then_some(keymap.ui()),
        )
        .is_empty()
    {
        keymap.namespaces = named;
        keymap.rebuild_lookup_index();
    }
    keymap
}

/// What a keymap without the defaults lacks to be left again: the command
/// palette in Normal mode, from which every command and the configuration can
/// be reached, and a way back to Normal mode from the other three. A sequence
/// of actions counts when one of them is the command.
pub(super) fn missing_way_out(keymap: &Keymap) -> Option<WayOut> {
    let mut missing = Vec::new();
    let mut entries = Vec::new();
    let graph = keymap.mode_graph();
    let text_name = |mode: Mode, fallback: &str| {
        graph
            .and_then(|graph| {
                let id = keymap.named_mode_for(mode, BindingScope::Global)?;
                Some(graph.get(id)?.name().to_owned())
            })
            .unwrap_or_else(|| fallback.to_owned())
    };
    if !reaches_command_palette(keymap) {
        missing.push("open-command-palette in normal".to_owned());
        entries.push(palette_entry(&text_name(Mode::Normal, "text-normal")));
    }
    for mode in [Mode::Select, Mode::Insert, Mode::Replace] {
        if keymap.mode_graph().is_some()
            && keymap.named_mode_for(mode, BindingScope::Global).is_none()
        {
            continue;
        }
        if !keymap
            .bindings_for_scope(mode, BindingScope::Global)
            .any(|binding| {
                binding.availability == BindingAvailability::Implemented
                    && binding.when.is_none()
                    && enters_normal(binding, |name| {
                        keymap.mode_graph().map_or(name == "normal", |graph| {
                            graph
                                .entry_mode("text", name)
                                .is_some_and(|target| Some(target) == graph.starting_mode("text"))
                        })
                    })
            })
        {
            missing.push(format!("mode-enter normal in {}", mode_name(mode)));
            let fallback = format!("text-{}", mode_name(mode));
            entries.push(escape_entry(&text_name(mode, &fallback), "Esc"));
        }
    }
    let terminal = missing_terminal_way_out(keymap);
    missing.extend(terminal.missing);
    entries.extend(terminal.entries);
    (!missing.is_empty()).then(|| WayOut {
        missing: missing.join(", "),
        entries: entries.join("; "),
    })
}

/// What a keymap without the defaults lacks to be left, and the entries
/// that would give it, written as a configuration writes them so that the
/// report can be pasted.
pub(super) struct WayOut {
    pub missing: String,
    pub entries: String,
}

/// The entry that opens the palette from `table`.
fn palette_entry(table: &str) -> String {
    format!("key-tables.{table}.bind: {{':': open-command-palette}}")
}

/// The entry that goes to Normal from `table` on `key`.
fn escape_entry(table: &str, key: &str) -> String {
    format!(
        "key-tables.{table}.bind: {{{key}: [fit-selection-for-normal-mode, {{action: mode-enter, arg: normal}}]}}"
    )
}

/// What a terminal lacks to be left (C3 and C4): a way back to its Normal
/// mode from each of its typing modes, since `Esc` belongs to the program
/// there, and the palette from its Normal mode, from which every pane
/// command is reachable. Conditional entries are no way out.
fn missing_terminal_way_out(keymap: &Keymap) -> TerminalWayOut {
    let mut out = TerminalWayOut::default();
    let Some(graph) = keymap.mode_graph() else {
        return out;
    };
    let usable = |binding: &&Binding| {
        binding.availability == BindingAvailability::Implemented && binding.when.is_none()
    };
    let name = |id: ModeId| {
        graph
            .get(id)
            .map_or_else(String::new, |mode| mode.name().to_owned())
    };
    let normal = graph.role_mode("terminal", EditingRole::Normal);
    let mut typing = Vec::new();
    for role in [EditingRole::Insert, EditingRole::Replace] {
        let Some(id) = graph.role_mode("terminal", role) else {
            continue;
        };
        // A terminal never enters a mode that overwrites what it types
        // (`App::enter_mode_with_properties` refuses it), so such a mode,
        // as the preset's `terminal-replace`, needs no way out.
        if graph
            .get(id)
            .is_some_and(|mode| mode.unbound_keys() == super::mode_graph::UnboundKeys::Overwrite)
        {
            continue;
        }
        if !keymap
            .bindings_for_named_mode(id)
            .filter(usable)
            .any(|binding| {
                enters_normal(binding, |entered| {
                    normal.is_some() && graph.entry_mode("terminal", entered) == normal
                })
            })
        {
            out.missing
                .push(format!("mode-enter normal in {}", name(id)));
            typing.push(id);
        }
    }
    // One entry in the table both typing modes read, if they do, as the
    // preset's `terminal-typing`; otherwise one in each.
    let shared = graph.id("terminal-typing").filter(|&shared| {
        typing
            .iter()
            .all(|&id| graph.binding_chain(id).any(|t| t == shared))
    });
    match shared {
        Some(shared) if !typing.is_empty() => {
            out.entries.push(escape_entry(&name(shared), "'Ctrl-\\'"));
        }
        _ => out.entries.extend(
            typing
                .iter()
                .map(|&id| escape_entry(&name(id), "'Ctrl-\\'")),
        ),
    }
    let palette = BindingTarget::Editor(EditorCommand::OpenCommandPalette);
    if let Some(id) = normal
        && !keymap
            .bindings_for_named_mode(id)
            .filter(usable)
            .any(|binding| {
                binding.target == palette
                    || binding
                        .program
                        .iter()
                        .any(|action| action.target() == palette)
            })
    {
        out.missing
            .push(format!("open-command-palette in {}", name(id)));
        out.entries.push(palette_entry(&name(id)));
    }
    out
}

#[derive(Default)]
struct TerminalWayOut {
    missing: Vec<String>,
    entries: Vec<String>,
}

/// Whether the text buffer type's Normal-role mode has a binding that opens
/// the command palette, from which every command and the configuration can be
/// reached. A sequence of actions counts when one of them opens it.
pub(super) fn reaches_command_palette(keymap: &Keymap) -> bool {
    let target = BindingTarget::Editor(EditorCommand::OpenCommandPalette);
    keymap
        .bindings_for_scope(Mode::Normal, BindingScope::Global)
        .any(|binding| {
            binding.availability == BindingAvailability::Implemented
                && binding.when.is_none()
                && (binding.target == target
                    || binding
                        .program
                        .iter()
                        .any(|action| action.target() == target))
        })
}

/// Whether `sequence` uses a key the grammar keeps for itself in `mode`.
fn is_reserved(mode: Mode, sequence: &KeySequence) -> bool {
    sequence.as_slice().iter().enumerate().any(|(index, key)| {
        (index > 0 && matches!(key.code, KeyCode::Escape | KeyCode::Backspace))
            || (index == 0
                && matches!(mode, Mode::Normal | Mode::Select)
                && key.modifiers.is_empty()
                && matches!(key.code, KeyCode::Char('1'..='9') | KeyCode::Tab))
    })
}

fn parse_rule(mode: Mode, source: &str, value: &Value, base: &Keymap) -> Result<Rule, String> {
    parse_rule_in(mode, source, value, base, None)
}

/// Refuses a macro in a list or a merge review: it would replay its keys there.
pub(super) fn validate_owner_binding(
    value: &Value,
    mode: Mode,
    scope: BindingScope,
) -> Result<(), String> {
    if (mode == Mode::List || scope.is_merge_review())
        && (value.get("macro").is_some() || value.get("macro-keys").is_some())
    {
        return Err(format!(
            "bindings in {} cannot run macros",
            if mode == Mode::List {
                list_name(scope)
            } else {
                scope.name()
            }
        ));
    }
    Ok(())
}

/// The table a list of `scope` reads its bindings from.
pub(super) fn list_name(scope: BindingScope) -> &'static str {
    if scope == BindingScope::SessionManager {
        scope.name()
    } else {
        "list"
    }
}

pub(super) fn parse_rule_in(
    mode: Mode,
    source: &str,
    value: &Value,
    base: &Keymap,
    scope: Option<BindingScope>,
) -> Result<Rule, String> {
    validate_owner_binding(value, mode, scope.unwrap_or(BindingScope::Global))?;
    let (sequence, authored) = parse_keys(source, base)?;
    if let Some(scope) = scope {
        super::scopes::validate_keys(scope, mode, &sequence, value, base)?;
    }
    if scope.is_none()
        && sequence.as_slice().iter().enumerate().any(|(index, key)| {
            (index == 0
                && matches!(mode, Mode::Normal | Mode::Select)
                && key.modifiers.is_empty()
                && (matches!(key.code, KeyCode::Char('1'..='9'))
                    || (key.code == KeyCode::Tab
                        && base
                            .ui()
                            .lookup_unconditional(super::ui::Owner::ContextLauncher, *key)
                            .is_some())))
                || (!value.is_null()
                    && index > 0
                    && if matches!(mode, Mode::Normal | Mode::Select) {
                        base.ui()
                            .lookup_unconditional(super::ui::Owner::GrammarPrefix, *key)
                            .is_some()
                    } else {
                        matches!(key.code, KeyCode::Escape | KeyCode::Backspace)
                    })
        })
    {
        return Err(
            "sequence uses a reserved count, context-action, or prefix-cancellation key".into(),
        );
    }
    if value.get("macro").is_some() || value.get("macro-keys").is_some() {
        let map = value
            .as_mapping()
            .ok_or("macro binding must be a mapping")?;
        if map.len() != 1 {
            return Err("macro binding takes exactly one of macro or macro-keys, and cannot be a program step".into());
        }
        let (macro_binding, description) = if let Some(name) = value.get("macro") {
            let name = name.as_str().ok_or("macro name must be a string")?;
            let definition = base
                .macros
                .get(name)
                .ok_or_else(|| format!("unknown macro {name:?}"))?;
            (
                super::macros::Binding::Named(name.into()),
                definition
                    .description
                    .clone()
                    .unwrap_or_else(|| format!("Replay macro {name}")),
            )
        } else {
            let source = value
                .get("macro-keys")
                .and_then(Value::as_str)
                .ok_or("macro-keys must be a string")?;
            (
                super::macros::Binding::Inline(super::macros::parse(source)?),
                "Replay inline macro".into(),
            )
        };
        return Ok(Rule {
            mode,
            sequence,
            authored,
            source: source.into(),
            program: super::program::Program::single(BindingTarget::Editor(
                EditorCommand::ReplayDefaultMacro,
            )),
            macro_binding: Some(macro_binding),
            description,
            when: None,
        });
    }
    let when = entry_condition(value)?;
    if let Some(reason) = when.and_then(|when| when.refused_in(mode, sequence.len())) {
        return Err(reason.into());
    }
    let authored_description = if value.get("steps").is_some() {
        let map = value.as_mapping().unwrap();
        if !value.get("steps").is_some_and(Value::is_sequence) {
            return Err("steps must be a nonempty action sequence".into());
        }
        if map
            .keys()
            .any(|key| !matches!(key.as_str(), Some("steps" | "description" | "when")))
        {
            return Err("binding metadata is reserved for embedded presets".into());
        }
        value
            .get("description")
            .map(|v| {
                let label = v.as_str().ok_or("description must be a string")?;
                if label.len() > 1024 || label.chars().any(char::is_control) {
                    return Err(
                        "description must be at most 1024 bytes without control characters",
                    );
                }
                Ok(label)
            })
            .transpose()?
    } else {
        None
    };
    let value = value.get("steps").unwrap_or(value);
    let values: Vec<&Value> = match value {
        Value::Null => Vec::new(),
        Value::Sequence(values) if !values.is_empty() && values.len() <= MAX_ACTIONS => {
            values.iter().collect()
        }
        Value::Sequence(_) => {
            return Err("expected 1 through 16 actions; use null to unbind".into());
        }
        _ => vec![value],
    };
    // Legacy Keymap::new callers have no graph on which to run mode-flow
    // analysis. Preserve their starting-mode contract and reject graph syntax.
    if base.mode_graph().is_none() {
        for value in &values {
            if value.get("action").and_then(Value::as_str) == Some("mode-enter")
                || value.get("if").is_some()
                || value.as_str() == Some("mode-enter")
            {
                return Err(
                    "mode-entry and conditional programs require a named mode graph".into(),
                );
            }
            let scoped = scope.filter(|scope| *scope != BindingScope::Global || mode == Mode::List);
            let (action, _) = parse_action(value, mode, scoped.is_some())?;
            if let Some(scope) = scoped
                && super::scopes::admit(scope, mode, action.target().name()).is_none()
            {
                return Err(format!(
                    "{} is unavailable in {} {}",
                    action.target().name(),
                    scope.name(),
                    mode_name(mode)
                ));
            }
        }
    }
    let steps = values
        .into_iter()
        .map(|value| {
            serde_yaml::from_value::<super::step::StepDef>(value.clone())
                .map_err(|error| format!("{error}; {}", super::step::SYNTAX_HINT))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let program = super::step::compile(&steps, 0, false)?;
    if !program.is_empty() {
        if program.iter().next().is_none() {
            return Err("binding program must contain an action".into());
        }
        program.validate_structure().map_err(str::to_owned)?;
        if let Some(graph) = base.mode_graph() {
            super::presets::validate_entry_targets(&program, graph)?;
        }
    }
    let description = authored_description
        .map(str::to_owned)
        .unwrap_or_else(|| super::step::description(&program));
    Ok(Rule {
        mode,
        sequence,
        authored,
        source: source.into(),
        program,
        macro_binding: None,
        description,
        when,
    })
}

/// The `when:` member of the mapping form of a binding, beside `steps`.
pub(super) fn entry_condition(
    value: &Value,
) -> Result<Option<super::program::EntryCondition>, String> {
    let Some(when) = value.get("when") else {
        return Ok(None);
    };
    if value.get("steps").is_none() {
        return Err("when requires steps".into());
    }
    let name = when.as_str().ok_or("when must be a condition name")?;
    super::program::EntryCondition::parse(name).map(Some)
}

pub(super) fn apply(
    section: Option<&Value>,
    base: Keymap,
    errors: &mut Vec<String>,
    defer_policy: bool,
) -> Keymap {
    let Some(section) = section else {
        return base;
    };
    let Some(modes) = section.as_mapping() else {
        errors.push(format!(
            "{} rejected: expected a mapping of table names",
            super::table_section::ALL_KEYS
        ));
        return base;
    };
    if modes.len() > 4
        || modes
            .values()
            .filter_map(Value::as_mapping)
            .map(|mapping| mapping.len())
            .sum::<usize>()
            > max_bindings()
    {
        errors.push(format!(
            "{} rejected: at most {} keys and 4 tables",
            super::table_section::ALL_KEYS,
            max_bindings()
        ));
        return base;
    }
    // Without named tables, the four tables are the text buffer type's.
    let text_table = |mode| format!("text-{}", mode_name(mode));
    let mut rules = Vec::new();
    let mut seen = HashSet::new();
    for (name, mapping) in modes {
        let mode = match name.as_str().and_then(|name| name.strip_prefix("text-")) {
            Some("normal") => Mode::Normal,
            Some("select") => Mode::Select,
            Some("insert") => Mode::Insert,
            Some("replace") => Mode::Replace,
            _ => {
                errors.push(format!(
                    "{} rejected: unknown table {name:?}",
                    super::table_section::ALL_KEYS
                ));
                continue;
            }
        };
        let Some(mapping) = mapping.as_mapping() else {
            errors.push(format!(
                "{} rejected: expected a mapping",
                super::table_section::keys_path(&text_table(mode))
            ));
            continue;
        };
        let ordered: BTreeMap<_, _> = mapping
            .iter()
            .filter_map(|(key, value)| match key.as_str() {
                Some(source) => Some((source, value)),
                None => {
                    errors.push(format!(
                        "{} rejected: keys must be strings",
                        super::table_section::ALL_KEYS
                    ));
                    None
                }
            })
            .collect();
        for (source, value) in ordered {
            match parse_rule(mode, source, value, &base) {
                Ok(rule) if seen.insert((mode, rule.sequence.clone())) => rules.push(rule),
                Ok(_) => errors.push(format!(
                    "{} {source:?} rejected: duplicate normalized key",
                    super::table_section::keys_path(&text_table(mode))
                )),
                Err(reason) => errors.push(format!(
                    "{} {source:?} rejected: {reason}",
                    super::table_section::keys_path(&text_table(mode))
                )),
            }
        }
    }
    let mut active = vec![true; rules.len()];
    loop {
        let mut candidate = base.clone();
        // One pass over the bindings for all rules: a written configuration
        // carries the whole built-in keymap, and a pass per rule would cost
        // their product at every startup.
        let mut replaced = HashMap::<&KeySequence, Vec<Mode>>::new();
        for (rule, _) in rules.iter().zip(&active).filter(|(_, enabled)| **enabled) {
            replaced.entry(&rule.sequence).or_default().push(rule.mode);
        }
        candidate.bindings = candidate
            .bindings
            .into_iter()
            .flat_map(|binding| {
                let modes = match replaced.get(&binding.sequence) {
                    Some(modes) if binding.scope == BindingScope::Global => modes
                        .iter()
                        .copied()
                        .filter(|&mode| binding.is_active_in(mode))
                        .collect::<Vec<_>>(),
                    _ => Vec::new(),
                };
                if modes.is_empty() {
                    return vec![binding];
                }
                binding
                    .modes
                    .iter()
                    .filter(|mode| !modes.contains(mode))
                    .map(|&mode| {
                        let mut copy = binding.clone();
                        copy.modes = mode_slice(mode);
                        copy
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        for (rule, _) in rules.iter().zip(&active).filter(|(_, enabled)| **enabled) {
            if let Some(first) = rule.program.iter().next() {
                let mut binding = Binding::implemented(
                    mode_slice(rule.mode),
                    rule.sequence.clone(),
                    first.target(),
                );
                binding.source_paths = vec![vec![
                    "bind".into(),
                    text_table(rule.mode),
                    rule.source.clone(),
                ]];
                binding.authored = rule.authored.clone();
                binding.program = rule.program.clone();
                binding.macro_binding = rule.macro_binding.clone();
                binding.configured_actions = true;
                binding.description = rule.description.clone().into();
                binding.when = rule.when;
                candidate.bindings.push(binding);
            }
        }
        let snapshot = drop_stale_aliases(&mut candidate.bindings);
        candidate.namespaces = prune_namespaces(candidate.namespaces, &snapshot);
        let violations = validate::with_input_policy(
            &candidate.bindings,
            &candidate.namespaces,
            &candidate.context_actions,
            &candidate.overrides,
            (!defer_policy).then_some(candidate.ui()),
        );
        if violations.is_empty() {
            candidate.rebuild_lookup_index();
            return candidate;
        }
        // Keep the first diagnostic for each rule without rescanning every
        // violation for every assignment. Large sets of conflicting prefixes
        // must be cheap to reject as well as valid maps being cheap to admit.
        let mut violation_by_rule = HashMap::new();
        for violation in &violations {
            for sequence in &violation.sequences {
                violation_by_rule
                    .entry((violation.mode, sequence))
                    .or_insert(violation);
            }
        }
        let mut rejected = false;
        for (index, rule) in rules.iter().enumerate() {
            if !active[index] {
                continue;
            }
            if let Some(violation) = violation_by_rule.get(&(rule.mode, &rule.sequence)) {
                active[index] = false;
                rejected = true;
                errors.push(format!(
                    "{} {:?} rejected: {}",
                    super::table_section::keys_path(&text_table(rule.mode)),
                    rule.source,
                    violation.message
                ));
            }
        }
        if !rejected {
            errors.push(format!(
                "{} rejected: unable to validate effective keymap",
                super::table_section::ALL_KEYS
            ));
            return base;
        }
    }
}

/// The tables the flat keymap's `bind` accepts, in the order they are written.
const BIND_MODES: [Mode; 4] = [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace];

/// The sequence a `bind` key names, as [`parse_rule`] reads it.
pub(super) fn sequence_for(source: &str, keymap: &Keymap) -> Option<KeySequence> {
    parse_sequence(source, keymap).ok()
}

/// The keys a `bind` entry's key names, with the variables `keymap` has in
/// effect expanded: 1 through 8 keys.
pub(super) fn parse_sequence(source: &str, keymap: &Keymap) -> Result<KeySequence, String> {
    parse_keys(source, keymap).map(|(sequence, _)| sequence)
}

/// [`parse_sequence`], with the keys as written when they use a variable.
pub(super) fn parse_keys(
    source: &str,
    keymap: &Keymap,
) -> Result<(KeySequence, Option<super::variables::Authored>), String> {
    keymap.variables().parse(source)
}

/// What each optional step field accepts for `command`, in the order `count`,
/// `register`, `extend`, `arg`, read from the descriptor policy that
/// [`super::program::StepOptions::validate`] and [`parse_rule`] enforce.
fn step_fields(command: EditorCommand) -> [&'static str; 4] {
    use command::descriptor::CountBehavior;
    let descriptor = command.descriptor();
    let count = match descriptor.policy.count {
        CountBehavior::Reject => "—",
        CountBehavior::Repeat => "repeats",
        CountBehavior::Interpret => "address or extent",
    };
    let flag = |value: bool| if value { "yes" } else { "—" };
    let arg = match command.supplied_argument() {
        // The step grammar reads mode-enter's argument as a mode name.
        None if command == EditorCommand::ModeEnter => "required mode name",
        Some(command::supplied::SuppliedArgument::Character) => "one character",
        Some(command::supplied::SuppliedArgument::CharacterPair) => "two characters",
        Some(command::supplied::SuppliedArgument::Pattern) => "pattern",
        Some(command::supplied::SuppliedArgument::InsertPosition) => "required insert position",
        Some(command::supplied::SuppliedArgument::Literal) => "required text",
        Some(command::supplied::SuppliedArgument::Key) => "optional key",
        Some(command::supplied::SuppliedArgument::Delimiter) => "delimiter",
        None => descriptor
            .argument()
            .map(|argument| {
                use command::{ArgumentKind, CommandArguments, descriptor::ArgumentDelivery};
                match (argument.delivery, argument.syntax) {
                    // Without an argument the action opens the prompt it would replace.
                    (
                        ArgumentDelivery::ReplacesPrompt,
                        CommandArguments::Required(ArgumentKind::FreeText),
                    ) => "optional text",
                    (
                        ArgumentDelivery::ReplacesPrompt,
                        CommandArguments::Required(ArgumentKind::Path),
                    ) => "optional path",
                    (_, syntax) => crate::command::discovery::display::arguments(syntax),
                }
            })
            .unwrap_or("—"),
    };
    [
        count,
        flag(descriptor.uses_register),
        flag(descriptor.supports_extend),
        arg,
    ]
}

/// What a colon command is and how a binding passes it an argument.
const COLON_COMMANDS_INTRO: &str = "
## Colon commands

Colon commands are the commands you type after `:` in the command palette,
such as `:open` or `:git-log`. You can bind them to keys like any other action,
in Normal and Select modes.

Many of them take arguments. In the palette you type the arguments after the
name, as in `:open src/main.rs`. In a binding you give them as `arg`, as in
`F5: { action: open, arg: src/main.rs }`.

The Arguments column shows what each command takes. A name in angle brackets,
such as `<path>`, must be given, in a binding as well as in the palette. One in
square brackets, such as `[path]`, may be left out. `—` means the command takes
none.

A command that can open a prompt or works in the background must be the last
step of a program, even when you give it `arg`.

| Command | Arguments | Description |
| --- | --- | --- |
";

/// Generated from the same mode admission and continuation policy as compilation.
pub fn reference() -> String {
    use std::fmt::Write;
    let mut out = String::from(
        "# Bindable actions\n\nUse these names under `bind` in a table.\nThe Modes column lists the modes an action can be bound in. A key bound\nin a mode also works in the modes that inherit it, such as Select from Normal in\nthe Runyte preset. Position is `any` when another\naction may follow, `last` when none may, and last unless `arg` when an `arg` supplying the prompt input lifts that limit. Counts go to the first accepting step in every binding. If none accepts a count,\nthe count is dropped silently and the binding runs. A plugin command is bound by its full name\nwithout the colon, such as `plugin.case.uppercase`, in Normal and Select; it is last.\n",
    );
    for &category in command::CommandCategory::ALL {
        let commands = EditorCommand::ALL
            .iter()
            .copied()
            .filter(|c| c.descriptor().category == category && !editor_modes(*c).is_empty())
            .collect::<Vec<_>>();
        if commands.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "\n## {} actions\n\n| Action | Modes | `count` | `register` | `extend` | `arg` | Position | Description |\n| --- | --- | --- | --- | --- | --- | --- | --- |",
            category.label()
        );
        for command in commands {
            let modes = editor_modes(command);
            if modes.is_empty() {
                continue;
            }
            let descriptor = command.descriptor();
            let metadata = descriptor.metadata;
            let fields = step_fields(command);
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} | {} | {} |",
                metadata.name,
                modes
                    .into_iter()
                    .map(mode_name)
                    .collect::<Vec<_>>()
                    .join(", "),
                fields[0],
                fields[1],
                fields[2],
                fields[3],
                crate::command::discovery::display::continuation_brief(descriptor),
                metadata.description
            );
        }
    }
    out.push_str(COLON_COMMANDS_INTRO);
    for spec in command::COMMANDS {
        if matches!(spec.id, CommandId::Colon(_)) {
            let arguments = spec
                .usage
                .strip_prefix(spec.name)
                .unwrap_or(spec.usage)
                .trim();
            let arguments = if arguments.is_empty() {
                "—".to_owned()
            } else {
                // Markdown tables split on `|` even inside backticks.
                format!("`{}`", arguments.replace('|', "&#124;"))
            };
            let _ = writeln!(
                out,
                "| `{}` | {arguments} | {} |",
                spec.name,
                spec.description.replace('|', "&#124;")
            );
        }
    }
    out.push_str(&super::scopes::reference());
    out.push_str(&crate::command::discovery::descriptor_reference());
    out
}

#[cfg(test)]
mod tests {
    use super::{BIND_MODES, reference};
    use crate::keymap::{Binding, BindingScope, KeySequence, Keymap, Lookup, configured};
    use std::collections::BTreeSet;

    /// What `binding` does when its key is pressed, ignoring whether that
    /// came from the built-in table or from `bind`.
    fn effect(binding: &Binding) -> String {
        if binding.is_plain_action() {
            format!("{:?}", binding.target)
        } else {
            format!("{:?}", binding.program)
        }
    }

    fn effects(bindings: &[&Binding]) -> BTreeSet<String> {
        bindings
            .iter()
            .map(|binding| format!("{} {}", binding.sequence, effect(binding)))
            .collect()
    }

    /// Every lookup a keystroke could make, in every mode and scope.
    fn dispatch(keymap: &Keymap) -> Vec<String> {
        let mut prefixes = std::collections::HashSet::new();
        for binding in keymap.bindings() {
            for length in 1..=binding.sequence.len() {
                prefixes.insert(KeySequence::new(
                    binding.sequence.as_slice()[..length].iter().copied(),
                ));
            }
        }
        let mut out = Vec::new();
        for &scope in BindingScope::ALL {
            for mode in BIND_MODES {
                for sequence in &prefixes {
                    let found = match keymap.lookup_in(mode, scope, sequence) {
                        Lookup::NoMatch => continue,
                        Lookup::Exact(binding) => effect(binding),
                        Lookup::Prefix(continuations) => format!("{:?}", effects(&continuations)),
                        Lookup::ExactAndPrefix {
                            exact,
                            continuations,
                        } => format!("{} {:?}", effect(exact), effects(&continuations)),
                    };
                    out.push(format!("{scope:?} {mode:?} {sequence}: {found}"));
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn bind_admits_up_to_its_assignment_limit() {
        // Five letters after F12 per entry: distinct, equally long, and clear
        // of the count keys.
        let section = |count: usize| {
            let mut source = String::from("key-tables:\n  text-normal:\n    bind:\n");
            for n in 0..count {
                let letters = format!("{n:05}")
                    .bytes()
                    .map(|digit| char::from(b'a' + digit - b'0').to_string())
                    .collect::<Vec<_>>()
                    .join(" ");
                source.push_str(&format!("      F12 {letters}: save\n"));
            }
            serde_yaml::from_str::<crate::config::Config>(&source).unwrap()
        };
        // The boundary is the same at any limit; compiling the real one in a
        // debug build took most of a minute.
        let limit = 64;
        super::with_max_bindings(limit, || {
            let built_in = crate::keymap::keymap_for(false);
            let errors = configured::compile_configuration(&section(limit), &built_in).errors;
            assert!(errors.is_empty(), "{errors:?}");
            let errors = configured::compile_configuration(&section(limit + 1), &built_in).errors;
            assert!(
                errors
                    .iter()
                    .any(|error| error.contains(&format!("{limit} keys"))),
                "{errors:?}"
            );
        });
    }

    #[test]
    fn the_written_keys_section_dispatches_every_key_as_before() {
        let sections = [
            None,
            Some(
                "keys:\n  variables:\n    Leader: Ctrl-x\n    Window: Ctrl-a\n    Git: Leader G\nkey-tables:\n  text-normal:\n    bind:\n      J: null\n      F6: [select-all, yank]\n      Leader q: { action: pipe, arg: sort }\n      Git x: select-all\n  text-insert:\n    bind:\n      Ctrl-s: save\n",
            ),
            Some(
                "keys:\n  preset: null\n  variables:\n    Leader: Ctrl-x\nkey-tables:\n  text-normal:\n    bind:\n      ':': open-command-palette\n      Leader h: move-down\n  text-select:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  text-insert:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  text-replace:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  terminal-typing:\n    bind:\n      'Ctrl-\\': [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n",
            ),
        ];
        for source in sections {
            let config: crate::config::Config = source
                .map(|source| serde_yaml::from_str(source).unwrap())
                .unwrap_or_default();
            let files = config
                .to_files(std::path::Path::new("config.yaml"))
                .unwrap();
            // The keys are written inline, as configured, and the built-in
            // ones are not repeated.
            assert_eq!(files.len(), 1, "{files:?}");
            let text = &files[0].1;
            assert!(!text.contains("move-word-forward"), "{text}");
            let written: crate::config::Config = serde_yaml::from_str(text).unwrap();
            assert_eq!(written.keys, config.keys, "{text}");
            assert_eq!(written.tables, config.tables, "{text}");
            for fast in [false, true] {
                let built_in = crate::keymap::keymap_for(fast);
                let before = configured::compile_configuration(&config, &built_in);
                let after = configured::compile_configuration(&written, &built_in);
                assert_eq!(after.errors, before.errors, "{text}");
                assert_eq!(dispatch(&after.keymap), dispatch(&before.keymap), "{text}");
            }
        }
    }

    /// Collects the backquoted first cell of every table row in `text`.
    fn first_cells(text: &str) -> BTreeSet<String> {
        text.lines()
            .filter_map(|line| line.strip_prefix("| `"))
            .filter_map(|rest| rest.split_once('`'))
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    #[test]
    fn internal_mode_programs_are_removed_without_the_preset() {
        use super::super::Key;
        use super::{BindingScope, KeySequence, Mode, Value};
        let source: Value = serde_yaml::from_str("keys:\n  preset: null\nkey-tables:\n  text-normal:\n    bind:\n      ':': open-command-palette\n  text-select:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  text-insert:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  text-replace:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  terminal-typing:\n    bind:\n      'Ctrl-\\': [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n").unwrap();
        let config: crate::config::Config = serde_yaml::from_value(source).unwrap();
        let compiled = super::super::configured::compile_configuration(
            &config,
            &super::super::keymap_for(false),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        for mode in [Mode::Normal, Mode::Select] {
            for key in [
                Key::char('%'),
                Key::char(';'),
                Key::char('~'),
                Key::char('r'),
            ] {
                assert!(
                    !compiled
                        .keymap
                        .bindings_for_mode(mode)
                        .any(|binding| binding.scope == BindingScope::Global
                            && binding.sequence == KeySequence::from(key))
                );
            }
        }
    }

    /// The user guide groups the `:help key-actions` inventory by topic, so it
    /// cannot be generated verbatim. It must still name exactly the actions and
    /// colon commands the registry offers, no more and no fewer.
    #[test]
    fn user_guide_action_reference_matches_the_registry() {
        // Windows checkouts may carry CRLF chapters into the assembled guide.
        let guide = crate::manual::USER_GUIDE.replace("\r\n", "\n");
        let section = guide
            .split_once("\n## Action reference\n")
            .expect("user guide has an action reference")
            .1
            .split_once("\n## ")
            .expect("the action reference ends at the next chapter")
            .0;
        // Skip the field legend, whose rows name step fields rather than actions.
        let section = section
            .split_once("\n### ")
            .expect("the action reference has category tables")
            .1
            // The hand-written sections have tables of examples, not actions.
            .split_once("\n### More about some actions\n")
            .expect("the hand-written sections follow the generated tables")
            .0;
        let documented = first_cells(section);
        let registered = first_cells(&reference());
        let missing = registered.difference(&documented).collect::<Vec<_>>();
        let stale = documented.difference(&registered).collect::<Vec<_>>();
        assert!(
            missing.is_empty() && stale.is_empty(),
            "docs/user-guide/ action reference is missing {missing:?} and lists unknown {stale:?}"
        );
    }

    /// The reference's Position and `arg` cells agree with what the step
    /// compiler accepts for actions whose argument replaces their prompt.
    #[test]
    fn prompt_replacing_arguments_are_documented_as_the_compiler_accepts_them() {
        let source: serde_yaml::Value = serde_yaml::from_str(
            "key-tables:\n  text-normal:\n    bind:\n      F5: terminal-rename\n      F6: [{ action: search, arg: foo }, yank]\n      F7: [{ action: join-selections, arg: ',' }, yank]\n",
        )
        .unwrap();
        let config: crate::config::Config = serde_yaml::from_value(source).unwrap();
        let compiled =
            configured::compile_configuration(&config, &crate::keymap::keymap_for(false));
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);

        let reference = reference();
        let row = |name: &str| {
            reference
                .lines()
                .find(|line| line.starts_with(&format!("| `{name}` |")))
                .unwrap_or_else(|| panic!("no reference row for {name}"))
                .to_owned()
        };
        for name in [
            "search",
            "search-regex",
            "join-selections",
            "selections-keep-matching",
        ] {
            assert!(row(name).contains("| any |"), "{}", row(name));
        }
        assert!(
            row("terminal-rename").contains("| optional text | last unless `arg` |"),
            "{}",
            row("terminal-rename")
        );
        assert!(
            !row("copy-macro").contains("[name | "),
            "{}",
            row("copy-macro")
        );
    }
}
