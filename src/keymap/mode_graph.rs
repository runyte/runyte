// SPDX-License-Identifier: MPL-2.0
//! Named binding modes, independent of the editor's temporary editing-state enum.
//!
//! A compiled graph has one parent per mode. Buffer types select a starting
//! identity; neither names nor buffer types add a second lookup dimension.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Bounds apply to the effective graph, including the selected preset.
pub const MAX_MODES: usize = 256;
pub const MAX_NAME_BYTES: usize = 64;

/// The format characters (Unicode category Cf) and the line and paragraph
/// separators (Zl, Zp), as ranges of code points: they are invisible, or
/// reorder the text around them. Then the blanks that take a cell and show
/// nothing: the Hangul fillers and the blank Braille pattern. Left out are
/// the zero-width joiner and the tag characters, which join the parts of an
/// emoji; [`readable_label`] admits tags only in an emoji tag sequence.
pub(crate) const INVISIBLE: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200C),
    (0x200E, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0x115F, 0x1160),
    (0x2800, 0x2800),
    (0x3164, 0x3164),
    (0xFFA0, 0xFFA0),
];

/// Whether `character` can begin an emoji tag sequence: a pictograph, from
/// the blocks emoji are drawn from. An approximation without a Unicode data
/// dependency; the sequences in use begin with U+1F3F4, a black flag.
fn emoji_base(character: char) -> bool {
    matches!(u32::from(character), 0x2600..=0x27BF | 0x1F000..=0x1FAFF)
}

/// Whether every tag character in `text` belongs to an emoji tag sequence:
/// an emoji, one or more tags from U+E0020 to U+E007E, and U+E007F to end.
fn tags_in_sequences(text: &str) -> bool {
    let mut after_base = false;
    let mut in_tags = false;
    for character in text.chars() {
        match u32::from(character) {
            0xE0020..=0xE007E => {
                if !(after_base || in_tags) {
                    return false;
                }
                in_tags = true;
            }
            0xE007F => {
                if !in_tags {
                    return false;
                }
                in_tags = false;
                after_base = false;
            }
            _ => {
                if in_tags {
                    return false;
                }
                after_base = emoji_base(character);
            }
        }
    }
    !in_tags
}

/// Whether `text` can be a label people read, such as a mode's display name
/// or a menu title: 1 to 64 bytes, with a character that shows, and no control
/// character or character that is invisible or reorders the text.
pub(crate) fn readable_label(text: &str) -> bool {
    text.len() <= MAX_NAME_BYTES
        && tags_in_sequences(text)
        && !text.chars().any(|character| {
            character.is_control()
                || INVISIBLE
                    .iter()
                    .any(|&(first, last)| (first..=last).contains(&u32::from(character)))
        })
        && text.chars().any(|character| {
            !character.is_whitespace()
                && unicode_width::UnicodeWidthChar::width(character).unwrap_or(0) > 0
        })
}

/// What [`readable_label`] accepts, as messages say it.
pub(crate) const READABLE_LABEL: &str =
    "1 through 64 bytes, with a visible character and no control or invisible format characters";
pub const MAX_INHERITANCE_DEPTH: usize = 64;
/// The mistakes one compile spells out; the rest are counted.
pub const MAX_REPORTED_MISTAKES: usize = 32;
pub const MAX_BINDING_IMPORTS: usize = 64;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ModeId {
    graph: u64,
    index: usize,
}

static NEXT_GRAPH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum UnboundKeys {
    PassToBuffer,
    Overwrite,
    #[default]
    Report,
}

/// Motion treatment inherited through the named mode chain.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Motions {
    #[default]
    Move,
    Select,
    Extend,
}
impl Motions {
    pub fn name(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Select => "select",
            Self::Extend => "extend",
        }
    }
}

/// Operative selection extent, independent of how motion endpoints move.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum SelectionExtent {
    #[default]
    Characterwise,
    Linewise,
    /// A rectangle of display columns, projected onto one range per row.
    /// Only Select-role modes over text buffers honor it.
    Block,
}
impl SelectionExtent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Characterwise => "characterwise",
            Self::Linewise => "linewise",
            Self::Block => "block",
        }
    }
}

/// Authored mode properties; omitted display names use the mode identity.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Properties {
    #[serde(default)]
    pub inherits: Option<String>,
    #[serde(default)]
    pub use_bindings: Option<Vec<String>>,
    #[serde(default)]
    pub unbound_keys: Option<UnboundKeys>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub motions: Option<Motions>,
    #[serde(default)]
    pub selection_extent: Option<SelectionExtent>,
    #[serde(default)]
    pub include_empty_row_break: Option<bool>,
    #[serde(default)]
    pub stop_at_final_line_break: Option<bool>,
    #[serde(default)]
    pub leave_on_failure: Option<bool>,
    #[serde(default)]
    pub insert_exit_previous: Option<bool>,
    #[serde(default)]
    pub collapse_on_prompt_cancel: Option<bool>,
    #[serde(default)]
    pub escape_runs_after_count: Option<bool>,
    #[serde(
        default,
        deserialize_with = "super::step::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub after_each: Option<serde_yaml::Value>,
}

pub type Definitions = BTreeMap<String, Properties>;
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "kebab-case")]
pub enum EditingRole {
    Normal,
    Select,
    Insert,
    Replace,
}
impl EditingRole {
    pub const ALL: [Self; 4] = [Self::Normal, Self::Select, Self::Insert, Self::Replace];
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Select => "select",
            Self::Insert => "insert",
            Self::Replace => "replace",
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.name() == name)
    }
    pub fn editing_mode(self) -> crate::command::Mode {
        use crate::command::Mode;
        match self {
            Self::Normal => Mode::Normal,
            Self::Select => Mode::Select,
            Self::Insert => Mode::Insert,
            Self::Replace => Mode::Replace,
        }
    }
}

/// Scalar shorthand names the Normal role and supplies the text buffer
/// type's tables for the others (`text-select`, `text-insert` and
/// `text-replace`) when those tables exist. An explicit mapping supplies
/// its roles; a role it leaves out comes from [`DEFAULT_ROLES`], and a role
/// written `null` is unavailable.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(untagged)]
pub enum RoleNames {
    Normal(String),
    Explicit(BTreeMap<EditingRole, Option<String>>),
}
pub type BufferTypes = BTreeMap<String, RoleNames>;

