// SPDX-License-Identifier: MPL-2.0

//! Absolute indentation uses explicit captures, independently of Enter hints.
use super::*;

pub const MAX_REINDENT_ROWS: usize = 16_384;
const MAX_WORK: usize = 262_144;

/// Answers from one tree revision. `None` preserves an unsupported, blank,
/// malformed or literal-content row instead of guessing its indentation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LineIndents {
    rows: Vec<(usize, Option<u16>)>,
    revision: SyntaxRevision,
    document: u64,
}

impl DocumentSyntax {
    pub fn line_indents(
        &self,
        text: &Text,
        registry: &Registry,
        rows: &[usize],
    ) -> Result<LineIndents, SyntaxError> {
        self.line_indents_with_budget(text, registry, rows, MAX_WORK)
    }

    fn line_indents_with_budget(
        &self,
        text: &Text,
        registry: &Registry,
        rows: &[usize],
        mut work: usize,
    ) -> Result<LineIndents, SyntaxError> {
        if text.len_bytes() > OUTLINE_SOURCE_LIMIT_BYTES {
            return Err(SyntaxError::DocumentTooLarge {
                len_bytes: text.len_bytes(),
            });
        }
        if rows.len() > MAX_REINDENT_ROWS {
            return Err(SyntaxError::IndentationLimit);
        }
        if rows.windows(2).any(|pair| pair[0] >= pair[1])
            || rows.last().is_some_and(|row| *row >= text.len_lines())
        {
            return Err(SyntaxError::InvalidIndentationRows);
        }
        let mut answers = Vec::with_capacity(rows.len());
        for &row in rows {
            let start = text.line_to_offset(row);
            let mut probe = start;
            let mut blank = true;
            for ch in text.line(row).chars().take(text.line_len(row)) {
                spend(&mut work)?;
                if !matches!(ch, ' ' | '\t') {
                    blank = false;
                    break;
                }
                probe += 1;
            }
            let answer = if blank {
                None
            } else {
                self.line_indent_at(text, registry, row, probe, &mut work)?
            };
            answers.push((row, answer));
        }
        Ok(LineIndents {
            rows: answers,
            revision: self.revision,
            document: self.document,
        })
    }

    fn line_indent_at(
        &self,
        text: &Text,
        registry: &Registry,
        row: usize,
        probe: Offset,
        work: &mut usize,
    ) -> Result<Option<u16>, SyntaxError> {
        let bytes = checked_range_to_bytes(text, SyntaxRange::new(probe, probe + 1)?)?;
        let layers = self.layers_covering(bytes.clone());
        let Some((depth, layer)) = layers.into_iter().enumerate().next_back() else {
            return Ok(None);
        };
        // An injected language has a host-owned indentation baseline.
        // Preserve it until that baseline is represented explicitly.
        if depth > 0 {
            return Ok(None);
        }
        let parser_language = self.syntax.layer(layer).language;
        let Some(IndentationCapability::Ready(query)) =
            registry.indentation_capability(parser_language)
        else {
            return Ok(None);
        };
        let scope = query.get_capture("indent.scope");
        let body = query.get_capture("indent.body");
        if scope.is_none() && body.is_none() {
            return Ok(None);
        }
        let Some(tree) = self.syntax.layer(layer).tree() else {
            return Ok(None);
        };
        if parse_error::node_has_parse_error(tree.root_node()) {
            return Ok(None);
        }
        let preserve = query.get_capture("indent.preserve");
        let continuation = query.get_capture("indent.continuation");
        let loader = |language| (language == parser_language).then_some(query);
        let mut iter =
            QueryMatchIter::<_, ()>::new(&self.syntax, rope_slice(text), loader, bytes.clone());
        let mut current_depth = 0usize;
        let mut levels = std::collections::HashSet::new();
        while let Some(event) = iter.next() {
            spend(work)?;
            let matched = match event {
                QueryMatchIterEvent::EnterInjection(_) => {
                    current_depth += 1;
                    continue;
                }
                QueryMatchIterEvent::ExitInjection { .. } => {
                    current_depth = current_depth.saturating_sub(1);
                    continue;
                }
                QueryMatchIterEvent::Match(matched)
                    if current_depth == depth && iter.current_language() == parser_language =>
                {
                    matched
                }
                QueryMatchIterEvent::Match(_) => continue,
            };
            for (capture, is_body, is_preserve, is_continuation) in [
                (scope, false, false, false),
                (body, true, false, false),
                (preserve, false, true, false),
                (continuation, false, false, true),
            ] {
                let Some(capture) = capture else { continue };
                for node in matched.nodes_for_capture(capture) {
                    spend(work)?;
                    if node.start_byte() > bytes.start || node.end_byte() <= bytes.start {
                        continue;
                    }
                    let from = checked_byte_to_char(text, node.start_byte() as usize)?;
                    let start_row = text.position_of(from).row;
                    if is_continuation {
                        if let Some(parent) = node.parent() {
                            let parent_start =
                                checked_byte_to_char(text, parent.start_byte() as usize)?;
                            if text.position_of(parent_start).row < start_row {
                                return Ok(None);
                            }
                        }
                        continue;
                    }
                    if is_preserve && start_row < row {
                        return Ok(None);
                    }
                    if is_preserve || (!is_body && start_row >= row) {
                        continue;
                    }
                    if !is_body && starts_with_closer(text, node, probe, work)? {
                        continue;
                    }
                    levels.insert((node.start_byte(), node.end_byte()));
                    if levels.len() > INDENT_LEVEL_LIMIT {
                        return Err(SyntaxError::IndentationLimit);
                    }
                }
            }
        }
        Ok(Some(levels.len() as u16))
    }

