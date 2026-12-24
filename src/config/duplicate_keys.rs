// SPDX-License-Identifier: MPL-2.0
//! Keys written twice in one mapping of the key binding sections.
//!
//! `serde_yaml` refuses a whole document when a mapping repeats a key. In
//! `keys`, `key-tables`, `pointer`, `buffer-types` and the sections 0.6
//! removed, that would stop the configuration from loading for one mistake,
//! where every other mistake there drops only its own entry. These sections
//! are read here instead: a key that a mapping repeats is left out with every
//! one of its values, and noted with the path of the mapping, so that the
//! keymap reports it beside its other mistakes.
//!
//! Noting needs a [`collecting`] scope around the parse. Without one a
//! repeated key fails the parse as `serde_yaml` does, so that a document read
//! for another purpose, such as a settings write, never silently loses keys.
use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor,
};
use serde_yaml::{
    Mapping, Value,
    mapping::Entry,
    value::{Tag, TaggedValue},
};
use std::{cell::RefCell, collections::HashMap, fmt};

/// A key that one mapping has more than once.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Duplicate {
    /// The path of the mapping, from the top of the document.
    pub path: Vec<String>,
    /// The key as written.
    pub key: String,
    pub count: usize,
}

/// What one parse left out.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Found {
    pub duplicates: Vec<Duplicate>,
    /// Repeated keys left out past [`MAX_NOTED`], counted only.
    pub more: usize,
}

/// The repeated keys noted at most, per document. The keys are left out
/// whether or not they are noted.
const MAX_NOTED: usize = 256;

thread_local! {
    static NOTED: RefCell<Option<Found>> = const { RefCell::new(None) };
}

/// Puts back the scope that was open before, also when the parse panics.
struct Scope(Option<Option<Found>>);

impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(outer) = self.0.take() {
            NOTED.with(|noted| *noted.borrow_mut() = outer);
        }
    }
}

/// Runs `parse`, and returns with its result the keys it left out because a
/// mapping of a key binding section repeated them.
pub(crate) fn collecting<T>(parse: impl FnOnce() -> T) -> (T, Found) {
    let scope = Scope(Some(
        NOTED.with(|noted| noted.replace(Some(Found::default()))),
    ));
    let result = parse();
    let found = NOTED
        .with(|noted| noted.borrow_mut().take())
        .unwrap_or_default();
    drop(scope);
    (result, found)
}

/// How many repeated keys the open scope has noted and counted, if one is
/// open.
fn noted_counts() -> Option<(usize, usize)> {
    NOTED.with(|noted| {
        noted
            .borrow()
            .as_ref()
            .map(|found| (found.duplicates.len(), found.more))
    })
}

/// A whole document read leniently, as a preset file is: every mapping in it
/// leaves out the keys it repeats.
pub(crate) fn document(source: &str) -> Result<(Value, Found), serde_yaml::Error> {
    let (value, found) = collecting(|| {
        Lenient { path: Vec::new() }.deserialize(serde_yaml::Deserializer::from_str(source))
    });
    Ok((value?, found))
}

/// The reader of one section of the configuration, named `section` in it.
pub(crate) fn section<'de, D>(section: &str, deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: Deserializer<'de>,
{
    Lenient {
        path: vec![section.to_owned()],
    }
    .deserialize(deserializer)
    .map(Some)
}

/// One report line per repeated key, with the lines of the key where `source`
/// has them, in the order of those lines.
pub(crate) fn reports(found: &Found, source: &str) -> Vec<String> {
    if found.duplicates.is_empty() {
        return Vec::new();
    }
    let lines = crate::syntax::yaml_mapping_lines(source);
    let mut located = found
        .duplicates
        .iter()
        .map(|duplicate| {
            let mut path = duplicate.path.clone();
            path.push(duplicate.key.clone());
            // A key inside a list, or reached through an alias, has no
            // lines of its own.
            let lines = lines
                .get(&path)
                .filter(|lines| lines.len() == duplicate.count)
                .map(Vec::as_slice);
            (
                lines.and_then(|lines| lines.first().copied()),
                report(duplicate, lines),
            )
        })
        .collect::<Vec<_>>();
    // By the first line, so that a key inside a table comes where it is
    // written; one without lines keeps its place after them.
    located.sort_by_key(|(line, _)| line.unwrap_or(usize::MAX));
    let mut reports = Vec::with_capacity(located.len() + 1);
    for (_, report) in located {
        reports.push(report);
    }
    if found.more > 0 {
        reports.push(format!(
            "and {} more key{} written more than once in one mapping were left out",
            found.more,
            if found.more == 1 { "" } else { "s" }
        ));
    }
    reports
}

