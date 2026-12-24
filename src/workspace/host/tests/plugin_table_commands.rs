// SPDX-License-Identifier: MPL-2.0

//! Plugin commands bound from key tables by their full name.
//!
//! The entry is looked up when its key is pressed, so a configuration naming
//! a plugin command loads whatever the plugin is doing, and the key follows
//! the plugin through start, stop, restart and refusal without a reload.

use super::*;
use crate::{
    input::{InputEvent, KeyStroke},
    keymap::{BindingScope, BindingTarget, KeySequence, Lookup},
    plugin::manager::Phase,
};

use super::manager::{configured, until};

fn configured_host(root: &TestRuntimeRoot, yaml: &str) -> WorkspaceHost {
    let config = serde_yaml::from_str(yaml).unwrap();
    let app = App::new_configured_in_isolated_project(
        root.path(),
        HostPorts::isolated(Box::new(Clipboard)),
        true,
        config,
    )
    .unwrap();
    WorkspaceHost::new(app)
}

fn press(host: &mut WorkspaceHost, key: &str) {
    host.app
        .handle_input(InputEvent::Key(KeyStroke::parse(key).unwrap()))
        .unwrap();
}

fn lifecycle(host: &mut WorkspaceHost, command: &str) {
    let invocation = crate::command::parse_colon_command(command).unwrap();
    host.app.execute(invocation).unwrap();
    host.sync_plugin_manager();
}

/// Whether a `Key bindings` notification reports an error, as opposed to
/// advice.
fn key_errors(host: &WorkspaceHost) -> bool {
    host.app.notifications().entries().iter().any(|entry| {
        entry.title == "Key bindings"
            && entry.severity != crate::notification::NotificationSeverity::Info
    })
}

fn requests(host: &WorkspaceHost) -> usize {
    host.app
        .plugins
        .instances
        .values()
        .map(|instance| instance.application.requests.len())
        .sum()
}

fn phase(host: &WorkspaceHost) -> Phase {
    host.app.plugins.manager_entries[0].phase
}

const BOUND: &str = "key-tables:\n  text-normal:\n    bind:\n      F12: plugin.managed.upper\n      x: plugin.managed.upper\n";

/// Asserts the key reported `reason` and did nothing else: no request, no
/// edit, no movement, and no other binding of the key.
fn refused(host: &mut WorkspaceHost, key: &str, reason: &str) {
    let text = host.app.buffers[0].to_string();
    let selection = host.app.active().selection.clone();
    let before = requests(host);
    press(host, key);
    let status = host.app.displayed_status_message().to_owned();
    assert_eq!(
        status,
        format!("plugin.managed.upper is unavailable: {reason}; see :plugins"),
        "{key}"
    );
    assert!(host.app.displayed_status_message_is_error());
    assert_eq!(requests(host), before, "{key}");
    assert_eq!(host.app.buffers[0].to_string(), text, "{key}");
    assert_eq!(host.app.active().selection, selection, "{key}");
    assert_eq!(host.app.mode, crate::command::Mode::Normal, "{key}");
}

