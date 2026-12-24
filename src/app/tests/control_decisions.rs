// SPDX-License-Identifier: MPL-2.0

//! The provider decisions through the input router. Only the physical
//! frontend may approve them, so every key of a sequence there must be the
//! frontend's own, fresh and presented: these tests supply each key
//! position from every other source and check that none completes a
//! binding.
//!
//! No built-in table has a sequence. `provider-overwrite` and the
//! `question` table `provider-reload` shares with `list-close` take test
//! entries through the checked seam; one test puts in, unchecked, an
//! approving later step that validation refuses.

use super::*;
use crate::{
    keymap::ui::{Action::*, Bindings, Decl, TableId},
    test_support::TestRuntimeRoot,
};

const OVERWRITE: &[Decl] = &[
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("Ctrl-g Ctrl-n", Some(Cancel)),
    Decl::new("F5", Some(Accept)).then(&[Cancel]),
];

const QUESTION: &[Decl] = &[
    Decl::new("Any-Tab", Some(Next)),
    Decl::new("Ctrl-g Ctrl-n", Some(Next)).then(&[Next]),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
];

/// `question` with an approving later step, which only the unchecked seam
/// lets in.
const LATER_STEP: &[Decl] = &[
    Decl::new("Any-Tab", Some(Next)),
    Decl::new("F6", Some(Next)).then(&[Accept]),
];

fn project(label: &str) -> (App, TestRuntimeRoot) {
    let root = TestRuntimeRoot::new(label).unwrap();
    let mut app = App::new_in_isolated_project(
        &*root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    seed(&mut app, "alpha\n");
    (app, root)
}

/// A provider overwrite open over a test table with sequences.
fn overwrite(label: &str) -> (App, TestRuntimeRoot) {
    let (mut app, root) = project(label);
    let ui = Bindings::with_test_entries(
        &[],
        &[(TableId::ProviderOverwrite, OVERWRITE)],
        KeyStroke::char(' '),
    )
    .unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    super::control_router::provider_overwrite(&mut app, &root);
    (app, root)
}

/// A provider reload open over a checked test `question` table.
fn reload(label: &str) -> (App, TestRuntimeRoot) {
    reload_with(
        label,
        Bindings::with_test_entries(&[], &[(TableId::Question, QUESTION)], KeyStroke::char(' '))
            .unwrap(),
    )
}

fn reload_with(label: &str, ui: Bindings) -> (App, TestRuntimeRoot) {
    let (mut app, root) = project(label);
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    super::control_router::provider_reload(&mut app, &root);
    (app, root)
}

fn key(spelling: &str) -> InputEvent {
    InputEvent::Key(KeyStroke::parse(spelling).unwrap())
}

fn stroke(app: &mut App, spelling: &str) {
    app.handle_input(key(spelling)).unwrap();
}

fn repeated(app: &mut App, spelling: &str) {
    app.handle_repeated_input(key(spelling)).unwrap();
}

/// `Some(true)` once accepted with a fresh context, `Some(false)` once
/// cancelled, `None` while undecided.
fn overwrite_decision(app: &App) -> Option<bool> {
    app.plugins
        .provider_overwrite_decision
        .as_ref()
        .map(|decision| decision.context.is_some())
}

#[test]
fn fresh_physical_keys_complete_a_sequence_at_the_overwrite() {
    let (mut app, _root) = overwrite("control-decision-fresh");
    stroke(&mut app, "Ctrl-g");
    assert_eq!(overwrite_decision(&app), None, "a prefix decides nothing");
    assert_eq!(
        app.live_pending_display().as_deref(),
        Some("Ctrl-g … (provider-overwrite; Esc drops the keys)")
    );
    stroke(&mut app, "Ctrl-y");
    assert_eq!(overwrite_decision(&app), Some(true));
    // The other way out.
    let (mut app, _root) = overwrite("control-decision-cancel");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-n");
    assert_eq!(overwrite_decision(&app), Some(false));
}

#[test]
fn a_repeated_key_neither_starts_extends_nor_completes_a_sequence() {
    // Completing.
    let (mut app, _root) = overwrite("control-decision-repeat-last");
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Ctrl-y");
    assert_eq!(overwrite_decision(&app), None);
    assert_eq!(app.pending_control, None, "the prefix went with it");
    assert!(app.plugins.provider_overwrite.is_some());
    // Starting: a held first key leaves nothing for a fresh second one.
    let (mut app, _root) = overwrite("control-decision-repeat-first");
    repeated(&mut app, "Ctrl-g");
    assert_eq!(app.pending_control, None);
    stroke(&mut app, "Ctrl-y");
    assert_eq!(overwrite_decision(&app), None);
    // Cancelling is not an approval, but a repeat does not complete it
    // either: a repeat is read alone, as before.
    let (mut app, _root) = overwrite("control-decision-repeat-cancel");
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Ctrl-n");
    assert_eq!(overwrite_decision(&app), None);
    assert_eq!(app.pending_control, None);
}

#[test]
fn a_replayed_key_never_reaches_a_provider_sequence() {
    // A physical prefix, then a replayed completing key.
    let (mut app, _root) = overwrite("control-decision-replayed-last");
    stroke(&mut app, "Ctrl-g");
    app.handle_replayed_input(key("Ctrl-y")).unwrap();
    assert_eq!(overwrite_decision(&app), None);
    assert_eq!(app.pending_control, None);
    // A replayed prefix, then a physical completing key.
    let (mut app, _root) = overwrite("control-decision-replayed-first");
    app.handle_replayed_input(key("Ctrl-g")).unwrap();
    stroke(&mut app, "Ctrl-y");
    assert_eq!(overwrite_decision(&app), None);
    // A whole macro: replaying cancels the surface without its context.
    let (mut app, _root) = overwrite("control-decision-macro");
    app.macros.insert('a', vec![key("Ctrl-g"), key("Ctrl-y")]);
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);
    assert_ne!(overwrite_decision(&app), Some(true));
    // Text, a paste or a pointer press between the keys ends the prefix.
    for input in [InputEvent::Text("y".into()), InputEvent::ClipboardPaste] {
        let (mut app, _root) = overwrite("control-decision-text");
        stroke(&mut app, "Ctrl-g");
        app.handle_input(input).unwrap();
        assert_eq!(app.pending_control, None);
        stroke(&mut app, "Ctrl-y");
        assert_eq!(overwrite_decision(&app), None);
    }
}

