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

/// The longest key sequence a control entry may have.
pub(crate) const MAX_SEQUENCE: usize = 4;
/// The most steps a control entry may run.
pub(crate) const MAX_STEPS: usize = 8;

/// Where an entry comes from. A person's entries are the configuration's
/// `keys.ui` lists; built-in entries belong to the editor and exist under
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
    /// The spelling the configuration will use (stage 5i).
    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::InputEmpty => "input-empty",
            Self::PersistentSession => "persistent-session",
        }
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
    /// Entries spelled with a variable apply. Off only for the 0.5 view in
    /// which the leader's role is switched off as a whole
    /// (`lookup_with_leader(.., false)`).
    pub(crate) variables: bool,
}

impl When {
    pub(crate) const ALL: Self = Self {
        conditions: Conditions::ALL,
        variables: true,
    };
    #[cfg(test)]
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

/// A key variable an entry may be spelled with. Its key is supplied when an
/// owner's candidates are built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Variable {
    Leader,
}

impl Variable {
    fn parse(spelling: &str) -> Option<Self> {
        (spelling == "Leader").then_some(Self::Leader)
    }
}

/// One key of an entry: exact (those modifiers and no others) or `Any-` (the
/// written modifiers are required, any others are ignored). `key` is a
/// control key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct KeyMatch {
    pub(crate) key: KeyStroke,
    pub(crate) any: bool,
}

impl KeyMatch {
    fn parse(spelling: &str) -> Result<Self, String> {
        let (any, rest) = match spelling.strip_prefix("Any-") {
            Some(rest) => (true, rest),
            None => (false, spelling),
        };
        Ok(Self {
            key: control_key(KeyStroke::parse(rest)?),
            any,
        })
    }

