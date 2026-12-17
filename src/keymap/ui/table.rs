// SPDX-License-Identifier: MPL-2.0
//! Control tables: entries, inheritance, and the per-owner candidate lists
//! keys are resolved against.
//!
//! See the module documentation of `keymap::ui` for the model. This file
//! holds the mechanics: how a spelling becomes an entry, how a table and its
//! parents are checked, and how an owner's entries are arranged into short
//! candidate lists per key code so that a lookup on the input path reads one
//! list in order.

use super::defaults::{self, Decl, TableId};
use super::{Action, Owner};
use crate::input::{KeyCode, KeyStroke, Modifiers};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The longest key sequence a control entry may have.
pub(crate) const MAX_SEQUENCE: usize = 4;
/// The most steps a control entry may run.
pub(crate) const MAX_STEPS: usize = 8;

/// Where an entry comes from. A person's entries are those of the
/// configuration and of a preset in `presets.d`, under `key-tables`;
/// built-in entries belong to the editor and exist under
/// `keys.preset: null` as well.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Origin {
    BuiltIn,
    Person,
}

/// A condition an entry may carry. The executor that reads the control's
/// keys says which conditions hold; the model knows nothing of the state
/// behind them.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Condition {
    /// Nothing is typed into the control: its query or line is empty, or it
    /// takes no text at the moment.
    InputEmpty,
    /// The editor runs in a persistent session.
    PersistentSession,
}

impl Condition {
    /// The spelling `when:` takes.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::InputEmpty => "input-empty",
            Self::PersistentSession => "persistent-session",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        [Self::InputEmpty, Self::PersistentSession]
            .into_iter()
            .find(|condition| condition.name() == name)
    }

    const fn bit(self) -> u8 {
        match self {
            Self::InputEmpty => 1,
            Self::PersistentSession => 2,
        }
    }
}

/// The conditions that hold for one lookup.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Conditions(u8);

impl Conditions {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(Condition::InputEmpty.bit() | Condition::PersistentSession.bit());

    #[must_use]
    pub const fn with(self, condition: Condition, holds: bool) -> Self {
        if holds {
            Self(self.0 | condition.bit())
        } else {
            Self(self.0 & !condition.bit())
        }
    }

    pub const fn holds(self, condition: Condition) -> bool {
        self.0 & condition.bit() != 0
    }
}

/// How one lookup treats conditional and variable entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct When {
    pub(crate) conditions: Conditions,
    /// Entries spelled with a variable apply. Off only for the hint labels
    /// shown where those entries do not apply.
    pub(crate) variables: bool,
}

impl When {
    pub(crate) const ALL: Self = Self {
        conditions: Conditions::ALL,
        variables: true,
    };
    pub(crate) const WITHOUT_VARIABLES: Self = Self {
        conditions: Conditions::ALL,
        variables: false,
    };
    pub(crate) const fn conditions(conditions: Conditions) -> Self {
        Self {
            conditions,
            variables: true,
        }
    }
}

/// The keys of the variables entries are spelled with, as the
/// configuration has them in effect.
pub(crate) type VariableKeys = HashMap<Arc<str>, Box<[KeyStroke]>>;

/// One key of an entry: exact (those modifiers and no others) or `Any-` (the
/// written modifiers are required, any others are ignored). `key` is a
/// control key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct KeyMatch {
    pub(crate) key: KeyStroke,
    pub(crate) any: bool,
}

impl KeyMatch {
    pub(crate) fn parse(spelling: &str) -> Result<Self, String> {
        let (any, rest) = match spelling.strip_prefix("Any-") {
            Some(rest) => (true, rest),
            None => (false, spelling),
        };
        Ok(Self {
            key: control_key(KeyStroke::parse(rest)?),
            any,
        })
    }

    pub(crate) fn exact(key: KeyStroke) -> Self {
        Self {
            key: control_key(key),
            any: false,
        }
    }

    pub(crate) fn matches(&self, key: KeyStroke) -> bool {
        if self.any {
            self.key.code == key.code && key.modifiers.contains(self.key.modifiers)
        } else {
            self.key == key
        }
    }

    /// Exact first, then `Any-` with more required modifiers first.
    pub(crate) fn rank(&self) -> u32 {
        if self.any {
            1 + 6 - self.key.modifiers.bits().count_ones()
        } else {
            0
        }
    }

    /// Whether some key matches both.
    fn overlaps(&self, other: &Self) -> bool {
        self.key.code == other.key.code
            && match (self.any, other.any) {
                (false, false) => self.key == other.key,
                (false, true) => self.key.modifiers.contains(other.key.modifiers),
                (true, false) => other.key.modifiers.contains(self.key.modifiers),
                (true, true) => true,
            }
    }

    /// Whether some key matches both at the same rank.
    fn ties(&self, other: &Self) -> bool {
        self.key.code == other.key.code
            && self.any == other.any
            && if self.any {
                self.rank() == other.rank()
            } else {
                self.key == other.key
            }
    }
}

/// One literal entry, `KEYS -> STEPS`: every key written as a key. `key` and
/// `any` are its first key; `rest` the keys after it.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// The authored spelling, `Any-` and variables included.
    pub(crate) spelling: Arc<str>,
    pub(crate) key: KeyStroke,
    pub(crate) any: bool,
    pub(crate) rest: Box<[KeyMatch]>,
    /// The first step. `None` is `null`: it matches and stops the search.
    pub(crate) action: Option<Action>,
    /// The steps after the first.
    pub(crate) then: Box<[Action]>,
    pub(crate) condition: Option<Condition>,
    /// For a person's entry, its place in the person's entries, which is
    /// what a report names.
    pub(crate) source: Option<usize>,
}

/// An entry spelled with one variable alone, such as `Leader: cancel`. Its
/// keys are the variable's, supplied when an owner's candidates are built.
/// The first table in an owner's chain that declares the variable decides
/// it, a person's declaration before the built-in one of the same table;
/// `action` `None` drops the variable's entry there, and the key is left to
/// the literal entries. See "Variables" in `keymap::ui`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct VariableEntry {
    pub(crate) variable: Arc<str>,
    pub(crate) action: Option<Action>,
    pub(crate) then: Box<[Action]>,
    pub(crate) condition: Option<Condition>,
    /// As for `Entry`.
    pub(crate) source: Option<usize>,
}

impl VariableEntry {
    fn steps(&self) -> impl Iterator<Item = Action> + '_ {
        self.action.into_iter().chain(self.then.iter().copied())
    }

    fn origin(&self) -> Origin {
        if self.source.is_some() {
            Origin::Person
        } else {
            Origin::BuiltIn
        }
    }
}