/// The entry of `buffer-types` that is no buffer type: the roles a buffer
/// type's explicit mapping leaves out. No buffer type has this name.
pub const DEFAULT_ROLES: &str = "default";

/// What `buffer-types.default` holds, as a message says it.
pub const DEFAULT_SHAPE: &str =
    "expected a mapping of roles to tables, such as {insert: text-insert}";

/// What is wrong with the shape of a `buffer-types.default` as written, so
/// that a mistake there is named by its path. Each role is a table name or
/// `null`.
pub fn default_shape_error(default: &serde_yaml::Value) -> Option<String> {
    let serde_yaml::Value::Mapping(roles) = default else {
        return Some(format!("buffer-types.{DEFAULT_ROLES}: {DEFAULT_SHAPE}"));
    };
    for (role, name) in roles {
        let Some(role) = role.as_str().and_then(EditingRole::named) else {
            let shown = role.as_str().map_or_else(
                || "a key that is no string".to_owned(),
                |role| format!("{role:?}"),
            );
            return Some(format!(
                "buffer-types.{DEFAULT_ROLES}: unknown role {shown}; the roles are normal, select, insert and replace"
            ));
        };
        if !matches!(name, serde_yaml::Value::String(_) | serde_yaml::Value::Null) {
            return Some(format!(
                "buffer-types.{DEFAULT_ROLES}.{}: expected the name of a table, or null",
                role.name()
            ));
        }
    }
    None
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BindingMode {
    name: String,
    parent: Option<ModeId>,
    unbound_keys: UnboundKeys,
    display_name: Option<String>,
    authored: Properties,
    after_each: Option<super::program::Program>,
    binding_tables: Vec<ModeId>,
}

impl BindingMode {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn authored(&self) -> &Properties {
        &self.authored
    }
    pub fn display_name(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.name)
    }
    pub fn parent(&self) -> Option<ModeId> {
        self.parent
    }
    pub fn unbound_keys(&self) -> UnboundKeys {
        self.unbound_keys
    }
}

#[derive(Clone, Debug, Default)]
pub struct ModeGraph {
    pub(crate) motion_shorthand_modes: BTreeSet<String>,
    pub(crate) configuration_properties:
        BTreeMap<String, BTreeMap<String, Option<crate::config::KeySourceLocation>>>,
    generation: u64,
    modes: Vec<BindingMode>,
    names: HashMap<String, ModeId>,
    roles: BTreeMap<String, BTreeMap<EditingRole, ModeId>>,
}

pub(crate) fn valid_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > MAX_NAME_BYTES
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(format!(
            "invalid table name {name:?}: expected 1 through {MAX_NAME_BYTES} ASCII letters, digits, '-' or '_'"
        ));
    }
    Ok(())
}

impl ModeGraph {
    pub fn motion_shorthand_applies(&self, name: &str) -> bool {
        self.motion_shorthand_modes.contains(name) && !self.property_is_configured(name, "motions")
    }

    pub(crate) fn set_motion_shorthand(&mut self, motions: Motions) {
        for name in &self.motion_shorthand_modes {
            if self.motion_shorthand_applies(name)
                && let Some(id) = self.id(name)
            {
                self.modes[id.index].authored.motions = Some(motions);
            }
        }
    }

