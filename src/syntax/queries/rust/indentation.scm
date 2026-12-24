; SPDX-License-Identifier: MPL-2.0
; Runyte indentation query for tree-sitter-rust 0.24.2.
[(block) (declaration_list) (field_declaration_list) (match_block)] @indent.always
[(use_list) (arguments) (array_expression) (tuple_expression)] @indent.begin
["{" "(" "["] @indent.opener
(match_arm "=>" @indent.opener)
; Absolute indentation is independent of the newline hints above.
[(block) (declaration_list) (field_declaration_list) (match_block)
 (use_list) (arguments) (array_expression) (tuple_expression)
 (field_initializer_list) (enum_variant_list) (parameters)
 (ordered_field_declaration_list) (tuple_type) (type_arguments) (type_parameters)
 (parenthesized_expression) (array_type)] @indent.scope
[(string_literal) (raw_string_literal) (block_comment)] @indent.preserve
; Preserve unmodeled continuations and macro DSL content.
[(macro_definition) (token_tree) (token_tree_pattern) (where_clause) (binary_expression)
 (field_expression) (assignment_expression) (closure_parameters)] @indent.preserve
(let_declaration value: (_) @indent.continuation)
(return_expression (_) @indent.continuation)
