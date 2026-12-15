// SPDX-License-Identifier: MPL-2.0
//! Control tables: entries, inheritance and resolution of one key.
//!
//! See the module documentation of `keymap::ui` for the model. This file
//! holds the mechanics: how a spelling becomes an entry, how a key is matched
//! against a table and its parents, and how an owner's resolved map is
//! precomputed so that a lookup on the input path is one hash probe.

use super::defaults::{self, Decl, LeaderDecl, TableId};
use super::{Action, Owner};
use crate::input::{KeyCode, KeyStroke, Modifiers};
use std::collections::HashMap;

/// Where an entry comes from. A person's entries are the configuration's
/// `keys.ui` lists; built-in entries belong to the editor and exist under
/// `keys.preset: null` as well.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Origin {
    BuiltIn,
    Person,
}

/// When the caller lets a leader entry apply. The editor evaluates the
/// condition where the control is executed (`lookup` for `Always`,
/// `lookup_with_leader` with the evaluated condition otherwise); the table
/// records which one the control uses so that a later stage can write it as a
/// conditional entry.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LeaderCondition {
    /// The leader always cancels.
    Always,
    /// `App::space_dismisses_input_overlay`: nothing can be typed into the
    /// control at the moment, such as an empty filter or a confirmation
    /// without a name to type.
    InputOverlayDismissible,
    /// The picker's query is empty.
    QueryEmpty,
}

/// The leader placeholder entry of a table: today's leader role, kept with
/// its 0.5 precedence (it overrides every other entry at the leader key)
/// until the leader becomes an ordinary key variable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LeaderEntry {
    pub(crate) action: Action,
    pub(crate) condition: LeaderCondition,
    /// The leader does not apply when an entry written for its key already
    /// has this action (`provider-overwrite` keeps an `accept` key).
    pub(crate) yields_to: Option<Action>,
}

/// One `KEY -> ACTION` entry. `key` is the control key the entry matches: for
/// an exact entry the whole stroke, for an `Any-` entry the key code with its
/// required modifiers.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// The authored spelling, `Any-` included.
    pub(crate) spelling: &'static str,
    pub(crate) key: KeyStroke,
    pub(crate) any: bool,
    /// `None` is `null`: it matches and stops the search.
    pub(crate) action: Option<Action>,
    /// Whether key hints show this entry.
    pub(crate) advertised: bool,
}

impl Entry {
    fn parse(decl: &Decl) -> Result<Self, String> {
        let (any, rest) = match decl.spelling.strip_prefix("Any-") {
            Some(rest) => (true, rest),
            None => (false, decl.spelling),
        };
        let key = control_key(KeyStroke::parse(rest)?);
        Ok(Self {
            spelling: decl.spelling,
            key,
            any,
            action: decl.action,
            advertised: decl.advertised,
        })
    }

    /// The label of this entry: its spelling without `Any-`. A person reads
    /// `Esc`, not `Any-Esc`; the modifiers an entry ignores are not shown.
    pub(crate) fn label(&self) -> &'static str {
        self.spelling.strip_prefix("Any-").unwrap_or(self.spelling)
    }

    pub(super) fn matches(&self, key: KeyStroke) -> bool {
        if self.any {
            self.key.code == key.code && key.modifiers.contains(self.key.modifiers)
        } else {
            self.key == key
        }
    }

    /// Exact entries first, then `Any-` entries with more required
    /// modifiers first.
    pub(super) fn rank(&self) -> u32 {
        if self.any {
            1 + 6 - self.key.modifiers.bits().count_ones()
        } else {
            0
        }
    }
}