#[tokio::test]
async fn a_table_entry_follows_the_plugin_through_start_stop_and_restart() {
    let root = TestRuntimeRoot::new("table-plugin-lifecycle").unwrap();
    let mut host = configured_host(&root, BOUND);
    seed(&mut host, "abc def\n");
    // The configuration loads with no plugin configured at all, with one
    // line of advice that names the id.
    assert!(
        !key_errors(&host),
        "a plugin command needs no running plugin to load"
    );
    assert!(
        host.app.notifications().entries().iter().any(|entry| {
            entry.title == "Key bindings"
                && entry.severity == crate::notification::NotificationSeverity::Info
                && entry
                    .body
                    .contains("names plugin managed, but no plugins[] entry has that id")
        }),
        "{:?}",
        host.app.notifications().entries()
    );
    refused(&mut host, "F12", "plugin managed is not configured");
    // `x` keeps no other meaning while the plugin is away: nothing falls
    // through to the preset's selection key.
    refused(&mut host, "x", "plugin managed is not configured");

    host.app.config.plugins.push(configured(&root, "managed"));
    let mut events = host.start_plugins().unwrap();
    assert_ne!(phase(&host), Phase::Running);
    refused(&mut host, "F12", "plugin managed is starting");
    until(&mut host, &mut events, |host| {
        phase(host) == Phase::Running && host.app.plugins.instances.values().all(|i| i.registered)
    })
    .await;
    let first = host
        .app
        .plugins
        .commands
        .keys()
        .copied()
        .collect::<Vec<_>>();
    press(&mut host, "F12");
    assert_eq!(
        requests(&host),
        1,
        "{}",
        host.app.displayed_status_message()
    );
    assert!(host.app.displayed_status_message().contains("accepted"));

    lifecycle(&mut host, "plugin-stop managed");
    until(&mut host, &mut events, |host| phase(host) == Phase::Stopped).await;
    refused(&mut host, "F12", "plugin managed is not running");
    refused(&mut host, "x", "plugin managed is not running");

    lifecycle(&mut host, "plugin-restart managed");
    until(&mut host, &mut events, |host| {
        phase(host) == Phase::Running && host.app.plugins.instances.values().all(|i| i.registered)
    })
    .await;
    // A new process registers under new runtime identities; the key names
    // the command and so reaches the new one.
    assert!(
        host.app
            .plugins
            .commands
            .keys()
            .all(|id| !first.contains(id))
    );
    press(&mut host, "F12");
    assert_eq!(
        requests(&host),
        1,
        "{}",
        host.app.displayed_status_message()
    );
    lifecycle(&mut host, "plugin-stop managed");
    until(&mut host, &mut events, |host| {
        host.app.plugins.instances.is_empty()
    })
    .await;
}

#[test]
fn a_refused_or_disabled_plugin_says_why_its_keys_do_nothing() {
    let root = TestRuntimeRoot::new("table-plugin-refused").unwrap();
    let mut host = configured_host(&root, BOUND);
    seed(&mut host, "abc\n");
    let mut refused_config = configured(&root, "managed");
    refused_config.runyte = ">=99.0.0".into();
    host.app.config.plugins.push(refused_config);
    // Refused before a process starts.
    let _events = host.start_plugins().unwrap();
    host.sync_plugin_manager();
    assert_eq!(phase(&host), Phase::Failed);
    let diagnostic = host.app.plugins.manager_entries[0]
        .diagnostic
        .clone()
        .unwrap();
    refused(
        &mut host,
        "F12",
        &format!("plugin managed is not running: {diagnostic}"),
    );

    let root = TestRuntimeRoot::new("table-plugin-disabled").unwrap();
    let mut host = configured_host(&root, BOUND);
    seed(&mut host, "abc\n");
    let mut disabled = configured(&root, "managed");
    disabled.enabled = false;
    host.app.config.plugins.push(disabled);
    let _events = host.start_plugins().unwrap();
    host.sync_plugin_manager();
    refused(&mut host, "F12", "plugin managed is disabled");
}

#[test]
fn a_running_plugin_without_the_command_says_so() {
    let root = TestRuntimeRoot::new("table-plugin-missing").unwrap();
    let mut host = configured_host(
        &root,
        "key-tables:\n  text-normal:\n    bind:\n      F12: plugin.managed.frobnicate\n",
    );
    let _receiver = instance(&mut host, 0, config("managed"));
    host.application_message(0, registration(vec![command("upper")]))
        .unwrap();
    press(&mut host, "F12");
    assert_eq!(
        host.app.displayed_status_message(),
        "plugin.managed.frobnicate is unavailable: plugin managed has no command frobnicate; see :plugins"
    );
}

fn plugin_keys(host: &WorkspaceHost) -> Vec<(String, BindingScope)> {
    let mut keys = host
        .app
        .keymap()
        .bindings()
        .iter()
        .filter(|binding| matches!(binding.target, BindingTarget::Plugin(_)))
        .map(|binding| (binding.sequence.to_string(), binding.scope))
        .collect::<Vec<_>>();
    keys.sort_by(|left, right| left.0.cmp(&right.0));
    keys.dedup();
    keys
}

fn reload_with(host: &mut WorkspaceHost, path: &std::path::Path, text: &str) {
    std::fs::write(path, text).unwrap();
    lifecycle(host, "config-reload");
}