    pub fn resolve_line_indents<'a>(
        &self,
        answer: &'a LineIndents,
    ) -> Result<&'a [(usize, Option<u16>)], SyntaxError> {
        if answer.document != self.document {
            return Err(SyntaxError::ForeignDocument);
        }
        if answer.revision != self.revision {
            return Err(SyntaxError::StaleRevision {
                expected: answer.revision,
                actual: self.revision,
            });
        }
        Ok(&answer.rows)
    }
}

fn spend(work: &mut usize) -> Result<(), SyntaxError> {
    *work = work.checked_sub(1).ok_or(SyntaxError::IndentationLimit)?;
    Ok(())
}

fn starts_with_closer(
    text: &Text,
    node: &Node<'_>,
    probe: Offset,
    work: &mut usize,
) -> Result<bool, SyntaxError> {
    let Some(tail) = node.child(node.child_count().saturating_sub(1)) else {
        return Ok(false);
    };
    if tail.is_missing() {
        return Ok(false);
    }
    let from = checked_byte_to_char(text, tail.start_byte() as usize)?;
    let to = checked_byte_to_char(text, tail.end_byte() as usize)?;
    if from < probe || text.position_of(from).row != text.position_of(probe).row || to - from != 1 {
        return Ok(false);
    }
    if !matches!(text.char_at(from), Some('}' | ']' | ')' | '>')) {
        return Ok(false);
    }
    // Several closers on one row each close their own container. A statement
    // before a closer is still body content and keeps that container's level.
    for ch in text.rope().slice(probe..from).chars() {
        spend(work)?;
        if !matches!(ch, '}' | ']' | ')' | '>' | ' ' | '\t') {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answers(language: &str, source: &str) -> Vec<Option<u16>> {
        let registry = Registry::new();
        let language = registry.language_for_name(language).unwrap();
        let text = Text::from_str(source);
        let syntax = DocumentSyntax::new(&text, language, &registry).unwrap();
        let rows = (0..text.len_lines()).collect::<Vec<_>>();
        let answer = syntax.line_indents(&text, &registry, &rows).unwrap();
        syntax
            .resolve_line_indents(&answer)
            .unwrap()
            .iter()
            .map(|(_, level)| *level)
            .collect()
    }

    #[test]
    fn absolute_indent_distinguishes_closers_and_final_body_statements() {
        assert_eq!(
            answers(
                "rust",
                "fn f() {\nif ready {\nwork(); } else {\nwork();\n}}"
            ),
            vec![Some(0), Some(1), Some(2), Some(2), Some(0)]
        );
        assert_eq!(
            answers("json", "{\r\n\"a\": [\r\n1,\r\n2]\r\n}"),
            vec![Some(0), Some(1), Some(2), Some(2), Some(0)]
        );
    }

    #[test]
    fn absolute_indent_python_suites_do_not_indent_sibling_headers() {
        assert_eq!(
            answers("python", "if x:\n    a()\nelif y:\n    b()\nelse:\n    c()"),
            vec![Some(0), Some(1), Some(0), Some(1), Some(0), Some(1)]
        );
        assert_eq!(
            answers(
                "python",
                "try:\n    a()\nexcept Exception:\n    b()\nfinally:\n    c()"
            ),
            vec![Some(0), Some(1), Some(0), Some(1), Some(0), Some(1)]
        );
    }

    #[test]
    fn absolute_indent_preserves_literals_errors_and_unsupported_languages() {
        assert_eq!(
            answers("rust", "fn f() {\nlet s = r#\"hello\n   literal\n\"#;\n}"),
            vec![Some(0), Some(1), None, None, Some(0)]
        );
        assert_eq!(
            answers(
                "python",
                "if x:\n    s = \"\"\"hello\n    literal\n    \"\"\""
            ),
            vec![Some(0), Some(1), None, None]
        );
        assert!(
            answers("rust", "fn f() {\nlet x = ;\n}")
                .iter()
                .all(Option::is_none)
        );
        assert!(answers("yaml", "a:\n  b: c").iter().all(Option::is_none));
    }

    #[test]
    fn absolute_indent_models_containers_and_preserves_continuations() {
        assert_eq!(
            answers(
                "rust",
                "struct S { x: i32 }\nfn f(\nx: i32,\n) {\nlet s = S {\nx: 1,\n};\n}"
            ),
            vec![
                Some(0),
                Some(0),
                Some(1),
                Some(0),
                Some(1),
                Some(2),
                Some(1),
                Some(0)
            ]
        );
        assert_eq!(
            answers("rust", "enum E {\nA,\nB\n}"),
            vec![Some(0), Some(1), Some(1), Some(0)]
        );
        assert_eq!(
            answers("rust", "fn f() {\ncustom! {\n   arbitrary DSL\n}\n}"),
            vec![Some(0), Some(1), None, None, Some(0)]
        );
        assert_eq!(
            answers("python", "def f(\n    x,\n):\n    y = (\n      x\n    )"),
            vec![Some(0), Some(1), Some(0), Some(1), Some(2), Some(1)]
        );
    }

    #[test]
    fn absolute_indent_generic_closers_and_macro_definitions() {
        assert_eq!(
            answers("rust", "fn f<\nT,\n>() {}"),
            vec![Some(0), Some(1), Some(0)]
        );
        assert_eq!(
            answers("rust", "fn f() {\nlet x: Vec<\nVec<\ni32,\n>>;\n}"),
            vec![Some(0), Some(1), Some(2), Some(3), Some(1), Some(0)]
        );
        assert_eq!(
            answers(
                "rust",
                "macro_rules! m {\n    ($x:expr) => {\n        $x\n    };\n}"
            ),
            vec![Some(0), None, None, None, None]
        );
    }

    #[test]
    fn absolute_indent_preserves_detached_initializer_continuations() {
        assert_eq!(
            answers("rust", "fn f() {\n    let x =\n        value;\n}"),
            vec![Some(0), Some(1), None, Some(0)]
        );
        assert_eq!(answers("python", "x = \\\n    value"), vec![Some(0), None]);
    }

    #[test]
    fn absolute_indent_preserves_host_indentation_of_injected_code() {
        let source = "- item\n\n  ```rust\n  fn f() {\n      x();\n  }\n  ```\n";
        let registry = Registry::new();
        let language = registry.language_for_name("markdown").unwrap();
        let text = Text::from_str(source);
        let syntax = DocumentSyntax::new(&text, language, &registry).unwrap();
        let probe = source.find("x();").unwrap() as u32;
        assert!(syntax.layers_covering(probe..probe + 1).len() > 1);
        let result = syntax.line_indents(&text, &registry, &[3, 4, 5]).unwrap();
        assert_eq!(
            syntax.resolve_line_indents(&result).unwrap(),
            &[(3, None), (4, None), (5, None)]
        );
    }

    #[test]
    fn absolute_indent_bounds_and_revision_ownership_are_explicit() {
        let registry = Registry::new();
        let language = registry.language_for_name("rust").unwrap();
        let text = Text::from_str("fn f() {\n    a();\n}");
        let mut syntax = DocumentSyntax::new(&text, language, &registry).unwrap();
        assert_eq!(
            syntax.line_indents_with_budget(&text, &registry, &[1], 0),
            Err(SyntaxError::IndentationLimit)
        );
        assert_eq!(
            syntax.line_indents(&text, &registry, &[1, 0]),
            Err(SyntaxError::InvalidIndentationRows)
        );
        assert_eq!(
            syntax.line_indents(&text, &registry, &[3]),
            Err(SyntaxError::InvalidIndentationRows)
        );
        assert_eq!(
            syntax.line_indents(&text, &registry, &vec![0; MAX_REINDENT_ROWS + 1]),
            Err(SyntaxError::IndentationLimit)
        );
        let answer = syntax.line_indents(&text, &registry, &[1]).unwrap();
        let other = DocumentSyntax::new(&text, language, &registry).unwrap();
        assert_eq!(
            other.resolve_line_indents(&answer),
            Err(SyntaxError::ForeignDocument)
        );
        syntax.revision = SyntaxRevision(syntax.revision.get() + 1);
        assert!(matches!(
            syntax.resolve_line_indents(&answer),
            Err(SyntaxError::StaleRevision { .. })
        ));
    }
}
