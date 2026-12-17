// SPDX-License-Identifier: MPL-2.0

//! The plugin controls through the input router. Only the physical
//! frontend may submit to a plugin, so every key of a sequence there must be
//! the frontend's own, fresh and presented, as at the provider decisions:
//! these tests supply each key position from every other source and check
//! that none completes a binding. The plugin itself receives only what a
//! surface sends when it closes (`input_finished`).
//!
//! No built-in plugin table has a sequence; the tests give them entries
//! through the checked seam. They run on every platform: the physical-input
//! flag decides the native handoff only on Windows, where the `handoff`
//! values asserted here depend on it, and the flag itself is asserted at
//! each step everywhere (`note_physical`).

use super::*;
use crate::{
    keymap::ui::{Action::*, Bindings, Decl, TableId},
    plugin::interaction::{Field, Value},
    test_support::TestRuntimeRoot,
};
use std::cell::Cell;

const CONFIRMATION: &[Decl] = &[
    Decl::new("Any-Enter", Some(Accept)),
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Any-Ctrl-c", Some(Cancel)),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("Ctrl-g Ctrl-n", Some(Cancel)),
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

fn with_entries(app: &mut App, entries: &[(TableId, &'static [Decl])]) {
    let ui = Bindings::with_test_entries(&[], entries, KeyStroke::char(' ')).unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
}

/// A plugin confirmation over a test table with sequences.
fn confirmation(label: &str) -> (App, TestRuntimeRoot) {
    let (mut app, root) = project(label);
    with_entries(&mut app, &[(TableId::PluginConfirmation, CONFIRMATION)]);
    super::control_router::plugin_confirmation(&mut app, &root);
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

/// What the plugin was sent, if the surface closed: whether it was
/// accepted, its values, and the context's foreground and native-handoff
/// flags.
fn sent(app: &App) -> Option<(bool, String, bool, bool)> {
    app.plugins
        .input_finished
        .last()
        .map(|(_, context, submission)| {
            (
                submission.accepted,
                format!("{:?}", submission.values),
                context.foreground_allowed,
                context.native_handoff_allowed,
            )
        })
}

thread_local! {
    /// The physical-input flag as each step of a binding found it.
    static PHYSICAL: Cell<Vec<bool>> = const { Cell::new(Vec::new()) };
}

fn note_physical(app: &mut App) {
    let physical = app.plugin_physical_input;
    PHYSICAL.with(|steps| {
        let mut seen = steps.take();
        seen.push(physical);
        steps.set(seen);
    });
}

fn physical_steps() -> Vec<bool> {
    PHYSICAL.with(Cell::take)
}

#[test]
fn fresh_physical_keys_complete_a_sequence_at_the_plugin_confirmation() {
    let (mut app, _root) = confirmation("control-plugin-fresh");
    app.after_control_step = Some(note_physical);
    stroke(&mut app, "Ctrl-g");
    assert_eq!(sent(&app), None, "a prefix decides nothing");
    assert_eq!(
        app.live_pending_display().as_deref(),
        Some("Ctrl-g … (plugin-confirmation; Esc drops the keys)")
    );
    stroke(&mut app, "Ctrl-y");
    assert_eq!(
        sent(&app),
        Some((true, r#"{"choice": Boolean(true)}"#.into(), true, true))
    );
    assert_eq!(physical_steps(), [true], "the key's authority, at its step");
    assert!(!app.plugin_physical_input);
    // The other way out: a sequence whose first step does not accept
    // carries no physical authority.
    let (mut app, _root) = confirmation("control-plugin-cancel");
    app.after_control_step = Some(note_physical);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-n");
    assert_eq!(sent(&app), Some((false, "{}".into(), false, false)));
    assert_eq!(physical_steps(), [false]);
    assert!(!app.plugin_physical_input);
}

/// A single key sends the plugin exactly what it did before the table had
/// sequences.
#[test]
fn a_single_key_sends_what_it_sent_before() {
    for spelling in ["Enter", "Shift-Enter", "Esc", "Ctrl-c"] {
        let (mut app, root) = project("control-plugin-single-before");
        super::control_router::plugin_confirmation(&mut app, &root);
        stroke(&mut app, spelling);
        let before = sent(&app);
        assert!(before.is_some(), "{spelling}");
        let (mut app, _root) = confirmation("control-plugin-single-after");
        stroke(&mut app, spelling);
        assert_eq!(sent(&app), before, "{spelling}");
    }
}

#[test]
fn held_replayed_pasted_and_replaced_keys_complete_no_plugin_sequence() {
    let undecided = |app: &App, case: &str| {
        assert_eq!(sent(app), None, "{case}");
        assert!(app.plugins.input.is_some(), "{case}");
        assert_eq!(app.pending_control, None, "{case}");
    };
    // A held completing key.
    let (mut app, _root) = confirmation("control-plugin-held-last");
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Ctrl-y");
    undecided(&app, "held Ctrl-y");
    // A held first key leaves nothing for a fresh second one.
    let (mut app, _root) = confirmation("control-plugin-held-first");
    repeated(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    undecided(&app, "held Ctrl-g");
    // A held key after a prefix is read by nobody, even one that would
    // submit alone; a fresh one still does.
    let (mut app, _root) = confirmation("control-plugin-held-after-prefix");
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Enter");
    undecided(&app, "Ctrl-g, held Enter");
    stroke(&mut app, "Enter");
    assert_eq!(sent(&app).map(|sent| sent.0), Some(true));
    // A replayed key at either position.
    let (mut app, _root) = confirmation("control-plugin-replayed-last");
    stroke(&mut app, "Ctrl-g");
    app.handle_replayed_input(key("Ctrl-y")).unwrap();
    undecided(&app, "replayed Ctrl-y");
    let (mut app, _root) = confirmation("control-plugin-replayed-first");
    app.handle_replayed_input(key("Ctrl-g")).unwrap();
    stroke(&mut app, "Ctrl-y");
    undecided(&app, "replayed Ctrl-g");
    // Text, a paste or a pointer press between the keys ends the prefix.
    for input in [
        InputEvent::Text("y".into()),
        InputEvent::ClipboardPaste,
        InputEvent::Pointer(crate::input::PointerEvent {
            column: 1,
            row: 1,
            kind: crate::input::PointerEventKind::Down(crate::input::PointerButton::Left),
            modifiers: Modifiers::NONE,
        }),
    ] {
        let (mut app, _root) = confirmation("control-plugin-text");
        stroke(&mut app, "Ctrl-g");
        app.handle_input(input.clone()).unwrap();
        assert_eq!(app.pending_control, None, "{input:?}");
        stroke(&mut app, "Ctrl-y");
        assert_ne!(sent(&app).map(|sent| sent.0), Some(true), "{input:?}");
    }
}

#[test]
fn every_key_of_a_plugin_sequence_waits_for_its_frame() {
    let (app, _root) = confirmation("control-plugin-presented-gate");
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
    let stale = host.prepare_frame(geometry).id;
    let painted = host.prepare_frame(geometry).id;
    assert!(!deliver(&mut host, "Ctrl-g", stale), "the first key");
    assert!(host.app().pending_control.is_none());
    assert!(deliver(&mut host, "Ctrl-g", painted));
    let shown = host.prepare_frame(geometry).id;
    assert!(!deliver(&mut host, "Ctrl-y", painted), "the completing key");
    assert_eq!(sent(host.app()), None);
    assert!(deliver(&mut host, "Ctrl-y", shown));
    assert_eq!(sent(host.app()).map(|sent| sent.0), Some(true));
}

/// The plugin closes its surface and opens an identical one while a prefix
/// is pending: a new instance, which the prefix does not reach.
#[test]
fn a_surface_the_plugin_replaces_under_a_prefix_drops_it() {
    let (mut app, root) = confirmation("control-plugin-replaced");
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    app.cancel_plugin_input(7, Some("u:test"));
    app.plugins.input_finished.clear();
    let surface = {
        super::control_router::plugin_confirmation(&mut app, &root);
        app.plugins.input.take().unwrap()
    };
    app.open_plugin_input(surface);
    assert_eq!(app.live_pending_display(), None);
    assert!(!app.input_requires_presented_approval(&key("Ctrl-y")));
    stroke(&mut app, "Ctrl-y");
    assert_eq!(sent(&app), None, "Ctrl-y alone is no answer");
    assert!(app.plugins.input.is_some());
}

/// A key that does not continue the prefix only drops it, and says so.
#[test]
fn a_key_that_does_not_continue_a_plugin_prefix_only_drops_it() {
    let (mut app, _root) = confirmation("control-plugin-unbound");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "x");
    assert_eq!(app.pending_control, None);
    assert_eq!(app.status, "Ctrl-g x is not bound here");
    assert_eq!(sent(&app), None);
    assert_eq!(
        app.plugins.input.as_ref().unwrap().values,
        [Value::Text(String::new())]
    );
    // `Esc` drops the prefix too, without cancelling.
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Esc");
    assert_eq!(app.pending_control, None);
    assert_eq!(sent(&app), None);
    assert!(app.plugins.input.is_some());
}

const PICKER: &[Decl] = &[
    Decl::new("Leader", None),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("Ctrl-g Ctrl-j", Some(Next)).then(&[Next]),
    Decl::new("F9", Some(Next)).then(&[Next]),
];

/// The plugin picker over a test table with sequences, its first row
/// selected.
fn picker(label: &str) -> (App, TestRuntimeRoot) {
    let (mut app, root) = project(label);
    with_entries(&mut app, &[(TableId::PluginPicker, PICKER)]);
    super::control_router::plugin_picker(&mut app, &root);
    picker_state(&mut app).selected = 0;
    (app, root)
}

fn picker_state(app: &mut App) -> &mut crate::picker::ListPicker {
    app.plugins.input.as_mut().unwrap().picker.as_mut().unwrap()
}

#[test]
fn a_plugin_picker_runs_sequences_and_steps() {
    let (mut app, _root) = picker("control-plugin-picker");
    app.after_control_step = Some(note_physical);
    stroke(&mut app, "Ctrl-g");
    assert_eq!(
        app.live_pending_display().as_deref(),
        Some("Ctrl-g … (plugin-picker; Esc drops the keys)")
    );
    stroke(&mut app, "Ctrl-j");
    assert_eq!(picker_state(&mut app).selected, 2, "next, next");
    assert_eq!(physical_steps(), [false, false]);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    assert_eq!(
        sent(&app),
        Some((true, r#"{"item": Text("gamma")}"#.into(), true, true))
    );
    assert_eq!(physical_steps(), [true]);
}

#[test]
fn held_replayed_and_pasted_keys_complete_no_plugin_picker_sequence() {
    let undecided = |app: &App, case: &str| {
        assert_eq!(sent(app), None, "{case}");
        assert!(app.plugins.input.is_some(), "{case}");
        assert_eq!(app.pending_control, None, "{case}");
    };
    let (mut app, _root) = picker("control-plugin-picker-held");
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Ctrl-y");
    undecided(&app, "held Ctrl-y");
    repeated(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    undecided(&app, "held Ctrl-g");
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Enter");
    undecided(&app, "Ctrl-g, held Enter");
    stroke(&mut app, "Ctrl-g");
    app.handle_replayed_input(key("Ctrl-y")).unwrap();
    undecided(&app, "replayed Ctrl-y");
    assert!(app.input_requires_presented_approval(&key("Ctrl-g")));
    // Typed text drops the prefix and is typed, with no report; pasted
    // text likewise.
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "a");
    assert_eq!(app.pending_control, None);
    assert_eq!(picker_state(&mut app).filter, "a");
    assert!(!app.status.contains("not bound"), "{}", app.status);
    stroke(&mut app, "Ctrl-g");
    app.handle_input(InputEvent::Text("l".into())).unwrap();
    assert_eq!(picker_state(&mut app).filter, "al");
    stroke(&mut app, "Ctrl-y");
    undecided(&app, "Ctrl-y after a paste");
}

/// A step after the surface was replaced does not run on the new one.
#[test]
fn plugin_picker_steps_stop_when_the_surface_is_replaced() {
    let (mut app, _root) = picker("control-plugin-picker-replaced");
    app.after_control_step = Some(|app| {
        super::control_router::plugin_picker(app, std::path::Path::new(""));
        let surface = app.plugins.input.take().unwrap();
        app.open_plugin_input(surface);
    });
    stroke(&mut app, "F9");
    // The new picker opens on its second row; one more `next` would have
    // moved it to the third.
    assert_eq!(picker_state(&mut app).selected, 1);
    assert_eq!(app.pending_control, None);
}

const FORM: &[Decl] = &[
    Decl::new("Any-Tab", Some(Next)),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("Ctrl-g Ctrl-h", Some(MoveStart)).then(&[Delete]),
    Decl::new("F9", Some(Next)).then(&[Next]),
];

/// Makes every field of the open form optional, so that it submits with
/// empty fields.
fn optional(app: &mut App) {
    for field in &mut app.plugins.input.as_mut().unwrap().fields {
        field.required = false;
    }
}

fn form_value(app: &App, field: usize) -> Value {
    app.plugins.input.as_ref().unwrap().values[field].clone()
}

#[test]
fn a_plugin_form_runs_sequences_and_steps_that_type_nothing() {
    let (mut app, root) = project("control-plugin-form");
    with_entries(&mut app, &[(TableId::PluginForm, FORM)]);
    super::control_router::plugin_form(&mut app, &root);
    optional(&mut app);
    app.after_control_step = Some(note_physical);
    app.handle_input(InputEvent::Text("abc".into())).unwrap();
    stroke(&mut app, "Ctrl-g");
    assert_eq!(
        app.live_pending_display().as_deref(),
        Some("Ctrl-g … (plugin-form; Esc drops the keys)")
    );
    stroke(&mut app, "Ctrl-h");
    assert_eq!(
        form_value(&app, 0),
        Value::Text("bc".into()),
        "start, delete"
    );
    assert_eq!(physical_steps(), [false, false]);
    // Typed text under a prefix drops it and is typed.
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "q");
    assert_eq!(app.pending_control, None);
    assert_eq!(form_value(&app, 0), Value::Text("qbc".into()));
    stroke(&mut app, "Ctrl-g");
    repeated(&mut app, "Ctrl-y");
    assert_eq!(sent(&app), None, "a held completing key");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    assert_eq!(
        sent(&app),
        Some((
            true,
            r#"{"name": Text("qbc"), "note": Text("")}"#.into(),
            true,
            true
        ))
    );
    assert_eq!(physical_steps(), [true]);
}

/// The form's owner follows the selected field: a step that moves onto a
/// choice field ends the binding there, since another table reads keys.
#[test]
fn plugin_form_steps_stop_when_the_field_changes_the_owner() {
    let (mut app, _root) = project("control-plugin-form-owner");
    with_entries(&mut app, &[(TableId::PluginForm, FORM)]);
    let choice = Field {
        kind: crate::plugin::interaction::Kind::Boolean,
        ..Field::text("flag", "Flag".into())
    };
    super::control_router::plugin_surface(
        &mut app,
        vec![Field::text("name", "Name".into()), choice],
        false,
        None,
    );
    stroke(&mut app, "F9");
    assert_eq!(
        app.plugins.input.as_ref().unwrap().selected,
        1,
        "the second `next` would have wrapped to the first field"
    );
}

/// Path completion is layered over the form and reads single keys: a key
/// it claims drops the form's prefix; a key it does not claim continues
/// the form's sequence.
#[test]
fn path_completion_claims_its_keys_before_the_forms_sequences() {
    let (mut app, root) = project("control-plugin-form-layered");
    with_entries(&mut app, &[(TableId::PluginForm, FORM)]);
    super::control_router::plugin_path_completion(&mut app, &root);
    assert!(app.input_requires_presented_approval(&key("Ctrl-g")));
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "Tab");
    assert_eq!(app.pending_control, None);
    assert_eq!(form_value(&app, 0), Value::Text("zeta-one".into()));
    assert_eq!(sent(&app), None, "completing never submits");
    // Hints show no more; a sequence typed with them showing still
    // submits through the form.
    let (mut app, root) = project("control-plugin-form-layered-submit");
    with_entries(&mut app, &[(TableId::PluginForm, FORM)]);
    super::control_router::plugin_path_completion(&mut app, &root);
    optional(&mut app);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    assert_eq!(
        sent(&app),
        Some((
            true,
            r#"{"note": Text(""), "path": Text("zeta")}"#.into(),
            true,
            true
        ))
    );
}

/// With every plugin owner but path completion running compound bindings,
/// a sequence in `prompt` or `picker` reaches the plugin form and picker,
/// which run it, and no longer refuses the table.
#[test]
fn inherited_sequences_reach_the_plugin_form_and_picker() {
    const SEQUENCE: &[Decl] = &[Decl::new("Ctrl-g Ctrl-y", Some(Accept))];
    for table in [TableId::Prompt, TableId::Picker] {
        let (mut app, root) = project("control-plugin-inherited");
        // The parent table's own entries replaced by the sequence, checked
        // for every owner that inherits it.
        with_entries(&mut app, &[(table, SEQUENCE)]);
        if table == TableId::Prompt {
            super::control_router::plugin_form(&mut app, &root);
        } else {
            super::control_router::plugin_picker(&mut app, &root);
        }
        optional(&mut app);
        stroke(&mut app, "Ctrl-g");
        stroke(&mut app, "Ctrl-y");
        assert_eq!(sent(&app).map(|sent| sent.0), Some(true), "{table:?}");
    }
}

/// `input-empty` at the plugin controls reads what can be typed there: the
/// picker's filter, or the selected text field; a boolean or choice field
/// takes no text, so nothing is typed in it.
#[test]
fn input_empty_reads_the_plugin_filter_and_the_selected_field() {
    use crate::keymap::ui::Condition;
    const PICKER_EMPTY: &[Decl] = &[
        Decl::new("Leader", None),
        Decl::new("F5", Some(Cancel)).when(Condition::InputEmpty),
    ];
    const FORM_EMPTY: &[Decl] = &[
        Decl::new("Any-Tab", Some(Next)),
        Decl::new("F5", Some(Cancel)).when(Condition::InputEmpty),
    ];
    let (mut app, root) = project("control-plugin-picker-empty");
    with_entries(&mut app, &[(TableId::PluginPicker, PICKER_EMPTY)]);
    super::control_router::plugin_picker(&mut app, &root);
    app.handle_input(InputEvent::Text("a".into())).unwrap();
    stroke(&mut app, "F5");
    assert_eq!(sent(&app), None, "a filter is typed");
    stroke(&mut app, "Backspace");
    assert_eq!(picker_state(&mut app).filter, "");
    stroke(&mut app, "F5");
    assert_eq!(sent(&app).map(|sent| sent.0), Some(false));

    let (mut app, _root) = project("control-plugin-form-empty");
    with_entries(&mut app, &[(TableId::PluginForm, FORM_EMPTY)]);
    let flag = Field {
        kind: crate::plugin::interaction::Kind::Boolean,
        ..Field::text("flag", "Flag".into())
    };
    super::control_router::plugin_surface(
        &mut app,
        vec![Field::text("name", "Name".into()), flag],
        false,
        None,
    );
    app.handle_input(InputEvent::Text("x".into())).unwrap();
    stroke(&mut app, "F5");
    assert_eq!(sent(&app), None, "the text field holds text");
    stroke(&mut app, "Tab");
    assert_eq!(app.plugins.input.as_ref().unwrap().selected, 1);
    stroke(&mut app, "F5");
    assert_eq!(
        sent(&app).map(|sent| sent.0),
        Some(false),
        "nothing is typed in a boolean field"
    );
}
