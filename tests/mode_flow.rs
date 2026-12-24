// SPDX-License-Identifier: MPL-2.0
use runyte::{
    command::Mode,
    config::Config,
    keymap::{KeySequence, Lookup, configured, default_keymap},
};

fn compile(source: &str) -> configured::CompiledKeymap {
    let config: Config = serde_yaml::from_str(source).unwrap();
    configured::compile_configuration(&config, default_keymap())
}
fn accepts(program: &str) {
    let result = compile(&format!(
        "key-tables:\n  text-normal:\n    bind:\n      F6: {program}\n"
    ));
    assert!(result.errors.is_empty(), "{program}: {:?}", result.errors);
}
fn rejects(program: &str, detail: &str) {
    let result = compile(&format!(
        "key-tables:\n  text-normal:\n    bind:\n      F6: {program}\n      F7: yank\n"
    ));
    assert!(
        result.errors.iter().any(|e| e.contains(detail)),
        "{program}: {:?}",
        result.errors
    );
    assert!(matches!(
        result
            .keymap
            .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()),
        Lookup::NoMatch
    ));
    assert!(matches!(
        result
            .keymap
            .lookup(Mode::Normal, &KeySequence::parse("F7").unwrap()),
        Lookup::Exact(_)
    ));
}

#[test]
fn mode_entry_changes_admission_for_the_remaining_program() {
    accepts("[{action: mode-enter, arg: insert}, insert-newline]");
    accepts("[{action: mode-enter, arg: insert}, insert-newline]");
    rejects(
        "[insert-newline, {action: mode-enter, arg: insert}]",
        "step 1",
    );
    rejects(
        "[{action: mode-enter, arg: normal}, insert-newline]",
        "step 2",
    );
}

#[test]
fn conditional_joins_validate_every_reachable_tail() {
    accepts(
        "[{if: recording-macro, then: [{action: mode-enter, arg: insert}], else: [{action: mode-enter, arg: insert}]}, insert-newline]",
    );
    rejects(
        "[{if: recording-macro, then: [{action: mode-enter, arg: insert}], else: []}, insert-newline]",
        "step 2",
    );
    accepts("{if: {mode: insert}, then: [insert-newline], else: [yank]}");
    rejects(
        "{if: recording-macro, then: [insert-newline], else: [yank]}",
        "step 1.then.1",
    );
}

#[test]
fn history_restoration_requires_normalization_before_a_mode_specific_tail() {
    for restore in [
        "selection-undo",
        "selection-redo",
        "syntax-shrink-selection",
    ] {
        rejects(&format!("[{restore}, insert-newline]"), "step 2");
        accepts(&format!(
            "[{restore}, {{action: mode-enter, arg: insert}}, insert-newline]"
        ));
    }
}

#[test]
fn public_program_schema_is_strict_and_nonfatal() {
    for step in [
        "mode-enter",
        "{action: mode-enter, arg: list}",
        "{action: mode-enter, arg: missing}",
        "{if: {mode: missing}, then: [yank], else: []}",
        "{if: {mode: normal}, then: [], else: []}",
        "{action: yank, temporary: false}",
    ] {
        rejects(step, "F6");
    }
    accepts("{action: mode-enter, arg: normal, temporary: false}");
    accepts("{if: recording-macro, then: [yank], else: []}");
}