    fn exact(key: KeyStroke) -> Self {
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

    /// Whether `key` is the one this key is written for: an exact key, or an
    /// `Any-` key with only its required modifiers.
    pub(crate) fn written(&self, key: KeyStroke) -> bool {
        self.key == key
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

/// One declared entry: `KEYS -> STEPS`. `key` and `any` are its first key;
/// `rest` the keys after it.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// The authored spelling, `Any-` included.
    pub(crate) spelling: &'static str,
    pub(crate) key: KeyStroke,
    pub(crate) any: bool,
    pub(crate) rest: Box<[KeyMatch]>,
    /// The first step. `None` is `null`: it matches and stops the search.
    pub(crate) action: Option<Action>,
    /// The steps after the first.
    pub(crate) then: &'static [Action],
    pub(crate) condition: Option<Condition>,
}

/// An entry spelled with a variable. `action` `None` drops the variable's
/// entry inherited from a parent; see "Variables" in `keymap::ui`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct VariableEntry {
    pub(crate) variable: Variable,
    pub(crate) action: Option<Action>,
    pub(crate) condition: Option<Condition>,
    /// Applies only where no entry is written for its key.
    pub(crate) yields: bool,
}

/// The `Leader` entry an owner takes, as tests read it.
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct LeaderEntry {
    pub(crate) action: Action,
    pub(crate) condition: Option<Condition>,
    pub(crate) yields: bool,
}

/// What a declaration parses to.
enum Parsed {
    Literal(Entry),
    Variable(VariableEntry),
}

fn parse(decl: &Decl) -> Result<Parsed, String> {
    if let Some(variable) = Variable::parse(decl.spelling) {
        if !decl.then.is_empty() {
            return Err("an entry spelled with a variable runs one action".into());
        }
        return Ok(Parsed::Variable(VariableEntry {
            variable,
            action: decl.action,
            condition: decl.when,
            yields: decl.yields,
        }));
    }
    if decl.yields {
        return Err("only an entry spelled with a variable yields".into());
    }
    let mut keys = decl
        .spelling
        .split_whitespace()
        .map(KeyMatch::parse)
        .collect::<Result<Vec<_>, _>>()?;
    if keys.is_empty() {
        return Err("an entry needs a key".into());
    }
    if keys.len() > MAX_SEQUENCE {
        return Err(format!("a sequence has at most {MAX_SEQUENCE} keys"));
    }
    if decl.action.is_none() && !decl.then.is_empty() {
        return Err("null runs no steps".into());
    }
    if 1 + decl.then.len() > MAX_STEPS {
        return Err(format!("an entry runs at most {MAX_STEPS} steps"));
    }
    let first = keys.remove(0);
    Ok(Parsed::Literal(Entry {
        spelling: decl.spelling,
        key: first.key,
        any: first.any,
        rest: keys.into(),
        action: decl.action,
        then: decl.then,
        condition: decl.when,
    }))
}

impl Entry {
    /// The label of this entry: its spelling without `Any-`. A person reads
    /// `Esc`, not `Any-Esc`; the modifiers an entry ignores are not shown.
    pub(crate) fn label(&self) -> String {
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

    /// Whether the entry is one key that matches `key`.
    pub(super) fn matches(&self, key: KeyStroke) -> bool {
        self.rest.is_empty() && self.first().matches(key)
    }

    /// The rank of the first key.
    pub(super) fn rank(&self) -> u32 {
        self.first().rank()
    }

    fn steps(&self) -> impl Iterator<Item = Action> + '_ {
        self.action.into_iter().chain(self.then.iter().copied())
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
        for owner in Owner::ALL {
            Candidates::build(
                self,
                owner,
                Some(KeyStroke::char(' ')),
                &[],
                &HashSet::new(),
            )
            .check(owner)
            .map_err(|error| format!("{}: {error}", owner.name()))?;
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
        for owner in Owner::ALL {
            Candidates::build(self, owner, Some(leader), &[], &HashSet::new())
                .check(owner)
                .map_err(|error| format!("{}: {error}", owner.name()))?;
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

    /// The entry an owner takes for a variable: the first table in its chain
    /// that declares one, or none when that declaration drops it. The depth
    /// is the declaring table's place in the chain.
    pub(crate) fn variable(
        &self,
        owner: Owner,
        variable: Variable,
    ) -> Option<(usize, VariableEntry)> {
        self.chain(owner)
            .into_iter()
            .enumerate()
            .find_map(|(depth, id)| {
                self.table(id)
                    .variables
                    .iter()
                    .find(|entry| entry.variable == variable)
                    .map(|entry| entry.action.is_some().then_some((depth, *entry)))
            })
            .flatten()
    }

    /// The `Leader` entry an owner takes, for tests.
    #[cfg(test)]
    pub(crate) fn leader(&self, owner: Owner) -> Option<LeaderEntry> {
        self.variable(owner, Variable::Leader)
            .and_then(|(_, entry)| {
                Some(LeaderEntry {
                    action: entry.action?,
                    condition: entry.condition,
                    yields: entry.yields,
                })
            })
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
        for (index, first) in self.entries.iter().enumerate() {
            for second in &self.entries[index + 1..] {
                if (!first.rest.is_empty() || !second.rest.is_empty())
                    && !first.first().ties(&second.first())
                    && first.first().overlaps(&second.first())
                {
                    return Err(format!(
                        "{}: {} and {} start with the same key at different ranks",
                        self.name, first.spelling, second.spelling
                    ));
                }
                if let Some(error) = conflict(
                    first.first(),
                    &first.rest,
                    (first.action, first.then),
                    second.first(),
                    &second.rest,
                    (second.action, second.then),
                ) {
                    return Err(format!(
                        "{}: {} and {} {error}",
                        self.name, first.spelling, second.spelling
                    ));
                }
            }
        }
        Ok(())
    }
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
    (first_steps != second_steps).then_some("tie for different actions")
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
    /// Spelled with a variable.
    pub(crate) variable: bool,
    /// Applies only where no entry is written for its key.
    pub(crate) yields: bool,
    /// Tier (a person's entries, then variable entries, then built-in
    /// literal entries), depth in the chain and rank of the first key.
    /// Candidates of one group were declared together and agree.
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
        std::iter::once(&self.first)
            .chain(self.rest.iter())
            .map(|key| key.key.label())
            .collect::<Vec<_>>()
            .join(" ")
    }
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

/// A person's entry: one exact key for one action.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PersonKey {
    pub(crate) key: KeyStroke,
    pub(crate) action: Action,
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
    /// The owner's entries: a person's keys, then its variable entries with
    /// `leader` for `Leader` (none when `leader` is `None`), then its
    /// built-in literal entries. Built-in entries of a `replaced` action
    /// stop the search where they would have decided a key, and a variable
    /// entry of a replaced action is left out.
    pub(crate) fn build(
        tables: &Tables,
        owner: Owner,
        leader: Option<KeyStroke>,
        person: &[PersonKey],
        replaced: &HashSet<Action>,
    ) -> Self {
        let mut all = Vec::new();
        for key in person {
            all.push(Candidate {
                first: KeyMatch::exact(key.key),
                rest: Box::default(),
                action: Some(key.action),
                then: Box::default(),
                origin: Origin::Person,
                condition: None,
                variable: false,
                yields: false,
                group: (0, 0, 0),
            });
        }
        if let Some(leader) = leader
            && let Some((depth, entry)) = tables.variable(owner, Variable::Leader)
            && let Some(action) = entry.action
            && owner.resolves(action)
            && !replaced.contains(&action)
        {
            all.push(Candidate {
                first: KeyMatch::exact(leader),
                rest: Box::default(),
                action: Some(action),
                then: Box::default(),
                origin: Origin::BuiltIn,
                condition: entry.condition,
                variable: true,
                yields: entry.yields,
                group: (1, depth as u8, 0),
            });
        }
        for (depth, id) in tables.chain(owner).into_iter().enumerate() {
            for entry in &tables.table(id).entries {
                // An entry with an action the owner does not have is
                // skipped there: it is not a candidate.
                if !entry.steps().all(|step| owner.resolves(step)) {
                    continue;
                }
                let stopped = entry.steps().any(|step| replaced.contains(&step));
                all.push(Candidate {
                    first: entry.first(),
                    rest: entry.rest.clone(),
                    action: entry.action.filter(|_| !stopped),
                    then: if stopped {
                        Box::default()
                    } else {
                        entry.then.into()
                    },
                    origin: Origin::BuiltIn,
                    condition: entry.condition,
                    variable: false,
                    yields: false,
                    group: (2, depth as u8, entry.rank() as u8),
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
    /// off variable skips an entry; `null` stops the search. A yielding
    /// entry gives way to the entry the rest of the search finds when that
    /// entry is written for `key`.
    fn decide(&self, key: KeyStroke, when: When) -> Option<(&[Candidate], usize)> {
        let candidates = self.by_code.get(&key.code)?;
        let index = Self::decide_from(candidates, 0, key, when)?;
        Some((candidates, index))
    }

    fn decide_from(
        candidates: &[Candidate],
        start: usize,
        key: KeyStroke,
        when: When,
    ) -> Option<usize> {
        for (index, candidate) in candidates.iter().enumerate().skip(start) {
            if !candidate.first.matches(key) || !candidate.admitted(when) {
                continue;
            }
            candidate.action?;
            if candidate.yields
                && let Some(written) = Self::decide_from(candidates, index + 1, key, when)
                    .filter(|&found| candidates[found].first.written(key))
            {
                return Some(written);
            }
            return Some(index);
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
    /// same table, tier and rank) that start with it are the only ones the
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

    /// Every candidate, in no particular order.
    pub(crate) fn all(&self) -> impl Iterator<Item = &Candidate> + '_ {
        self.by_code
            .values()
            .flat_map(|candidates| candidates.iter())
    }

    /// The rules of one control over everything it resolves:
    ///
    /// - Within a group (a person's entries; or one table's variable or
    ///   literal entries at one rank), two entries that match a common key
    ///   sequence agree, and none is complete where another goes on. Across
    ///   groups the earlier one decides and the later one is shadowed, as a
    ///   single key is.
    /// - A control that reads one key at a time takes neither sequences nor
    ///   several steps.
    /// - Only the owners the input router runs compound bindings for
    ///   (`Owner::runs_compound`) take them; owners read outside the input
    ///   path take no conditions (`Owner::takes_conditions`).
    /// - In a control that takes text, no literal entry uses a key that
    ///   types a character there, at any position; the leader's own entry is
    ///   the one exception. Elsewhere no key of a sequence is a choice key.
    /// - No key after a sequence's first is an option key: one that resolves
    ///   alone to an option action (`Owner::option_actions`).
    /// - No sequence starts with the key of a variable entry, which would
    ///   hide it.
    /// - Only a first step may approve.
    pub(crate) fn check(&self, owner: Owner) -> Result<(), String> {
        let variables = self
            .all()
            .filter(|candidate| candidate.variable)
            .map(|candidate| candidate.first)
            .collect::<Vec<_>>();
        for candidates in self.by_code.values() {
            for (index, first) in candidates.iter().enumerate() {
                let compound = !first.rest.is_empty() || !first.then.is_empty();
                if owner.single_key() && compound {
                    return Err(format!(
                        "{} reads one key and runs one action per entry",
                        first.label()
                    ));
                }
                if first.condition.is_some() && !owner.takes_conditions() {
                    return Err(format!(
                        "{}: this control takes no conditions",
                        first.label()
                    ));
                }
                // Typed text stays text: where a key types a character, no
                // literal entry uses one, at any position; elsewhere no key of
                // a sequence is a choice key. Only the leader's own entry may
                // sit on a text key, under its condition.
                let keys = || std::iter::once(&first.first).chain(first.rest.iter());
                if !first.variable
                    && (owner.takes_text() || !first.rest.is_empty())
                    && keys().any(|key| owner.structural(key.key))
                {
                    return Err(format!(
                        "{}: a key of this entry is text or a choice here",
                        first.label()
                    ));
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
                    return Err(format!(
                        "{}: a key of this entry is an option key here",
                        first.label()
                    ));
                }
                if owner.approves_alone()
                    && (!first.then.is_empty()
                        || !first.rest.is_empty()
                            && first.action.is_some_and(|action| owner.approves(action)))
                {
                    return Err(format!(
                        "{}: this control approves with one key and runs one action per entry",
                        first.label()
                    ));
                }
                if compound && !owner.runs_compound() {
                    return Err(format!(
                        "{}: this control does not take sequences or several steps yet",
                        first.label()
                    ));
                }
                if !first.rest.is_empty()
                    && variables
                        .iter()
                        .any(|variable| first.first.matches(variable.key))
                {
                    return Err(format!(
                        "{}: starts with the key of a variable entry",
                        first.label()
                    ));
                }
                if let Some(step) = first.then.iter().find(|step| owner.approves(**step)) {
                    return Err(format!(
                        "{}: {} approves this choice and must be the binding's first step",
                        first.label(),
                        step.name()
                    ));
                }
                for second in &candidates[index + 1..] {
                    if first.group != second.group {
                        continue;
                    }
                    if let Some(error) = conflict(
                        first.first,
                        &first.rest,
                        (first.action, &first.then),
                        second.first,
                        &second.rest,
                        (second.action, &second.then),
                    ) {
                        return Err(format!("{} and {} {error}", first.label(), second.label()));
                    }
                }
            }
        }
        Ok(())
    }
}
