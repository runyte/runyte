// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::command::Mode;
use crate::input::KeyStroke;
use crate::plugin::application as api;

fn alias(host: &mut WorkspaceHost, owner: usize, local: &str, alias: &str) -> Result<()> {
    let mut value = command(local);
    value.alias = Some(alias.into());
    host.application_message(owner, registration(vec![value]))
}

fn type_keys(host: &mut WorkspaceHost, text: &str) {
    for ch in text.chars() {
        host.app.handle_key(KeyStroke::char(ch)).unwrap();
    }
}

#[test]
fn double_colon_completion_dispatch_help_and_backspace_use_registered_alias() {
    let (_root, mut host) = super::host();
    let mut cfg = config("configured-id");
    cfg.bindings.insert("upper".into(), "F12".into());
    let mut receiver = instance(&mut host, 0, cfg);
    alias(&mut host, 0, "upper", "time").unwrap();
    receiver.try_recv().unwrap();
    let full = host
        .app
        .parse_command("plugin.configured-id.upper")
        .unwrap();
    assert_eq!(full.id(), host.app.parse_command(":time").unwrap().id());
    assert!(host.app.parse_command("time").is_err());
    let help = crate::help::render(
        crate::help::HelpTopic::Text,
        crate::command::GrammarKind::Runyte,
        crate::keymap::BindingScope::Global,
        host.app.keymap(),
        false,
    );
    assert!(help.contains("::time"));
    assert!(
        host.app
            .keymap()
            .bindings()
            .iter()
            .any(|b| b.description.contains("::time"))
    );
    type_keys(&mut host, "::ti");
    let matches = host.app.matching_commands();
    assert!(
        matches
            .iter()
            .all(|m| matches!(m.spec.id, crate::command::CommandId::Plugin(_)))
    );
    assert_eq!(matches[0].name, ":time");
    assert_eq!(matches[0].usage(), ":time");
    assert_eq!(matches[0].other_names(), vec!["plugin.configured-id.upper"]);
    let snapshots = host.app.overlay_snapshots();
    let palette = snapshots
        .iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::CommandPalette)
        .unwrap();
    assert_eq!(palette.title, "Plugin commands");
    assert!(palette.rows[0].label.contains("::time"));
    host.app
        .handle_key(KeyStroke::parse("Tab").unwrap())
        .unwrap();
    assert_eq!(host.app.command, ":time");
    host.app
        .handle_key(KeyStroke::parse("Enter").unwrap())
        .unwrap();
    assert!(
        matches!(next(&mut receiver), api::HostMessage::Request { params, .. } if params.command == "upper")
    );
    type_keys(&mut host, "::");
    host.app
        .handle_key(KeyStroke::parse("Backspace").unwrap())
        .unwrap();
    assert!(
        host.app
            .matching_commands()
            .iter()
            .any(|m| !matches!(m.spec.id, crate::command::CommandId::Plugin(_)))
    );
}

#[test]
fn plugin_alias_does_not_shadow_builtin_and_full_spelling_stays_completable() {
    let (_root, mut host) = super::host();
    let _receiver = instance(&mut host, 0, config("case"));
    alias(&mut host, 0, "upper", "write").unwrap();
    assert_ne!(
        host.app.parse_command("write").unwrap().id(),
        host.app.parse_command(":write").unwrap().id()
    );
    host.app.command = "plugin.case.up".into();
    assert_eq!(host.app.matching_commands()[0].name, "plugin.case.upper");
    assert!(host.app.parse_command(":quit").is_err());
    host.app.command = ":".into();
    assert!(
        host.app
            .matching_commands()
            .iter()
            .all(|m| matches!(m.spec.id, crate::command::CommandId::Plugin(_)))
    );
}

