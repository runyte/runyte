// SPDX-License-Identifier: MPL-2.0
//! Embedded semantic presets. Parsing is independent of user override
//! admission, whose inventory itself depends on this default registry.
use super::step::{ConditionDef, StepDef, StepRecord};
use super::*;
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_yaml::{Mapping, Value};

pub const NAMES: &[&str] = &["runyte", "vim"];
pub const RUNYTE: &str = include_str!("../../resources/key-tables/presets/runyte.yaml");
/// The Vim-style preset is ordinary configuration over the Runyte preset:
/// modes, buffer-type roles and bindings, layered under the person's own.
pub const VIM: &str = include_str!("../../resources/key-tables/presets/vim.yaml");
static VIM_OVERLAY: LazyLock<Overlay> = LazyLock::new(|| vim_overlay(VIM));

/// The Vim-style preset from its text, with its `key-tables` split as the
/// compiler reads them.
fn vim_overlay(source: &str) -> Overlay {
    let document = serde_yaml::from_str(source).expect("embedded Vim-style preset YAML");
    let (document, errors, removed) = super::table_section::normalised_document(document);
    assert!(
        errors.is_empty() && removed.is_empty(),
        "embedded Vim-style preset: {errors:?} {removed:?}"
    );
    Overlay {
        name: "Vim".into(),
        document: std::sync::Arc::new(document),
        file_keys: None,
    }
}

fn vim_overlay_in_use() -> Overlay {
    VIM_OVERLAY.clone()
}

/// The `modes`, `buffer-types` and `keys` a preset layers over the Runyte
/// preset and under the person's own.
#[derive(Clone, Debug)]
pub(crate) struct Overlay {
    /// As messages name it.
    pub name: std::sync::Arc<str>,
    pub document: std::sync::Arc<Value>,
    /// For a preset from a file, the mode and spelling of each key that the
    /// file has itself. The others come from the preset it builds on.
    pub file_keys: Option<std::sync::Arc<std::collections::HashSet<(String, String)>>>,
}

impl Overlay {
    pub(super) fn file_has(&self, mode: &str, source: &str) -> bool {
        self.file_keys
            .as_ref()
            .is_some_and(|keys| keys.contains(&(mode.to_owned(), source.to_owned())))
    }

    pub(super) fn bind(&self) -> Option<&Value> {
        overlay_bind(&self.document)
    }
}

/// What a preset starts from. A preset of the person's own names one of them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Base {
    #[default]
    Runyte,
    Vim,
    /// `null`: none of the built-in keys `bind` could assign.
    Empty,
}

impl Base {
    /// The base a `preset` member names. Neither a name that is not built in
    /// nor a value that is no name has one.
    fn named(preset: Option<&Value>) -> Option<Self> {
        match preset {
            None => Some(Self::Runyte),
            Some(Value::Null) => Some(Self::Empty),
            Some(preset) => match preset.as_str()? {
                "runyte" => Some(Self::Runyte),
                "vim" => Some(Self::Vim),
                _ => None,
            },
        }
    }

    pub(super) fn overlay(self) -> Option<Overlay> {
        (self == Self::Vim).then(vim_overlay_in_use)
    }

    /// The `preset` member that starts from this base.
    pub(super) fn member(self) -> Value {
        match self {
            Self::Runyte => "runyte".into(),
            Self::Vim => "vim".into(),
            Self::Empty => Value::Null,
        }
    }
}

/// Names a file in `presets.d` cannot have.
pub(crate) fn is_reserved(name: &str) -> bool {
    NAMES.contains(&name) || name == "null"
}

fn preset_member(keys: Option<&Value>) -> Option<&Value> {
    super::table_section::readable(keys).and_then(|keys| keys.get("preset"))
}

/// The preset file the configuration selects, if it could be read.
pub(crate) fn file(config: &crate::config::Config) -> Option<&crate::config::PresetFile> {
    let file = config.preset_file.as_deref()?;
    (preset_member(config.keys.as_ref())?.as_str() == Some(&file.name)).then_some(file)
}

/// What the configuration starts from, through its preset file if it has one.
pub(crate) fn base(config: &crate::config::Config) -> Base {
    let preset = match file(config) {
        Some(file) => preset_member(file.document.get("keys")),
        None => preset_member(config.keys.as_ref()),
    };
    Base::named(preset).unwrap_or_default()
}

/// Whether the configuration names a preset that is neither built in nor a
/// file that could be read.
pub(super) fn is_unknown(config: &crate::config::Config) -> bool {
    file(config).is_none()
        && preset_member(config.keys.as_ref())
            .and_then(Value::as_str)
            .is_some_and(|name| !NAMES.contains(&name))
}

