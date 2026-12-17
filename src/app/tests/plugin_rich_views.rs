// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::buffer::{PluginProjectionSource, PreparedPluginProjection};
use crate::plugin::{self, application as api, view};
use std::sync::{Arc, atomic::AtomicBool};

pub(super) fn model(ids: &[&str]) -> view::Model {
    serde_json::from_value(serde_json::json!({
        "title":"Rich list", "purpose":"list",
        "rows": ids.iter().map(|id| serde_json::json!({"id":id,"text":format!("{id} 猫"),"role":"ordinary" })).collect::<Vec<_>>()
    })).unwrap()
}

fn prepare(
    model: view::Model,
    source: PluginProjectionSource,
) -> (
    view::PreparedModel,
    PreparedPluginProjection,
    Vec<crate::syntax::Span>,
) {
    let mut model = view::PreparedModel::build(model, &AtomicBool::new(false)).unwrap();
    let body = std::mem::take(&mut Arc::get_mut(&mut model.projection).unwrap().text);
    let text = source.prepare(body);
    let spans = model.projection.spans.clone();
    (model, text, spans)
}

pub(super) fn fixture(model: view::Model) -> (App, usize, Arc<view::Projection>) {
    configured_fixture(Config::default(), model)
}

pub(super) fn configured_fixture(
    config: Config,
    model: view::Model,
) -> (App, usize, Arc<view::Projection>) {
    let mut app = App::new(config, None).unwrap();
    let (model, text, spans) = prepare(model, PluginProjectionSource::empty());
    let buffer = app.create_prepared_plugin_view(0, "v:1", &model, text, spans);
    app.switch_buffer(buffer);
    (app, buffer, model.projection)
}

pub(super) fn publish(
    app: &mut App,
    buffer: usize,
    old: &view::Projection,
    model: view::Model,
) -> Arc<view::Projection> {
    let (model, text, spans) = prepare(model, app.buffers[buffer].plugin_projection_source());
    let remap = model.projection.remap_from(old);
    assert!(app.publish_prepared_plugin_view(buffer, old, &model, text, spans, &remap));
    model.projection
}

#[test]
fn rich_projection_installs_unicode_columns_blocks_and_highlights_as_read_only_text() {
    let model = serde_json::from_value(serde_json::json!({
        "title":"Tasks", "purpose":"dashboard",
        "columns":[{"id":"name","label":"Name"},{"id":"state","label":"State"}],
        "rows":[{"id":"猫","text":"","role":"ordinary","cells":[{"text":"猫🐈","role":"heading"},{"text":"Ready","role":"muted"}]}],
        "status":{"text":"Connected","role":"muted"},
        "detail":{"text":"first\n猫 second","role":"ordinary"},"preview":{"text":"α\nβ","role":"ordinary"}
    })).unwrap();
    let (app, buffer, projection) = fixture(model);
    let text = app.buffers[buffer].text().to_string();
    assert!(text.contains("猫🐈"));
    assert!(text.contains("first\n猫 second"));
    assert!(text.contains("α\nβ"));
    let row = &projection.rows[0];
    assert_eq!(app.buffers[buffer].offset_to_row(row.from), row.line);
    assert_eq!(projection.line_rows[row.line], Some(0));
    assert!(projection.line_rows[..row.line].iter().all(Option::is_none));
    assert!(
        projection.line_rows[row.line + 1..]
            .iter()
            .all(Option::is_none)
    );
    assert!(!app.generated_highlights[&buffer].is_empty());
    assert!(app.buffers[buffer].is_read_only());
    assert!(!app.buffers[buffer].dirty);
}