#[test]
fn role_conditions_include_inherited_named_submodes() {
    let result = compile(
        "key-tables:\n  custom-normal:\n    inherits: text-normal\n    bind:\n      F6: [{action: mode-enter, arg: custom-select}, {if: {mode: select}, then: [yank], else: [insert-newline]}]\n  custom-select: {inherits: text-select}\nbuffer-types:\n  text: {normal: custom-normal, select: text-select, insert: text-insert, replace: text-replace}\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let result = compile(
        "key-tables:\n  custom-normal:\n    inherits: text-normal\n    bind:\n      F6: [{action: mode-enter, arg: select}, {if: {mode: custom-select}, then: [insert-newline], else: [yank]}]\n  custom-select: {inherits: text-select}\nbuffer-types:\n  text: {normal: custom-normal, select: text-select, insert: text-insert, replace: text-replace}\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn history_keeps_the_saved_temporary_return_mode() {
    let result = compile(
        "key-tables:\n  text-insert:\n    bind:\n      F6: {action: mode-enter, arg: select, temporary: true}\n  text-select:\n    bind:\n      F7: select-all\n  text-normal:\n    bind:\n      F8: [selection-undo, {if: {mode: select}, then: [move-word-forward], else: []}]\n",
    );
    assert!(
        result
            .errors
            .iter()
            .any(|e| e.contains("F8") && e.contains("step 2.then.1")),
        "{:?}",
        result.errors
    );
}

#[test]
fn changing_buffer_type_rechecks_named_conditions() {
    let result = compile(
        "editor: {scratch_markdown: false}\nkey-tables:\n  directory-normal:\n    bind:\n      F6: [new-buffer, {if: {mode: directory-normal}, then: [], else: [insert-newline]}]\n      F7: [show-help, move-file-end]\n",
    );
    assert!(
        result
            .errors
            .iter()
            .any(|e| e.contains("F6") && e.contains("step 2.else.1")),
        "{:?}",
        result.errors
    );
    assert!(
        !result.errors.iter().any(|e| e.contains("F7")),
        "{:?}",
        result.errors
    );
}

#[test]
fn temporary_return_is_applied_before_action_admission() {
    accepts("[{action: mode-enter, arg: insert, temporary: true}, move-word-forward]");
    rejects(
        "[{action: mode-enter, arg: insert, temporary: true}, insert-newline]",
        "step 2",
    );
    accepts("[{action: mode-enter, arg: select, temporary: true}, yank]");
}

#[test]
fn completed_inheritance_tables_include_removals_before_flow_validation() {
    let good = compile(
        "key-tables:\n  parent: {bind: {F6: insert-newline}}\n  child: {inherits: parent, bind: {F6: null, Enter: null, Tab: null, S-Tab: null}}\nbuffer-types:\n  text: {normal: child, select: text-select, insert: parent, replace: text-replace}\nkeys:\n  preset: null\n",
    );
    // This graph still inherits other Insert defaults, so the graph as a whole
    // may be restored, but the removed authored F6 must never cause an error.
    assert!(
        !good.errors.iter().any(|e| e.contains("F6")),
        "{:?}",
        good.errors
    );
    let bad = compile(
        "key-tables:\n  parent: {bind: {F6: insert-newline}}\n  text-normal: {bind: {F7: yank}}\n  child: {inherits: parent}\nbuffer-types:\n  text: {normal: child, select: text-select, insert: parent, replace: text-replace}\nkeys:\n  preset: null\n",
    );
    assert!(
        bad.errors
            .iter()
            .any(|e| e.contains("F6") && e.contains("child") && e.contains("text")),
        "{:?}",
        bad.errors
    );
}

#[test]
fn tree_early_dispatch_preserves_the_temporary_gesture() {
    let result = compile(
        "key-tables:\n  directory-tree-normal:\n    bind:\n      F6: [{action: mode-enter, arg: select, temporary: true}, directory-tree-down, {if: {mode: select}, then: [directory-tree-down], else: [insert-newline]}]\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn scratch_buffer_preserves_the_editing_role() {
    let result = compile(
        "key-tables:\n  text-normal:\n    bind:\n      F6: [{action: mode-enter, arg: select}, new-buffer, {if: {mode: select}, then: [yank], else: [insert-newline]}]\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn unreachable_named_entry_does_not_activate_its_table() {
    let result = compile(
        "key-tables:\n  text-normal:\n    bind:\n      F6: {if: {mode: insert}, then: [{action: mode-enter, arg: unreachable}], else: []}\n  unreachable:\n    display-name: UNREACHABLE\n    bind:\n      F7: insert-newline\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn scope_conditions_are_checked_only_on_reachable_paths() {
    let result = compile(
        "key-tables:\n  text-normal:\n    bind:\n      F6: {if: {mode: directory-tree-normal}, then: [{if: tree-entry-is-directory, then: [directory-tree-down], else: []}], else: [yank]}\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn context_only_actions_remain_configurable() {
    for action in [
        "override-setting-language",
        "override-setting-pattern",
        "remove-setting-override",
    ] {
        let result = compile(&format!(
            "key-tables:\n  settings-normal:\n    bind:\n      F6: {action}\n"
        ));
        assert!(result.errors.is_empty(), "{action}: {:?}", result.errors);
    }
}

#[test]
fn scratch_markdown_destination_is_included_in_branch_analysis() {
    let result = compile(
        "key-tables:\n  directory-normal:\n    bind:\n      F6: [new-buffer, {if: {mode: markdown-normal}, then: [insert-newline], else: [yank]}]\n",
    );
    assert!(
        result
            .errors
            .iter()
            .any(|e| e.contains("F6") && e.contains("step 2.then.1")),
        "{:?}",
        result.errors
    );
}

#[test]
fn tree_focus_discards_a_cross_view_temporary_origin_for_the_next_key() {
    let result = compile(
        "key-tables:\n  custom-normal:\n    inherits: text-normal\n    bind:\n      F6: [{action: mode-enter, arg: select, temporary: true}, directory-tree-focus]\n  directory-tree-normal:\n    bind:\n      F7: {if: {mode: custom-normal}, then: [insert-newline], else: [directory-tree-down]}\nbuffer-types:\n  text: custom-normal\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn operand_completion_keeps_the_temporary_mode_until_the_next_step() {
    accepts(
        "[{action: mode-enter, arg: select, temporary: true}, find-next-char, {if: {mode: select}, then: [yank], else: [insert-newline]}]",
    );
}

#[test]
fn counted_file_boundary_joins_counted_and_uncounted_restoration() {
    rejects(
        "[{action: mode-enter, arg: select, temporary: true}, move-file-start, {if: {mode: select}, then: [yank], else: [insert-newline]}]",
        "step 3.else.1",
    );
}

#[test]
fn same_view_reopening_does_not_recreate_a_consumed_gesture() {
    let result = compile(
        "key-tables:\n  help-normal:\n    bind:\n      F5: {action: mode-enter, arg: custom-help}\n  custom-help:\n    inherits: help-normal\n    bind:\n      F6: [{action: mode-enter, arg: select, temporary: true}, show-help, move-right, {if: {mode: custom-help}, then: [insert-newline], else: [yank]}]\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn legacy_maps_keep_starting_mode_admission_without_a_graph() {
    let base = runyte::keymap::Keymap::new(Vec::new()).unwrap();
    for program in [
        "insert-newline",
        "{action: mode-enter, arg: normal}",
        "{if: {mode: normal}, then: [yank], else: []}",
    ] {
        let section = serde_yaml::from_str(&format!(
            "key-tables:\n  text-normal:\n    bind:\n      F6: {program}\n      F7: yank\n"
        ))
        .unwrap();
        let result = configured::compile_configuration(&section, &base);
        assert!(!result.errors.is_empty(), "{program}");
        assert!(matches!(
            result
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F6").unwrap()),
            Lookup::NoMatch
        ));
        assert!(matches!(
            result
                .keymap
                .lookup(Mode::Normal, &KeySequence::parse("F7").unwrap()),
            Lookup::Exact(_)
        ));
    }
}

#[test]
fn standalone_program_does_not_inherit_removed_temporary_origins() {
    let result = compile(
        "keys:\n  preset: null\nkey-tables:\n  common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-normal:\n    bind:\n      F5: open-command-palette\n  text-select:\n    bind:\n      F6: [move-right, {if: {mode: select}, then: [yank], else: [insert-newline]}]\n",
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
}

#[test]
fn buffer_type_guards_narrow_reachable_conditions_and_actions() {
    accepts(
        "{if: {buffer-type: directory-tree}, then: [{if: tree-entry-expanded, then: [directory-tree-collapse], else: []}], else: [yank]}",
    );
    rejects(
        "{if: {buffer-type: text}, then: [{if: tree-entry-expanded, then: [yank], else: []}], else: [yank]}",
        "condition is unavailable",
    );
    for condition in [
        "{buffer-type: unknown}",
        "{buffer-type: 1}",
        "{buffer-type: null}",
        "{buffer-type: text, mode: normal}",
    ] {
        let result = compile(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: {{if: {condition}, then: [yank], else: []}}}}}}}}"
        ));
        assert!(!result.errors.is_empty(), "{condition}");
    }
}

#[test]
fn selection_conditions_reject_non_text_owners_but_allow_generated_text() {
    for owner in [
        "media-normal",
        "directory-tree-normal",
        "session-manager",
        "list",
    ] {
        for condition in ["selection-has-text", "multiple-selections"] {
            let result = compile(&format!(
                "key-tables: {{{owner}: {{bind: {{F6: {{if: {condition}, then: [yank], else: []}}}}}}}}"
            ));
            assert!(!result.errors.is_empty(), "{owner}: {condition}");
        }
    }
    for owner in [
        "text-normal",
        "markdown-normal",
        "help-normal",
        "settings-normal",
        "terminal-normal",
        "directory-normal",
    ] {
        let result = compile(&format!(
            "key-tables: {{{owner}: {{bind: {{F6: {{if: selection-has-text, then: [yank], else: []}}}}}}}}"
        ));
        assert!(result.errors.is_empty(), "{owner}: {:?}", result.errors);
    }
}

#[test]
fn a_step_that_continues_on_failure_leaves_the_mode_it_started_in_too() {
    let tail = "{if: {mode: select}, then: [yank], else: [insert-newline]}";
    for search in ["action: search", "action: search, arg: zz"] {
        accepts(&format!("[{{{search}}}, {tail}]"));
        accepts(&format!(
            "[{{{search}, continue-on-failure: false}}, {tail}]"
        ));
        rejects(
            &format!("[{{{search}, continue-on-failure: true}}, {tail}]"),
            "step 2.else.1: insert-newline is unavailable in",
        );
        // However far away the step is.
        rejects(
            &format!(
                "[{{if: read-only, then: [], else: [{{{search}, continue-on-failure: true}}]}}, yank, {tail}]"
            ),
            "step 3.else.1: insert-newline is unavailable in",
        );
        for tail in [
            "{action: mode-enter, arg: insert}, insert-newline",
            "{if: {mode: select}, then: [yank], else: [select-all]}",
        ] {
            accepts(&format!(
                "[{{{search}, continue-on-failure: true}}, {tail}]"
            ));
        }
    }
    // The last step has nothing after it to run.
    accepts("{action: search, arg: zz, continue-on-failure: true}");
    rejects(
        "[{action: mode-enter, arg: insert, continue-on-failure: true}, insert-newline]",
        "step 2: insert-newline is unavailable in",
    );
}

#[test]
fn a_failure_in_a_temporary_mode_may_have_ended_it() {
    // Select lines, which is temporary, and press F6. The search ends that and
    // finds nothing.
    let tail = "{if: {mode: select}, then: [yank], else: [insert-newline]}";
    for (option, accepted) in [("", true), (", continue-on-failure: true", false)] {
        let result = compile(&format!(
            "key-tables: {{text-select: {{bind: {{F6: [{{action: search, arg: zz{option}}}, {tail}]}}}}}}"
        ));
        assert_eq!(result.errors.is_empty(), accepted, "{:?}", result.errors);
    }
}

#[test]
fn a_completion_program_follows_failures_of_its_own_steps_only() {
    let compiled = |after_each: &str, binding: &str| {
        compile(&format!(
            "key-tables:\n  text-normal: {{bind: {{F6: {{action: mode-enter, arg: waiting}}}}}}\n  waiting: {{after-each: [{after_each}], bind: {{F7: {binding}}}}}\n"
        ))
        .errors
    };
    let search = "{action: search, arg: zz, continue-on-failure: true}";
    let tail = "{if: {mode: select}, then: [yank], else: [insert-newline]}";
    let errors = compiled(&format!("{search}, {tail}"), "yank");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("step after-each.2.else.1: insert-newline")),
        "{errors:?}"
    );
    assert!(compiled(&format!("{{action: search, arg: zz}}, {tail}"), "yank").is_empty());
    // A match leaves the mode, and the program does not run after a failure.
    let errors = compiled("insert-newline", &format!("[{search}, yank]"));
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!compiled("insert-newline", "yank").is_empty());
}

