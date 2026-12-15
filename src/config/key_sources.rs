// SPDX-License-Identifier: MPL-2.0
//! Locations captured with the accepted config text, never reread during discovery.
use serde_yaml::{Mapping, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Location {
    pub file: PathBuf,
    pub line: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct KeySources(pub BTreeMap<Vec<String>, Location>);

impl KeySources {
    /// Records where the `keys` members and the mode properties of `source`,
    /// a configuration or preset document read from `file`, are.
    ///
    /// The members of `tables` are recorded under the paths the compiler
    /// reads them by: `tables.NAME.bind.KEY` as `bind.NAME.KEY` and
    /// `tables.NAME.PROPERTY` as `modes.NAME.PROPERTY`, with the line of the
    /// entry in `tables`. [`crate::keymap::table_section::Format`] spells them
    /// for people again.
    pub(crate) fn merge(&mut self, source: &str, file: &Path) {
        let Ok(document) = serde_yaml::from_str::<Value>(source) else {
            return;
        };
        let positions = crate::syntax::yaml_mapping_locations(source);
        self.merge_sections(&document, &positions, file);
        self.merge_tables(&document, &positions, file);
    }

    /// The members of `tables`, after the `keys.bind` and `modes` they replace.
    fn merge_tables(
        &mut self,
        document: &Value,
        positions: &BTreeMap<Vec<String>, usize>,
        file: &Path,
    ) {
        let Some(tables) = document.get("tables").and_then(Value::as_mapping) else {
            return;
        };
        let line = |path: &[&str]| {
            (1..=path.len()).rev().find_map(|n| {
                let lookup = path[..n]
                    .iter()
                    .map(|&part| part.to_owned())
                    .collect::<Vec<_>>();
                positions.get(&lookup).copied()
            })
        };
        let mut record = |path: Vec<String>, line: Option<usize>| {
            self.0.insert(
                path,
                Location {
                    file: file.to_owned(),
                    line,
                },
            );
        };
        for (name, table) in tables {
            let (Some(name), Some(members)) = (name.as_str(), table.as_mapping()) else {
                continue;
            };
            for (member, value) in members {
                let Some(member) = member.as_str() else {
                    continue;
                };
                if member != "bind" {
                    record(
                        vec!["modes".into(), name.into(), member.into()],
                        line(&["tables", name, member]),
                    );
                    continue;
                }
                record(vec!["bind".into()], line(&["tables"]));
                record(
                    vec!["bind".into(), name.into()],
                    line(&["tables", name, "bind"]),
                );
                for key in value.as_mapping().into_iter().flat_map(Mapping::keys) {
                    if let Some(key) = key.as_str() {
                        record(
                            vec!["bind".into(), name.into(), key.into()],
                            line(&["tables", name, "bind", key]),
                        );
                    }
                }
            }
        }
    }

    fn merge_sections(
        &mut self,
        document: &Value,
        positions: &BTreeMap<Vec<String>, usize>,
        file: &Path,
    ) {
        let value = document.get("keys").unwrap_or(&Value::Null);
        if let Some(modes) = document.get("modes").and_then(Value::as_mapping) {
            for (name, properties) in modes {
                let (Some(name), Some(properties)) = (name.as_str(), properties.as_mapping())
                else {
                    continue;
                };
                for (property, _) in properties {
                    let Some(property) = property.as_str() else {
                        continue;
                    };
                    let path = vec!["modes".into(), name.into(), property.into()];
                    let line = positions
                        .get(&path)
                        .copied()
                        .or_else(|| positions.get(&path[..2]).copied());
                    self.0.insert(
                        path,
                        Location {
                            file: file.to_owned(),
                            line,
                        },
                    );
                }
            }
        }
        if value.is_null() {
            return;
        }
        fn apply(
            out: &mut KeySources,
            value: &Value,
            path: &mut Vec<String>,
            levels: usize,
            positions: &BTreeMap<Vec<String>, usize>,
            file: &Path,
        ) {
            let mut lookup = vec!["keys".to_owned()];
            lookup.extend(path.clone());
            let line = (0..=lookup.len())
                .rev()
                .find_map(|n| positions.get(&lookup[..n]).copied());
            if levels == 0 || !value.is_mapping() {
                let removed = out
                    .0
                    .range(path.clone()..)
                    .take_while(|(p, _)| p.starts_with(path))
                    .map(|(p, _)| p.clone())
                    .collect::<Vec<_>>();
                for key in removed {
                    out.0.remove(&key);
                }
            }
            out.0.insert(
                path.clone(),
                Location {
                    file: file.to_owned(),
                    line,
                },
            );
            if levels > 0
                && let Some(mapping) = value.as_mapping()
            {
                for (k, v) in mapping {
                    if let Some(k) = k.as_str() {
                        path.push(k.into());
                        apply(out, v, path, levels - 1, positions, file);
                        path.pop();
                    }
                }
            }
        }
        if let Some(mapping) = value.as_mapping() {
            for (k, v) in mapping {
                if let Some(k) = k.as_str() {
                    let levels = match k {
                        "scopes" => 3,
                        "bind" | "ui" => 2,
                        "rebind" | "pointer" | "macros" => 1,
                        _ => 0,
                    };
                    apply(self, v, &mut vec![k.into()], levels, positions, file);
                }
            }
        } else {
            self.0.clear();
        }
    }
    pub fn location(&self, path: &[String]) -> Option<&Location> {
        self.0.get(path)
    }
}