#[test]
fn rich_projection_reorder_preserves_selection_direction_and_commit_time_scroll() {
    for reverse in [false, true] {
        let (mut app, buffer, old) = fixture(model(&["a", "b", "c"]));
        let (new, text, spans) = prepare(
            model(&["c", "b", "a"]),
            app.buffers[buffer].plugin_projection_source(),
        );
        // This input happens after worker capture and must remain authoritative.
        let start = old.rows[0].from + 1;
        let end = old.rows[2].from + 2;
        app.active_mut()
            .replace_selection(Selection::single(if reverse {
                Range::new(end, start)
            } else {
                Range::new(start, end)
            }));
        app.active_mut().scroll_row = old.rows[2].line;
        let remap = new.projection.remap_from(&old);
        assert!(app.publish_prepared_plugin_view(buffer, &old, &new, text, spans, &remap));
        let selected = app.active().selection.primary();
        assert_eq!(selected.anchor > selected.head, reverse);
        assert_eq!(selected.from(), new.projection.rows[0].from + 2);
        assert_eq!(selected.to(), new.projection.rows[2].from + 1);
        assert_eq!(app.active().scroll_row, new.projection.rows[0].line);
        assert!(app.active().preserve_scroll);
    }
}

#[test]
fn rich_projection_deleted_rows_choose_old_order_neighbor_then_position_and_empty() {
    let (mut app, buffer, old) = fixture(model(&["a", "b", "c"]));
    app.active_mut()
        .replace_selection(Selection::point(old.rows[1].from));
    app.active_mut().scroll_row = old.rows[1].line;
    let new = publish(&mut app, buffer, &old, model(&["c", "a"]));
    // a and c were equally close to b; a wins even after the new order reverses.
    assert_eq!(app.active().selection.primary().head, new.rows[1].from);
    assert_eq!(app.active().scroll_row, new.rows[1].line);
    let replaced = publish(&mut app, buffer, &new, model(&["x", "y", "z"]));
    assert_eq!(app.active().selection.primary().head, replaced.rows[1].from);
    publish(&mut app, buffer, &replaced, model(&[]));
    assert_eq!(app.active().selection.primary().head, 0);
    assert_eq!(app.active().scroll_row, 0);
}

#[test]
fn rich_projection_stale_preparation_cannot_replace_newer_text_or_selection() {
    let (mut app, buffer, old) = fixture(model(&["a"]));
    let (stale, text, spans) = prepare(
        model(&["stale"]),
        app.buffers[buffer].plugin_projection_source(),
    );
    let current = publish(&mut app, buffer, &old, model(&["current"]));
    app.active_mut()
        .replace_selection(Selection::point(current.rows[0].from + 2));
    let revision = app.buffers[buffer].revision();
    let remap = stale.projection.remap_from(&old);
    assert!(!app.publish_prepared_plugin_view(buffer, &old, &stale, text, spans, &remap));
    assert_eq!(app.buffers[buffer].revision(), revision);
    assert_eq!(app.buffers[buffer].text().to_string(), "current 猫\n");
    assert_eq!(app.active().selection.primary().head, 2);
}

#[test]
fn rich_projection_hidden_update_preserves_active_pane_and_visible_selection() {
    let (mut app, buffer, old) = fixture(model(&["a"]));
    app.switch_buffer(0);
    let pane = app.active_pane;
    let selection = app.active().selection.clone();
    publish(&mut app, buffer, &old, model(&["b"]));
    assert_eq!(app.active_pane, pane);
    assert_eq!(app.active().buffer, 0);
    assert_eq!(app.active().selection, selection);
}