#[test]
fn a_list_step_that_continues_on_failure_keeps_the_list_reachable() {
    let compiled = |program: &str| {
        compile(&format!(
            "key-tables: {{list: {{bind: {{F6: {program}}}}}}}"
        ))
        .errors
    };
    // Once the list has closed, its actions are impossible.
    assert!(!compiled("[list-close, list-next]").is_empty());
    assert!(!compiled("[list-accept, view-align-center, list-previous]").is_empty());
    for program in [
        "[{action: list-close, continue-on-failure: true}, list-next]",
        "[{action: list-accept, continue-on-failure: true}, list-previous]",
        "[list-accept, {action: view-align-center, continue-on-failure: true}, list-previous]",
    ] {
        let errors = compiled(program);
        assert!(errors.is_empty(), "{program}: {errors:?}");
    }
    assert!(
        !compiled("[{action: list-close, continue-on-failure: true}, insert-newline]").is_empty()
    );
}

#[test]
fn buffer_guard_follows_a_programs_focus_destination() {
    accepts(
        "[directory-tree-focus, {if: {buffer-type: directory-tree}, then: [{if: tree-entry-expanded, then: [directory-tree-collapse], else: [directory-tree-expand]}], else: [insert-newline]}]",
    );
}

#[test]
fn list_owners_accept_programs_of_their_own_actions() {
    for owner in ["list", "session-manager"] {
        for value in [
            "list-next",
            "{action: list-next}",
            "null",
            "[list-next]",
            "[list-next, list-previous]",
            "[list-accept, list-next]",
            "{steps: [list-next], description: Next row}",
            "{action: list-next, count: 2}",
            "{action: list-page-up, count: 2, continue-on-failure: true}",
            "{if: register-empty, then: [list-next], else: [list-previous]}",
            "[{if: recording-macro, then: [], else: [list-next]}, list-accept]",
            "{if: list-filter-empty, then: [list-close], else: [list-clear-filter]}",
        ] {
            let result = compile(&format!(
                "key-tables: {{{owner}: {{bind: {{F6: {value}}}}}}}"
            ));
            assert!(
                result.errors.is_empty(),
                "{owner}: {value}: {:?}",
                result.errors
            );
        }
        let too_deep = (0..5).fold("list-next".to_owned(), |body, _| {
            format!("{{if: recording-macro, then: [{body}], else: []}}")
        });
        for (value, reason) in [
            (
                "{macro: hello}",
                format!("bindings in {owner} cannot run macros"),
            ),
            (
                "{macro-keys: jj}",
                format!("bindings in {owner} cannot run macros"),
            ),
            (
                "{if: selection-has-text, then: [list-next], else: []}",
                format!("selection-has-text is unavailable in {owner}"),
            ),
            (
                "[list-next, {if: read-only, then: [list-next], else: []}]",
                format!("read-only is unavailable in {owner}"),
            ),
            (
                "{if: {mode: normal}, then: [list-next], else: []}",
                format!("mode: normal is unavailable in {owner}"),
            ),
            (
                "{if: {buffer-type: text}, then: [list-next], else: []}",
                format!("buffer-type: text is unavailable in {owner}"),
            ),
            (
                "{if: tree-entry-is-root, then: [list-next], else: []}",
                format!("tree-entry-is-root is unavailable in {owner}"),
            ),
            (
                "[list-next, yank]",
                format!("step 2: yank is unavailable in {owner}"),
            ),
            (
                "{action: mode-enter, arg: normal}",
                "UI list modes cannot enter editor modes".into(),
            ),
            ("{action: list-next, extend: false}", "extend".into()),
            ("{action: list-next, register: none}", "register".into()),
            ("{action: list-accept, count: 2}", "count".into()),
            (
                "{action: list-next, arg: x}",
                "does not take an argument".into(),
            ),
            (&too_deep, "bounds".into()),
            ("[]", "null".into()),
        ] {
            let result = compile(&format!(
                "keys:\n  macros: {{hello: x}}\nkey-tables: {{{owner}: {{bind: {{F6: {value}}}}}}}\n"
            ));
            assert!(
                result.errors.iter().any(|error| error.contains(&reason)),
                "{owner}: {value}: {:?}",
                result.errors
            );
        }
    }
}

