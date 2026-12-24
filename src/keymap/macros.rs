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

/// A saved recording must survive compact printing and parsing unchanged.
pub fn recorded_definition(inputs: &[crate::input::InputEvent]) -> Result<Definition, String> {
    use crate::input::InputEvent;
    if inputs.len() > MAX_KEYS {
        return Err(format!("macro exceeds {MAX_KEYS} keys"));
    }
    let keys = inputs
        .iter()
        .map(|input| match input {
            InputEvent::Key(key) => Ok(*key),
            InputEvent::Text(_) => {
                Err("literal text or paste input cannot be represented as macro keys")
            }
            InputEvent::ClipboardPaste => {
                Err("clipboard paste input cannot be represented as macro keys")
            }
            InputEvent::Pointer(_) => Err("mouse input cannot be represented as macro keys"),
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(str::to_owned)?;
    let printed = print(&keys);
    let decoded = parse(&printed)?;
    if decoded != keys {
        return Err("recorded key cannot be represented without changing its identity".into());
    }
    Ok(Definition {
        keys,
        description: None,
    })
}

pub fn save_arguments(argument: &str) -> Result<(&str, Option<char>), String> {
    let mut parts = argument.trim().splitn(2, char::is_whitespace);
    let name = parts
        .next()
        .filter(|name| !name.is_empty())
        .ok_or("expected a macro name")?;
    if !valid_name(name) {
        return Err("macro name must be a portable file stem of at most 128 bytes".into());
    }
    let register = parts
        .next()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|source| {
            source
                .strip_prefix('@')
                .ok_or_else(|| "macro register must start with @".to_owned())
                .and_then(parse_register)
        })
        .transpose()?;
    Ok((name, register))
}

/// A single unmodified printable character in compact key notation.
pub fn parse_register(source: &str) -> Result<char, String> {
    let keys = parse(source)?;
    if let [key] = keys.as_slice()
        && key.modifiers.is_empty()
        && let KeyCode::Char(c) = key.code
        && !c.is_control()
    {
        return Ok(c);
    }
    Err("macro register must be one unmodified printable character".into())
}

pub enum CopySelection {
    Configured(String),
    Recorded {
        register: Option<char>,
        name: Option<String>,
    },
}

pub fn copy_arguments(argument: Option<&str>) -> Result<CopySelection, String> {
    let Some(argument) = argument.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(CopySelection::Recorded {
            register: None,
            name: None,
        });
    };
    let Some(recorded) = argument.strip_prefix('@') else {
        if !valid_name(argument) {
            return Err("expected a configured macro name or @register [name]".into());
        }
        return Ok(CopySelection::Configured(argument.into()));
    };
    let end = if recorded.starts_with('<') {
        recorded
            .find('>')
            .map(|end| end + 1)
            .ok_or("unterminated register key")?
    } else {
        recorded.find(char::is_whitespace).unwrap_or(recorded.len())
    };
    let register = parse_register(&recorded[..end])?;
    let rest = &recorded[end..];
    if rest.chars().next().is_some_and(|c| !c.is_whitespace()) {
        return Err("separate the register and macro name with whitespace".into());
    }
    let name = rest.trim();
    if !name.is_empty() && !valid_name(name) {
        return Err("copied macro name must be a portable file stem".into());
    }
    Ok(CopySelection::Recorded {
        register: Some(register),
        name: (!name.is_empty()).then(|| name.into()),
    })
}

pub fn register_selector(register: char) -> String {
    format!("@{}", print(&[KeyStroke::char(register)]))
}

