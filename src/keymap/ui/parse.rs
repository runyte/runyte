// SPDX-License-Identifier: MPL-2.0
//! A person's control tables, as `key-tables.TABLE.bind` writes them for a
//! control table: the same entries as an editing table's, `Any-` keys
//! besides, and the actions of the controls that read the table.
//!
//! A mistake leaves out the entry it is in, or the table when the table
//! itself cannot be read. What an entry may be under the control that reads
//! it (the text rule, one key per entry, sequences, approval) is checked
//! once every entry is read (`settle` in `keymap::ui`).

use super::defaults::TableId;
use super::table::{self, Condition, KeyMatch, Parsed, PersonTables, Title};
use super::{Action, MAX_ENTRIES, Owner, TABLES};
use crate::input::KeyStroke;
use crate::keymap::table_section::{key_path, keys_path};
use crate::keymap::variables::Variables;
use serde_yaml::Value;

/// The longest spelling of an entry's keys: four keys and their modifiers.
const MAX_SPELLING_BYTES: usize = 128;

/// What one entry of a control table is.
enum Item {
    Entry(Parsed),
    Title(Vec<KeyStroke>, String),
}

/// The person's entries in the control tables `section` holds, read with
/// the variables in effect.
pub(super) fn tables(
    section: Option<&Value>,
    variables: &Variables,
    errors: &mut Vec<String>,
    advice: &mut Vec<String>,
) -> PersonTables {
    let mut person = PersonTables::default();
    let Some(section) = section.and_then(Value::as_mapping) else {
        return person;
    };
    for (name, bind) in section {
        let Some(name) = name.as_str() else {
            continue;
        };
        let Some(id) = TableId::from_name(name) else {
            continue;
        };
        let path = keys_path(name);
        let entries = match bind {
            Value::Null => continue,
            Value::Mapping(entries) => entries,
            _ => {
                errors.push(format!("{path} rejected: expected a mapping of keys"));
                continue;
            }
        };
        if entries.len() > MAX_ENTRIES {
            errors.push(format!("{path} rejected: at most {MAX_ENTRIES} entries"));
            continue;
        }
        let owners = TABLES.owners_of(id);
        for (key, value) in entries {
            let Some(spelling) = key.as_str() else {
                errors.push(format!("{path}: keys must be text"));
                continue;
            };
            if spelling.len() > MAX_SPELLING_BYTES {
                errors.push(format!(
                    "{path}: a key spelling is at most {MAX_SPELLING_BYTES} bytes"
                ));
                continue;
            }
            let entry_path = key_path(name, spelling);
            match item(id, &owners, spelling, value, variables) {
                Err(reason) => errors.push(format!("{entry_path}: {reason}")),
                Ok(Item::Title(keys, title)) => {
                    let source = person.next_source(id, spelling);
                    person.titles.push(Title {
                        table: id,
                        keys,
                        title: title.into(),
                        source,
                    });
                }
                Ok(Item::Entry(parsed)) => {
                    if same_as_built_in(id, &parsed) {
                        continue;
                    }
                    if let Some(line) = null_advice(id, &parsed) {
                        advice.push(format!("{entry_path}: {line}"));
                    }
                    let source = person.next_source(id, spelling);
                    person.push(id, with_source(parsed, source));
                }
            }
        }
    }
    check_titles(&mut person, errors);
    person
}

