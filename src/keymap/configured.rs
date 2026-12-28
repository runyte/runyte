// SPDX-License-Identifier: MPL-2.0

//! Non-fatal compilation of the `keys` section in `config.yaml`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde_yaml::{Mapping, Value};

use crate::command::Mode;

use super::variables::{self, Authored, Variables};
use super::{Binding, BindingNamespace, KeySequence, Keymap, validate};

const MAX_REPORTED: usize = 32;

#[derive(Clone, Debug, Default)]
struct Parsed {
    /// `keys.preset: null`: the built-in global bindings `bind` could
    /// recreate are left out, so `bind` is the whole of them.
    standalone: bool,
    /// `keys.variables` as written, in order.
    variables: Vec<(String, String)>,
}

/// The variables of the preset, overridden by the configuration, that a
/// key's keys come through.
type Provenance = BTreeSet<Arc<str>>;

#[derive(Clone, Debug)]
struct Resolution {
    bindings: Vec<Binding>,
    namespaces: Vec<BindingNamespace>,
    spelling: HashMap<KeySequence, KeySequence>,
    provenance: HashMap<KeySequence, Provenance>,
    /// Keys the overridden variables would make longer than the limit.
    too_long: Vec<(Authored, Provenance)>,
}

/// The configuration's overrides of the preset's variables, and those of
/// them a conflict left out, one a pass.
struct Overrides<'a> {
    preset: &'a Variables,
    declared: &'a [(String, String)],
    dropped: BTreeSet<Arc<str>>,
    current: Variables,
}