/// What is wrong with the choice of a preset itself.
pub(super) fn selection_errors(config: &crate::config::Config) -> Vec<String> {
    let mut errors = config.preset_errors.clone();
    if let Some(file) = file(config) {
        errors.extend(
            file.table_errors
                .iter()
                .map(|error| format!("{}: {error}", file.path())),
        );
        let preset = preset_member(file.document.get("keys"));
        if Base::named(preset).is_none() {
            errors.push(format!(
                "{}: keys.preset can be runyte, vim or null in a preset of your own; Runyte preset used",
                file.path()
            ));
        }
        for key in file
            .document
            .as_mapping()
            .into_iter()
            .flat_map(Mapping::keys)
        {
            let name = key.as_str().unwrap_or("a key that is no string");
            if name == "tables" {
                errors.push(format!(
                    "{}: {}",
                    file.path(),
                    super::table_section::UNREAD_TABLES
                ));
            } else if !matches!(name, "keys" | "modes" | "buffer-types") {
                errors.push(format!(
                    "{}: {name} is ignored; a preset has {}",
                    file.path(),
                    super::table_section::PRESET_MEMBERS
                ));
            }
        }
    } else if errors.is_empty()
        && is_unknown(config)
        && let Some(Value::String(name)) = preset_member(config.keys.as_ref())
    {
        errors.push(format!(
            "keys.preset: unknown preset {name:?}; Runyte preset used"
        ));
    }
    errors
}

/// A configuration with only what the preset file has in it, to compile it
/// over its base as if it were the person's own. The macros of the person's
/// configuration are there too, because the preset can bind them.
pub(super) fn alone(
    config: &crate::config::Config,
    file: &crate::config::PresetFile,
) -> crate::config::Config {
    let mut keys = file.document.get("keys").cloned();
    if let Some(Value::Mapping(members)) = &mut keys
        && members.contains_key("preset")
    {
        members.insert("preset".into(), base(config).member());
    }
    if let Some(Value::Mapping(members)) = &mut keys
        && let Some(Value::Mapping(macros)) =
            super::table_section::readable(config.keys.as_ref()).and_then(|keys| keys.get("macros"))
    {
        let own = members
            .entry("macros".into())
            .or_insert_with(|| Mapping::new().into());
        if let Value::Mapping(own) = own {
            for (name, definition) in macros {
                // Their mistakes are no concern of the preset.
                let valid = name.as_str().is_some_and(super::macros::valid_name)
                    && super::macros::definition(definition).is_ok();
                if valid && !own.contains_key(name) {
                    own.insert(name.clone(), definition.clone());
                }
            }
        }
    }
    let mut config = config.clone();
    config.keys = keys;
    config.table_properties = file.document.get("modes").cloned();
    config.buffer_types = file.document.get("buffer-types").cloned();
    config.key_sources = file.key_sources.clone();
    config.preset_file = None;
    config
}

/// The person's configuration with a `preset` that the section compiler knows,
/// or without any, where an overlay says what to start from.
pub(super) fn without_preset(config: &crate::config::Config) -> crate::config::Config {
    let mut config = config.clone();
    if let Some(Value::Mapping(keys)) = &mut config.keys {
        keys.remove("preset");
    }
    config
}

/// What a preset file and its base put under the person's keys together, once
/// the file was compiled over that base. `kept` is what was left of the file,
/// and `keymap` the result, which says which keys of both could be used.
pub(super) fn combined(
    name: &str,
    base: Option<&Overlay>,
    kept: &crate::config::Config,
    keymap: &Keymap,
) -> Overlay {
    let section = |name| base.and_then(|base| base.document.get(name));
    let mut keys = Mapping::new();
    if let Some(Value::Mapping(own)) = &kept.keys {
        keys = own.clone();
    }
    let own_bind = keys.remove("bind");
    // The file's control entries that compiled, as written: those it got
    // wrong were reported with its name and are not the person's to repeat.
    if keys.remove(super::ui::CONTROL_TABLES).is_some() {
        let controls = keymap
            .ui()
            .authored()
            .into_iter()
            .map(|(table, bind)| (Value::from(table), Value::Mapping(bind)))
            .collect::<Mapping>();
        if !controls.is_empty() {
            keys.insert(super::ui::CONTROL_TABLES.into(), controls.into());
        }
    }
    let start = if keymap.defaults_disabled {
        Base::Empty
    } else {
        Base::Runyte
    };
    keys.insert("preset".into(), start.member());
    let (bind, file_keys) = combined_bind(base.and_then(Overlay::bind), own_bind.as_ref(), keymap);
    keys.insert("bind".into(), bind);
    let mut document = Mapping::new();
    document.insert(
        "modes".into(),
        layered(section("modes"), kept.table_properties.as_ref(), 2),
    );
    document.insert(
        "buffer-types".into(),
        layered_buffer_types(section("buffer-types"), kept.buffer_types.as_ref()),
    );
    document.insert("keys".into(), keys.into());
    Overlay {
        name: name.into(),
        document: std::sync::Arc::new(document.into()),
        file_keys: Some(std::sync::Arc::new(file_keys)),
    }
}

