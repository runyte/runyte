// SPDX-License-Identifier: MPL-2.0
use std::{collections::BTreeMap, path::Path};

/// Decision 62: editing behavior belongs to mode properties. This inventory
/// retains role adapters and temporary restoration explicitly for stage 7b.
#[test]
fn remaining_editing_role_uses_have_reviewed_reasons() {
    fn scan(root: &Path, directory: &Path, found: &mut BTreeMap<(String, String), usize>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if !matches!(
                    path.file_name().unwrap().to_str(),
                    Some("tests" | "fixtures")
                ) {
                    scan(root, &path, found);
                }
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            let mut function = "<module>".to_owned();
            let mut test_attribute = false;
            let mut test_indent: Option<String> = None;
            for line in source.lines() {
                let trimmed = line.trim();
                if let Some(indent) = &test_indent {
                    if line == format!("{indent}}}") {
                        test_indent = None;
                    }
                    continue;
                }
                if matches!(trimmed, "#[cfg(test)]" | "#[test]") {
                    test_attribute = true;
                    continue;
                }
                if test_attribute {
                    if trimmed.starts_with("#[") {
                        continue;
                    }
                    test_attribute = false;
                    if trimmed.starts_with("mod ") || trimmed.contains("fn ") {
                        if line.contains('{') {
                            test_indent = Some(line[..line.len() - line.trim_start().len()].into());
                        }
                        continue;
                    }
                }
                if trimmed.starts_with("//") {
                    continue;
                }
                if let Some((_, declaration)) = line.split_once("fn ") {
                    function = declaration
                        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .next()
                        .unwrap()
                        .into();
                }
                let count = [
                    "Mode::Normal",
                    "Mode::Select",
                    "Mode::Insert",
                    "Mode::Replace",
                ]
                .iter()
                .map(|pattern| line.matches(pattern).count())
                .sum::<usize>();
                if count > 0 {
                    let file = path
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    *found.entry((file, function.clone())).or_default() += count;
                }
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut actual = BTreeMap::new();
    scan(root, &root.join("src"), &mut actual);
    let expected = include_str!("fixtures/keymap/editing-role-uses.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let columns = line.split('\t').collect::<Vec<_>>();
            assert_eq!(columns.len(), 4);
            assert!(
                columns[3].starts_with("role adapter:")
                    || columns[3].starts_with("temporary restore:"),
                "missing reviewed reason: {line}"
            );
            (
                (columns[0].to_owned(), columns[1].to_owned()),
                columns[2].parse::<usize>().unwrap(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        actual, expected,
        "audit new editing-role uses: execution behavior must read mode properties"
    );
}
