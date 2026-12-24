// SPDX-License-Identifier: MPL-2.0
//! Tables renamed in 0.6, and the configuration that still names them.
//!
//! The shared tables `modal-keys`, `insert-keys`, `git-browser-keys` and the
//! Vim preset's `git-browser-visual` were renamed, and every mode is named
//! after its buffer type and role: `normal` became `text-normal`, `directory`
//! became `directory-normal`. A configuration that names an old table under
//! `key-tables`, in `inherits` or `use-bindings`, or as a mode under
//! `buffer-types`, has that part left out, and each old name is reported once
//! with its new one. A buffer type is left out whole, so it keeps the preset's
//! modes. The rest of the configuration loads as it would without it. An old
//! name anywhere else is an unknown table like any other, and [`annotate`] adds
//! the new name to the message that reports it.
//!
//! Only table positions are renamed. `normal`, `select`, `insert` and
//! `replace` are still the role keywords: under `buffer-types`, as a
//! `mode-enter` argument and in `if: {mode: …}` they name a role, never a
//! table, so they are never reported there. The other old names are buffer
//! type names too, and stay valid wherever a buffer type is named.
use crate::config::Config;
use serde_yaml::{Mapping, Value};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Each old name, with the name it has now.
pub(crate) const RENAMED: [(&str, &str); 34] = [
    ("modal-keys", "modal"),
    // Its text editing keys are in text-typing since stage 4d.
    (
        "insert-keys",
        "typing, or text-typing for its text editing keys,",
    ),
    ("git-browser-keys", "git-lists"),
    ("git-browser-visual", "git-lists-visual"),
    ("normal", "text-normal"),
    ("select", "text-select"),
    ("insert", "text-insert"),
    ("replace", "text-replace"),
    ("directory", "directory-normal"),
    ("directory-tree", "directory-tree-normal"),
    ("terminal", "terminal-normal"),
    ("markdown", "markdown-normal"),
    ("git-conflict-markdown", "git-conflict-markdown-normal"),
    ("commit-message", "commit-message-normal"),
    ("diff", "diff-normal"),
    ("media", "media-normal"),
    ("pdf-pages", "pdf-pages-normal"),
    ("settings", "settings-normal"),
    ("help", "help-normal"),
    ("workspace-search", "workspace-search-normal"),
    ("git-conflict-file", "git-conflict-file-normal"),
    ("git-revision-diff", "git-revision-diff-normal"),
    ("git-status", "git-status-normal"),
    ("git-branches", "git-branches-normal"),
    ("git-worktrees", "git-worktrees-normal"),
    ("git-log", "git-log-normal"),
    ("git-network", "git-network-normal"),
    ("git-blame", "git-blame-normal"),
    ("git-stash", "git-stash-normal"),
    ("git-comparison", "git-comparison-normal"),
    ("git-conflicts", "git-conflicts-normal"),
    ("git-merge-review", "git-merge-review-normal"),
    ("git-merge-detail", "git-merge-detail-normal"),
    ("git-merge-input", "git-merge-input-normal"),
];

/// The old name `name` is, if it is one.
fn old(name: &str) -> Option<&'static str> {
    RENAMED
        .iter()
        .find(|(old, _)| *old == name)
        .map(|(old, _)| *old)
}