#[test]
fn session_manager_actions_take_no_argument() {
    for action in [
        "session-open-directory",
        "session-open-destinations",
        "git-worktrees",
    ] {
        let result = compile(&format!(
            "key-tables: {{session-manager: {{bind: {{F6: {{action: {action}, arg: x}}}}}}}}"
        ));
        assert!(
            result.errors.iter().any(|error| error.contains("argument")),
            "{action}: {:?}",
            result.errors
        );
    }
}

#[test]
fn steps_after_a_list_closes_are_checked_against_a_text_buffer() {
    for owner in ["list", "session-manager"] {
        for value in [
            "[list-accept, view-align-center]",
            "[list-accept, list-next]",
            "[list-next, list-accept, select-all, yank]",
            "[list-close, {if: {mode: normal}, then: [select-all], else: []}]",
            "[list-close, {if: {buffer-type: text}, then: [select-all], else: []}]",
            "[list-accept, {action: mode-enter, arg: insert}, insert-newline]",
            "[list-close, search, search-select-all-matches]",
            "{if: list-filter-empty, then: [list-close, select-all], else: [list-clear-filter]}",
            "[{if: list-filter-empty, then: [list-close], else: [list-accept]}, view-align-center]",
        ] {
            let result = compile(&format!(
                "key-tables: {{{owner}: {{bind: {{F6: {value}}}}}}}"
            ));
            assert!(
                result.errors.is_empty(),
                "{owner}: {value}: {:?}",
                result.errors
            );
        }
        for (value, reason) in [
            // The list is still open.
            ("[list-next, view-align-center]", "view-align-center"),
            // It no longer is.
            (
                "[list-close, list-next]",
                "step 2: list-next is unavailable in an ordinary text buffer in Normal",
            ),
            (
                "[list-close, {if: list-filter-empty, then: [], else: []}]",
                "step 2: list-filter-empty is unavailable in an ordinary text buffer in Normal",
            ),
            ("[list-accept, select-all, list-next]", "list-next"),
            // Neither a list nor a text buffer in Normal.
            ("[list-accept, insert-newline]", "insert-newline"),
            ("[list-accept, media-zoom-in]", "media-zoom-in"),
            (
                "[list-accept, directory-tree-expand]",
                "directory-tree-expand",
            ),
            ("[list-accept, {macro-keys: jj}]", "macro"),
            ("[list-close, {action: select-all, extend: true}]", "extend"),
        ] {
            let result = compile(&format!(
                "key-tables: {{{owner}: {{bind: {{F6: {value}}}}}}}"
            ));
            assert!(
                result.errors.iter().any(|error| error.contains(reason)),
                "{owner}: {value}: {:?}",
                result.errors
            );
        }
    }
    for value in [
        "[git-review-cancel, select-all]",
        "[git-review-enter, git-review-next]",
        "[git-review-enter, view-align-center]",
    ] {
        let result = compile(&format!(
            "key-tables: {{git-merge-review-normal: {{bind: {{F6: {value}}}}}}}"
        ));
        assert!(result.errors.is_empty(), "{value}: {:?}", result.errors);
    }
    for value in [
        "[git-review-next, select-all]",
        "[git-review-cancel, git-review-next]",
        "[git-review-cancel, media-zoom-in]",
    ] {
        let result = compile(&format!(
            "key-tables: {{git-merge-review-normal: {{bind: {{F6: {value}}}}}}}"
        ));
        assert!(!result.errors.is_empty(), "{value}");
    }
}