    pub fn leave_on_failure_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.leave_on_failure.is_some())
        })
    }

    pub fn leave_on_failure(&self, id: ModeId) -> bool {
        self.leave_on_failure_source(id)
            .and_then(|id| self.get(id)?.authored.leave_on_failure)
            .unwrap_or(false)
    }

    pub fn insert_exit_previous_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.insert_exit_previous.is_some())
        })
    }

    pub fn insert_exit_previous(&self, id: ModeId) -> bool {
        self.insert_exit_previous_source(id)
            .and_then(|id| self.get(id)?.authored.insert_exit_previous)
            .unwrap_or(false)
    }

    pub fn collapse_on_prompt_cancel_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.collapse_on_prompt_cancel.is_some())
        })
    }

    pub fn collapse_on_prompt_cancel(&self, id: ModeId) -> bool {
        self.collapse_on_prompt_cancel_source(id)
            .and_then(|id| self.get(id)?.authored.collapse_on_prompt_cancel)
            .unwrap_or(false)
    }

    pub fn escape_runs_after_count_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.escape_runs_after_count.is_some())
        })
    }

    pub fn escape_runs_after_count(&self, id: ModeId) -> bool {
        self.escape_runs_after_count_source(id)
            .and_then(|id| self.get(id)?.authored.escape_runs_after_count)
            .unwrap_or(false)
    }

    pub fn after_each_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.after_each.is_some())
        })
    }

    pub fn after_each(&self, id: ModeId) -> Option<&super::program::Program> {
        self.get(self.after_each_source(id)?)?.after_each.as_ref()
    }

    pub fn motions_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.motions.is_some())
        })
    }

    pub fn motions(&self, id: ModeId) -> Motions {
        self.motions_source(id)
            .and_then(|id| self.get(id)?.authored.motions)
            .unwrap_or_default()
    }

    pub fn selection_extent_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.selection_extent.is_some())
        })
    }

    pub fn selection_extent(&self, id: ModeId) -> SelectionExtent {
        self.selection_extent_source(id)
            .and_then(|id| self.get(id)?.authored.selection_extent)
            .unwrap_or_default()
    }

    pub fn include_empty_row_break_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.include_empty_row_break.is_some())
        })
    }

    pub fn include_empty_row_break(&self, id: ModeId) -> bool {
        self.include_empty_row_break_source(id)
            .and_then(|id| self.get(id)?.authored.include_empty_row_break)
            .unwrap_or(false)
    }

    pub fn stop_at_final_line_break_source(&self, id: ModeId) -> Option<ModeId> {
        self.chain(id).find(|&id| {
            self.get(id)
                .is_some_and(|mode| mode.authored.stop_at_final_line_break.is_some())
        })
    }

    pub fn stop_at_final_line_break(&self, id: ModeId) -> bool {
        self.stop_at_final_line_break_source(id)
            .and_then(|id| self.get(id)?.authored.stop_at_final_line_break)
            .unwrap_or(false)
    }

    /// Identity generations differ between compilations; execution structure does not.
    pub(crate) fn same_structure(&self, other: &Self) -> bool {
        self.modes.len() == other.modes.len()
            && self.modes.iter().zip(&other.modes).all(|(a, b)| {
                a.name == b.name
                    && a.unbound_keys == b.unbound_keys
                    && a.display_name == b.display_name
                    && a.authored.use_bindings == b.authored.use_bindings
                    && a.authored.motions == b.authored.motions
                    && a.authored.selection_extent == b.authored.selection_extent
                    && a.authored.include_empty_row_break == b.authored.include_empty_row_break
                    && a.authored.stop_at_final_line_break == b.authored.stop_at_final_line_break
                    && a.authored.after_each == b.authored.after_each
                    && a.authored.leave_on_failure == b.authored.leave_on_failure
                    && a.authored.insert_exit_previous == b.authored.insert_exit_previous
                    && a.authored.collapse_on_prompt_cancel == b.authored.collapse_on_prompt_cancel
                    && a.authored.escape_runs_after_count == b.authored.escape_runs_after_count
                    && a.parent.map(|id| id.index) == b.parent.map(|id| id.index)
            })
            && self.roles.len() == other.roles.len()
            && self
                .roles
                .iter()
                .zip(&other.roles)
                .all(|((ak, a), (bk, b))| {
                    ak == bk
                        && a.len() == b.len()
                        && a.iter()
                            .zip(b)
                            .all(|((ar, a), (br, b))| ar == br && a.index == b.index)
                })
    }

    /// Compile only after preset and user declarations have been layered.
    /// A binding table implicitly declares its mode, including an empty table.
    /// Entry targets alone do not make a misspelt mode valid (decision 22).
    ///
    /// Every mistake is reported, joined by `; `, so the report does not
    /// depend on the order of lines in a file: first each table's own name
    /// and properties, table by table in name order, then the checks below
    /// one by one, each in the order of table or buffer-type names. At most
    /// `MAX_REPORTED_MISTAKES` are spelled out. The table count is the one
    /// limit that stops at once.
    pub fn compile(
        declarations: &Definitions,
        binding_modes: &[&str],
        entered_modes: &[&str],
        buffer_types: &BufferTypes,
        required_buffer_types: &[&str],
    ) -> Result<Self, String> {
        if declarations.len() > MAX_MODES || binding_modes.len() > MAX_MODES {
            return Err(format!("at most {MAX_MODES} tables"));
        }
        let mut errors = Vec::new();
        let mut definitions = declarations.clone();
        for &name in binding_modes {
            definitions.entry(name.to_owned()).or_default();
            if definitions.len() > MAX_MODES {
                return Err(format!("at most {MAX_MODES} tables"));
            }
        }
        let mut graph = Self {
            generation: NEXT_GRAPH
                .fetch_update(
                    std::sync::atomic::Ordering::Relaxed,
                    std::sync::atomic::Ordering::Relaxed,
                    |n| n.checked_add(1),
                )
                .expect("mode graph identity exhausted"),
            ..Self::default()
        };
        for (name, properties) in &definitions {
            if let Err(reason) = valid_name(name) {
                errors.push(reason);
            }
            if properties
                .display_name
                .as_ref()
                .is_some_and(|name| !readable_label(name))
            {
                errors.push(format!(
                    "{} must be {READABLE_LABEL}",
                    super::table_section::property_path(name, "display-name")
                ));
            }
            let after_each = properties
                .after_each
                .as_ref()
                .filter(|v| !v.is_null())
                .map(|value| {
                    let steps: Vec<super::step::StepDef> = serde_yaml::from_value(value.clone())
                        .map_err(|e| {
                            format!(
                                "{}: {e}",
                                super::table_section::property_path(name, "after-each")
                            )
                        })?;
                    let program = super::step::compile(&steps, 0, false)?;
                    program.validate_structure().map_err(str::to_owned)?;
                    Ok::<_, String>(program)
                })
                .transpose()
                .unwrap_or_else(|reason| {
                    errors.push(reason);
                    None
                });
            let id = ModeId {
                graph: graph.generation,
                index: graph.modes.len(),
            };
            graph.names.insert(name.clone(), id);
            graph.modes.push(BindingMode {
                name: name.clone(),
                parent: None,
                binding_tables: Vec::new(),
                unbound_keys: properties.unbound_keys.unwrap_or_default(),
                after_each,
                authored: properties.clone(),
                display_name: properties.display_name.clone(),
            });
        }
        for (name, properties) in &definitions {
            let id = graph.names[name];
            if let Some(parent) = &properties.inherits {
                match graph.id(parent) {
                    Some(parent_id) => graph.modes[id.index].parent = Some(parent_id),
                    None => errors.push(format!(
                        "{} names {}",
                        super::table_section::property_path(name, "inherits"),
                        missing_table(parent)
                    )),
                }
            }
        }
        // Imports expand only their direct table, never their parents,
        // properties or further imports.
        let mut imports_resolve = true;
        for (name, properties) in &definitions {
            let imports = properties.use_bindings.as_deref().unwrap_or_default();
            if imports.len() > MAX_BINDING_IMPORTS {
                imports_resolve = false;
                errors.push(format!(
                    "{} exceeds {MAX_BINDING_IMPORTS} tables",
                    super::table_section::property_path(name, "use-bindings")
                ));
                continue;
            }
            for imported in imports {
                if graph.id(imported).is_none() {
                    imports_resolve = false;
                    errors.push(format!(
                        "{} names {}",
                        super::table_section::property_path(name, "use-bindings"),
                        missing_table(imported)
                    ));
                }
            }
        }
        // A walk up from a table ends within as many steps as there are
        // tables: at a root, or on a table it has passed. Tables are indexed
        // in name order. A cycle is reported once, from its first table. A
        // chain too deep is reported once per root, from the first table by
        // name that no other table inherits.
        let count = graph.modes.len();
        let parents: BTreeSet<usize> = graph
            .modes
            .iter()
            .filter_map(|mode| mode.parent.map(|parent| parent.index))
            .collect();
        let mut tree = true;
        let mut deep_roots = BTreeSet::new();
        for start in 0..count {
            let mut passed = vec![false; count];
            let mut path = Vec::new();
            let mut next = Some(start);
            let mut root = None;
            while let Some(index) = next {
                if passed[index] {
                    tree = false;
                    // Back at the start: the path is the cycle.
                    if index == start && path.iter().all(|&on| on >= start) {
                        errors.push(format!(
                            "inheritance cycle from table {:?} through {:?}",
                            graph.modes[start].name,
                            graph.modes[path.get(1).copied().unwrap_or(start)].name
                        ));
                    }
                    break;
                }
                passed[index] = true;
                path.push(index);
                next = graph.modes[index].parent.map(|parent| parent.index);
                if next.is_none() {
                    root = Some(index);
                }
            }
            if let Some(root) = root
                && path.len() > MAX_INHERITANCE_DEPTH
            {
                tree = false;
                if !parents.contains(&start) && deep_roots.insert(root) {
                    errors.push(format!(
                        "table {:?} exceeds inheritance depth {MAX_INHERITANCE_DEPTH}",
                        graph.modes[start].name
                    ));
                }
            }
        }

        // The binding order of each table needs a tree whose imports all
        // resolve: precompute it once.
        if tree && imports_resolve {
            let orders: Vec<_> = graph
                .modes()
                .map(|(mode, _)| {
                    let mut seen = BTreeSet::new();
                    let mut order = Vec::new();
                    for ancestor in graph.chain(mode) {
                        if seen.insert(ancestor) {
                            order.push(ancestor);
                        }
                        for name in graph
                            .get(ancestor)
                            .unwrap()
                            .authored
                            .use_bindings
                            .as_deref()
                            .unwrap_or_default()
                        {
                            let imported = graph.id(name).expect("validated import");
                            if seen.insert(imported) {
                                order.push(imported);
                            }
                        }
                    }
                    order
                })
                .collect();
            for (mode, order) in graph.modes.iter_mut().zip(orders) {
                mode.binding_tables = order;
            }
            for (id, mode) in graph.modes() {
                if !matches!(mode.name(), "list" | "session-manager")
                    && graph.binding_chain(id).any(|ancestor| {
                        matches!(
                            graph.get(ancestor).unwrap().name(),
                            "list" | "session-manager"
                        )
                    })
                {
                    errors.push(format!(
                        "table {:?} cannot inherit the tables of overlay lists",
                        mode.name()
                    ));
                }
            }
        }
        for &name in entered_modes {
            if graph.id(name).is_none() {
                errors.push(format!("entered mode {name:?} has no table"));
            }
        }
        for &name in required_buffer_types {
            if !buffer_types.contains_key(name) {
                errors.push(format!("buffer-types.{name} requires a starting mode"));
            }
        }
        // A buffer type that would take its Normal role from a broken
        // `default` is not blamed for it as well.
        let mut default_normal_broken = false;
        let default = match buffer_types.get(DEFAULT_ROLES) {
            None => BTreeMap::new(),
            Some(RoleNames::Explicit(roles)) => roles.clone(),
            Some(RoleNames::Normal(_)) => {
                errors.push(format!("buffer-types.{DEFAULT_ROLES}: {DEFAULT_SHAPE}"));
                default_normal_broken = true;
                BTreeMap::new()
            }
        };
        // A role of `default` that names no usable table is reported here
        // and given to no buffer type.
        let mut usable_default = BTreeMap::new();
        for (role, name) in &default {
            let Some(name) = name else {
                usable_default.insert(*role, None);
                continue;
            };
            let broken =
                graph.id(name).is_none() || matches!(name.as_str(), "list" | "session-manager");
            if broken && *role == EditingRole::Normal {
                default_normal_broken = true;
            }
            if graph.id(name).is_none() {
                errors.push(format!(
                    "buffer-types.{DEFAULT_ROLES}.{} names {}",
                    role.name(),
                    missing_table(name)
                ));
            } else if matches!(name.as_str(), "list" | "session-manager") {
                errors.push(format!(
                    "buffer-types.{DEFAULT_ROLES}.{} cannot use the overlay list table {name:?}",
                    role.name()
                ));
            } else {
                usable_default.insert(*role, Some(name.clone()));
            }
        }
        let default = usable_default;
        'kinds: for (kind, names) in buffer_types {
            if kind == DEFAULT_ROLES {
                continue;
            }
            if !required_buffer_types.contains(&kind.as_str()) {
                errors.push(format!("unknown buffer type {kind:?}"));
                continue;
            }
            let writes_normal = matches!(names, RoleNames::Normal(_))
                || matches!(names, RoleNames::Explicit(roles) if roles.contains_key(&EditingRole::Normal));
            // Each role's table, and whether it comes from `default`.
            let names: BTreeMap<EditingRole, (String, bool)> = match names {
                RoleNames::Normal(name) => {
                    let mut roles = BTreeMap::from([(EditingRole::Normal, (name.clone(), false))]);
                    for role in [
                        EditingRole::Select,
                        EditingRole::Insert,
                        EditingRole::Replace,
                    ] {
                        let shared = format!("text-{}", role.name());
                        if graph.id(&shared).is_some() {
                            roles.insert(role, (shared, false));
                        }
                    }
                    roles
                }
                RoleNames::Explicit(roles) => EditingRole::ALL
                    .into_iter()
                    .filter_map(|role| match roles.get(&role) {
                        Some(name) => name.clone().map(|name| (role, (name, false))),
                        None => default
                            .get(&role)
                            .cloned()
                            .flatten()
                            .map(|name| (role, (name, true))),
                    })
                    .collect(),
            };
            if !names.contains_key(&EditingRole::Normal) {
                if default_normal_broken && !writes_normal {
                    continue;
                }
                errors.push(format!(
                    "buffer-types.{kind} requires a normal starting role"
                ));
                continue;
            }
            let mut roles = BTreeMap::new();
            let mut sources = BTreeMap::new();
            let mut complete = true;
            for (role, (name, from_default)) in names {
                let Some(id) = graph.id(&name) else {
                    errors.push(format!(
                        "buffer-types.{kind}.{} names {}",
                        role.name(),
                        missing_table(&name)
                    ));
                    complete = false;
                    continue;
                };
                if matches!(name.as_str(), "list" | "session-manager") {
                    errors.push(format!(
                        "buffer-types.{kind} cannot use the overlay list table {name:?}"
                    ));
                    continue 'kinds;
                }
                if let Some((&other, _)) = roles.iter().find(|(_, prior)| **prior == id) {
                    // Named by `default` when it gives one of the two.
                    let given = if from_default {
                        Some((role, other))
                    } else if sources.get(&other) == Some(&true) {
                        Some((other, role))
                    } else {
                        None
                    };
                    errors.push(match given {
                        Some((given, other)) => format!(
                            "buffer-types.{DEFAULT_ROLES}.{} gives buffer type {kind:?} table {name:?}, which it has for {} too",
                            given.name(),
                            other.name()
                        ),
                        None => format!(
                            "buffer-types.{kind} assigns table {name:?} to multiple editing roles"
                        ),
                    });
                    continue 'kinds;
                }
                roles.insert(role, id);
                sources.insert(role, from_default);
            }
            if complete {
                graph.roles.insert(kind.clone(), roles);
            }
        }
        if errors.is_empty() {
            return Ok(graph);
        }
        let mut said = BTreeSet::new();
        errors.retain(|error| said.insert(error.clone()));
        let more = errors.len().saturating_sub(MAX_REPORTED_MISTAKES);
        errors.truncate(MAX_REPORTED_MISTAKES);
        let mut report = errors.join("; ");
        if more > 0 {
            report.push_str(&format!(
                "; and {more} more mistake{}",
                if more == 1 { "" } else { "s" }
            ));
        }
        Err(report)
    }

    pub fn property_is_configured(&self, mode: &str, property: &str) -> bool {
        self.configuration_properties
            .get(mode)
            .is_some_and(|properties| properties.contains_key(property))
    }

    pub fn property_source(
        &self,
        mode: &str,
        property: &str,
    ) -> Option<&crate::config::KeySourceLocation> {
        self.configuration_properties
            .get(mode)?
            .get(property)?
            .as_ref()
    }

    pub fn id(&self, name: &str) -> Option<ModeId> {
        self.names.get(name).copied()
    }
    /// IDs belong to the immutable graph that issued them. A reload must
    /// resolve retained names against the replacement graph, never reuse IDs.
    pub fn get(&self, id: ModeId) -> Option<&BindingMode> {
        (id.graph == self.generation)
            .then(|| self.modes.get(id.index))
            .flatten()
    }
    pub fn starting_mode(&self, buffer_type: &str) -> Option<ModeId> {
        self.role_mode(buffer_type, EditingRole::Normal)
    }
    pub fn role_mode(&self, buffer_type: &str, role: EditingRole) -> Option<ModeId> {
        self.roles.get(buffer_type)?.get(&role).copied()
    }
    /// Role names take precedence over direct named submode entry.
    pub fn entry_mode(&self, buffer_type: &str, argument: &str) -> Option<ModeId> {
        if let Some(role) = EditingRole::named(argument) {
            self.role_mode(buffer_type, role)
        } else {
            self.id(argument)
        }
    }
    /// Stage 4 compatibility semantics. Lookup still uses only the named chain.
    pub fn editing_role(&self, buffer_type: &str, mode: ModeId) -> Option<EditingRole> {
        self.get(mode)?;
        let roles = self.roles.get(buffer_type)?;
        for ancestor in self.chain(mode) {
            if let Some((&role, _)) = roles.iter().find(|(_, id)| **id == ancestor) {
                return Some(role);
            }
        }
        Some(EditingRole::Normal)
    }
    pub fn modes(&self) -> impl Iterator<Item = (ModeId, &BindingMode)> {
        self.modes.iter().enumerate().map(|(index, mode)| {
            (
                ModeId {
                    graph: self.generation,
                    index,
                },
                mode,
            )
        })
    }
    /// The only binding search order: own table followed by each parent.
    /// The originating mode's unbound policy applies after this chain ends.
    /// Binding lookup order; imports contribute only the referenced table.
    /// Property inheritance continues to use `chain`.
    pub fn binding_chain(&self, mode: ModeId) -> impl Iterator<Item = ModeId> + '_ {
        self.get(mode)
            .into_iter()
            .flat_map(|mode| mode.binding_tables.iter().copied())
    }

    pub(crate) fn has_binding_imports(&self) -> bool {
        self.modes.iter().any(|mode| {
            mode.authored
                .use_bindings
                .as_ref()
                .is_some_and(|imports| !imports.is_empty())
        })
    }

    pub fn chain(&self, mode: ModeId) -> impl Iterator<Item = ModeId> + '_ {
        std::iter::successors(self.get(mode).map(|_| mode), |id| {
            self.get(*id).and_then(BindingMode::parent)
        })
    }
}