#[test]
fn every_key_of_a_provider_sequence_waits_for_its_frame() {
    let (app, _root) = overwrite("control-decision-presented-gate");
    // A prefix's key needs a presented frame here, unlike at an ordinary
    // confirmation; a key outside every sequence does not.
    assert!(app.input_requires_presented_approval(&key("Ctrl-g")));
    assert!(!app.input_requires_presented_approval(&key("Down")));
    let mut host = crate::workspace::WorkspaceHost::new(app);
    host.defer_frontend_presentation(true);
    let geometry = crate::ui::frame_geometry(ratatui::layout::Rect::new(0, 0, 100, 32));
    let deliver = |host: &mut crate::workspace::WorkspaceHost, spelling: &str, presented| {
        let input = key(spelling);
        let accepted = host.accepts_frontend_input(&input, Some(presented), false);
        if accepted {
            host.execute_frontend_input(input, false).unwrap();
        }
        accepted
    };
    let painted = host.prepare_frame(geometry).id;
    let stale = painted;
    let painted = host.prepare_frame(geometry).id;
    assert!(!deliver(&mut host, "Ctrl-g", stale), "the first key");
    assert!(host.app().pending_control.is_none());
    assert!(deliver(&mut host, "Ctrl-g", painted));
    let shown = host.prepare_frame(geometry).id;
    assert!(!deliver(&mut host, "Ctrl-y", painted), "the completing key");
    assert_eq!(overwrite_decision(host.app()), None);
    assert!(deliver(&mut host, "Ctrl-y", shown));
    assert_eq!(overwrite_decision(host.app()), Some(true));
}