#[test]
fn only_lists_can_ask_about_their_filter() {
    for owner in [
        "text-normal",
        "text-insert",
        "terminal-normal",
        "directory-tree-normal",
        "media-normal",
    ] {
        let result = compile(&format!(
            "key-tables: {{{owner}: {{bind: {{F6: {{if: list-filter-empty, then: [], else: []}}}}}}}}"
        ));
        assert!(!result.errors.is_empty(), "{owner}");
    }
}

#[test]
fn a_lists_completion_program_is_checked_after_each_of_its_bindings() {
    for mode in ["list", "session-manager"] {
        for hook in [
            "[list-next]",
            "[{if: list-filter-empty, then: [list-first], else: []}]",
        ] {
            let result = compile(&format!("key-tables: {{{mode}: {{after-each: {hook}}}}}"));
            assert!(
                result.errors.is_empty(),
                "{mode}: {hook}: {:?}",
                result.errors
            );
        }
        for hook in [
            "[move-right]",
            "[{action: mode-enter, arg: normal}]",
            "[{if: read-only, then: [list-first], else: []}]",
        ] {
            let result = compile(&format!("key-tables: {{{mode}: {{after-each: {hook}}}}}"));
            assert!(!result.errors.is_empty(), "{mode}: {hook}");
        }
        let steps = vec!["list-next"; 16].join(", ");
        let result = compile(&format!(
            "key-tables: {{{mode}: {{after-each: [list-next], bind: {{F6: [{steps}]}}}}}}"
        ));
        assert!(!result.errors.is_empty(), "{mode}");
    }
}

