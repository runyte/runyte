// SPDX-License-Identifier: MPL-2.0
use runyte::{
    config::Config,
    keymap::{configured, default_keymap},
};

#[test]
fn supplied_arguments_validate_shapes_and_keep_valid_neighbors() {
    for (action, argument) in [
        ("find-next-char", "''"),
        ("replace-char", "ab"),
        ("surround-replace", "a"),
        ("surround-replace", "abc"),
        ("search", "''"),
        ("search", "42"),
        ("search", "null"),
        ("yank", "x"),
        ("insert-text", "''"),
        ("insert-text", "null"),
        ("insert-text", "42"),
    ] {
        let config: Config = serde_yaml::from_str(&format!("key-tables:\n  text-normal:\n    bind:\n      F6: {{action: {action}, arg: {argument}}}\n      F7: yank\n")).unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert_eq!(
            compiled.errors.len(),
            1,
            "{action} {argument}: {:?}",
            compiled.errors
        );
    }
}

#[test]
fn shared_mode_guide_examples_compile_together() {
    let config: Config = serde_yaml::from_str("key-tables:\n  common:\n    bind:\n      Ctrl-s: save\n  modal:\n    bind:\n      F6: yank\n  typing:\n    bind:\n      Alt-Left: move-left\n").unwrap();
    let compiled = configured::compile_configuration(&config, default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
}

#[test]
fn other_prompts_and_background_work_remain_last_only() {
    for step in [
        "open-command-palette",
        "search-workspace",
        "rename-symbol",
        "terminal-rename",
        "file-picker",
        "{action: search-workspace, arg: abc}",
        "{action: macro-replay, arg: a}",
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: [{step}, yank]}}}}}}"
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert!(
            compiled
                .errors
                .iter()
                .any(|error| error.contains("must end every program path")),
            "{step}: {:?}",
            compiled.errors
        );
    }
}

#[test]
fn search_filter_and_join_prompts_take_steps_after_them() {
    for step in [
        "search",
        "search-regex",
        "search-cursor-forward",
        "selections-keep-matching",
        "selections-remove-matching",
        "join-selections",
    ] {
        for steps in [
            format!("[{step}, yank]"),
            format!("[{step}, {step}, yank]"),
            format!("[{{if: selection-has-text, then: [{step}], else: []}}, yank]"),
        ] {
            let config: Config = serde_yaml::from_str(&format!(
                "key-tables: {{text-normal: {{bind: {{F6: {steps}}}}}}}"
            ))
            .unwrap();
            let compiled = configured::compile_configuration(&config, default_keymap());
            assert!(compiled.errors.is_empty(), "{steps}: {:?}", compiled.errors);
        }
    }
    for (view, step, after) in [
        ("terminal-normal", "terminal-search", "yank"),
        ("terminal-normal", "terminal-search-regex", "yank"),
        (
            "directory-tree-normal",
            "directory-tree-search",
            "directory-tree-select-parent",
        ),
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{{view}: {{bind: {{F6: [{step}, {after}]}}}}}}"
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{step}: {:?}", compiled.errors);
    }
}

#[test]
fn literal_requires_an_argument_and_temporary_search_restores_before_admission() {
    for steps in [
        "insert-text",
        "[{action: mode-enter, arg: select, temporary: true}, {action: search, arg: b}, move-right]",
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{text-insert: {{bind: {{F6: {steps}}}}}}}"
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert!(!compiled.errors.is_empty(), "{steps}");
    }
}

#[test]
fn literal_bounds_allow_newlines_and_tabs_but_reject_other_controls() {
    use runyte::command::{
        CommandExecutionContext, CommandId, CommandInvocation, EditorCommand, InvocationParameters,
    };
    for (text, valid) in [
        ("x".repeat(4096), true),
        ("x".repeat(4097), false),
        ("\n\t".into(), true),
        ("\u{1b}".into(), false),
        ("".into(), false),
    ] {
        let invocation = CommandInvocation::from_parts(
            CommandId::Editor(EditorCommand::InsertText),
            InvocationParameters::OptionalText(Some(text.clone())),
            CommandExecutionContext::default(),
        );
        assert_eq!(invocation.is_ok(), valid);
        let value = serde_json::to_string(&text).unwrap();
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables:\n  text-normal:\n    bind:\n      F6: {{action: insert-text, arg: {}}}\n",
            value.trim()
        ))
        .unwrap();
        let compiled = configured::compile_configuration(&config, default_keymap());
        assert_eq!(compiled.errors.is_empty(), valid, "{:?}", compiled.errors);
    }
}
