// SPDX-License-Identifier: MPL-2.0
//! A person's control tables as `key-tables` writes them, for
//! `:keymap-export`: each entry with its keys and steps as written, so that
//! the export reads back to the same tables. Built-in entries belong to the
//! editor and are not written.

use super::Action;
use super::defaults::TableId;
use super::table::{Condition, PersonTables};
use serde_yaml::{Mapping, Value};

/// The person's control tables, in table order, each with its `bind`, and
/// `null` for each built-in entry spelled with a variable that the
/// variables in effect left out, where the person wrote nothing for it.
pub(super) fn tables(
    person: &PersonTables,
    left_out: &[(std::sync::Arc<str>, TableId)],
) -> Vec<(&'static str, Mapping)> {
    let mut written: Vec<(TableId, Vec<(usize, Value)>)> = Vec::new();
    let mut put = |table: TableId, source: usize, value: Value| match written
        .iter_mut()
        .find(|(id, _)| *id == table)
    {
        Some((_, entries)) => entries.push((source, value)),
        None => written.push((table, vec![(source, value)])),
    };
    for (table, entry) in person.entries() {
        if let Some(source) = entry.source {
            put(
                table,
                source,
                value(entry.action, &entry.then, entry.condition),
            );
        }
    }
    for (table, entry) in person.variable_entries() {
        if let Some(source) = entry.source {
            put(
                table,
                source,
                value(entry.action, &entry.then, entry.condition),
            );
        }
    }
    for title in &person.titles {
        let mut menu = Mapping::new();
        menu.insert("menu".into(), Value::String(title.title.to_string()));
        put(title.table, title.source, Value::Mapping(menu));
    }
    let mut written = written
        .into_iter()
        .map(|(table, mut entries)| {
            entries.sort_by_key(|(source, _)| *source);
            let bind = entries
                .into_iter()
                .map(|(source, value)| (Value::String(person.sources[source].1.to_string()), value))
                .collect::<Mapping>();
            (table, bind)
        })
        .collect::<Vec<_>>();
    for (name, table) in left_out {
        let key = Value::String(name.to_string());
        match written.iter_mut().find(|(id, _)| id == table) {
            Some((_, bind)) if bind.contains_key(&key) => {}
            Some((_, bind)) => {
                bind.insert(key, Value::Null);
            }
            None => written.push((*table, Mapping::from_iter([(key, Value::Null)]))),
        }
    }
    written.sort_by_key(|(table, _)| *table as usize);
    written
        .into_iter()
        .map(|(table, bind)| (table.name(), bind))
        .collect()
}

/// An entry's value as `bind` writes it: an action, `null`, a list of steps,
/// or steps with their condition.
fn value(action: Option<Action>, then: &[Action], condition: Option<Condition>) -> Value {
    let Some(action) = action else {
        return Value::Null;
    };
    let steps = || {
        Value::Sequence(
            std::iter::once(action)
                .chain(then.iter().copied())
                .map(|step| Value::String(step.name().into()))
                .collect(),
        )
    };
    match condition {
        None if then.is_empty() => Value::String(action.name().into()),
        None => steps(),
        Some(condition) => {
            let mut entry = Mapping::new();
            entry.insert("steps".into(), steps());
            entry.insert("when".into(), Value::String(condition.name().into()));
            Value::Mapping(entry)
        }
    }
}