pub(super) fn commands(
    app: &mut App,
    buffer: usize,
    model: view::Model,
    projection: Arc<view::Projection>,
) -> tokio::sync::mpsc::Receiver<plugin::HostMessage> {
    use crate::app::plugin_workflows::{Instance, RuntimeCommand};
    let (sender, receiver) = tokio::sync::mpsc::channel(32);
    let mut application = api::Instance::default();
    application.primary_commands.insert("enter".into());
    if model.rows.iter().any(|row| row.actions.is_some()) {
        application.features.insert(api::VIEW_ROW_ACTIONS.into());
    }
    application.views.insert(
        "v:1".into(),
        view::View {
            buffer,
            model: Arc::new(model),
            encoded: "{}".into(),
            projection,
            charge: 0,
            revision: 1,
            published: None,
            query: None,
            accepted_actions: 0,
        },
    );
    app.plugins.instances.insert(
        0,
        Instance {
            config: plugin::PluginConfig {
                runyte: format!("={}", crate::plugin::compatibility::HOST_VERSION),
                settings: Default::default(),
                id: "test".into(),
                api: crate::plugin::application::VERSION.to_owned(),
                capabilities: vec!["views".into()],
                enabled: true,
                executable: "/nonexistent/plugin".into(),
                args: vec![],
                bindings: Default::default(),
            },
            sender: plugin::Sender::new(sender),
            registered: true,
            application,
        },
    );
    for (id, name) in [(1, "enter"), (2, "refresh"), (3, "hidden")] {
        app.plugins.commands.insert(
            id,
            RuntimeCommand {
                presentation: None,
                alias: None,
                alias_name: None,
                arguments: vec![],
                id,
                plugin: 0,
                name: format!("plugin.test.{name}"),
                usage: String::new(),
                local: name.into(),
                description: name.into(),
                binding: None,
                default_binding: None,
                context: api::CommandContext::View,
            },
        );
    }
    app.plugins
        .presented_views
        .insert(app.active_pane, (buffer, 1));
    receiver
}

#[test]
fn rich_projection_headers_reject_primary_but_allow_refresh_and_gate_all_actions() {
    let mut value = model(&["a"]);
    value.status = Some(view::Block {
        text: "Status".into(),
        role: view::Role::Muted,
    });
    value.actions = vec!["enter".into(), "refresh".into()];
    let (mut app, buffer, projection) = fixture(value.clone());
    let row_offset = projection.rows[0].from;
    let mut receiver = commands(&mut app, buffer, value, projection);
    app.active_mut().replace_selection(Selection::point(0));
    assert!(matches!(
        app.invoke_plugin_arguments(1, "").unwrap(),
        CommandOutcome::UserError(_)
    ));
    assert!(receiver.try_recv().is_err());
    assert!(matches!(
        app.invoke_plugin_arguments(2, "").unwrap(),
        CommandOutcome::AsynchronousRequest(_)
    ));
    match receiver.try_recv().unwrap() {
        plugin::HostMessage::Application(api::HostMessage::Request { params, .. }) => {
            assert!(params.rows.is_empty())
        }
        other => panic!("unexpected {other:?}"),
    }
    receiver.try_recv().unwrap(); // Deadline.
    app.active_mut()
        .replace_selection(Selection::point(row_offset));
    app.invoke_plugin_arguments(1, "").unwrap();
    match receiver.try_recv().unwrap() {
        plugin::HostMessage::Application(api::HostMessage::Request { params, .. }) => {
            assert_eq!(params.rows, ["a"])
        }
        other => panic!("unexpected {other:?}"),
    }
    receiver.try_recv().unwrap();
    assert!(matches!(
        app.invoke_plugin_arguments(3, "").unwrap(),
        CommandOutcome::UserError(_)
    ));
    assert!(receiver.try_recv().is_err());
    assert!(app.open_plugin_actions());
    assert_eq!(app.list_actions.len(), 2);
}

#[test]
fn rich_projection_empty_view_retains_nonprimary_legacy_actions() {
    let value = model(&[]);
    let (mut app, buffer, projection) = fixture(value.clone());
    let mut receiver = commands(&mut app, buffer, value, projection);
    assert!(matches!(
        app.invoke_plugin_arguments(1, "").unwrap(),
        CommandOutcome::UserError(_)
    ));
    assert!(matches!(
        app.invoke_plugin_arguments(3, "").unwrap(),
        CommandOutcome::AsynchronousRequest(_)
    ));
    match receiver.try_recv().unwrap() {
        plugin::HostMessage::Application(api::HostMessage::Request { params, .. }) => {
            assert!(params.rows.is_empty())
        }
        other => panic!("unexpected {other:?}"),
    }
}

fn argument_action_fixture(
    ids: &[&str],
) -> (App, tokio::sync::mpsc::Receiver<plugin::HostMessage>) {
    let value = model(ids);
    let (mut app, buffer, projection) = fixture(value.clone());
    let receiver = commands(&mut app, buffer, value, projection);
    let command = app.plugins.commands.get_mut(&2).unwrap();
    command.local = "add".into();
    command.name = "plugin.test.add".into();
    command.usage = "plugin.test.add <title>".into();
    command.arguments = vec![plugin::arguments::Argument {
        name: "title".into(),
        kind: plugin::arguments::Kind::String,
    }];
    (app, receiver)
}