fn report(duplicate: &Duplicate, lines: Option<&[usize]>) -> String {
    let times = match duplicate.count {
        2 => "twice".to_owned(),
        count => format!("{count} times"),
    };
    let lines = lines
        .map(|lines| {
            let mut lines = lines.to_vec();
            lines.dedup();
            let lines = lines.iter().map(usize::to_string).collect::<Vec<_>>();
            match lines.split_last() {
                Some((only, [])) => format!(", on line {only}"),
                Some((last, rest)) => format!(", on lines {} and {last}", rest.join(", ")),
                None => String::new(),
            }
        })
        .unwrap_or_default();
    let left_out = match duplicate.count {
        2 => "both were left out".to_owned(),
        count => format!("all {count} were left out"),
    };
    let prefix = if duplicate.path.is_empty() {
        String::new()
    } else {
        format!("{}: ", duplicate.path.join("."))
    };
    format!(
        "{prefix}{} is written {times}{lines}; {left_out}",
        duplicate.key
    )
}

/// The text of a key, for its path and its report.
fn key_text(key: &Value) -> String {
    match key {
        Value::String(text) => text.clone(),
        Value::Mapping(_) | Value::Sequence(_) | Value::Tagged(_) => {
            "(a key that is not text)".to_owned()
        }
        other => serde_yaml::to_string(other)
            .map(|text| text.trim_end().to_owned())
            .unwrap_or_default(),
    }
}

/// A key whose value noted repeated keys, with the counts of noted and
/// counted ones before and after its value was read.
type Inner = (Value, (usize, usize), (usize, usize));

/// Reads any value as `serde_yaml::Value` does, except that a mapping leaves
/// out the keys it repeats.
struct Lenient {
    path: Vec<String>,
}

impl Lenient {
    fn child(&self, part: String) -> Self {
        let mut path = self.path.clone();
        path.push(part);
        Self { path }
    }
}

impl<'de> DeserializeSeed<'de> for Lenient {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Lenient {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("any YAML value")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_owned()))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        self.deserialize(deserializer)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        let mut sequence = Vec::new();
        while let Some(item) = items.next_element_seed(self.child(sequence.len().to_string()))? {
            sequence.push(item);
        }
        Ok(Value::Sequence(sequence))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Value, A::Error> {
        let mut mapping = Mapping::new();
        // How often each repeated key is written.
        let mut repeated: HashMap<Value, usize> = HashMap::new();
        // The notes made inside each value that has any, to take back with it.
        let mut inner: Vec<Inner> = Vec::new();
        while let Some(key) = entries.next_key_seed(self.child(String::new()))? {
            let before = noted_counts();
            let value = entries.next_value_seed(self.child(key_text(&key)))?;
            if let (Some(before), Some(after)) = (before, noted_counts())
                && after != before
            {
                inner.push((key.clone(), before, after));
            }
            match mapping.entry(key) {
                Entry::Vacant(entry) => {
                    entry.insert(value);
                }
                Entry::Occupied(entry) => {
                    *repeated.entry(entry.key().clone()).or_insert(1) += 1;
                }
            }
        }
        if repeated.is_empty() {
            return Ok(Value::Mapping(mapping));
        }
        // In the order of their first copies.
        let found = mapping
            .keys()
            .filter_map(|key| {
                repeated.get(key).map(|&count| Duplicate {
                    path: self.path.clone(),
                    key: key_text(key),
                    count,
                })
            })
            .collect::<Vec<_>>();
        mapping.retain(|key, _| !repeated.contains_key(key));
        let noted = NOTED.with(|noted| {
            let mut noted = noted.borrow_mut();
            let noted = noted.as_mut()?;
            // What is wrong inside a value that is left out anyway is not
            // reported as well.
            for (key, (before, more_before), (after, more_after)) in inner.iter().rev() {
                if repeated.contains_key(key) {
                    let after = (*after).min(noted.duplicates.len());
                    noted.duplicates.drain((*before).min(after)..after);
                    noted.more -= more_after - more_before;
                }
            }
            for duplicate in found {
                if noted.duplicates.len() < MAX_NOTED {
                    noted.duplicates.push(duplicate);
                } else {
                    noted.more += 1;
                }
            }
            Some(())
        });
        match noted {
            Some(()) => Ok(Value::Mapping(mapping)),
            None => {
                let first = repeated.keys().next().map(key_text).unwrap_or_default();
                Err(de::Error::custom(format!(
                    "duplicate entry with key {first:?}"
                )))
            }
        }
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<Value, A::Error> {
        let (tag, contents): (String, _) = data.variant()?;
        let value = contents.newtype_variant_seed(self)?;
        Ok(Value::Tagged(Box::new(TaggedValue {
            tag: Tag::new(tag),
            value,
        })))
    }
}

#[cfg(test)]
mod tests;
