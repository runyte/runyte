// SPDX-License-Identifier: MPL-2.0

//! Non-fatal compilation of the `keys` section in `config.yaml`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use serde_yaml::{Mapping, Value};

use crate::command::Mode;
use crate::input::{KeyCode, KeyStroke, Modifiers};

use super::{Binding, BindingNamespace, BindingScope, Key, KeySequence, Keymap, validate};

const MAX_REBINDS: usize = 256;
const MAX_SEQUENCE_KEYS: usize = 8;
const MAX_REPORTED: usize = 32;

#[derive(Clone, Debug)]
enum TargetKey {
    Key(KeyStroke),
    Leader,
    Window,
}

#[derive(Clone, Debug)]
struct Rebind {
    source: String,
    target: String,
    from: KeySequence,
    to: Vec<TargetKey>,
}

#[derive(Clone, Debug, Default)]
struct Parsed {
    /// `keys.preset: null`: the built-in global bindings `bind` could
    /// recreate are left out, so `bind` is the whole of them.
    standalone: bool,
    leader: Option<(String, KeyStroke)>,
    window: Option<(String, KeyStroke)>,
    rebinds: Vec<Rebind>,
}

#[derive(Clone, Debug, Default)]
struct Provenance {
    rebinds: HashSet<String>,
    leader: bool,
    window: bool,
}

impl Provenance {
    fn merge(&mut self, other: &Self) {
        self.rebinds.extend(other.rebinds.iter().cloned());
        self.leader |= other.leader;
        self.window |= other.window;
    }
}

#[derive(Clone, Debug)]
struct Resolution {
    bindings: Vec<Binding>,
    namespaces: Vec<BindingNamespace>,
    spelling: HashMap<KeySequence, KeySequence>,
    provenance: HashMap<KeySequence, Provenance>,
    default_provenance: HashMap<KeySequence, Provenance>,
    leader: KeyStroke,
    window: KeyStroke,
}

#[derive(Clone, Debug)]
pub struct CompiledKeymap {
    pub keymap: Arc<Keymap>,
    pub errors: Vec<String>,
}

/// One accumulator covers every candidate, retry and fast-pane variant.
/// A discarded raw failure must still prevent recording a verification marker.
pub(crate) enum FlowCheck {
    Verify {
        ran: bool,
        clean: bool,
        work_limit: usize,
    },
    Trusted,
}

impl FlowCheck {
    pub(crate) fn verifying() -> Self {
        Self::verifying_within(super::flow::MAX_WORK)
    }

    pub(super) fn verifying_within(work_limit: usize) -> Self {
        Self::Verify {
            ran: false,
            clean: true,
            work_limit,
        }
    }

    pub(crate) fn recordable(&self) -> bool {
        matches!(
            self,
            Self::Verify {
                ran: true,
                clean: true,
                ..
            }
        )
    }

    fn observe(&mut self, failures: &[super::flow::Failure]) {
        if let Self::Verify { ran, clean, .. } = self {
            *ran = true;
            *clean &= failures.is_empty();
        }
    }

    /// A rejected candidate was not verified, so it records no marker.
    fn rejected(&mut self) {
        if let Self::Verify { clean, .. } = self {
            *clean = false;
        }
    }

    fn reusing(&mut self, map: &Keymap, admission: &Keymap) -> Vec<super::flow::Failure> {
        let Self::Verify { work_limit, .. } = *self else {
            return Vec::new();
        };
        let failures = super::flow::failures_reusing(map, admission, work_limit);
        self.observe(&failures);
        failures
    }

    pub(super) fn remembered(
        &mut self,
        map: &mut Keymap,
        admission: Arc<Keymap>,
    ) -> Vec<super::flow::Failure> {
        let Self::Verify { work_limit, .. } = *self else {
            return Vec::new();
        };
        let failures = super::flow::failures_remembered(map, admission, work_limit);
        self.observe(&failures);
        failures
    }
}

/// Whether the configuration as written changes the mode graph or the keys
/// of its tables, so that flow analysis has something to check.
pub(crate) fn may_run_flow(config: &crate::config::Config) -> bool {
    // The Vim-style preset brings its own modes, so it always runs flow
    // analysis and may record a verified marker.
    super::presets::base(config) == super::presets::Base::Vim
        || super::presets::file(config).is_some()
        || config.tables.is_some()
        || config.buffer_types.is_some()
}

/// The reports of the members removed in 0.6 that the configuration and its
/// preset file still have.
fn removed_members(config: &crate::config::Config) -> Vec<String> {
    let mut removed = super::table_section::removed_members(config);
    if let Some(file) = super::presets::file(config) {
        removed.extend(
            file.removed
                .iter()
                .map(|message| format!("{}: {message}", file.path())),
        );
    }
    removed
}

/// Compile the root mode schema together with the keys section.
pub fn compile_configuration(config: &crate::config::Config, built_in: &Keymap) -> CompiledKeymap {
    compile_configuration_checked(config, built_in, &mut FlowCheck::verifying())
}

/// Compiles the bindings and mode graph only, without the non-fatal
/// diagnostics load adds about macros and the motion shorthand. Writing a
/// configuration refuses these errors and no others.
pub(crate) fn compile_configuration_bindings(
    config: &crate::config::Config,
    built_in: &Keymap,
) -> CompiledKeymap {
    compile_bindings(config, built_in, &mut FlowCheck::verifying())
}