/// What a declaration parses to.
pub(crate) enum Parsed {
    Literal(Entry),
    Variable(VariableEntry),
}

/// Whether `word` names a variable rather than a key: a word that is no key
/// and is spelled as a variable's name is.
fn names_variable(word: &str) -> bool {
    word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && word.chars().all(|c| c.is_ascii_alphanumeric())
        && KeyStroke::parse(word).is_err()
}

/// An entry from its spelling and steps. A spelling that is one variable's
/// name is a variable entry. Other words are keys, each exact or `Any-`;
/// `variables` expands a variable among them into its keys, which are
/// exact. Without `variables` (the built-in tables) a variable may only
/// stand alone.
pub(crate) fn entry(
    spelling: &str,
    steps: (Option<Action>, &[Action]),
    condition: Option<Condition>,
    source: Option<usize>,
    variables: Option<&super::super::variables::Variables>,
) -> Result<Parsed, String> {
    let (action, then) = steps;
    if action.is_none() && !then.is_empty() {
        return Err("null runs no steps".into());
    }
    if 1 + then.len() > MAX_STEPS {
        return Err(format!("an entry runs at most {MAX_STEPS} steps"));
    }
    let words = spelling.split_whitespace().collect::<Vec<_>>();
    if let [word] = words.as_slice()
        && names_variable(word)
    {
        if let Some(variables) = variables
            && variables.get(word).is_none()
        {
            return Err(format!("unknown key or variable {word:?}"));
        }
        return Ok(Parsed::Variable(VariableEntry {
            variable: Arc::from(*word),
            action,
            then: then.into(),
            condition,
            source,
        }));
    }
    let mut keys = Vec::new();
    for word in &words {
        if let Some(rest) = word.strip_prefix("Any-")
            && names_variable(rest)
        {
            return Err(format!("{rest} is a variable, which takes no Any-"));
        }
        if names_variable(word) {
            let variables = variables.ok_or("a variable stands alone in a built-in entry")?;
            let variable = variables
                .get(word)
                .ok_or_else(|| format!("unknown key or variable {word:?}"))?;
            keys.extend(
                variable
                    .keys
                    .as_slice()
                    .iter()
                    .map(|key| KeyMatch::exact(*key)),
            );
        } else {
            keys.push(KeyMatch::parse(word)?);
        }
    }
    if keys.is_empty() {
        return Err("an entry needs a key".into());
    }
    if keys.len() > MAX_SEQUENCE {
        return Err(if words.len() > MAX_SEQUENCE {
            format!("a sequence has at most {MAX_SEQUENCE} keys")
        } else {
            format!("a sequence has at most {MAX_SEQUENCE} keys, variables expanded")
        });
    }
    let first = keys.remove(0);
    Ok(Parsed::Literal(Entry {
        spelling: Arc::from(spelling),
        key: first.key,
        any: first.any,
        rest: keys.into(),
        action,
        then: then.into(),
        condition,
        source,
    }))
}

fn parse(decl: &Decl) -> Result<Parsed, String> {
    entry(
        decl.spelling,
        (decl.action, decl.then),
        decl.when,
        None,
        None,
    )
}

impl Entry {
    /// The label of this entry: its spelling without `Any-`. A person reads
    /// `Esc`, not `Any-Esc`; the modifiers an entry ignores are not shown. A
    /// spelling with a variable is labelled with the keys it stands for.
    pub(crate) fn label(&self) -> String {
        if self.spelling.split_whitespace().any(names_variable) {
            return self
                .matches_in_order()
                .map(|key| key.key.label())
                .collect::<Vec<_>>()
                .join(" ");
        }
        self.spelling
            .split_whitespace()
            .map(|key| key.strip_prefix("Any-").unwrap_or(key))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn first(&self) -> KeyMatch {
        KeyMatch {
            key: self.key,
            any: self.any,
        }
    }

    /// Its keys in order.
    fn matches_in_order(&self) -> impl Iterator<Item = KeyMatch> + '_ {
        std::iter::once(self.first()).chain(self.rest.iter().copied())
    }

    /// Whether the entry is one key that matches `key`.
    pub(super) fn matches(&self, key: KeyStroke) -> bool {
        self.rest.is_empty() && self.first().matches(key)
    }

    /// The rank of the first key.
    pub(super) fn rank(&self) -> u32 {
        self.first().rank()
    }

    pub(crate) fn steps(&self) -> impl Iterator<Item = Action> + '_ {
        self.action.into_iter().chain(self.then.iter().copied())
    }

    fn origin(&self) -> Origin {
        if self.source.is_some() {
            Origin::Person
        } else {
            Origin::BuiltIn
        }
    }
}

