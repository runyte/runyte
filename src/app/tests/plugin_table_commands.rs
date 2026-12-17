// SPDX-License-Identifier: MPL-2.0

//! Plugin commands a key table names: loading, admission, the key while the
//! plugin is away, physical-input authority, discovery and export.
//!
//! The plugin here is the registry state a registration leaves; the host
//! tests run real processes through start, stop, restart and refusal.

use super::*;
use crate::app::plugin_workflows::{Instance, RuntimeCommand};
use crate::keymap::configured::compile_configuration;
use crate::plugin::{self, application as api};

fn configured(source: &str) -> App {
    let mut config: Config = serde_yaml::from_str(source).unwrap();
    config.editor.scratch_markdown = false;
    App::new(config, None).unwrap()
}

/// Leaves plugin `case` registered with `upper`, which takes one argument
/// when `argument` says so, and returns what the plugin is sent.
fn run_case(app: &mut App, argument: bool) -> tokio::sync::mpsc::Receiver<plugin::HostMessage> {
    let (sender, receiver) = tokio::sync::mpsc::channel(32);
    app.plugins.instances.insert(
        0,
        Instance {
            config: plugin::PluginConfig {
                runyte: format!("={}", plugin::compatibility::HOST_VERSION),
                settings: Default::default(),
                id: "case".into(),
                api: api::VERSION.to_owned(),
                capabilities: vec!["text".into(), "selections".into()],
                enabled: true,
                executable: "/nonexistent/plugin".into(),
                args: vec![],
                bindings: Default::default(),
            },
            sender: plugin::Sender::new(sender),
            registered: true,
            application: api::Instance::default(),
        },
    );
    app.plugins.commands.insert(
        1,
        RuntimeCommand {
            presentation: None,
            alias: Some("upper".into()),
            alias_name: Some("::upper".into()),
            arguments: if argument {
                vec![plugin::arguments::Argument {
                    name: "word".into(),
                    kind: plugin::arguments::Kind::String,
                }]
            } else {
                vec![]
            },
            id: 1,
            plugin: 0,
            name: "plugin.case.upper".into(),
            usage: String::new(),
            local: "upper".into(),
            description: "Uppercase".into(),
            binding: None,
            default_binding: None,
            context: api::CommandContext::Buffer,
        },
    );
    let maps = app.plugin_keymaps(&app.plugins.commands).unwrap();
    app.install_plugin_keymaps(maps);
    receiver
}

/// The command and arguments of each invocation the plugin was sent.
fn invocations(receiver: &mut tokio::sync::mpsc::Receiver<plugin::HostMessage>) -> Vec<String> {
    let mut sent = Vec::new();
    while let Ok(message) = receiver.try_recv() {
        if let plugin::HostMessage::Application(api::HostMessage::Request { params, .. }) = message
        {
            sent.push(format!(
                "{} {}",
                params.command,
                serde_json::to_string(&params.arguments).unwrap()
            ));
        }
    }
    sent
}

fn errors(source: &str) -> Vec<String> {
    compile_configuration(
        &serde_yaml::from_str(source).unwrap(),
        &crate::keymap::keymap_for(false),
    )
    .errors
}

#[test]
fn a_configuration_naming_plugin_commands_loads_without_the_plugin() {
    for source in [
        "key-tables: {text-normal: {bind: {F12: plugin.case.upper}}}",
        "key-tables: {text-normal: {bind: {F12: {action: plugin.case.upper, arg: 'a b'}}}}",
        "key-tables: {text-select: {bind: {F12: [move-right, plugin.case.upper]}}}",
        "key-tables: {text-normal: {bind: {F12: {steps: [plugin.case.stop], description: Stop}}}}",
        "key-tables: {directory-normal: {bind: {F12: plugin.files.open}}}",
        "key-tables: {terminal-normal: {bind: {F12: plugin.case.upper}}}",
        "key-tables: {modal: {bind: {F12: plugin.case.upper}}}",
    ] {
        assert_eq!(errors(source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn malformed_names_aliases_and_misplaced_entries_are_refused_one_by_one() {
    for (source, says) in [
        (
            "key-tables: {text-normal: {bind: {F12: '::upper'}}}",
            "a plugin alias cannot be bound; use the full name, plugin.<id>.upper",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: ':plugin.case.upper'}}}",
            "write plugin.case.upper without the colon",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: plugin.Case.upper}}}",
            "a plugin command is named plugin.<id>.<command>",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: plugin.case}}}",
            "a plugin command is named plugin.<id>.<command>",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: [plugin.case.upper, move-right]}}}",
            "must end every program path",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: {action: plugin.case.upper, count: 2}}}}",
            "count requires an action that accepts a count",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: {action: plugin.case.upper, arg: 3}}}}",
            "expected a string",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: {action: plugin.case.upper, register: a}}}}",
            "register requires an action that uses a register",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: ':write'}}}",
            "write \"write\" without the colon",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: ':move-right'}}}",
            "write \"move-right\" without the colon",
        ),
        (
            "key-tables: {text-normal: {bind: {F12: '::plugin.case.upper'}}}",
            "write plugin.case.upper without the colons",
        ),
        (
            "key-tables: {text-insert: {bind: {F12: plugin.case.upper}}}",
            "plugin.case.upper is unavailable in",
        ),
        (
            "key-tables: {typing: {bind: {F12: plugin.case.upper}}}",
            "plugin.case.upper is unavailable in",
        ),
        (
            "key-tables: {list: {bind: {F12: plugin.case.upper}}}",
            "plugin.case.upper",
        ),
        (
            "key-tables: {git-merge-review-normal: {bind: {F12: plugin.case.upper}}}",
            "plugin.case.upper is unavailable in",
        ),
        (
            "key-tables: {prompt: {bind: {F12: plugin.case.upper}}}",
            "plugin.case.upper is unavailable in control table prompt; a plugin command runs from a Normal or Select table",
        ),
        (
            "key-tables: {menu: {bind: {F12: [next, plugin.case.upper]}}}",
            "plugin.case.upper is unavailable in control table menu",
        ),
    ] {
        let errors = errors(source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(errors[0].contains(says), "{source}: {errors:?}");
        assert!(errors[0].contains("F12"), "{source}: {errors:?}");
    }
}