#[test]
fn collisions_disable_all_claimants_keep_full_commands_and_restore_on_stop() {
    let (_root, mut host) = super::host();
    let mut cfg = config("first");
    cfg.bindings.insert("upper".into(), "F12".into());
    let _first = instance(&mut host, 0, cfg);
    alias(&mut host, 0, "upper", "time").unwrap();
    let first_id = host.app.parse_command(":time").unwrap().id();
    let _second = instance(&mut host, 1, config("second"));
    alias(&mut host, 1, "other", "time").unwrap();
    assert!(host.app.parse_command(":time").is_err());
    assert_eq!(
        host.app.parse_command("plugin.first.upper").unwrap().id(),
        first_id
    );
    assert!(host.app.parse_command("plugin.second.other").is_ok());
    assert!(host.app.plugins.alias_conflicts.contains_key("time"));
    let warning = host
        .app
        .notifications()
        .entries()
        .iter()
        .find(|entry| entry.title.contains("::time"))
        .unwrap();
    assert!(warning.body.contains(":plugin.first.upper"));
    assert!(warning.body.contains(":plugin.second.other"));
    let _third = instance(&mut host, 2, config("third"));
    alias(&mut host, 2, "another", "time").unwrap();
    assert!(host.app.notifications().entries().iter().any(
        |entry| entry.title.contains("::time") && entry.body.contains(":plugin.third.another")
    ));
    host.stop_plugin(2, "stopped by user");
    assert!(host.app.parse_command(":time").is_err());
    assert!(
        host.app
            .keymap()
            .bindings()
            .iter()
            .any(|b| b.description.contains(":plugin.first.upper"))
    );
    host.stop_plugin(1, "stopped by user");
    assert_eq!(host.app.parse_command(":time").unwrap().id(), first_id);
    assert!(
        host.app
            .keymap()
            .bindings()
            .iter()
            .any(|b| b.description.contains("::time"))
    );
    host.stop_plugin(0, "stopped by user");
    assert!(host.app.parse_command(":time").is_err());
    assert!(host.app.plugins.alias_conflicts.is_empty());
}

#[test]
fn duplicate_aliases_within_one_registration_are_disabled_and_bad_aliases_are_atomic() {
    let (_root, mut host) = super::host();
    let _receiver = instance(&mut host, 0, config("case"));
    host.application_message(
        0,
        registration(
            ["first", "second"]
                .into_iter()
                .map(|name| {
                    let mut value = command(name);
                    value.alias = Some("shared".into());
                    value
                })
                .collect(),
        ),
    )
    .unwrap();
    assert!(host.app.parse_command(":shared").is_err());
    assert!(host.app.parse_command("plugin.case.first").is_ok());
    assert!(host.app.parse_command("plugin.case.second").is_ok());
    for invalid in ["", "::time", "Time", "a b", "a.b", "é", &"x".repeat(49)] {
        let (_root, mut host) = super::host();
        let _receiver = instance(&mut host, 0, config("case"));
        assert!(alias(&mut host, 0, "upper", invalid).is_err(), "{invalid}");
        assert!(host.app.plugins.commands.is_empty());
    }
}

#[test]
fn failed_binding_registration_does_not_disable_an_existing_alias() {
    let (_root, mut host) = super::host();
    let _first = instance(&mut host, 0, config("first"));
    alias(&mut host, 0, "upper", "time").unwrap();
    let mut cfg = config("second");
    cfg.bindings.insert("upper".into(), "i".into());
    let _second = instance(&mut host, 1, cfg);
    assert!(alias(&mut host, 1, "upper", "time").is_err());
    assert!(host.app.parse_command(":time").is_ok());
    assert!(host.app.plugins.alias_conflicts.is_empty());
}