/// What a mode property or a buffer type names that is no table a mode can
/// use: a control table, which holds the keys of a prompt, menu or other
/// control and is read by that control alone, or a missing one.
fn missing_table(name: &str) -> String {
    if super::ui::TableId::from_name(name).is_some() {
        format!("control table {name:?}, which only its control reads; a mode cannot use it")
    } else {
        format!("missing table {name:?}")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn imports_are_bounded_direct_and_preserve_parent_expansion() {
        let compile = |source: &str| {
            let declarations = serde_yaml::from_str(source).unwrap();
            super::ModeGraph::compile(&declarations, &[], &[], &Default::default(), &[])
        };
        let graph = compile(
            "a: {inherits: b, use-bindings: [b]}\nb: {use-bindings: [c]}\nc: {use-bindings: [a]}",
        )
        .unwrap();
        let names = |mode: &str| {
            graph
                .binding_chain(graph.id(mode).unwrap())
                .map(|id| graph.get(id).unwrap().name())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("a"), ["a", "b", "c"]);
        assert_eq!(names("c"), ["c", "a"]);
        assert!(compile("a: {use-bindings: [missing]}").is_err());
        let imports = vec!["a"; super::MAX_BINDING_IMPORTS + 1].join(", ");
        assert!(compile(&format!("a: {{use-bindings: [{imports}]}}")).is_err());
        assert!(compile("a: {use-bindings: [list]}\nlist: {}").is_err());
        let changed = compile("a: {}\nb: {use-bindings: [a]}").unwrap();
        let plain = compile("a: {}\nb: {}").unwrap();
        assert!(!changed.same_structure(&plain));
    }

    #[test]
    fn display_names_are_bounded_and_default_to_the_mode_identity() {
        let compile = |source: &str| {
            let declarations = serde_yaml::from_str(source).unwrap();
            super::ModeGraph::compile(&declarations, &[], &[], &Default::default(), &[])
        };
        let graph = compile("parent: {display-name: Parent}\nchild: {inherits: parent}").unwrap();
        assert_eq!(
            graph
                .get(graph.id("parent").unwrap())
                .unwrap()
                .display_name(),
            "Parent"
        );
        assert_eq!(
            graph
                .get(graph.id("child").unwrap())
                .unwrap()
                .display_name(),
            "child"
        );
        for name in [
            String::new(),
            "x".repeat(65),
            "bad\nlabel".into(),
            "  ".into(),
            "\u{200b}".into(),
            "NOR\u{202e}MAL".into(),
            "A\u{2028}B".into(),
            "\u{301}".into(),
            "\u{3164}".into(),
            "A\u{2800}B".into(),
            "\u{115F}x".into(),
            "x\u{1160}".into(),
            "\u{FFA0}".into(),
            // Tags outside an emoji tag sequence.
            "A\u{E0067}\u{E007F}".into(),
            "\u{1F3F4}\u{E0067}\u{E0062}".into(),
            "\u{1F3F4}\u{E007F}".into(),
            "x\u{E0067}".into(),
        ] {
            let source = format!(
                "mode: {{display-name: {}}}",
                serde_json::to_string(&name).unwrap()
            );
            assert!(compile(&source).unwrap_err().contains("display-name"));
        }
        // An emoji tag sequence, the flag of Scotland, and an emoji joined by
        // a zero-width joiner, are names people read.
        for name in [
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F} SCO",
            "\u{1F468}\u{200D}\u{1F469}",
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
        ] {
            assert!(super::readable_label(name), "{name:?}");
        }
    }

    use super::*;
    fn compile(
        modes: &str,
        bindings: &[&str],
        entered: &[&str],
        starts: &str,
    ) -> Result<ModeGraph, String> {
        ModeGraph::compile(
            &serde_yaml::from_str(modes).unwrap(),
            bindings,
            entered,
            &serde_yaml::from_str(starts).unwrap(),
            &["text", "terminal"],
        )
    }
    #[test]
    fn every_mistake_is_reported_once_check_by_check_in_name_order() {
        let error = compile(
            "b: {inherits: a}\na: {inherits: c}\nc: {inherits: b}\nself: {inherits: self}\nz: {inherits: gone, use-bindings: [lost]}\nbad name: {}\ntext-normal: {}",
            &["bad name"],
            &["nowhere"],
            "default: {insert: missing}\ntext: text-normal\nterminal: absent\nmystery: text-normal",
        )
        .unwrap_err();
        let parts: Vec<&str> = error.split("; ").collect();
        assert_eq!(parts.len(), 9, "{error}");
        // Declared and bound, and said once.
        assert!(
            parts[0].starts_with("invalid table name \"bad name\""),
            "{error}"
        );
        assert_eq!(
            parts[1..],
            [
                "key-tables.z.inherits names missing table \"gone\"",
                "key-tables.z.use-bindings names missing table \"lost\"",
                "inheritance cycle from table \"a\" through \"c\"",
                "inheritance cycle from table \"self\" through \"self\"",
                "entered mode \"nowhere\" has no table",
                "buffer-types.default.insert names missing table \"missing\"",
                "unknown buffer type \"mystery\"",
                "buffer-types.terminal.normal names missing table \"absent\"",
            ],
            "{error}"
        );
    }

    #[test]
    fn a_chain_too_deep_is_reported_once_from_its_first_leaf() {
        let modes = (0..=MAX_INHERITANCE_DEPTH)
            .map(|n| format!("t{n:03}: {{inherits: t{:03}}}", n + 1))
            .chain([format!("t{:03}: {{}}", MAX_INHERITANCE_DEPTH + 1)])
            .collect::<Vec<_>>()
            .join("\n");
        // A second leaf under the same chain is the same mistake.
        let modes = format!("{modes}\nt999: {{inherits: t001}}");
        let error = compile(&modes, &[], &[], "{}").unwrap_err();
        let depth = error
            .split("; ")
            .filter(|part| part.contains("inheritance depth"))
            .collect::<Vec<_>>();
        assert_eq!(
            depth,
            [format!(
                "table \"t000\" exceeds inheritance depth {MAX_INHERITANCE_DEPTH}"
            )],
            "{error}"
        );
    }

    #[test]
    fn a_cycle_longer_than_the_depth_limit_is_a_cycle() {
        let count = MAX_INHERITANCE_DEPTH + 1;
        let modes = (0..count)
            .map(|n| format!("t{n:03}: {{inherits: t{:03}}}", (n + 1) % count))
            .chain([
                "text-normal: {}".to_owned(),
                "terminal-normal: {}".to_owned(),
            ])
            .collect::<Vec<_>>()
            .join("\n");
        let error = compile(
            &modes,
            &[],
            &[],
            "text: text-normal\nterminal: terminal-normal",
        )
        .unwrap_err();
        assert_eq!(
            error,
            "inheritance cycle from table \"t000\" through \"t001\""
        );
        // A table that leads into a cycle is not on it.
        let error = compile(
            "a: {inherits: b}\nb: {inherits: c}\nc: {inherits: b}\ntext-normal: {}\nterminal-normal: {}",
            &[],
            &[],
            "text: text-normal\nterminal: terminal-normal",
        )
        .unwrap_err();
        assert_eq!(error, "inheritance cycle from table \"b\" through \"c\"");
    }

    #[test]
    fn a_broken_normal_role_in_default_is_reported_once() {
        for default in ["{normal: missing}", "{normal: list}", "text-normal"] {
            let error = compile(
                "text-normal: {}\nlist: {}",
                &[],
                &[],
                &format!("default: {default}\ntext: {{}}\nterminal: {{}}"),
            )
            .unwrap_err();
            assert!(!error.contains("; "), "{default}: {error}");
            assert!(
                error.starts_with("buffer-types.default"),
                "{default}: {error}"
            );
        }
        // A buffer type that writes its own Normal role as null is its own
        // mistake.
        let error = compile(
            "text-normal: {}",
            &[],
            &[],
            "default: {normal: missing}\ntext: {normal: null}\nterminal: {}",
        )
        .unwrap_err();
        assert_eq!(
            error,
            "buffer-types.default.normal names missing table \"missing\"; buffer-types.text requires a normal starting role"
        );
    }

    #[test]
    fn at_most_so_many_mistakes_are_spelled_out() {
        let modes = (0..MAX_REPORTED_MISTAKES + 3)
            .map(|n| format!("t{n:03}: {{inherits: gone}}"))
            .chain([
                "text-normal: {}".to_owned(),
                "terminal-normal: {}".to_owned(),
            ])
            .collect::<Vec<_>>()
            .join("\n");
        let error = compile(
            &modes,
            &[],
            &[],
            "text: text-normal\nterminal: terminal-normal",
        )
        .unwrap_err();
        let parts: Vec<&str> = error.split("; ").collect();
        assert_eq!(parts.len(), MAX_REPORTED_MISTAKES + 1, "{error}");
        assert_eq!(
            parts[0],
            "key-tables.t000.inherits names missing table \"gone\""
        );
        assert_eq!(parts[MAX_REPORTED_MISTAKES], "and 3 more mistakes");
    }

    #[test]
    fn explicit_and_implicit_modes_have_one_chain_and_own_unbound_policy() {
        let graph = compile("common: {unbound-keys: pass-to-buffer}\ntext-normal: {inherits: common}\ntext-select: {inherits: text-normal}\ntext-insert: {unbound-keys: pass-to-buffer}\ntext-replace: {unbound-keys: overwrite}",
            &["common", "terminal-normal"], &["text-select"], "text: text-normal\nterminal: terminal-normal").unwrap();
        assert_eq!(
            graph
                .chain(graph.id("text-select").unwrap())
                .map(|id| graph.get(id).unwrap().name())
                .collect::<Vec<_>>(),
            ["text-select", "text-normal", "common"]
        );
        assert_eq!(
            graph
                .get(graph.id("text-select").unwrap())
                .unwrap()
                .unbound_keys(),
            UnboundKeys::Report
        );
        assert_eq!(
            graph
                .get(graph.id("text-insert").unwrap())
                .unwrap()
                .unbound_keys(),
            UnboundKeys::PassToBuffer
        );
        assert_eq!(
            graph
                .get(graph.id("text-replace").unwrap())
                .unwrap()
                .unbound_keys(),
            UnboundKeys::Overwrite
        );
        assert_eq!(graph.starting_mode("text"), graph.id("text-normal"));
        assert_eq!(graph.starting_mode("terminal"), graph.id("terminal-normal"));
        // The shorthand takes the text buffer type's tables for the roles
        // it does not name.
        assert_eq!(
            graph.role_mode("text", EditingRole::Select),
            graph.id("text-select")
        );
        assert_eq!(
            graph.role_mode("terminal", EditingRole::Insert),
            graph.id("text-insert")
        );
    }
    #[test]
    fn missing_parents_starts_and_entered_only_typos_are_rejected() {
        for (modes, entered, starts, expected) in [
            (
                "normal: {inherits: typo}",
                vec![],
                "text: normal\nterminal: normal",
                "missing table",
            ),
            (
                "normal: {}",
                vec!["typo"],
                "text: normal\nterminal: normal",
                "has no table",
            ),
            (
                "normal: {}",
                vec![],
                "text: normal",
                "requires a starting mode",
            ),
            (
                "normal: {}",
                vec![],
                "text: typo\nterminal: normal",
                "missing table",
            ),
            (
                "normal: {}",
                vec![],
                "text: normal\nterminal: normal\nunknown: normal",
                "unknown buffer type",
            ),
        ] {
            assert!(
                compile(modes, &[], &entered, starts)
                    .unwrap_err()
                    .contains(expected)
            );
        }
    }
    #[test]
    fn cycles_and_graph_bounds_are_rejected() {
        for modes in [
            "normal: {inherits: normal}",
            "normal: {inherits: other}\nother: {inherits: normal}",
        ] {
            assert!(
                compile(modes, &[], &[], "text: normal\nterminal: normal")
                    .unwrap_err()
                    .contains("cycle")
            );
        }
        let names = (0..=MAX_MODES)
            .map(|n| format!("mode-{n}"))
            .collect::<Vec<_>>();
        assert!(
            compile(
                "{}",
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
                &[],
                "{}"
            )
            .unwrap_err()
            .contains("at most")
        );
        let chain = (0..MAX_INHERITANCE_DEPTH)
            .map(|n| format!("mode-{n}: {{inherits: mode-{}}}\n", n + 1))
            .collect::<String>();
        assert!(
            compile(
                &chain,
                &[&format!("mode-{MAX_INHERITANCE_DEPTH}")],
                &[],
                "{}"
            )
            .unwrap_err()
            .contains("depth")
        );
        assert!(
            compile("{}", &[&"a".repeat(MAX_NAME_BYTES + 1)], &[], "{}")
                .unwrap_err()
                .contains("invalid table name")
        );
    }
    #[test]
    fn mode_ids_cannot_cross_reload_graphs() {
        let original = compile(
            "normal: {}",
            &["zzz"],
            &[],
            "text: normal\nterminal: normal",
        )
        .unwrap();
        let changed = compile("aaa: {}", &[], &[], "text: aaa\nterminal: aaa").unwrap();
        for id in [original.id("normal").unwrap(), original.id("zzz").unwrap()] {
            assert!(changed.get(id).is_none());
            assert_eq!(changed.chain(id).count(), 0);
            assert!(original.clone().get(id).is_some());
        }
    }

    #[test]
    fn default_gives_the_roles_a_buffer_type_leaves_out() {
        const MODES: &str = "text-normal: {}\ntext-select: {}\ntext-insert: {}\ntext-replace: {}\nterminal-normal: {}\nterminal-insert: {}";
        let name = |graph: &ModeGraph, kind, role| {
            graph
                .role_mode(kind, role)
                .map(|id| graph.get(id).unwrap().name().to_owned())
        };
        let graph = compile(
            MODES,
            &[],
            &[],
            "default: {insert: text-insert, replace: text-replace}
text: {normal: text-normal, select: text-select}
terminal: {normal: terminal-normal, insert: terminal-insert, replace: null}",
        )
        .unwrap();
        assert_eq!(
            name(&graph, "text", EditingRole::Insert).as_deref(),
            Some("text-insert")
        );
        assert_eq!(
            name(&graph, "text", EditingRole::Replace).as_deref(),
            Some("text-replace")
        );
        // Its own Insert, no Replace, and no Select, which `default` lacks.
        assert_eq!(
            name(&graph, "terminal", EditingRole::Insert).as_deref(),
            Some("terminal-insert")
        );
        assert_eq!(name(&graph, "terminal", EditingRole::Replace), None);
        assert_eq!(name(&graph, "terminal", EditingRole::Select), None);
        // `default` is no buffer type.
        assert!(!graph.roles.contains_key(DEFAULT_ROLES));
        // The short form keeps its meaning: the modes of text, not `default`.
        let graph = compile(
            &format!("{MODES}\nmine-insert: {{}}"),
            &[],
            &[],
            "default: {insert: mine-insert}\ntext: text-normal\nterminal: {normal: terminal-normal}",
        )
        .unwrap();
        assert_eq!(
            name(&graph, "text", EditingRole::Insert).as_deref(),
            Some("text-insert")
        );
        assert_eq!(
            name(&graph, "terminal", EditingRole::Insert).as_deref(),
            Some("mine-insert")
        );
        // `default` may give Normal too.
        let graph = compile(
            MODES,
            &[],
            &[],
            "default: {normal: text-normal}\ntext: {}\nterminal: {}",
        )
        .unwrap();
        assert_eq!(
            name(&graph, "terminal", EditingRole::Normal).as_deref(),
            Some("text-normal")
        );
        for (starts, expected) in [
            (
                "default: text-insert\ntext: text-normal\nterminal: terminal-normal",
                "buffer-types.default: expected a mapping of roles to tables",
            ),
            (
                "default: {insert: missing}\ntext: text-normal\nterminal: terminal-normal",
                "buffer-types.default.insert names missing table \"missing\"",
            ),
            (
                "default: {insert: list}\ntext: text-normal\nterminal: terminal-normal",
                "buffer-types.default.insert cannot use the overlay list table \"list\"",
            ),
            (
                "default: {insert: text-insert}\ntext: text-normal\nterminal: {normal: terminal-normal, select: text-insert}",
                "buffer-types.default.insert gives buffer type \"terminal\" table \"text-insert\", which it has for select too",
            ),
        ] {
            let error = compile(MODES, &["list"], &[], starts).unwrap_err();
            assert!(error.starts_with(expected), "{starts}: {error}");
        }
    }

    #[test]
    fn no_buffer_type_is_called_default() {
        assert!(!crate::keymap::named::required_buffer_types().contains(&DEFAULT_ROLES));
        assert!(
            crate::keymap::BindingScope::ALL
                .iter()
                .all(|scope| scope.name() != DEFAULT_ROLES)
        );
    }

    #[test]
    fn buffer_roles_resolve_shared_entry_and_submode_semantics() {
        let graph = compile(
            "text-normal: {}\ntext-select: {}\ntext-insert: {}\ntext-replace: {}\nmarkdown-normal: {}\nmarkdown-select: {inherits: markdown-normal}\nsubmode: {inherits: markdown-select}\nother: {}",
            &[], &[], "text: text-normal\nterminal: {normal: markdown-normal, select: markdown-select, insert: text-insert}",
        ).unwrap();
        assert_eq!(
            graph.entry_mode("terminal", "select"),
            graph.id("markdown-select")
        );
        assert_eq!(graph.entry_mode("text", "select"), graph.id("text-select"));
        assert_eq!(graph.entry_mode("terminal", "replace"), None);
        assert_eq!(graph.entry_mode("terminal", "submode"), graph.id("submode"));
        assert_eq!(
            graph.editing_role("terminal", graph.id("submode").unwrap()),
            Some(EditingRole::Select)
        );
        assert_eq!(
            graph.editing_role("terminal", graph.id("other").unwrap()),
            Some(EditingRole::Normal)
        );
        assert!(
            compile(
                "normal: {}",
                &[],
                &[],
                "text: normal\nterminal: {normal: normal, insert: typo}"
            )
            .unwrap_err()
            .contains("missing table")
        );
        assert!(
            compile(
                "normal: {}",
                &[],
                &[],
                "text: normal\nterminal: {insert: normal}"
            )
            .unwrap_err()
            .contains("normal starting role")
        );
        assert!(
            compile(
                "normal: {}",
                &[],
                &[],
                "text: normal\nterminal: {normal: normal, insert: normal}"
            )
            .unwrap_err()
            .contains("multiple editing roles")
        );
        assert!(
            serde_yaml::from_str::<BufferTypes>("text: {normal: normal, typo: insert}").is_err()
        );
    }

    #[test]
    fn schema_rejects_unknown_properties_and_unbound_values() {
        for value in [
            "normal: {fallback: report}",
            "normal: {unbound-keys: insert}",
            "normal: {selecting-motions: true}",
            "normal: {inherits: [other]}",
        ] {
            assert!(serde_yaml::from_str::<Definitions>(value).is_err());
        }
    }
}