#[test]
fn a_request_the_host_replaced_between_keys_is_another_instance() {
    let (mut app, _root) = overwrite("control-decision-replaced");
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    // The host withdraws this request and shows another for the same
    // document, with the same text.
    let buffer = app.active().buffer;
    app.clear_provider_overwrite("j:test:1");
    let context = crate::plugin::application::CapturedContext {
        foreground_allowed: true,
        native_handoff_allowed: true,
        action: None,
        pane: app.active_pane,
        buffer,
        terminal: None,
        attachment: app.plugins.attachment_generation,
        foreground: app.plugins.foreground_generation,
    };
    let revision = app.buffers[buffer].revision();
    app.show_provider_overwrite(
        "j:test:2".into(),
        buffer,
        revision,
        context,
        "Notes".into(),
        false,
    )
    .unwrap();
    assert_eq!(app.live_pending_display(), None);
    assert!(!app.input_requires_presented_approval(&key("Ctrl-y")));
    stroke(&mut app, "Ctrl-y");
    assert_eq!(overwrite_decision(&app), None, "Ctrl-y alone is no answer");
    assert!(app.plugins.provider_overwrite.is_some());
}

#[test]
fn an_approving_first_step_ends_the_binding_and_a_later_one_is_refused() {
    // `accept, cancel`: the accept stands.
    let (mut app, _root) = overwrite("control-decision-first-step");
    stroke(&mut app, "F5");
    assert_eq!(overwrite_decision(&app), Some(true));
    // Validation refuses an approving later step.
    const LATER: &[Decl] = &[Decl::new("F7", Some(Cancel)).then(&[Accept])];
    assert!(
        Bindings::with_test_entries(
            &[],
            &[(TableId::ProviderOverwrite, LATER)],
            KeyStroke::char(' ')
        )
        .is_err()
    );
    // The router refuses one in a table that escaped validation.
    assert!(
        Bindings::with_test_entries(
            &[],
            &[(TableId::Question, LATER_STEP)],
            KeyStroke::char(' ')
        )
        .is_err()
    );
    let (mut app, _root) = reload_with(
        "control-decision-later-step",
        Bindings::with_unchecked_entries(&[(TableId::Question, LATER_STEP)], KeyStroke::char(' '))
            .unwrap(),
    );
    stroke(&mut app, "F6");
    assert!(app.plugins.provider_reload_decision.is_none());
    assert_eq!(app.plugins.provider_reload.as_ref().unwrap().selected, 0);
    assert_eq!(
        app.status,
        "accept approves this choice and must be the binding's first step"
    );
}

#[test]
fn navigation_steps_at_the_reload_run_on_one_surface() {
    let (mut app, _root) = reload("control-decision-reload-steps");
    assert_eq!(app.plugins.provider_reload.as_ref().unwrap().selected, 2);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-n");
    assert_eq!(
        app.plugins.provider_reload.as_ref().unwrap().selected,
        1,
        "next, next"
    );
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    let decision = app.plugins.provider_reload_decision.as_ref().unwrap();
    assert_eq!(
        decision.choice,
        Some(crate::buffer::ProviderReloadChoice::KeepLocal)
    );
    assert!(decision.context.is_some());
}

#[test]
fn plugin_path_completion_refuses_sequences_and_the_review_approves_with_one_key_and_step() {
    const SEQUENCE: &[Decl] = &[Decl::new("Ctrl-g Ctrl-y", Some(Accept))];
    // The other plugin owners take them, through the router; path
    // completion, layered over the form, reads single keys.
    for table in [
        TableId::PluginConfirmation,
        TableId::PluginPicker,
        TableId::PluginForm,
        TableId::PluginChoice,
    ] {
        Bindings::with_test_entries(&[], &[(table, SEQUENCE)], KeyStroke::char(' ')).unwrap();
    }
    let error = Bindings::with_test_entries(
        &[],
        &[(TableId::PluginPathCompletion, SEQUENCE)],
        KeyStroke::char(' '),
    )
    .unwrap_err();
    assert!(error.contains("does not take sequences"), "{error}");
    // The context review takes sequences for its scrolling keys only: an
    // approving action, or several steps, takes one key there.
    const STEPS: &[Decl] = &[Decl::new("F9", Some(Next)).then(&[Previous])];
    for entries in [SEQUENCE, STEPS] {
        let error = Bindings::with_test_entries(
            &[],
            &[(TableId::ContextReview, entries)],
            KeyStroke::char(' '),
        )
        .unwrap_err();
        assert!(error.contains("approves with one key"), "{error}");
    }
    const SCROLL: &[Decl] = &[Decl::new("Ctrl-g Ctrl-d", Some(HalfPageDown))];
    Bindings::with_test_entries(
        &[],
        &[(TableId::ContextReview, SCROLL)],
        KeyStroke::char(' '),
    )
    .unwrap();
}