pub(crate) fn compile_configuration_checked(
    config: &crate::config::Config,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> CompiledKeymap {
    let mut result = compile_bindings(config, built_in, flow);
    // A removed member was not read, so what was verified is not what the
    // file says.
    let removed = removed_members(config);
    if !removed.is_empty() {
        flow.rejected();
    }
    result.errors.splice(0..0, removed);
    report_configuration(config, &mut result);
    result
}

/// Adds what load reports beside the bindings and the mode graph.
fn report_configuration(config: &crate::config::Config, result: &mut CompiledKeymap) {
    for error in &mut result.errors {
        for (name, conflict) in &config.macro_conflicts {
            if error.contains(&format!("unknown macro {name:?}")) {
                error.push_str(&format!("; {conflict}"));
            }
        }
    }
    if let Some(message) = motion_shorthand_diagnostic(config, &result.keymap) {
        result.errors.push(message);
    }
    result.errors.extend(config.macro_errors.clone());
    result.errors.extend(config.fragment_errors.clone());
}

fn compile_bindings(
    config: &crate::config::Config,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> CompiledKeymap {
    let mut result = compile_selected(config, built_in, flow);
    let keymap = Arc::make_mut(&mut result.keymap);
    // Released first: it shares the mode tables, which the shorthand would
    // otherwise copy rather than change in place.
    keymap.analysed = None;
    keymap.apply_motion_shorthand(config.editor.selecting_motions);
    result
}

/// Compiles the person's sections over the preset they select.
fn compile_selected(
    config: &crate::config::Config,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> CompiledKeymap {
    let flows = may_run_flow(config);
    let (config, mut errors) = super::table_section::normalised(config);
    let (config, renamed) = super::renamed::left_out(config.as_ref());
    let config = config.as_ref();
    errors.extend(super::presets::selection_errors(config));
    errors.extend(renamed);
    if !errors.is_empty() {
        flow.rejected();
    }
    let base = super::presets::base(config).overlay();
    let mut compiled = match super::presets::file(config) {
        Some(file) => {
            let (overlay, own) = compile_preset(config, file, base, built_in, flow);
            let person = super::presets::without_preset(config);
            let mut compiled = compile_layers(&person, Some(overlay), built_in, flow).compiled;
            // What is wrong outside `bind` is still in what the person's keys
            // go over, and was reported with the name of the file. The file's
            // wrong keys are gone, so the same error there is the person's.
            compiled
                .errors
                .retain(|error| super::table_section::is_key_error(error) || !own.contains(error));
            errors.extend(
                own.into_iter()
                    .map(|error| format!("{}: {error}", file.path())),
            );
            compiled
        }
        // The name of a preset that cannot be used was reported already.
        None if super::presets::is_unknown(config) => {
            let person = super::presets::without_preset(config);
            compile_layers(&person, None, built_in, flow).compiled
        }
        // The embedded graph and its programs are validated as a fixture. An
        // unchanged graph needs only the authored-rule validation in compile().
        None if base.is_none() && !flows => {
            let empty = Value::Mapping(Mapping::new());
            compile_checked(config.keys.as_ref().unwrap_or(&empty), built_in, flow)
        }
        None => compile_layers(config, base, built_in, flow).compiled,
    };
    errors.append(&mut compiled.errors);
    super::renamed::annotate(&mut errors);
    compiled.errors = errors;
    compiled
}

/// How an error starts that leaves out all of `keys`.
const WHOLE_SECTION: &str = "keys section rejected: ";

/// Compiles a preset file over the preset it builds on, as if it were the
/// whole configuration, so its mistakes leave out no more than a person's own
/// would. Returns what is left of it, to go under the person's keys, and what
/// was wrong with it.
fn compile_preset(
    config: &crate::config::Config,
    file: &crate::config::PresetFile,
    base: Option<super::presets::Overlay>,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> (super::presets::Overlay, Vec<String>) {
    let alone = super::presets::alone(config, file);
    let (alone, mut renamed) = super::renamed::left_out(&alone);
    if !renamed.is_empty() {
        flow.rejected();
    }
    let mut settled = compile_layers(&alone, base, built_in, flow);
    // A mistake in the section as a whole left nothing of it in the keymap.
    // Under the person's keys it would take those with it.
    if settled
        .compiled
        .errors
        .iter()
        .any(|error| error.starts_with(WHOLE_SECTION))
    {
        settled.candidate.person.keys = None;
    }
    let overlay = super::presets::combined(
        &file.name,
        settled.candidate.overlay.as_ref(),
        &settled.candidate.person,
        &settled.compiled.keymap,
    );
    renamed.append(&mut settled.compiled.errors);
    (overlay, renamed)
}

pub(crate) fn motion_shorthand_diagnostic(
    config: &crate::config::Config,
    map: &Keymap,
) -> Option<String> {
    if !config.editor.selecting_motions_authored {
        return None;
    }
    let graph = map.mode_graph()?;
    let shorthand = if config.editor.selecting_motions {
        super::mode_graph::Motions::Select
    } else {
        super::mode_graph::Motions::Move
    };
    let conflicts = graph
        .motion_shorthand_modes
        .iter()
        .filter_map(|name| {
            if !graph.property_is_configured(name, "motions") {
                return None;
            }
            let motions = graph.motions(graph.id(name)?);
            (motions != shorthand).then(|| {
                format!(
                    "{} ({})",
                    super::table_section::property_path(name, "motions"),
                    motions.name()
                )
            })
        })
        .collect::<Vec<_>>();
    (!conflicts.is_empty()).then(|| {
        format!(
            "{} overrides the conflicting editor.selecting_motions shorthand ({})",
            conflicts.join(", "),
            shorthand.name()
        )
    })
}

/// One configuration to try: a preset under the person's own sections, or
/// under what is left of them once a fuller candidate was rejected.
struct Candidate {
    person: crate::config::Config,
    /// The `modes`, `buffer-types` and `keys` a preset layers over the Runyte
    /// preset. `None` is the Runyte preset itself.
    overlay: Option<super::presets::Overlay>,
    /// Single modes or buffer types were left out already.
    narrowed: bool,
}

/// The person's sections a candidate is rejected for, from the one that most
/// often breaks a preset to the one that holds its selection.
#[derive(Clone, Copy, PartialEq)]
enum Blame {
    Modes,
    Bind,
    Keys,
}

/// Why a candidate cannot be used.
struct Rejection {
    blame: Blame,
    reasons: Vec<String>,
    /// What else was wrong with it.
    errors: Vec<String>,
}

/// A keymap that can be used, and what it was compiled from.
struct Settled {
    compiled: CompiledKeymap,
    candidate: Candidate,
}

/// Compiles the person's sections over the preset they select. A mistake that
/// cannot be confined to the entry that has it leaves out the section it is
/// in, and the preset keeps working without that section. The Runyte preset
/// replaces another one only when that cannot be used even on its own.
fn compile_layers(
    config: &crate::config::Config,
    overlay: Option<super::presets::Overlay>,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> Settled {
    let mut config = config.clone();
    let mut errors = remove_unnamed_tables(&mut config);
    let candidate = Candidate {
        person: config.clone(),
        overlay,
        narrowed: false,
    };
    let mut settled = settle(candidate, &config, built_in, flow);
    settled.compiled.errors.append(&mut errors);
    settled
}

/// Removes the `bind` tables whose names no mode can have, and reports them.
/// Every other table names a mode, which the mode graph then includes.
fn remove_unnamed_tables(config: &mut crate::config::Config) -> Vec<String> {
    let Some(Value::Mapping(bind)) = config.keys.as_mut().and_then(|keys| keys.get_mut("bind"))
    else {
        return Vec::new();
    };
    let mut errors = Vec::new();
    let names_path = super::table_section::keys_path;
    bind.retain(|name, _| {
        let error = match name {
            Value::String(name) => super::mode_graph::valid_name(name)
                .err()
                .map(|reason| format!("{}: {reason}", names_path(name))),
            Value::Number(name) => Some(format!(
                "{}: table names must be strings",
                names_path(&name.to_string())
            )),
            Value::Bool(name) => Some(format!(
                "{}: table names must be strings",
                names_path(&name.to_string())
            )),
            _ => Some(format!(
                "{}: table names must be strings",
                super::table_section::ALL_KEYS
            )),
        };
        let valid = error.is_none();
        errors.extend(error);
        valid
    });
    errors
}

/// `candidate`, or the fullest one after it that gives a usable keymap, with
/// what was wrong with each one before it.
fn settle(
    candidate: Candidate,
    config: &crate::config::Config,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> Settled {
    let rejection = match candidate.compile(built_in, flow) {
        Err(rejection) => rejection,
        Ok(compiled) => {
            // The person's modes can give the text Normal role a mode with no
            // way to the command palette to repair the configuration. Removing
            // that key from the preset's own mode is a choice, but the modes
            // are to blame if they change what that mode binds, or if the key
            // is back without them.
            if candidate.has_modes() && !super::actions::reaches_command_palette(&compiled.keymap) {
                let (next, left_out) = candidate.without(Blame::Modes, config);
                let fallback = settle(next, config, built_in, flow);
                if text_normal_tables(&fallback.compiled.keymap)
                    != text_normal_tables(&compiled.keymap)
                    || super::actions::reaches_command_palette(&fallback.compiled.keymap)
                {
                    flow.rejected();
                    let reason =
                        "the text buffer type's Normal-role mode has no open-command-palette";
                    return fallback.after(&left_out, vec![reason.into()], compiled.errors);
                }
            }
            let failures = flow.reusing(&compiled.keymap, built_in);
            if failures.is_empty() {
                return Settled {
                    compiled,
                    candidate,
                };
            }
            // Without the modes, the keys rejected for a mode's `after-each`
            // work again. A key with a mistake of its own is still named.
            let mut errors = compiled.errors;
            if candidate.has_modes() {
                errors.retain(|error| !error.contains(": step after-each."));
            }
            let mistakes = mistakes(&failures, &compiled.keymap);
            if let Some((next, mut named)) = candidate.without_named(&mistakes, built_in) {
                flow.rejected();
                let mut settled = settle(next, config, built_in, flow);
                settled.report(&mut named, errors);
                return settled;
            }
            Rejection {
                blame: Blame::Modes,
                reasons: bounded(mistakes.iter().map(Mistake::text).collect(), 0),
                errors,
            }
        }
    };
    flow.rejected();
    if candidate.is_built_in() {
        // Nothing is left to leave out: the embedded preset is at fault.
        return Settled {
            compiled: CompiledKeymap {
                keymap: Arc::new(built_in.clone()),
                errors: rejection.reasons,
            },
            candidate,
        };
    }
    let (next, left_out) = candidate.without(rejection.blame, config);
    settle(next, config, built_in, flow).after(&left_out, rejection.reasons, rejection.errors)
}

/// The binding tables a text buffer's Normal mode reads, in order.
fn text_normal_tables(map: &Keymap) -> Vec<&str> {
    map.mode_graph()
        .and_then(|graph| {
            let normal = graph.role_mode("text", super::mode_graph::EditingRole::Normal)?;
            Some(
                graph
                    .binding_chain(normal)
                    .filter_map(|id| Some(graph.get(id)?.name()))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

impl Settled {
    /// Reports the candidate this one replaces: first what was left out and
    /// which preset is in use, then the errors of both.
    fn after(mut self, left_out: &str, reasons: Vec<String>, errors: Vec<String>) -> Self {
        let used = if self.compiled.keymap.defaults_disabled && self.candidate.overlay.is_none() {
            "the rest of your keys kept".to_owned()
        } else {
            format!("{} preset restored", self.candidate.preset())
        };
        let mut first = reasons
            .into_iter()
            .map(|reason| format!("{left_out} rejected; {used}: {reason}"))
            .collect();
        self.report(&mut first, errors);
        self
    }

    fn report(&mut self, first: &mut Vec<String>, errors: Vec<String>) {
        let own = std::mem::take(&mut self.compiled.errors);
        self.compiled.errors.append(first);
        for error in own.into_iter().chain(errors) {
            if !self.compiled.errors.contains(&error) {
                self.compiled.errors.push(error);
            }
        }
    }
}

impl Candidate {
    /// The preset it is built on, as messages name it.
    fn preset(&self) -> &str {
        self.overlay
            .as_ref()
            .map_or("Runyte", |overlay| &overlay.name)
    }

    fn has_modes(&self) -> bool {
        self.person.modes.is_some() || self.person.buffer_types.is_some()
    }

    fn is_built_in(&self) -> bool {
        self.overlay.is_none() && !self.has_modes() && self.person.keys.is_none()
    }

    fn compile(
        &self,
        built_in: &Keymap,
        flow: &mut FlowCheck,
    ) -> Result<CompiledKeymap, Rejection> {
        let person = &self.person;
        let config = super::presets::layer(person, self.overlay.as_ref());
        let empty = Value::Mapping(Mapping::new());
        let section = config.keys.as_ref().unwrap_or(&empty);
        let graph = |bind| {
            super::named::configure_graph(
                built_in,
                config.modes.as_ref(),
                person.modes.as_ref(),
                config.buffer_types.as_ref(),
                bind,
                Some(&person.key_sources),
            )
        };
        let mut base = graph(section.get("bind")).map_err(|reason| Rejection {
            // The tables of `bind` add modes to the graph too.
            blame: if graph(None).is_ok() {
                Blame::Bind
            } else {
                Blame::Modes
            },
            reasons: vec![reason],
            errors: Vec::new(),
        })?;
        if (self.overlay.is_some() || self.has_modes())
            && let Some(tables) = &mut base.overrides.1
        {
            Arc::make_mut(tables).person = Some(Arc::new(super::named::Person {
                modes: person.modes.clone(),
                buffer_types: person.buffer_types.clone(),
                bind: person
                    .keys
                    .as_ref()
                    .and_then(|keys| keys.get("bind"))
                    .cloned(),
                preset: self.overlay.clone(),
            }));
        }
        let compiled = compile_checked(section, &base, flow);
        if let Some(overlay) = &self.overlay {
            let starts = |prefix| {
                compiled
                    .errors
                    .iter()
                    .any(|error| error.starts_with(prefix))
            };
            let binds_none = !compiled
                .keymap
                .bindings()
                .iter()
                .any(|binding| binding.configured_actions);
            // A preset from a file may bind no keys, or so few that the person
            // removed them all, so there it takes an error as well.
            let all_bindings = format!("{} rejected: ", super::table_section::ALL_KEYS);
            if starts(WHOLE_SECTION)
                || (binds_none && (overlay.file_keys.is_none() || starts(&all_bindings)))
            {
                return Err(lost_preset(compiled.errors));
            }
        }
        Ok(compiled)
    }

    /// This candidate without the modes and buffer types the mistakes name, and
    /// the errors that say what is left out. Tried once, so a mistake that
    /// moves elsewhere leaves out the rest.
    fn without_named(
        &self,
        mistakes: &[Mistake],
        built_in: &Keymap,
    ) -> Option<(Self, Vec<String>)> {
        use super::named::Section;
        if self.narrowed {
            return None;
        }
        let mut person = self.person.clone();
        let mut removed = Vec::new();
        for entry in mistakes.iter().flat_map(|mistake| &mistake.named) {
            let section = match entry.0 {
                Section::Modes => &mut person.modes,
                Section::BufferTypes => &mut person.buffer_types,
            };
            if let Some(Value::Mapping(entries)) = section
                && entries.remove(entry.1.as_str()).is_some()
            {
                removed.push(entry);
            }
        }
        if removed.is_empty() {
            return None;
        }
        // A `bind` table would declare the mode again, without the keys it
        // inherits, and the buffer types that use the mode would lose those.
        let mut dependents = Vec::new();
        for (_, mode) in removed.iter().filter(|(section, mode)| {
            *section == Section::Modes && !self.presets_mode(mode, built_in)
        }) {
            let mut left_out = |entry: String| {
                dependents.push(format!("{entry} rejected: table {mode:?} was left out"));
            };
            if let Some(Value::Mapping(types)) = &mut person.buffer_types {
                types.retain(|kind, roles| {
                    // One name alone stands for the Normal role.
                    let names = |role: &Value| role.as_str() == Some(mode);
                    let uses = names(roles)
                        || roles
                            .as_mapping()
                            .is_some_and(|roles| roles.values().any(names));
                    if uses {
                        let kind = kind.as_str().unwrap_or_default();
                        left_out(format!("{}.{kind}", Section::BufferTypes.name()));
                    }
                    !uses
                });
            }
            // The keys are part of the table that was just named as rejected,
            // so they go with it and need no line of their own.
            if let Some(Value::Mapping(tables)) =
                person.keys.as_mut().and_then(|keys| keys.get_mut("bind"))
            {
                tables.remove(mode.as_str());
            }
        }
        for section in [&mut person.modes, &mut person.buffer_types] {
            if section
                .as_ref()
                .and_then(Value::as_mapping)
                .is_some_and(Mapping::is_empty)
            {
                *section = None;
            }
        }
        // The first error of each entry comes before the limit, so every entry
        // that is left out is named.
        let mut named = HashSet::new();
        let (mut lines, others): (Vec<_>, Vec<_>) = mistakes
            .iter()
            .filter(|mistake| !mistake.named.is_empty())
            .partition(|mistake| {
                mistake.named.iter().fold(false, |new, (section, name)| {
                    named.insert((section.name(), name)) || new
                })
            });
        let shown = lines.len();
        lines.extend(others);
        let mut lines = bounded(
            lines.into_iter().filter_map(Mistake::named).collect(),
            shown,
        );
        lines.extend(dependents);
        let next = Self {
            person,
            overlay: self.overlay.clone(),
            narrowed: true,
        };
        Some((next, lines))
    }

    /// Whether `mode` is there without the person's configuration.
    fn presets_mode(&self, mode: &str, built_in: &Keymap) -> bool {
        built_in
            .mode_graph()
            .is_some_and(|graph| graph.id(mode).is_some())
            || self.overlay.as_ref().is_some_and(|overlay| {
                [overlay.document.get("modes"), overlay.bind()]
                    .into_iter()
                    .flatten()
                    .any(|section| section.get(mode).is_some())
            })
    }

    /// The candidate to try next, and what it leaves out: the blamed section,
    /// or the first after it that is there. Once a layered preset fails
    /// without any of them, all of them apply to the Runyte preset instead.
    fn without(&self, blame: Blame, config: &crate::config::Config) -> (Self, String) {
        let mut next = Self {
            person: self.person.clone(),
            overlay: self.overlay.clone(),
            narrowed: self.narrowed,
        };
        if blame == Blame::Modes && self.has_modes() {
            next.person.modes = None;
            next.person.buffer_types = None;
            return (next, "table properties".into());
        }
        if blame != Blame::Keys
            && let Some(Value::Mapping(keys)) = &mut next.person.keys
            && keys.remove("bind").is_some()
        {
            return (next, super::table_section::ALL_KEYS.into());
        }
        if next.person.keys.take().is_some() {
            return (next, "keys section".into());
        }
        next.person = config.clone();
        next.overlay = None;
        next.narrowed = false;
        (next, format!("{} preset", self.preset()))
    }
}

/// The compiler dropped every key a layered preset binds, which leaves the
/// modes it starts in without any. Its own error says which section did it.
fn lost_preset(mut errors: Vec<String>) -> Rejection {
    let cause = errors.iter().enumerate().find_map(|(index, error)| {
        if let Some(reason) = error.strip_prefix(WHOLE_SECTION) {
            return Some((index, Blame::Keys, reason.to_owned()));
        }
        let reason = error
            .strip_prefix(super::table_section::ALL_KEYS)
            .and_then(|rest| rest.strip_prefix(" rejected: "))?;
        // Any other reason is a conflict, which the modes can cause as well.
        let whole = reason.starts_with("expected ") || reason.starts_with("at most ");
        let blame = if whole { Blame::Bind } else { Blame::Modes };
        Some((index, blame, reason.to_owned()))
    });
    let (blame, reason) = match cause {
        Some((index, blame, reason)) => {
            errors.remove(index);
            (blame, reason)
        }
        None => (
            Blame::Modes,
            "none of the preset's keys could be kept".into(),
        ),
    };
    Rejection {
        blame,
        reasons: vec![reason],
        errors,
    }
}

/// Every key that fails in the same mode at the same step.
struct Mistake {
    /// The person's modes and buffer types it comes from, if it is in them.
    named: Vec<(super::named::Section, String)>,
    example: String,
    in_text: bool,
    keys: HashSet<usize>,
}

impl Mistake {
    fn text(&self) -> String {
        let more = match self.keys.len() - 1 {
            0 => String::new(),
            more => format!("; and {more} more key{}", plural(more)),
        };
        format!("{}{more}", self.example)
    }

    fn named(&self) -> Option<String> {
        let names = self
            .named
            .iter()
            .map(|(section, name)| section.path(name))
            .collect::<Vec<_>>();
        (!names.is_empty()).then(|| format!("{} rejected: {}", names.join(" and "), self.text()))
    }
}

/// One mistake in a mode fails every key that meets it, in every buffer type.
/// They are rejected together, so one of them stands for all.
fn mistakes(failures: &[super::flow::Failure], map: &Keymap) -> Vec<Mistake> {
    let Some(tables) = &map.overrides.1 else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut positions = HashMap::new();
    for failure in failures {
        // The modes that inherit a program share its mistakes. What follows
        // names the buffer type, which is not part of the mistake either.
        let mode = tables.mistaken_mode(failure);
        let step = failure
            .reason
            .split_once(" is unavailable in ")
            .map_or(failure.reason.as_str(), |(step, _)| step);
        let position = *positions.entry((mode, step)).or_insert_with(|| {
            found.push(Mistake {
                named: tables.person_sections(failure),
                example: String::new(),
                in_text: false,
                keys: HashSet::new(),
            });
            found.len() - 1
        });
        let mistake = &mut found[position];
        mistake.keys.insert(failure.binding);
        let in_text = failure.kind == "text";
        if mistake.example.is_empty() || (in_text && !mistake.in_text) {
            mistake.example = failure.message(map);
            mistake.in_text = in_text;
        }
    }
    found
}

/// At most eight lines, or the first `least` of them if those are more.
fn bounded(mut lines: Vec<String>, least: usize) -> Vec<String> {
    let limit = least.max(8);
    if lines.len() > limit {
        let more = lines.len() - limit;
        lines.truncate(limit);
        let last = lines.last_mut().expect("at least one line");
        last.push_str(&format!("; and {more} more mistake{}", plural(more)));
    }
    lines
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

/// Compiles a `keys` section for one built-in keymap variant. Invalid entries
/// are rejected independently and the returned keymap is always usable. Its
/// `bind`, removed in 0.6, is reported and not read: keys go in `tables`,
/// which [`compile_configuration`] reads.
pub fn compile(section: &Value, built_in: &Keymap) -> CompiledKeymap {
    if section.get("bind").is_none() {
        return compile_section(section, built_in);
    }
    let mut members = section.as_mapping().cloned().unwrap_or_default();
    members.remove("bind");
    let mut compiled = compile_section(&Value::Mapping(members), built_in);
    compiled
        .errors
        .insert(0, super::table_section::REMOVED_BIND.into());
    compiled
}

/// [`compile`] for a `keys` section in the compiler's shape, with the keys of
/// each table under `bind` (see `keymap::table_section`).
pub(crate) fn compile_section(section: &Value, built_in: &Keymap) -> CompiledKeymap {
    let mut flow = FlowCheck::verifying();
    // A configured keymap has its own sections and preset in it already. They
    // are no part of this section.
    if let Some(tables) = &built_in.overrides.1
        && tables.person.is_some()
    {
        let mut built_in = built_in.clone();
        let mut tables = (**tables).clone();
        tables.person = None;
        built_in.overrides.1 = Some(Arc::new(tables));
        return compile_checked(section, &built_in, &mut flow);
    }
    compile_checked(section, built_in, &mut flow)
}

fn compile_checked(section: &Value, built_in: &Keymap, flow: &mut FlowCheck) -> CompiledKeymap {
    let mut errors = Vec::new();
    let expanded = match super::named::configure_graph(
        built_in,
        None,
        None,
        None,
        section.get("bind"),
        None,
    ) {
        Ok(map) => map,
        Err(reason) => {
            errors.push(format!("table properties rejected: {reason}"));
            built_in.clone()
        }
    };
    let built_in = &expanded;
    let Some(mut parsed) = parse_section(section, &mut errors) else {
        return CompiledKeymap {
            keymap: Arc::new(built_in.clone()),
            errors,
        };
    };
    // These owners do not inherit the leader. Their ownership policy can be
    // checked before namespace resolution; all UI diagnostics are reported once
    // after the final leader is known.
    let input_policy = super::ui::compile(section.get("ui"), built_in.leader(), &mut Vec::new());
    let defer_policy = input_policy.input_policy_configured();
    // Reported only if the defaults do stay out: a rejected `preset: null`
    // compiles again with these rebinds applied.
    let ignored_rebinds = if parsed.standalone {
        parsed
            .rebinds
            .drain(..)
            .map(|rule| {
                format!(
                    "rebind {:?} ignored: keys.preset is null, so there is no built-in binding to move",
                    rule.source
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    admit_rebinds(&mut parsed, built_in, &mut errors);
    // Without the defaults, the prefixes are resolved against what is left of
    // the keymap, so a leader may take a key only a dropped default used.
    let stripped;
    let base = if parsed.standalone {
        // A moved prefix may take a key only a dropped default used.
        let prefixes = super::actions::Prefixes::new(
            parsed.leader.as_ref().map(|(_, stroke)| *stroke),
            parsed.window.as_ref().map(|(_, stroke)| *stroke),
        );
        stripped = super::actions::without_defaults(built_in.clone(), prefixes);
        &stripped
    } else {
        built_in
    };

    let mut active = parsed
        .rebinds
        .iter()
        .map(|rule| rule.source.clone())
        .collect::<HashSet<_>>();
    let mut leader_active = parsed.leader.is_some();
    let mut window_active = parsed.window.is_some();
    let mut passes = 0;
    let resolution = loop {
        passes += 1;
        let candidate = resolve(&parsed, &active, leader_active, window_active, base);
        if let Some(sequence) = candidate
            .bindings
            .iter()
            .flat_map(|binding| {
                [
                    &binding.sequence,
                    binding.alias.as_ref().unwrap_or(&binding.sequence),
                ]
            })
            .chain(
                candidate
                    .namespaces
                    .iter()
                    .map(|namespace| &namespace.sequence),
            )
            .find(|sequence| sequence.len() > MAX_SEQUENCE_KEYS)
        {
            errors.clear();
            errors.push(format!(
                "keys section rejected: resolved sequence {sequence} exceeds the {MAX_SEQUENCE_KEYS}-key limit"
            ));
            return CompiledKeymap {
                keymap: Arc::new(built_in.clone()),
                errors,
            };
        }
        let mut violations = validate::with_input_policy(
            &candidate.bindings,
            &candidate.namespaces,
            built_in.all_context_actions(),
            &base.overrides,
            (!defer_policy).then_some(&input_policy),
        );
        // A namespace whose defaults are gone may still be continued by
        // `bind`, which prunes it afterwards; until then it is not a conflict.
        if parsed.standalone {
            violations.retain(|violation| {
                violation.kind != validate::ViolationKind::NamespaceUnreachable
            });
        }
        // A configured mode graph can give a role a mode that inherits none
        // of a namespace's keys, as a preset of its own does. Only a namespace
        // that mode reached before remapping was emptied by a rebind or a
        // moved prefix. Otherwise `bind` may still continue it, and `apply`
        // prunes it if it does not, as it does without the defaults.
        violations.retain(|violation| {
            if violation.kind != validate::ViolationKind::NamespaceUnreachable {
                return true;
            }
            let Some(default) = default_namespace(&candidate, violation, base) else {
                return false;
            };
            if !base
                .bindings_for_scope(violation.mode, violation.scope)
                .any(|binding| {
                    binding.sequence != default && binding.sequence.starts_with(&default)
                })
            {
                return false;
            }
            let mut provenance = unreachable_namespace_provenance(&candidate, violation, base);
            for sequence in &violation.sequences {
                if let Some(source) = candidate.provenance.get(sequence) {
                    provenance.merge(source);
                }
            }
            !provenance.rebinds.is_empty() || provenance.leader || provenance.window
        });
        // Nothing need be under the leader or window yet, so a key a special
        // view uses on its own would conflict only once `bind` continued the
        // prefix, and `apply` would then reject each entry, not the prefix.
        if violations.is_empty() {
            let executable = |prefix: KeyStroke, modes: &[Mode]| {
                candidate.bindings.iter().find(|binding| {
                    binding.sequence.as_slice() == [prefix]
                        && modes.iter().any(|&mode| binding.is_active_in(mode))
                })
            };
            let modal = [Mode::Normal, Mode::Select];
            let all = [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace];
            if window_active
                && let Some(binding) = executable(candidate.window, &all)
                && !(candidate.window == base.window_prefix()
                    && base.bindings().iter().any(|original| {
                        original.sequence == binding.sequence
                            && original.binding_mode == binding.binding_mode
                            && original.program == binding.program
                    }))
            {
                window_active = false;
                errors.push(format!(
                    "window prefix rejected; the default Ctrl-w prefix was restored: {} is executable in {:?}",
                    binding.sequence, binding.scope
                ));
                continue;
            }
            if leader_active && let Some(binding) = executable(candidate.leader, &modal) {
                leader_active = false;
                errors.push(format!(
                    "leader prefix rejected; the default Space prefix was restored: {} is executable in {:?}",
                    binding.sequence, binding.scope
                ));
                continue;
            }
        }
        if violations.is_empty() {
            break candidate;
        }

        let mut provenance = Provenance::default();
        for violation in &violations {
            for sequence in &violation.sequences {
                if let Some(source) = candidate.provenance.get(sequence) {
                    provenance.merge(source);
                }
            }
            if violation.kind == validate::ViolationKind::NamespaceUnreachable {
                provenance.merge(&unreachable_namespace_provenance(
                    &candidate, violation, base,
                ));
            }
        }
        if let Some(rule) = provenance.rebinds.iter().min().cloned() {
            active.remove(&rule);
            let details = summarize_violations(&violations);
            let target = parsed
                .rebinds
                .iter()
                .find(|candidate| candidate.source == rule)
                .map(|candidate| candidate.target.as_str())
                .unwrap_or_default();
            errors.push(format!("rebind {rule:?} -> {target:?} rejected: {details}"));
        } else if provenance.window && window_active {
            window_active = false;
            errors.push(format!(
                "window prefix rejected; the default Ctrl-w prefix was restored: {}",
                violations[0].message
            ));
        } else if provenance.leader && leader_active {
            leader_active = false;
            errors.push(format!(
                "leader prefix rejected; the default Space prefix was restored: {}",
                violations[0].message
            ));
        } else {
            // This is a built-in invariant failure, not a reader error. Keep
            // the editor usable and make the problem visible.
            errors.push(format!(
                "configured keymap could not be validated: {}",
                violations[0].message
            ));
            return CompiledKeymap {
                keymap: Arc::new(built_in.clone()),
                errors,
            };
        }
        if passes > parsed.rebinds.len() + 2 {
            errors.push("configured keymap exceeded its bounded resolution passes".to_owned());
            return CompiledKeymap {
                keymap: Arc::new(built_in.clone()),
                errors,
            };
        }
    };

    // Help and tutorials name default sequences whose bindings may be gone,
    // so without the defaults their spellings still come from the whole
    // built-in keymap, under the same prefixes.
    let complete = parsed
        .standalone
        .then(|| resolve(&parsed, &active, leader_active, window_active, built_in));
    let spelling = match &complete {
        Some(complete) => complete.spelling.clone(),
        None => resolution.spelling,
    };
    let mut keymap = Keymap::with_namespaces(resolution.bindings, resolution.namespaces)
        .expect("the configured-keymap validator rejected every duplicate")
        .with_context_actions(built_in.all_context_actions().to_vec())
        .with_fast_pane_keys_enabled(built_in.fast_pane_keys())
        .with_spelling_metadata(resolution.leader, resolution.window, spelling);
    keymap.defaults_disabled = parsed.standalone;
    keymap.macros = super::macros::compile(section.get("macros"), &mut errors);
    keymap.overrides = base.overrides.clone();
    keymap.rebuild_lookup_index();
    keymap.ui = super::ui::compile(section.get("ui"), keymap.leader(), &mut errors);
    let keymap = if keymap.overrides.1.is_some() {
        super::named::apply(section.get("bind"), keymap, &mut errors, defer_policy, flow)
    } else {
        super::actions::apply(section.get("bind"), keymap, &mut errors, defer_policy)
    };
    if parsed.standalone
        && let Some(missing) = super::actions::missing_way_out(&keymap)
    {
        // A keymap that cannot be left would lock someone out of the editor
        // they need to repair it, so the built-in bindings stay underneath.
        let mut overlay = section.as_mapping().cloned().unwrap_or_default();
        overlay.remove("preset");
        let mut compiled = compile_checked(&Value::Mapping(overlay), built_in, flow);
        // What went wrong without the defaults often explains what is
        // missing, as when the entry meant to reach the palette was rejected.
        let mut reported = vec![format!(
            "preset: null rejected: no table has {missing}; the built-in bindings were kept"
        )];
        reported.extend(
            errors
                .into_iter()
                .filter(|error| !compiled.errors.contains(error)),
        );
        reported.append(&mut compiled.errors);
        compiled.errors = reported;
        return compiled;
    }
    errors.extend(ignored_rebinds);
    let mut keymap = match complete {
        Some(complete) => {
            super::actions::name_scoped_prefixes(keymap, &complete.namespaces, defer_policy)
        }
        None => keymap,
    };
    keymap.pointer = super::pointer_actions::compile(section.get("pointer"), &mut errors);
    if section.get("scopes").is_some() {
        errors.push(
            "keys.scopes was removed in 0.5; use tables.<mode>.bind and buffer-types role maps"
                .into(),
        );
    }
    if defer_policy {
        let conflict = keymap.ui().input_policy_conflict().or_else(|| {
            validate::with_input_policy(
                &keymap.bindings,
                &keymap.namespaces,
                &keymap.context_actions,
                &keymap.overrides,
                Some(keymap.ui()),
            )
            .first()
            .map(|violation| violation.message.clone())
        });
        if let Some(conflict) = conflict {
            // One bounded retry under the factory policy. Recompile from the
            // source so edits depending on released keys are validated again;
            // unrelated UI owners and binding edits retain their usual rollback.
            let mut retry = section.clone();
            if let Some(ui) = retry.get_mut("ui").and_then(Value::as_mapping_mut) {
                ui.remove("grammar-prefix");
                ui.remove("key-hints");
            }
            let mut compiled = compile_checked(&retry, built_in, flow);
            compiled.errors.insert(
                0,
                format!("ui.grammar-prefix/ui.key-hints rejected; defaults restored: {conflict}"),
            );
            return compiled;
        }
    }
    CompiledKeymap {
        keymap: Arc::new(keymap),
        errors,
    }
}

fn parse_section(section: &Value, errors: &mut Vec<String>) -> Option<Parsed> {
    let Value::Mapping(mapping) = section else {
        errors.push("keys section rejected: expected a mapping".to_owned());
        return None;
    };
    for key in mapping.keys() {
        let Some(key) = key.as_str() else {
            errors.push("keys section rejected: member names must be strings".to_owned());
            return None;
        };
        if !matches!(
            key,
            "preset"
                | "leader"
                | "window"
                | "rebind"
                | "bind"
                | "macros"
                | "defaults"
                | "pointer"
                | "ui"
                | "scopes"
        ) {
            errors.push(format!("keys section rejected: unknown member {key:?}"));
            return None;
        }
    }

    let string = |name: &str| -> Result<Option<String>, String> {
        match mapping.get(Value::String(name.to_owned())) {
            None => Ok(None),
            Some(Value::String(value)) => Ok(Some(value.clone())),
            Some(_) => Err(format!("keys section rejected: {name} must be a string")),
        }
    };
    // An explicit null starts without a preset. A missing key is the Runyte
    // preset, so the two must not be confused.
    let standalone = match mapping.get(Value::String("preset".to_owned())) {
        None => false,
        Some(Value::Null) => true,
        Some(Value::String(name)) => {
            if !super::presets::NAMES.contains(&name.as_str()) {
                errors.push(format!(
                    "keys.preset: unknown preset {name:?}; Runyte preset used"
                ));
            }
            false
        }
        Some(_) => {
            errors
                .push("keys section rejected: preset must be the name of a preset or null".into());
            return None;
        }
    };
    if mapping.contains_key(Value::String("defaults".to_owned())) {
        errors.push(
            "keys.defaults was removed and is ignored; use keys.preset: null to start without a preset"
                .into(),
        );
    }
    let leader_source = match string("leader") {
        Ok(value) => value,
        Err(error) => {
            errors.push(error);
            return None;
        }
    };
    let window_source = match string("window") {
        Ok(value) => value,
        Err(error) => {
            errors.push(error);
            return None;
        }
    };

    let rebind_mapping = match mapping.get(Value::String("rebind".to_owned())) {
        None => Mapping::new(),
        Some(Value::Mapping(mapping)) => mapping.clone(),
        Some(_) => {
            errors.push(
                "keys section rejected: rebind must be a string-to-string mapping".to_owned(),
            );
            return None;
        }
    };
    if rebind_mapping.len() > MAX_REBINDS {
        errors.push(format!(
            "keys section rejected: rebind has {} entries; the limit is {MAX_REBINDS}",
            rebind_mapping.len()
        ));
        return None;
    }
    let mut ordered = BTreeMap::new();
    for (from, to) in rebind_mapping {
        let (Value::String(from), Value::String(to)) = (from, to) else {
            errors.push(
                "keys section rejected: rebind must be a string-to-string mapping".to_owned(),
            );
            return None;
        };
        ordered.insert(from, to);
    }
    if let Some((from, to)) = ordered.iter().find(|(from, to)| {
        from.split_whitespace().count() > MAX_SEQUENCE_KEYS
            || to.split_whitespace().count() > MAX_SEQUENCE_KEYS
    }) {
        errors.clear();
        errors.push(format!(
            "keys section rejected: rebind {from:?} -> {to:?} exceeds the {MAX_SEQUENCE_KEYS}-key sequence limit"
        ));
        return None;
    }

    let mut parsed = Parsed {
        standalone,
        ..Parsed::default()
    };
    if let Some(source) = leader_source {
        match parse_named_prefix("leader", &source, false) {
            Ok(key) => parsed.leader = Some((source, key)),
            Err(error) => errors.push(error),
        }
    }
    if let Some(source) = window_source {
        match parse_named_prefix("window", &source, true) {
            Ok(key) => parsed.window = Some((source, key)),
            Err(error) => errors.push(error),
        }
    }
    for (from_source, to_source) in ordered {
        match parse_rebind(&from_source, &to_source) {
            Ok(rule) => parsed.rebinds.push(rule),
            Err(error) => errors.push(format!("rebind {from_source:?} rejected: {error}")),
        }
    }
    let mut canonical_sources = HashMap::new();
    parsed.rebinds.retain(|rule| {
        if let Some(previous) = canonical_sources.insert(rule.from.clone(), rule.source.clone()) {
            errors.push(format!(
                "rebind {:?} rejected: it duplicates the default sequence already written as {:?}",
                rule.source, previous
            ));
            false
        } else {
            true
        }
    });
    Some(parsed)
}

fn parse_named_prefix(name: &str, source: &str, window: bool) -> Result<KeyStroke, String> {
    let sequence =
        KeySequence::parse(source).map_err(|error| format!("{name} rejected: {error}"))?;
    if sequence.len() != 1 {
        return Err(format!("{name} rejected: it must be exactly one key"));
    }
    let key = sequence.as_slice()[0];
    if window
        && matches!(
            key,
            KeyStroke {
                code: KeyCode::Char(_),
                modifiers: Modifiers::NONE
            }
        )
    {
        return Err(
            "window rejected: an unmodified character would consume ordinary text input".to_owned(),
        );
    }
    Ok(key)
}

fn parse_rebind(from_source: &str, to_source: &str) -> Result<Rebind, String> {
    if from_source
        .split_whitespace()
        .any(|part| matches!(part, "Leader" | "Window"))
    {
        return Err(
            "the left side uses default spellings; write Space or Ctrl-w instead".to_owned(),
        );
    }
    let from = KeySequence::parse(from_source)?;
    let mut to = Vec::new();
    for token in to_source.split_whitespace() {
        to.push(match token {
            "Leader" => TargetKey::Leader,
            "Window" => TargetKey::Window,
            _ => TargetKey::Key(KeyStroke::parse(token)?),
        });
    }
    if to.is_empty() {
        return Err("the right side cannot be empty".to_owned());
    }
    Ok(Rebind {
        source: from_source.to_owned(),
        target: to_source.to_owned(),
        from,
        to,
    })
}

fn admit_rebinds(parsed: &mut Parsed, built_in: &Keymap, errors: &mut Vec<String>) {
    let aliases = built_in
        .bindings()
        .iter()
        .filter_map(|binding| binding.alias.as_ref())
        .cloned()
        .collect::<HashSet<_>>();
    parsed.rebinds.retain(|rule| {
        let reject = if rule.from == KeySequence::from(Key::char(' ')) {
            Some("use keys.leader to move the bare Space prefix".to_owned())
        } else if rule.from == KeySequence::from(Key::ctrl('w')) {
            Some("use keys.window to move the bare Ctrl-w prefix".to_owned())
        } else {
            let is_alias = aliases.contains(&rule.from);
            let in_scope = matches!(rule.from.as_slice().first(), Some(key) if *key == Key::char(' ') || *key == Key::ctrl('w')) || is_alias;
            let matches = built_in.bindings().iter().any(|binding| {
                binding.sequence == rule.from || binding.sequence.starts_with(&rule.from)
            }) || is_alias;
            if !matches {
                Some("the left side matches no default binding, alias, or prefix".to_owned())
            } else if !in_scope {
                Some("the left side is outside the Space and Ctrl-w namespaces".to_owned())
            } else {
                None
            }
        };
        if let Some(reason) = reject {
            errors.push(format!("rebind {:?} rejected: {reason}", rule.source));
            false
        } else {
            true
        }
    });
}

fn resolve(
    parsed: &Parsed,
    active: &HashSet<String>,
    leader_active: bool,
    window_active: bool,
    built_in: &Keymap,
) -> Resolution {
    let leader = parsed
        .leader
        .as_ref()
        .filter(|_| leader_active)
        .map_or(Key::char(' '), |(_, key)| *key);
    let window = parsed
        .window
        .as_ref()
        .filter(|_| window_active)
        .map_or(Key::ctrl('w'), |(_, key)| *key);
    let rules = parsed
        .rebinds
        .iter()
        .filter(|rule| active.contains(&rule.source))
        .collect::<Vec<_>>();

    let rewrite = |default: &KeySequence, namespace: bool| -> (KeySequence, Provenance) {
        let matched = rules
            .iter()
            .filter(|rule| default.starts_with(&rule.from))
            .max_by_key(|rule| rule.from.len());
        let mut keys = Vec::new();
        let mut provenance = Provenance::default();
        if let Some(rule) = matched {
            provenance.rebinds.insert(rule.source.clone());
            for token in &rule.to {
                match token {
                    TargetKey::Key(key) => keys.push(*key),
                    TargetKey::Leader => {
                        keys.push(leader);
                        provenance.leader = leader_active;
                    }
                    TargetKey::Window => {
                        keys.push(window);
                        provenance.window = window_active;
                    }
                }
            }
            keys.extend_from_slice(&default.as_slice()[rule.from.len()..]);
        } else {
            keys.extend_from_slice(default.as_slice());
            if let Some(first) = keys.first_mut() {
                if *first == Key::char(' ') {
                    *first = leader;
                    provenance.leader = leader_active;
                } else if *first == Key::ctrl('w') && (namespace || default.len() > 1) {
                    *first = window;
                    provenance.window = window_active;
                }
            }
        }
        (KeySequence::new(keys), provenance)
    };

    let mut spelling = HashMap::new();
    let mut provenance_by_sequence: HashMap<KeySequence, Provenance> = HashMap::new();
    let mut provenance_by_default: HashMap<KeySequence, Provenance> = HashMap::new();
    let mut bindings = built_in.bindings().to_vec();
    for binding in &mut bindings {
        let default = binding.sequence.clone();
        let (rewritten, source) = rewrite(&default, false);
        spelling.insert(default.clone(), rewritten.clone());
        provenance_by_default
            .entry(default.clone())
            .or_default()
            .merge(&source);
        provenance_by_sequence
            .entry(rewritten.clone())
            .or_default()
            .merge(&source);
        binding.source_paths = source
            .rebinds
            .iter()
            .map(|name| vec!["rebind".into(), name.clone()])
            .collect();
        binding.source_paths.sort();
        if source.leader {
            binding.source_paths.push(vec!["leader".into()]);
        }
        if source.window {
            binding.source_paths.push(vec!["window".into()]);
        }
        binding.sequence = rewritten;
        if let Some(alias) = &mut binding.alias {
            let default = alias.clone();
            let (rewritten, source) = rewrite(&default, false);
            spelling.insert(default.clone(), rewritten.clone());
            provenance_by_default
                .entry(default.clone())
                .or_default()
                .merge(&source);
            provenance_by_sequence
                .entry(rewritten.clone())
                .or_default()
                .merge(&source);
            *alias = rewritten;
        }
    }
    let mut namespaces = built_in.namespaces().to_vec();
    for namespace in &mut namespaces {
        let default = namespace.sequence.clone();
        let (rewritten, source) = rewrite(&default, true);
        spelling.insert(default.clone(), rewritten.clone());
        provenance_by_default
            .entry(default.clone())
            .or_default()
            .merge(&source);
        provenance_by_sequence
            .entry(rewritten.clone())
            .or_default()
            .merge(&source);
        namespace.sequence = rewritten;
    }
    Resolution {
        bindings,
        namespaces,
        spelling,
        provenance: provenance_by_sequence,
        default_provenance: provenance_by_default,
        leader,
        window,
    }
}

/// The preset assignments an exported fragment will inherit after its two
/// named prefixes are applied. Reuse the compiler's rewrite without validation
/// or authored remaps; the exported assignments supply the final collision policy.
pub(super) fn export_base(map: &Keymap) -> Vec<Binding> {
    let parsed = Parsed {
        leader: Some((map.leader().to_string(), map.leader())),
        window: Some((map.window_prefix().to_string(), map.window_prefix())),
        ..Default::default()
    };
    resolve(
        &parsed,
        &HashSet::new(),
        true,
        true,
        &super::keymap_for(map.fast_pane_keys()),
    )
    .bindings
}

/// The default spelling of the namespace an unreachable-namespace violation
/// names in its remapped spelling.
fn default_namespace(
    resolution: &Resolution,
    violation: &validate::Violation,
    built_in: &Keymap,
) -> Option<KeySequence> {
    let effective_namespace = violation.sequences.first()?;
    built_in
        .namespaces()
        .iter()
        .zip(&resolution.namespaces)
        .find(|(default, effective)| {
            effective.scope == violation.scope
                && effective.modes.contains(&violation.mode)
                && effective.sequence == *effective_namespace
                && default.scope == effective.scope
        })
        .map(|(default, _)| default.sequence.clone())
}

fn unreachable_namespace_provenance(
    resolution: &Resolution,
    violation: &validate::Violation,
    built_in: &Keymap,
) -> Provenance {
    let Some(default_namespace) = default_namespace(resolution, violation, built_in) else {
        return Provenance::default();
    };

    let mut provenance = Provenance::default();
    for binding in built_in.bindings().iter().filter(|binding| {
        binding.is_active_in(violation.mode)
            && (binding.scope == BindingScope::Global || binding.scope == violation.scope)
            && binding.sequence != default_namespace
            && binding.sequence.starts_with(&default_namespace)
    }) {
        if let Some(source) = resolution.default_provenance.get(&binding.sequence) {
            provenance.merge(source);
        }
    }
    provenance
}

pub fn format_errors(errors: &[String]) -> String {
    if errors.len() <= MAX_REPORTED {
        return errors.join("\n");
    }
    let mut rendered = errors[..MAX_REPORTED].join("\n");
    rendered.push_str(&format!("\n… and {} more", errors.len() - MAX_REPORTED));
    rendered
}

/// Whether `errors` has `error`, or the same mistake with another number of
/// keys: the pane keys of the other variant can be among them.
pub(crate) fn has_mistake(errors: &[String], error: &str) -> bool {
    fn without_count(error: &str) -> &str {
        let counts = [" more key", " more keys", " more mistake", " more mistakes"];
        match error.rsplit_once("; and ") {
            Some((rest, more)) if counts.iter().any(|count| more.ends_with(count)) => {
                without_count(rest)
            }
            _ => error,
        }
    }
    errors
        .iter()
        .any(|other| without_count(other) == without_count(error))
}

pub fn rejected_entry_count<'a>(errors: impl IntoIterator<Item = &'a str>) -> usize {
    errors
        .into_iter()
        .map(|error| {
            if let Some((entry, _)) = error.split_once(" rejected:") {
                entry
            } else if error.starts_with("leader prefix rejected;") {
                "leader"
            } else if error.starts_with("window prefix rejected;") {
                "window"
            } else if error.starts_with("keys section rejected:")
                || error.starts_with("configured keymap")
            {
                "keys section"
            } else if let Some((section, _)) = error.split_once(" rejected; ") {
                section
            } else {
                error
            }
        })
        .collect::<HashSet<_>>()
        .len()
}

fn summarize_violations(violations: &[validate::Violation]) -> String {
    const DETAIL_LIMIT: usize = 3;
    let mut rendered = violations
        .iter()
        .take(DETAIL_LIMIT)
        .map(|violation| violation.message.as_str())
        .collect::<Vec<_>>()
        .join("; ");
    if violations.len() > DETAIL_LIMIT {
        rendered.push_str(&format!(
            "; and {} more conflict{}",
            violations.len() - DETAIL_LIMIT,
            plural(violations.len() - DETAIL_LIMIT)
        ));
    }
    rendered
}

#[cfg(test)]
mod tests {
    use crate::{
        command::{ColonCommand, Mode},
        keymap::{BindingScope, BindingTarget, Lookup, default_keymap},
    };

    use super::*;

    /// The smallest standalone keymap the editor accepts: a way to the
    /// command palette and a way back to Normal mode.
    const WAY_OUT: &str = "keys:\n  preset: null\ntables:\n  normal:\n    bind:\n      ':': open-command-palette\n  select:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  insert:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  replace:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n";

    /// Compiles `document`, a whole configuration, over `built_in`.
    fn compile_document(document: &Value, built_in: &Keymap) -> CompiledKeymap {
        let config: crate::config::Config = serde_yaml::from_value(document.clone()).unwrap();
        compile_configuration(&config, built_in)
    }

    /// Whether `keys.preset: null` took effect without complaint.
    fn standalone(compiled: &CompiledKeymap) -> bool {
        compiled.errors.is_empty() && exact(compiled, Mode::Normal, "w").is_none()
    }

    fn exact(compiled: &CompiledKeymap, mode: Mode, keys: &str) -> Option<BindingTarget> {
        match compiled
            .keymap
            .lookup(mode, &KeySequence::parse(keys).unwrap())
        {
            Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. } => {
                Some(binding.target)
            }
            Lookup::NoMatch | Lookup::Prefix(_) => None,
        }
    }

    #[test]
    fn without_defaults_only_the_configured_global_keys_remain() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["tables"]["normal"]["bind"]["h"] = Value::String("move-down".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);

        assert_eq!(
            exact(&compiled, Mode::Normal, "h"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::MoveDown
            ))
        );
        assert_eq!(exact(&compiled, Mode::Normal, "w"), None);
        assert_eq!(exact(&compiled, Mode::Insert, "Ctrl-w"), None);
        assert!(matches!(
            compiled
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Space").unwrap()),
            Lookup::NoMatch
        ));
        // What `bind` could never supply is still there: the reserved
        // context-action key and every scoped binding of a special buffer.
        assert_eq!(
            exact(&compiled, Mode::Normal, "Tab"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::CodeAction
            ))
        );
        for binding in default_keymap()
            .bindings()
            .iter()
            .filter(|binding| binding.scope != BindingScope::Global)
        {
            assert!(
                compiled.keymap.bindings().contains(binding),
                "{:?} {} lost",
                binding.scope,
                binding.sequence
            );
        }
    }

    #[test]
    fn without_defaults_a_keymap_that_cannot_be_left_keeps_the_defaults() {
        let value: Value = serde_yaml::from_str(
            "keys:\n  preset: null\ntables:\n  normal:\n    bind:\n      x: move-left\n",
        )
        .unwrap();
        let compiled = compile_document(&value, default_keymap());

        // `Ctrl-\\` still leaves the other modes, so only the palette is missing.
        assert_eq!(
            compiled.errors,
            [
                "preset: null rejected: no table has open-command-palette in normal; the built-in bindings were kept"
            ]
        );
        assert_eq!(
            exact(&compiled, Mode::Normal, "x"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::MoveLeft
            ))
        );
        assert!(exact(&compiled, Mode::Normal, "w").is_some());

        // Taking the terminal escape away as well leaves Insert with no exit.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["tables"]["insert"]["bind"] =
            serde_yaml::from_str("{ 'Ctrl-\\': null, Ctrl-4: null }").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(
            compiled.errors,
            [
                "preset: null rejected: no table has mode-enter normal in insert; the built-in bindings were kept"
            ]
        );
    }

    #[test]
    fn without_defaults_prefix_conflicts_are_reported_as_they_are() {
        // A leader and window on one key is the window's fault, as with the
        // defaults, rather than a reason to drop all of `bind`.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["leader"] = Value::String("Ctrl-a".into());
        value["keys"]["window"] = Value::String("Ctrl-a".into());
        value["tables"]["normal"]["bind"]["Leader h"] = Value::String("move-down".into());
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0].starts_with("window prefix rejected"),
            "{:?}",
            compiled.errors
        );
        assert_eq!(exact(&compiled, Mode::Normal, "w"), None);
        assert_eq!(
            exact(&compiled, Mode::Normal, "Ctrl-a h"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::MoveDown
            ))
        );

        // So is a leader a special view uses on its own, as Media uses `-`.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["leader"] = Value::String("-".into());
        value["tables"]["normal"]["bind"]["Leader f"] = Value::String("move-down".into());
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0].starts_with("leader prefix rejected"),
            "{:?}",
            compiled.errors
        );
        assert_eq!(
            exact(&compiled, Mode::Normal, "Space f"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::MoveDown
            ))
        );

        // When the rejected entry was the way out, the rejection says why.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["leader"] = Value::String("x".into());
        value["tables"]["normal"]["bind"] =
            serde_yaml::from_str("{ x: open-command-palette }").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(
            compiled.errors[0]
                .starts_with("preset: null rejected: no table has open-command-palette in normal"),
            "{:?}",
            compiled.errors
        );
        assert!(
            compiled.errors[1..]
                .iter()
                .any(|error| error.starts_with("tables.normal.bind.x:")),
            "{:?}",
            compiled.errors
        );
        assert!(exact(&compiled, Mode::Normal, "w").is_some());
    }

    #[test]
    fn without_defaults_the_user_guide_example_is_accepted() {
        // A Windows checkout may convert the guide to CRLF.
        let guide = crate::manual::USER_GUIDE.replace("\r\n", "\n");
        let section = &guide[guide.find("### Without the built-in keys").unwrap()..];
        let start = section.find("```yaml\n").unwrap() + "```yaml\n".len();
        let example = &section[start..start + section[start..].find("```").unwrap()];
        let config: crate::config::Config = serde_yaml::from_str(example).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        for (keys, command) in [
            ("Enter", crate::command::EditorCommand::InsertNewline),
            (
                "Backspace",
                crate::command::EditorCommand::DeleteCharBackward,
            ),
        ] {
            assert_eq!(
                exact(&compiled, Mode::Insert, keys),
                Some(BindingTarget::Editor(command))
            );
        }
    }

    #[test]
    fn without_defaults_the_terminal_escape_stays() {
        let compiled = compile_document(&serde_yaml::from_str(WAY_OUT).unwrap(), default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        // Escape belongs to the program inside a terminal; `Ctrl-\\` in both
        // its spellings is the only way out of its input.
        for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
            for keys in ["Ctrl-\\", "Ctrl-4"] {
                assert_eq!(
                    exact(&compiled, mode, keys),
                    Some(BindingTarget::Editor(
                        crate::command::EditorCommand::FitSelectionForNormalMode
                    )),
                    "{mode:?} {keys}"
                );
            }
        }
        assert_eq!(
            compiled.keymap.lookup_in(
                Mode::Insert,
                BindingScope::Terminal,
                &KeySequence::parse("Ctrl-\\").unwrap()
            ),
            compiled
                .keymap
                .lookup(Mode::Insert, &KeySequence::parse("Ctrl-\\").unwrap())
        );
    }

    #[test]
    fn without_defaults_terminals_keep_their_insert_keys() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["window"] = Value::String("Ctrl-a".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        let keymap = &compiled.keymap;
        // Nothing `bind` assigns reaches a terminal's input, so what the
        // terminal answered to through the global Insert keys stays there.
        assert!(keymap.terminal_clipboard_key(Key::ctrl('C')));
        let terminal = |keys: &str| match keymap.lookup_in(
            Mode::Insert,
            BindingScope::Terminal,
            &KeySequence::parse(keys).unwrap(),
        ) {
            Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. } => {
                Some(binding.target)
            }
            Lookup::NoMatch | Lookup::Prefix(_) => None,
        };
        assert_eq!(
            terminal("Ctrl-a h"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::FocusWindowLeft
            ))
        );
        assert_eq!(exact(&compiled, Mode::Insert, "Ctrl-a h"), None);
        assert_eq!(exact(&compiled, Mode::Insert, "Backspace"), None);
        // Keys a terminal sends to its program get no copy, so a window
        // prefix may still take one only a dropped Insert default used.
        assert_eq!(terminal("Ctrl-s"), None);
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["window"] = Value::String("Ctrl-s".into());
        value["tables"]["insert"]["bind"]["Window l"] = Value::String("pane-focus-right".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert_eq!(
            exact(&compiled, Mode::Insert, "Ctrl-s l"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::FocusWindowRight
            ))
        );
    }

    #[test]
    fn without_defaults_prefixes_take_keys_only_dropped_defaults_used() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["leader"] = Value::String("x".into());
        value["keys"]["window"] = Value::String("Ctrl-a".into());
        value["tables"]["normal"]["bind"]["Leader h"] = Value::String("move-down".into());
        value["tables"]["insert"]["bind"]["Window l"] = Value::String("pane-focus-right".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert!(standalone(&compiled), "{:?}", compiled.errors);

        assert_eq!(
            exact(&compiled, Mode::Normal, "x h"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::MoveDown
            ))
        );
        assert_eq!(exact(&compiled, Mode::Normal, "Space h"), None);
        assert_eq!(
            exact(&compiled, Mode::Insert, "Ctrl-a l"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::FocusWindowRight
            ))
        );
        // The prefixes `bind` continues keep their names for key hints; the
        // ones nothing global continues any more are gone from the keyboard.
        let named = |mode, keys| {
            let sequence = KeySequence::parse(keys).unwrap();
            compiled.keymap.namespaces().iter().any(|namespace| {
                namespace.scope == BindingScope::Global
                    && namespace.modes.contains(&mode)
                    && namespace.sequence == sequence
            })
        };
        assert!(named(Mode::Normal, "x"));
        assert!(named(Mode::Insert, "Ctrl-a"));
        assert!(!named(Mode::Normal, "x g"));
        assert!(!named(Mode::Normal, "g"));

        // A built-in namespace key is free too: its name goes with its keys.
        for leader in ["g", "z"] {
            let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
            value["keys"]["leader"] = Value::String(leader.into());
            value["tables"]["normal"]["bind"]["Leader h"] = Value::String("move-down".into());
            let compiled = compile_document(&value, default_keymap());
            assert!(standalone(&compiled), "{leader}: {:?}", compiled.errors);
            assert_eq!(
                exact(&compiled, Mode::Normal, &format!("{leader} h")),
                Some(BindingTarget::Editor(
                    crate::command::EditorCommand::MoveDown
                ))
            );
            let sequence = KeySequence::parse(leader).unwrap();
            let names = compiled
                .keymap
                .namespaces()
                .iter()
                .filter(|namespace| {
                    namespace.modes.contains(&Mode::Normal) && namespace.sequence == sequence
                })
                .map(|namespace| namespace.description)
                .collect::<Vec<_>>();
            assert_eq!(names, ["Application commands"], "{leader}");
        }
    }

    #[test]
    fn without_defaults_help_still_spells_every_built_in_prefix() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["window"] = Value::String("Ctrl-a".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        // Every default prefix keeps its configured spelling, whether or not
        // anything is left under it; a marker for one that is gone resolves
        // to a placeholder rather than failing.
        for namespace in default_keymap().namespaces() {
            let mut expected = namespace.sequence.as_slice().to_vec();
            if expected[0] == Key::ctrl('w') {
                expected[0] = Key::ctrl('a');
            }
            assert_eq!(
                compiled.keymap.spelling_for_default(&namespace.sequence),
                Some(&KeySequence::new(expected)),
                "{}",
                namespace.sequence
            );
            let marker = format!("{{prefix:{}}}", namespace.sequence);
            assert!(
                crate::key_spelling::resolve(&marker, &compiled.keymap).is_ok(),
                "{marker}"
            );
        }
        // The manual and its tutorials expect every marker to resolve.
        crate::manual::render_document_for(&compiled.keymap);

        // A terminal's own `Ctrl-w` keys outlive the global pane moves, so
        // its prefix is still named there, under the configured spelling.
        let spelled = crate::key_spelling::resolve("{prefix:Ctrl-w}", &compiled.keymap)
            .unwrap()
            .text;
        assert_eq!(spelled, "Ctrl-a");
        assert!(compiled.keymap.namespaces().iter().any(|namespace| {
            namespace.scope == BindingScope::Terminal
                && namespace.is_active_in(Mode::Insert)
                && namespace.sequence == KeySequence::parse("Ctrl-a").unwrap()
        }));
    }

    #[test]
    fn without_defaults_a_sequence_of_actions_is_a_way_out() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["tables"]["insert"]["bind"] = serde_yaml::from_str(
            "{ Esc: [move-left, fit-selection-for-normal-mode, { action: mode-enter, arg: normal }], 'Ctrl-\\': null, Ctrl-4: null }",
        )
        .unwrap();
        value["tables"]["normal"]["bind"] =
            serde_yaml::from_str("{ ':': [select-all, open-command-palette] }").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert!(standalone(&compiled), "{:?}", compiled.errors);
    }

    #[test]
    fn without_defaults_requires_a_final_normal_entry_on_every_branch() {
        for program in [
            "[{action: mode-enter, arg: normal}, {action: mode-enter, arg: insert}]",
            "[{if: {mode: normal}, then: [{action: mode-enter, arg: normal}], else: []}]",
        ] {
            let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
            value["tables"]["insert"]["bind"]["Esc"] = serde_yaml::from_str(program).unwrap();
            value["tables"]["insert"]["bind"]["Ctrl-\\"] = Value::Null;
            value["tables"]["insert"]["bind"]["Ctrl-4"] = Value::Null;
            let compiled = compile_document(&value, default_keymap());
            assert!(
                compiled
                    .errors
                    .iter()
                    .any(|e| e.contains("no table has mode-enter normal in insert")),
                "{:?}",
                compiled.errors
            );
            assert!(!standalone(&compiled));
        }
    }

    #[test]
    fn without_defaults_fast_pane_keys_stay_while_configured_on() {
        let value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        let fast = compile_document(&value, &crate::keymap::keymap_for(true));
        assert!(standalone(&fast), "{:?}", fast.errors);
        for mode in [Mode::Normal, Mode::Insert] {
            assert_eq!(
                exact(&fast, mode, "Ctrl-h"),
                Some(BindingTarget::Editor(
                    crate::command::EditorCommand::FocusWindowLeft
                )),
                "{mode:?}"
            );
        }
        // Off, the keys are ordinary defaults and go with the rest.
        let plain = compile_document(&value, &crate::keymap::keymap_for(false));
        assert_eq!(exact(&plain, Mode::Insert, "Ctrl-h"), None);
    }

    /// The target `keys` reaches in the named mode `mode`, inheritance included.
    fn named(compiled: &CompiledKeymap, mode: &str, keys: &str) -> Option<BindingTarget> {
        let graph = compiled.keymap.mode_graph().unwrap();
        match compiled
            .keymap
            .lookup_named(graph.id(mode).unwrap(), &KeySequence::parse(keys).unwrap())
        {
            Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. } => {
                Some(binding.target)
            }
            Lookup::NoMatch | Lookup::Prefix(_) => None,
        }
    }

    #[test]
    fn without_defaults_specialized_buffer_types_keep_their_inherited_keys() {
        use crate::command::EditorCommand as C;
        let compiled = compile_document(&serde_yaml::from_str(WAY_OUT).unwrap(), default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        let palette = Some(BindingTarget::Editor(C::OpenCommandPalette));
        for mode in [
            "directory",
            "directory-select",
            "directory-tree",
            "help",
            "git-status",
            "terminal",
        ] {
            assert_eq!(named(&compiled, mode, ":"), palette, "{mode}");
            assert_eq!(
                named(&compiled, mode, "Alt-o"),
                Some(BindingTarget::Editor(C::JumpBackwardBuffer)),
                "{mode}"
            );
            assert_eq!(
                named(&compiled, mode, "Space f"),
                Some(BindingTarget::Editor(C::OpenFilePicker)),
                "{mode}"
            );
        }
        // A buffer type's own keys stay its own.
        let preset = CompiledKeymap {
            keymap: Arc::new(default_keymap().clone()),
            errors: Vec::new(),
        };
        assert!(named(&preset, "directory", "Enter").is_some());
        assert_eq!(
            named(&compiled, "directory", "Enter"),
            named(&preset, "directory", "Enter")
        );
        // The text modes start empty, and Markdown follows Normal.
        assert_eq!(named(&compiled, "normal", "Alt-o"), None);
        assert_eq!(named(&compiled, "markdown", "Alt-o"), None);
        assert_eq!(named(&compiled, "markdown", ":"), palette);
        // A buffer type's mode still takes configured keys over the copies.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["tables"]["directory"]["bind"] =
            serde_yaml::from_str("{':': null, F5: open-command-palette}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert_eq!(named(&compiled, "directory", ":"), None);
        assert_eq!(named(&compiled, "directory", "F5"), palette);
    }

    #[test]
    fn without_defaults_stock_graph_shares_retained_programs_without_new_modes() {
        let compiled = compile_document(&serde_yaml::from_str(WAY_OUT).unwrap(), default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert!(
            compiled.keymap.bindings.len() < 1000,
            "{} bindings",
            compiled.keymap.bindings.len()
        );
        let graph = compiled.keymap.mode_graph().unwrap();
        assert_eq!(
            graph
                .modes()
                .map(|(_, mode)| mode.name())
                .collect::<Vec<_>>(),
            default_keymap()
                .mode_graph()
                .unwrap()
                .modes()
                .map(|(_, mode)| mode.name())
                .collect::<Vec<_>>()
        );
        let j = KeySequence::parse("j").unwrap();
        let kept = compiled
            .keymap
            .bindings
            .iter()
            .filter(|binding| binding.retained_default && binding.sequence == j)
            .collect::<Vec<_>>();
        assert_eq!(kept.len(), 1);
        for mode in ["directory", "help", "git-status", "terminal"] {
            assert_eq!(kept[0].owner_in(graph, graph.id(mode).unwrap()), Some(mode));
        }
        assert_eq!(kept[0].owner_in(graph, graph.id("normal").unwrap()), None);
        // Plugin registration rebuilds the graph; recipient names must survive.
        let plugin = super::super::Binding::implemented_in(
            super::super::MODAL,
            BindingScope::Plugin(7),
            KeySequence::parse("F12").unwrap(),
            BindingTarget::Plugin(1),
        );
        let registered = compiled.keymap.with_plugin_bindings(vec![plugin]).unwrap();
        let removed = registered.with_plugin_bindings(Vec::new()).unwrap();
        for rebuilt in [&registered, &removed] {
            for (id, mode) in graph.modes() {
                let rebuilt_id = rebuilt.mode_graph().unwrap().id(mode.name()).unwrap();
                assert_eq!(
                    format!("{:?}", compiled.keymap.lookup_named(id, &j)),
                    format!("{:?}", rebuilt.lookup_named(rebuilt_id, &j)),
                    "{}",
                    mode.name()
                );
            }
        }
    }

    #[test]
    fn without_defaults_stock_group_prunes_only_the_assigned_recipient() {
        use crate::command::EditorCommand as C;
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["tables"]["directory"]["bind"] =
            serde_yaml::from_str("{'j j': move-up, ':': null}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert_eq!(named(&compiled, "directory", "j"), None);
        assert_eq!(
            named(&compiled, "directory", "j j"),
            Some(BindingTarget::Editor(C::MoveUp))
        );
        assert_eq!(named(&compiled, "directory", ":"), None);
        for mode in ["help", "git-status"] {
            assert_eq!(
                named(&compiled, mode, "j"),
                Some(BindingTarget::Editor(C::MoveDown))
            );
            assert_eq!(
                named(&compiled, mode, ":"),
                Some(BindingTarget::Editor(C::OpenCommandPalette))
            );
        }
    }

    #[test]
    fn without_defaults_grouped_keys_keep_descendant_overrides_and_source_entry_separate() {
        use crate::command::EditorCommand as C;
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["tables"]["normal"]["bind"]["F6"] =
            serde_yaml::from_str("{action: mode-enter, arg: source}").unwrap();
        value["tables"]["directory"]["bind"] =
            serde_yaml::from_str("{F5: {action: mode-enter, arg: child}}").unwrap();
        value["tables"]["child"] = serde_yaml::from_str(
            "{inherits: directory, bind: {j: move-up, Alt-o: null, Esc: {action: mode-enter, arg: normal}}}",
        )
        .unwrap();
        value["tables"]["source"] = serde_yaml::from_str(
            "{inherits: modal, bind: {Esc: {action: mode-enter, arg: normal}}}",
        )
        .unwrap();
        let config = serde_yaml::from_value(value).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            named(&compiled, "child", "j"),
            Some(BindingTarget::Editor(C::MoveUp))
        );
        assert_eq!(named(&compiled, "child", "Alt-o"), None);
        assert_eq!(
            named(&compiled, "directory", "j"),
            Some(BindingTarget::Editor(C::MoveDown))
        );
        assert_eq!(
            named(&compiled, "help", "j"),
            Some(BindingTarget::Editor(C::MoveDown))
        );
        assert_eq!(named(&compiled, "source", "j"), None);
        assert_eq!(named(&compiled, "modal", "j"), None);
    }

    #[test]
    fn a_configured_root_mode_needs_no_preset_namespace() {
        use crate::command::EditorCommand as C;
        let config: crate::config::Config = serde_yaml::from_str(
            "tables: {composing: {display-name: COMPOSE, bind: {':': open-command-palette, i: [{action: mode-enter, arg: insert}, selection-collapse-start]}}}\n\
             buffer-types: {text: {normal: composing, select: select, insert: insert, replace: replace}}\n",
        )
        .unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            named(&compiled, "composing", ":"),
            Some(BindingTarget::Editor(C::OpenCommandPalette))
        );
        assert_eq!(named(&compiled, "composing", "Space f"), None);
        // The leader's name goes where its keys went; Select keeps both.
        let space = KeySequence::parse("Space").unwrap();
        let advertised = |mode| {
            compiled.keymap.namespaces().iter().any(|namespace| {
                namespace.scope == BindingScope::Global
                    && namespace.is_active_in(mode)
                    && namespace.sequence == space
            })
        };
        assert!(!advertised(Mode::Normal));
        assert!(advertised(Mode::Select));
    }

    /// A standalone graph whose text modes inherit nothing of the preset, so
    /// only specialized buffer types use `modal`.
    const OWN_TEXT_MODES: &str = "buffer-types: {text: {normal: plain, insert: plain-insert}}\n\
         tables:\n  \
         plain: {display-name: PLAIN, bind: {':': open-command-palette, i: {action: mode-enter, arg: insert}}}\n  \
         plain-insert: {unbound-keys: pass-to-buffer, bind: {Esc: {action: mode-enter, arg: normal}}}\n\
         keys:\n  \
         preset: null\n";

    #[test]
    fn without_defaults_a_table_only_specialized_buffer_types_use_keeps_its_keys_once() {
        use crate::command::EditorCommand as C;
        let config: crate::config::Config = serde_yaml::from_str(OWN_TEXT_MODES).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        for mode in ["directory", "directory-select", "help", "git-status"] {
            assert_eq!(
                named(&compiled, mode, "j"),
                Some(BindingTarget::Editor(C::MoveDown)),
                "{mode}"
            );
            assert_eq!(
                named(&compiled, mode, ":"),
                Some(BindingTarget::Editor(C::OpenCommandPalette)),
                "{mode}"
            );
        }
        assert_eq!(named(&compiled, "plain", "j"), None);
        // One binding in `modal` instead of a copy in each of some twenty
        // buffer types, which made validation and mode-flow analysis of such a
        // configuration many times slower than with the defaults.
        let j = KeySequence::parse("j").unwrap();
        let kept = compiled
            .keymap
            .bindings
            .iter()
            .filter(|binding| binding.retained_default && binding.sequence == j)
            .map(|binding| binding.binding_mode.as_deref())
            .collect::<Vec<_>>();
        assert_eq!(kept, [Some("modal")]);
    }

    #[test]
    fn without_defaults_a_mode_bind_enters_under_a_shared_table_gets_no_built_in_keys() {
        use crate::command::EditorCommand as C;
        let mut value: Value = serde_yaml::from_str(OWN_TEXT_MODES).unwrap();
        value["tables"]["goto"] = serde_yaml::from_str("{inherits: modal}").unwrap();
        value["tables"]["plain"]["bind"]["g"] =
            serde_yaml::from_str("{action: mode-enter, arg: goto}").unwrap();
        value["tables"]["goto"]["bind"] =
            serde_yaml::from_str("{Esc: {action: mode-enter, arg: normal}}").unwrap();
        let config: crate::config::Config = serde_yaml::from_value(value).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(named(&compiled, "goto", "j"), None);
        assert_eq!(named(&compiled, "goto", "v"), None);
        assert_eq!(
            named(&compiled, "goto", "Esc"),
            Some(BindingTarget::Editor(C::ModeEnter))
        );
        assert_eq!(
            named(&compiled, "directory", "j"),
            Some(BindingTarget::Editor(C::MoveDown))
        );
    }

    #[test]
    fn without_defaults_a_key_assigned_under_a_shared_table_replaces_it_there_alone() {
        use crate::command::EditorCommand as C;
        let mut value: Value = serde_yaml::from_str(OWN_TEXT_MODES).unwrap();
        value["tables"]["directory"]["bind"] =
            serde_yaml::from_str("{j j: move-up, ':': null}").unwrap();
        let config: crate::config::Config = serde_yaml::from_value(value).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        // The directory's own key takes the place of the key it continues
        // and a null removes that key there, as for a copy of its own.
        assert_eq!(
            named(&compiled, "directory", "j j"),
            Some(BindingTarget::Editor(C::MoveUp))
        );
        assert_eq!(named(&compiled, "directory", "j"), None);
        assert_eq!(named(&compiled, "directory", ":"), None);
        // Other buffer types keep both.
        for mode in ["help", "git-status"] {
            assert_eq!(
                named(&compiled, mode, "j"),
                Some(BindingTarget::Editor(C::MoveDown)),
                "{mode}"
            );
            assert_eq!(
                named(&compiled, mode, ":"),
                Some(BindingTarget::Editor(C::OpenCommandPalette)),
                "{mode}"
            );
        }
    }

    #[test]
    fn without_defaults_shared_tables_still_reach_specialized_buffer_types() {
        use crate::command::EditorCommand as C;
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["tables"]["modal"]["bind"] =
            serde_yaml::from_str("{j: move-up, Z: move-file-start, Alt-o: null, g: null}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        for mode in ["directory", "help", "git-status"] {
            assert_eq!(
                named(&compiled, mode, "j"),
                Some(BindingTarget::Editor(C::MoveUp)),
                "{mode}"
            );
            // A single key replaces the built-in keys it begins.
            assert_eq!(
                named(&compiled, mode, "Z"),
                Some(BindingTarget::Editor(C::MoveFileStart)),
                "{mode}"
            );
            assert_eq!(named(&compiled, mode, "Z z"), None, "{mode}");
            assert_eq!(named(&compiled, mode, "Alt-o"), None, "{mode}");
            // A null removes only its exact key, not the keys it begins.
            assert_eq!(
                named(&compiled, mode, "g g"),
                Some(BindingTarget::Editor(C::MoveFileStart)),
                "{mode}"
            );
            // Keys `bind` leaves alone are still there.
            assert_eq!(
                named(&compiled, mode, ":"),
                Some(BindingTarget::Editor(C::OpenCommandPalette)),
                "{mode}"
            );
        }
        // The tree's own keys stay its own.
        assert_ne!(
            named(&compiled, "directory-tree", "j"),
            Some(BindingTarget::Editor(C::MoveUp))
        );
        // An export recreates the same keyboard.
        let exported = crate::keymap::export::yaml(&compiled.keymap).unwrap();
        let reloaded: crate::config::Config = serde_yaml::from_str(&exported).unwrap();
        let reloaded = compile_configuration(&reloaded, default_keymap());
        assert!(reloaded.errors.is_empty(), "{:?}", reloaded.errors);
        assert_eq!(
            exported,
            crate::keymap::export::yaml(&reloaded.keymap).unwrap()
        );
        for mode in ["directory", "help"] {
            for keys in ["j", "Z", ":", "Space f", "Alt-o"] {
                assert_eq!(
                    named(&compiled, mode, keys),
                    named(&reloaded, mode, keys),
                    "{mode} {keys}"
                );
            }
        }
    }

    #[test]
    fn a_configured_root_mode_keeps_a_moved_leader_and_window() {
        use crate::command::EditorCommand as C;
        let config: crate::config::Config = serde_yaml::from_str(
            "tables: {composing: {bind: {':': open-command-palette, Leader f: open-file-picker, Window h: pane-focus-left}}}\n\
             buffer-types: {text: {normal: composing, select: select, insert: insert, replace: replace}}\n\
             keys: {leader: F12, window: Ctrl-a}\n",
        )
        .unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.keymap.leader(),
            KeyStroke::plain(KeyCode::Function(12))
        );
        assert_eq!(
            named(&compiled, "composing", "F12 f"),
            Some(BindingTarget::Editor(C::OpenFilePicker))
        );
        assert_eq!(
            named(&compiled, "composing", "Ctrl-a h"),
            Some(BindingTarget::Editor(C::FocusWindowLeft))
        );
        assert_eq!(named(&compiled, "composing", "Space f"), None);
    }

    #[test]
    fn a_graph_that_did_not_remove_the_palette_is_kept() {
        let config: crate::config::Config = serde_yaml::from_str(
            "tables: {modal: {bind: {':': null}}, normal: {display-name: NAV}}\n",
        )
        .unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(
            !compiled
                .errors
                .iter()
                .any(|error| error.contains("preset restored")),
            "{:?}",
            compiled.errors
        );
        let graph = compiled.keymap.mode_graph().unwrap();
        assert_eq!(
            graph
                .get(graph.id("normal").unwrap())
                .unwrap()
                .display_name(),
            "NAV"
        );
    }

    #[test]
    fn a_configured_graph_without_a_way_out_restores_the_preset_graph() {
        for bind in ["", "bind: oops", "bind: {F5: move-right}"] {
            let config: crate::config::Config = serde_yaml::from_str(&format!(
                "tables: {{composing: {{{bind}}}}}\n\
                 buffer-types: {{text: {{normal: composing, select: select, insert: insert, replace: replace}}}}\n",
            ))
            .unwrap();
            let compiled = compile_configuration(&config, default_keymap());
            assert_eq!(
                compiled.errors.first().map(String::as_str),
                Some(
                    "table properties rejected; Runyte preset restored: the text buffer type's Normal-role mode has no open-command-palette"
                ),
                "{bind}: {:?}",
                compiled.errors
            );
            let graph = compiled.keymap.mode_graph().unwrap();
            let normal = graph
                .role_mode("text", crate::keymap::mode_graph::EditingRole::Normal)
                .unwrap();
            assert_eq!(graph.get(normal).unwrap().name(), "normal", "{bind}");
            assert!(exact(&compiled, Mode::Normal, ":").is_some(), "{bind}");
        }
    }

    #[test]
    fn a_layered_preset_that_fails_on_its_own_names_the_one_in_use() {
        let overlay = crate::keymap::presets::Overlay {
            name: "Vim".into(),
            // An overlay is a preset as the compiler reads it.
            document: Arc::new(
                serde_yaml::from_str("modes: {broken: {inherits: missing}}").unwrap(),
            ),
            file_keys: None,
        };
        let config: crate::config::Config =
            serde_yaml::from_str("keys: {preset: vim}\ntables: {normal: {bind: {F6: undo}}}")
                .unwrap();
        // The layers are compiled from tables as the compiler reads them.
        let (config, split) = super::super::table_section::normalised(&config);
        assert!(split.is_empty(), "{split:?}");
        for fast in [false, true] {
            let mut flow = FlowCheck::verifying();
            let compiled = compile_layers(
                &config,
                Some(overlay.clone()),
                &crate::keymap::keymap_for(fast),
                &mut flow,
            )
            .compiled;
            assert!(
                compiled
                    .errors
                    .iter()
                    .all(|error| error.contains("; Runyte preset restored: ")),
                "{:?}",
                compiled.errors
            );
            assert!(
                compiled
                    .errors
                    .last()
                    .unwrap()
                    .starts_with("Vim preset rejected; "),
                "{:?}",
                compiled.errors
            );
            // The person's keys still apply over the preset that is used.
            assert!(exact(&compiled, Mode::Normal, "F6").is_some());
            assert!(exact(&compiled, Mode::Normal, ":").is_some());
            assert!(!flow.recordable());
        }
    }

    #[test]
    fn without_defaults_unimplemented_bindings_go_too() {
        let compiled = compile_document(&serde_yaml::from_str(WAY_OUT).unwrap(), default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        let remaining = compiled
            .keymap
            .bindings()
            .iter()
            .filter(|binding| {
                binding.scope == BindingScope::Global
                    && binding.availability != crate::keymap::BindingAvailability::Implemented
                    && binding.modes.iter().any(|mode| {
                        matches!(
                            mode,
                            Mode::Normal | Mode::Select | Mode::Insert | Mode::Replace
                        )
                    })
            })
            .map(|binding| binding.sequence.to_string())
            .collect::<Vec<_>>();
        assert!(remaining.is_empty(), "{remaining:?}");
    }

    #[test]
    fn without_defaults_rebind_is_ignored() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["rebind"] = serde_yaml::from_str("{Space g: Leader G}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(
            compiled.errors,
            [
                "rebind \"Space g\" ignored: keys.preset is null, so there is no built-in binding to move"
            ]
        );
    }

    #[test]
    fn only_an_explicit_null_starts_without_a_preset() {
        let unnamed = WAY_OUT.replace("keys:\n  preset: null\n", "");
        for (preset, starts_empty) in [
            ("", false),
            ("preset: runyte\n", false),
            ("preset: null\n", true),
            ("preset: ~\n", true),
            ("preset:\n", true),
        ] {
            let keys = if preset.is_empty() {
                String::new()
            } else {
                format!("keys:\n  {preset}")
            };
            let value: Value = serde_yaml::from_str(&format!("{keys}{unnamed}")).unwrap();
            let compiled = compile_document(&value, default_keymap());
            assert!(
                compiled.errors.is_empty(),
                "{preset:?}: {:?}",
                compiled.errors
            );
            assert_eq!(standalone(&compiled), starts_empty, "{preset:?}");
        }

        // Quoted, it is a name, and no preset has it.
        for (preset, error) in [
            (
                "'null'",
                "keys.preset: unknown preset \"null\"; Runyte preset used",
            ),
            (
                "false",
                "keys section rejected: preset must be the name of a preset or null",
            ),
        ] {
            let value: Value = serde_yaml::from_str(&format!("preset: {preset}\n")).unwrap();
            let compiled = compile(&value, default_keymap());
            assert_eq!(compiled.errors, [error]);
            assert!(exact(&compiled, Mode::Normal, "w").is_some());
        }
    }

    #[test]
    fn a_rejected_mode_graph_without_a_preset_brings_none_back() {
        let mut source: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        source["tables"]["mine"] = serde_yaml::from_str("{inherits: missing}").unwrap();
        let config: crate::config::Config = serde_yaml::from_value(source).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0]
                .starts_with("table properties rejected; the rest of your keys kept: "),
            "{:?}",
            compiled.errors
        );
        assert!(exact(&compiled, Mode::Normal, ":").is_some());
        assert!(exact(&compiled, Mode::Normal, "w").is_none());
    }

    #[test]
    fn the_removed_defaults_switch_is_reported_and_changes_nothing_else() {
        for defaults in ["false", "true"] {
            let value: Value = serde_yaml::from_str(&format!(
                "keys:\n  defaults: {defaults}\ntables: {{normal: {{bind: {{F6: yank}}}}}}\n"
            ))
            .unwrap();
            let compiled = compile_document(&value, default_keymap());
            assert_eq!(
                compiled.errors,
                [
                    "keys.defaults was removed and is ignored; use keys.preset: null to start without a preset"
                ]
            );
            assert!(exact(&compiled, Mode::Normal, "w").is_some());
            assert!(exact(&compiled, Mode::Normal, "F6").is_some());
        }
    }

    #[test]
    fn terminal_copy_admission_follows_the_effective_registry() {
        let base = default_keymap();
        assert!(base.terminal_clipboard_key(Key::ctrl('C')));
        assert_eq!(
            base.terminal_clipboard_key(Key::new(
                crate::input::KeyCode::Char('c'),
                crate::input::Modifiers::SUPER
            )),
            cfg!(target_os = "macos")
        );
        assert!(!base.terminal_clipboard_key(Key::ctrl('c')));
        assert!(!base.terminal_clipboard_key(Key::ctrl('v')));
        for sequence in ["F11", "F11 c"] {
            let mut bindings = base.bindings().to_vec();
            for binding in &mut bindings {
                if binding.sequence == KeySequence::from(Key::ctrl('C')) {
                    binding.sequence = KeySequence::parse(sequence).unwrap();
                }
            }
            let changed = crate::keymap::Keymap::new(bindings).unwrap();
            assert!(!changed.terminal_clipboard_key(Key::ctrl('C')));
            assert!(
                changed.terminal_clipboard_key(Key::plain(crate::input::KeyCode::Function(11)))
            );
        }
    }

    #[test]
    fn longest_rebind_wins_and_named_prefixes_expand() {
        let value: Value = serde_yaml::from_str(
            "leader: Ctrl-x\nrebind:\n  Space g: Leader G\n  Space g l: Leader G q\n",
        )
        .unwrap();
        let compiled = compile(&value, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert!(matches!(
            compiled.keymap.lookup(Mode::Normal, &KeySequence::parse("Ctrl-x G q").unwrap()),
            Lookup::Exact(binding) if binding.target == BindingTarget::Colon(ColonCommand::GitLog)
        ));
    }

    #[test]
    fn malformed_sections_are_non_fatal() {
        let compiled = compile(&Value::Bool(true), default_keymap());
        assert_eq!(compiled.keymap.leader(), Key::char(' '));
        assert_eq!(compiled.errors.len(), 1);
    }

    #[test]
    fn grammar_reserved_remaps_restore_reachable_defaults() {
        use crate::{
            command::EditorCommand,
            input::InputEvent,
            input_grammar::{EditorIntent, GrammarContext, InputGrammar, RunyteGrammar},
        };

        for source in [
            "keys: {leader: '1'}",
            "keys: {leader: Tab}",
            "keys: {rebind: {'Space e': '2 e'}}",
            "keys: {rebind: {'Space e': 'Tab e'}}",
            "keys: {rebind: {'Space e': 'F12 Esc e'}}",
            "keys: {rebind: {'Space e': 'F12 Ctrl-Backspace e'}}",
        ] {
            let compiled = configured(source);
            assert!(!compiled.errors.is_empty(), "accepted {source}");
            assert_eq!(compiled.keymap.leader(), Key::char(' '));
            validate::assert_valid(&compiled.keymap);
            for mode in [Mode::Normal, Mode::Select] {
                let mut grammar = RunyteGrammar::default();
                let context = crate::input_grammar::GrammarContext::new(
                    mode,
                    BindingScope::Global,
                    &compiled.keymap,
                );
                grammar
                    .translate(InputEvent::Key(Key::char(' ')), context)
                    .unwrap();
                let output = grammar
                    .translate(InputEvent::Key(Key::char('e')), context)
                    .unwrap();
                assert!(
                    matches!(output.intents.as_slice(), [EditorIntent::Command(command)]
                    if command.id() == crate::command::CommandId::Editor(EditorCommand::OpenExplorer)),
                    "{source} did not restore explorer dispatch"
                );
            }
        }

        let compiled = configured(
            "keys:\n  leader: Ctrl-x\n  rebind: {'Space e': 'F12 Esc e', 'Space f': F10}",
        );
        assert_eq!(compiled.keymap.leader(), Key::ctrl('x'));
        assert!(matches!(
            compiled.keymap.lookup(Mode::Normal, &KeySequence::parse("F10").unwrap()),
            Lookup::Exact(binding) if binding.target == BindingTarget::Editor(EditorCommand::OpenFilePicker)
        ));

        // Grammar-owned reservations do not apply to a literal Tab in Insert
        // mode, or to the directory tree's direct numbered pane commands.
        let compiled = configured("tables: {insert: {bind: {Tab: insert-newline}}}");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        validate::assert_valid(&compiled.keymap);
        let mut grammar = RunyteGrammar::default();
        let output = grammar
            .translate(
                InputEvent::Key(Key::plain(KeyCode::Tab)),
                GrammarContext::new(
                    crate::command::Mode::Insert,
                    BindingScope::Global,
                    &compiled.keymap,
                ),
            )
            .unwrap();
        assert!(
            matches!(output.intents.as_slice(), [EditorIntent::Command(command)]
            if command.id() == crate::command::CommandId::Editor(EditorCommand::InsertNewline))
        );
    }

    #[test]
    fn hint_scroll_keys_cannot_replace_prefix_continuations() {
        for source in [
            "keys: {rebind: {'Space e': 'F12 Ctrl-n'}}",
            "keys: {rebind: {'Ctrl-w h': 'Ctrl-w Ctrl-p'}}",
            "tables: {normal: {bind: {'F12 Ctrl-n': move-left}}}",
            "tables: {insert: {bind: {'Ctrl-w Ctrl-p': move-left}}}",
        ] {
            let compiled = configured(source);
            assert!(!compiled.errors.is_empty(), "accepted {source}");
            validate::assert_valid(&compiled.keymap);
        }

        // Insert-mode arbitrary prefixes bypass key discovery, so their
        // Ctrl-n/p strokes remain available to the grammar.
        for mode in [Mode::Insert, Mode::Replace] {
            let mode_name = if mode == Mode::Insert {
                "insert"
            } else {
                "replace"
            };
            let compiled = configured(&format!(
                "tables: {{{mode_name}: {{bind: {{'F12 Ctrl-n': move-left}}}}}}"
            ));
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            let mut app = crate::app::App::new(crate::config::Config::default(), None).unwrap();
            app.set_keymap(compiled.keymap);
            app.mode = mode;
            app.handle_input(crate::input::InputEvent::Text("ab".into()))
                .unwrap();
            let mut hints = crate::key_hints::KeyHintState::default();
            for key in KeySequence::parse("F12 Ctrl-n").unwrap().as_slice() {
                if let Some(mode) = app.key_hint_mode_for_key(*key) {
                    assert_eq!(
                        hints.observe_in(*key, mode, app.key_binding_scope(), app.keymap()),
                        crate::key_hints::HintEventResult::Forward,
                    );
                } else {
                    hints.clear();
                }
                app.handle_key(*key).unwrap();
            }
            assert_eq!(app.cursor_position().col, 1);
        }
    }

    fn configured(source: &str) -> CompiledKeymap {
        let value: Value = serde_yaml::from_str(source).unwrap();
        compile_document(&value, default_keymap())
    }

    #[test]
    fn leader_and_literal_space_have_distinct_meanings() {
        let compiled = configured("keys:\n  leader: Ctrl-x\n  rebind:\n    Space e: Space\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(compiled.keymap.leader(), Key::ctrl('x'));
        assert!(matches!(
            compiled.keymap.lookup(Mode::Normal, &KeySequence::parse("Space").unwrap()),
            Lookup::Exact(binding) if binding.target == BindingTarget::Editor(crate::command::EditorCommand::OpenExplorer)
        ));

        let rejected = configured("keys:\n  rebind:\n    Space e: Space\n");
        assert!(
            rejected
                .errors
                .iter()
                .any(|error| error.contains("Space e"))
        );
        assert!(matches!(
            rejected
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Space e").unwrap()),
            Lookup::Exact(_)
        ));
    }

    #[test]
    fn advertised_alias_moves_with_its_registry_advertisement() {
        let compiled = configured("keys:\n  rebind:\n    \",\": F12\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let binding = compiled
            .keymap
            .bindings()
            .iter()
            .find(|binding| binding.sequence == KeySequence::parse("Space s c").unwrap())
            .unwrap();
        assert_eq!(binding.alias, Some(KeySequence::parse("F12").unwrap()));
        assert!(matches!(
            compiled.keymap.lookup(Mode::Normal, &KeySequence::parse("F12").unwrap()),
            Lookup::Exact(found) if found.target == binding.target
        ));
    }

    #[test]
    fn invalid_window_and_conflicting_rules_are_rolled_back() {
        let invalid = configured("keys: {window: a}\n");
        assert_eq!(invalid.keymap.window_prefix(), Key::ctrl('w'));
        assert!(invalid.errors[0].contains("ordinary text"));

        let collision = configured("keys: {leader: q}\n");
        assert_eq!(collision.keymap.leader(), Key::char(' '));
        assert!(
            collision
                .errors
                .iter()
                .any(|error| error.contains("leader prefix rejected"))
        );

        let rebind = configured("keys:\n  rebind:\n    Space e: Space f\n");
        assert!(rebind.errors.iter().any(|error| error.contains("Space e")));
        assert!(matches!(
            rebind
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Space e").unwrap()),
            Lookup::Exact(_)
        ));

        let rebind_with_leader =
            configured("keys:\n  leader: Ctrl-a\n  rebind:\n    Space e: Leader f\n");
        assert_eq!(rebind_with_leader.keymap.leader(), Key::ctrl('a'));
        assert!(
            rebind_with_leader
                .errors
                .iter()
                .any(|error| error.starts_with("rebind "))
        );

        let window_collision = configured("keys: {window: Ctrl-x}\n");
        assert_eq!(window_collision.keymap.window_prefix(), Key::ctrl('w'));
        assert!(
            window_collision
                .errors
                .iter()
                .any(|error| error.contains("window prefix rejected"))
        );
    }

    #[test]
    fn structural_and_sequence_bounds_reject_without_panicking() {
        for source in [
            "keys:\n  unknown: true\n",
            "keys:\n  rebind: nope\n",
            "keys:\n  leader: Space e\n",
            "keys:\n  leader: NotAKey\n",
            "keys:\n  rebind:\n    Space e: Shift-g\n",
            "keys:\n  rebind:\n    Leader g: Space G\n",
            "keys:\n  rebind:\n    Space a b c d e f g h i: Space e\n",
        ] {
            let compiled = configured(source);
            assert!(!compiled.errors.is_empty(), "{source}");
            assert_eq!(compiled.keymap.leader(), Key::char(' '));
        }

        let bound = configured(
            "keys:\n  leader: Ctrl-x\n  rebind:\n    Space a b c d e f g h i: Space e\n",
        );
        assert_eq!(bound.errors.len(), 1);
        assert!(bound.errors[0].starts_with("keys section rejected:"));
        assert_eq!(bound.keymap.leader(), Key::char(' '));

        let resolved_bound =
            configured("keys:\n  leader: Ctrl-x\n  rebind:\n    Space g: F13 a b c d e f g\n");
        assert_eq!(resolved_bound.errors.len(), 1);
        assert!(resolved_bound.errors[0].contains("resolved sequence"));
        assert_eq!(resolved_bound.keymap.leader(), Key::char(' '));
    }

    #[test]
    fn canonical_duplicate_sources_reject_the_later_source() {
        let compiled =
            configured("keys:\n  rebind:\n    \"Space  g\": Leader G\n    Space g: Leader H\n");
        assert_eq!(
            compiled
                .errors
                .iter()
                .filter(|error| error.contains("duplicates the default sequence"))
                .count(),
            1
        );
    }

    #[test]
    fn modified_character_window_prefixes_are_accepted() {
        let compiled = configured("keys: {window: Ctrl-a}\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(compiled.keymap.window_prefix(), Key::ctrl('a'));
    }

    #[test]
    fn rules_that_empty_a_namespace_are_attributed_and_rolled_back() {
        let namespace = KeySequence::parse("Space o").unwrap();
        let descendants = default_keymap()
            .bindings()
            .iter()
            .filter(|binding| {
                binding.sequence != namespace && binding.sequence.starts_with(&namespace)
            })
            .map(|binding| binding.sequence.to_string())
            .collect::<HashSet<_>>();
        assert!(!descendants.is_empty());
        let mut source = String::from("keys:\n  rebind:\n");
        for (index, descendant) in descendants.iter().enumerate() {
            source.push_str(&format!("    {descendant}: F13 {index}\n"));
        }
        let compiled = configured(&source);
        assert!(
            compiled
                .errors
                .iter()
                .any(|error| error.starts_with("rebind ")),
            "{:?}",
            compiled.errors
        );
        assert!(
            !compiled
                .errors
                .iter()
                .any(|error| { error.starts_with("configured keymap could not be validated") })
        );
        assert!(compiled.keymap.namespaces().iter().any(|candidate| {
            candidate.sequence == namespace
                && compiled.keymap.bindings().iter().any(|binding| {
                    binding.sequence != namespace && binding.sequence.starts_with(&namespace)
                })
        }));
    }

    #[test]
    fn the_rebind_count_bound_rejects_257_entries() {
        let rebind = (0..257)
            .map(|index| {
                (
                    Value::String(format!("Space invalid-{index}")),
                    Value::String("F12".to_owned()),
                )
            })
            .collect::<Mapping>();
        let section = Value::Mapping(Mapping::from_iter([(
            Value::String("rebind".to_owned()),
            Value::Mapping(rebind),
        )]));
        let compiled = compile(&section, default_keymap());
        assert_eq!(compiled.errors.len(), 1);
        assert!(compiled.errors[0].contains("257 entries"));
    }

    #[test]
    fn named_prefix_diagnostics_count_as_one_entry_across_variants() {
        let normal = crate::keymap::keymap_for(false);
        let fast = crate::keymap::keymap_for(true);
        let section: Value = serde_yaml::from_str("window: Ctrl-j\n").unwrap();
        let normal = compile(&section, &normal);
        let fast = compile(&section, &fast);
        assert_eq!(
            rejected_entry_count(normal.errors.iter().chain(&fast.errors).map(String::as_str)),
            1
        );
    }
}

#[cfg(feature = "startup-timing")]
thread_local! {
    static MODE_FLOW_TIME_NS: std::cell::Cell<u128> = const { std::cell::Cell::new(0) };
}

/// Drain this thread's mode-flow admission time for the startup/reload probe.
#[cfg(feature = "startup-timing")]
pub fn take_mode_flow_time_ns() -> u128 {
    MODE_FLOW_TIME_NS.replace(0)
}

#[cfg(feature = "startup-timing")]
pub(super) fn record_mode_flow_time_ns(elapsed: u128) {
    MODE_FLOW_TIME_NS.set(MODE_FLOW_TIME_NS.get().saturating_add(elapsed));
}