#[test]
fn builtin_list_owners_only_contain_single_plain_actions() {
    use runyte::keymap::BindingScope;
    for &scope in BindingScope::ALL {
        for binding in default_keymap().bindings_for_scope(Mode::List, scope) {
            assert!(binding.is_plain_action(), "{}", binding.sequence);
        }
    }
}

#[test]
fn a_table_shared_with_the_list_is_checked_there_too() {
    for (binding, reason) in [
        (
            "{if: {mode: normal}, then: [yank], else: [list-next]}",
            "mode: normal is unavailable in list",
        ),
        ("{macro-keys: jj}", "bindings in list cannot run macros"),
    ] {
        let errors = compile(&format!(
            "key-tables:\n  custom-normal:\n    inherits: shared\n    bind:\n      Space p: open-command-palette\n  shared:\n    inherits: text-normal\n    bind:\n      F6: {binding}\n  list: {{inherits: shared}}\nbuffer-types:\n  text: {{normal: custom-normal, select: text-select, insert: text-insert, replace: text-replace}}\n"
        ))
        .errors;
        assert!(
            errors.iter().any(|error| error.contains(reason)),
            "{binding}: {errors:?}"
        );
    }
}

#[test]
fn merge_review_owners_accept_programs_of_their_own_actions() {
    for owner in [
        "git-merge-review-normal",
        "git-merge-detail-normal",
        "git-merge-input-normal",
    ] {
        for value in [
            "null",
            "git-review-next",
            "{action: git-review-next}",
            "[git-review-next]",
            "{action: git-review-next, count: 2}",
            "{steps: [git-review-next, git-review-enter], description: Inspect the next change}",
            "{if: register-empty, then: [git-review-next], else: [git-review-previous]}",
            "[git-review-enter, git-review-next]",
        ] {
            let result = compile(&format!(
                "key-tables: {{{owner}: {{bind: {{F6: {value}}}}}}}"
            ));
            assert!(
                result.errors.is_empty(),
                "{owner}: {value}: {:?}",
                result.errors
            );
        }
        // Messages name the buffer type the table is for.
        let kind = owner.strip_suffix("-normal").unwrap();
        for (value, reason) in [
            (
                "{macro-keys: jj}",
                format!("bindings in {kind} cannot run macros"),
            ),
            (
                "{if: read-only, then: [git-review-next], else: []}",
                format!("read-only is unavailable in {kind}"),
            ),
            (
                "{if: {mode: normal}, then: [git-review-next], else: []}",
                format!("mode: normal is unavailable in {kind}"),
            ),
            (
                "{if: list-filter-empty, then: [git-review-next], else: []}",
                format!("list-filter-empty is unavailable in {kind}"),
            ),
            (
                "[yank, git-review-next]",
                format!("yank is unavailable in {kind}"),
            ),
            ("[git-review-next, yank]", "yank is unavailable in".into()),
            (
                "{action: git-review-next, arg: x}",
                "does not take an argument".into(),
            ),
            ("{action: git-review-enter, count: 2}", "count".into()),
        ] {
            let result = compile(&format!(
                "key-tables: {{{owner}: {{bind: {{F6: {value}}}}}}}"
            ));
            assert!(
                result.errors.iter().any(|error| error.contains(&reason)),
                "{owner}: {value}: {:?}",
                result.errors
            );
        }
    }
    // A step may be possible in only one of the parts the one before leads to.
    for (owner, value) in [
        (
            "git-merge-review-normal",
            "[git-review-enter, git-review-back]",
        ),
        (
            "git-merge-input-normal",
            "[git-review-enter, git-review-back]",
        ),
    ] {
        let result = compile(&format!(
            "key-tables: {{{owner}: {{bind: {{F6: {value}}}}}}}"
        ));
        assert!(
            result.errors.is_empty(),
            "{owner}: {value}: {:?}",
            result.errors
        );
    }
    let result = compile(
        "key-tables: {git-merge-review-normal: {bind: {F6: [git-review-next, git-review-back]}}}",
    );
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.contains("step 2: git-review-back is unavailable")),
        "{:?}",
        result.errors
    );
    use runyte::keymap::BindingScope;
    for scope in [
        BindingScope::GitMergeReview,
        BindingScope::GitMergeDetail,
        BindingScope::GitMergeInput,
    ] {
        for binding in default_keymap().bindings_for_scope(Mode::Normal, scope) {
            if binding.scope == scope {
                assert!(binding.is_plain_action(), "{}", binding.sequence);
            }
        }
    }
}

