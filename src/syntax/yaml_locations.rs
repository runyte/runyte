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

pub(crate) fn mapping_locations(source: &str) -> BTreeMap<Vec<String>, usize> {
    let mut result = BTreeMap::new();
    if source.len() > MAX_BYTES {
        return result;
    }
    let mut parser = Parser::new();
    if parser
        .set_grammar(
            tree_house_bindings::Grammar::try_from(tree_sitter_yaml::LANGUAGE)
                .expect("bundled YAML grammar ABI"),
        )
        .is_err()
    {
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
        out: &mut BTreeMap<Vec<String>, usize>,
        depth: usize,
    ) {
        if depth > 32 || out.len() >= 131_072 {
            return;
        }
        if matches!(node.kind(), "block_mapping_pair" | "flow_pair") {
            let Some(key) = node.named_child(0) else {
                return;
            };
            let text = &source[key.start_byte() as usize..key.end_byte() as usize];
            let Ok(name) = serde_yaml::from_str::<String>(text) else {
                return;
            };
            path.push(name);
            out.insert(
                path.clone(),
                lines.partition_point(|&i| i < key.start_byte() as usize) + 1,
            );
            if let Some(value) = node.named_child(1) {
                visit(value, source, lines, path, out, depth + 1);
            }
            path.pop();
        } else if !node.kind().contains("sequence") {
            for i in 0..node.named_child_count() {
                if let Some(child) = node.named_child(i) {
                    visit(child, source, lines, path, out, depth + 1);
                }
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
}
