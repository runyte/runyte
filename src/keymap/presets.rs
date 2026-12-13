// SPDX-License-Identifier: MPL-2.0
//! Embedded semantic presets. Parsing is independent of user override
//! admission, whose inventory itself depends on this default registry.
use super::step::{ConditionDef, StepDef, StepRecord};
use super::*;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_yaml::Value;

pub const NAMES: &[&str] = &["runyte", "vim"];
pub const RUNYTE: &str = include_str!("presets/runyte.yaml");
/// The Vim-style preset is ordinary configuration over the Runyte preset:
/// modes, buffer-type roles and bindings, layered under the person's own.
pub const VIM: &str = include_str!("presets/vim.yaml");
static VIM_OVERLAY: LazyLock<Value> =
    LazyLock::new(|| serde_yaml::from_str(VIM).expect("embedded Vim-style preset YAML"));

/// The configuration a preset compiles: `keys.preset: vim` merges the
/// embedded Vim-style `modes`, `buffer-types` and `keys.bind` under the
/// person's sections. A mode or buffer type they define merges its members
/// over the preset's, and a key they bind in a mode replaces the preset's.
/// The person's own configuration value is never changed, so writing
/// settings back cannot copy the preset into their file.
pub(crate) fn with_overlay(
    config: &crate::config::Config,
) -> std::borrow::Cow<'_, crate::config::Config> {
    layer(config, overlay(config))
}

/// The sections the selected preset layers under the person's, if it does.
pub(super) fn overlay(config: &crate::config::Config) -> Option<&'static Value> {
    layers_modes(config).then(|| &*VIM_OVERLAY)
}

pub(super) fn layer<'a>(
    config: &'a crate::config::Config,
    overlay: Option<&Value>,
) -> std::borrow::Cow<'a, crate::config::Config> {
    let Some(overlay) = overlay else {
        return std::borrow::Cow::Borrowed(config);
    };
    let mut merged = config.clone();
    merged.modes = Some(layered(overlay.get("modes"), config.modes.as_ref(), 2));
    merged.buffer_types = Some(layered(
        overlay.get("buffer-types"),
        config.buffer_types.as_ref(),
        2,
    ));
    let mut keys = config
        .keys
        .clone()
        .unwrap_or_else(|| Value::Mapping(Default::default()));
    if let Value::Mapping(keys) = &mut keys {
        let bind = layered_bind(
            overlay.get("keys").and_then(|keys| keys.get("bind")),
            keys.get("bind"),
        );
        keys.insert(Value::String("bind".into()), bind);
    }
    merged.keys = Some(keys);
    std::borrow::Cow::Owned(merged)
}

/// Layers the person's `keys.bind` tables over the preset's. Keys compare as
/// parsed sequences, so another spelling of the same key replaces it, and a
/// key the person binds also removes the preset's keys that it prefixes or
/// that prefix it, as a binding does over the built-in keys.
fn layered_bind(preset: Option<&Value>, person: Option<&Value>) -> Value {
    let (Some(Value::Mapping(preset)), Some(Value::Mapping(person))) = (preset, person) else {
        return layered(preset, person, 2);
    };
    let person: serde_yaml::Mapping = person
        .iter()
        .filter(|(_, table)| !table.is_null())
        .map(|(mode, table)| (mode.clone(), table.clone()))
        .collect();
    let person = &person;
    let parse = |key: &Value| key.as_str().and_then(|key| KeySequence::parse(key).ok());
    let mut merged = preset.clone();
    for (mode, person_table) in person {
        let (Some(Value::Mapping(preset_table)), Value::Mapping(person_table)) =
            (preset.get(mode), person_table)
        else {
            merged.insert(mode.clone(), person_table.clone());
            continue;
        };
        let bound: Vec<KeySequence> = person_table.keys().filter_map(parse).collect();
        let mut table = serde_yaml::Mapping::new();
        for (key, binding) in preset_table {
            let shadowed = parse(key).is_some_and(|sequence| {
                bound.iter().any(|own| {
                    own.as_slice().starts_with(sequence.as_slice())
                        || sequence.as_slice().starts_with(own.as_slice())
                })
            });
            if !shadowed {
                table.insert(key.clone(), binding.clone());
            }
        }
        table.extend(person_table.clone());
        merged.insert(mode.clone(), Value::Mapping(table));
    }
    Value::Mapping(merged)
}

/// Whether the selected preset adds modes and buffer types of its own.
pub(crate) fn layers_modes(config: &crate::config::Config) -> bool {
    config
        .keys
        .as_ref()
        .and_then(|keys| keys.get("preset"))
        .and_then(Value::as_str)
        == Some("vim")
}