#[test]
fn a_held_key_after_a_prefix_approves_no_provider_decision() {
    // `Ctrl-g Enter` is no binding, and Enter alone accepts.
    let (mut app, _root) = overwrite("control-decision-held-after-prefix");
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Enter");
    assert_eq!(overwrite_decision(&app), None);
    assert!(app.plugins.provider_overwrite.is_some());
    assert_eq!(app.pending_control, None);
    // The surface stays live for the next fresh key.
    stroke(&mut app, "Enter");
    assert_eq!(overwrite_decision(&app), Some(true));
    let (mut app, _root) = reload("control-decision-held-after-prefix-reload");
    app.plugins.provider_reload.as_mut().unwrap().selected = 0;
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Enter");
    assert!(app.plugins.provider_reload_decision.is_none());
    assert!(app.plugins.provider_reload.is_some());
    // A held key that approves nothing is read by nobody after a prefix.
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Down");
    assert_eq!(app.plugins.provider_reload.as_ref().unwrap().selected, 0);
    assert_eq!(app.pending_control, None);
}

#[test]
fn whatever_ends_the_overwrite_between_two_keys_cancels_it() {
    type Between = fn(&mut App);
    let cases: [(&str, Between); 3] = [
        ("command", |app| {
            app.execute_command("path").unwrap();
        }),
        ("detach", |app| {
            app.note_plugin_frontend(false);
            app.cancel_frontend_input();
            app.note_plugin_frontend(true);
        }),
        ("edit", |app| {
            let buffer = app.active().buffer;
            app.apply_to_buffer(buffer, &Transaction::insert(0, "later "));
        }),
    ];
    for (name, between) in cases {
        let (mut app, _root) = overwrite("control-decision-between");
        stroke(&mut app, "Ctrl-g");
        between(&mut app);
        stroke(&mut app, "Ctrl-y");
        assert_eq!(overwrite_decision(&app), Some(false), "{name}");
        assert!(app.plugins.provider_overwrite.is_none(), "{name}");
    }
}

#[test]
fn a_pane_preview_over_a_decision_asks_for_no_presented_frame() {
    let (mut app, _root) = overwrite("control-decision-preview");
    app.split(Axis::Horizontal, None).unwrap();
    app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
        0, 0, 100, 32,
    )));
    app.begin_resize();
    assert!(app.pane_resize.is_some());
    let enter = key("Enter");
    assert!(!app.input_requires_presented_approval(&enter));
    assert!(!app.key_accepts_decision(KeyStroke::plain(KeyCode::Enter)));
    stroke(&mut app, "Enter");
    assert!(app.pane_resize.is_none(), "the preview took the key");
    assert_eq!(overwrite_decision(&app), None);
    assert!(app.plugins.provider_overwrite.is_some());
}

/// Path completion, layered over the form, reads single keys: a sequence
/// in its table, which validation refuses, is never run from an unchecked
/// one either.
#[test]
fn an_owner_that_refuses_sequences_cannot_run_one_from_an_unchecked_table() {
    const SEQUENCE: &[Decl] = &[
        Decl::new("Tab", Some(Accept)),
        Decl::new("Enter", Some(AcceptOrContinue)),
        Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    ];
    let (mut app, root) = project("control-decision-unchecked-plugin");
    let ui = Bindings::with_unchecked_entries(
        &[(TableId::PluginPathCompletion, SEQUENCE)],
        KeyStroke::char(' '),
    )
    .unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    super::control_router::plugin_path_completion(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    let surface = app.plugins.input.as_ref().unwrap();
    assert_eq!(
        surface.values[0],
        crate::plugin::interaction::Value::Text("zeta".into()),
        "nothing completed"
    );
    assert!(app.plugins.input_finished.is_empty());
    assert_eq!(app.pending_control, None);
}