#[test]
fn stable_alias_keeps_argument_usage_completion_and_wire_command_identity() {
    let (_root, mut host) = super::host();
    let mut cfg = config("different-id");
    cfg.api = api::VERSION.to_owned();
    let mut receiver = instance(&mut host, 0, cfg);
    host.application_message(
        0,
        api::ClientMessage::Register {
            settings_schema: None,
            version: api::VERSION.into(),
            runyte: format!("={}", plugin::compatibility::HOST_VERSION),
            required_features: Default::default(),
            optional_features: Default::default(),
            name: "Timer".into(),
            help_topics: None,
            commands: vec![api::Registration {
                default_binding: None,
                presentation: None,
                name: "add".into(),
                alias: Some("time-add".into()),
                description: "Add a task".into(),
                context: api::CommandContext::Workspace,
                primary: false,
                arguments: serde_json::from_str(r#"[{"name":"title","type":"string"}]"#).unwrap(),
            }],
            required_capabilities: Default::default(),
            optional_capabilities: Default::default(),
        },
    )
    .unwrap();
    receiver.try_recv().unwrap();
    type_keys(&mut host, "::time-add \"猫 task\"");
    let matches = host.app.matching_commands();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].usage(), ":time-add <title>");
    host.app
        .handle_key(KeyStroke::parse("Tab").unwrap())
        .unwrap();
    assert_eq!(host.app.command, ":time-add \"猫 task\"");
    host.app
        .handle_key(KeyStroke::parse("Enter").unwrap())
        .unwrap();
    assert!(
        matches!(next(&mut receiver), api::HostMessage::Request { params, .. }
        if params.command == "add" && matches!(&params.arguments["title"], plugin::arguments::Scalar::String(value) if value == "猫 task"))
    );
}

#[test]
fn view_default_bindings_require_negotiation_and_respect_configuration() {
    for configured in [None, Some("F12")] {
        let (_root, mut host) = super::host();
        let mut cfg = config("browser");
        if let Some(key) = configured {
            cfg.bindings.insert("back".into(), key.into());
        }
        let _receiver = instance(&mut host, 0, cfg);
        let mut back = command("back");
        back.context = api::CommandContext::View;
        back.default_binding = Some("-".into());
        assert!(
            host.register_plugin_commands(
                0,
                vec![back.clone()],
                Default::default(),
                Default::default(),
                crate::plugin::compatibility::HOST_VERSION.into()
            )
            .is_err()
        );
        assert!(host.app.plugins.commands.is_empty());
        host.register_plugin_commands(
            0,
            vec![back],
            Default::default(),
            [api::VIEW_DEFAULT_BINDINGS.into()].into(),
            crate::plugin::compatibility::HOST_VERSION.into(),
        )
        .unwrap();
        let registered = host.app.plugins.commands.values().next().unwrap();
        assert_eq!(
            registered
                .binding
                .as_ref()
                .or(registered.default_binding.as_ref()),
            Some(&crate::keymap::KeySequence::parse(configured.unwrap_or("-")).unwrap())
        );
        assert!(
            host.app
                .keymap()
                .bindings()
                .iter()
                .any(
                    |binding| binding.scope == crate::keymap::BindingScope::Plugin(0)
                        && binding.target == crate::keymap::BindingTarget::Plugin(registered.id)
                )
        );
    }
}

#[test]
fn view_default_bindings_reject_global_commands_and_collisions() {
    for (context, key) in [
        (api::CommandContext::Workspace, "-"),
        (api::CommandContext::View, "j"),
        (api::CommandContext::View, ""),
    ] {
        let (_root, mut host) = super::host();
        let _receiver = instance(&mut host, 0, config("browser"));
        let mut back = command("back");
        back.context = context;
        back.default_binding = Some(key.into());
        assert!(
            host.register_plugin_commands(
                0,
                vec![back],
                Default::default(),
                [api::VIEW_DEFAULT_BINDINGS.into()].into(),
                crate::plugin::compatibility::HOST_VERSION.into()
            )
            .is_err()
        );
        assert!(host.app.plugins.commands.is_empty());
    }
}