impl Overrides<'_> {
    /// The overrides that can be left out.
    fn count(&self) -> usize {
        self.current
            .iter()
            .filter(|(_, variable)| variable.preset && variable.configured)
            .count()
    }

    /// Leaves out the override of `name` and restores the preset's value,
    /// with the report that says so.
    fn restore(&mut self, name: Arc<str>, reason: &str) -> String {
        let default = self
            .preset
            .get(&name)
            .map(|variable| variable.written.to_string())
            .unwrap_or_default();
        self.dropped.insert(name.clone());
        let kept = self
            .declared
            .iter()
            .filter(|(declared, _)| !self.dropped.contains(declared.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        self.current = self.preset.layer(&kept, true).0;
        format!(
            "{} rejected; the preset's {default} was restored: {reason}",
            variable_path(&name)
        )
    }
}

/// Which override to leave out for a conflict its keys are in: any other
/// first, then `Window`, and `Leader` last, which moves the most.
fn blamed(provenance: &Provenance) -> Option<Arc<str>> {
    let rank = |name: &Arc<str>| match &**name {
        variables::LEADER => 2,
        variables::WINDOW => 1,
        _ => 0,
    };
    provenance
        .iter()
        .min_by_key(|name| (rank(name), name.to_string()))
        .cloned()
}

/// The order in which a report picks one of several keys, menus or
/// conflicts: the fewest keys first, so the outermost menu, then the keys as
/// they are spelled, as reports are sorted. A report never depends on the
/// order of the lines in a preset or a configuration.
fn stable_order(keys: &KeySequence) -> (usize, String) {
    (keys.len(), keys.to_string())
}

/// The path of variable `name` in messages. A name that can't be one is
/// quoted, so that no character of it is shown raw, and one too long is cut
/// short.
fn variable_path(name: &str) -> String {
    if variables::check_name(name).is_ok() {
        return format!("keys.variables.{name}");
    }
    let mut end = name.len().min(variables::MAX_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let more = if end < name.len() { "…" } else { "" };
    format!("keys.variables.{:?}{more}", &name[..end])
}

/// A number or boolean as YAML wrote it.
fn yaml_scalar(value: &Value) -> String {
    match value {
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

#[derive(Clone, Debug)]
pub struct CompiledKeymap {
    pub keymap: Arc<Keymap>,
    pub errors: Vec<String>,
    /// Advice that keeps what was written: a variable nothing uses, and a key
    /// of the person's that hides a menu. Not a mistake, so it rejects no
    /// entry, refuses no write and shows at the lowest level.
    pub advice: Vec<String>,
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
pub(crate) fn removed_members(config: &crate::config::Config) -> Vec<String> {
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
    // A key written twice comes first, as the sections are read first.
    result
        .errors
        .splice(0..0, config.duplicate_key_errors.iter().cloned());
    result.errors.extend(config.macro_errors.clone());
    result.errors.extend(config.fragment_errors.clone());
    result
        .advice
        .extend(unconfigured_plugins(config, &result.keymap));
}

/// Advice for each plugin ID a key table names that no `plugins[]` entry
/// has: likely a misspelling, but the entry stays, since the key says so
/// when pressed and the plugin may be configured later. One line per ID, at
/// most [`UNCONFIGURED_PLUGIN_LINES`].
fn unconfigured_plugins(config: &crate::config::Config, keymap: &Keymap) -> Vec<String> {
    // Per ID, the first entry that names one of its commands, and that name.
    let mut ids = BTreeMap::<&str, (String, &str)>::new();
    for binding in keymap
        .bindings()
        .iter()
        .filter(|binding| binding.configured_actions)
    {
        for name in binding.plugin_commands() {
            let id = name.plugin();
            if config.plugins.iter().any(|plugin| plugin.id == id) {
                continue;
            }
            let path = binding
                .source_paths
                .iter()
                .find_map(|path| match path.as_slice() {
                    [section, table, source] if section == "bind" => {
                        Some(super::table_section::key_path(table, source))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| "key-tables".to_owned());
            ids.entry(id).or_insert((path, name.as_str()));
        }
    }
    let mut advice = ids
        .iter()
        .take(UNCONFIGURED_PLUGIN_LINES)
        .map(|(id, (path, name))| {
            format!(
                "{path}: {name} names plugin {id}, but no plugins[] entry has that id; the key says so when pressed"
            )
        })
        .collect::<Vec<_>>();
    if ids.len() > UNCONFIGURED_PLUGIN_LINES {
        advice.push(format!(
            "key-tables: {} more plugin ids are bound without a plugins[] entry",
            ids.len() - UNCONFIGURED_PLUGIN_LINES
        ));
    }
    advice
}

const UNCONFIGURED_PLUGIN_LINES: usize = 8;

fn compile_bindings(
    config: &crate::config::Config,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> CompiledKeymap {
    let mut result = compile_selected(config, built_in, flow);
    let keymap = Arc::make_mut(&mut result.keymap);
    // The pointer tables apart from `keys`, so that no mistake there takes
    // them away.
    keymap.pointer = super::pointer_actions::compile(config.pointer.as_ref(), &mut result.errors);
    if config.unread_tables.is_some() {
        result
            .advice
            .push(super::table_section::UNREAD_TABLES.into());
    }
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
    let mut advice = Vec::new();
    let mut compiled = match super::presets::file(config) {
        Some(file) => {
            let (overlay, own, own_advice) = compile_preset(config, file, base, built_in, flow);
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
            // The same for advice about the file's own keys.
            compiled.advice.retain(|line| !own_advice.contains(line));
            // Which actions its longer keys take away depends on what the
            // person's keys leave of both.
            advice.extend(
                own_advice
                    .into_iter()
                    .chain(keys_the_person_replaces(&compiled.keymap, true))
                    .map(|line| format!("{}: {line}", file.path())),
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
    advice.append(&mut compiled.advice);
    compiled.advice = advice;
    compiled
}

/// How many key binding entries were rejected, for the status line.
pub(crate) fn rejected_entries(count: usize) -> String {
    if count == 1 {
        "1 key binding entry rejected".into()
    } else {
        format!("{count} key binding entries rejected")
    }
}

/// How an error starts that leaves out all of `keys`.
const WHOLE_SECTION: &str = "keys section rejected: ";

/// Compiles a preset file over the preset it builds on, as if it were the
/// whole configuration, so its mistakes leave out no more than a person's own
/// would. Returns what is left of it, to go under the person's keys, what was
/// wrong with it, and the advice about it, without the actions its longer keys
/// take away.
fn compile_preset(
    config: &crate::config::Config,
    file: &crate::config::PresetFile,
    base: Option<super::presets::Overlay>,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> (super::presets::Overlay, Vec<String>, Vec<String>) {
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
    let replaced = keys_the_person_replaces(&settled.compiled.keymap, false);
    let mut advice = settled.compiled.advice;
    advice.retain(|line| !replaced.contains(line));
    (overlay, renamed, advice)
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
    // Every table of `bind` has a name a mode can have: the split of
    // `key-tables` checked it.
    let candidate = Candidate {
        person: config.clone(),
        overlay,
        narrowed: false,
    };
    settle(candidate, config, built_in, flow)
}

/// `candidate`, or the fullest one after it that gives a usable keymap, with
/// what was wrong with each one before it.
fn settle(
    candidate: Candidate,
    config: &crate::config::Config,
    built_in: &Keymap,
    flow: &mut FlowCheck,
) -> Settled {
    let mut rejection = match candidate.compile(built_in, flow) {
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
    // A mistake in the person's own `default` leaves out only that.
    if rejection.blame == Blame::Modes
        && let Some((next, mut named)) = candidate.without_default(&rejection.reasons)
    {
        flow.rejected();
        let mut settled = settle(next, config, built_in, flow);
        settled.report(&mut named, rejection.errors);
        return settled;
    }
    // Another mistake came first; one in the shape of `default` is named too.
    if rejection.blame == Blame::Modes
        && let Some(error) = (candidate.person.buffer_types.as_ref())
            .and_then(|types| types.get(super::mode_graph::DEFAULT_ROLES))
            .and_then(super::mode_graph::default_shape_error)
        && !rejection.reasons.contains(&error)
    {
        rejection.errors.push(error);
    }
    flow.rejected();
    if candidate.is_built_in() {
        // Nothing is left to leave out: the embedded preset is at fault.
        return Settled {
            compiled: CompiledKeymap {
                keymap: Arc::new(built_in.clone()),
                errors: rejection.reasons,
                advice: Vec::new(),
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
        self.person.table_properties.is_some() || self.person.buffer_types.is_some()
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
        // Under `keys.preset: null` the embedded preset's `default` does
        // not reach the buffer types written here.
        let preset_default = !matches!(section.get("preset"), Some(Value::Null));
        let graph = |bind| {
            super::named::configure_graph(
                built_in,
                config.table_properties.as_ref(),
                person.table_properties.as_ref(),
                config.buffer_types.as_ref(),
                bind,
                Some(&person.key_sources),
                preset_default,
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
                modes: person.table_properties.clone(),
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
                Section::Modes => &mut person.table_properties,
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
        for section in [&mut person.table_properties, &mut person.buffer_types] {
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

    /// This candidate without the person's `buffer-types.default`, when a
    /// reason names it, and the lines that say so. Tried once.
    fn without_default(&self, reasons: &[String]) -> Option<(Self, Vec<String>)> {
        use super::mode_graph::DEFAULT_ROLES;
        if self.narrowed {
            return None;
        }
        let path = format!("buffer-types.{DEFAULT_ROLES}");
        let reason = reasons
            .iter()
            .find_map(|reason| reason.strip_prefix(&path))?;
        let mut person = self.person.clone();
        let Some(Value::Mapping(types)) = &mut person.buffer_types else {
            return None;
        };
        types.remove(DEFAULT_ROLES)?;
        if types.is_empty() {
            person.buffer_types = None;
        }
        let reason = reason.trim_start_matches(['.', ':', ' ']);
        let next = Self {
            person,
            overlay: self.overlay.clone(),
            narrowed: true,
        };
        Some((next, vec![format!("{path} rejected: {reason}")]))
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
            next.person.table_properties = None;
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
                named: Vec::new(),
                example: String::new(),
                in_text: false,
                keys: HashSet::new(),
            });
            found.len() - 1
        });
        let mistake = &mut found[position];
        // Every section any of its failures comes from, as each buffer type
        // can take the mode from another one.
        for section in tables.person_sections(failure) {
            if !mistake.named.contains(&section) {
                mistake.named.push(section);
            }
        }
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
/// members removed in 0.6 are reported and not read: keys go in `key-tables`,
/// which [`compile_configuration`] reads, the leader and window key in
/// `variables`, and mouse gestures in the top-level `pointer`, which
/// [`compile_configuration`] compiles apart from `keys`.
pub fn compile(section: &Value, built_in: &Keymap) -> CompiledKeymap {
    let removed = super::table_section::removed_keys(Some(section)).collect::<Vec<_>>();
    if removed.is_empty() {
        return compile_section(section, built_in);
    }
    let mut members = section.as_mapping().cloned().unwrap_or_default();
    for (member, _) in super::table_section::REMOVED_KEYS {
        members.remove(member);
    }
    let mut compiled = compile_section(&Value::Mapping(members), built_in);
    compiled.errors.splice(0..0, removed);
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
    // The Vim preset or a preset file under the person's keys: its keys are
    // applied after the variables are settled, so they are checked here.
    let overlay = built_in
        .overrides
        .1
        .as_ref()
        .and_then(|tables| tables.person.as_ref())
        .and_then(|person| person.preset.clone());
    let expanded = match super::named::configure_graph(
        built_in,
        None,
        None,
        None,
        section.get("bind"),
        None,
        true,
    ) {
        Ok(map) => map,
        Err(reason) => {
            errors.push(format!("table properties rejected: {reason}"));
            built_in.clone()
        }
    };
    let built_in = &expanded;
    let Some(parsed) = parse_section(section, &mut errors) else {
        return CompiledKeymap {
            keymap: Arc::new(built_in.clone()),
            errors,
            advice: Vec::new(),
        };
    };
    // The configuration's variables over the preset's.
    let preset_variables = built_in.variables().clone();
    let (layered, rejected) = preset_variables.layer(&parsed.variables, true);
    // The control tables' entries for the editor's pending sequence and the
    // key hints decide which keys the editing tables may take. Their
    // ownership policy is checked before the variables are resolved; every
    // control table diagnostic is reported once they are.
    let controls = section.get(super::ui::CONTROL_TABLES);
    let input_policy = super::ui::compile(controls, &layered)
        .map(|compiled| compiled.bindings)
        .unwrap_or_default();
    let defer_policy = input_policy.input_policy_configured();
    errors.extend(
        rejected
            .into_iter()
            .map(|(name, error)| format!("{} rejected: {error}", variable_path(&name))),
    );
    let mut overrides = Overrides {
        preset: &preset_variables,
        declared: &parsed.variables,
        dropped: BTreeSet::new(),
        current: layered,
    };
    // Without the defaults, the prefixes are resolved against what is left of
    // the keymap, so a leader may take a key only a dropped default used.
    let stripped;
    let base = if parsed.standalone {
        let prefixes = super::actions::Prefixes::new(&overrides.current, overrides.preset);
        stripped = super::actions::without_defaults(built_in.clone(), prefixes);
        &stripped
    } else {
        built_in
    };

    let passes_allowed = overrides.count() + 2;
    let mut passes = 0;
    let mut compiled_controls = None;
    let resolution = loop {
        passes += 1;
        let candidate = expand(&overrides.current, base);
        // Of several keys too long, the one `stable_order` puts first.
        if let Some((authored, provenance)) = candidate
            .too_long
            .iter()
            .min_by_key(|(authored, _)| (authored.tokens().len(), authored.to_string()))
        {
            let Some(name) = blamed(provenance) else {
                errors.clear();
                errors.push(format!(
                    "keys section rejected: {authored} is more than {} keys with its variables expanded",
                    variables::MAX_KEYS
                ));
                return CompiledKeymap {
                    keymap: Arc::new(built_in.clone()),
                    errors,
                    advice: Vec::new(),
                };
            };
            let reason = format!("{authored} would be more than {} keys", variables::MAX_KEYS);
            errors.push(overrides.restore(name, &reason));
            continue;
        }
        let mut violations = validate::with_input_policy(
            &candidate.bindings,
            &candidate.namespaces,
            built_in.all_context_actions(),
            &base.overrides,
            (!defer_policy).then_some(&input_policy),
        );
        // A menu and its keys are written with the same variables, so no
        // variable moves a menu away from its keys. A menu without keys here
        // is one whose defaults are gone or one a configured mode graph
        // doesn't reach: `bind` may still continue it, and `apply` prunes it
        // if it does not.
        violations
            .retain(|violation| violation.kind != validate::ViolationKind::NamespaceUnreachable);
        // Every variable, `Leader` and `Window` among them, follows the
        // ordinary rules of keys and menus.
        if violations.is_empty()
            && let Some((name, reason)) =
                hidden_menu(&overrides.current, &candidate, base).or_else(|| {
                    overlay
                        .as_ref()
                        .and_then(|overlay| overlay_conflict(&overrides, overlay, &candidate, base))
                })
        {
            errors.push(overrides.restore(name, &reason));
            continue;
        }
        if violations.is_empty() {
            // A variable that lands on another entry of a built-in control
            // table conflicts there as it would in an editing table.
            match super::ui::compile(controls, &overrides.current) {
                Ok(compiled) => {
                    compiled_controls = Some(compiled);
                    break candidate;
                }
                Err(conflict)
                    if overrides
                        .current
                        .get(&conflict.name)
                        .is_some_and(|variable| variable.configured) =>
                {
                    errors.push(overrides.restore(conflict.name, &conflict.reason));
                    continue;
                }
                Err(conflict) => {
                    errors.push(format!(
                        "control tables rejected: {}; the built-in entries were kept",
                        conflict.reason
                    ));
                    break candidate;
                }
            }
        }

        let mut provenance = Provenance::new();
        for violation in &violations {
            for sequence in &violation.sequences {
                if let Some(source) = candidate.provenance.get(sequence) {
                    provenance.extend(source.iter().cloned());
                }
            }
        }
        let Some(name) = blamed(&provenance) else {
            // This is a built-in invariant failure, not a reader error. Keep
            // the editor usable and make the problem visible.
            errors.push(format!(
                "configured keymap could not be validated: {}",
                violations
                    .iter()
                    .min_by_key(|violation| violation_order(violation))
                    .map_or("", |violation| violation.message.as_str())
            ));
            return CompiledKeymap {
                keymap: Arc::new(built_in.clone()),
                errors,
                advice: Vec::new(),
            };
        };
        errors.push(overrides.restore(name, &summarize_violations(&violations)));
        if passes > passes_allowed {
            errors.push("configured keymap exceeded its bounded resolution passes".to_owned());
            return CompiledKeymap {
                keymap: Arc::new(built_in.clone()),
                errors,
                advice: Vec::new(),
            };
        }
    };
    let variables = Arc::new(overrides.current);
    let mut resolution = resolution;
    let left_out =
        leave_out_broken_list_entries(&mut resolution.bindings, section.get("bind"), &variables);
    // The keys the preset itself binds alone in each table, under the
    // variables in effect: a menu one of them hides is the preset's choice.
    let preset_exact = resolution
        .bindings
        .iter()
        .flat_map(|binding| {
            binding
                .owners()
                .map(|owner| (owner.to_owned(), binding.sequence.clone()))
                .collect::<Vec<_>>()
        })
        .collect::<HashSet<_>>();

    // Help and tutorials name default sequences whose bindings may be gone,
    // so without the defaults their spellings still come from the whole
    // built-in keymap, under the same variables.
    let complete = parsed.standalone.then(|| expand(&variables, built_in));
    let spelling = match &complete {
        Some(complete) => complete.spelling.clone(),
        None => resolution.spelling,
    };
    // Indexed for the tables it goes with, once.
    let mut keymap = Keymap::with_namespaces_under(
        resolution.bindings,
        resolution.namespaces,
        base.overrides.clone(),
    )
    .expect("the configured-keymap validator rejected every duplicate")
    .with_context_actions(built_in.all_context_actions().to_vec())
    .with_fast_pane_keys_enabled(built_in.fast_pane_keys())
    .with_spelling_metadata(variables, spelling);
    keymap.defaults_disabled = parsed.standalone;
    keymap.macros = super::macros::compile(section.get("macros"), &mut errors);
    let mut control_advice = Vec::new();
    if let Some(compiled) = compiled_controls {
        keymap.ui = compiled.bindings;
        errors.extend(compiled.errors);
        control_advice = compiled.advice;
    }
    let keymap = if keymap.overrides.1.is_some() {
        super::named::apply(section.get("bind"), keymap, &mut errors, defer_policy, flow)
    } else {
        super::actions::apply(section.get("bind"), keymap, &mut errors, defer_policy)
    };
    if parsed.standalone
        && let Some(way_out) = super::actions::missing_way_out(&keymap)
    {
        // A keymap that cannot be left would lock someone out of the editor
        // they need to repair it, so the built-in bindings stay underneath.
        let mut overlay = section.as_mapping().cloned().unwrap_or_default();
        overlay.remove("preset");
        let mut compiled = compile_checked(&Value::Mapping(overlay), built_in, flow);
        // What went wrong without the defaults often explains what is
        // missing, as when the entry meant to reach the palette was rejected.
        let mut reported = vec![format!(
            "preset: null rejected: no table has {}; the built-in bindings were kept; to leave every mode, add {}",
            way_out.missing, way_out.entries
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
    let mut advice = left_out;
    advice.append(&mut control_advice);
    advice.extend(unused_variables(
        keymap.variables(),
        &parsed.variables,
        &[section.get("bind"), controls],
    ));
    advice.extend(menus_the_person_hides(&keymap, &preset_exact));
    advice.extend(keys_the_person_replaces(&keymap, false));
    advice.extend(keys_the_preset_hides(&keymap));
    let keymap = match complete {
        Some(complete) => {
            super::actions::name_scoped_prefixes(keymap, &complete.namespaces, defer_policy)
        }
        None => keymap,
    };
    if section.get("scopes").is_some() {
        errors.push(
            "keys.scopes was removed in 0.5; use key-tables.<table>.bind and buffer-types role maps"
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
            .iter()
            .min_by_key(|violation| violation_order(violation))
            .map(|violation| violation.message.clone())
        });
        if let Some(conflict) = conflict {
            // One bounded retry under the factory policy. Recompile from the
            // source so edits depending on released keys are validated again;
            // unrelated UI owners and binding edits retain their usual rollback.
            let mut retry = section.clone();
            if let Some(tables) = retry
                .get_mut(super::ui::CONTROL_TABLES)
                .and_then(Value::as_mapping_mut)
            {
                tables.remove("prefix");
            }
            let mut compiled = compile_checked(&retry, built_in, flow);
            compiled.errors.insert(
                0,
                format!(
                    "{} rejected; the built-in entries were restored: {conflict}",
                    super::table_section::keys_path("prefix")
                ),
            );
            return compiled;
        }
    }
    CompiledKeymap {
        keymap: Arc::new(keymap),
        errors,
        advice,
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
        // `bind`, `leader`, `window` and `rebind` were removed in 0.6. They
        // are reported once, by `table_section`, and never read.
        if !matches!(
            key,
            "preset"
                | "variables"
                | "bind"
                | "leader"
                | "window"
                | "rebind"
                | "macros"
                | "defaults"
                | "pointer"
                | "ui"
                | "scopes"
                | super::ui::CONTROL_TABLES
        ) {
            errors.push(format!("keys section rejected: unknown member {key:?}"));
            return None;
        }
    }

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
    Some(Parsed {
        standalone,
        variables: parse_variables(mapping.get("variables"), errors),
    })
}

/// `keys.variables` as written: each name with its keys. Entries that are no
/// name and text are reported and left out; anything else leaves out all.
fn parse_variables(value: Option<&Value>, errors: &mut Vec<String>) -> Vec<(String, String)> {
    let entries = match value {
        None | Some(Value::Null) => return Vec::new(),
        Some(Value::Mapping(entries)) => entries,
        Some(_) => {
            errors.push(
                "keys.variables rejected: expected a mapping of variable names to keys".into(),
            );
            return Vec::new();
        }
    };
    if entries.len() > variables::MAX_VARIABLES {
        errors.push(format!(
            "keys.variables rejected: at most {} variables",
            variables::MAX_VARIABLES
        ));
        return Vec::new();
    }
    let mut declared = Vec::new();
    for (name, value) in entries {
        let Some(name) = name.as_str() else {
            errors.push("keys.variables: a variable's name must be text".into());
            continue;
        };
        let Some(value) = value.as_str() else {
            let reason = match value {
                // YAML reads `5` and `yes` as a number and a boolean.
                Value::Number(_) | Value::Bool(_) => {
                    format!(
                        "expected its keys, as text; quote them, as in '{}'",
                        yaml_scalar(value)
                    )
                }
                _ => "expected its keys, as text".to_owned(),
            };
            errors.push(format!("{} rejected: {reason}", variable_path(name)));
            continue;
        };
        declared.push((name.to_owned(), value.to_owned()));
    }
    declared
}

/// How the report of a variable nothing uses ends. The variable is still
/// declared, so the report rejects no entry.
const UNUSED_VARIABLE: &str = " is not used by any key, menu title or other variable";

/// The reports of the variables the configuration declares that nothing
/// uses: no key of its tables, no menu title and no other variable. A name
/// nothing uses is most often a misspelled override.
fn unused_variables(
    variables: &Variables,
    declared: &[(String, String)],
    tables: &[Option<&Value>],
) -> Vec<String> {
    // What the keys of the tables and the preset's variables use is used,
    // and so is what a used variable uses. A variable only an unused one
    // uses is unused too.
    let values = declared
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect::<HashMap<_, _>>();
    let mut pending = variables
        .iter()
        .filter(|(_, variable)| variable.preset)
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    for table in tables
        .iter()
        .filter_map(|tables| tables.and_then(Value::as_mapping))
        .flat_map(Mapping::values)
        .filter_map(Value::as_mapping)
    {
        pending.extend(
            table
                .keys()
                .filter_map(Value::as_str)
                .flat_map(str::split_whitespace),
        );
    }
    let mut used = HashSet::new();
    while let Some(word) = pending.pop() {
        if !used.insert(word) {
            continue;
        }
        if let Some(value) = values.get(word) {
            pending.extend(value.split_whitespace());
        }
    }
    declared
        .iter()
        .filter(|(name, _)| {
            variables.get(name).is_some_and(|variable| !variable.preset)
                && !used.contains(name.as_str())
        })
        .map(|(name, _)| format!("{}{UNUSED_VARIABLE}", variable_path(name)))
        .collect()
}

/// A menu a preset key hides once an override of the preset's variables
/// moves the menu, with the variable to blame: of several, the one
/// [`stable_order`] puts first, then the hiding key by the same order. A key of a table
/// hides a menu its table inherits when its keys are the menu's prefix or
/// begin it, as the table's own key wins there. A key that already hid the
/// menu under the preset's values is the preset's choice, as the directory
/// tree's `m` is.
///
/// The work is one pass over the bindings for each menu a moved variable
/// writes, and nothing when no other variable moved.
fn hidden_menu(
    variables: &Variables,
    candidate: &Resolution,
    base: &Keymap,
) -> Option<(Arc<str>, String)> {
    let graph = base.mode_graph()?;
    type Order = ((usize, String), (usize, String), String);
    let mut found: Option<(Order, (Arc<str>, String))> = None;
    for (namespace, default) in candidate.namespaces.iter().zip(base.namespaces()) {
        let Some(authored) = &namespace.authored else {
            continue;
        };
        let moved = variables
            .moved_by(authored)
            .into_iter()
            .filter(|name| variables.get(name).is_some_and(|variable| variable.preset))
            .collect::<Provenance>();
        if moved.is_empty() || namespace.sequence == default.sequence {
            continue;
        }
        let Some(table) = namespace.table.as_deref().and_then(|name| graph.id(name)) else {
            continue;
        };
        let prefix = &namespace.sequence;
        for (binding, original) in candidate.bindings.iter().zip(base.bindings()) {
            if binding.availability != super::BindingAvailability::Implemented
                || binding.sequence.len() > prefix.len()
                || !prefix.starts_with(&binding.sequence)
                || default.sequence.starts_with(&original.sequence)
            {
                continue;
            }
            let Some(owner) = binding
                .owners()
                .filter_map(|owner| graph.id(owner))
                .filter(|&owner| owner != table && super::actions::inherits(graph, owner, table))
                .filter_map(|owner| graph.get(owner).map(|mode| mode.name()))
                .min()
            else {
                continue;
            };
            let order = (
                stable_order(prefix),
                stable_order(&binding.sequence),
                owner.to_owned(),
            );
            if found.as_ref().is_some_and(|(best, _)| *best <= order) {
                continue;
            }
            let Some(name) = blamed_for(authored, &moved) else {
                continue;
            };
            let reason = format!(
                "{} runs {} in table {owner}, which hides the menu {prefix} ({}) there",
                binding.sequence,
                binding.target.name(),
                namespace.description,
            );
            found = Some((order, (name, reason)));
        }
    }
    found.map(|(_, report)| report)
}

/// `set` with each of `entries` it doesn't declare added.
fn with_own<'a>(
    set: &'a Variables,
    entries: &[(String, String)],
) -> std::borrow::Cow<'a, Variables> {
    let missing = entries
        .iter()
        .filter(|(name, _)| set.get(name).is_none())
        .cloned()
        .collect::<Vec<_>>();
    if missing.is_empty() {
        std::borrow::Cow::Borrowed(set)
    } else {
        std::borrow::Cow::Owned(set.layer(&missing, false).0)
    }
}

/// Leaves out each entry of a list table that the variables in effect make
/// break the list rule (`scopes::list_entry_rule`), such as the preset's
/// `Leader` entry under a leader of several keys one of which types, and
/// advises how to say so. The variable stays: elsewhere its keys are fine.
///
/// Advice rather than an error: nothing the person wrote was refused, and
/// the rest of the table works. No advice when the person's own entry in
/// that table names the same keys, whether it removes the entry with `null`
/// or binds them to something else, which is then checked as their own.
fn leave_out_broken_list_entries(
    bindings: &mut Vec<Binding>,
    bind: Option<&Value>,
    variables: &Variables,
) -> Vec<String> {
    let mut advice = Vec::new();
    bindings.retain(|binding| {
        let Some(authored) = binding.authored.as_ref() else {
            return true;
        };
        if !binding.modes.contains(&Mode::List) {
            return true;
        }
        let input_empty = binding.when == Some(super::program::EntryCondition::InputEmpty);
        let keys = binding.sequence.as_slice();
        let reason = super::scopes::list_entry_rule(&binding.sequence, input_empty)
            .err()
            .or_else(|| {
                keys.iter()
                    .skip(1)
                    .find(|key| {
                        matches!(
                            key.code,
                            crate::input::KeyCode::Escape | crate::input::KeyCode::Backspace
                        )
                    })
                    .map(|key| {
                        format!(
                            "after the first key, {key} drops an unfinished key sequence in a list; use another key there"
                        )
                    })
            });
        let Some(reason) = reason else {
            return true;
        };
        let table = binding.binding_mode.as_deref().unwrap_or("list");
        let written = bind
            .and_then(|bind| bind.get(table))
            .and_then(Value::as_mapping)
            .into_iter()
            .flat_map(Mapping::keys)
            .filter_map(Value::as_str)
            .any(|keys| {
                variables
                    .parse(keys)
                    .is_ok_and(|(sequence, _)| sequence == binding.sequence)
            });
        if !written {
            advice.push(format!(
                "{authored} in table {table} would be {}: {reason}; the entry was left out. \
                 Write {authored}: null in key-tables.{table}.bind to leave it out yourself, \
                 or bind another key there",
                binding.sequence
            ));
        }
        false
    });
    advice
}

/// The variable to blame for keys written as `authored`: the one they start
/// with, if it moved, and otherwise the one [`blamed`] picks of those they
/// come through.
fn blamed_for(authored: &Authored, moved: &Provenance) -> Option<Arc<str>> {
    match authored.tokens().first() {
        Some(variables::KeyToken::Variable(name)) if moved.contains(name) => Some(name.clone()),
        _ => blamed(moved),
    }
}

/// A key of the preset layered under the person's, the Vim preset or a
/// preset file, that a moved variable runs into, the one [`stable_order`]
/// puts first: a key in a table that
/// shares a mode with a moved preset key, whose keys begin or equal that
/// key's, so that one of them is refused or hides the other. Under the
/// preset's own values the same keys already met, as the Vim preset's `g g`
/// meets `Goto g`, is the preset's choice and no reason.
///
/// The moved keys are indexed by their first key, so each key of the layered
/// preset meets only the moved keys that begin like it.
fn overlay_conflict(
    overrides: &Overrides,
    overlay: &super::presets::Overlay,
    candidate: &Resolution,
    base: &Keymap,
) -> Option<(Arc<str>, String)> {
    let variables = &overrides.current;
    let graph = base.mode_graph()?;
    let tables = overlay.bind()?.as_mapping()?;
    let interesting = |name: &Arc<str>| variables.get(name).is_some_and(|variable| variable.preset);
    // The layered preset's keys may be written with variables of its own,
    // which the person's or the preset's variables may not declare: each set
    // reads them with those it lacks added.
    let own_entries = overlay
        .document
        .get("keys")
        .and_then(|keys| keys.get("variables"))
        .and_then(Value::as_mapping)
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name.as_str()?.to_owned(), value.as_str()?.to_owned())))
        .collect::<Vec<_>>();
    let own_current = with_own(variables, &own_entries);
    let own_preset = with_own(overrides.preset, &own_entries);
    // The moved keys of the preset underneath, by their first key.
    let mut moved = HashMap::<crate::input::KeyStroke, Vec<(usize, Provenance)>>::new();
    for (index, binding) in candidate.bindings.iter().enumerate() {
        let Some(authored) = &binding.authored else {
            continue;
        };
        let source = variables
            .moved_by(authored)
            .into_iter()
            .filter(interesting)
            .collect::<Provenance>();
        if source.is_empty() || binding.sequence == base.bindings()[index].sequence {
            continue;
        }
        if let Some(first) = binding.sequence.as_slice().first() {
            moved.entry(*first).or_default().push((index, source));
        }
    }
    if moved.is_empty() {
        return None;
    }
    // The modes that read each table, as bit sets.
    let modes = graph.modes().map(|(id, _)| id).collect::<Vec<_>>();
    let words = modes.len().div_ceil(64).max(1);
    let mut readers = HashMap::<super::mode_graph::ModeId, Vec<u64>>::new();
    for (bit, &mode) in modes.iter().enumerate() {
        for table in graph.binding_chain(mode) {
            readers.entry(table).or_insert_with(|| vec![0; words])[bit / 64] |= 1 << (bit % 64);
        }
    }
    let share = |a, b| match (readers.get(&a), readers.get(&b)) {
        (Some(a), Some(b)) => a.iter().zip(b).any(|(a, b)| a & b != 0),
        _ => false,
    };
    type Order = ((usize, String), (usize, String), String, String);
    let mut found: Option<(Order, (Arc<str>, String))> = None;
    for (table, entries) in tables {
        let (Some(name), Some(entries)) = (table.as_str(), entries.as_mapping()) else {
            continue;
        };
        let Some(owner) = graph.id(name) else {
            continue;
        };
        for (key, value) in entries {
            let Some(source) = key.as_str() else {
                continue;
            };
            if value.is_null() || value.get("menu").is_some() {
                continue;
            }
            let (Ok((sequence, _)), Ok((default, _))) =
                (own_current.parse(source), own_preset.parse(source))
            else {
                continue;
            };
            let Some(candidates) = sequence
                .as_slice()
                .first()
                .and_then(|first| moved.get(first))
            else {
                continue;
            };
            for &(index, ref provenance) in candidates {
                let binding = &candidate.bindings[index];
                let original = &base.bindings()[index];
                if !binding.sequence.starts_with(&sequence)
                    || original.sequence.starts_with(&default)
                {
                    continue;
                }
                let Some(other) = binding
                    .owners()
                    .filter_map(|table| graph.id(table))
                    .filter(|&other| {
                        share(owner, other) && !(other == owner && binding.sequence == sequence)
                    })
                    .filter_map(|other| graph.get(other).map(|mode| mode.name()))
                    .min()
                else {
                    continue;
                };
                let order = (
                    stable_order(&sequence),
                    stable_order(&binding.sequence),
                    name.to_owned(),
                    other.to_owned(),
                );
                if found.as_ref().is_some_and(|(best, _)| *best <= order) {
                    continue;
                }
                let Some(blame) = binding
                    .authored
                    .as_ref()
                    .and_then(|authored| blamed_for(authored, provenance))
                else {
                    continue;
                };
                let reason = format!(
                    "{sequence} in table {name} of the {} preset meets {} in table {other}",
                    overlay.name, binding.sequence,
                );
                found = Some((order, (blame, reason)));
            }
        }
    }
    found.map(|(_, report)| report)
}

/// How the report of a menu one of the person's keys hides ends. The key
/// wins in its table, as a key of a table wins over what it inherits, so
/// nothing is rejected.
const HIDDEN_MENU: &str = " is hidden in this table";

/// The reports of the menus the person's own keys hide: a key in a table
/// whose keys are the prefix of a menu the table inherits, or begin it, while
/// keys of that menu still reach the table. Only the menus the preset writes
/// with its own variables are looked at. A key the preset binds alone in
/// the same table, as the directory tree binds `m`, and a preset's keys, the
/// Vim preset's `g`, `z`, `m`, `i` and `a` among them, are the preset's
/// choice. One pass over the person's keys for each menu, and one over the
/// bindings for each key that matches.
fn menus_the_person_hides(
    keymap: &Keymap,
    preset_exact: &HashSet<(String, KeySequence)>,
) -> Vec<String> {
    let Some(graph) = keymap.mode_graph() else {
        return Vec::new();
    };
    let variables = keymap.variables();
    let titled = |authored: &Authored| {
        matches!(
            authored.tokens().first(),
            Some(variables::KeyToken::Variable(name))
                if variables.get(name).is_some_and(|variable| variable.preset)
        )
    };
    let menus = keymap
        .namespaces()
        .iter()
        .filter(|menu| menu.authored.as_ref().is_some_and(titled))
        .filter_map(|menu| Some((menu, graph.id(menu.table.as_deref()?)?)))
        .collect::<Vec<_>>();
    let mut reports = Vec::new();
    for binding in keymap
        .bindings()
        .iter()
        .filter(|binding| binding.configured_actions && !binding.from_preset)
    {
        let Some([_, table, source]) = binding
            .source_paths
            .iter()
            .find(|path| path.first().is_some_and(|section| section == "bind"))
            .map(Vec::as_slice)
        else {
            continue;
        };
        let Some(owner) = graph.id(table) else {
            continue;
        };
        if preset_exact.contains(&(table.clone(), binding.sequence.clone())) {
            continue;
        }
        // A key of the menu, from a table the person's table inherits.
        let reaches = |menu: &BindingNamespace| {
            keymap.bindings().iter().any(|other| {
                other.sequence.len() > menu.sequence.len()
                    && other.sequence.starts_with(&menu.sequence)
                    && other
                        .owners()
                        .filter_map(|name| graph.id(name))
                        .any(|other_owner| {
                            other_owner != owner
                                && super::actions::inherits(graph, owner, other_owner)
                        })
            })
        };
        // Of several, the outermost menu, as [`stable_order`] puts it.
        if let Some((menu, _)) = menus
            .iter()
            .filter(|(menu, menu_table)| {
                menu.sequence.starts_with(&binding.sequence)
                    && *menu_table != owner
                    && super::actions::inherits(graph, owner, *menu_table)
                    && reaches(menu)
            })
            .min_by_key(|(menu, menu_table)| {
                (
                    stable_order(&menu.sequence),
                    graph.get(*menu_table).map_or("", |mode| mode.name()),
                )
            })
        {
            reports.push(format!(
                "{}: the menu {} ({}) of table {}{HIDDEN_MENU}",
                super::table_section::key_path(table, source),
                menu.sequence,
                menu.description,
                menu.table.as_deref().unwrap_or_default(),
            ));
        }
    }
    reports.sort();
    reports.dedup();
    reports
}

/// The reports of the actions that longer keys of the person's took away, or
/// with `from_file` those of a preset file. One for each action, which can be
/// lost in other tables than the longer key's, where they borrow that one.
fn keys_the_person_replaces(keymap: &Keymap, from_file: bool) -> Vec<String> {
    let Some(tables) = &keymap.overrides.1 else {
        return Vec::new();
    };
    let mut reports = tables
        .replaced
        .iter()
        .filter(|one| one.from_file == from_file && !one.lost_in.is_empty())
        .map(|one| {
            let what = if one.from == one.table {
                format!("the preset's own {} ({})", one.sequence, one.description)
            } else {
                format!(
                    "the key {} ({}) of table {}",
                    one.sequence, one.description, one.from
                )
            };
            let place = match one.lost_in.split_first() {
                Some((first, [])) if *first == one.table => HIDDEN_MENU.to_owned(),
                Some((first, others)) if *first == one.table => {
                    format!("{HIDDEN_MENU} and in {}", named_list(others))
                }
                _ => format!(" is hidden in {}", named_list(&one.lost_in)),
            };
            format!(
                "{}: {what}{place}",
                super::table_section::key_path(&one.table, &one.by)
            )
        })
        .collect::<Vec<_>>();
    reports.sort();
    reports
}

/// How the report of a key of the person's that a preset key hides ends.
const HIDDEN_KEY: &str = " comes first";

/// The keys the person binds in a shared table that a preset key hides in a
/// table inheriting it, as `typing: {Ctrl-u: save}` is hidden in text by
/// `text-typing`'s own `Ctrl-u`: the key works in some tables and not in
/// others, which nothing else would say. Advice, saying where to write it.
fn keys_the_preset_hides(keymap: &Keymap) -> Vec<String> {
    let Some(graph) = keymap.mode_graph() else {
        return Vec::new();
    };
    // One line per entry of the person's, naming the tables that hide it.
    let mut hidden = std::collections::BTreeMap::<(String, String), BTreeSet<String>>::new();
    for binding in keymap
        .bindings()
        .iter()
        .filter(|binding| binding.configured_actions && !binding.from_preset)
    {
        let Some([_, table, source]) = binding
            .source_paths
            .iter()
            .find(|path| path.first().is_some_and(|section| section == "bind"))
            .map(Vec::as_slice)
        else {
            continue;
        };
        let Some(owner) = graph.id(table) else {
            continue;
        };
        // Replacing a key the preset has in the same table is no reason to
        // say nothing: the tables that hide the preset's key hide yours.
        // Every table that reads it, through `inherits` or `use-bindings`.
        for (mode, _) in graph.modes() {
            if mode == owner || !graph.binding_chain(mode).any(|id| id == owner) {
                continue;
            }
            let super::Lookup::Exact(found) = keymap.lookup_named(mode, &binding.sequence) else {
                continue;
            };
            let preset = !found.configured_actions || found.from_preset;
            if let Some(other) = found.owners().find(|other| *other != table.as_str())
                && preset
            {
                hidden
                    .entry((
                        super::table_section::key_path(table, source),
                        binding.sequence.to_string(),
                    ))
                    .or_default()
                    .insert(other.to_owned());
            }
        }
    }
    hidden
        .into_iter()
        .map(|((path, key), tables)| {
            format!(
                "{path}: the preset's own {key}{HIDDEN_KEY} in {}; to change the key there, write it in that table",
                named_list(&tables.into_iter().collect::<Vec<_>>())
            )
        })
        .collect()
}

/// `names` as prose, the first few and a count past them: `a, b and 11
/// more tables`.
fn named_list(names: &[String]) -> String {
    const SHOWN: usize = 3;
    match names {
        [] => String::new(),
        [one] => one.clone(),
        _ if names.len() <= SHOWN => {
            let (last, rest) = names.split_last().expect("several");
            format!("{} and {last}", rest.join(", "))
        }
        _ => format!(
            "{} and {} more tables",
            names[..SHOWN - 1].join(", "),
            names.len() - (SHOWN - 1)
        ),
    }
}

/// The keys of `built_in` with the variables written in them expanded as
/// `variables` has them.
fn expand(variables: &Variables, built_in: &Keymap) -> Resolution {
    let mut spelling = HashMap::new();
    let mut provenance_by_sequence: HashMap<KeySequence, Provenance> = HashMap::new();
    let mut too_long = Vec::new();
    let mut rewrite =
        |default: &KeySequence, authored: Option<&Authored>| -> (KeySequence, Provenance) {
            let (rewritten, source) = match authored {
                None => (default.clone(), Provenance::new()),
                Some(authored) => {
                    // Only an override of the preset's own variables can be left
                    // out to restore its keys.
                    let source = variables
                        .moved_by(authored)
                        .into_iter()
                        .filter(|name| variables.get(name).is_some_and(|variable| variable.preset))
                        .collect::<Provenance>();
                    match variables.expand(authored.tokens()) {
                        Ok(keys) => (keys, source),
                        Err(_) => {
                            too_long.push((authored.clone(), source.clone()));
                            (default.clone(), source)
                        }
                    }
                }
            };
            spelling.insert(default.clone(), rewritten.clone());
            provenance_by_sequence
                .entry(rewritten.clone())
                .or_default()
                .extend(source.iter().cloned());
            (rewritten, source)
        };
    let mut bindings = built_in.bindings().to_vec();
    for binding in &mut bindings {
        let (rewritten, source) = rewrite(&binding.sequence, binding.authored.as_ref());
        if binding.authored.is_some() {
            binding.source_paths = source
                .iter()
                .map(|name| vec!["variables".into(), name.to_string()])
                .collect();
        }
        binding.sequence = rewritten;
        if let Some(alias) = &mut binding.alias {
            *alias = rewrite(alias, binding.alias_authored.as_ref()).0;
        }
    }
    let mut namespaces = built_in.namespaces().to_vec();
    for namespace in &mut namespaces {
        namespace.sequence = rewrite(&namespace.sequence, namespace.authored.as_ref()).0;
    }
    Resolution {
        bindings,
        namespaces,
        spelling,
        provenance: provenance_by_sequence,
        too_long,
    }
}

/// The preset assignments an exported fragment will inherit once its
/// variables are applied: the preset's keys expanded as the keymap has its
/// variables, without validation or the configuration's own keys.
pub(super) fn export_base(map: &Keymap) -> Vec<Binding> {
    expand(map.variables(), &super::keymap_for(map.fast_pane_keys())).bindings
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

/// The order of [`stable_order`] for a violation: by its first keys, then
/// its message.
fn violation_order(violation: &validate::Violation) -> ((usize, String), String) {
    (
        violation
            .sequences
            .first()
            .map(stable_order)
            .unwrap_or_default(),
        violation.message.clone(),
    )
}

fn summarize_violations(violations: &[validate::Violation]) -> String {
    const DETAIL_LIMIT: usize = 3;
    // A key that types text, moved onto a binding while typing, is the
    // rule that explains it; the conflicts it also meets in Normal follow.
    let (mut leading, mut rest): (Vec<_>, Vec<_>) = violations
        .iter()
        .partition(|violation| violation.kind == validate::ViolationKind::TextKeyWhileTyping);
    // Each part in the order `stable_order` gives, not the preset's.
    leading.sort_by_cached_key(|violation| violation_order(violation));
    rest.sort_by_cached_key(|violation| violation_order(violation));
    // One conflict met in several modes of a table is said once.
    let mut messages = Vec::new();
    for violation in leading.into_iter().chain(rest) {
        if !messages.contains(&violation.message.as_str()) {
            messages.push(violation.message.as_str());
        }
    }
    let mut rendered = messages
        .iter()
        .take(DETAIL_LIMIT)
        .copied()
        .collect::<Vec<_>>()
        .join("; ");
    if messages.len() > DETAIL_LIMIT {
        rendered.push_str(&format!(
            "; and {} more conflict{}",
            messages.len() - DETAIL_LIMIT,
            plural(messages.len() - DETAIL_LIMIT)
        ));
    }
    rendered
}

#[cfg(test)]
mod tests {
    use crate::{
        command::{ColonCommand, Mode},
        input::KeyCode,
        keymap::{BindingScope, BindingTarget, Key, Lookup, default_keymap},
    };

    use super::*;

    /// The way to Normal the reports of a keymap that can't be left name.
    const ESCAPE: &str = "[fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]";

    /// The smallest standalone keymap the editor accepts: a way to the
    /// command palette and a way back to Normal mode.
    const WAY_OUT: &str = "keys:\n  preset: null\nkey-tables:\n  text-normal:\n    bind:\n      ':': open-command-palette\n  text-select:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  text-insert:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  text-replace:\n    bind:\n      Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n  terminal-typing:\n    bind:\n      'Ctrl-\\': [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n";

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
        value["key-tables"]["text-normal"]["bind"]["h"] = Value::String("move-down".into());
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
        // context-action key and every scoped binding of a special buffer
        // outside its typing modes, where every key is the person's.
        assert_eq!(
            exact(&compiled, Mode::Normal, "Tab"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::CodeAction
            ))
        );
        for binding in default_keymap().bindings().iter().filter(|binding| {
            binding.scope != BindingScope::Global
                && !binding.is_active_in(Mode::Insert)
                && !binding.is_active_in(Mode::Replace)
        }) {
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
            "keys:\n  preset: null\nkey-tables:\n  text-normal:\n    bind:\n      x: move-left\n",
        )
        .unwrap();
        let compiled = compile_document(&value, default_keymap());

        // No key is kept for being a way out: each mode is missing one.
        assert_eq!(
            compiled.errors,
            [
                "preset: null rejected: no table has open-command-palette in normal, mode-enter normal in select, mode-enter normal in insert, mode-enter normal in replace, mode-enter normal in terminal-insert; the built-in bindings were kept; to leave every mode, add key-tables.text-normal.bind: {':': open-command-palette}; key-tables.text-select.bind: {Esc: ESC}; key-tables.text-insert.bind: {Esc: ESC}; key-tables.text-replace.bind: {Esc: ESC}; key-tables.terminal-typing.bind: {'Ctrl-\\': ESC}".replace("ESC", ESCAPE)
            ]
        );
        // The entries it names are a configuration of their own: pasted in,
        // the keymap is accepted.
        let pasted: Value = serde_yaml::from_str(&format!(
            "keys: {{preset: null}}\nkey-tables:\n  text-normal: {{bind: {{x: move-left, ':': open-command-palette}}}}\n  text-select: {{bind: {{Esc: {ESCAPE}}}}}\n  text-insert: {{bind: {{Esc: {ESCAPE}}}}}\n  text-replace: {{bind: {{Esc: {ESCAPE}}}}}\n  terminal-typing: {{bind: {{'Ctrl-\\': {ESCAPE}}}}}\n"
        ))
        .unwrap();
        assert!(standalone(&compile_document(&pasted, default_keymap())));
        assert_eq!(
            exact(&compiled, Mode::Normal, "x"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::MoveLeft
            ))
        );
        assert!(exact(&compiled, Mode::Normal, "w").is_some());

        // `Esc` goes to the program in a terminal, so a way out written for
        // text is none there (C3).
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["key-tables"]
            .as_mapping_mut()
            .unwrap()
            .remove("terminal-typing");
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(
            compiled.errors,
            [format!(
                "preset: null rejected: no table has mode-enter normal in terminal-insert; the built-in bindings were kept; to leave every mode, add key-tables.terminal-typing.bind: {{'Ctrl-\\': {ESCAPE}}}"
            )]
        );
        // A conditional entry is no way out either.
        value["key-tables"]["terminal-typing"] = serde_yaml::from_str(
            "{bind: {Shift-Left: {steps: [{action: mode-enter, arg: normal}], when: persistent-session}}}",
        )
        .unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0].contains("mode-enter normal in terminal-insert"),
            "{:?}",
            compiled.errors
        );
        // And a terminal's Normal needs the palette (C4), which it inherits
        // from `modal` unless that is removed.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["key-tables"]["terminal-normal"] =
            serde_yaml::from_str("{bind: {':': null}}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(
            compiled.errors,
            [
                "preset: null rejected: no table has open-command-palette in terminal-normal; the built-in bindings were kept; to leave every mode, add key-tables.terminal-normal.bind: {':': open-command-palette}"
            ]
        );
    }

    #[test]
    fn without_defaults_prefix_conflicts_are_reported_as_they_are() {
        // A leader and window on one key is the window's fault, as with the
        // defaults, rather than a reason to drop all of `bind`.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["variables"]["Leader"] = Value::String("Ctrl-a".into());
        value["keys"]["variables"]["Window"] = Value::String("Ctrl-a".into());
        value["key-tables"]["text-normal"]["bind"]["Leader h"] = Value::String("move-down".into());
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0].starts_with("keys.variables.Window rejected"),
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
        value["keys"]["variables"]["Leader"] = Value::String("-".into());
        value["key-tables"]["text-normal"]["bind"]["Leader f"] = Value::String("move-down".into());
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0].starts_with("keys.variables.Leader rejected"),
            "{:?}",
            compiled.errors
        );
        assert_eq!(
            exact(&compiled, Mode::Normal, "Space f"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::MoveDown
            ))
        );

        // A leader on a key a table of yours binds alone is a prefix like
        // any other: your key wins in its table, and nothing is rejected.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["variables"]["Leader"] = Value::String("x".into());
        value["key-tables"]["text-normal"]["bind"] =
            serde_yaml::from_str("{ x: open-command-palette }").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            exact(&compiled, Mode::Normal, "x"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::OpenCommandPalette
            ))
        );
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
    fn without_defaults_no_key_is_kept_for_being_a_way_out() {
        let compiled = compile_document(&serde_yaml::from_str(WAY_OUT).unwrap(), default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        // `Ctrl-\\` in both its spellings goes with the other keys of the
        // preset; the terminal has the one written in `terminal-typing`.
        for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
            for keys in ["Ctrl-\\", "Ctrl-4"] {
                assert_eq!(exact(&compiled, mode, keys), None, "{mode:?} {keys}");
            }
        }
        let terminal = |keys: &str| match compiled.keymap.lookup_in(
            Mode::Insert,
            BindingScope::Terminal,
            &KeySequence::parse(keys).unwrap(),
        ) {
            Lookup::Exact(binding) => Some(binding.target),
            _ => None,
        };
        assert_eq!(
            terminal("Ctrl-\\"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::FitSelectionForNormalMode
            ))
        );
        // A legacy terminal's `Ctrl-4` reaches it as well.
        assert_eq!(
            terminal("Ctrl-4"),
            Some(BindingTarget::Editor(
                crate::command::EditorCommand::FitSelectionForNormalMode
            ))
        );
    }

    /// A terminal without the kitty keyboard protocol sends `Ctrl-\\` as the
    /// byte 0x1c, which arrives as `Ctrl-4`. Without a binding of its own,
    /// `Ctrl-4` is read as `Ctrl-\\`, with a preset or without one, in the
    /// lookup and so in the terminal's routing too.
    #[test]
    fn a_ctrl_4_without_a_binding_of_its_own_is_read_as_ctrl_backslash() {
        use crate::command::EditorCommand as C;
        use crate::keymap::terminal_input::Route;
        let terminal = |compiled: &CompiledKeymap, keys: &str| match compiled.keymap.lookup_in(
            Mode::Insert,
            BindingScope::Terminal,
            &KeySequence::parse(keys).unwrap(),
        ) {
            Lookup::Exact(binding) => Some(binding.target),
            _ => None,
        };
        let compiled = compile_document(&serde_yaml::from_str(WAY_OUT).unwrap(), default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        let escape = Some(BindingTarget::Editor(C::FitSelectionForNormalMode));
        assert_eq!(terminal(&compiled, "Ctrl-4"), escape);
        assert_eq!(
            compiled.keymap.terminal_input_route(Key::ctrl('4'), false),
            Route::EditorGrammar
        );
        // Text binds no `Ctrl-\\` here, so `Ctrl-4` finds nothing there.
        assert_eq!(exact(&compiled, Mode::Insert, "Ctrl-4"), None);
        // A `Ctrl-4` of its own comes first.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["key-tables"]["terminal-typing"]["bind"]["Ctrl-4"] =
            Value::String("pane-split-vertical".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert_eq!(
            terminal(&compiled, "Ctrl-4"),
            Some(BindingTarget::Editor(C::SplitVertical))
        );
        // And with the preset, in text as in terminals.
        let preset = compile_document(
            &serde_yaml::from_str("key-tables: {typing: {bind: {Ctrl-4: null}}}").unwrap(),
            default_keymap(),
        );
        assert!(preset.errors.is_empty(), "{:?}", preset.errors);
        assert_eq!(exact(&preset, Mode::Insert, "Ctrl-4"), escape);
        assert_eq!(terminal(&preset, "Ctrl-4"), escape);
    }

    /// `terminal-send-key` without an `arg` keeps none in the binding, so an
    /// export writes it as written and a moved variable is followed; the
    /// keys are filled in from the binding when it runs. An `arg` written
    /// stays as written.
    #[test]
    fn terminal_send_key_keeps_its_arg_as_written() {
        let compiled = configured(
            "keys: {variables: {Window: 'Ctrl-a b'}}\nkey-tables: {typing: {bind: {F8: terminal-send-key, F9: {action: terminal-send-key, arg: Ctrl-w}}}}",
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let binding = |keys: &str| match compiled.keymap.lookup_in(
            Mode::Insert,
            BindingScope::Terminal,
            &KeySequence::parse(keys).unwrap(),
        ) {
            Lookup::Exact(binding) => binding.clone(),
            other => panic!("{keys}: {other:?}"),
        };
        let variables = compiled.keymap.variables();
        let window = binding("Ctrl-a b Ctrl-a b");
        assert!(window.program.sends_binding_keys());
        assert_eq!(window.sent_keys(variables).to_string(), "Ctrl-a b");
        let f8 = binding("F8");
        assert!(f8.program.sends_binding_keys());
        assert_eq!(f8.sent_keys(variables).to_string(), "F8");
        assert!(!binding("F9").program.sends_binding_keys());
        let exported = crate::keymap::export::yaml(&compiled.keymap).unwrap();
        assert!(exported.contains("- terminal-send-key\n"), "{exported}");
        assert!(exported.contains("arg: Ctrl-w"), "{exported}");
        assert!(!exported.contains("arg: F8"), "{exported}");
        assert!(!exported.contains("arg: Ctrl-a"), "{exported}");
    }

    #[test]
    fn without_defaults_terminals_take_only_the_keys_written_for_them() {
        use crate::keymap::terminal_input::Route;
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["variables"]["Window"] = Value::String("Ctrl-a".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        let keymap = &compiled.keymap;
        // The window keys, copy and the session keys go with the preset,
        // the terminal's own `terminal-typing` keys too: every key typed into
        // a terminal reaches the program unless the person binds it.
        assert!(!keymap.terminal_clipboard_key(Key::ctrl('C')));
        for key in [
            Key::ctrl('w'),
            Key::ctrl('C'),
            crate::input::KeyStroke::new(KeyCode::Left, crate::input::Modifiers::SHIFT),
        ] {
            assert_eq!(
                keymap.terminal_input_route(key, true),
                Route::Child,
                "{key:?}"
            );
        }
        assert_eq!(
            keymap.terminal_input_route(Key::ctrl('a'), true),
            Route::Child
        );
        let terminal = |keys: &str| match keymap.lookup_in(
            Mode::Insert,
            BindingScope::Terminal,
            &KeySequence::parse(keys).unwrap(),
        ) {
            Lookup::Exact(binding) => Some(binding.target),
            _ => None,
        };
        assert_eq!(terminal("Ctrl-a l"), None);
        assert_eq!(terminal("Ctrl-a v"), None);
        // A key written in `typing` works in both.
        value["key-tables"]["typing"] =
            serde_yaml::from_str("{bind: {Window l: pane-focus-right}}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        let right = Some(BindingTarget::Editor(
            crate::command::EditorCommand::FocusWindowRight,
        ));
        assert_eq!(exact(&compiled, Mode::Insert, "Ctrl-a l"), right);
        assert_eq!(
            match compiled.keymap.lookup_in(
                Mode::Insert,
                BindingScope::Terminal,
                &KeySequence::parse("Ctrl-a l").unwrap(),
            ) {
                Lookup::Exact(binding) => Some(binding.target),
                _ => None,
            },
            right
        );
    }

    #[test]
    fn without_defaults_prefixes_take_keys_only_dropped_defaults_used() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["variables"]["Leader"] = Value::String("x".into());
        value["keys"]["variables"]["Window"] = Value::String("Ctrl-a".into());
        value["key-tables"]["text-normal"]["bind"]["Leader h"] = Value::String("move-down".into());
        value["key-tables"]["text-insert"]["bind"]["Window l"] =
            Value::String("pane-focus-right".into());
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
        // A built-in menu keeps its title where keys the editor keeps still
        // begin it. The leader and the window key are no exception: in
        // Insert nothing kept begins the window key, so the menu the person
        // starts there has the title they give it, here none.
        let named = |mode, keys| {
            let sequence = KeySequence::parse(keys).unwrap();
            compiled
                .keymap
                .menu_title(mode, BindingScope::Global, None, &sequence)
                .is_some()
        };
        assert!(named(Mode::Normal, "x"));
        assert!(!named(Mode::Insert, "Ctrl-a"));
        assert!(!named(Mode::Normal, "x g"));
        assert!(!named(Mode::Normal, "g"));

        // A built-in menu's key is not free when a buffer type keeps keys of
        // its own under it: the leader's menus would be hidden there, as for
        // any variable, so the leader stays.
        for (leader, reason) in [
            (
                "g",
                "g b runs goto-window-bottom in table changes-tree-normal, which hides the menu g b (Buffers) there",
            ),
            (
                "z",
                "z h runs media-pan-left in table media-normal, which hides the menu z h (Help) there",
            ),
        ] {
            let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
            value["keys"]["variables"]["Leader"] = Value::String(leader.into());
            let compiled = compile_document(&value, default_keymap());
            assert_eq!(
                compiled.errors,
                [format!(
                    "keys.variables.Leader rejected; the preset's Space was restored: {reason}"
                )]
            );
        }
    }

    #[test]
    fn without_defaults_only_the_leader_and_window_key_make_kept_keys_give_way() {
        let directory = |compiled: &CompiledKeymap, keys: &str| match compiled.keymap.lookup_in(
            Mode::Normal,
            BindingScope::Directory,
            &KeySequence::parse(keys).unwrap(),
        ) {
            Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. } => {
                Some(binding.target.name())
            }
            Lookup::NoMatch | Lookup::Prefix(_) => None,
        };
        // Another variable that lands on the keys a directory listing keeps
        // is left out and said, and the listing keeps its keys.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["variables"]["Goto"] = Value::String("z".into());
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0]
                .starts_with("keys.variables.Goto rejected; the preset's g was restored: "),
            "{:?}",
            compiled.errors
        );
        assert_eq!(directory(&compiled, "z z"), Some("view-align-center"));
        // The leader still takes the keys only dropped defaults used.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["variables"]["Leader"] = Value::String("x".into());
        value["key-tables"]["text-normal"]["bind"]["Leader h"] = Value::String("move-down".into());
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert_eq!(directory(&compiled, "z z"), Some("view-align-center"));
    }

    #[test]
    fn without_defaults_help_still_spells_every_built_in_prefix() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["variables"]["Window"] = Value::String("Ctrl-a".into());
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

        // The window prefix keeps its configured spelling; in a terminal's
        // typing modes nothing is left under it, so no menu is named there.
        let spelled = crate::key_spelling::resolve("{prefix:Ctrl-w}", &compiled.keymap)
            .unwrap()
            .text;
        assert_eq!(spelled, "Ctrl-a");
        assert!(
            compiled
                .keymap
                .menu_title(
                    Mode::Insert,
                    BindingScope::Terminal,
                    None,
                    &KeySequence::parse("Ctrl-a").unwrap()
                )
                .is_none()
        );
    }

    #[test]
    fn without_defaults_a_sequence_of_actions_is_a_way_out() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["key-tables"]["text-insert"]["bind"] = serde_yaml::from_str(
            "{ Esc: [move-left, fit-selection-for-normal-mode, { action: mode-enter, arg: normal }], 'Ctrl-\\': null, Ctrl-4: null }",
        )
        .unwrap();
        value["key-tables"]["text-normal"]["bind"] =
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
            value["key-tables"]["text-insert"]["bind"]["Esc"] =
                serde_yaml::from_str(program).unwrap();
            value["key-tables"]["text-insert"]["bind"]["Ctrl-\\"] = Value::Null;
            value["key-tables"]["text-insert"]["bind"]["Ctrl-4"] = Value::Null;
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
    fn without_defaults_the_fast_pane_keys_go_with_the_rest() {
        let value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        for fast in [false, true] {
            let compiled = compile_document(&value, &crate::keymap::keymap_for(fast));
            assert!(standalone(&compiled), "{:?}", compiled.errors);
            for mode in [Mode::Normal, Mode::Insert] {
                assert_eq!(exact(&compiled, mode, "Ctrl-h"), None, "{fast} {mode:?}");
            }
        }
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
            "directory-normal",
            "directory-select",
            "directory-tree-normal",
            "help-normal",
            "git-status-normal",
            "terminal-normal",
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
            advice: Vec::new(),
        };
        assert!(named(&preset, "directory-normal", "Enter").is_some());
        assert_eq!(
            named(&compiled, "directory-normal", "Enter"),
            named(&preset, "directory-normal", "Enter")
        );
        // The text modes start empty, and Markdown follows Normal.
        assert_eq!(named(&compiled, "text-normal", "Alt-o"), None);
        assert_eq!(named(&compiled, "markdown-normal", "Alt-o"), None);
        assert_eq!(named(&compiled, "markdown-normal", ":"), palette);
        // A buffer type's mode still takes configured keys over the copies.
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["key-tables"]["directory-normal"]["bind"] =
            serde_yaml::from_str("{':': null, F5: open-command-palette}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert_eq!(named(&compiled, "directory-normal", ":"), None);
        assert_eq!(named(&compiled, "directory-normal", "F5"), palette);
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
        for mode in [
            "directory-normal",
            "help-normal",
            "git-status-normal",
            "terminal-normal",
        ] {
            assert_eq!(kept[0].owner_in(graph, graph.id(mode).unwrap()), Some(mode));
        }
        assert_eq!(
            kept[0].owner_in(graph, graph.id("text-normal").unwrap()),
            None
        );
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
        value["key-tables"]["directory-normal"]["bind"] =
            serde_yaml::from_str("{'j j': move-up, ':': null}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        assert_eq!(named(&compiled, "directory-normal", "j"), None);
        assert_eq!(
            named(&compiled, "directory-normal", "j j"),
            Some(BindingTarget::Editor(C::MoveUp))
        );
        assert_eq!(named(&compiled, "directory-normal", ":"), None);
        for mode in ["help-normal", "git-status-normal"] {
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
        value["key-tables"]["text-normal"]["bind"]["F6"] =
            serde_yaml::from_str("{action: mode-enter, arg: source}").unwrap();
        value["key-tables"]["directory-normal"]["bind"] =
            serde_yaml::from_str("{F5: {action: mode-enter, arg: child}}").unwrap();
        value["key-tables"]["child"] = serde_yaml::from_str(
            "{inherits: directory-normal, bind: {j: move-up, Alt-o: null, Esc: {action: mode-enter, arg: normal}}}",
        )
        .unwrap();
        value["key-tables"]["source"] = serde_yaml::from_str(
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
            named(&compiled, "directory-normal", "j"),
            Some(BindingTarget::Editor(C::MoveDown))
        );
        assert_eq!(
            named(&compiled, "help-normal", "j"),
            Some(BindingTarget::Editor(C::MoveDown))
        );
        assert_eq!(named(&compiled, "source", "j"), None);
        assert_eq!(named(&compiled, "modal", "j"), None);
    }

    #[test]
    fn a_configured_root_mode_needs_no_preset_namespace() {
        use crate::command::EditorCommand as C;
        let config: crate::config::Config = serde_yaml::from_str(
            "key-tables: {composing: {display-name: COMPOSE, bind: {':': open-command-palette, i: [{action: mode-enter, arg: insert}, selection-collapse-start]}}}\n\
             buffer-types: {text: {normal: composing, select: text-select, insert: text-insert, replace: text-replace}}\n",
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
            compiled
                .keymap
                .menu_title(mode, BindingScope::Global, None, &space)
                .is_some()
        };
        assert!(!advertised(Mode::Normal));
        assert!(advertised(Mode::Select));
    }

    /// A standalone graph whose text modes inherit nothing of the preset, so
    /// only specialized buffer types use `modal`.
    const OWN_TEXT_MODES: &str = "buffer-types: {text: {normal: plain, insert: plain-insert}}\n\
         key-tables:\n  \
         plain: {display-name: PLAIN, bind: {':': open-command-palette, i: {action: mode-enter, arg: insert}}}\n  \
         plain-insert: {unbound-keys: pass-to-buffer, bind: {Esc: {action: mode-enter, arg: normal}}}\n  \
         terminal-typing: {bind: {'Ctrl-\\': {action: mode-enter, arg: normal}}}\n\
         keys:\n  \
         preset: null\n";

    #[test]
    fn without_defaults_a_table_only_specialized_buffer_types_use_keeps_its_keys_once() {
        use crate::command::EditorCommand as C;
        let config: crate::config::Config = serde_yaml::from_str(OWN_TEXT_MODES).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        for mode in [
            "directory-normal",
            "directory-select",
            "help-normal",
            "git-status-normal",
        ] {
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
        value["key-tables"]["goto"] = serde_yaml::from_str("{inherits: modal}").unwrap();
        value["key-tables"]["plain"]["bind"]["g"] =
            serde_yaml::from_str("{action: mode-enter, arg: goto}").unwrap();
        value["key-tables"]["goto"]["bind"] =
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
            named(&compiled, "directory-normal", "j"),
            Some(BindingTarget::Editor(C::MoveDown))
        );
    }

    #[test]
    fn without_defaults_a_key_assigned_under_a_shared_table_replaces_it_there_alone() {
        use crate::command::EditorCommand as C;
        let mut value: Value = serde_yaml::from_str(OWN_TEXT_MODES).unwrap();
        value["key-tables"]["directory-normal"]["bind"] =
            serde_yaml::from_str("{j j: move-up, ':': null}").unwrap();
        let config: crate::config::Config = serde_yaml::from_value(value).unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        // The directory's own key takes the place of the key it continues
        // and a null removes that key there, as for a copy of its own.
        assert_eq!(
            named(&compiled, "directory-normal", "j j"),
            Some(BindingTarget::Editor(C::MoveUp))
        );
        assert_eq!(named(&compiled, "directory-normal", "j"), None);
        assert_eq!(named(&compiled, "directory-normal", ":"), None);
        // Other buffer types keep both.
        for mode in ["help-normal", "git-status-normal"] {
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
        value["key-tables"]["modal"]["bind"] =
            serde_yaml::from_str("{j: move-up, Z: move-file-start, Alt-o: null, g: null}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert!(standalone(&compiled), "{:?}", compiled.errors);
        for mode in ["directory-normal", "help-normal", "git-status-normal"] {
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
            named(&compiled, "directory-tree-normal", "j"),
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
        for mode in ["directory-normal", "help-normal"] {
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
            "key-tables: {composing: {bind: {':': open-command-palette, Leader f: open-file-picker, Window h: pane-focus-left}}}\n\
             buffer-types: {text: {normal: composing, select: text-select, insert: text-insert, replace: text-replace}}\n\
             keys: {variables: {Leader: F12, Window: Ctrl-a}}\n",
        )
        .unwrap();
        let compiled = compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.keymap.variables().single_key("Leader").unwrap(),
            crate::input::KeyStroke::plain(KeyCode::Function(12))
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
            "key-tables: {modal: {bind: {':': null}}, text-normal: {display-name: NAV}}\n",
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
                .get(graph.id("text-normal").unwrap())
                .unwrap()
                .display_name(),
            "NAV"
        );
    }

    #[test]
    fn a_configured_graph_without_a_way_out_restores_the_preset_graph() {
        for bind in ["", "bind: oops", "bind: {F5: move-right}"] {
            let config: crate::config::Config = serde_yaml::from_str(&format!(
                "key-tables: {{composing: {{{bind}}}}}\n\
                 buffer-types: {{text: {{normal: composing, select: text-select, insert: text-insert, replace: text-replace}}}}\n",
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
            assert_eq!(graph.get(normal).unwrap().name(), "text-normal", "{bind}");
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
        let config: crate::config::Config = serde_yaml::from_str(
            "keys: {preset: vim}\nkey-tables: {text-normal: {bind: {F6: undo}}}",
        )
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
    fn without_defaults_a_removed_rebind_is_reported_and_not_read() {
        let mut value: Value = serde_yaml::from_str(WAY_OUT).unwrap();
        value["keys"]["rebind"] = serde_yaml::from_str("{Space g: Leader G}").unwrap();
        let compiled = compile_document(&value, default_keymap());
        assert_eq!(
            compiled.errors,
            [super::super::table_section::REMOVED_REBIND]
        );
        assert!(standalone(&CompiledKeymap {
            keymap: compiled.keymap.clone(),
            errors: Vec::new(),
            advice: Vec::new(),
        }));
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
        source["key-tables"]["mine"] = serde_yaml::from_str("{inherits: missing}").unwrap();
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
                "keys:\n  defaults: {defaults}\nkey-tables: {{text-normal: {{bind: {{F6: yank}}}}}}\n"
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
            // Bound means taken, exactly or as the first key of a sequence.
            assert_eq!(
                changed
                    .terminal_input_route(Key::plain(crate::input::KeyCode::Function(11)), false),
                crate::keymap::terminal_input::Route::EditorGrammar
            );
        }
    }

    #[test]
    fn a_variable_moves_every_key_written_with_it() {
        let value: Value = serde_yaml::from_str("variables: {Leader: Ctrl-x}\n").unwrap();
        let compiled = compile(&value, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.keymap.variables().single_key("Leader").unwrap(),
            Key::ctrl('x')
        );
        let found = |keys: &str| match compiled
            .keymap
            .lookup(Mode::Normal, &KeySequence::parse(keys).unwrap())
        {
            Lookup::Exact(binding) => Some(binding.clone()),
            _ => None,
        };
        let log = found("Ctrl-x g l").unwrap();
        assert_eq!(log.target, BindingTarget::Colon(ColonCommand::GitLog));
        assert_eq!(log.source_paths, [["variables", "Leader"]]);
        assert_eq!(log.authored.unwrap().to_string(), "Git l");
        assert!(found("Space g l").is_none());
        // A literal Space after the leader stays Space.
        assert!(found("Ctrl-x Space").is_some());
        assert!(matches!(
            compiled
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Ctrl-x g").unwrap()),
            Lookup::Prefix(_)
        ));
    }

    #[test]
    fn malformed_sections_are_non_fatal() {
        let compiled = compile(&Value::Bool(true), default_keymap());
        assert_eq!(
            compiled.keymap.variables().single_key("Leader").unwrap(),
            Key::char(' ')
        );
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
            "keys: {variables: {Leader: '1'}}",
            "keys: {variables: {Leader: Tab}}",
        ] {
            let compiled = configured(source);
            assert!(!compiled.errors.is_empty(), "accepted {source}");
            assert_eq!(
                compiled.keymap.variables().single_key("Leader").unwrap(),
                Key::char(' ')
            );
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

        // A key the grammar reserves leaves out its own entry and nothing else.
        let compiled = configured(
            "keys: {variables: {Leader: Ctrl-x}}\nkey-tables: {text-normal: {bind: {'F12 Esc e': open-explorer, F10: open-file-picker}}}",
        );
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert_eq!(
            compiled.keymap.variables().single_key("Leader").unwrap(),
            Key::ctrl('x')
        );
        assert!(matches!(
            compiled.keymap.lookup(Mode::Normal, &KeySequence::parse("F10").unwrap()),
            Lookup::Exact(binding) if binding.target == BindingTarget::Editor(EditorCommand::OpenFilePicker)
        ));

        // Grammar-owned reservations do not apply to a literal Tab in Insert
        // mode, or to the directory tree's direct numbered pane commands.
        let compiled = configured("key-tables: {text-insert: {bind: {Tab: insert-newline}}}");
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
            "key-tables: {text-normal: {bind: {'F12 Ctrl-n': move-left}}}",
            "key-tables: {text-insert: {bind: {'Ctrl-w Ctrl-p': move-left}}}",
        ] {
            let compiled = configured(source);
            assert!(!compiled.errors.is_empty(), "accepted {source}");
            validate::assert_valid(&compiled.keymap);
        }

        // While typing every prefix opens the hints too, so its hint-scroll
        // keys are reserved there as in Normal and Select.
        for mode_name in ["text-insert", "text-replace", "typing"] {
            let compiled = configured(&format!(
                "key-tables: {{{mode_name}: {{bind: {{'F12 Ctrl-n': move-left}}}}}}"
            ));
            assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
            assert!(
                compiled.errors[0].contains("Ctrl-n scrolls the key hints"),
                "{:?}",
                compiled.errors
            );
        }
    }

    /// Typed text stays text: a key that types a character can't start a
    /// binding in a typing table, where the grammar would lose it.
    #[test]
    fn a_character_cannot_start_a_binding_while_typing() {
        // The message names the table, not a mode's display name.
        for (table, source) in [
            (
                "text-insert",
                "key-tables: {text-insert: {bind: {'j k': save}}}",
            ),
            ("typing", "key-tables: {typing: {bind: {a: save}}}"),
            (
                "terminal-typing",
                "key-tables: {terminal-typing: {bind: {'Space x': save}}}",
            ),
        ] {
            let compiled = configured(source);
            assert_eq!(compiled.errors.len(), 1, "{source}: {:?}", compiled.errors);
            let error = &compiled.errors[0];
            assert!(
                error.starts_with(&format!("key-tables.{table}.bind."))
                    && error.contains("types text")
                    && !error.contains("INS"),
                "{source}: {error}"
            );
        }
        for source in [
            "key-tables: {text-insert: {bind: {'F5 j': save}}}",
            "key-tables: {typing: {bind: {Alt-a: save}}}",
        ] {
            let compiled = configured(source);
            assert!(
                compiled.errors.is_empty(),
                "{source}: {:?}",
                compiled.errors
            );
        }
    }

    fn configured(source: &str) -> CompiledKeymap {
        let value: Value = serde_yaml::from_str(source).unwrap();
        compile_document(&value, default_keymap())
    }

    #[test]
    fn leader_and_literal_space_have_distinct_meanings() {
        let compiled = configured(
            "keys: {variables: {Leader: Ctrl-x}}\nkey-tables: {text-normal: {bind: {Space: directory-open}}}\n",
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.keymap.variables().single_key("Leader").unwrap(),
            Key::ctrl('x')
        );
        assert!(matches!(
            compiled.keymap.lookup(Mode::Normal, &KeySequence::parse("Space").unwrap()),
            Lookup::Exact(binding) if binding.target == BindingTarget::Editor(crate::command::EditorCommand::OpenExplorer)
        ));

        // With the leader on Space, the key hides the leader's menu in its
        // table, as any key hides a menu it begins, and that is said.
        let hiding = configured("key-tables: {text-normal: {bind: {Space: directory-open}}}\n");
        assert!(hiding.errors.is_empty(), "{:?}", hiding.errors);
        assert_eq!(
            hiding.advice,
            [
                "key-tables.text-normal.bind.Space: the menu Space (Application commands) of table modal is hidden in this table"
            ]
        );
        assert!(matches!(
            hiding
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Space").unwrap()),
            Lookup::Exact(_)
        ));
        // In the menu's own table it is a conflict with the menu's keys.
        let conflict = configured("key-tables: {modal: {bind: {Space: directory-open}}}\n");
        assert_eq!(conflict.errors.len(), 1, "{:?}", conflict.errors);
        assert!(
            conflict.errors[0].starts_with("key-tables.modal.bind.Space")
                && conflict.errors[0].contains(" in table modal"),
            "{:?}",
            conflict.errors
        );
        assert!(matches!(
            conflict
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Space e").unwrap()),
            Lookup::Exact(_)
        ));
    }

    #[test]
    fn an_alias_key_moves_with_null_and_a_binding() {
        let compiled =
            configured("key-tables: {modal: {bind: {',': null, F12: selection-keep-primary}}}\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let binding = compiled
            .keymap
            .bindings()
            .iter()
            .find(|binding| binding.sequence == KeySequence::parse("Space s c").unwrap())
            .unwrap();
        assert!(matches!(
            compiled
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse(",").unwrap()),
            Lookup::NoMatch
        ));
        assert!(matches!(
            compiled.keymap.lookup(Mode::Normal, &KeySequence::parse("F12").unwrap()),
            Lookup::Exact(found) if found.target == binding.target
        ));
    }

    #[test]
    fn invalid_window_and_conflicting_variables_are_rolled_back() {
        let invalid = configured("keys: {variables: {Window: a}}\n");
        assert_eq!(
            invalid.keymap.variables().single_key("Window").unwrap(),
            Key::ctrl('w')
        );
        assert!(
            invalid.errors[0].starts_with("keys.variables.Window rejected"),
            "{:?}",
            invalid.errors
        );

        let collision = configured("keys: {variables: {Leader: q}}\n");
        assert_eq!(
            collision.keymap.variables().single_key("Leader").unwrap(),
            Key::char(' ')
        );
        assert!(
            collision.errors.iter().any(|error| error
                .starts_with("keys.variables.Leader rejected; the preset's Space was restored: ")),
            "{:?}",
            collision.errors
        );
        assert!(matches!(
            collision
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("Space e").unwrap()),
            Lookup::Exact(_)
        ));

        let window_collision = configured("keys: {variables: {Window: Ctrl-x}}\n");
        assert_eq!(
            window_collision
                .keymap
                .variables()
                .single_key("Window")
                .unwrap(),
            Key::ctrl('w')
        );
        assert!(
            window_collision.errors.iter().any(|error| error
                .starts_with("keys.variables.Window rejected; the preset's Ctrl-w was restored: ")),
            "{:?}",
            window_collision.errors
        );
        // A character as the window key meets the typing rule first, which
        // is what the report leads with.
        let character = configured("keys: {variables: {Window: w}}\n");
        assert!(
            character.errors.iter().any(|error| error
                .strip_prefix(
                    "keys.variables.Window rejected; the preset's Ctrl-w was restored: w "
                )
                .and_then(|reason| reason.split_once("; "))
                .is_some_and(|(first, _)| first.contains("starts with a key that types text"))),
            "{:?}",
            character.errors
        );

        // The rest of the file loads: a variable of one's own, and the keys
        // written with it.
        let rest = configured(
            "keys: {variables: {Leader: q, Tools: F5}}\nkey-tables: {text-normal: {bind: {Tools a: select-all, Leader q: move-left}}}\n",
        );
        assert_eq!(rest.errors.len(), 1, "{:?}", rest.errors);
        assert!(matches!(
            rest.keymap
                .lookup(Mode::Normal, &KeySequence::parse("F5 a").unwrap()),
            Lookup::Exact(_)
        ));
        assert!(matches!(
            rest.keymap
                .lookup(Mode::Normal, &KeySequence::parse("Space q").unwrap()),
            Lookup::Exact(_)
        ));
    }

    #[test]
    fn structural_and_sequence_bounds_reject_without_panicking() {
        for source in [
            "keys:\n  unknown: true\n",
            "keys:\n  rebind: nope\n",
            "keys:\n  variables: nope\n",
            "keys:\n  variables: {Leader: NotAKey}\n",
            "keys:\n  variables: {Leader: Shift-g}\n",
            "keys:\n  variables: {Leader: Ctrl-Window}\n",
            "keys:\n  variables: {Leader: [Space]}\n",
            "keys:\n  variables: {Tools: a b c d e f g h i}\n",
        ] {
            let compiled = configured(source);
            assert!(!compiled.errors.is_empty(), "{source}");
            assert_eq!(
                compiled.keymap.variables().single_key("Leader").unwrap(),
                Key::char(' ')
            );
        }

        // A leader of several keys is fine; the list's entry for it, which
        // would have filter text, is left out with advice.
        let typed = configured("keys:\n  variables: {Leader: Space e}\n");
        assert_eq!(typed.errors, [""; 0]);
        assert!(
            typed
                .advice
                .iter()
                .all(|line| line.starts_with("Leader in ")),
            "{:?}",
            typed.advice
        );
        assert!(
            typed.advice[0]
                .starts_with("Leader in table list would be Space e: Space is filter text")
        );

        let bound = configured("keys:\n  variables: {Leader: Ctrl-x, Long: a b c d e f g h i}\n");
        assert_eq!(
            bound.errors,
            ["keys.variables.Long rejected: expected 1 through 8 keys"]
        );
        assert_eq!(
            bound.keymap.variables().single_key("Leader").unwrap(),
            Key::ctrl('x')
        );

        let resolved_bound = configured(
            "keys:\n  variables: {Leader: Ctrl-x, Deep: F13 a b c d e f g}\nkey-tables: {text-normal: {bind: {Deep x: move-left, Deep: {menu: Mine}}}}\n",
        );
        assert_eq!(
            resolved_bound.errors,
            [
                "key-tables.text-normal.bind.Deep x: Deep x is more than 8 keys with its variables expanded",
                "key-tables.text-normal.bind.Deep: no key of table text-normal or of a table that inherits it begins with F13 a b c d e f g; the title is left out",
            ]
        );
        assert_eq!(
            resolved_bound
                .keymap
                .variables()
                .single_key("Leader")
                .unwrap(),
            Key::ctrl('x')
        );

        // An override that makes the preset's own keys too long is left out,
        // and the preset's keys come back.
        let preset_bound = configured("keys:\n  variables: {Git: F13 a b c d e f g}\n");
        assert_eq!(
            preset_bound.errors,
            [
                "keys.variables.Git rejected; the preset's Leader g was restored: Git B would be more than 8 keys"
            ]
        );
        assert!(exact(&preset_bound, Mode::Normal, "Space g g").is_some());
    }

    #[test]
    fn modified_character_window_keys_are_accepted() {
        let compiled = configured("keys: {variables: {Window: Ctrl-a}}\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.keymap.variables().single_key("Window").unwrap(),
            Key::ctrl('a')
        );
    }

    #[test]
    fn the_variable_count_bound_rejects_257_entries() {
        let declared = (0..257)
            .map(|index| {
                (
                    Value::String(format!("Tool{index}")),
                    Value::String("F12".to_owned()),
                )
            })
            .collect::<Mapping>();
        let section = Value::Mapping(Mapping::from_iter([(
            Value::String("variables".to_owned()),
            Value::Mapping(declared),
        )]));
        let compiled = compile(&section, default_keymap());
        assert_eq!(
            compiled.errors,
            ["keys.variables rejected: at most 256 variables"]
        );
    }

    /// Without a preset, the person's variables move their keys as they do
    /// over one, the built-in `Leader` and `Window` are there to use, and a
    /// variable only a control table uses is used.
    #[test]
    fn variables_work_without_a_preset_and_in_control_tables() {
        let compiled = configured(
            "keys: {preset: null, variables: {Go: F5, Pick: F6, Idle: F7}}\nkey-tables:\n  text-normal: {bind: {':': open-command-palette, Go a: select-all, Leader w: save}}\n  text-select: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-insert: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-replace: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  terminal-typing: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  picker: {bind: {Pick: accept}}\n",
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.advice,
            ["keys.variables.Idle is not used by any key, menu title or other variable"]
        );
        for keys in ["F5 a", "Space w"] {
            let sequence = KeySequence::parse(keys).unwrap();
            assert!(
                matches!(
                    compiled.keymap.lookup(Mode::Normal, &sequence),
                    Lookup::Exact(_)
                ),
                "{keys}"
            );
        }
        assert_eq!(
            compiled.keymap.ui().lookup(
                crate::keymap::ui::Owner::FilePicker,
                crate::input::KeyStroke::plain(KeyCode::Function(6))
            ),
            Some(crate::keymap::ui::Action::Accept)
        );
    }

    #[test]
    fn a_variable_nothing_uses_is_reported_and_rejects_nothing() {
        let compiled = configured(
            "keys: {variables: {Leadr: Ctrl-x, Tools: F5, Used: F6}}\nkey-tables: {text-normal: {bind: {Used a: select-all}}}\n",
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.advice,
            [
                "keys.variables.Leadr is not used by any key, menu title or other variable",
                "keys.variables.Tools is not used by any key, menu title or other variable",
            ]
        );
        assert_eq!(
            compiled.keymap.variables().single_key("Leader").unwrap(),
            Key::char(' ')
        );
        // A variable that another uses is used.
        let chained = configured(
            "keys: {variables: {Base: F5, Tools: Base t}}\nkey-tables: {text-normal: {bind: {Tools a: select-all}}}\n",
        );
        assert!(chained.advice.is_empty(), "{:?}", chained.advice);
        // One only an unused variable uses is unused too.
        let unused = configured("keys: {variables: {Aa: F5, Bb: Aa x}}\n");
        assert_eq!(
            unused.advice,
            [
                "keys.variables.Aa is not used by any key, menu title or other variable",
                "keys.variables.Bb is not used by any key, menu title or other variable",
            ]
        );
        // A person's variable that an override of the preset's uses is used.
        let override_uses = configured("keys: {variables: {Mine: F12, Leader: Mine}}\n");
        assert!(
            override_uses.advice.is_empty(),
            "{:?}",
            override_uses.advice
        );
        assert_eq!(
            override_uses
                .keymap
                .variables()
                .single_key("Leader")
                .unwrap(),
            Key::plain(KeyCode::Function(12))
        );
    }

    #[test]
    fn a_variable_that_is_no_text_or_no_name_is_reported_quoted() {
        for (value, quoted) in [("5", "'5'"), ("true", "'true'")] {
            let compiled = configured(&format!("keys: {{variables: {{Tools: {value}}}}}\n"));
            assert_eq!(
                compiled.errors,
                [format!(
                    "keys.variables.Tools rejected: expected its keys, as text; quote them, as in {quoted}"
                )]
            );
        }
        let compiled = configured("keys: {variables: {\"Bad\\u001b[2J\": F5}}\n");
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0].starts_with("keys.variables.\"Bad\\u{1b}[2J\" rejected: "),
            "{:?}",
            compiled.errors
        );
        assert!(!compiled.errors[0].contains('\u{1b}'));
    }

    #[test]
    fn a_moved_nested_variable_moves_its_menu_and_its_title() {
        let compiled = configured("keys: {variables: {Leader: F12, Git: Leader G}}\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            exact(&compiled, Mode::Normal, "F12 G g"),
            Some(BindingTarget::Colon(ColonCommand::GitStatus))
        );
        assert_eq!(exact(&compiled, Mode::Normal, "F12 g g"), None);
        assert!(exact(&compiled, Mode::Normal, "F12 f").is_some());
        let title = |keys: &str| {
            compiled
                .keymap
                .menu_title(
                    Mode::Normal,
                    BindingScope::Global,
                    None,
                    &KeySequence::parse(keys).unwrap(),
                )
                .map(|title| title.to_string())
        };
        assert_eq!(title("F12 G").as_deref(), Some("Git"));
        assert_eq!(title("F12 l g").as_deref(), Some("Language navigation"));
        assert_eq!(title("F12 g"), None);

        // An override that leaves a nested preset variable too long is left
        // out for it, and the rest keep the preset's keys.
        let broken = configured("keys: {variables: {Lsp: a b c d e f g h}}\n");
        assert_eq!(
            broken.errors,
            [
                "keys.variables.Lsp rejected: it leaves LspGoto without keys: Lsp g is more than 8 keys with its variables expanded"
            ]
        );
        assert!(exact(&broken, Mode::Normal, "Space l g d").is_some());
    }

    #[test]
    fn a_moved_menu_a_preset_key_would_hide_keeps_the_preset_keys() {
        for fast in [false, true] {
            let built_in = crate::keymap::keymap_for(fast);
            let compile = |source: &str| {
                let value: Value = serde_yaml::from_str(source).unwrap();
                compile_document(&value, &built_in)
            };
            // The directory listing binds `-` itself, so Goto on `-` would
            // be gone there.
            let compiled = compile("keys: {variables: {Goto: '-'}}\n");
            assert_eq!(compiled.errors.len(), 1, "{fast}: {:?}", compiled.errors);
            assert!(
                compiled.errors[0].starts_with(
                    "keys.variables.Goto rejected; the preset's g was restored: - runs "
                ) && compiled.errors[0].ends_with(" which hides the menu - (Goto) there"),
                "{:?}",
                compiled.errors
            );
            assert!(exact(&compiled, Mode::Normal, "g g").is_some());
            let compiled = compile("keys: {variables: {Goto: q}}\n");
            assert_eq!(compiled.errors.len(), 1, "{fast}: {:?}", compiled.errors);
            assert!(compiled.errors[0].starts_with("keys.variables.Goto rejected; "));
            // What the preset hides under its own values is its choice: the
            // directory tree's own `m` stays when Match moves.
            let compiled = compile("keys: {variables: {Match: F5}}\n");
            assert!(compiled.errors.is_empty(), "{fast}: {:?}", compiled.errors);
            assert!(exact(&compiled, Mode::Normal, "F5 i w").is_some());
        }
    }

    #[test]
    fn a_menu_the_persons_key_hides_is_reported_and_the_key_kept() {
        let compiled = configured(
            "keys: {variables: {Goto: F5}}\nkey-tables: {text-normal: {bind: {F5: save}}}\n",
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.advice,
            [
                "key-tables.text-normal.bind.F5: the menu F5 (Goto) of table modal is hidden in this table"
            ]
        );
        assert_eq!(
            exact(&compiled, Mode::Normal, "F5").map(|target| target.name()),
            Some("save")
        );
        // Without moving anything.
        let compiled = configured("key-tables: {text-normal: {bind: {g: save}}}\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            compiled.advice,
            [
                "key-tables.text-normal.bind.g: the menu g (Goto) of table modal is hidden in this table"
            ]
        );
        // The window key's menu keeps 0.5's rules, and the Vim preset's own
        // keys are its choice.
        for source in [
            "key-tables: {text-insert: {bind: {Ctrl-w: delete-word-backward}}}\n",
            "keys: {preset: vim}\n",
        ] {
            assert!(configured(source).errors.is_empty(), "{source}");
        }
    }

    #[test]
    fn a_moved_menu_is_blamed_on_its_own_variable_first() {
        let variables = default_keymap().variables();
        let (_, authored) = variables.parse("LspGoto d").unwrap();
        let authored = authored.unwrap();
        let moved = |names: &[&str]| {
            names
                .iter()
                .map(|name| Arc::from(*name))
                .collect::<Provenance>()
        };
        // The menu's own variable, though `Lsp` sorts first.
        assert_eq!(
            blamed_for(&authored, &moved(&["Lsp", "LspGoto"])).as_deref(),
            Some("LspGoto")
        );
        // Then the one it comes through.
        assert_eq!(
            blamed_for(&authored, &moved(&["Lsp"])).as_deref(),
            Some("Lsp")
        );
    }

    #[test]
    fn a_moved_variable_that_meets_the_vim_presets_key_is_left_out() {
        let compiled = configured("keys: {preset: vim, variables: {Goto: Ctrl-r}}\n");
        assert_eq!(compiled.errors.len(), 1, "{:?}", compiled.errors);
        assert!(
            compiled.errors[0].starts_with(
                "keys.variables.Goto rejected; the preset's g was restored: Ctrl-r in table vim-normal of the Vim preset meets Ctrl-r "
            ),
            "{:?}",
            compiled.errors
        );
        assert!(exact(&compiled, Mode::Normal, "Ctrl-r").is_some());
        // Vim's own g keys meet Runyte's under the preset's values already.
        let compiled = configured("keys: {preset: vim, variables: {Goto: F5}}\n");
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert!(exact(&compiled, Mode::Normal, "F5 e").is_some());
    }

    #[test]
    fn a_leader_of_several_keys_closes_a_list_unless_one_of_them_types() {
        // Lists take sequences: the list's leader entry is the whole leader.
        let compiled = configured("keys: {variables: {Leader: F12 F11}}\n");
        assert_eq!(compiled.errors, [""; 0]);
        let sequence = KeySequence::parse("F12 F11").unwrap();
        match compiled.keymap.list_lookup(BindingScope::Global, &sequence) {
            Lookup::Exact(binding) => {
                assert!(binding.runs(crate::command::EditorCommand::ListClose));
                assert_eq!(
                    binding.when,
                    Some(super::super::program::EntryCondition::InputEmpty)
                );
            }
            _ => panic!("no list entry for the leader"),
        }
        // A key of it that types is filter text: the list's entry is left
        // out, and the leader stays everywhere else. Nothing written was
        // refused, so that is advice, which says how to silence it.
        let compiled = configured("keys: {variables: {Leader: F12 x}}\n");
        assert_eq!(compiled.errors, [""; 0]);
        assert_eq!(
            compiled.advice[0],
            "Leader in table list would be F12 x: x is filter text in a list, so an entry of several keys can't have it; the entry was left out. \
             Write Leader: null in key-tables.list.bind to leave it out yourself, or bind another key there"
        );
        // So it is in the control tables where `x` is text or a choice, and
        // in those that take one key per entry.
        assert!(
            compiled.advice[1..]
                .iter()
                .all(|line| line.starts_with("Leader in control table ")),
            "{:?}",
            compiled.advice
        );
        assert!(compiled.advice.iter().any(|line| line.starts_with(
            "Leader in control table picker would be F12 x: a key of this entry types text here"
        )));
        let sequence = KeySequence::parse("F12 x").unwrap();
        assert!(matches!(
            compiled.keymap.list_lookup(BindingScope::Global, &sequence),
            Lookup::NoMatch
        ));
        assert!(compiled.keymap.bindings().iter().any(|binding| {
            binding.sequence.as_slice().starts_with(sequence.as_slice())
                && binding.modes.contains(&Mode::Normal)
        }));
        // The advice about the list table alone.
        fn list_advice(compiled: &CompiledKeymap) -> Vec<&String> {
            compiled
                .advice
                .iter()
                .filter(|line| line.starts_with("Leader in table "))
                .collect()
        }
        // The person's own entry for those keys in that table, written with
        // the variable or without it, says nothing more is needed; one that
        // binds them is checked as their own.
        for entry in ["Leader: null", "F12 x: null"] {
            let compiled = configured(&format!(
                "keys: {{variables: {{Leader: F12 x}}}}\nkey-tables: {{list: {{bind: {{{entry}}}}}}}\n"
            ));
            assert_eq!(compiled.errors, [""; 0], "{entry}");
            assert_eq!(list_advice(&compiled), [""; 0], "{entry}");
            assert!(matches!(
                compiled.keymap.list_lookup(BindingScope::Global, &sequence),
                Lookup::NoMatch
            ));
        }
        let compiled = configured(
            "keys: {variables: {Leader: F12 x}}\nkey-tables: {list: {bind: {Leader: list-next}}}\n",
        );
        assert_eq!(
            compiled.errors,
            [
                "key-tables.list.bind.Leader: x is filter text in a list, so an entry of several keys can't have it"
            ]
        );
        assert_eq!(list_advice(&compiled), [""; 0]);
        // In another table it does not answer for this one.
        let compiled = configured(
            "keys: {variables: {Leader: F12 x}}\nkey-tables: {session-manager: {bind: {Leader: null}}}\n",
        );
        assert_eq!(list_advice(&compiled).len(), 1, "{:?}", compiled.advice);
    }

    #[test]
    fn when_names_one_condition_beside_steps() {
        for (table, value, error) in [
            ("list", "{steps: [list-next], when: input-empty}", None),
            (
                "session-manager",
                "{steps: [list-next], when: input-empty}",
                None,
            ),
            (
                "list",
                "{action: list-next, when: input-empty}",
                Some("when requires steps"),
            ),
            (
                "list",
                "{steps: [list-next], when: busy}",
                Some("unknown condition \"busy\" for when; use input-empty, persistent-session"),
            ),
            (
                "list",
                "{steps: [list-next], when: [input-empty]}",
                Some("when must be a condition name"),
            ),
            // Nothing gives it a meaning outside the lists yet.
            (
                "text-normal",
                "{steps: [save], when: input-empty}",
                Some("read only in the overlay lists"),
            ),
            (
                "git-merge-input-normal",
                "{steps: [git-review-next], when: input-empty}",
                Some("read only in the overlay lists"),
            ),
            // A persistent session, on a one-key entry of a typing table.
            ("typing", "{steps: [save], when: persistent-session}", None),
            (
                "text-normal",
                "{steps: [save], when: persistent-session}",
                Some("read only in the typing tables"),
            ),
        ] {
            let compiled = configured(&format!(
                "key-tables: {{{table}: {{bind: {{F6: {value}}}}}}}\n"
            ));
            match error {
                None => {
                    assert!(compiled.errors.is_empty(), "{value}: {:?}", compiled.errors);
                    let binding = compiled
                        .keymap
                        .bindings()
                        .iter()
                        .find(|binding| binding.sequence == KeySequence::parse("F6").unwrap())
                        .unwrap();
                    assert!(binding.when.is_some(), "{value}");
                }
                Some(error) => {
                    assert_eq!(compiled.errors.len(), 1, "{value}: {:?}", compiled.errors);
                    assert!(
                        compiled.errors[0].contains(error),
                        "{value}: {:?}",
                        compiled.errors
                    );
                }
            }
        }
    }

    #[test]
    fn a_tagged_keys_section_is_rejected_whole_and_tables_still_load() {
        let compiled = configured(
            "keys: !mine {preset: vim, variables: {Leader: F12}}\nkey-tables: {text-normal: {bind: {F6: save}}}\n",
        );
        assert_eq!(compiled.errors, [super::super::table_section::TAGGED_KEYS]);
        assert_eq!(
            compiled.keymap.variables().single_key("Leader").unwrap(),
            Key::char(' ')
        );
        // The Runyte preset, not the Vim preset the tagged section names.
        assert!(
            compiled
                .keymap
                .mode_graph()
                .unwrap()
                .id("vim-normal")
                .is_none()
        );
        assert!(exact(&compiled, Mode::Normal, "F6").is_some());
    }

    #[test]
    fn named_prefix_diagnostics_count_as_one_entry_across_variants() {
        let normal = crate::keymap::keymap_for(false);
        let fast = crate::keymap::keymap_for(true);
        let section: Value = serde_yaml::from_str("variables: {Window: Ctrl-j}\n").unwrap();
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