#[test]
fn only_a_first_step_may_approve_a_merge() {
    for value in [
        "git-review-approve",
        "{steps: [git-review-approve], description: Merge}",
        "{if: recording-macro, then: [], else: [git-review-approve]}",
        "{if: recording-macro, then: [git-review-approve], else: [git-review-next]}",
    ] {
        let result = compile(&format!(
            "key-tables: {{git-merge-review-normal: {{bind: {{F6: {value}}}}}}}"
        ));
        assert!(result.errors.is_empty(), "{value}: {:?}", result.errors);
    }
    for value in [
        "[git-review-next, git-review-approve]",
        "[git-review-next, {if: recording-macro, then: [git-review-approve], else: []}]",
        "[{if: recording-macro, then: [], else: [git-review-next]}, git-review-approve]",
    ] {
        let result = compile(&format!(
            "key-tables: {{git-merge-review-normal: {{bind: {{F6: {value}}}}}}}"
        ));
        assert!(
            result
                .errors
                .iter()
                .any(|error| error.contains("git-review-approve must be the first step")),
            "{value}: {:?}",
            result.errors
        );
    }
    let result =
        compile("key-tables: {git-merge-review-normal: {after-each: [git-review-approve]}}");
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.contains("git-review-approve must be the first step")),
        "{:?}",
        result.errors
    );
}

