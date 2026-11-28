// SPDX-License-Identifier: MPL-2.0
//! Configured key recordings. These are input, never action programs.
use crate::input::{KeyCode, KeyStroke};
use serde_yaml::{Mapping, Value};
use std::collections::BTreeMap;

pub const MAX_MACROS: usize = 256;
pub const MAX_KEYS: usize = 10_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Definition {
    pub keys: Vec<KeyStroke>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Binding {
    Named(String),
    Inline(Vec<KeyStroke>),
}

pub fn parse(source: &str) -> Result<Vec<KeyStroke>, String> {
    if source.len() > 1_048_576 {
        return Err("macro spelling exceeds 1 MiB".into());
    }
    let mut keys = Vec::new();
    let mut chars = source.chars();
    while let Some(ch) = chars.next() {
        if keys.len() == MAX_KEYS {
            return Err(format!("macro exceeds {MAX_KEYS} keys"));
        }
        let key = if ch == '<' {
            let mut token = String::new();
            loop {
                match chars.next() {
                    Some('>') => break,
                    Some(c) if !c.is_control() && token.len() < 128 => token.push(c),
                    _ => return Err("invalid or unterminated angle-bracket key".into()),
                }
            }
            if token == "lt" || token == "gt" {
                KeyStroke::char(if token == "lt" { '<' } else { '>' })
            } else {
                let mut expanded = String::new();
                let mut rest = token.as_str();
                loop {
                    let short = [
                        ("C-", "Ctrl-"),
                        ("A-", "Alt-"),
                        ("S-", "Shift-"),
                        ("D-", "Super-"),
                        ("Ctrl-", "Ctrl-"),
                        ("Alt-", "Alt-"),
                        ("Shift-", "Shift-"),
                        ("Super-", "Super-"),
                        ("Cmd-", "Cmd-"),
                        ("Hyper-", "Hyper-"),
                        ("Meta-", "Meta-"),
                    ]
                    .into_iter()
                    .find(|(prefix, _)| rest.starts_with(prefix));
                    if let Some((prefix, full)) = short {
                        expanded.push_str(full);
                        rest = &rest[prefix.len()..];
                    } else {
                        break;
                    }
                }
                expanded.push_str(match rest {
                    "lt" => "<",
                    "gt" => ">",
                    _ => rest,
                });
                KeyStroke::parse(&expanded)?
            }
        } else {
            if ch.is_control() {
                return Err("write control keys using angle-bracket notation".into());
            }
            KeyStroke::char(ch)
        };
        keys.push(key);
    }
    if keys.is_empty() {
        return Err("macro must contain at least one key".into());
    }
    Ok(keys)
}

pub fn print(keys: &[KeyStroke]) -> String {
    let mut text = String::new();
    for key in keys {
        match key.code {
            KeyCode::Char('<') if key.modifiers.is_empty() => text.push_str("<lt>"),
            KeyCode::Char(c)
                if key.modifiers.is_empty() && !c.is_whitespace() && !c.is_control() =>
            {
                text.push(c)
            }
            _ => {
                text.push('<');
                let spelling = key.to_string();
                if key.code == KeyCode::Char('>') || key.code == KeyCode::Char('<') {
                    text.push_str(&spelling[..spelling.len() - 1]);
                    text.push_str(if key.code == KeyCode::Char('<') {
                        "lt"
                    } else {
                        "gt"
                    });
                } else {
                    text.push_str(&spelling);
                }
                text.push('>');
            }
        }
    }
    text
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn definition(value: &Value) -> Result<Definition, String> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Record {
        keys: String,
        description: Option<String>,
    }
    let (source, description) = if let Some(source) = value.as_str() {
        (source.to_owned(), None)
    } else {
        let record: Record = serde_yaml::from_value(value.clone()).map_err(|e| e.to_string())?;
        (record.keys, record.description)
    };
    if description
        .as_ref()
        .is_some_and(|s| s.len() > 1024 || s.chars().any(char::is_control))
    {
        return Err(
            "macro description must be at most 1024 bytes without control characters".into(),
        );
    }
    Ok(Definition {
        keys: parse(&source)?,
        description,
    })
}

pub(super) fn compile(
    value: Option<&Value>,
    errors: &mut Vec<String>,
) -> BTreeMap<String, Definition> {
    let mut out = BTreeMap::new();
    let Some(value) = value else {
        return out;
    };
    let Some(map) = value.as_mapping() else {
        errors.push("keys.macros must be a mapping".into());
        return out;
    };
    if map.len() > MAX_MACROS {
        errors.push(format!("keys.macros exceeds {MAX_MACROS} definitions"));
        return out;
    }
    for (name, value) in map {
        let Some(name) = name.as_str().filter(|name| valid_name(name)) else {
            errors.push("macro name must be a portable file stem of at most 128 bytes".into());
            continue;
        };
        match definition(value) {
            Ok(definition) => {
                out.insert(name.into(), definition);
            }
            Err(error) => errors.push(format!("macro {name:?} rejected: {error}")),
        }
    }
    out
}

impl Definition {
    pub fn yaml(&self) -> Value {
        let mut map = Mapping::new();
        map.insert("keys".into(), print(&self.keys).into());
        if let Some(description) = &self.description {
            map.insert("description".into(), description.clone().into());
        }
        map.into()
    }
}
impl Binding {
    pub fn yaml(&self) -> Value {
        let (name, value) = match self {
            Self::Named(name) => ("macro", name.clone()),
            Self::Inline(keys) => ("macro-keys", print(keys)),
        };
        let mut map = Mapping::new();
        map.insert(name.into(), value.into());
        map.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bindings_reject_unknown_names_ui_owners_and_program_steps() {
        for source in [
            "bind: {normal: {F6: {macro: missing}}}",
            "bind: {normal: {F6: [{macro-keys: 'j'}]}}",
            "bind: {normal: {F6: {steps: [{macro-keys: 'j'}]}}}",
            "bind: {normal: {F6: {macro-keys: 'j', description: nope}}}",
            "bind: {list: {F6: {macro-keys: 'j'}}}",
        ] {
            let section: Value = serde_yaml::from_str(source).unwrap();
            let result =
                super::super::configured::compile(&section, super::super::default_keymap());
            assert!(!result.errors.is_empty(), "{source}");
            if source.contains("list:") {
                assert!(
                    result
                        .errors
                        .iter()
                        .any(|e| e.contains("single action in 0.5"))
                );
            }
        }
    }

    #[test]
    fn definitions_enforce_metadata_and_count_bounds_without_losing_valid_neighbors() {
        let mut map = Mapping::new();
        map.insert("good".into(), "j".into());
        for name in ["", ".hidden", "bad/name"] {
            map.insert(name.into(), "j".into());
        }
        let mut record = Mapping::new();
        record.insert("keys".into(), "j".into());
        record.insert("description".into(), "x".repeat(1025).into());
        map.insert("long-description".into(), record.into());
        let mut errors = Vec::new();
        let result = compile(Some(&Value::Mapping(map)), &mut errors);
        assert_eq!(result.len(), 1);
        assert!(result.contains_key("good"));
        assert_eq!(errors.len(), 4);
        let map: Mapping = (0..=MAX_MACROS)
            .map(|i| (format!("macro-{i}").into(), "j".into()))
            .collect();
        errors.clear();
        assert!(compile(Some(&map.into()), &mut errors).is_empty());
        assert!(errors[0].contains("256 definitions"));
    }

    #[test]
    fn compact_keys_round_trip_and_reject_bad_spellings() {
        for source in [
            "ihello<Esc>",
            "<Space><lt><C-w>j",
            "é🦀<Alt-x><Shift-Left><F12>",
            "<C-A-x>",
            "<C-lt><C-gt>>",
            "<Ctrl-A-lt><C-Alt-gt>",
        ] {
            let keys = parse(source).unwrap();
            assert_eq!(parse(&print(&keys)).unwrap(), keys);
        }
        for source in [
            "", "<", "<bad>", "<C-C-w>", "<S-x>", "hello\n", "<Esc", "<>",
        ] {
            assert!(parse(source).is_err(), "{source}");
        }
        assert!(parse(&"a".repeat(MAX_KEYS + 1)).is_err());
    }
}