/// A named table with its parents and its own entries.
#[derive(Clone, Debug)]
pub(crate) struct Table {
    pub(crate) name: &'static str,
    pub(crate) parents: &'static [TableId],
    pub(crate) entries: Vec<Entry>,
    pub(crate) variables: Vec<VariableEntry>,
    /// Per action, the spellings hints list, in order.
    pub(crate) hints: &'static [(Action, &'static [&'static str])],
}

/// `Shift-Tab` and `BackTab` are one key in control tables. Frontends report
/// Shift-Tab as `BackTab` with Shift, so every Tab with Shift and every
/// `BackTab` is read as `BackTab` with Shift.
pub(crate) fn fold_tab(mut key: KeyStroke) -> KeyStroke {
    if key.code == KeyCode::BackTab
        || (key.code == KeyCode::Tab && key.modifiers.contains(Modifiers::SHIFT))
    {
        key.code = KeyCode::BackTab;
        key.modifiers.insert(Modifiers::SHIFT);
    }
    key
}

/// The identity of a key in control tables: Shift ignored on characters, as
/// everywhere in bindings, and Shift-Tab folded into `BackTab`.
pub(crate) fn control_key(key: KeyStroke) -> KeyStroke {
    fold_tab(key.canonical_for_binding())
}

/// The built-in tables, parsed and validated once.
#[derive(Clone, Debug)]
pub(crate) struct Tables {
    tables: Vec<Table>,
}

/// The built-in keys of the variables the built-in tables are spelled
/// with, `Leader` on `Space` and `Window` on `Ctrl-w`, as the built-in
/// tables are checked.
fn space_leader() -> VariableKeys {
    leader_keys(KeyStroke::char(' '))
}

/// `Leader` on one key, and `Window` on its built-in `Ctrl-w`.
pub(crate) fn leader_keys(leader: KeyStroke) -> VariableKeys {
    HashMap::from([
        (
            Arc::from(super::super::variables::LEADER),
            Box::from([leader]) as Box<[KeyStroke]>,
        ),
        (
            Arc::from(super::super::variables::WINDOW),
            Box::from([KeyStroke::ctrl('w')]) as Box<[KeyStroke]>,
        ),
    ])
}

impl Tables {
    pub(crate) fn built_in() -> Result<Self, String> {
        for (index, declared) in defaults::TABLES.iter().enumerate() {
            if declared.id as usize != index {
                return Err(format!("{} is declared out of order", declared.id.name()));
            }
        }
        let tables = defaults::TABLES
            .iter()
            .map(|declared| {
                let mut table =
                    Table::declared(declared.id.name(), declared.parents, declared.entries)?;
                for (_, spellings) in declared.hints {
                    for spelling in *spellings {
                        KeyStroke::parse(spelling).map_err(|error| {
                            format!("{}: hint {spelling:?}: {error}", declared.id.name())
                        })?;
                    }
                }
                table.hints = declared.hints;
                Ok(table)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let tables = Self { tables };
        tables.check()?;
        Ok(tables)
    }

    /// Refuse a table with entries that tie, a table whose parents reach
    /// another table, or itself, by two paths, and an owner whose resolved
    /// entries break a rule of its control (see `Candidates::check`). No
    /// built-in table has such a diamond; depth-first search would put the
    /// shared table after the first path only, which nobody would guess from
    /// the declaration.
    pub(super) fn check(&self) -> Result<(), String> {
        self.check_with(&space_leader())
    }

    fn check_with(&self, keys: &VariableKeys) -> Result<(), String> {
        fn visit(
            tables: &Tables,
            root: TableId,
            id: TableId,
            seen: &mut Vec<TableId>,
        ) -> Result<(), String> {
            if seen.contains(&id) {
                return Err(format!(
                    "{} reaches {} by two paths",
                    root.name(),
                    id.name()
                ));
            }
            seen.push(id);
            for &parent in tables.table(id).parents {
                visit(tables, root, parent, seen)?;
            }
            Ok(())
        }
        for (index, table) in self.tables.iter().enumerate() {
            table.validate()?;
            let id = defaults::TABLES[index].id;
            visit(self, id, id, &mut Vec::new())?;
        }
        let person = PersonTables::default();
        for owner in Owner::ALL {
            Candidates::build(self, &person, owner, keys, &HashSet::new())
                .check(owner)
                .map_err(|failure| format!("{}: {failure}", owner.name()))?;
        }
        Ok(())
    }

    /// The same tables with one table's parents replaced, for tests of the
    /// inheritance checks.
    #[cfg(test)]
    pub(crate) fn with_parents(mut self, id: TableId, parents: &'static [TableId]) -> Self {
        self.tables[id as usize].parents = parents;
        self
    }

    /// The same tables with one table's entries replaced: the seam through
    /// which tests give a control sequences, steps and conditions that no
    /// built-in table has. The result is checked as the built-in tables are.
    #[cfg(test)]
    pub(crate) fn with_entries(
        self,
        id: TableId,
        entries: &'static [Decl],
    ) -> Result<Self, String> {
        let tables = self.with_entries_unchecked(id, entries)?;
        tables.check()?;
        Ok(tables)
    }

    /// `with_entries` without the checks of every owner, for tests of
    /// resolution itself.
    #[cfg(test)]
    pub(crate) fn with_entries_unchecked(
        mut self,
        id: TableId,
        entries: &'static [Decl],
    ) -> Result<Self, String> {
        let hints = self.table(id).hints;
        self.tables[id as usize] = Table::declared(id.name(), self.table(id).parents, entries)?;
        self.tables[id as usize].hints = hints;
        Ok(self)
    }

    /// The owner checks with `leader` as the key of `Leader`.
    #[cfg(test)]
    pub(crate) fn check_with_leader(&self, leader: KeyStroke) -> Result<(), String> {
        let person = PersonTables::default();
        for owner in Owner::ALL {
            Candidates::build(self, &person, owner, &leader_keys(leader), &HashSet::new())
                .check(owner)
                .map_err(|failure| format!("{}: {failure}", owner.name()))?;
        }
        Ok(())
    }

    pub(crate) fn table(&self, id: TableId) -> &Table {
        &self.tables[id as usize]
    }

    /// The tables searched for an owner: its own table, then each parent
    /// depth first in declaration order. `check` has refused any table that
    /// would appear twice.
    pub(crate) fn chain(&self, owner: Owner) -> Vec<TableId> {
        fn visit(tables: &Tables, id: TableId, chain: &mut Vec<TableId>) {
            if chain.contains(&id) {
                return;
            }
            chain.push(id);
            for &parent in tables.table(id).parents {
                visit(tables, parent, chain);
            }
        }
        let mut chain = Vec::new();
        visit(self, defaults::table_of(owner), &mut chain);
        chain
    }

    /// The tables searched from `id`: `id`, then each parent depth first.
    pub(crate) fn chain_from(&self, id: TableId) -> Vec<TableId> {
        fn visit(tables: &Tables, id: TableId, chain: &mut Vec<TableId>) {
            if chain.contains(&id) {
                return;
            }
            chain.push(id);
            for &parent in tables.table(id).parents {
                visit(tables, parent, chain);
            }
        }
        let mut chain = Vec::new();
        visit(self, id, &mut chain);
        chain
    }

    /// The names of the variables built-in entries are spelled with alone.
    pub(crate) fn variable_names(&self) -> impl Iterator<Item = &str> + '_ {
        let mut names = Vec::new();
        for table in &self.tables {
            for entry in &table.variables {
                if !names.contains(&&*entry.variable) {
                    names.push(&*entry.variable);
                }
            }
        }
        names.into_iter()
    }

    /// The owners whose chain holds `id`: those an entry of that table
    /// reaches.
    pub(crate) fn owners_of(&self, id: TableId) -> Vec<Owner> {
        Owner::ALL
            .into_iter()
            .filter(|&owner| self.chain(owner).contains(&id))
            .collect()
    }

    /// The `Leader` entry an owner takes from the built-in tables, for
    /// tests: the first table in its chain that declares one, or none when
    /// that declaration drops it.
    #[cfg(test)]
    pub(crate) fn leader(&self, owner: Owner) -> Option<LeaderEntry> {
        self.chain(owner)
            .into_iter()
            .find_map(|id| {
                self.table(id)
                    .variables
                    .iter()
                    .find(|entry| &*entry.variable == super::super::variables::LEADER)
                    .map(|entry| {
                        Some(LeaderEntry {
                            action: entry.action?,
                            condition: entry.condition,
                        })
                    })
            })
            .flatten()
    }

    /// The spellings hints list for an owner's action, from the first table
    /// in its chain that declares an order for it.
    pub(crate) fn hints(&self, owner: Owner, action: Action) -> Option<&'static [&'static str]> {
        self.chain(owner).into_iter().find_map(|id| {
            self.table(id)
                .hints
                .iter()
                .find(|(found, _)| *found == action)
                .map(|(_, spellings)| *spellings)
        })
    }