/// A named table with its parents and its own entries.
#[derive(Clone, Debug)]
pub(crate) struct Table {
    pub(crate) name: &'static str,
    pub(crate) parents: &'static [TableId],
    pub(crate) entries: Vec<Entry>,
    pub(crate) leader: LeaderDecl,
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
#[derive(Debug)]
pub(crate) struct Tables {
    tables: Vec<Table>,
}

impl Tables {
    pub(crate) fn built_in() -> Result<Self, String> {
        let tables = defaults::TABLES
            .iter()
            .map(|declared| {
                Ok(Table {
                    name: declared.id.name(),
                    parents: declared.parents,
                    entries: declared
                        .entries
                        .iter()
                        .map(|decl| {
                            Entry::parse(decl).map_err(|error| {
                                format!("{}: {:?}: {error}", declared.id.name(), decl.spelling)
                            })
                        })
                        .collect::<Result<_, _>>()?,
                    leader: declared.leader,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        for (index, declared) in defaults::TABLES.iter().enumerate() {
            if declared.id as usize != index {
                return Err(format!("{} is declared out of order", declared.id.name()));
            }
        }
        let tables = Self { tables };
        tables.check()?;
        Ok(tables)
    }

    /// Refuse a table with entries that tie, and a table whose parents
    /// reach another table, or itself, by two paths. No built-in table has
    /// such a diamond; depth-first search would put the shared table after
    /// the first path only, which nobody would guess from the declaration.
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
        Ok(())
    }

    /// The same tables with one table's parents replaced, for tests of the
    /// inheritance checks.
    #[cfg(test)]
    pub(crate) fn with_parents(mut self, id: TableId, parents: &'static [TableId]) -> Self {
        self.tables[id as usize].parents = parents;
        self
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

    /// The leader entry an owner takes: the first table in its chain that
    /// declares one, or none when that declaration is `null`.
    pub(crate) fn leader(&self, owner: Owner) -> Option<LeaderEntry> {
        self.chain(owner)
            .into_iter()
            .find_map(|id| match self.table(id).leader {
                LeaderDecl::Inherit => None,
                LeaderDecl::Entry(entry) => Some(Some(entry)),
                LeaderDecl::Null => Some(None),
            })
            .flatten()
    }

    /// The owner's resolver: every entry of its chain, grouped by key code.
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
    /// A table from declared entries, for tests of the model itself.
    #[cfg(test)]
    pub(super) fn declared(
        name: &'static str,
        parents: &'static [TableId],
        entries: &[Decl],
    ) -> Result<Self, String> {
        Ok(Self {
            name,
            parents,
            entries: entries.iter().map(Entry::parse).collect::<Result<_, _>>()?,
            leader: LeaderDecl::Inherit,
        })
    }

    /// Two entries of one table that match a common key at the same rank
    /// must agree; otherwise the table is refused.
    pub(super) fn validate(&self) -> Result<(), String> {
        for (index, first) in self.entries.iter().enumerate() {
            for second in &self.entries[index + 1..] {
                let overlap = first.key.code == second.key.code
                    && first.any == second.any
                    && if first.any {
                        first.rank() == second.rank()
                    } else {
                        first.key == second.key
                    };
                if overlap && first.action != second.action {
                    return Err(format!(
                        "{}: {} and {} tie for different actions",
                        self.name, first.spelling, second.spelling
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Resolution of one key for one owner.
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
            for entry in &table.entries {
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

    /// The entry that decides `key`, a control key. Own entries come before
    /// inherited ones; within a table exact entries come before `Any-`
    /// entries, and among `Any-` entries more required modifiers win. An
    /// entry whose action the owner does not have is skipped and the search
    /// continues; a `null` entry stops it.
    pub(crate) fn resolve(&self, key: KeyStroke) -> Option<&'a Entry> {
        self.resolve_among(self.by_code.get(&key.code)?, key)
    }

    /// `resolve` over the candidates of one key code.
    fn resolve_among(
        &self,
        candidates: &[(usize, &'a Entry)],
        key: KeyStroke,
    ) -> Option<&'a Entry> {
        for (_, entry) in candidates {
            if !entry.matches(key) {
                continue;
            }
            match entry.action {
                None => return None,
                Some(action) if self.owner.resolves(action) => return Some(entry),
                Some(_) => {}
            }
        }
        None
    }

    /// Every control key the chain decides, with its entry: each key code an
    /// entry names, under every combination of modifiers.
    pub(crate) fn expand(&self) -> impl Iterator<Item = (KeyStroke, &'a Entry)> + '_ {
        self.by_code.iter().flat_map(move |(&code, candidates)| {
            (0..64).filter_map(move |bits| {
                let modifiers = Modifiers::from_bits(bits).expect("six-bit modifiers");
                let key = control_key(KeyStroke::new(code, modifiers));
                // A Tab with Shift is BackTab, which has its own candidates.
                let entry = if key.code == code {
                    self.resolve_among(candidates, key)
                } else {
                    self.resolve(key)
                };
                entry.map(|entry| (key, entry))
            })
        })
    }

    /// Every entry in label order: the chain in search order, each table's
    /// entries in declaration order.
    pub(crate) fn entries_in_label_order(&self) -> impl Iterator<Item = &'a Entry> + '_ {
        self.chain.iter().flat_map(|table| table.entries.iter())
    }
}