/// Merges `person` over `preset` for `depth` levels of mappings; below that,
/// or where either side is not a mapping, the person's value wins whole.
fn layered(preset: Option<&Value>, person: Option<&Value>, depth: usize) -> Value {
    match (preset, person) {
        (Some(Value::Mapping(preset)), Some(Value::Mapping(person))) if depth > 0 => {
            let mut merged = preset.clone();
            for (key, value) in person {
                let below = layered(preset.get(key), Some(value), depth - 1);
                merged.insert(key.clone(), below);
            }
            Value::Mapping(merged)
        }
        // An empty section, such as `bind:` with nothing under it, adds
        // nothing and removes nothing.
        (Some(preset), Some(Value::Null)) => preset.clone(),
        (_, Some(person)) => person.clone(),
        (Some(preset), None) => preset.clone(),
        (None, None) => Value::Mapping(Default::default()),
    }
}
static DOCUMENT: LazyLock<Preset> =
    LazyLock::new(|| serde_yaml::from_str(RUNYTE).expect("embedded preset YAML"));

// Preserve authored order without a second registry or an additional map
// dependency. Duplicate authored keys are errors before normalization too.
#[derive(Debug, PartialEq)]
struct Ordered<T>(Vec<(String, T)>);
impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
            type Value = Ordered<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an ordered mapping")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                let mut seen = std::collections::HashSet::new();
                while let Some((key, value)) = map.next_entry::<String, T>()? {
                    if !seen.insert(key.clone()) {
                        return Err(serde::de::Error::custom(format!("duplicate key {key}")));
                    }
                    entries.push((key, value));
                }
                Ok(Ordered(entries))
            }
        }
        deserializer.deserialize_map(Entries(std::marker::PhantomData))
    }
}
type ModeTable = Ordered<Ordered<BindingDef>>;
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Preset {
    #[serde(default)]
    keys: Tables,
    #[serde(default)]
    modes: mode_graph::Definitions,
    #[serde(default)]
    buffer_types: mode_graph::BufferTypes,
    #[serde(default)]
    namespaces: Vec<Namespace>,
    #[serde(default)]
    context_actions: Vec<Context>,
    #[serde(default)]
    fast_pane: Tables,
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Tables {
    #[serde(default)]
    bind: ModeTable,
}
#[derive(Debug, PartialEq)]
enum BindingDef {
    Detailed(Detail),
    Steps(Vec<StepDef>),
    Action(StepDef),
}
#[derive(Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Detail {
    steps: Vec<StepDef>,
    description: Option<String>,
    target: Option<String>,
    role: Option<Role>,
    availability: Option<Availability>,
    alias: Option<String>,
    alias_modes: Option<Vec<Mode>>,
    platforms: Option<Vec<Platform>>,
}
/// Embedded-only applicability; all bindings apply everywhere when omitted.
#[derive(Clone, Copy, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Platform {
    Macos,
    Windows,
    Linux,
    #[serde(skip)]
    Other,
}
impl Platform {
    const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}