    /// The owner's built-in literal entries, for label derivation.
    pub(crate) fn resolver(&self, owner: Owner) -> Resolver<'_> {
        Resolver::over(
            owner,
            self.chain(owner)
                .into_iter()
                .map(|id| self.table(id))
                .collect(),
        )
    }
}

/// The `Leader` entry an owner takes, as tests read it.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct LeaderEntry {
    pub(crate) action: Action,
    pub(crate) condition: Option<Condition>,
}

impl Table {
    /// A table from declared entries.
    pub(super) fn declared(
        name: &'static str,
        parents: &'static [TableId],
        entries: &[Decl],
    ) -> Result<Self, String> {
        let mut table = Self {
            name,
            parents,
            entries: Vec::new(),
            variables: Vec::new(),
            hints: &[],
        };
        for decl in entries {
            match parse(decl).map_err(|error| format!("{name}: {:?}: {error}", decl.spelling))? {
                Parsed::Literal(entry) => table.entries.push(entry),
                Parsed::Variable(entry) => {
                    if table.variables.iter().any(|v| v.variable == entry.variable) {
                        return Err(format!("{name}: {} is declared twice", decl.spelling));
                    }
                    table.variables.push(entry);
                }
            }
        }
        Ok(table)
    }

    /// Two entries of one table that match a common key sequence at the same
    /// rank, key by key, must agree; and one may not be complete where the
    /// other goes on. Where a sequence's first key and another entry's first
    /// key can be the same key at different ranks, the better rank would hide
    /// the other entry for that key; that is refused too, rather than
    /// shadowed. Otherwise the table is refused.
    pub(super) fn validate(&self) -> Result<(), String> {
        validate_entries(&self.entries).map_err(|error| format!("{}: {error}", self.name))
    }
}

/// [`Table::validate`] over some entries of one table and origin, naming
/// the two that cannot both stand.
fn validate_entries(entries: &[Entry]) -> Result<(), String> {
    for (index, first) in entries.iter().enumerate() {
        for second in &entries[index + 1..] {
            if let Some(error) = entry_conflict(first, second) {
                return Err(pair(
                    (&first.spelling, (first.action, &first.then)),
                    (&second.spelling, (second.action, &second.then)),
                    error,
                ));
            }
        }
    }
    Ok(())
}

/// Two entries that cannot both stand, and why: a tie names what each runs.
fn pair(
    first: (&str, (Option<Action>, &[Action])),
    second: (&str, (Option<Action>, &[Action])),
    error: &str,
) -> String {
    let steps = |(action, then): (Option<Action>, &[Action])| match action {
        Some(action) => std::iter::once(action)
            .chain(then.iter().copied())
            .map(Action::name)
            .collect::<Vec<_>>()
            .join(", "),
        None => "null".to_owned(),
    };
    if error == TIE {
        format!(
            "{} running {} and {} running {} {error}",
            first.0,
            steps(first.1),
            second.0,
            steps(second.1)
        )
    } else {
        format!("{} and {} {error}", first.0, second.0)
    }
}

/// Entries matching the same keys that run different steps.
const TIE: &str = "tie for different actions";

/// Why two entries of one table and origin cannot both stand, if they
/// cannot.
fn entry_conflict(first: &Entry, second: &Entry) -> Option<&'static str> {
    if (!first.rest.is_empty() || !second.rest.is_empty())
        && !first.first().ties(&second.first())
        && first.first().overlaps(&second.first())
    {
        return Some("start with the same key at different ranks");
    }
    conflict(
        first.first(),
        &first.rest,
        (first.action, &first.then),
        second.first(),
        &second.rest,
        (second.action, &second.then),
    )
}

/// Why two entries of one precedence group cannot both stand, if they cannot.
fn conflict(
    first: KeyMatch,
    first_rest: &[KeyMatch],
    first_steps: (Option<Action>, &[Action]),
    second: KeyMatch,
    second_rest: &[KeyMatch],
    second_steps: (Option<Action>, &[Action]),
) -> Option<&'static str> {
    if !first.ties(&second) {
        return None;
    }
    let shared = first_rest.len().min(second_rest.len());
    if !(0..shared).all(|index| first_rest[index].ties(&second_rest[index])) {
        return None;
    }
    if first_rest.len() != second_rest.len() {
        return Some("are a binding and a prefix of another");
    }
    (first_steps != second_steps).then_some(TIE)
}

/// The entries a person writes in the control tables, per table, with what
/// each report names an entry by. Parsed for the variables in effect, so
/// their keys are final; only entries spelled with one variable alone keep
/// the variable, as the built-in ones do.
#[derive(Clone, Debug, Default)]
pub(crate) struct PersonTables {
    tables: HashMap<TableId, PersonTable>,
    /// Per entry, its table and its keys as written.
    pub(crate) sources: Vec<(TableId, Arc<str>)>,
    /// The titles the person gives prefixes, `{ menu: TITLE }`, in the
    /// order written.
    pub(crate) titles: Vec<Title>,
}

/// `{ menu: TITLE }` on a prefix of a control table.
#[derive(Clone, Debug)]
pub(crate) struct Title {
    pub(crate) table: TableId,
    /// The prefix as control keys.
    pub(crate) keys: Vec<KeyStroke>,
    pub(crate) title: Arc<str>,
    /// As for `Entry`.
    pub(crate) source: usize,
}

/// One table's entries from a person.
#[derive(Clone, Debug, Default)]
pub(crate) struct PersonTable {
    pub(crate) entries: Vec<Entry>,
    pub(crate) variables: Vec<VariableEntry>,
}

impl PersonTables {
    /// Whether there is no entry at all.
    pub(crate) fn is_empty(&self) -> bool {
        self.tables
            .values()
            .all(|table| table.entries.is_empty() && table.variables.is_empty())
    }

    pub(crate) fn table(&self, id: TableId) -> Option<&PersonTable> {
        self.tables.get(&id)
    }

    /// Adds an entry the person wrote in table `id` as `spelling`.
    pub(crate) fn push(&mut self, id: TableId, parsed: Parsed) {
        let table = self.tables.entry(id).or_default();
        match parsed {
            Parsed::Literal(entry) => table.entries.push(entry),
            Parsed::Variable(entry) => table.variables.push(entry),
        }
    }

    /// The next entry's source.
    pub(crate) fn next_source(&mut self, id: TableId, spelling: &str) -> usize {
        self.sources.push((id, Arc::from(spelling)));
        self.sources.len() - 1
    }