#[test]
fn a_bound_plugin_command_runs_with_its_argument_through_the_captured_invocation() {
    let mut app = configured(
        "key-tables:\n  text-normal:\n    bind:\n      F11: { action: plugin.case.upper, arg: \"'two words'\" }\n      F12: [move-right, { action: plugin.case.upper, arg: one }]\n",
    );
    seed(&mut app, "abc def");
    let mut receiver = run_case(&mut app, true);
    key(&mut app, KeyCode::Function(11), Modifiers::NONE);
    assert_eq!(
        invocations(&mut receiver),
        [r#"upper {"word":"two words"}"#]
    );
    assert!(app.status.contains("accepted"), "{}", app.status);
    // The plugin captures the selection the steps before it left.
    key(&mut app, KeyCode::Function(12), Modifiers::NONE);
    assert_eq!(cursor(&app).col, 1);
    assert_eq!(invocations(&mut receiver), [r#"upper {"word":"one"}"#]);
}

#[test]
fn while_the_plugin_is_away_the_key_says_so_and_does_nothing_else() {
    let mut app = configured(
        "key-tables:\n  text-normal:\n    bind:\n      F12: [move-right, plugin.case.upper]\n      w: plugin.case.upper\n      F5 a: plugin.case.upper\n",
    );
    seed(&mut app, "abc def");
    let refusal = "plugin.case.upper is unavailable: plugin case is not configured; see :plugins";
    for keys in [
        &[KeyCode::Function(12)][..],
        &[KeyCode::Char('w')],
        &[KeyCode::Function(5), KeyCode::Char('a')],
    ] {
        // A count before the key goes with it.
        press(&mut app, '3');
        for &code in keys {
            key(&mut app, code, Modifiers::NONE);
        }
        assert_eq!(app.status, refusal, "{keys:?}");
        assert!(app.status_error);
        assert_eq!(cursor(&app).col, 0, "no step ran and nothing fell through");
        assert_eq!(app.buffers[0].to_string(), "abc def");
        assert!(app.grammar.pending_sequence().is_empty());
        key(&mut app, KeyCode::Char('l'), Modifiers::NONE);
        assert_eq!(cursor(&app).col, 1, "the count went with the refused key");
        key(&mut app, KeyCode::Char('h'), Modifiers::NONE);
    }
    // A held key and a replayed one are refused the same way.
    let f12 = InputEvent::Key(KeyStroke::new(KeyCode::Function(12), Modifiers::NONE));
    app.handle_repeated_input(f12.clone()).unwrap();
    assert_eq!(app.status, refusal);
    app.status.clear();
    app.handle_replayed_input(f12).unwrap();
    assert_eq!(app.status, refusal);
    assert_eq!(cursor(&app).col, 0);
    let mut receiver = run_case(&mut app, false);
    key(&mut app, KeyCode::Function(12), Modifiers::NONE);
    assert_eq!(cursor(&app).col, 1);
    assert_eq!(invocations(&mut receiver), ["upper {}"]);
}

#[test]
fn only_the_first_step_of_a_binding_carries_physical_input_authority() {
    for (binding, delivery, expected) in [
        ("plugin.case.upper", "fresh", true),
        ("plugin.case.upper", "repeat", false),
        ("plugin.case.upper", "replay", false),
        ("[move-right, plugin.case.upper]", "fresh", false),
        (
            "[{if: recording-macro, then: [], else: []}, plugin.case.upper]",
            "fresh",
            true,
        ),
    ] {
        let mut app = configured(&format!(
            "key-tables:\n  text-normal:\n    bind:\n      Enter: {binding}\n"
        ));
        seed(&mut app, "abc def");
        let mut receiver = run_case(&mut app, false);
        let enter = InputEvent::Key(KeyStroke::new(KeyCode::Enter, Modifiers::NONE));
        match delivery {
            "fresh" => app.handle_input(enter).unwrap(),
            "repeat" => app.handle_repeated_input(enter).unwrap(),
            "replay" => app.handle_replayed_input(enter).unwrap(),
            _ => unreachable!(),
        }
        assert_eq!(invocations(&mut receiver).len(), 1, "{binding} {delivery}");
        assert_eq!(
            app.plugin_submission_physical,
            [expected],
            "{binding} {delivery}"
        );
        assert!(!app.plugin_physical_input);
    }
}

#[test]
fn hints_help_and_copies_name_the_entry_and_mark_it_while_the_plugin_is_away() {
    let source = "key-tables:\n  text-normal:\n    bind:\n      F5 a: plugin.case.upper\n      F12: plugin.case.upper\n";
    let mut app = configured(source);
    let rows = |app: &App| {
        let mut hints = crate::key_hints::KeyHintState::default();
        hints.observe_named(
            KeyStroke::plain(KeyCode::Function(5)),
            app.mode,
            app.key_binding_scope(),
            app.current_binding_mode(),
            app.keymap(),
        );
        let mut rows = hints.rows_named(
            app.keymap(),
            app.mode,
            app.key_binding_scope(),
            app.current_binding_mode(),
        );
        app.present_plugin_key_hints(&mut rows);
        let capabilities = app.command_capabilities();
        for row in &mut rows {
            row.apply_capabilities(&capabilities);
        }
        rows
    };
    let away = rows(&app);
    assert_eq!(away.len(), 1);
    assert_eq!(
        away[0].unavailable_reason.as_deref(),
        Some("plugin case is not configured")
    );
    let shown = crate::key_hints::key_hint_description(&away[0]);
    assert!(shown.starts_with("plugin.case.upper"), "{shown}");
    assert!(shown.contains("unavailable"), "{shown}");
    let help = |app: &App| {
        crate::help::render_document_with_descriptions(
            crate::help::HelpTopic::Text,
            app.grammar.kind(),
            app.key_binding_scope(),
            app.keymap(),
            false,
            None,
            app,
        )
        .text()
        .to_owned()
    };
    assert!(
        help(&app).contains("plugin.case.upper (unavailable: plugin case is not configured)"),
        "{}",
        help(&app)
    );
    let binding = match app.keymap().lookup(
        Mode::Normal,
        &crate::keymap::KeySequence::parse("F12").unwrap(),
    ) {
        crate::keymap::Lookup::Exact(binding) => binding.clone(),
        _ => panic!("F12 is bound"),
    };
    let copy = crate::command::discovery::binding_yaml(
        &binding,
        Mode::Normal,
        Some(&serde_yaml::from_str::<Config>(source).unwrap()),
        app.keymap(),
    )
    .unwrap();
    assert!(copy.contains("F12: plugin.case.upper"), "{copy}");

    let _receiver = run_case(&mut app, false);
    let running = rows(&app);
    assert_eq!(running[0].unavailable_reason, None);
    assert!(!help(&app).contains("unavailable: plugin case"));
}

#[test]
fn an_export_writes_plugin_entries_as_written_and_loads_back() {
    let source = "key-tables:\n  text-normal:\n    bind:\n      F11: { action: plugin.case.upper, arg: 'a b' }\n      F12: [move-right, plugin.case.upper]\n";
    let compiled = compile_configuration(
        &serde_yaml::from_str(source).unwrap(),
        &crate::keymap::keymap_for(false),
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let exported = crate::keymap::export::yaml(&compiled.keymap).unwrap();
    let document: serde_yaml::Value = serde_yaml::from_str(&exported).unwrap();
    let bind = &document["key-tables"]["text-normal"]["bind"];
    assert_eq!(bind["F11"]["steps"][0]["action"], "plugin.case.upper");
    assert_eq!(bind["F11"]["steps"][0]["arg"], "a b");
    assert_eq!(bind["F12"]["steps"][1], "plugin.case.upper");
    let loaded = compile_configuration(
        &serde_yaml::from_str(&exported).unwrap(),
        &crate::keymap::keymap_for(false),
    );
    assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
    assert_eq!(
        crate::keymap::export::yaml(&loaded.keymap).unwrap(),
        exported
    );
    for key in ["F11", "F12"] {
        let program = |map: &crate::keymap::Keymap| match map.lookup(
            Mode::Normal,
            &crate::keymap::KeySequence::parse(key).unwrap(),
        ) {
            crate::keymap::Lookup::Exact(binding) => binding.program.clone(),
            _ => panic!("{key} is bound"),
        };
        assert_eq!(program(&loaded.keymap), program(&compiled.keymap), "{key}");
    }
}

#[test]
fn a_program_resumed_by_a_prompt_or_an_operand_runs_its_plugin_step_without_approval() {
    for (binding, keys) in [
        // The prompt's Enter approves accepting the prompt, not the step
        // after it.
        (
            "[search, plugin.case.upper]",
            &[KeyCode::Char('c'), KeyCode::Enter][..],
        ),
        // An operand is a character key, which carries no approval; the
        // step after the one that waited for it gets none either.
        (
            "[find-next-char, plugin.case.upper]",
            &[KeyCode::Char('c')][..],
        ),
    ] {
        let mut app = configured(&format!(
            "key-tables:\n  text-normal:\n    bind:\n      F5: {binding}\n"
        ));
        seed(&mut app, "ab\ncd");
        let mut receiver = run_case(&mut app, false);
        key(&mut app, KeyCode::Function(5), Modifiers::NONE);
        assert!(invocations(&mut receiver).is_empty(), "{binding}");
        for &code in keys {
            app.handle_input(InputEvent::Key(KeyStroke::new(code, Modifiers::NONE)))
                .unwrap();
        }
        assert_eq!(
            invocations(&mut receiver).len(),
            1,
            "{binding}: {}",
            app.status
        );
        assert_eq!(app.plugin_submission_physical, [false], "{binding}");
        assert!(!app.plugin_physical_input);
    }
}

#[test]
fn a_plugin_that_stops_while_a_program_waits_fails_its_step_with_the_same_message() {
    let mut app = configured(
        "key-tables:\n  text-normal:\n    bind:\n      F5: [search, plugin.case.upper]\n",
    );
    seed(&mut app, "ab\ncd");
    let mut receiver = run_case(&mut app, false);
    key(&mut app, KeyCode::Function(5), Modifiers::NONE);
    app.plugins.commands.clear();
    app.plugins.instances.clear();
    press(&mut app, 'c');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(invocations(&mut receiver).is_empty());
    assert!(
        app.status.contains(
            "plugin.case.upper is unavailable: plugin case is not configured; see :plugins"
        ),
        "{}",
        app.status
    );
}

#[test]
fn editor_mode_gives_its_own_reason() {
    let mut app =
        configured("key-tables:\n  text-normal:\n    bind:\n      F12: plugin.case.upper\n");
    let _receiver = run_case(&mut app, false);
    app.editor_mode = true;
    key(&mut app, KeyCode::Function(12), Modifiers::NONE);
    assert_eq!(
        app.status,
        "plugin.case.upper is not available in editor mode"
    );
    assert!(app.plugin_submission_physical.is_empty());
}

#[test]
fn an_unconfigured_plugin_id_is_advice_and_the_entry_stays() {
    let compiled = compile_configuration(
        &serde_yaml::from_str(
            "key-tables: {text-normal: {bind: {F11: plugin.case.upper, F12: plugin.case.lower, F10: plugin.other.x}}}",
        )
        .unwrap(),
        &crate::keymap::keymap_for(false),
    );
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    // One line per id, naming an entry that binds it and the whole name.
    assert_eq!(compiled.advice.len(), 2, "{:?}", compiled.advice);
    assert!(
        compiled.advice[0].starts_with("key-tables.text-normal.bind.F1")
            && compiled.advice[0].contains(": plugin.case.")
            && compiled.advice[0]
                .ends_with(" names plugin case, but no plugins[] entry has that id; the key says so when pressed"),
        "{:?}",
        compiled.advice
    );
    assert_eq!(
        compiled.advice[1],
        "key-tables.text-normal.bind.F10: plugin.other.x names plugin other, but no plugins[] entry has that id; the key says so when pressed"
    );
    let configured = compile_configuration(
        &serde_yaml::from_str(
            "plugins: [{id: case, api: runyte-1, runyte: '>=0.3.0, <0.6.0', executable: /nonexistent, enabled: false}]\nkey-tables: {text-normal: {bind: {F11: plugin.case.upper}}}",
        )
        .unwrap(),
        &crate::keymap::keymap_for(false),
    );
    assert!(configured.advice.is_empty(), "{:?}", configured.advice);
}