pub fn recording_name(register: char) -> String {
    let literal = format!("macro-{register}");
    if valid_name(&literal) {
        literal
    } else {
        format!("macro-u{:04x}", register as u32)
    }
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
/// A self-contained configuration fragment for copying one named definition.
pub fn definition_yaml(name: &str, definition: &Definition) -> Result<String, String> {
    if !valid_name(name) {
        return Err("macro name must be a portable file stem of at most 128 bytes".into());
    }
    let mut macros = Mapping::new();
    macros.insert(name.into(), definition.yaml());
    let mut keys = Mapping::new();
    keys.insert("macros".into(), macros.into());
    let mut root = Mapping::new();
    root.insert("keys".into(), keys.into());
    serde_yaml::to_string(&root).map_err(|error| error.to_string())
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
            "key-tables: {text-normal: {bind: {F6: {macro: missing}}}}",
            "key-tables: {text-normal: {bind: {F6: [{macro-keys: 'j'}]}}}",
            "key-tables: {text-normal: {bind: {F6: {steps: [{macro-keys: 'j'}]}}}}",
            "key-tables: {text-normal: {bind: {F6: {macro-keys: 'j', description: nope}}}}",
            "key-tables: {list: {bind: {F6: {macro-keys: 'j'}}}}",
        ] {
            let config: crate::config::Config = serde_yaml::from_str(source).unwrap();
            let result = super::super::configured::compile_configuration(
                &config,
                super::super::default_keymap(),
            );
            assert!(!result.errors.is_empty(), "{source}");
            if source.contains("list:") {
                assert!(
                    result
                        .errors
                        .iter()
                        .any(|e| e.contains("bindings in list cannot run macros"))
                );
            }
        }
    }

    #[test]
    fn recorded_selectors_use_key_notation_and_portable_default_names() {
        for (selector, register, name) in [
            ("@a", 'a', "macro-a"),
            ("@@", '@', "macro-u0040"),
            ("@<Space>", ' ', "macro-u0020"),
            ("@<lt>", '<', "macro-u003c"),
            ("@<\u{00a0}>", '\u{00a0}', "macro-u00a0"),
            ("@<\u{3000}>", '\u{3000}', "macro-u3000"),
        ] {
            assert_eq!(register_selector(register), selector);
            assert_eq!(recording_name(register), name);
            assert!(matches!(copy_arguments(Some(selector)).unwrap(),
                CopySelection::Recorded { register: Some(r), name: None } if r == register));
            let saved = format!("custom {selector}");
            assert_eq!(save_arguments(&saved).unwrap(), ("custom", Some(register)));
            let named = format!("{selector} custom");
            assert!(matches!(copy_arguments(Some(&named)).unwrap(),
                CopySelection::Recorded { register: Some(r), name: Some(n) } if r == register && n == "custom"));
        }
        for invalid in [r#"@" ""#, "@<C-a>", "@<Enter>", "@ab", "@<Space>name"] {
            assert!(copy_arguments(Some(invalid)).is_err(), "{invalid}");
        }
    }

    #[test]
    fn copied_definition_loads_with_identical_keys_and_metadata() {
        let definition = Definition {
            keys: parse("ihello<Space><lt><Esc>").unwrap(),
            description: Some("A greeting".into()),
        };
        let yaml = definition_yaml("greeting", &definition).unwrap();
        let config: crate::config::Config = serde_yaml::from_str(&yaml).unwrap();
        let compiled = super::super::configured::compile_configuration(
            &config,
            super::super::default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(compiled.keymap.macros["greeting"], definition);
        assert!(definition_yaml("../bad", &definition).is_err());
    }

    #[test]
    fn recordings_refuse_non_key_events_and_lossy_key_identities() {
        use crate::input::{InputEvent, KeyCode, Modifiers, PointerEvent, PointerEventKind};
        for input in [
            InputEvent::Text("paste".into()),
            InputEvent::ClipboardPaste,
            InputEvent::Pointer(PointerEvent {
                kind: PointerEventKind::Moved,
                column: 0,
                row: 0,
                modifiers: Modifiers::NONE,
            }),
            InputEvent::Key(KeyStroke::new(KeyCode::Char('A'), Modifiers::SHIFT)),
        ] {
            assert!(recorded_definition(&[input]).is_err());
        }
        assert!(recorded_definition(&[]).is_err());
        assert!(
            recorded_definition(&vec![InputEvent::Key(KeyStroke::char('j')); MAX_KEYS + 1])
                .is_err()
        );
        let keys = parse("ihello<Space><lt><C-w><Esc>").unwrap();
        let inputs = keys
            .iter()
            .copied()
            .map(InputEvent::Key)
            .collect::<Vec<_>>();
        assert_eq!(recorded_definition(&inputs).unwrap().keys, keys);
        for argument in ["", "../escape", ".hidden", "okay ab", "okay a extra"] {
            assert!(save_arguments(argument).is_err(), "{argument}");
        }
        assert_eq!(save_arguments("greeting").unwrap(), ("greeting", None));
        assert_eq!(
            save_arguments("greeting @@").unwrap(),
            ("greeting", Some('@'))
        );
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