    /// These entries without the one from `source`.
    pub(crate) fn remove(&mut self, source: usize) {
        for table in self.tables.values_mut() {
            table.entries.retain(|entry| entry.source != Some(source));
            table.variables.retain(|entry| entry.source != Some(source));
        }
    }

    /// Whether an entry of table `id` that still stands is spelled with the
    /// variable `name` alone or written for `keys`, the variable's keys.
    pub(crate) fn writes(&self, id: TableId, name: &str, keys: &[KeyStroke]) -> bool {
        let Some(table) = self.tables.get(&id) else {
            return false;
        };
        table.variables.iter().any(|entry| &*entry.variable == name)
            || table.entries.iter().any(|entry| {
                std::iter::once(entry.first().key)
                    .chain(entry.rest.iter().map(|key| key.key))
                    .eq(keys.iter().map(|key| control_key(*key)))
            })
    }

    /// Every entry, in no particular order, with its table.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (TableId, &Entry)> + '_ {
        self.tables
            .iter()
            .flat_map(|(&id, table)| table.entries.iter().map(move |entry| (id, entry)))
    }

    /// Every variable entry, with its table.
    pub(crate) fn variable_entries(&self) -> impl Iterator<Item = (TableId, &VariableEntry)> + '_ {
        self.tables
            .iter()
            .flat_map(|(&id, table)| table.variables.iter().map(move |entry| (id, entry)))
    }
}

/// Resolution of one key for one owner over its built-in literal entries,
/// in declaration order. Labels are derived from it.
pub(crate) struct Resolver<'a> {
    owner: Owner,
    chain: Vec<&'a Table>,
    by_code: HashMap<KeyCode, Vec<(usize, &'a Entry)>>,
}

impl<'a> Resolver<'a> {
    /// A resolver over a chain of tables, searched in order.
    pub(crate) fn over(owner: Owner, chain: Vec<&'a Table>) -> Self {
        let mut by_code: HashMap<KeyCode, Vec<(usize, &Entry)>> = HashMap::new();
        for (depth, table) in chain.iter().enumerate() {
            for entry in table.entries.iter().filter(|entry| entry.rest.is_empty()) {
                by_code
                    .entry(entry.key.code)
                    .or_default()
                    .push((depth, entry));
            }
        }
        for candidates in by_code.values_mut() {
            // Stable: declaration order decides nothing between entries of
            // one rank, which `validate` proves cannot disagree.
            candidates.sort_by_key(|(depth, entry)| (*depth, entry.rank()));
        }
        Self {
            owner,
            chain,
            by_code,
        }
    }

    /// The single-key entry that decides `key`, a control key. Own entries
    /// come before inherited ones; within a table exact entries come before
    /// `Any-` entries, and among `Any-` entries more required modifiers win.
    /// An entry whose action the owner does not have is skipped and the
    /// search continues; a `null` entry stops it.
    pub(crate) fn resolve(&self, key: KeyStroke) -> Option<&'a Entry> {
        for (_, entry) in self.by_code.get(&key.code)? {
            if !entry.matches(key) || entry.condition.is_some() {
                continue;
            }
            match entry.action {
                None => return None,
                Some(_) if entry.steps().all(|step| self.owner.resolves(step)) => {
                    return Some(entry);
                }
                Some(_) => {}
            }
        }
        None
    }

    /// Every entry in label order: the chain in search order, each table's
    /// entries in declaration order.
    pub(crate) fn entries_in_label_order(&self) -> impl Iterator<Item = &'a Entry> + '_ {
        self.chain.iter().flat_map(|table| table.entries.iter())
    }
}

/// Where a candidate comes from, for reports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Source {
    /// A built-in literal entry.
    BuiltIn,
    /// A built-in entry spelled with this variable, declared in this table.
    Variable(Arc<str>, TableId),
    /// The person's entry with this place in their entries.
    Person(usize),
}

/// One entry as an owner resolves it.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub(crate) first: KeyMatch,
    pub(crate) rest: Box<[KeyMatch]>,
    /// The first step; `None` stops the search.
    pub(crate) action: Option<Action>,
    pub(crate) then: Box<[Action]>,
    pub(crate) origin: Origin,
    pub(crate) condition: Option<Condition>,
    /// Spelled with a variable alone.
    pub(crate) variable: bool,
    pub(crate) source: Source,
    /// The keys as hints spell them: as written, `Any-` left out.
    label: Arc<str>,
    /// Depth in the chain, origin (a person's entries first) and rank of
    /// the first key. Candidates of one group were declared together in one
    /// table and agree.
    group: (u8, u8, u8),
}

impl Candidate {
    fn admitted(&self, when: When) -> bool {
        (when.variables || !self.variable)
            && self
                .condition
                .is_none_or(|condition| when.conditions.holds(condition))
    }

    /// Every step, in order.
    pub(crate) fn steps(&self) -> impl Iterator<Item = Action> + '_ {
        self.action.into_iter().chain(self.then.iter().copied())
    }

    /// The keys of the entry, `Any-` left out, as hints spell them.
    pub(crate) fn label(&self) -> String {
        self.label.to_string()
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &KeyMatch> + '_ {
        std::iter::once(&self.first).chain(self.rest.iter())
    }

    /// Where it is searched: depth, origin, rank.
    pub(crate) fn group(&self) -> (u8, u8, u8) {
        self.group
    }

    /// The depth in the owner's chain of the table that declares it.
    fn depth(&self) -> u8 {
        self.group.0
    }

    /// Whether `self`'s keys as written are `other`'s, or one begins the
    /// other: the keys a variable entry must not land on.
    fn written_overlap(&self, other: &Self) -> Option<bool> {
        let mine = self.keys().map(|key| key.key).collect::<Vec<_>>();
        let theirs = other.keys().map(|key| key.key).collect::<Vec<_>>();
        let shared = mine.len().min(theirs.len());
        (mine[..shared] == theirs[..shared]).then_some(mine.len() == theirs.len())
    }
}

/// Why a built-in entry spelled with a variable and a literal one cannot
/// both stand, naming both actions, and whether that is a conflict: it is
/// when the variable's entry decides something there (`Action::decides`);
/// one that only lets the key go on, as the document preview's leader
/// does, is left out instead. `same` says the keys are the same, rather
/// than one beginning the other.
fn variable_meets(first: &Candidate, second: &Candidate, same: bool) -> (String, bool) {
    let (variable, literal) = if first.variable {
        (first, second)
    } else {
        (second, first)
    };
    let steps = |candidate: &Candidate| {
        if candidate.action.is_some() {
            candidate
                .steps()
                .map(Action::name)
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            "null".to_owned()
        }
    };
    let name = match &variable.source {
        Source::Variable(name, _) => name.to_string(),
        _ => variable.label(),
    };
    let overlap = if same {
        ""
    } else {
        " on keys that begin or continue them"
    };
    (
        format!(
            "{} runs {} there and {name} runs {}{overlap}",
            literal.label(),
            steps(literal),
            steps(variable)
        ),
        variable.steps().any(Action::decides),
    )
}