#[derive(Deserialize, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
enum Role {
    Primary,
    Fast,
    Compatibility,
}
#[derive(Debug, PartialEq)]
enum Availability {
    Planned(String),
    Unsupported(String),
}
impl<'de> Deserialize<'de> for Availability {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut values = Ordered::<String>::deserialize(deserializer)?.0;
        if values.len() != 1 {
            return Err(serde::de::Error::custom("expected one availability reason"));
        }
        let (kind, reason) = values.pop().unwrap();
        match kind.as_str() {
            "planned" => Ok(Self::Planned(reason)),
            "unsupported" => Ok(Self::Unsupported(reason)),
            _ => Err(serde::de::Error::custom("unknown availability")),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Namespace {
    scope: String,
    modes: Vec<Mode>,
    key: String,
    description: String,
    capability: Option<Capability>,
}
#[derive(Deserialize, Clone, Copy)]
enum Capability {
    GitProject,
    LspDocument,
    Syntax,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Context {
    scope: String,
    key: String,
    name: String,
    target: String,
    description: String,
    context: ContextKind,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "kebab-case")]
enum ContextKind {
    Row,
    Buffer,
}

// Dispatch on YAML shape directly. Untagged enum trial decoding buffers and
// retries every binding, including hundreds of simple action names.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct BindingMap {
    steps: Option<Vec<StepDef>>,
    description: Option<String>,
    target: Option<String>,
    role: Option<Role>,
    availability: Option<Availability>,
    alias: Option<String>,
    alias_modes: Option<Vec<Mode>>,
    platforms: Option<Vec<Platform>>,
    #[serde(default, deserialize_with = "super::step::present_string")]
    action: Option<String>,
    #[serde(default, deserialize_with = "super::step::present_string")]
    arg: Option<String>,
    #[serde(default, deserialize_with = "super::step::present")]
    temporary: Option<super::step::TemporaryDef>,
    #[serde(
        rename = "keep-count",
        default,
        deserialize_with = "super::step::present"
    )]
    keep_count: Option<bool>,
    #[serde(rename = "keep-register", default, deserialize_with = "step::present")]
    keep_register: Option<bool>,
    #[serde(default, deserialize_with = "super::step::present")]
    command: Option<Value>,
    #[serde(default, deserialize_with = "super::step::present")]
    argument: Option<Value>,
    #[serde(rename = "if", default, deserialize_with = "super::step::present")]
    condition: Option<ConditionDef>,
    #[serde(default, deserialize_with = "super::step::present")]
    then: Option<Vec<StepDef>>,
    #[serde(rename = "else", default, deserialize_with = "super::step::present")]
    otherwise: Option<Vec<StepDef>>,
}
impl BindingMap {
    fn into_step<E: serde::de::Error>(self) -> Result<StepDef, E> {
        if self.temporary.is_some() && self.action.as_deref() != Some("mode-enter") {
            return Err(E::custom("temporary requires mode-enter"));
        }
        if self.steps.is_some()
            || self.description.is_some()
            || self.target.is_some()
            || self.role.is_some()
            || self.availability.is_some()
            || self.alias.is_some()
            || self.alias_modes.is_some()
            || self.platforms.is_some()
        {
            return Err(E::custom("binding metadata requires steps"));
        }
        StepRecord {
            action: self.action,
            arg: self.arg,
            temporary: self.temporary,
            keep_count: self.keep_count,
            keep_register: self.keep_register,
            command: self.command,
            argument: self.argument,
            condition: self.condition,
            then: self.then,
            otherwise: self.otherwise,
            ..StepRecord::default()
        }
        .into_step()
    }
}
impl<'de> Deserialize<'de> for BindingDef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct BindingVisitor;
        impl<'de> Visitor<'de> for BindingVisitor {
            type Value = BindingDef;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an action, step sequence, or described binding")
            }
            fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<Self::Value, E> {
                Ok(BindingDef::Action(StepDef::Name(s.into())))
            }
            fn visit_string<E: serde::de::Error>(self, s: String) -> Result<Self::Value, E> {
                Ok(BindingDef::Action(StepDef::Name(s)))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut steps = Vec::new();
                while let Some(step) = seq.next_element()? {
                    steps.push(step);
                }
                Ok(BindingDef::Steps(steps))
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                let mut record =
                    BindingMap::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                if record.platforms.as_ref().is_some_and(Vec::is_empty) {
                    return Err(serde::de::Error::custom("platforms must not be empty"));
                }
                if let Some(steps) = record.steps.take() {
                    if record.keep_count.is_some()
                        || record.keep_register.is_some()
                        || record.temporary.is_some()
                        || record.action.is_some()
                        || record.arg.is_some()
                        || record.command.is_some()
                        || record.argument.is_some()
                        || record.condition.is_some()
                        || record.then.is_some()
                        || record.otherwise.is_some()
                    {
                        return Err(serde::de::Error::custom(
                            "steps cannot mix with a single action",
                        ));
                    }
                    Ok(BindingDef::Detailed(Detail {
                        steps,
                        description: record.description,
                        target: record.target,
                        role: record.role,
                        availability: record.availability,
                        alias: record.alias,
                        alias_modes: record.alias_modes,
                        platforms: record.platforms,
                    }))
                } else {
                    record.into_step().map(BindingDef::Action)
                }
            }
        }
        d.deserialize_any(BindingVisitor)
    }
}
pub(super) fn load(fast: bool) -> Keymap {
    #[cfg(feature = "startup-timing")]
    let timer = std::time::Instant::now();
    let document = &*DOCUMENT;
    #[cfg(feature = "startup-timing")]
    TIMINGS[0].store(
        timer.elapsed().as_nanos() as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
    compile(document, fast).expect("embedded Runyte preset must validate")
}

fn modes(values: &[Mode]) -> Result<&'static [Mode], String> {
    match values {
        [Mode::Normal, Mode::Select] => Ok(MODAL),
        [Mode::Insert, Mode::Replace] => Ok(INSERT),
        [m] => Ok(actions::mode_slice(*m)),
        _ => Err("unsupported preset mode group".into()),
    }
}
fn scope(name: &str) -> Result<BindingScope, String> {
    BindingScope::ALL
        .iter()
        .copied()
        .find(|s| s.name() == name)
        .ok_or_else(|| format!("unknown scope {name}"))
}
pub(super) fn target(name: &str) -> Result<BindingTarget, String> {
    static TARGETS: LazyLock<HashMap<&'static str, BindingTarget>> = LazyLock::new(|| {
        let mut result = HashMap::new();
        for spec in COMMANDS {
            if let CommandId::Colon(c) = spec.id {
                result.insert(spec.name, c.into());
            }
        }
        for &c in EditorCommand::ALL {
            result.insert(c.metadata().name, c.into());
        }
        result
    });
    TARGETS
        .get(name)
        .copied()
        .ok_or_else(|| format!("unknown preset target {name}"))
}
fn program(steps: &[StepDef], depth: usize) -> Result<program::Program, String> {
    super::step::compile(steps, depth, true)
}
pub(super) fn validate_entry_targets(
    program: &program::Program,
    graph: &mode_graph::ModeGraph,
) -> Result<(), String> {
    for step in program.steps() {
        if let program::Step::If {
            condition,
            then,
            otherwise,
        } = step
        {
            if let program::Condition::NamedMode(name) = condition
                && (matches!(name.as_str(), "list" | "session-manager") || graph.id(name).is_none())
            {
                return Err(format!("unknown editor mode condition {name:?}"));
            }
            validate_entry_targets(then, graph)?;
            validate_entry_targets(otherwise, graph)?;
        }
    }
    for action in program.iter() {
        if let actions::Action::Invocation(invocation) = action
            && invocation.id() == CommandId::Editor(EditorCommand::ModeEnter)
            && let crate::command::InvocationParameters::OptionalText(Some(name))
            | crate::command::InvocationParameters::TemporaryMode(name)
            | crate::command::InvocationParameters::OneCommandMode(name) =
                invocation.parameters()
            && (matches!(name.as_str(), "list" | "session-manager")
                || (mode_graph::EditingRole::named(name).is_none() && graph.id(name).is_none()))
        {
            return Err(format!("unknown editor mode {name:?}"));
        }
    }
    Ok(())
}
fn binding(
    value: &'static BindingDef,
    scope: BindingScope,
    mode: Mode,
    key: &str,
) -> Result<Binding, String> {
    let (steps, metadata) = match value {
        BindingDef::Detailed(d) => (d.steps.as_slice(), Some(d)),
        BindingDef::Steps(s) => (s.as_slice(), None),
        BindingDef::Action(s) => (std::slice::from_ref(s), None),
    };
    let program = program(steps, 0)?;
    program.validate(scope).map_err(str::to_owned)?;
    let target = if let Some(name) = metadata.and_then(|d| d.target.as_deref()) {
        target(name)?
    } else {
        program
            .iter()
            .next()
            .ok_or("empty binding program")?
            .target()
    };
    let mut result = Binding::implemented_in(
        actions::mode_slice(mode),
        scope,
        KeySequence::parse(key)?,
        target,
    );
    result.program = program;
    if let Some(d) = metadata {
        if let Some(description) = &d.description {
            result.description = description.as_str().into();
        }
        result.role = match d.role {
            None | Some(Role::Primary) => BindingRole::Primary,
            Some(Role::Fast) => BindingRole::Fast,
            Some(Role::Compatibility) => BindingRole::Compatibility,
        };
        result.availability = match &d.availability {
            None => BindingAvailability::Implemented,
            Some(Availability::Planned(s)) => BindingAvailability::Planned(s),
            Some(Availability::Unsupported(s)) => BindingAvailability::Unsupported(s),
        };
        result.alias = d
            .alias
            .as_ref()
            .map(|s| KeySequence::parse(s))
            .transpose()?;
        result.alias_modes = d.alias_modes.as_ref().map(|ms| modes(ms)).transpose()?;
        if result.alias_modes.is_some() && result.alias.is_none() {
            return Err("alias-modes requires alias".into());
        }
    }
    Ok(result)
}
fn bindings(
    bind: &'static ModeTable,
    tables: &named::Tables,
    platform: Platform,
) -> Result<Vec<Binding>, String> {
    let mut result = Vec::new();
    for (name, entries) in &bind.0 {
        let id = tables
            .graph
            .id(name)
            .ok_or_else(|| format!("missing mode {name}"))?;
        let (scope, active) = if name == "list" {
            (BindingScope::Global, vec![Mode::List])
        } else if name == "session-manager" {
            (BindingScope::SessionManager, vec![Mode::List])
        } else {
            let mut owners = Vec::new();
            let mut active = Vec::new();
            for &scope in BindingScope::ALL {
                if scope == BindingScope::SessionManager {
                    continue;
                }
                for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
                    if tables.mode_for(mode, scope).is_some_and(|start| {
                        tables
                            .graph
                            .binding_chain(start)
                            .any(|ancestor| ancestor == id)
                    }) {
                        if tables.mode_for(mode, scope) == Some(id) && !owners.contains(&scope) {
                            owners.push(scope);
                        }
                        if !active.contains(&mode) {
                            active.push(mode);
                        }
                    }
                }
            }
            (
                if owners.len() == 1 {
                    owners[0]
                } else {
                    BindingScope::Global
                },
                active,
            )
        };
        let active = modes(&active)?;
        let first = *active
            .first()
            .ok_or_else(|| format!("preset mode {name} is unreachable"))?;
        for (key, value) in &entries.0 {
            if let BindingDef::Detailed(detail) = value
                && detail
                    .platforms
                    .as_ref()
                    .is_some_and(|allowed| !allowed.contains(&platform))
            {
                continue;
            }
            let mut binding = binding(value, scope, first, key)?;
            validate_entry_targets(&binding.program, &tables.graph)?;
            binding.modes = active;
            binding.binding_mode = Some(name.as_str().into());
            result.push(binding);
        }
    }
    Ok(result)
}
fn compile(document: &'static Preset, fast: bool) -> Result<Keymap, String> {
    compile_for_platform(document, fast, Platform::current())
}
fn compile_for_platform(
    document: &'static Preset,
    fast: bool,
    platform: Platform,
) -> Result<Keymap, String> {
    #[cfg(feature = "startup-timing")]
    let timer = std::time::Instant::now();
    let binding_modes = document
        .keys
        .bind
        .0
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    let mut graph = mode_graph::ModeGraph::compile(
        &document.modes,
        &binding_modes,
        &[],
        &document.buffer_types,
        &named::required_buffer_types(),
    )?;
    graph.motion_shorthand_modes = document
        .modes
        .iter()
        .filter(|(_, properties)| properties.motions == Some(mode_graph::Motions::Select))
        .map(|(name, _)| name.clone())
        .collect();
    let tables = named::Tables {
        graph,
        definitions: document.modes.clone(),
        buffer_types: document.buffer_types.clone(),
        removed: HashMap::new(),
        plugin_modes: Default::default(),
        person: None,
    };
    let mut bindings = bindings(&document.keys.bind, &tables, platform)?;
    if fast {
        let replacements = self::bindings(&document.fast_pane.bind, &tables, platform)?;
        bindings.retain(|b| {
            !replacements
                .iter()
                .any(|r| r.sequence == b.sequence && r.binding_mode == b.binding_mode)
        });
        bindings.extend(replacements);
    }
    let namespaces = document
        .namespaces
        .iter()
        .map(|n| {
            Ok(BindingNamespace {
                scope: scope(&n.scope)?,
                modes: modes(&n.modes)?,
                sequence: KeySequence::parse(&n.key)?,
                description: &n.description,
                capability: n.capability.map(|c| match c {
                    Capability::GitProject => CommandCapability::GitProject,
                    Capability::LspDocument => CommandCapability::LspDocument,
                    Capability::Syntax => CommandCapability::Syntax,
                }),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let contexts = document
        .context_actions
        .iter()
        .map(|c| {
            Ok(ContextAction {
                scope: scope(&c.scope)?,
                mnemonic: Key::parse(&c.key)?,
                name: &c.name,
                target: target(&c.target)?,
                description: &c.description,
                context: match c.context {
                    ContextKind::Row => ActionContext::Row,
                    ContextKind::Buffer => ActionContext::Buffer,
                },
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    // Cross-scope invariants of immutable embedded sources run in the preset
    // tests. Dynamic user overrides still run the full validator at load.
    #[cfg(feature = "startup-timing")]
    TIMINGS[1].store(
        timer.elapsed().as_nanos() as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
    #[cfg(feature = "startup-timing")]
    let timer = std::time::Instant::now();
    let mut map = Keymap::new_with_overrides(
        bindings,
        super::effective::Overrides(Default::default(), Some(Arc::new(tables))),
    )
    .map_err(|e| e.to_string())?
    .with_context_actions(contexts)
    .with_fast_pane_keys_enabled(fast);
    map.namespaces = namespaces;
    map.record_identity_spellings();
    let role_errors = named::role_target_errors(&map);
    if !role_errors.is_empty() {
        return Err(role_errors.join("; "));
    }
    #[cfg(feature = "startup-timing")]
    TIMINGS[2].store(
        timer.elapsed().as_nanos() as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed_program(source: &str) -> Result<program::Program, String> {
        let steps: Vec<StepDef> = serde_yaml::from_str(source).map_err(|e| e.to_string())?;
        let program = program(&steps, 0)?;
        validate_entry_targets(&program, keymap_for(false).mode_graph().unwrap())?;
        Ok(program)
    }

    #[test]
    fn named_conditions_resolve_only_declared_editor_modes() {
        let source = "[{if: {mode: markdown}, then: [move-left], else: []}]";
        let result = parsed_program(source).unwrap();
        assert!(matches!(&result.steps()[0], program::Step::If {
            condition: program::Condition::NamedMode(name), ..
        } if name == "markdown"));
        for name in ["missing-mode", "list", "session-manager"] {
            assert!(
                parsed_program(&format!("[{{if: {{mode: {name}}}, then: [], else: []}}]")).is_err()
            );
        }
    }

    #[test]
    fn standalone_and_sequence_steps_share_strict_syntax() {
        for source in [
            "{action: help, arg: null}",
            "{action: help, arg: 2}",
            "{action: yank, then: null}",
            "{action: yank, else: null}",
            "{action: yank, if: null}",
            "{command: null}",
            "{action: yank, count: null}",
            "{action: yank, extend: null}",
        ] {
            assert!(
                serde_yaml::from_str::<BindingDef>(source).is_err(),
                "{source}"
            );
            assert!(
                serde_yaml::from_str::<BindingDef>(&format!("[{source}]")).is_err(),
                "{source}"
            );
        }
        for source in ["{action: yank}", "{action: help, arg: key-actions}"] {
            let BindingDef::Action(step) = serde_yaml::from_str(source).unwrap() else {
                panic!()
            };
            let direct = program(&[step], 0).unwrap();
            let value = serde_yaml::from_str(source).unwrap();
            let action = actions::parse_action(&value, Mode::Normal, true).unwrap().0;
            assert_eq!(direct, program::Program::new(vec![action]).unwrap());
        }
    }

    #[test]
    fn the_vim_preset_layers_under_the_persons_own_sections() {
        let plain: crate::config::Config = serde_yaml::from_str("keys: {leader: Space}\n").unwrap();
        assert!(matches!(
            with_overlay(&plain),
            std::borrow::Cow::Borrowed(_)
        ));
        let config: crate::config::Config = serde_yaml::from_str(
            "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      x: undo\n      F9: redo\n\
             modes:\n  vim-normal: {display-name: MINE}\n",
        )
        .unwrap();
        let merged = with_overlay(&config);
        let modes = merged.modes.as_ref().unwrap();
        // A mode the person defines keeps the preset's other properties.
        assert_eq!(modes["vim-normal"]["display-name"], Value::from("MINE"));
        assert_eq!(modes["vim-normal"]["inherits"], Value::from("vim-nav"));
        assert!(modes.get("visual-block").is_some());
        // A key the person binds replaces the preset's; the rest remain.
        let bind = &merged.keys.as_ref().unwrap()["bind"]["vim-normal"];
        assert_eq!(bind["x"], Value::from("undo"));
        assert_eq!(bind["F9"], Value::from("redo"));
        assert_eq!(bind["Ctrl-a"], Value::from("number-increment"));
        assert!(merged.buffer_types.as_ref().unwrap().get("text").is_some());
        // The person's own configuration is untouched.
        assert!(config.buffer_types.is_none());
        assert!(super::super::configured::may_run_flow(&config));
        // Another spelling replaces the preset's key, and a key the person
        // binds removes the preset's keys it prefixes.
        let config: crate::config::Config = serde_yaml::from_str(
            "keys:\n  preset: vim\n  bind:\n    vim-normal:\n      'g  i': undo\n      Z: redo\n",
        )
        .unwrap();
        let merged = with_overlay(&config);
        let bind = merged.keys.as_ref().unwrap()["bind"]["vim-normal"]
            .as_mapping()
            .unwrap();
        assert!(bind.get("g i").is_none());
        assert!(bind.get("Z Z").is_none() && bind.get("Z Q").is_none());
        assert_eq!(bind["g v"], Value::from("select-last-visual"));
        // Empty sections add nothing and remove nothing.
        for empty in ["  bind:\n", "  bind:\n    vim-normal:\n"] {
            let config: crate::config::Config =
                serde_yaml::from_str(&format!("keys:\n  preset: vim\n{empty}")).unwrap();
            let merged = with_overlay(&config);
            assert_eq!(
                merged.keys.as_ref().unwrap()["bind"]["vim-normal"]["g v"],
                Value::from("select-last-visual"),
                "{empty}"
            );
        }
        // Preset properties are not the person's configuration, so the
        // selecting-motions shorthand does not report them as conflicts.
        let config: crate::config::Config =
            serde_yaml::from_str("editor:\n  selecting_motions: true\nkeys:\n  preset: vim\n")
                .unwrap();
        for fast in [false, true] {
            let compiled = super::super::configured::compile_configuration(
                &config,
                &super::super::keymap_for(fast),
            );
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            // The preset's own motions survive the shorthand, whichever way
            // it is set.
            let graph = compiled.keymap.mode_graph().unwrap();
            for mode in [
                "directory",
                "help",
                "markdown",
                "git-conflict-markdown",
                "vim-normal",
            ] {
                let id = graph.id(mode).unwrap();
                assert_eq!(
                    graph.motions(id),
                    super::super::mode_graph::Motions::Move,
                    "{mode}"
                );
            }
        }
        // An empty property keeps the preset's value and is not the person's.
        let config: crate::config::Config = serde_yaml::from_str(
            "editor:\n  selecting_motions: true\nmodes:\n  directory: {motions: ~}\nkeys:\n  preset: vim\n",
        )
        .unwrap();
        let compiled = super::super::configured::compile_configuration(
            &config,
            &super::super::keymap_for(false),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let graph = compiled.keymap.mode_graph().unwrap();
        let directory = graph.id("directory").unwrap();
        assert_eq!(
            graph.motions(directory),
            super::super::mode_graph::Motions::Move
        );
        assert!(!graph.property_is_configured("directory", "motions"));
        // A person's own motions in a preset mode still meet the shorthand.
        let config: crate::config::Config = serde_yaml::from_str(
            "editor:\n  selecting_motions: true\nmodes:\n  directory: {motions: move}\nkeys:\n  preset: vim\n",
        )
        .unwrap();
        let compiled = super::super::configured::compile_configuration(
            &config,
            &super::super::keymap_for(false),
        );
        assert!(
            compiled
                .errors
                .iter()
                .any(|error| error.contains("modes.directory.motions")),
            "{:?}",
            compiled.errors
        );
    }

    #[test]
    fn every_embedded_preset_validates_in_both_variants() {
        assert_eq!(NAMES, ["runyte", "vim"]);
        for (platform, name) in [
            (Platform::Macos, "macos"),
            (Platform::Windows, "windows"),
            (Platform::Linux, "linux"),
            (Platform::Other, "other"),
        ] {
            let mut preferred = Vec::new();
            for fast in [false, true] {
                let map = compile_for_platform(&DOCUMENT, fast, platform).unwrap();
                validate::assert_valid(&map);
                let flow = crate::keymap::flow::failures(&map, &map);
                assert!(
                    flow.is_empty(),
                    "{name} fast={fast}: {:?}",
                    flow.iter().map(|f| f.message(&map)).collect::<Vec<_>>()
                );
                parity::assert_registry(&map, fast, name);
                for &scope in BindingScope::ALL {
                    for mode in [
                        Mode::Normal,
                        Mode::Select,
                        Mode::Insert,
                        Mode::Replace,
                        Mode::List,
                    ] {
                        let legacy = super::super::effective::indices(
                            &map.bindings,
                            &super::super::effective::Overrides::default(),
                            mode,
                            scope,
                        );
                        let named = super::super::effective::indices(
                            &map.bindings,
                            &map.overrides,
                            mode,
                            scope,
                        );
                        let rows = |indices: Vec<usize>| {
                            let mut rows = indices
                                .into_iter()
                                .map(|i| {
                                    let binding = &map.bindings[i];
                                    format!(
                                        "{} {:?} {:?}",
                                        binding.sequence, binding.target, binding.program
                                    )
                                })
                                .collect::<Vec<_>>();
                            rows.sort();
                            rows
                        };
                        assert_eq!(
                            rows(named),
                            rows(legacy),
                            "{name} fast={fast} {scope:?} {mode:?}"
                        );
                    }
                }
                preferred.extend(parity::preferred_rows(&map, fast));
            }
            parity::assert_preferred(preferred);
        }
    }

    #[test]
    fn temporary_mode_entry_is_visible_in_default_program_discovery() {
        let map = keymap_for(false);
        for key in ["x", "X", "m i p", "m a p"] {
            let sequence = KeySequence::parse(key).unwrap();
            let binding = map
                .bindings_for_scope(Mode::Normal, BindingScope::Global)
                .find(|binding| binding.sequence == sequence)
                .unwrap();
            let text = crate::command::discovery::binding_steps(binding, BindingScope::Global);
            assert!(text.contains("temporary: true"), "{key}: {text}");
        }
    }

    #[test]
    fn preset_programs_reject_unknown_fields_conditions_and_bounds() {
        for source in [
            "[{if: mystery, then: [], else: []}]",
            "[{if: {mode: mystery}, then: [], else: []}]",
            "[{if: {mode: normal, extra: true}, then: [], else: []}]",
            "[{if: recording-macro, then: [], else: [], extra: true}]",
            "[{action: mode-enter, arg: list}]",
            "[{action: mode-enter, arg: mystery}]",
            "[{action: unknown, arg: normal}]",
            "[{action: mode-enter, arg: normal, extra: true}]",
            "[{action: mode-enter, arg: select, temporary: nope}]",
            "[{command: yank, temporary: true}]",
            "[{if: recording-macro, then: [], else: [], temporary: true}]",
            "[{steps: [yank], temporary: true}]",
            "[unknown-action]",
            "[mode-enter]",
            "[{command: mode-enter}]",
            "[{}]",
        ] {
            assert!(parsed_program(source).is_err(), "{source}");
        }
        let mut nested = Value::Sequence(vec![]);
        for _ in 0..6 {
            nested = serde_yaml::to_value(
                serde_json::json!([{"if":"recording-macro","then":nested,"else":[]}]),
            )
            .unwrap();
        }
        assert!(parsed_program(&serde_yaml::to_string(&nested).unwrap()).is_err());
        let too_many = Value::Sequence(vec![Value::String("move-left".into()); 17]);
        assert!(parsed_program(&serde_yaml::to_string(&too_many).unwrap()).is_err());
        let invalid_tail: Value = serde_yaml::from_str(
            "[{if: recording-macro, then: [open-command-palette], else: []}, move-left]",
        )
        .unwrap();
        assert!(
            parsed_program(&serde_yaml::to_string(&invalid_tail).unwrap())
                .unwrap()
                .validate(BindingScope::Global)
                .is_err()
        );
        let tree: Value =
            serde_yaml::from_str("[{if: tree-entry-expanded, then: [move-left], else: []}]")
                .unwrap();
        assert!(
            parsed_program(&serde_yaml::to_string(&tree).unwrap())
                .unwrap()
                .validate(BindingScope::Global)
                .is_err()
        );
    }

    #[test]
    fn descriptions_are_bounded_and_preset_metadata_is_not_user_authority() {
        let base = keymap_for(false);
        for label in [
            "x".repeat(1025),
            "line\nbreak".into(),
            "escape\u{1b}".into(),
            "é".repeat(513),
        ] {
            let value=serde_yaml::to_value(serde_json::json!({"bind":{"normal":{"F6":{"steps":["move-left"],"description":label}}}})).unwrap();
            let result = configured::compile(&value, &base);
            assert!(
                result.errors.iter().any(|e| e.contains("description")),
                "{:?}",
                result.errors
            );
            assert_eq!(result.keymap.bindings(), base.bindings());
        }
        let value=serde_yaml::to_value(serde_json::json!({"bind":{"normal":{"F6":{"steps":["move-left"],"description":"é".repeat(512)}}}})).unwrap();
        assert!(configured::compile(&value, &base).errors.is_empty());
        for extra in [
            "role: primary",
            "target: move-left",
            "availability: {unsupported: reason}",
            "alias: h",
            "alias-modes: [normal]",
            "platforms: [macos]",
        ] {
            let value = serde_yaml::from_str(&format!(
                "bind: {{normal: {{F6: {{steps: [move-left], {extra}}}}}}}"
            ))
            .unwrap();
            assert!(
                configured::compile(&value, &base)
                    .errors
                    .iter()
                    .any(|e| e.contains("reserved for embedded presets"))
            );
        }
        for steps in ["null", "move-left", "[]"] {
            let value =
                serde_yaml::from_str(&format!("bind: {{normal: {{F6: {{steps: {steps}}}}}}}"))
                    .unwrap();
            assert!(!configured::compile(&value, &base).errors.is_empty());
        }
    }

    #[test]
    fn preset_schema_rejects_unknown_and_duplicate_authored_fields() {
        for source in [
            "mystery: true",
            "bind: {normal: {x: {steps: [move-left], platforms: []}}}",
            "bind: {normal: {x: {steps: [move-left], platforms: [unknown]}}}",
            "bind: {normal: {x: {action: move-left, platforms: [macos]}}}",
            "bind: {normal: {x: move-left, x: move-right}}",
            "bind: {normal: {x: {steps: [move-left], mystery: true}}}",
            "bind: {normal: {x: {steps: [move-left], role: other}}}",
            "namespaces: [{scope: global, modes: [normal], key: g, description: Goto, capability: Other}]",
        ] {
            assert!(serde_yaml::from_str::<Preset>(source).is_err(), "{source}");
        }
    }

    #[test]
    fn preset_selection_overrides_and_private_step_gates() {
        for fast in [false, true] {
            let base = keymap_for(fast);
            for source in ["{}", "preset: runyte"] {
                let result = configured::compile(&serde_yaml::from_str(source).unwrap(), &base);
                assert!(result.errors.is_empty(), "{:?}", result.errors);
                assert_eq!(result.keymap.bindings(), base.bindings());
            }
            let unknown =
                configured::compile(&serde_yaml::from_str("preset: ../../file").unwrap(), &base);
            assert!(
                unknown
                    .errors
                    .iter()
                    .any(|e| e.contains("unknown embedded preset"))
            );
            assert_eq!(unknown.keymap.bindings(), base.bindings());
            for source in [
                "preset: 12",
                "preset: []",
                "namespaces: []",
                "context-actions: []",
                "fast-pane: {}",
            ] {
                let result = configured::compile(&serde_yaml::from_str(source).unwrap(), &base);
                assert!(!result.errors.is_empty(), "{source}");
                assert_eq!(result.keymap.bindings(), base.bindings());
            }
            let described = configured::compile(&serde_yaml::from_str("preset: runyte\nbind:\n  normal:\n    F6: {steps: [select-all, yank], description: Copy document}").unwrap(), &base);
            assert!(described.errors.is_empty(), "{:?}", described.errors);
            let Lookup::Exact(binding) = described
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap())
            else {
                panic!("missing binding")
            };
            assert_eq!(binding.description, "Copy document");
            assert_eq!(binding.program.len(), 2);
        }
    }
}

/// Observation-only counters; ordinary builds contain no clocks or reporting.
#[cfg(feature = "startup-timing")]
static TIMINGS: [std::sync::atomic::AtomicU64; 3] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 3];
/// YAML parsing, program/metadata construction, and pre-existing index build.
#[cfg(feature = "startup-timing")]
pub fn initialization_timings_ns() -> [u64; 3] {
    std::array::from_fn(|i| TIMINGS[i].load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(test)]
#[path = "../../tests/preset_support/mod.rs"]
mod parity;