fn choose_argument_action(app: &mut App) {
    key(app, KeyCode::Tab, Modifiers::NONE);
    let list = app.list.as_mut().expect("Tab opens application actions");
    list.selected = list
        .items
        .iter()
        .position(|item| item.label == "add")
        .unwrap();
    key(app, KeyCode::Enter, Modifiers::NONE);
}

#[test]
fn plugin_action_arguments_open_palette_and_submit_quoted_unicode_on_populated_or_empty_views() {
    for ids in [vec!["a"], vec![]] {
        let (mut app, mut receiver) = argument_action_fixture(&ids);
        let buffer = app.active().buffer;
        let selection = app.active().selection.clone();
        choose_argument_action(&mut app);
        assert!(app.list.is_none());
        assert_eq!(app.mode, Mode::Command);
        assert_eq!(app.prompt_kind, PromptKind::Command);
        assert_eq!(app.command, "plugin.test.add ");
        assert_eq!(app.command_cursor, app.command.chars().count());
        assert_eq!(app.active().selection, selection);
        assert!(
            receiver.try_recv().is_err(),
            "Choosing add must not invoke it yet"
        );

        // Missing input remains correctable in the same palette.
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert_eq!(app.mode, Mode::Command);
        assert!(receiver.try_recv().is_err());
        for character in "\"Write 猫 release notes\"".chars() {
            press(&mut app, character);
        }
        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.active().buffer, buffer);
        match receiver.try_recv().unwrap() {
            plugin::HostMessage::Application(api::HostMessage::Request {
                method, params, ..
            }) => {
                assert_eq!(method, "command.invoke");
                assert_eq!(params.command, "add");
                assert_eq!(params.view.as_deref(), Some("v:1"));
                assert_eq!(params.rows, ids);
                assert!(matches!(params.arguments.get("title"),
                    Some(plugin::arguments::Scalar::String(title)) if title == "Write 猫 release notes"));
            }
            other => panic!("unexpected {other:?}"),
        }
        receiver.try_recv().unwrap(); // Request deadline.
        assert!(receiver.try_recv().is_err());
    }
}

#[test]
fn plugin_action_arguments_cancel_without_invoking_or_changing_selection() {
    let (mut app, mut receiver) = argument_action_fixture(&["a"]);
    app.active_mut()
        .replace_selection(Selection::single(Range::new(0, 2)));
    let selection = app.active().selection.clone();
    choose_argument_action(&mut app);
    assert_eq!(app.mode, Mode::Command);
    key(&mut app, KeyCode::Escape, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.active().selection, selection);
    assert!(receiver.try_recv().is_err());
}

/// Commits a publication as the host does: the buffer text and the live view
/// move to the new model together, and the next frame presents it.
fn commit(app: &mut App, value: view::Model) {
    let buffer = app.active().buffer;
    let live = &app.plugins.instances[&0].application.views["v:1"];
    let (old, revision) = (live.projection.clone(), live.revision);
    let projection = publish(app, buffer, &old, value.clone());
    let live = app
        .plugins
        .instances
        .get_mut(&0)
        .unwrap()
        .application
        .views
        .get_mut("v:1")
        .unwrap();
    live.model = Arc::new(value);
    live.projection = projection;
    live.revision = revision + 1;
    app.plugins
        .presented_views
        .insert(app.active_pane, (buffer, revision + 1));
}

fn open_action(app: &mut App, label: &str) {
    key(app, KeyCode::Tab, Modifiers::NONE);
    let list = app.list.as_mut().expect("Tab opens application actions");
    list.selected = list
        .items
        .iter()
        .position(|item| item.label == label)
        .unwrap();
}