/// Whether `literal`, an entry of a nearer table, would hide the variable
/// entry `variable` on the variable's built-in keys too. Such an entry is
/// what the built-in tables already mean there, so it is no conflict when
/// the variable moves, as a preset key in an inheriting table that hides a
/// menu already under the preset's own value is exempt (stage 4a).
fn hidden_by_default(variable: &Candidate, literal: &Candidate) -> bool {
    // The variables the built-in control tables are spelled with, on their
    // built-in keys.
    static DEFAULTS: std::sync::OnceLock<VariableKeys> = std::sync::OnceLock::new();
    let Source::Variable(name, _) = &variable.source else {
        return false;
    };
    let defaults = DEFAULTS.get_or_init(|| leader_keys(KeyStroke::char(' ')));
    let Some(default) = defaults.get(name) else {
        return false;
    };
    let default = default
        .iter()
        .map(|key| control_key(*key))
        .collect::<Vec<_>>();
    let theirs = literal.keys().map(|key| key.key).collect::<Vec<_>>();
    let shared = default.len().min(theirs.len());
    default[..shared] == theirs[..shared]
}

/// What a sequence of keys resolves to for one owner.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Resolution<'a> {
    /// No entry: the executor's own fallback decides (typed text, operands),
    /// or, when a prefix was pending, the prefix is dropped.
    Unbound,
    /// The keys are the start of a longer binding.
    Pending,
    /// A complete binding.
    Bound(&'a Candidate),
}

/// Why an owner's candidates cannot stand: the entries to blame and what
/// they break. A conflict is two entries of one table that disagree, or a
/// built-in variable entry that lands on the keys another built-in entry is
/// written for, in its table or a nearer one; anything else breaks a rule
/// of the control.
#[derive(Clone, Debug)]
pub(crate) struct Failure {
    pub(crate) sources: Vec<Source>,
    /// The keys of the first entry blamed, `Any-` left out.
    pub(crate) label: String,
    pub(crate) reason: String,
    pub(crate) conflict: bool,
}

impl Failure {
    /// The earliest of the person's entries it blames, `usize::MAX` for
    /// none: the order failures are reported in.
    fn first_person(&self) -> usize {
        self.sources
            .iter()
            .filter_map(|source| match source {
                Source::Person(source) => Some(*source),
                _ => None,
            })
            .min()
            .unwrap_or(usize::MAX)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.label, self.reason)
    }
}

