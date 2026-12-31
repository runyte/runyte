// SPDX-License-Identifier: MPL-2.0
//! Best-effort YAML mapping source locations, separate from configuration semantics.
use std::{cell::Cell, collections::BTreeMap, ops::ControlFlow};
use tree_house_bindings::{Input, Node, ParseOptions, Parser, RopeInput};

const MAX_BYTES: usize = 1024 * 1024;
/// What parsing one source may cost. A step is a hundred operations of the parser,
/// or one piece of the source that it reads, of at most a kilobyte. This limits
/// work rather than time, so that the same source has the same lines however busy
/// the machine is. The larger built-in preset, of 72 kB, takes fewer than a thousand.
const MAX_STEPS: usize = 16 * 1024;

/// Counts the pieces that the parser reads.
struct CountedInput<'a> {
    input: RopeInput<'a>,
    steps: &'a Cell<usize>,
}

impl<'a> Input for CountedInput<'a> {
    type Cursor = <RopeInput<'a> as Input>::Cursor;

    fn cursor_at(&mut self, offset: u32) -> &mut Self::Cursor {
        self.steps.set(self.steps.get() + 1);
        self.input.cursor_at(offset)
    }

    fn eq(&mut self, left: std::ops::Range<u32>, right: std::ops::Range<u32>) -> bool {
        self.input.eq(left, right)
    }
}

/// The line of each key path in `source`; of a key a mapping repeats, the
/// last.
pub(crate) fn mapping_locations(source: &str) -> BTreeMap<Vec<String>, usize> {
    mapping_lines(source)
        .into_iter()
        .filter_map(|(path, lines)| Some((path, *lines.last()?)))
        .collect()
}

/// Every line of each key path in `source`, in order: more than one where a
/// mapping repeats a key. Keys after nesting that is deeper than the grammar's
/// scanner can save may be missing.
pub(crate) fn mapping_lines(source: &str) -> BTreeMap<Vec<String>, Vec<usize>> {
    let mut result = BTreeMap::new();
    if source.len() > MAX_BYTES {
        return result;
    }
    let Ok(grammar) = tree_house_bindings::Grammar::try_from(super::scanner_guard::YAML) else {
        return result;
    };
    let mut parser = Parser::new();
    if parser.set_grammar(grammar).is_err() {
        return result;
    }
    let rope = ropey::Rope::from_str(source);
    let steps = Cell::new(0);
    let input = CountedInput {
        input: RopeInput::new(rope.slice(..)),
        steps: &steps,
    };
    let mut check = |_: &_| {
        steps.set(steps.get() + 1);
        if steps.get() > MAX_STEPS {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let Some(tree) = parser.parse_with_options(input, None, ParseOptions::new(&mut check)) else {
        return result;
    };
    let lines = source
        .bytes()
        .enumerate()
        .filter_map(|(i, b)| (b == b'\n').then_some(i))
        .collect::<Vec<_>>();
    fn visit(
        node: Node<'_>,
        source: &str,
        lines: &[usize],
        path: &mut Vec<String>,
        out: &mut BTreeMap<Vec<String>, Vec<usize>>,
        depth: usize,
    ) {
        if depth > 32 || out.len() >= 131_072 {
            return;
        }
        if matches!(node.kind(), "block_mapping_pair" | "flow_pair") {
            // A comment can stand between the key and its value.
            let mut parts = node
                .children()
                .filter(|child| child.is_named() && child.kind() != "comment");
            let Some(key) = parts.next() else {
                return;
            };
            let text = &source[key.start_byte() as usize..key.end_byte() as usize];
            let Ok(name) = serde_yaml::from_str::<String>(text) else {
                return;
            };
            path.push(name);
            out.entry(path.clone())
                .or_default()
                .push(lines.partition_point(|&i| i < key.start_byte() as usize) + 1);
            if let Some(value) = parts.next() {
                visit(value, source, lines, path, out, depth + 1);
            }
            path.pop();
        } else if !node.kind().contains("sequence") {
            for child in node.children().filter(Node::is_named) {
                visit(child, source, lines, path, out, depth + 1);
            }
        }
    }
    visit(
        tree.root_node(),
        source,
        &lines,
        &mut Vec::new(),
        &mut result,
        0,
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_has_its_lines_however_long_parsing_takes() {
        let source: String = (1..=20_000).map(|key| format!("k{key}: value\n")).collect();
        let locations = mapping_locations(&source);
        assert_eq!(locations.len(), 20_000);
        assert_eq!(locations[&vec!["k20000".to_owned()]], 20_000);
    }

    #[test]
    fn a_source_that_costs_too_much_has_no_lines() {
        let source = format!("key: [{}]", "a,".repeat(MAX_BYTES / 2 - 8));
        assert!(serde_yaml::from_str::<serde_yaml::Value>(&source).is_ok());
        assert!(source.len() <= MAX_BYTES);
        assert_eq!(mapping_locations(&source), BTreeMap::new());
    }

    #[track_caller]
    fn assert_lines(source: &str, expected: &[(&str, usize)]) {
        let lines = mapping_locations(source)
            .into_iter()
            .map(|(path, line)| (path.join("."), line))
            .collect::<BTreeMap<_, _>>();
        let expected = expected
            .iter()
            .map(|&(path, line)| (path.to_owned(), line))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(lines, expected, "{source}");
    }

    #[test]
    fn a_comment_after_a_key_is_not_its_value() {
        assert_lines(
            "keys:\n  bind: # my keys\n    normal:\n      F6: move-right\n",
            &[
                ("keys", 1),
                ("keys.bind", 2),
                ("keys.bind.normal", 3),
                ("keys.bind.normal.F6", 4),
            ],
        );
    }

    #[test]
    fn comment_lines_above_and_between_keys_leave_every_line_in_place() {
        assert_lines(
            "# top\nkeys:\n  # my keys\n\n  # and more\n  bind:\n    a: 1 # one\n    # two\n    b: 2\nlast: 3\n",
            &[
                ("keys", 2),
                ("keys.bind", 6),
                ("keys.bind.a", 7),
                ("keys.bind.b", 9),
                ("last", 10),
            ],
        );
    }

    #[test]
    fn a_key_before_deep_nesting_has_its_line() {
        for depth in [253, 254, 2_000] {
            let source = format!("a: 1\nb:\n  {}x\n", "- ".repeat(depth));
            assert_eq!(mapping_locations(&source)[&vec!["a".to_owned()]], 1);
        }
    }

    #[test]
    fn a_repeated_key_has_every_line() {
        let lines = mapping_lines("a:\n  b: 1\n  b: 2\nc: {d: 3, d: 4}\n");
        assert_eq!(lines[&vec!["a".to_owned(), "b".to_owned()]], [2, 3]);
        assert_eq!(lines[&vec!["c".to_owned(), "d".to_owned()]], [4, 4]);
        assert_eq!(
            mapping_locations("a:\n  b: 1\n  b: 2\n")[&vec!["a".to_owned(), "b".to_owned()]],
            3
        );
    }

    #[test]
    fn flow_mappings_anchors_and_empty_values_keep_their_lines() {
        assert_lines(
            "a: {b: 1, # one\n  c: {d: 2}}\ne: &anchor # two\n  f: 3\ng:\nh: # three\ni: [{j: 4}]\n",
            &[
                ("a", 1),
                ("a.b", 1),
                ("a.c", 2),
                ("a.c.d", 2),
                ("e", 3),
                ("e.f", 4),
                ("g", 5),
                ("h", 6),
                ("i", 7),
            ],
        );
    }
}