#[test]
fn a_table_entry_turns_off_the_default_key_and_primary_enter_until_it_is_removed() {
    let (root, mut host) = super::host();
    let path = root.join("config.yaml");
    std::fs::write(&path, "editor:\n  tab_width: 4\n").unwrap();
    host.app.note_loaded_config(&path);
    let bound = "key-tables:\n  text-normal:\n    bind:\n      F11: plugin.browser.open\n      F12: { action: plugin.browser.back, arg: '' }\n";
    reload_with(&mut host, &path, bound);

    let _receiver = instance(&mut host, 0, config("browser"));
    let mut back = command("back");
    back.context = api::CommandContext::View;
    back.default_binding = Some("-".into());
    let mut open = command("open");
    open.context = api::CommandContext::View;
    open.primary = true;
    host.register_plugin_commands(
        0,
        vec![back, open],
        Default::default(),
        [api::VIEW_DEFAULT_BINDINGS.into()].into(),
        crate::plugin::compatibility::HOST_VERSION.into(),
    )
    .unwrap();
    assert_eq!(plugin_keys(&host), [], "the table entries take their place");

    // Removing the entries gives the defaults back, without a restart.
    reload_with(&mut host, &path, "editor:\n  tab_width: 4\n");
    let view = BindingScope::Plugin(0);
    assert_eq!(
        plugin_keys(&host),
        [("-".to_owned(), view), ("Enter".to_owned(), view)]
    );
    // One entry turns off only its own command's default.
    reload_with(
        &mut host,
        &path,
        "key-tables:\n  text-normal:\n    bind:\n      F12: [move-right, plugin.browser.open]\n",
    );
    assert_eq!(plugin_keys(&host), [("-".to_owned(), view)]);

    // `plugins[].bindings` is read as before and still wins over a default.
    let (_root, mut host) = super::host();
    let mut cfg = config("browser");
    cfg.bindings.insert("back".into(), "F9".into());
    let _receiver = instance(&mut host, 0, cfg);
    let mut back = command("back");
    back.context = api::CommandContext::View;
    back.default_binding = Some("-".into());
    host.register_plugin_commands(
        0,
        vec![back],
        Default::default(),
        [api::VIEW_DEFAULT_BINDINGS.into()].into(),
        crate::plugin::compatibility::HOST_VERSION.into(),
    )
    .unwrap();
    assert_eq!(plugin_keys(&host), [("F9".to_owned(), view)]);
}

#[test]
fn a_table_entry_and_a_registered_key_coexist_until_they_collide() {
    let root = TestRuntimeRoot::new("table-plugin-collision").unwrap();
    let mut host = configured_host(
        &root,
        "key-tables:\n  text-normal:\n    bind:\n      F11: plugin.case.upper\n",
    );
    let mut cfg = config("case");
    cfg.bindings.insert("upper".into(), "F12".into());
    let mut receiver = instance(&mut host, 0, cfg);
    host.application_message(0, registration(vec![command("upper")]))
        .unwrap();
    next(&mut receiver);
    let normal = crate::command::Mode::Normal;
    assert!(matches!(
        host.app.keymap().lookup(normal, &KeySequence::parse("F12").unwrap()),
        Lookup::Exact(binding) if matches!(binding.target, BindingTarget::Plugin(_))
    ));
    seed(&mut host, "abc");
    press(&mut host, "F11");
    assert!(
        matches!(next(&mut receiver), api::HostMessage::Request { params, .. } if params.command == "upper")
    );

    // A registered key on a key a table already binds refuses the
    // registration, as it does for any configured key.
    let root = TestRuntimeRoot::new("table-plugin-collision-refused").unwrap();
    let mut host = configured_host(
        &root,
        "key-tables:\n  text-normal:\n    bind:\n      F12: plugin.case.lower\n",
    );
    let mut cfg = config("case");
    cfg.bindings.insert("upper".into(), "F12".into());
    let _receiver = instance(&mut host, 0, cfg);
    assert!(
        host.application_message(0, registration(vec![command("upper"), command("lower")]))
            .is_err()
    );
}