#[test]
fn a_reviews_completion_program_is_checked_after_each_of_its_bindings() {
    for mode in [
        "git-merge-review-normal",
        "git-merge-detail-normal",
        "git-merge-input-normal",
    ] {
        let result = compile(&format!(
            "key-tables: {{{mode}: {{after-each: [git-review-next]}}}}"
        ));
        assert!(result.errors.is_empty(), "{mode}: {:?}", result.errors);
        for hook in ["yank", "move-right"] {
            let result = compile(&format!("key-tables: {{{mode}: {{after-each: [{hook}]}}}}"));
            assert!(!result.errors.is_empty(), "{mode}: {hook}");
        }
    }
}

#[test]
fn a_table_merge_reviews_inherit_may_run_programs_elsewhere() {
    // A review runs only the bindings of its own tables.
    for value in [
        "[pane-focus-left, pane-focus-right]",
        "{macro-keys: jj}",
        "{if: read-only, then: [pane-focus-left], else: []}",
    ] {
        let result = compile(&format!(
            "key-tables: {{common: {{bind: {{F6: {value}}}}}}}"
        ));
        assert!(result.errors.is_empty(), "{value}: {:?}", result.errors);
    }
}

#[test]
fn steps_after_an_accepted_prompt_start_in_the_mode_it_leaves() {
    // Both searches end in Select, from Normal and from Select.
    for search in ["search", "search-regex", "{action: search, arg: x}"] {
        accepts(&format!(
            "[{search}, {{if: {{mode: select}}, then: [yank], else: [insert-newline]}}]"
        ));
        rejects(
            &format!("[{search}, {{if: {{mode: normal}}, then: [yank], else: [insert-newline]}}]"),
            "step 2.else.1",
        );
        rejects(&format!("[{search}, insert-newline]"), "step 2");
    }
    for prompt in [
        "selections-keep-matching",
        "selections-remove-matching",
        "join-selections",
        "search-cursor-forward",
    ] {
        accepts(&format!(
            "[{{action: mode-enter, arg: normal}}, {prompt}, {{if: {{mode: normal}}, then: [yank], else: [insert-newline]}}]"
        ));
        accepts(&format!(
            "[{{action: mode-enter, arg: select}}, {prompt}, {{if: {{mode: select}}, then: [yank], else: [insert-newline]}}]"
        ));
        rejects(&format!("[{prompt}, insert-newline]"), "step 2");
        // A temporary mode is left before the prompt opens.
        accepts(&format!(
            "[{{action: mode-enter, arg: normal}}, {{action: mode-enter, arg: select, temporary: true}}, {prompt}, {{if: {{mode: normal}}, then: [yank], else: [insert-newline]}}]"
        ));
    }
}

#[test]
fn a_hook_is_checked_after_the_prompts_it_follows() {
    for (action, reaches_hook) in [
        ("selections-keep-matching", true),
        ("join-selections", true),
        // Select is another mode, so the hook does not run there.
        ("search", false),
        ("search-workspace", false),
        ("open-command-palette", false),
    ] {
        let result = compile(&format!(
            "key-tables:\n  text-normal:\n    bind:\n      F5: {{action: mode-enter, arg: pending}}\n  pending:\n    after-each: [insert-newline]\n    bind:\n      F6: {action}\n"
        ));
        assert_eq!(
            result
                .errors
                .iter()
                .any(|error| error.contains("after-each.1")),
            reaches_hook,
            "{action}: {:?}",
            result.errors
        );
        assert_eq!(result.errors.is_empty(), !reaches_hook, "{action}");
    }
}

#[test]
fn a_buffer_type_without_select_keeps_its_search_binding() {
    let source = include_str!("fixtures/keymap/no-select-acceptance.yaml");
    for binding in ["search", "[search, yank]"] {
        let mut config: serde_yaml::Value = serde_yaml::from_str(source).unwrap();
        config["key-tables"]["kak-normal"]["after-each"] = serde_yaml::from_str("[yank]").unwrap();
        config["key-tables"]["kak-normal"]["bind"]["s"] = serde_yaml::from_str(binding).unwrap();
        let result = compile(&serde_yaml::to_string(&config).unwrap());
        assert!(result.errors.is_empty(), "{binding}: {:?}", result.errors);
    }
}