/// One entry: keys and what they run, or a title.
fn item(
    id: TableId,
    owners: &[Owner],
    spelling: &str,
    value: &Value,
    variables: &Variables,
) -> Result<Item, String> {
    let (steps, condition) = match value {
        Value::Null => (Vec::new(), None),
        Value::String(name) => (vec![action(id, owners, name)?], None),
        Value::Sequence(steps) => (steps_of(id, owners, steps)?, None),
        Value::Mapping(members) => {
            if let Some(title) = members.get("menu") {
                if members.len() != 1 {
                    return Err("a title stands alone, as { menu: TITLE }".into());
                }
                let title = title.as_str().ok_or("a title is text")?;
                crate::keymap::named::valid_title(title)?;
                return Ok(Item::Title(prefix(spelling, variables)?, title.to_owned()));
            }
            for member in members.keys() {
                let member = member.as_str().unwrap_or_default();
                if !matches!(member, "steps" | "action" | "when") {
                    return Err(format!(
                        "unknown member \"{}\"; a control entry has steps or action, and when",
                        crate::keymap::pointer_tables::shown(member)
                    ));
                }
            }
            let steps = match (members.get("steps"), members.get("action")) {
                (Some(Value::Sequence(steps)), None) => steps_of(id, owners, steps)?,
                (None, Some(Value::String(name))) => vec![action(id, owners, name)?],
                (Some(_), Some(_)) => return Err("write steps or action, not both".into()),
                (Some(_), None) => return Err("steps is a list of actions".into()),
                (None, Some(_)) => return Err("action is the name of an action".into()),
                (None, None) => return Err("expected steps or action".into()),
            };
            // `persistent-session` belongs to the typing tables' one-key
            // entries (stage 4d); a control holds no terminal input.
            let condition = match members.get("when") {
                None => None,
                Some(Value::String(name)) => Some(
                    Condition::parse(name)
                        .filter(|condition| *condition == Condition::InputEmpty)
                        .ok_or("in a control table, when takes input-empty")?,
                ),
                Some(_) => return Err("in a control table, when takes input-empty".into()),
            };
            (steps, condition)
        }
        _ => return Err("expected an action, a list of steps, null or a mapping".into()),
    };
    if !steps.is_empty()
        && !owners
            .iter()
            .any(|owner| steps.iter().all(|step| owner.resolves(*step)))
    {
        return Err(format!(
            "no control that reads {} has all of these steps",
            id.name()
        ));
    }
    let (first, then) = match steps.split_first() {
        Some((first, then)) => (Some(*first), then),
        None => (None, &[][..]),
    };
    table::entry(spelling, (first, then), condition, None, Some(variables)).map(Item::Entry)
}

/// The action `name` of a control that reads table `id`.
fn action(id: TableId, owners: &[Owner], name: &str) -> Result<Action, String> {
    let place = format!("control table {}", id.name());
    if let Some(refusal) = crate::command::PluginCommandName::refused_in(name, &place) {
        return Err(refusal);
    }
    owners
        .iter()
        .flat_map(|owner| owner.actions().iter().copied())
        .find(|action| action.name() == name)
        .ok_or_else(|| {
            let mut names = owners
                .iter()
                .flat_map(|owner| owner.actions().iter().map(|action| action.name()))
                .collect::<Vec<_>>();
            names.sort_unstable();
            names.dedup();
            format!(
                "\"{}\" is no action of {}; its actions are {}",
                crate::keymap::pointer_tables::shown(name),
                id.name(),
                names.join(", ")
            )
        })
}

fn steps_of(id: TableId, owners: &[Owner], steps: &[Value]) -> Result<Vec<Action>, String> {
    if steps.is_empty() {
        return Err("a list of steps has at least one; write null to remove a key".into());
    }
    if steps.len() > table::MAX_STEPS {
        return Err(format!("an entry runs at most {} steps", table::MAX_STEPS));
    }
    steps
        .iter()
        .map(|step| match step {
            Value::String(name) => action(id, owners, name),
            Value::Mapping(members) if members.len() == 1 => match members.get("action") {
                Some(Value::String(name)) => action(id, owners, name),
                _ => Err("a step is the name of an action, or { action: NAME }".into()),
            },
            _ => Err("a step is the name of an action, or { action: NAME }".into()),
        })
        .collect()
}

