// SPDX-License-Identifier: MPL-2.0
//! SCAFFOLDING for sub-step 2e of the key tables plan (#329), test support
//! only: rewrites a document in the 0.5 format, with `modes` and
//! `keys.bind`, into one with `tables`, so that tests can prove that both
//! compile to the same keymap. Sub-step 2g deletes it with the old format.
//!
//! The rewrite works on values parsed by `serde_yaml`, the parser the editor
//! itself uses, so keys such as `y`, `n` and `on` stay strings; text is
//! written by the same library and read back to check that it parses to the
//! value meant. Comments and layout are not kept.
//!
//! Each table gets the mode properties of `modes.NAME` and then, under
//! `bind`, the keys of `keys.bind.NAME`. Tables come in the order of
//! `keys.bind`, which decides the order bindings are applied in, and then the
//! modes that have no keys, in the order of `modes`; the compiler reads
//! `modes` in no particular order. `tables` takes the place of the first of
//! `modes` and `keys` in the document, and a `keys` left with nothing is left
//! out.
use serde_yaml::{Mapping, Value};

/// What cannot be rewritten without a person deciding how.
#[derive(Debug, PartialEq)]
pub(crate) enum Refusal {
    /// The document has `tables` already.
    HasTables,
    /// The document, `modes`, `keys` or `keys.bind`, or one entry of them,
    /// is not a mapping. Path of the value.
    NotMapping(String),
    /// A mode has a property named `bind`, which `tables` gives the keys.
    BindProperty(String),
}

/// `document`, a whole configuration or preset, with `tables` in place of
/// `modes` and `keys.bind`. A document with neither is returned unchanged.
pub(crate) fn document(document: &Value) -> Result<Value, Refusal> {
    let members = match document {
        Value::Null => return Ok(Value::Null),
        Value::Mapping(members) => members,
        _ => return Err(Refusal::NotMapping("document".into())),
    };
    if members.contains_key("tables") {
        return Err(Refusal::HasTables);
    }
    let modes = match members.get("modes") {
        None => None,
        Some(Value::Mapping(modes)) => Some(modes),
        Some(_) => return Err(Refusal::NotMapping("modes".into())),
    };
    let bind = match members.get("keys") {
        None => None,
        Some(Value::Mapping(keys)) => match keys.get("bind") {
            None => None,
            Some(Value::Mapping(bind)) => Some(bind),
            Some(_) => return Err(Refusal::NotMapping("keys.bind".into())),
        },
        // Without `bind` there is nothing in `keys` to move.
        Some(_) => None,
    };
    if modes.is_none() && bind.is_none() {
        return Ok(document.clone());
    }
    let tables = tables(modes, bind)?;
    let mut rewritten = Mapping::new();
    let mut tables = Some(Value::Mapping(tables));
    for (name, value) in members {
        match name.as_str() {
            Some("modes") => {
                if let Some(tables) = tables.take() {
                    rewritten.insert("tables".into(), tables);
                }
            }
            Some("keys") if bind.is_some() => {
                if let Some(tables) = tables.take() {
                    rewritten.insert("tables".into(), tables);
                }
                let mut keys = value.as_mapping().cloned().unwrap_or_default();
                keys.remove("bind");
                if !keys.is_empty() {
                    rewritten.insert(name.clone(), keys.into());
                }
            }
            _ => {
                rewritten.insert(name.clone(), value.clone());
            }
        }
    }
    Ok(rewritten.into())
}

/// A bare `keys` section, as tests hand to a helper that stores it in
/// `Config.keys`, as the whole document it becomes: `keys` without `bind`,
/// and `tables`.
pub(crate) fn keys_section(section: &Value) -> Result<Value, Refusal> {
    let mut wrapped = Mapping::new();
    wrapped.insert("keys".into(), section.clone());
    document(&wrapped.into())
}

/// The tables of `modes` and `bind`.
fn tables(modes: Option<&Mapping>, bind: Option<&Mapping>) -> Result<Mapping, Refusal> {
    let properties = |name: &Value| -> Result<Mapping, Refusal> {
        let path = || format!("modes.{}", name.as_str().unwrap_or("?"));
        match modes.and_then(|modes| modes.get(name)) {
            None => Ok(Mapping::new()),
            Some(Value::Mapping(properties)) if properties.contains_key("bind") => {
                Err(Refusal::BindProperty(path()))
            }
            Some(Value::Mapping(properties)) => Ok(properties.clone()),
            Some(_) => Err(Refusal::NotMapping(path())),
        }
    };
    let mut tables = Mapping::new();
    for (name, keys) in bind.into_iter().flatten() {
        let mut table = properties(name)?;
        table.insert("bind".into(), keys.clone());
        tables.insert(name.clone(), table.into());
    }
    for name in modes.into_iter().flat_map(Mapping::keys) {
        if !tables.contains_key(name) {
            tables.insert(name.clone(), properties(name)?.into());
        }
    }
    Ok(tables)
}

/// [`document`] from text to text. The result is read back and must parse
/// to the rewritten value.
pub(crate) fn text(source: &str) -> Result<String, Refusal> {
    let value: Value = serde_yaml::from_str(source).expect("a YAML document");
    let rewritten = document(&value)?;
    let text = serde_yaml::to_string(&rewritten).expect("a value serde_yaml wrote");
    let reread: Value = serde_yaml::from_str(&text).expect("text serde_yaml wrote");
    assert_eq!(
        reread, rewritten,
        "the rewritten text reads back as written"
    );
    Ok(text)
}