#[test]
fn moving_a_registered_key_into_a_table_installs_while_the_plugin_still_holds_it() {
    let (root, mut host) = super::host();
    let path = root.join("config.yaml");
    std::fs::write(&path, "editor:\n  tab_width: 4\n").unwrap();
    host.app.note_loaded_config(&path);
    let mut cfg = config("case");
    cfg.bindings.insert("upper".into(), "F12".into());
    let _receiver = instance(&mut host, 0, cfg);
    host.application_message(0, registration(vec![command("upper")]))
        .unwrap();
    // The plugin restarts with the new `plugins` only on the host's next
    // turn, after the keys are installed.
    reload_with(
        &mut host,
        &path,
        "key-tables:\n  text-normal:\n    bind:\n      F12: plugin.case.upper\n",
    );
    assert!(
        !key_errors(&host),
        "the same key for the same command is no collision"
    );
    assert!(matches!(
        host.app.keymap().lookup(
            crate::command::Mode::Normal,
            &KeySequence::parse("F12").unwrap()
        ),
        Lookup::Exact(binding) if matches!(binding.target, BindingTarget::PluginName(_))
    ));
    // Stopping the plugin keeps the table entry.
    host.stop_plugin(0, "stopped by user");
    assert!(matches!(
        host.app.keymap().lookup(
            crate::command::Mode::Normal,
            &KeySequence::parse("F12").unwrap()
        ),
        Lookup::Exact(binding) if matches!(binding.target, BindingTarget::PluginName(_))
    ));
}

fn lookup_target(host: &WorkspaceHost, scope: BindingScope, key: &str) -> Option<BindingTarget> {
    match host.app.keymap().lookup_in(
        crate::command::Mode::Normal,
        scope,
        &KeySequence::parse(key).unwrap(),
    ) {
        Lookup::Exact(binding) => Some(binding.target),
        _ => None,
    }
}

#[test]
fn a_registered_key_yields_only_where_the_table_entry_is_read() {
    // The table gives F12 to the same command in terminals only: in text the
    // registered key stays.
    let root = TestRuntimeRoot::new("table-plugin-yield-scope").unwrap();
    let mut host = configured_host(
        &root,
        "key-tables:\n  terminal-normal:\n    bind:\n      F12: plugin.case.upper\n",
    );
    let mut cfg = config("case");
    cfg.bindings.insert("upper".into(), "F12".into());
    let _receiver = instance(&mut host, 0, cfg);
    host.application_message(0, registration(vec![command("upper")]))
        .unwrap();
    assert!(matches!(
        lookup_target(&host, BindingScope::Global, "F12"),
        Some(BindingTarget::Plugin(_))
    ));
    assert!(matches!(
        lookup_target(&host, BindingScope::Terminal, "F12"),
        Some(BindingTarget::PluginName(_))
    ));
    assert!(matches!(
        lookup_target(&host, BindingScope::Directory, "F12"),
        Some(BindingTarget::Plugin(_))
    ));

    // A view command's key: the table entry in text-normal reaches the
    // plugin's view modes, which inherit it, so the registered key yields
    // there; another command on that key still collides.
    let root = TestRuntimeRoot::new("table-plugin-yield-view").unwrap();
    let mut host = configured_host(
        &root,
        "key-tables:\n  text-normal:\n    bind:\n      F12: plugin.browser.back\n",
    );
    let mut cfg = config("browser");
    cfg.bindings.insert("back".into(), "F12".into());
    let _receiver = instance(&mut host, 0, cfg);
    let mut back = command("back");
    back.context = api::CommandContext::View;
    host.application_message(0, registration(vec![back]))
        .unwrap();
    assert!(matches!(
        lookup_target(&host, BindingScope::Plugin(0), "F12"),
        Some(BindingTarget::PluginName(_))
    ));
    let root = TestRuntimeRoot::new("table-plugin-yield-view-other").unwrap();
    let mut host = configured_host(
        &root,
        "key-tables:\n  text-normal:\n    bind:\n      F12: plugin.browser.other\n",
    );
    let mut cfg = config("browser");
    cfg.bindings.insert("back".into(), "F12".into());
    let _receiver = instance(&mut host, 0, cfg);
    let mut back = command("back");
    back.context = api::CommandContext::View;
    assert!(
        host.application_message(0, registration(vec![back]))
            .is_err()
    );
}