#[cfg(test)]
thread_local! {
    /// How many times this thread built an owner's candidates: the work a
    /// configuration costs, for tests that bound it.
    pub(crate) static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An owner's entries, arranged per key code of their first key in the
/// order they are searched.
#[derive(Clone, Debug, Default)]
pub(crate) struct Candidates {
    by_code: HashMap<KeyCode, Box<[Candidate]>>,
    /// Some entry is a sequence or runs several steps.
    compound: bool,
}

impl Candidates {
    /// The owner's entries, in search order: its own table, then each
    /// parent, depth first; within a table a person's entries before the
    /// built-in ones, and exact keys before `Any-` keys. An entry spelled
    /// with a variable alone takes the variable's keys from `keys`; per
    /// variable, the first declaration in the chain decides. A built-in
    /// variable entry named in `left_out` is treated as undeclared there.
    pub(crate) fn build(
        tables: &Tables,
        person: &PersonTables,
        owner: Owner,
        keys: &VariableKeys,
        left_out: &HashSet<(Arc<str>, TableId)>,
    ) -> Self {
        #[cfg(test)]
        BUILDS.with(|builds| builds.set(builds.get() + 1));
        let chain = tables.chain(owner);
        let mut all = Vec::new();
        let mut decided: Vec<Arc<str>> = Vec::new();
        for (depth, &id) in chain.iter().enumerate() {
            let own = person
                .table(id)
                .into_iter()
                .flat_map(|table| &table.variables);
            let built_in = tables
                .table(id)
                .variables
                .iter()
                .filter(|entry| !left_out.contains(&(entry.variable.clone(), id)));
            for entry in own.chain(built_in) {
                if decided.contains(&entry.variable) {
                    continue;
                }
                decided.push(entry.variable.clone());
                let Some(action) = entry.action else {
                    continue;
                };
                // An entry whose steps the owner does not all have is not a
                // candidate here, and the variable stays decided.
                if !entry.steps().all(|step| owner.resolves(step)) {
                    continue;
                }
                let Some(variable_keys) = keys.get(&entry.variable).filter(|keys| !keys.is_empty())
                else {
                    continue;
                };
                all.push(Candidate {
                    first: KeyMatch::exact(variable_keys[0]),
                    rest: variable_keys[1..]
                        .iter()
                        .map(|key| KeyMatch::exact(*key))
                        .collect(),
                    action: Some(action),
                    then: entry.then.clone(),
                    origin: entry.origin(),
                    condition: entry.condition,
                    variable: true,
                    source: match entry.source {
                        Some(source) => Source::Person(source),
                        None => Source::Variable(entry.variable.clone(), id),
                    },
                    label: variable_keys
                        .iter()
                        .map(|key| key.label())
                        .collect::<Vec<_>>()
                        .join(" ")
                        .into(),
                    group: (depth as u8, u8::from(entry.source.is_none()), 0),
                });
            }
            let own = person
                .table(id)
                .into_iter()
                .flat_map(|table| &table.entries);
            for entry in own.chain(tables.table(id).entries.iter()) {
                // An entry with an action the owner does not have is
                // skipped there: it is not a candidate.
                if !entry.steps().all(|step| owner.resolves(step)) {
                    continue;
                }
                all.push(Candidate {
                    first: entry.first(),
                    rest: entry.rest.clone(),
                    action: entry.action,
                    then: entry.then.clone(),
                    origin: entry.origin(),
                    condition: entry.condition,
                    variable: false,
                    source: entry.source.map_or(Source::BuiltIn, Source::Person),
                    label: entry.label().into(),
                    group: (
                        depth as u8,
                        u8::from(entry.source.is_none()),
                        entry.rank() as u8,
                    ),
                });
            }
        }
        let compound = all
            .iter()
            .any(|candidate| !candidate.rest.is_empty() || !candidate.then.is_empty());
        let mut by_code: HashMap<KeyCode, Vec<Candidate>> = HashMap::new();
        for candidate in all {
            by_code
                .entry(candidate.first.key.code)
                .or_default()
                .push(candidate);
        }
        Self {
            by_code: by_code
                .into_iter()
                .map(|(code, mut candidates)| {
                    // Stable: declaration order decides nothing within a
                    // group, which `check` proves cannot disagree.
                    candidates.sort_by_key(|candidate| candidate.group);
                    (code, candidates.into_boxed_slice())
                })
                .collect(),
            compound,
        }
    }

    /// Whether some entry is a sequence or runs several steps. Without one,
    /// every key is a whole binding of one step and nothing is ever pending.
    pub(crate) fn compound(&self) -> bool {
        self.compound
    }

    /// The candidate that decides `key`, a control key, as the first key of
    /// a binding, and its index in its list. A false condition or a switched
    /// off variable skips an entry; `null` stops the search.
    fn decide(&self, key: KeyStroke, when: When) -> Option<(&[Candidate], usize)> {
        let candidates = self.by_code.get(&key.code)?;
        for (index, candidate) in candidates.iter().enumerate() {
            if !candidate.first.matches(key) || !candidate.admitted(when) {
                continue;
            }
            candidate.action?;
            return Some((candidates, index));
        }
        None
    }

    /// The single-key binding that decides `key`, a control key. A key that
    /// starts a longer binding decides nothing on its own.
    pub(crate) fn single(&self, key: KeyStroke, when: When) -> Option<&Candidate> {
        let (candidates, index) = self.decide(key, when)?;
        let candidate = &candidates[index];
        candidate.rest.is_empty().then_some(candidate)
    }

    /// What `keys`, control keys typed in order, resolve to. The first key
    /// is decided as a single key is; the entries of the same group (the
    /// same table, origin and rank) that start with it are the only ones the
    /// later keys are matched against, each key preferring the better rank.
    pub(crate) fn resolve(&self, keys: &[KeyStroke], when: When) -> Resolution<'_> {
        let Some((&first, later)) = keys.split_first() else {
            return Resolution::Unbound;
        };
        let Some((candidates, index)) = self.decide(first, when) else {
            return Resolution::Unbound;
        };
        let decided = &candidates[index];
        if later.is_empty() {
            return if decided.rest.is_empty() {
                Resolution::Bound(decided)
            } else {
                Resolution::Pending
            };
        }
        let mut alive = candidates
            .iter()
            .filter(|candidate| {
                candidate.group == decided.group
                    && candidate.first.matches(first)
                    && candidate.admitted(when)
                    && candidate.rest.len() >= later.len()
            })
            .collect::<Vec<_>>();
        for (position, &key) in later.iter().enumerate() {
            alive.retain(|candidate| candidate.rest[position].matches(key));
            let Some(best) = alive
                .iter()
                .map(|candidate| candidate.rest[position].rank())
                .min()
            else {
                return Resolution::Unbound;
            };
            alive.retain(|candidate| candidate.rest[position].rank() == best);
        }
        match alive
            .iter()
            .find(|candidate| candidate.rest.len() == later.len())
        {
            Some(candidate) if candidate.action.is_some() => Resolution::Bound(candidate),
            Some(_) => Resolution::Unbound,
            None if alive.is_empty() => Resolution::Unbound,
            None => Resolution::Pending,
        }
    }

    /// Every key code a first key names.
    pub(crate) fn codes(&self) -> impl Iterator<Item = KeyCode> + '_ {
        self.by_code.keys().copied()
    }

    /// The person's entries in a parent table that a built-in entry of a
    /// nearer table decides otherwise, wherever every condition holds: each
    /// entry's source and the depth of the table that hides it.
    pub(crate) fn hidden_person_entries(&self) -> Vec<(usize, u8)> {
        let mut hidden = Vec::new();
        for candidate in self.all() {
            let Source::Person(source) = candidate.source else {
                continue;
            };
            if candidate.depth() == 0 {
                continue;
            }
            let keys = candidate.keys().map(|key| key.key).collect::<Vec<_>>();
            if let Resolution::Bound(found) = self.resolve(&keys, When::ALL)
                && found.origin == Origin::BuiltIn
                && found.depth() < candidate.depth()
                && found.steps().ne(candidate.steps())
            {
                hidden.push((source, found.depth()));
            }
        }
        hidden
    }

    /// Every candidate, in no particular order.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Candidate> + '_ {
        self.by_code
            .values()
            .flat_map(|candidates| candidates.iter())
    }

    /// The rules of one control over everything it resolves:
    ///
    /// - Within a group (one table's entries of one origin at one rank), two
    ///   entries that match a common key sequence agree, and none is
    ///   complete where another goes on; and within one table and origin a
    ///   sequence does not start with a key another entry matches at a
    ///   different rank. Across groups the earlier one decides and the
    ///   later one is shadowed, as a single key is.
    /// - A built-in entry spelled with a variable does not land on the keys
    ///   another built-in entry is written for, in its own table or in a
    ///   nearer one the control reads, or begin or continue them, unless
    ///   both run the same steps. In a farther table it shadows them.
    /// - A control that reads one key at a time takes neither sequences nor
    ///   several steps.
    /// - Only the owners the input router runs compound bindings for
    ///   (`Owner::runs_compound`) take them; owners read outside the input
    ///   path take no conditions (`Owner::takes_conditions`).
    /// - In a control that takes text, no entry that runs something uses a
    ///   key that types a character there, at any position, except an entry
    ///   of one key under `input-empty`. Elsewhere no key of a sequence is a
    ///   choice key.
    /// - No key after a sequence's first is an option key: one that resolves
    ///   alone to an option action (`Owner::option_actions`).
    /// - No sequence starts with the key of a variable entry, which would
    ///   hide it.
    /// - Only a first step may approve.
    pub(crate) fn check(&self, owner: Owner) -> Result<(), Failure> {
        match self.failures(owner).into_iter().next() {
            Some(failure) => Err(failure),
            None => Ok(()),
        }
    }

    /// Every entry that breaks a rule of [`Candidates::check`], at most one
    /// failure per entry, in a fixed order: the person's entries in the
    /// order written, then built-in ones by their keys.
    pub(crate) fn failures(&self, owner: Owner) -> Vec<Failure> {
        let mut failures = Vec::new();
        let rule = |candidate: &Candidate, reason: String| Failure {
            sources: vec![candidate.source.clone()],
            label: candidate.label(),
            reason,
            conflict: false,
        };
        let variables = self
            .all()
            .filter(|candidate| candidate.variable)
            .map(|candidate| candidate.first)
            .collect::<Vec<_>>();
        for candidates in self.by_code.values() {
            'candidate: for (index, first) in candidates.iter().enumerate() {
                let compound = !first.rest.is_empty() || !first.then.is_empty();
                // Conflicts come first: they decide which entry is to blame.
                for second in &candidates[index + 1..] {
                    let one_table =
                        first.depth() == second.depth() && first.origin == second.origin;
                    let built_in =
                        first.origin == Origin::BuiltIn && second.origin == Origin::BuiltIn;
                    // Across tables only a variable entry that a nearer
                    // table's entry would hide can conflict; a variable
                    // entry nearer than a literal one shadows it, as the
                    // picker's leader shadows the prompt's `Ctrl-a` while
                    // the filter is empty.
                    let hidden = built_in && {
                        let (variable, literal) = if first.variable {
                            (first, second)
                        } else {
                            (second, first)
                        };
                        variable.variable
                            && !literal.variable
                            && literal.depth() < variable.depth()
                            && !hidden_by_default(variable, literal)
                    };
                    if !one_table && !hidden {
                        continue;
                    }
                    let error = if !one_table {
                        None
                    } else if first.group == second.group {
                        conflict(
                            first.first,
                            &first.rest,
                            (first.action, &first.then),
                            second.first,
                            &second.rest,
                            (second.action, &second.then),
                        )
                    } else {
                        ((!first.rest.is_empty() || !second.rest.is_empty())
                            && first.first.overlaps(&second.first))
                        .then_some("start with the same key at different ranks")
                    };
                    // A built-in entry spelled with a variable against a
                    // literal one: the two actions are named, and only a
                    // variable entry that decides something makes it a
                    // conflict (`Action::decides`).
                    let variable_pair = built_in && first.variable != second.variable;
                    if let Some(error) = error {
                        let (reason, conflict) = if variable_pair {
                            variable_meets(first, second, true)
                        } else {
                            let first_label = first.label();
                            let second_label = second.label();
                            (
                                pair(
                                    (&first_label, (first.action, &first.then)),
                                    (&second_label, (second.action, &second.then)),
                                    error,
                                ),
                                true,
                            )
                        };
                        failures.push(Failure {
                            sources: vec![first.source.clone(), second.source.clone()],
                            label: first.label(),
                            reason,
                            conflict,
                        });
                        continue 'candidate;
                    }
                    // A variable's keys landing on keys written for another
                    // action in its own table, or in a nearer table that
                    // would hide it.
                    if variable_pair
                        && first.steps().ne(second.steps())
                        && let Some(same) = first.written_overlap(second)
                    {
                        let (reason, conflict) = variable_meets(first, second, same);
                        failures.push(Failure {
                            sources: vec![first.source.clone(), second.source.clone()],
                            label: first.label(),
                            reason,
                            conflict,
                        });
                        continue 'candidate;
                    }
                }
                if let Some(reason) = owner.single_key_reason()
                    && compound
                {
                    {
                        failures.push(rule(
                            first,
                            format!(
                                "this control reads one key and runs one action per entry: {reason}"
                            ),
                        ));
                        continue 'candidate;
                    }
                }
                if first.condition.is_some() && !owner.takes_conditions() {
                    {
                        failures.push(rule(first, "this control takes no conditions".into()));
                        continue 'candidate;
                    }
                }
                // Typed text stays text: where a key types a character, no
                // entry that runs something uses one, at any position, but
                // one key alone under `input-empty`. Elsewhere a choice key
                // is read raw: no key of a sequence is one, and only a
                // built-in entry spelled with a variable, the leader's,
                // stands on one alone; a person's never does.
                let structural = first.keys().any(|key| owner.structural(key.key));
                let refused = if owner.takes_text() {
                    !(first.rest.is_empty() && first.condition == Some(Condition::InputEmpty))
                } else {
                    !first.rest.is_empty() || !matches!(first.source, Source::Variable(..))
                };
                if first.action.is_some() && structural && refused {
                    {
                        failures.push(rule(
                        first,
                        if owner.takes_text() {
                            "a key of this entry types text here; one key alone may, with when: input-empty".into()
                        } else {
                            "a key of this entry is a choice or input here".into()
                        },
                    ));
                        continue 'candidate;
                    }
                }
                // An option key is read alone: no key after a sequence's
                // first resolves alone to an option action. One that starts
                // a sequence is no option key, its entry being shadowed or
                // refused above.
                let options = owner.option_actions();
                if !options.is_empty()
                    && first.rest.iter().any(|key| {
                        matches!(
                            self.resolve(&[key.key], When::ALL),
                            Resolution::Bound(candidate)
                                if candidate.action.is_some_and(|action| options.contains(&action))
                        )
                    })
                {
                    {
                        failures.push(rule(
                            first,
                            "a key of this entry is an option key here".into(),
                        ));
                        continue 'candidate;
                    }
                }
                // At the context review an option answers alone: no
                // sequence runs one, as none ends with an option key.
                if owner.approves_alone()
                    && !first.rest.is_empty()
                    && first
                        .steps()
                        .any(|step| owner.option_actions().contains(&step))
                {
                    {
                        failures.push(rule(
                            first,
                            "an option of this control takes one key of its own".into(),
                        ));
                        continue 'candidate;
                    }
                }
                if owner.approves_alone()
                    && (!first.then.is_empty()
                        || !first.rest.is_empty()
                            && first.action.is_some_and(|action| owner.approves(action)))
                {
                    {
                        failures.push(rule(
                            first,
                            "this control approves with one key and runs one action per entry"
                                .into(),
                        ));
                        continue 'candidate;
                    }
                }
                if compound && !owner.runs_compound() {
                    {
                        failures.push(rule(
                            first,
                            "this control does not take sequences or several steps".into(),
                        ));
                        continue 'candidate;
                    }
                }
                if !first.rest.is_empty()
                    && !first.variable
                    && variables
                        .iter()
                        .any(|variable| first.first.matches(variable.key))
                {
                    let blamed = self
                        .all()
                        .find(|candidate| {
                            candidate.variable && first.first.matches(candidate.first.key)
                        })
                        .map(|candidate| candidate.source.clone());
                    {
                        failures.push(Failure {
                            sources: std::iter::once(first.source.clone())
                                .chain(blamed)
                                .collect(),
                            label: first.label(),
                            reason: "starts with the key of a variable entry".into(),
                            conflict: true,
                        });
                        continue 'candidate;
                    }
                }
                if let Some(step) = first.then.iter().find(|step| owner.approves(**step)) {
                    {
                        failures.push(rule(
                            first,
                            format!(
                                "{} approves this choice and must be the binding's first step",
                                step.name()
                            ),
                        ));
                        continue 'candidate;
                    }
                }
            }
        }
        failures.sort_by(|left, right| {
            (left.first_person(), &left.label, &left.reason).cmp(&(
                right.first_person(),
                &right.label,
                &right.reason,
            ))
        });
        failures
    }
}