/// The keys of a titled prefix, as control keys.
fn prefix(spelling: &str, variables: &Variables) -> Result<Vec<KeyStroke>, String> {
    if spelling
        .split_whitespace()
        .any(|word| word.starts_with("Any-"))
    {
        return Err("a title's keys are written without Any-".into());
    }
    let (sequence, _) = variables.parse(spelling)?;
    if sequence.as_slice().len() > table::MAX_SEQUENCE {
        return Err(format!(
            "a sequence has at most {} keys",
            table::MAX_SEQUENCE
        ));
    }
    Ok(sequence
        .as_slice()
        .iter()
        .map(|key| table::control_key(*key))
        .collect())
}

fn with_source(parsed: Parsed, source: usize) -> Parsed {
    match parsed {
        Parsed::Literal(mut entry) => {
            entry.source = Some(source);
            Parsed::Literal(entry)
        }
        Parsed::Variable(mut entry) => {
            entry.source = Some(source);
            Parsed::Variable(entry)
        }
    }
}

/// Whether the person wrote a built-in entry of the same table as it is
/// written: such an entry counts as built in.
fn same_as_built_in(id: TableId, parsed: &Parsed) -> bool {
    let table = TABLES.table(id);
    match parsed {
        Parsed::Literal(entry) => table.entries.iter().any(|built_in| {
            built_in.spelling == entry.spelling
                && built_in.action == entry.action
                && built_in.then == entry.then
                && built_in.condition == entry.condition
        }),
        Parsed::Variable(entry) => table.variables.iter().any(|built_in| {
            built_in.variable == entry.variable
                && built_in.action == entry.action
                && built_in.then == entry.then
                && built_in.condition == entry.condition
        }),
    }
}

/// The advice for a `null` on one exact key where the table and its
/// parents reach that key only through an `Any-` entry: the null leaves the
/// key with other modifiers held to that entry.
fn null_advice(id: TableId, parsed: &Parsed) -> Option<String> {
    let Parsed::Literal(entry) = parsed else {
        return None;
    };
    if entry.action.is_some() || entry.any || !entry.rest.is_empty() {
        return None;
    }
    let chain = TABLES.chain_from(id);
    let tables = chain.iter().map(|id| TABLES.table(*id)).collect::<Vec<_>>();
    if tables.iter().any(|table| {
        table
            .entries
            .iter()
            .any(|other| other.rest.is_empty() && !other.any && other.key == entry.key)
    }) {
        return None;
    }
    let any = tables.iter().find_map(|table| {
        table.entries.iter().find(|other| {
            other.rest.is_empty()
                && other.any
                && KeyMatch {
                    key: other.key,
                    any: true,
                }
                .matches(entry.key)
        })
    })?;
    Some(format!(
        "the built-in entry is {}, which still reaches {} with other modifiers held; write {}: null to remove it",
        any.spelling,
        entry.key.label(),
        any.spelling
    ))
}

/// Leaves out a title on keys that run something in its table, or that no
/// key of its table begins.
fn check_titles(person: &mut PersonTables, errors: &mut Vec<String>) {
    let mut kept = Vec::new();
    for title in std::mem::take(&mut person.titles) {
        let spelling = person.sources[title.source].1.clone();
        let path = key_path(title.table.name(), &spelling);
        let mut keys = TABLES
            .table(title.table)
            .entries
            .iter()
            .map(entry_keys)
            .collect::<Vec<_>>();
        keys.extend(
            person
                .entries()
                .filter(|(table, _)| *table == title.table)
                .map(|(_, entry)| entry_keys(entry)),
        );
        if keys.contains(&title.keys) {
            errors.push(format!(
                "{path}: a title goes on a prefix, and these keys run an entry"
            ));
            continue;
        }
        if !keys
            .iter()
            .any(|keys| keys.len() > title.keys.len() && keys.starts_with(&title.keys))
        {
            errors.push(format!(
                "{path}: no key of {} begins with these keys",
                title.table.name()
            ));
            continue;
        }
        kept.push(title);
    }
    person.titles = kept;
}

fn entry_keys(entry: &table::Entry) -> Vec<KeyStroke> {
    std::iter::once(entry.key)
        .chain(entry.rest.iter().map(|key| key.key))
        .collect()
}