#[test]
fn plugin_action_arguments_stale_menu_is_refused_before_opening_palette() {
    let (mut app, mut receiver) = argument_action_fixture(&["a"]);
    open_action(&mut app, "add");
    commit(&mut app, model(&["b"]));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.status.contains("reopen the actions"));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn plugin_action_menu_survives_a_redraw_that_keeps_the_selected_rows() {
    // A live counter republishes every second while the menu is open.
    let counted = |seconds: u32| {
        let mut value = model(&["a", "b"]);
        for row in &mut value.rows {
            row.text = format!("{} 00:00:{seconds:02}", row.id);
        }
        value
    };
    let (mut app, mut receiver) = argument_action_fixture(&["a", "b"]);
    commit(&mut app, counted(1));
    let row = app.plugins.instances[&0].application.views["v:1"]
        .projection
        .rows[1]
        .from;
    app.active_mut().replace_selection(Selection::point(row));
    open_action(&mut app, "enter");
    let buffer = app.active().buffer;
    let revision = app.buffers[buffer].revision();
    commit(&mut app, counted(2));
    commit(&mut app, counted(3));
    assert_ne!(app.buffers[buffer].revision(), revision);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    assert!(!app.status.contains("reopen the actions"), "{}", app.status);
    match receiver.try_recv().unwrap() {
        plugin::HostMessage::Application(api::HostMessage::Request { params, .. }) => {
            assert_eq!(params.command, "enter");
            assert_eq!(params.rows, ["b"]);
            assert_eq!(params.model_revision.as_deref(), Some("m:4"));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn plugin_action_menu_is_refused_when_a_redraw_changes_the_selected_rows() {
    let (mut app, mut receiver) = argument_action_fixture(&["a", "b"]);
    let row = app.plugins.instances[&0].application.views["v:1"]
        .projection
        .rows[0]
        .from;
    app.active_mut().replace_selection(Selection::point(row));
    open_action(&mut app, "hidden");
    // The selected row disappears; the selection falls to its neighbor.
    commit(&mut app, model(&["b"]));
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.status.contains("reopen the actions"));
    assert!(receiver.try_recv().is_err());
}

#[test]
fn plugin_action_without_arguments_still_invokes_directly_from_picker() {
    let (mut app, mut receiver) = argument_action_fixture(&["a"]);
    key(&mut app, KeyCode::Tab, Modifiers::NONE);
    let list = app.list.as_mut().unwrap();
    list.selected = list
        .items
        .iter()
        .position(|item| item.label == "enter")
        .unwrap();
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert_eq!(app.mode, Mode::Normal);
    match receiver.try_recv().unwrap() {
        plugin::HostMessage::Application(api::HostMessage::Request { params, .. }) => {
            assert_eq!(params.command, "enter");
            assert!(params.arguments.is_empty());
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn rich_projection_nonrow_selection_stays_positional_across_publication_and_return() {
    let mut value = model(&["a"]);
    value.status = Some(view::Block {
        text: "Connected".into(),
        role: view::Role::Muted,
    });
    let (mut app, buffer, old) = fixture(value.clone());
    app.active_mut().replace_selection(Selection::point(3));
    let new = publish(&mut app, buffer, &old, value.clone());
    assert_eq!(app.active().selection.primary().head, 3);
    let _receiver = commands(&mut app, buffer, value, new.clone());
    app.switch_buffer(0);
    app.present_plugin_view(buffer);
    assert_eq!(app.active().selection.primary().head, 3);
    app.active_mut().replace_selection(Selection::point(2));
    app.present_plugin_view(buffer);
    assert_eq!(app.active().selection.primary().head, 2);
}

#[test]
fn rich_projection_multiple_ranges_keep_primary_identity_and_clamp_shorter_columns() {
    let (mut app, buffer, old) = fixture(model(&["alpha", "beta", "gamma"]));
    app.active_mut().replace_selection(Selection::new(
        vec![
            Range::new(old.rows[0].from + 4, old.rows[0].from + 1),
            Range::new(old.rows[2].from + 1, old.rows[2].from + 4),
        ],
        1,
    ));
    let mut next = model(&["gamma", "beta", "alpha"]);
    next.rows[0].text = "猫".into();
    let new = publish(&mut app, buffer, &old, next);
    assert_eq!(app.active().selection.ranges().len(), 2);
    let primary = app.active().selection.primary();
    assert_eq!(primary.anchor, new.rows[0].from + 1);
    assert_eq!(primary.head, new.rows[0].from + 1);
    let other = app
        .active()
        .selection
        .ranges()
        .iter()
        .find(|range| range.anchor != primary.anchor)
        .unwrap();
    assert!(other.anchor > other.head);
    assert_eq!(other.head, new.rows[2].from + 1);
}

#[test]
fn rich_projection_return_restores_saved_selection_and_scroll_after_hidden_reorder() {
    let value = model(&["a", "b", "c"]);
    let (mut app, buffer, old) = fixture(value.clone());
    let _receiver = commands(&mut app, buffer, value, old.clone());
    app.present_plugin_view(buffer);
    app.active_mut()
        .replace_selection(Selection::single(Range::new(
            old.rows[1].from + 2,
            old.rows[1].from,
        )));
    app.active_mut().scroll_row = old.rows[1].line;
    app.active_mut().scroll_col = 2;
    app.switch_buffer(0);
    let selection = app.active().selection.clone();
    let new = publish(&mut app, buffer, &old, model(&["b", "c", "a"]));
    assert_eq!(app.active().buffer, 0);
    assert_eq!(app.active().selection, selection);
    app.present_plugin_view(buffer);
    assert_eq!(
        app.active().selection.primary(),
        Range::new(new.rows[0].from + 2, new.rows[0].from)
    );
    assert_eq!(app.active().scroll_row, new.rows[0].line);
    assert_eq!(app.active().scroll_col, 2);
    app.switch_buffer(0);
    app.present_plugin_view(buffer);
    assert_eq!(app.active().selection.primary().head, new.rows[0].from);
    app.host_close_buffer(buffer, false).unwrap();
    assert!(
        app.panes
            .values()
            .all(|pane| !pane.saved_view_positions.contains_key(&buffer))
    );
}

#[test]
fn rich_projection_native_switch_and_jump_restore_stable_rows_after_hidden_update() {
    for jump in [false, true] {
        let value = model(&["a", "b", "c"]);
        let (mut app, buffer, old) = fixture(value.clone());
        let _receiver = commands(&mut app, buffer, value, old.clone());
        app.present_plugin_view(buffer);
        app.active_mut()
            .replace_selection(Selection::point(old.rows[1].from + 1));
        app.active_mut().scroll_row = old.rows[1].line;
        app.switch_buffer(0);
        let new = publish(&mut app, buffer, &old, model(&["b", "a", "c"]));
        if jump {
            app.jump_in(true, true);
        } else {
            app.switch_buffer(buffer);
        }
        assert_eq!(app.active().buffer, buffer);
        assert_eq!(app.active().selection.primary().head, new.rows[0].from + 1);
        if !jump {
            assert_eq!(app.active().scroll_row, new.rows[0].line);
        }
    }
}

#[test]
fn rich_projection_saved_positions_remain_independent_between_panes() {
    let value = model(&["a", "b", "c"]);
    let (mut app, buffer, old) = fixture(value.clone());
    let _receiver = commands(&mut app, buffer, value, old.clone());
    app.present_plugin_view(buffer);
    let first = app.active_pane;
    app.active_mut()
        .replace_selection(Selection::point(old.rows[0].from + 1));
    app.split(Axis::Vertical, None).unwrap();
    let second = app.active_pane;
    app.active_mut()
        .replace_selection(Selection::point(old.rows[2].from + 2));
    app.switch_buffer(0);
    app.activate_pane(first);
    app.switch_buffer(0);
    let new = publish(&mut app, buffer, &old, model(&["c", "b", "a"]));
    app.present_plugin_view(buffer);
    assert_eq!(app.active().selection.primary().head, new.rows[2].from + 1);
    app.activate_pane(second);
    app.present_plugin_view(buffer);
    assert_eq!(app.active().selection.primary().head, new.rows[0].from + 2);
}

#[test]
fn rich_projection_first_native_presentation_starts_at_first_actionable_row() {
    let mut app = App::new(Config::default(), None).unwrap();
    let mut value = model(&["a"]);
    value.status = Some(view::Block {
        text: "Connected".into(),
        role: view::Role::Muted,
    });
    let (prepared, text, spans) = prepare(value.clone(), PluginProjectionSource::empty());
    let buffer = app.create_prepared_plugin_view(0, "v:1", &prepared, text, spans);
    let _receiver = commands(&mut app, buffer, value, prepared.projection.clone());
    app.present_plugin_view(buffer);
    assert_eq!(
        app.active().selection.primary().head,
        prepared.projection.rows[0].from
    );
}

#[test]
fn full_document_search_copy_and_header_replacement_cover_the_entire_body() {
    let body = format!("{}END猫", "record\n".repeat(20_000));
    let model = view::Model {
        title: "Full value".into(),
        document: Some(body.clone()),
        ..Default::default()
    };
    let (mut app, buffer, old) = fixture(model.clone());
    assert_eq!(app.buffers[buffer].text().to_string(), body);
    assert!(app.buffers[buffer].is_read_only());
    app.active_mut().replace_selection(Selection::point(0));
    app.commit_search(SearchQuery {
        pattern: "END猫".into(),
        mode: SearchMode::Sensitive,
        ..Default::default()
    });
    let matches = app.search_matches().unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].from(), body.chars().count() - 4);
    app.active_mut()
        .replace_selection(Selection::single(Range::new(0, body.chars().count())));
    let copied = app.yank_value(false);
    assert_eq!(copied.text, body);
    let last = app.buffers[buffer].line_to_offset(20_000) + 2;
    app.active_mut().replace_selection(Selection::point(last));
    app.active_mut().scroll_row = 19_900;
    let updated = view::Model {
        metadata: Some(vec![view::Metadata {
            label: "Format".into(),
            value: "Raw".into(),
        }]),
        ..model
    };
    let projection = publish(&mut app, buffer, &old, updated);
    assert_eq!(app.active().selection.primary().head, last + 12);
    assert_eq!(app.active().scroll_row, 19_901);
    assert_eq!(projection.document_line, Some(1));
}

#[test]
fn action_presentation_groups_labels_and_hides_discovery_without_revoking_primary() {
    use crate::plugin::presentation::Presentation;
    let presentation = |label: &str, group: &str, order, listed| Presentation {
        label: label.into(),
        group: Some(group.into()),
        order,
        listed,
    };
    let mut value = model(&["a"]);
    value.actions = vec!["enter".into(), "refresh".into(), "hidden".into()];
    value.action_presentation = Some(
        [(
            "refresh".into(),
            presentation("Refresh rows", "Browse", 1, true),
        )]
        .into(),
    );
    let (mut app, buffer, projection) = fixture(value.clone());
    let offset = projection.rows[0].from;
    let mut receiver = commands(&mut app, buffer, value, projection);
    app.plugins.commands.get_mut(&1).unwrap().presentation =
        Some(presentation("Open row", "Browse", 0, false));
    app.plugins.commands.get_mut(&2).unwrap().presentation =
        Some(presentation("Refresh table", "Database", 50, true));
    app.plugins.commands.get_mut(&3).unwrap().presentation =
        Some(presentation("Disconnect", "Database", 2, true));
    app.active_mut().replace_selection(Selection::point(offset));
    assert_eq!(
        app.plugin_binding_description(crate::keymap::BindingTarget::Plugin(2)),
        Some("Refresh rows")
    );
    assert!(app.open_plugin_actions());
    let picker = app.list.as_ref().unwrap();
    assert_eq!(picker.visible_indices().len(), 2);
    assert_eq!(picker.selected_item().unwrap().label, "Refresh rows");
    let overlays = app.overlay_snapshots();
    let overlay = overlays
        .iter()
        .find(|overlay| overlay.rows.iter().any(|row| row.heading))
        .unwrap();
    assert_eq!(
        overlay
            .rows
            .iter()
            .filter(|row| row.heading)
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        ["Browse", "Database"]
    );
    assert_eq!(overlay.selected, Some(1));
    app.list = None;
    assert!(matches!(
        app.invoke_plugin_arguments(1, "").unwrap(),
        CommandOutcome::AsynchronousRequest(_)
    ));
    assert!(matches!(
        receiver.try_recv().unwrap(),
        plugin::HostMessage::Application(api::HostMessage::Request { .. })
    ));
}

#[test]
fn configured_prompt_acceptance_preserves_plugin_handoff_authority_for_fresh_input_only() {
    for (configured, spelling, fresh) in [
        (false, "Enter", true),
        (false, "Shift-Enter", false),
        (true, "Ctrl-F9", true),
    ] {
        for delivery in ["fresh", "repeat", "replay"] {
            let value = model(&["row"]);
            let (mut app, buffer, projection) = fixture(value.clone());
            let mut receiver = commands(&mut app, buffer, value, projection);
            if configured {
                let compiled = crate::keymap::configured::compile(
                    &serde_yaml::from_str(
                        "control-tables: {command-prompt: {Any-Enter: null, Ctrl-F9: accept}}",
                    )
                    .unwrap(),
                    &app.keymap,
                );
                assert!(compiled.errors.is_empty());
                app.keymap = compiled.keymap;
            }
            app.open_prompt_with_value(PromptKind::Command, "plugin.test.refresh".into());
            let input = InputEvent::Key(KeyStroke::parse(spelling).unwrap());
            match delivery {
                "fresh" => app.handle_input(input).unwrap(),
                "repeat" => app.handle_repeated_input(input).unwrap(),
                "replay" => app.handle_replayed_input(input).unwrap(),
                _ => unreachable!(),
            }
            assert!(
                receiver.try_recv().is_ok(),
                "{configured} {spelling} {delivery}: {}",
                app.status
            );
            let requests = &app.plugins.instances[&0].application.requests;
            assert_eq!(requests.len(), 1);
            assert_eq!(
                requests.values().next().unwrap().native_handoff_allowed,
                !cfg!(windows) || (fresh && delivery == "fresh"),
                "{configured} {spelling} {delivery}"
            );
            assert!(!app.plugin_physical_input);
        }
    }
}
#[test]
fn configured_list_acceptance_preserves_plugin_handoff_authority_for_fresh_input_only() {
    for (configured, spelling, fresh) in [
        (None, "Enter", true),
        (None, "Shift-Enter", false),
        (Some("Ctrl-F9"), "Ctrl-F9", true),
        (Some("Shift-Enter"), "Shift-Enter", true),
        (Some("Esc"), "Esc", true),
    ] {
        for delivery in ["fresh", "repeat", "replay"] {
            let value = model(&["row"]);
            let (mut app, buffer, projection) = fixture(value.clone());
            let mut receiver = commands(&mut app, buffer, value, projection);
            if let Some(binding) = configured {
                let compiled = crate::keymap::configured::compile_configuration(
                    &serde_yaml::from_str(&format!(
                        "key-tables: {{list: {{bind: {{'{binding}': list-accept}}}}}}"
                    ))
                    .unwrap(),
                    &app.keymap,
                );
                assert!(compiled.errors.is_empty());
                app.keymap = compiled.keymap;
            }
            assert!(app.open_plugin_actions());
            let input = InputEvent::Key(KeyStroke::parse(spelling).unwrap());
            match delivery {
                "fresh" => app.handle_input(input).unwrap(),
                "repeat" => app.handle_repeated_input(input).unwrap(),
                "replay" => app.handle_replayed_input(input).unwrap(),
                _ => unreachable!(),
            }
            assert!(
                receiver.try_recv().is_ok(),
                "{configured:?} {spelling} {delivery}: {}",
                app.status
            );
            let requests = &app.plugins.instances[&0].application.requests;
            assert_eq!(requests.len(), 1);
            assert_eq!(
                requests.values().next().unwrap().native_handoff_allowed,
                !cfg!(windows) || (fresh && delivery == "fresh"),
                "{configured:?} {spelling} {delivery}"
            );
            assert!(!app.plugin_physical_input);
        }
    }
}