/// `config` without the parts that name a renamed table, and one message per
/// old name it used. Borrowed when it names none.
pub(super) fn left_out(config: &Config) -> (Cow<'_, Config>, Vec<String>) {
    if !names_any(config) {
        return (Cow::Borrowed(config), Vec::new());
    }
    // Each old name, with the places that named it, in the order found.
    let mut found = BTreeMap::<&'static str, Vec<String>>::new();
    let mut keys = config.keys.clone();
    let mut modes = config.table_properties.clone();
    if let Some(Value::Mapping(bind)) = keys
        .as_mut()
        .and_then(|keys| keys.as_mapping_mut())
        .and_then(|keys| keys.get_mut("bind"))
    {
        take_tables(bind, &mut found, super::table_section::table_path);
    }
    if let Some(Value::Mapping(modes)) = &mut modes {
        take_tables(modes, &mut found, super::table_section::table_path);
        for (name, properties) in modes.iter_mut() {
            let (Some(name), Value::Mapping(properties)) = (name.as_str(), properties) else {
                continue;
            };
            if let Some(parent) = properties
                .get("inherits")
                .and_then(Value::as_str)
                .and_then(old)
            {
                found
                    .entry(parent)
                    .or_default()
                    .push(super::table_section::property_path(name, "inherits"));
                properties.remove("inherits");
            }
            if let Some(Value::Sequence(imports)) = properties.get_mut("use-bindings") {
                let before = imports.len();
                imports.retain(|import| match import.as_str().and_then(old) {
                    Some(import) => {
                        found
                            .entry(import)
                            .or_default()
                            .push(super::table_section::property_path(name, "use-bindings"));
                        false
                    }
                    None => true,
                });
                if before != imports.len() && imports.is_empty() {
                    properties.remove("use-bindings");
                }
            }
        }
    }
    // A buffer type that names an old table goes back to the preset's modes
    // as a whole: what is left of its roles would assign the wrong modes.
    let mut buffer_types = config.buffer_types.clone();
    if let Some(Value::Mapping(kinds)) = &mut buffer_types {
        kinds.retain(|kind, modes| {
            let mut names = old_modes(modes);
            names.sort_unstable();
            names.dedup();
            for name in &names {
                found.entry(name).or_default().push(format!(
                    "buffer-types.{}",
                    kind.as_str().unwrap_or_default()
                ));
            }
            names.is_empty()
        });
    }
    if found.is_empty() {
        return (Cow::Borrowed(config), Vec::new());
    }
    let messages = RENAMED
        .iter()
        .filter_map(|(old, new)| {
            let mut places = found.remove(old)?;
            places.dedup();
            Some(format!(
                "{old} was renamed to {new} in 0.6; left out: {} (see \"Migrating to 0.6\" in the user guide)",
                places.join(", ")
            ))
        })
        .collect();
    let mut config = config.clone();
    config.keys = keys;
    config.table_properties = modes;
    config.buffer_types = buffer_types;
    (Cow::Owned(config), messages)
}

/// The old names a buffer type's modes use, in role order: the one mode of
/// the short form, or each role's.
fn old_modes(modes: &Value) -> Vec<&'static str> {
    match modes {
        Value::Mapping(roles) => roles
            .values()
            .filter_map(|mode| mode.as_str().and_then(old))
            .collect(),
        mode => mode.as_str().and_then(old).into_iter().collect(),
    }
}

/// Whether `config` names a renamed table where [`left_out`] looks, so that a
/// configuration naming none is not copied.
fn names_any(config: &Config) -> bool {
    fn tables(section: Option<&Value>) -> impl Iterator<Item = (&Value, &Value)> {
        section
            .and_then(Value::as_mapping)
            .into_iter()
            .flat_map(Mapping::iter)
    }
    let bind = config.keys.as_ref().and_then(|keys| keys.get("bind"));
    tables(config.buffer_types.as_ref()).any(|(_, modes)| !old_modes(modes).is_empty())
        || tables(bind)
            .chain(tables(config.table_properties.as_ref()))
            .any(|(name, _)| name.as_str().and_then(old).is_some())
        || tables(config.table_properties.as_ref()).any(|(_, properties)| {
            properties
                .get("inherits")
                .and_then(Value::as_str)
                .and_then(old)
                .is_some()
                || properties
                    .get("use-bindings")
                    .and_then(Value::as_sequence)
                    .into_iter()
                    .flatten()
                    .any(|import| import.as_str().and_then(old).is_some())
        })
}

/// Whether `error` is a message of [`left_out`]: a part of the configuration
/// that names a renamed table, reported and left out like a removed member.
/// `:write-config` writes such a file back as found rather than refusing it.
pub(crate) fn is_left_out_report(error: &str) -> bool {
    error.contains(" was renamed to ") && error.contains(" in 0.6; left out: ")
}

/// Adds the new name to each error that quotes an old one as a table, mode
/// or condition and is not already a message of [`left_out`]: a `mode-enter`
/// argument or a condition that names a renamed table is an unknown table, and
/// the person should learn why. A
/// quoted buffer type or role, such as `buffer type "directory"` or
/// `role "normal"`, is not an old table name.
pub(super) fn annotate(errors: &mut [String]) {
    for error in errors {
        if error.contains(" was renamed to ") {
            continue;
        }
        let renamed = RENAMED
            .iter()
            .filter(|(old, _)| {
                ["table", "mode", "condition"]
                    .iter()
                    .any(|what| error.contains(&format!("{what} \"{old}\"")))
            })
            .map(|(old, new)| format!("; {old} was renamed to {new} in 0.6"))
            .collect::<String>();
        error.push_str(&renamed);
    }
}

/// Removes the tables of `section` named after a renamed table; `path` says
/// where each was.
fn take_tables(
    section: &mut Mapping,
    found: &mut BTreeMap<&'static str, Vec<String>>,
    path: impl Fn(&str) -> String,
) {
    section.retain(|name, _| match name.as_str().and_then(old) {
        Some(name) => {
            found.entry(name).or_default().push(path(name));
            false
        }
        None => true,
    });
}