/// The tables of both without the keys that were rejected, and without the
/// keys of `base` that those of the file take the place of. One that begins a
/// longer key of the file stays: it is back if the person removes that key. The second part is
/// the mode and spelling of each key from the file.
fn combined_bind(
    base: Option<&Value>,
    own: Option<&Value>,
    keymap: &Keymap,
) -> (Value, std::collections::HashSet<(String, String)>) {
    let mut used = std::collections::HashSet::new();
    for binding in &keymap.bindings {
        for path in &binding.source_paths {
            if let [section, mode, source] = path.as_slice()
                && section == "bind"
            {
                used.insert((binding.from_preset, mode.as_str(), source.as_str()));
            }
        }
    }
    let replaced = keymap
        .overrides
        .1
        .as_ref()
        .map_or(&[][..], |tables| tables.replaced.as_slice());
    let mut combined = Mapping::new();
    let mut file_keys = std::collections::HashSet::new();
    for (tables, from_base) in [(own, false), (base, true)] {
        for (mode, table) in tables.and_then(Value::as_mapping).into_iter().flatten() {
            let (Some(name), Some(table)) = (mode.as_str(), table.as_mapping()) else {
                continue;
            };
            let into = combined
                .entry(mode.clone())
                .or_insert_with(|| Mapping::new().into())
                .as_mapping_mut()
                .expect("inserted as a mapping");
            let over: Vec<KeySequence> = if from_base {
                into.keys()
                    .filter_map(|key| super::actions::sequence_for(key.as_str()?, keymap))
                    .collect()
            } else {
                Vec::new()
            };
            for (key, value) in table {
                let Some(source) = key.as_str() else { continue };
                // A menu title is kept when the keymap shows it.
                let menu = || {
                    let title = value.get("menu")?.as_str()?;
                    let sequence = super::actions::sequence_for(source, keymap)?;
                    keymap
                        .namespaces
                        .iter()
                        .any(|menu| {
                            menu.table.as_deref() == Some(name)
                                && menu.sequence == sequence
                                && menu.description == title
                        })
                        .then_some(())
                };
                // Nothing in the keymap says that a null was accepted. It only
                // needs a key that can be read.
                let kept = used.contains(&(from_base, name, source))
                    || menu().is_some()
                    || (from_base
                        && replaced.iter().any(|one| {
                            one.table == name
                                && one.from == name
                                && super::actions::sequence_for(source, keymap).as_ref()
                                    == Some(&one.sequence)
                        }))
                    || (value.is_null()
                        && super::actions::sequence_for(source, keymap).is_some_and(|sequence| {
                            !over
                                .iter()
                                .any(|own| own.starts_with(&sequence) || sequence.starts_with(own))
                        }));
                if kept {
                    into.insert(key.clone(), value.clone());
                    if !from_base {
                        file_keys.insert((name.to_owned(), source.to_owned()));
                    }
                }
            }
        }
    }
    (combined.into(), file_keys)
}

/// The configuration a preset compiles: its `modes`, `buffer-types` and `keys`
/// go under the person's sections. A mode or buffer type they define merges its
/// members over the preset's, and a key they bind in a mode replaces the
/// preset's. The person's own configuration value is never changed, so writing
/// settings back cannot copy the preset into their file.
pub(super) fn layer<'a>(
    config: &'a crate::config::Config,
    overlay: Option<&Overlay>,
) -> std::borrow::Cow<'a, crate::config::Config> {
    let Some(overlay) = overlay else {
        return std::borrow::Cow::Borrowed(config);
    };
    let document = &overlay.document;
    let mut merged = config.clone();
    merged.table_properties = Some(layered(
        document.get("modes"),
        config.table_properties.as_ref(),
        2,
    ));
    merged.buffer_types = Some(layered_buffer_types(
        document.get("buffer-types"),
        config.buffer_types.as_ref(),
    ));
    let person = config
        .keys
        .clone()
        .unwrap_or_else(|| Value::Mapping(Default::default()));
    merged.keys = Some(match person {
        Value::Mapping(mut person) => {
            let bind = layered_bind(overlay.bind(), person.remove("bind").as_ref());
            let mut keys: Value = document
                .get("keys")
                .and_then(Value::as_mapping)
                .into_iter()
                .flatten()
                .filter(|(name, _)| name.as_str() != Some("bind"))
                .map(|(name, member)| (name.clone(), member.clone()))
                .collect::<Mapping>()
                .into();
            crate::config::merge_keys(&mut keys, person.into());
            if let Value::Mapping(keys) = &mut keys {
                keys.insert("bind".into(), bind);
            }
            keys
        }
        person => person,
    });
    std::borrow::Cow::Owned(merged)
}

/// The `keys` section of the Vim-style preset.
pub(crate) fn vim_keys() -> Option<&'static Value> {
    static KEYS: LazyLock<Option<Value>> =
        LazyLock::new(|| VIM_OVERLAY.document.get("keys").cloned());
    KEYS.as_ref()
}

/// The preset's `keys.bind` tables, each replaced by the person's table of the
/// same mode. [`super::named::apply`] puts the preset's keys under that table,
/// where it knows which of the person's are valid. An empty table adds nothing.
fn layered_bind(preset: Option<&Value>, person: Option<&Value>) -> Value {
    let person = match person {
        Some(Value::Mapping(tables)) => Value::Mapping(
            tables
                .iter()
                .filter(|(_, table)| !table.is_null())
                .map(|(mode, table)| (mode.clone(), table.clone()))
                .collect(),
        ),
        person => return layered(preset, person, 1),
    };
    layered(preset, Some(&person), 1)
}

/// The `keys.bind` tables of a layered preset.
fn overlay_bind(overlay: &Value) -> Option<&Value> {
    overlay.get("keys").and_then(|keys| keys.get("bind"))
}