#[test]
fn an_entry_nothing_reads_turns_off_no_default() {
    let (root, mut host) = super::host();
    let path = root.join("config.yaml");
    std::fs::write(&path, "editor:\n  tab_width: 4\n").unwrap();
    host.app.note_loaded_config(&path);
    // `unused` is a table of the person's own that no buffer type names and
    // no mode-enter enters.
    reload_with(
        &mut host,
        &path,
        "key-tables:\n  unused:\n    bind:\n      F12: plugin.browser.back\n",
    );
    let mut cfg = config("browser");
    cfg.bindings.insert("fwd".into(), "F9".into());
    let _receiver = instance(&mut host, 0, cfg);
    let mut back = command("back");
    back.context = api::CommandContext::View;
    back.default_binding = Some("-".into());
    host.register_plugin_commands(
        0,
        vec![back, command("fwd")],
        Default::default(),
        [api::VIEW_DEFAULT_BINDINGS.into()].into(),
        crate::plugin::compatibility::HOST_VERSION.into(),
    )
    .unwrap();
    let view = BindingScope::Plugin(0);
    let default = ("-".to_owned(), view);
    let registered = ("F9".to_owned(), BindingScope::Global);
    assert_eq!(plugin_keys(&host), [default.clone(), registered.clone()]);
    // Entered by a mode-enter, the table is read and the entry counts.
    reload_with(
        &mut host,
        &path,
        "key-tables:\n  unused:\n    bind:\n      F12: plugin.browser.back\n  text-normal:\n    bind:\n      F5: { action: mode-enter, arg: unused }\n",
    );
    assert_eq!(plugin_keys(&host), std::slice::from_ref(&registered));
    reload_with(&mut host, &path, "editor:\n  tab_width: 4\n");
    assert_eq!(plugin_keys(&host), [default.clone(), registered.clone()]);
    // A section refused whole, because it takes the plugin's F9, turns
    // nothing off: the keys in use stay those of the last good section.
    reload_with(
        &mut host,
        &path,
        "key-tables:\n  text-normal:\n    bind:\n      F12: plugin.browser.back\n      F9: move-left\n",
    );
    assert!(key_errors(&host));
    assert_eq!(plugin_keys(&host), [default.clone(), registered.clone()]);
    // A control table is no Normal or Select table: the entry is refused
    // and turns nothing off.
    reload_with(
        &mut host,
        &path,
        "key-tables:\n  prompt:\n    bind:\n      F12: plugin.browser.back\n",
    );
    assert!(key_errors(&host));
    assert_eq!(plugin_keys(&host), [default.clone(), registered.clone()]);
    // A removed member is not read.
    reload_with(
        &mut host,
        &path,
        "keys:\n  bind:\n    text-normal:\n      F12: plugin.browser.back\n",
    );
    assert_eq!(plugin_keys(&host), [default, registered]);
}

#[tokio::test]
async fn registered_and_default_keys_come_back_after_a_restart() {
    let root = TestRuntimeRoot::new("table-plugin-restart-keys").unwrap();
    let mut host = configured_host(
        &root,
        "key-tables:\n  terminal-normal:\n    bind:\n      F12: plugin.managed.upper\n",
    );
    let mut managed = configured(&root, "managed");
    managed.bindings.insert("upper".into(), "F12".into());
    host.app.config.plugins.push(managed);
    let mut events = host.start_plugins().unwrap();
    let running = |host: &WorkspaceHost| {
        phase(host) == Phase::Running && host.app.plugins.instances.values().all(|i| i.registered)
    };
    until(&mut host, &mut events, running).await;
    assert!(matches!(
        lookup_target(&host, BindingScope::Global, "F12"),
        Some(BindingTarget::Plugin(_))
    ));
    lifecycle(&mut host, "plugin-restart managed");
    until(&mut host, &mut events, |host| phase(host) != Phase::Running).await;
    until(&mut host, &mut events, running).await;
    assert!(matches!(
        lookup_target(&host, BindingScope::Global, "F12"),
        Some(BindingTarget::Plugin(_))
    ));
    assert!(matches!(
        lookup_target(&host, BindingScope::Terminal, "F12"),
        Some(BindingTarget::PluginName(_))
    ));
    lifecycle(&mut host, "plugin-stop managed");
    until(&mut host, &mut events, |host| {
        host.app.plugins.instances.is_empty()
    })
    .await;
}