#[test]
fn view_bindings_follow_available_editing_roles_in_default_and_no_select_presets() {
    use crate::keymap::{BindingScope, BindingTarget, KeySequence, Lookup};
    for no_select in [false, true] {
        let (root, mut host) = super::host();
        if no_select {
            let config = serde_yaml::from_str(
                "key-tables: {plugin-normal: {bind: {F6: open-command-palette}}}\nbuffer-types: {text: {normal: plugin-normal}}\nkeys: {preset: null}\n",
            ).unwrap();
            host.app = App::new_configured_in_isolated_project(
                root.path(),
                HostPorts::isolated(Box::new(Clipboard)),
                true,
                config,
            )
            .unwrap();
        }
        assert_eq!(
            host.app
                .keymap()
                .named_mode_for(Mode::Select, BindingScope::Global)
                .is_none(),
            no_select
        );
        let mut cfg = config("browser");
        cfg.bindings.insert("back".into(), "F12".into());
        let _receiver = instance(&mut host, 0, cfg);
        let mut back = command("back");
        back.context = api::CommandContext::View;
        host.application_message(0, registration(vec![back]))
            .unwrap();
        let registered = host.app.plugins.commands.values().next().unwrap();
        let key = KeySequence::parse("F12").unwrap();
        assert!(
            matches!(host.app.keymap().lookup_in(Mode::Normal, BindingScope::Plugin(0), &key),
            Lookup::Exact(binding) if binding.target == BindingTarget::Plugin(registered.id))
        );
        assert!(matches!(
            host.app
                .keymap()
                .lookup_in(Mode::Normal, BindingScope::Plugin(1), &key),
            Lookup::NoMatch
        ));
        if !no_select {
            assert!(
                matches!(host.app.keymap().lookup_in(Mode::Select, BindingScope::Plugin(0), &key),
                Lookup::Exact(binding) if binding.target == BindingTarget::Plugin(registered.id))
            );
        }
    }
}

#[test]
fn plugin_view_bindings_cannot_shadow_global_plugin_keys_in_any_registration_order() {
    for same_plugin in [false, true] {
        for view_first in [false, true] {
            for (global_key, view_key) in [("F12", "F12"), ("F12", "F12 a"), ("F12 a", "F12")] {
                let (_root, mut host) = super::host();
                let mut global = command("global");
                global.context = api::CommandContext::Workspace;
                let mut view = command("view");
                view.context = api::CommandContext::View;
                if same_plugin {
                    let mut cfg = config("both");
                    cfg.bindings.insert("global".into(), global_key.into());
                    cfg.bindings.insert("view".into(), view_key.into());
                    let _receiver = instance(&mut host, 0, cfg);
                    let commands = if view_first {
                        vec![view, global]
                    } else {
                        vec![global, view]
                    };
                    let error = host
                        .application_message(0, registration(commands))
                        .unwrap_err();
                    assert!(error.to_string().contains("shadows global"), "{error:#}");
                    assert!(host.app.plugins.commands.is_empty());
                } else {
                    let mut global_config = config("global");
                    global_config
                        .bindings
                        .insert("global".into(), global_key.into());
                    let mut view_config = config("view");
                    view_config.bindings.insert("view".into(), view_key.into());
                    let _global_receiver = instance(&mut host, 0, global_config);
                    let _view_receiver = instance(&mut host, 1, view_config);
                    let (first, second) = if view_first {
                        ((1, view), (0, global))
                    } else {
                        ((0, global), (1, view))
                    };
                    host.application_message(first.0, registration(vec![first.1]))
                        .unwrap();
                    let previous = host
                        .app
                        .plugins
                        .commands
                        .keys()
                        .copied()
                        .collect::<Vec<_>>();
                    let error = host
                        .application_message(second.0, registration(vec![second.1]))
                        .unwrap_err();
                    assert!(error.to_string().contains("shadows global"), "{error:#}");
                    assert_eq!(
                        host.app
                            .plugins
                            .commands
                            .keys()
                            .copied()
                            .collect::<Vec<_>>(),
                        previous
                    );
                }
            }
        }
    }
}