/// `buffer-types` of `person` over those of `preset`, as [`layered`] merges
/// them but for `null`: a role written `null` under a buffer type means the
/// buffer type has no such role, and stays. Only in `default` does a `null`
/// role keep the preset's.
fn layered_buffer_types(preset: Option<&Value>, person: Option<&Value>) -> Value {
    let (Some(Value::Mapping(preset)), Some(Value::Mapping(person))) = (preset, person) else {
        return layered(preset, person, 2);
    };
    let mut merged = preset.clone();
    for (kind, roles) in person {
        let below = preset.get(kind);
        let value = match (below, roles) {
            (Some(Value::Mapping(below)), Value::Mapping(roles))
                if kind.as_str() != Some(mode_graph::DEFAULT_ROLES) =>
            {
                let mut roles_merged = below.clone();
                for (role, name) in roles {
                    roles_merged.insert(role.clone(), name.clone());
                }
                Value::Mapping(roles_merged)
            }
            _ => layered(below, Some(roles), 1),
        };
        merged.insert(kind.clone(), value);
    }
    Value::Mapping(merged)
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
#[serde(try_from = "RawPreset")]
struct Preset {
    /// The preset's variables, which its keys are written with.
    variables: variables::Variables,
    keys: Tables,
    modes: mode_graph::Definitions,
    buffer_types: mode_graph::BufferTypes,
    context_actions: Vec<Context>,
    fast_pane: Tables,
}
/// The embedded preset as written: its tables, each with its mode properties
/// and keys, and the keys that `editor.fast_pane_keys` adds, in tables of
/// keys alone.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawPreset {
    #[serde(default)]
    keys: PresetKeys,
    #[serde(default, rename = "key-tables")]
    tables: Ordered<EmbeddedTable>,
    #[serde(default)]
    buffer_types: mode_graph::BufferTypes,
    #[serde(default)]
    context_actions: Vec<Context>,
    #[serde(default)]
    fast_pane: FastPane,
}
/// `keys` in the embedded preset: the variables it declares.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct PresetKeys {
    #[serde(default)]
    variables: Ordered<String>,
}
/// `fast-pane`: tables that have keys and nothing else.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct FastPane {
    #[serde(default, rename = "key-tables")]
    tables: Ordered<EmbeddedTable>,
}
/// One table of the embedded preset: the mode properties, which declare the
/// mode, and the keys. A table with keys and nothing else declares its mode
/// as a `bind` table does.
struct EmbeddedTable {
    properties: Option<mode_graph::Properties>,
    bind: Option<Ordered<BindingDef>>,
}
impl<'de> Deserialize<'de> for EmbeddedTable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Members;
        impl<'de> Visitor<'de> for Members {
            type Value = EmbeddedTable;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("table properties and bind")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(EmbeddedTable {
                    properties: Some(mode_graph::Properties::default()),
                    bind: None,
                })
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                // Mode properties are few and small; only the keys are parsed
                // without going through a value.
                let mut properties = Mapping::new();
                let mut bind = None;
                while let Some(member) = map.next_key::<String>()? {
                    if member == "bind" {
                        if bind.is_some() {
                            return Err(serde::de::Error::custom("duplicate key bind"));
                        }
                        bind = Some(map.next_value::<Ordered<BindingDef>>()?);
                    } else {
                        let value = map.next_value::<Value>()?;
                        if properties.insert(member.clone().into(), value).is_some() {
                            return Err(serde::de::Error::custom(format!(
                                "duplicate key {member}"
                            )));
                        }
                    }
                }
                let properties = (bind.is_none() || !properties.is_empty())
                    .then(|| {
                        mode_graph::Properties::deserialize(Value::Mapping(properties))
                            .map_err(serde::de::Error::custom)
                    })
                    .transpose()?;
                Ok(EmbeddedTable { properties, bind })
            }
        }
        deserializer.deserialize_any(Members)
    }
}
impl TryFrom<RawPreset> for Preset {
    type Error = String;
    fn try_from(raw: RawPreset) -> Result<Self, String> {
        let RawPreset {
            keys: declared,
            tables,
            buffer_types,
            context_actions,
            fast_pane,
        } = raw;
        let mut keys = Tables::default();
        let mut modes = mode_graph::Definitions::default();
        for (name, table) in tables.0 {
            if let Some(properties) = table.properties {
                modes.insert(name.clone(), properties);
            }
            if let Some(bind) = table.bind {
                keys.bind.0.push((name, bind));
            }
        }
        let mut fast = Tables::default();
        for (name, table) in fast_pane.tables.0 {
            match table {
                EmbeddedTable {
                    properties: None,
                    bind: Some(bind),
                } => fast.bind.0.push((name, bind)),
                _ => {
                    return Err(format!(
                        "fast-pane.key-tables.{name}: a fast-pane table has only bind"
                    ));
                }
            }
        }
        Ok(Self {
            variables: variables::Variables::declared(&declared.variables.0)?,
            keys,
            modes,
            buffer_types,
            context_actions,
            fast_pane: fast,
        })
    }
}
#[derive(Default)]
struct Tables {
    bind: ModeTable,
}
#[derive(Debug, PartialEq)]
enum BindingDef {
    Detailed(Detail),
    Steps(Vec<StepDef>),
    Action(StepDef),
    /// `{ menu: TITLE }`: the key is a prefix with this title.
    Menu(MenuDef),
}
/// A menu title, with the capability a preset can mark it with: key hints
/// show the menu unavailable while the active buffer lacks it.
#[derive(Debug, PartialEq)]
struct MenuDef {
    title: String,
    capability: Option<Capability>,
}
#[derive(Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct Detail {
    steps: Vec<StepDef>,
    // One byte rather than a string: every binding of the preset is held in
    // this shape, and its size shows in startup.
    when: Option<program::EntryCondition>,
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

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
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
    when: Option<program::EntryCondition>,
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
    menu: Option<String>,
    capability: Option<Capability>,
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
                if let Some(title) = record.menu.take() {
                    let capability = record.capability.take();
                    if record.steps.is_some()
                        || record.when.is_some()
                        || record.description.is_some()
                        || record.target.is_some()
                        || record.role.is_some()
                        || record.availability.is_some()
                        || record.alias.is_some()
                        || record.alias_modes.is_some()
                        || record.platforms.is_some()
                        || record.action.is_some()
                        || record.arg.is_some()
                        || record.temporary.is_some()
                        || record.keep_count.is_some()
                        || record.keep_register.is_some()
                        || record.command.is_some()
                        || record.argument.is_some()
                        || record.condition.is_some()
                        || record.then.is_some()
                        || record.otherwise.is_some()
                    {
                        return Err(serde::de::Error::custom(
                            "a menu entry has only menu and capability",
                        ));
                    }
                    return Ok(BindingDef::Menu(MenuDef { title, capability }));
                }
                if record.capability.is_some() {
                    return Err(serde::de::Error::custom("capability requires menu"));
                }
                if record.when.is_some() && record.steps.is_none() {
                    return Err(serde::de::Error::custom("when requires steps"));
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
                        when: record.when,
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
    variables: &variables::Variables,
) -> Result<Binding, String> {
    let (steps, metadata) = match value {
        BindingDef::Detailed(d) => (d.steps.as_slice(), Some(d)),
        BindingDef::Steps(s) => (s.as_slice(), None),
        BindingDef::Action(s) => (std::slice::from_ref(s), None),
        BindingDef::Menu(_) => return Err(format!("{key} is a menu, not a binding")),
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
    let (sequence, authored) = variables.parse(key)?;
    let mut result = Binding::implemented_in(actions::mode_slice(mode), scope, sequence, target);
    result.authored = authored;
    result.program = program;
    if let Some(d) = metadata {
        if let Some(description) = &d.description {
            result.description = description.as_str().into();
        }
        if let Some(reason) = d
            .when
            .and_then(|when| when.refused_in(mode, result.sequence.len()))
        {
            return Err(reason.into());
        }
        result.when = d.when;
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
        if let Some(alias) = &d.alias {
            let (sequence, authored) = variables.parse(alias)?;
            result.alias = Some(sequence);
            result.alias_authored = authored;
        }
        result.alias_modes = d.alias_modes.as_ref().map(|ms| modes(ms)).transpose()?;
        if result.alias_modes.is_some() && result.alias.is_none() {
            return Err("alias-modes requires alias".into());
        }
    }
    Ok(result)
}
/// The scope and the editor modes the keys of table `name` work in: a table
/// one buffer type's role starts in has that buffer type's scope, any other
/// the global one.
pub(super) fn reach(
    name: &str,
    tables: &named::Tables,
) -> Result<(BindingScope, &'static [Mode]), String> {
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
        let mut reaching = Vec::new();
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
                    if !reaching.contains(&scope) {
                        reaching.push(scope);
                    }
                    if !active.contains(&mode) {
                        active.push(mode);
                    }
                }
            }
        }
        // A shared table only one buffer type reads, as `terminal-typing`
        // is, has that buffer type's scope too.
        (
            match (owners.as_slice(), reaching.as_slice()) {
                ([owner], _) | ([], [owner]) => *owner,
                _ => BindingScope::Global,
            },
            active,
        )
    };
    Ok((scope, editing_modes(&active)))
}
/// `active`, any of the four editing modes and the list mode, as one of the
/// static groups.
fn editing_modes(active: &[Mode]) -> &'static [Mode] {
    use Mode::{Insert as I, List as L, Normal as N, Replace as R, Select as S};
    const GROUPS: [&[Mode]; 16] = [
        &[],
        &[N],
        &[S],
        &[N, S],
        &[I],
        &[N, I],
        &[S, I],
        &[N, S, I],
        &[R],
        &[N, R],
        &[S, R],
        &[N, S, R],
        &[I, R],
        &[N, I, R],
        &[S, I, R],
        &[N, S, I, R],
    ];
    if active == [L] {
        return &[L];
    }
    let bit = |mode| match mode {
        N => 1,
        S => 2,
        I => 4,
        R => 8,
        _ => 0,
    };
    GROUPS[active
        .iter()
        .map(|&mode| bit(mode))
        .fold(0, |all, one| all | one)]
}
/// The menu titles of the preset's tables.
fn menus(
    bind: &'static ModeTable,
    tables: &named::Tables,
    variables: &variables::Variables,
) -> Result<Vec<BindingNamespace>, String> {
    let mut result = Vec::new();
    for (name, entries) in &bind.0 {
        let mut reached = None;
        for (key, value) in &entries.0 {
            let BindingDef::Menu(menu) = value else {
                continue;
            };
            let (scope, modes) = match reached {
                Some(reached) => reached,
                None => *reached.insert(reach(name, tables)?),
            };
            let (sequence, authored) = variables.parse(key)?;
            result.push(BindingNamespace {
                scope,
                modes,
                sequence,
                authored,
                description: menu.title.as_str().into(),
                table: Some(name.as_str().into()),
                capability: menu.capability.map(|c| match c {
                    Capability::GitProject => CommandCapability::GitProject,
                    Capability::LspDocument => CommandCapability::LspDocument,
                    Capability::Syntax => CommandCapability::Syntax,
                }),
            });
        }
    }
    Ok(result)
}
fn bindings(
    bind: &'static ModeTable,
    tables: &named::Tables,
    platform: Platform,
    variables: &variables::Variables,
) -> Result<Vec<Binding>, String> {
    let mut result = Vec::new();
    for (name, entries) in &bind.0 {
        let (scope, active) = reach(name, tables)?;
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
            if matches!(value, BindingDef::Menu(_)) {
                continue;
            }
            let mut binding = binding(value, scope, first, key, variables)?;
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
/// The Runyte preset compiled as on macOS or as on Linux, on any host.
#[cfg(test)]
pub(crate) fn keymap_for_platform(fast: bool, macos: bool) -> Keymap {
    let platform = if macos {
        Platform::Macos
    } else {
        Platform::Linux
    };
    compile_for_platform(&DOCUMENT, fast, platform).expect("embedded Runyte preset must validate")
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
        replaced: Vec::new(),
        plugin_modes: Default::default(),
        person: None,
    };
    let variables = &document.variables;
    let mut bindings = bindings(&document.keys.bind, &tables, platform, variables)?;
    if fast {
        let replacements = self::bindings(&document.fast_pane.bind, &tables, platform, variables)?;
        bindings.retain(|b| {
            !replacements
                .iter()
                .any(|r| r.sequence == b.sequence && r.binding_mode == b.binding_mode)
        });
        bindings.extend(replacements);
    }
    let mut namespaces = menus(&document.keys.bind, &tables, variables)?;
    if fast {
        let replacements = menus(&document.fast_pane.bind, &tables, variables)?;
        namespaces.retain(|n| {
            !replacements
                .iter()
                .any(|r| r.sequence == n.sequence && r.table == n.table)
        });
        namespaces.extend(replacements);
    }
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
    map.set_variables(Arc::new(variables.clone()));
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
        let source = "[{if: {mode: markdown-normal}, then: [move-left], else: []}]";
        let result = parsed_program(source).unwrap();
        assert!(matches!(&result.steps()[0], program::Step::If {
            condition: program::Condition::NamedMode(name), ..
        } if name == "markdown-normal"));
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
        let plain: crate::config::Config =
            serde_yaml::from_str("keys: {variables: {Leader: Space}}\n").unwrap();
        assert!(matches!(
            layer(&plain, base(&plain).overlay().as_ref()),
            std::borrow::Cow::Borrowed(_)
        ));
        let config: crate::config::Config = serde_yaml::from_str(
            "keys:\n  \
             preset: vim\n\
             key-tables:\n  \
             vim-normal:\n    \
             display-name: MINE\n    \
             bind:\n      \
             x: undo\n      \
             F9: redo\n",
        )
        .unwrap();
        // The layers are made of tables as the compiler reads them.
        let (normalised, split) = super::table_section::normalised(&config);
        assert!(split.is_empty(), "{split:?}");
        let merged = layer(&normalised, base(&config).overlay().as_ref());
        let modes = merged.table_properties.as_ref().unwrap();
        // A mode the person defines keeps the preset's other properties.
        assert_eq!(modes["vim-normal"]["display-name"], Value::from("MINE"));
        assert_eq!(modes["vim-normal"]["inherits"], Value::from("vim-nav"));
        assert!(modes.get("visual-block").is_some());
        assert!(merged.buffer_types.as_ref().unwrap().get("text").is_some());
        // The person's own configuration is untouched.
        assert!(config.buffer_types.is_none());
        assert!(super::super::configured::may_run_flow(&config));
        // A key the person binds replaces the preset's, in another spelling
        // as well, and removes the preset's keys it prefixes. The rest remain,
        // and an empty section adds nothing and removes nothing.
        let table = |bind: &str| {
            let config: crate::config::Config =
                serde_yaml::from_str(&format!("keys:\n  preset: vim\nkey-tables:\n{bind}"))
                    .unwrap();
            let compiled = super::super::configured::compile_configuration(
                &config,
                &super::super::keymap_for(false),
            );
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            compiled
                .keymap
                .bindings()
                .iter()
                .filter(|row| row.binding_mode.as_deref() == Some("vim-normal"))
                .map(|row| (row.sequence.to_string(), row.target.name(), row.from_preset))
                .collect::<Vec<_>>()
        };
        let preset = table("");
        assert!(preset.iter().all(|(_, _, from_preset)| *from_preset));
        assert!(preset.contains(&("Ctrl-a".into(), "number-increment", true)));
        assert_eq!(table("  vim-normal: {bind: ~}\n"), preset);
        let mut expected = preset
            .iter()
            .filter(|(key, _, _)| !["x", "g i"].contains(&key.as_str()) && !key.starts_with('Z'))
            .cloned()
            .collect::<Vec<_>>();
        assert!(expected.len() + 4 <= preset.len());
        expected.extend([
            ("x".into(), "undo", false),
            ("g i".into(), "undo", false),
            ("F9".into(), "redo", false),
            ("Z".into(), "redo", false),
        ]);
        expected.sort();
        let mut merged = table(
            "  vim-normal:\n    bind:\n      x: undo\n      F9: redo\n      'g  i': undo\n      Z: redo\n",
        );
        merged.sort();
        assert_eq!(merged, expected);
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
                "directory-normal",
                "help-normal",
                "markdown-normal",
                "git-conflict-markdown-normal",
                "vim-normal",
                "text-normal",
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
            "editor:\n  selecting_motions: true\nkey-tables:\n  directory-normal: {motions: ~}\nkeys:\n  preset: vim\n",
        )
        .unwrap();
        let compiled = super::super::configured::compile_configuration(
            &config,
            &super::super::keymap_for(false),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let graph = compiled.keymap.mode_graph().unwrap();
        let directory = graph.id("directory-normal").unwrap();
        assert_eq!(
            graph.motions(directory),
            super::super::mode_graph::Motions::Move
        );
        assert!(!graph.property_is_configured("directory-normal", "motions"));
        // A person's own motions in a preset mode still meet the shorthand.
        let config: crate::config::Config = serde_yaml::from_str(
            "editor:\n  selecting_motions: true\nkey-tables:\n  directory-normal: {motions: move}\nkeys:\n  preset: vim\n",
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
                .any(|error| error.contains("key-tables.directory-normal.motions")),
            "{:?}",
            compiled.errors
        );
    }

    /// A variable moves only the keys written with it, so a preset must not
    /// spell a variable's keys out where they begin a menu: such a key would
    /// stay behind when the variable moves. A single key that equals a
    /// variable's keys and runs an action is no menu, and stays.
    #[test]
    fn the_presets_write_every_prefix_with_its_variable() {
        let declared = DOCUMENT
            .variables
            .iter()
            .map(|(name, variable)| (name.to_owned(), variable.keys.clone()))
            .collect::<Vec<_>>();
        assert_eq!(
            DOCUMENT
                .variables
                .iter()
                .map(|(name, variable)| format!("{name}: {}", variable.written))
                .collect::<Vec<_>>(),
            [
                "Agent: Leader a",
                "Buffers: Leader b",
                "Clipboard: Leader c",
                "Config: Leader o",
                "Git: Leader g",
                "Goto: g",
                "Help: Leader h",
                "Layout: Leader p",
                "Leader: Space",
                "Lsp: Leader l",
                "LspGoto: Lsp g",
                "Macros: Leader m",
                "Match: m",
                "MatchAround: Match a",
                "MatchInside: Match i",
                "Panes: Leader w",
                "Search: Leader /",
                "Selections: Leader s",
                "Syntax: Leader x",
                "SyntaxNext: Syntax ]",
                "SyntaxPrevious: Syntax [",
                "Terminals: Leader t",
                "Tree: Leader d",
                "View: z",
                "Window: Ctrl-w",
            ]
        );
        // A key whose keys begin with a variable's keys, and go on or title
        // them, must start with that variable or a narrower one: one whose
        // keys begin with the same keys.
        let mut spelled_out = Vec::new();
        let mut check =
            |place: &str, source: &str, menu: bool, only: &dyn Fn(&KeySequence) -> bool| {
                let (sequence, authored) = DOCUMENT.variables.parse(source).unwrap();
                let first = match authored.as_ref().map(|authored| &authored.tokens()[0]) {
                    Some(variables::KeyToken::Variable(name)) => {
                        Some(DOCUMENT.variables.get(name).unwrap().keys.clone())
                    }
                    _ => None,
                };
                for (name, keys) in declared.iter().filter(|(_, keys)| only(keys)) {
                    let length = keys.len();
                    let begins = sequence.len() >= length
                        && sequence.as_slice()[..length] == *keys.as_slice();
                    let written = first.as_ref().is_some_and(|first| {
                        first.len() >= length && first.as_slice()[..length] == *keys.as_slice()
                    });
                    if begins && (sequence.len() > length || menu) && !written {
                        spelled_out.push(format!("{place}: {source} (write {name})"));
                    }
                }
            };
        let every = |_: &KeySequence| true;
        for (section, tables) in [
            ("key-tables", &DOCUMENT.keys.bind),
            ("fast-pane", &DOCUMENT.fast_pane.bind),
        ] {
            for (table, entries) in &tables.0 {
                for (key, value) in &entries.0 {
                    let place = format!("runyte {section}.{table}");
                    check(&place, key, matches!(value, BindingDef::Menu(_)), &every);
                    if let BindingDef::Detailed(Detail {
                        alias: Some(alias), ..
                    }) = value
                    {
                        check(&format!("{place} alias of {key}"), alias, false, &every);
                    }
                }
            }
        }
        // The Vim preset spells its own g, z, i and a as Vim does, so it
        // writes only the leader's and the window key's menus with variables.
        let leader_or_window =
            |keys: &KeySequence| [Key::char(' '), Key::ctrl('w')].contains(&keys.as_slice()[0]);
        let vim: Value = serde_yaml::from_str(VIM).unwrap();
        for (table, members) in vim["key-tables"].as_mapping().unwrap() {
            let Some(keys) = members.get("bind").and_then(Value::as_mapping) else {
                continue;
            };
            for (key, value) in keys {
                let place = format!("vim key-tables.{}", table.as_str().unwrap());
                check(
                    &place,
                    key.as_str().unwrap(),
                    value.get("menu").is_some(),
                    &leader_or_window,
                );
            }
        }
        assert!(spelled_out.is_empty(), "{spelled_out:#?}");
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
                        let (mut named, mut legacy) = (rows(named), rows(legacy));
                        // Scopes have no shared typing tables (stage 4d): in
                        // a terminal they would add every text editing key,
                        // so there the tables keep only keys the scopes have;
                        // and in text they would add the fast pane keys
                        // beside those `text-typing` puts over its own.
                        if matches!(mode, Mode::Insert | Mode::Replace) {
                            if scope == BindingScope::Terminal {
                                let extra = named
                                    .iter()
                                    .filter(|row| !legacy.contains(row))
                                    .collect::<Vec<_>>();
                                assert!(
                                    extra.is_empty(),
                                    "{name} fast={fast} {scope:?} {mode:?}: {extra:?}"
                                );
                                continue;
                            }
                            if fast {
                                let fast_pane = |row: &String| {
                                    ["Ctrl-h ", "Ctrl-j ", "Ctrl-k ", "Ctrl-l "]
                                        .iter()
                                        .any(|key| row.starts_with(key))
                                };
                                named.retain(|row| !fast_pane(row));
                                legacy.retain(|row| !fast_pane(row));
                            }
                        }
                        assert_eq!(named, legacy, "{name} fast={fast} {scope:?} {mode:?}");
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
            let value: crate::config::Config = serde_yaml::from_value(serde_yaml::to_value(serde_json::json!({"key-tables":{"text-normal":{"bind":{"F6":{"steps":["move-left"],"description":label}}}}})).unwrap()).unwrap();
            let result = configured::compile_configuration(&value, &base);
            assert!(
                result.errors.iter().any(|e| e.contains("description")),
                "{:?}",
                result.errors
            );
            assert_eq!(result.keymap.bindings(), base.bindings());
        }
        let value: crate::config::Config = serde_yaml::from_value(serde_yaml::to_value(serde_json::json!({"key-tables":{"text-normal":{"bind":{"F6":{"steps":["move-left"],"description":"é".repeat(512)}}}}})).unwrap()).unwrap();
        assert!(
            configured::compile_configuration(&value, &base)
                .errors
                .is_empty()
        );
        for extra in [
            "role: primary",
            "target: move-left",
            "availability: {unsupported: reason}",
            "alias: h",
            "alias-modes: [normal]",
            "platforms: [macos]",
        ] {
            let value = serde_yaml::from_str(&format!(
                "key-tables: {{text-normal: {{bind: {{F6: {{steps: [move-left], {extra}}}}}}}}}"
            ))
            .unwrap();
            assert!(
                configured::compile_configuration(&value, &base)
                    .errors
                    .iter()
                    .any(|e| e.contains("reserved for embedded presets"))
            );
        }
        for steps in ["null", "move-left", "[]"] {
            let value = serde_yaml::from_str(&format!(
                "key-tables: {{text-normal: {{bind: {{F6: {{steps: {steps}}}}}}}}}"
            ))
            .unwrap();
            assert!(
                !configured::compile_configuration(&value, &base)
                    .errors
                    .is_empty()
            );
        }
    }

    #[test]
    fn preset_schema_rejects_unknown_and_duplicate_authored_fields() {
        // What the rejections below change from.
        for source in [
            "key-tables: {text-normal: {bind: {x: {steps: [move-left], platforms: [macos]}}}}",
            "key-tables: {text-normal: {inherits: modal}, modal: {}}",
            "fast-pane: {key-tables: {modal: {bind: {x: move-left}}}}",
        ] {
            assert!(serde_yaml::from_str::<Preset>(source).is_ok(), "{source}");
        }
        for source in [
            "mystery: true",
            "key-tables: {text-normal: {bind: {x: {steps: [move-left], platforms: []}}}}",
            "key-tables: {text-normal: {bind: {x: {steps: [move-left], platforms: [unknown]}}}}",
            "key-tables: {text-normal: {bind: {x: {action: move-left, platforms: [macos]}}}}",
            "key-tables: {text-normal: {bind: {x: move-left, x: move-right}}}",
            "key-tables: {text-normal: {bind: {x: {steps: [move-left], mystery: true}}}}",
            "key-tables: {text-normal: {bind: {x: {steps: [move-left], role: other}}}}",
            "key-tables: {text-normal: {colour: red}}",
            "key-tables: {text-normal: {display-name: A, bind: {}, display-name: B}}",
            "key-tables: {text-normal: {bind: {}, inherits: modal, bind: {}}}",
            "key-tables: {text-normal: {bind: {}}, text-normal: {}}",
            "namespaces: [{scope: global, modes: [normal], key: g, description: Goto, capability: Other}]",
            // The embedded presets write tables alone.
            "modes: {normal: {inherits: modal}}",
            "keys: {bind: {normal: {x: move-left}}}",
            // A fast-pane table has keys and nothing else.
            "fast-pane: {bind: {modal: {x: move-left}}}",
            "fast-pane: {key-tables: {modal: {inherits: common, bind: {x: move-left}}}}",
            "fast-pane: {key-tables: {modal: {}}}",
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
            assert!(unknown.errors.iter().any(|e| e.contains("unknown preset")));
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
            let described = configured::compile_configuration(&serde_yaml::from_str("keys:\n  preset: runyte\nkey-tables:\n  text-normal:\n    bind:\n      F6: {steps: [select-all, yank], description: Copy document}").unwrap(), &base);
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

#[cfg(test)]
pub(in crate::keymap) mod reference_dump;
