// SPDX-License-Identifier: MPL-2.0

//! Control bindings of several keys and steps, through the input router.
//!
//! No built-in control table has one yet, so these tests give the program
//! menu and the confirmation test-only entries through
//! `Bindings::with_test_entries`.

use super::*;
use crate::{
    keymap::ui::{Action::*, Bindings, Condition, Decl, TableId},
    test_support::TestRuntimeRoot,
};

const PROGRAM: &[Decl] = &[
    Decl::new("Ctrl-g Ctrl-g", Some(Next)).then(&[Next]),
    Decl::new("Ctrl-g Ctrl-c", Some(Cancel)).then(&[Next]),
    Decl::new("Ctrl-g Ctrl-p", Some(Previous)),
    Decl::new("Ctrl-e", Some(Cancel)).when(Condition::PersistentSession),
];

const CONFIRMATION: &[Decl] = &[
    Decl::new("Any-Enter", Some(Accept)),
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Ctrl-y Ctrl-y", Some(Accept)),
    Decl::new("Ctrl-y Ctrl-n", Some(Cancel)),
    Decl::new("F5", Some(Accept)).then(&[Cancel]),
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
    app.programs = crate::external_open::ProgramCache::load(Some(root.join("programs")));
    seed(&mut app, "alpha\n");
    let ui = Bindings::with_test_entries(
        &[
            (TableId::ProgramActions, PROGRAM),
            (TableId::Confirmation, CONFIRMATION),
        ],
        KeyStroke::char(' '),
    )
    .unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    (app, root)
}

fn stroke(app: &mut App, spelling: &str) {
    app.handle_input(InputEvent::Key(KeyStroke::parse(spelling).unwrap()))
        .unwrap();
}

fn open_menu(app: &mut App) {
    app.program_action_menu = Some(ProgramActionMenu {
        choice: ProgramChoice {
            program: "viewer".into(),
            system: false,
            remembered: true,
            is_default: false,
        },
        actions: vec![
            ProgramAction::Delete,
            ProgramAction::SetDefault,
            ProgramAction::Delete,
        ],
        selected: 0,
    });
}

fn selected(app: &App) -> Option<usize> {
    app.program_action_menu.as_ref().map(|menu| menu.selected)
}

fn message(app: &App) -> String {
    app.live_pending_display()
        .unwrap_or_else(|| app.displayed_status_message().to_owned())
}

#[test]
fn a_two_key_sequence_runs_its_steps_in_a_menu() {
    let (mut app, _root) = project("control-sequence-menu");
    open_menu(&mut app);
    stroke(&mut app, "Ctrl-g");
    // The prefix does nothing yet, and the message line shows it.
    assert_eq!(selected(&app), Some(0));
    assert_eq!(
        message(&app),
        "Ctrl-g … (program-actions; Esc drops the keys)"
    );
    stroke(&mut app, "Ctrl-g");
    assert_eq!(selected(&app), Some(2), "next, next");
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-p");
    assert_eq!(selected(&app), Some(1));
    // Single keys keep their meaning.
    stroke(&mut app, "Down");
    assert_eq!(selected(&app), Some(2));
}

#[test]
fn esc_or_an_unmatched_key_drops_the_prefix_only() {
    let (mut app, _root) = project("control-sequence-drop");
    open_menu(&mut app);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Esc");
    assert_eq!(selected(&app), Some(0), "Esc did not also cancel");
    assert!(app.program_action_menu.is_some());
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Down");
    assert_eq!(selected(&app), Some(0), "Down did not also move");
    assert_eq!(message(&app), "Ctrl-g Down is not bound here");
    // The next key is read afresh.
    stroke(&mut app, "Esc");
    assert!(app.program_action_menu.is_none());
}

#[test]
fn steps_after_the_control_closes_are_dropped() {
    let (mut app, _root) = project("control-sequence-close");
    open_menu(&mut app);
    // Cancel closes the menu; the `next` after it must not run, which would
    // find no menu.
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-c");
    assert!(app.program_action_menu.is_none());
}

#[test]
fn a_prefix_belongs_to_the_control_that_read_it() {
    let (mut app, _root) = project("control-sequence-covered");
    open_menu(&mut app);
    stroke(&mut app, "Ctrl-g");
    // A confirmation covers the menu: its keys are its own.
    app.buffer_discard_confirmation = Some(app.active().buffer);
    assert_eq!(app.live_pending_display(), None, "not shown while covered");
    stroke(&mut app, "Ctrl-g");
    assert!(app.buffer_discard_confirmation.is_some());
    stroke(&mut app, "Esc");
    // Uncovered, the menu starts again: the earlier prefix is gone.
    stroke(&mut app, "Ctrl-g");
    assert_eq!(selected(&app), Some(0));
    assert!(app.live_pending_display().is_some());
    // Text, a paste or a pointer press ends the prefix.
    app.handle_input(InputEvent::Text("x".into())).unwrap();
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "Ctrl-g");
    app.note_frontend_attached();
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "Ctrl-g");
    app.program_action_menu = None;
    assert_eq!(app.live_pending_display(), None, "closed");
}

#[test]
fn a_conditional_entry_applies_only_while_its_condition_holds() {
    let (mut app, _root) = project("control-sequence-condition");
    open_menu(&mut app);
    app.persistent_session = false;
    stroke(&mut app, "Ctrl-e");
    assert!(app.program_action_menu.is_some());
    app.persistent_session = true;
    stroke(&mut app, "Ctrl-e");
    assert!(app.program_action_menu.is_none());
}

#[test]
fn an_approval_reached_by_a_sequence_meets_the_single_key_gates() {
    let (mut app, _root) = project("control-sequence-approval");
    let buffer = app.active().buffer;
    // A fresh sequence accepts.
    app.buffer_discard_confirmation = Some(buffer);
    stroke(&mut app, "Ctrl-y");
    assert!(
        app.buffer_discard_confirmation.is_some(),
        "a prefix approves nothing"
    );
    stroke(&mut app, "Ctrl-y");
    assert!(app.buffer_discard_confirmation.is_none());
    assert_eq!(text(&app), "");
    // A held key cannot complete it, and the prefix goes with it.
    seed(&mut app, "alpha\n");
    app.buffer_discard_confirmation = Some(buffer);
    stroke(&mut app, "Ctrl-y");
    app.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('y')))
        .unwrap();
    assert!(app.buffer_discard_confirmation.is_some());
    assert_eq!(app.live_pending_display(), None);
    assert_eq!(text(&app), "alpha\n");
    // A held prefix key and a fresh completing key: only the last key
    // carries authority, and it is a fresh press.
    app.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('y')))
        .unwrap();
    stroke(&mut app, "Ctrl-y");
    assert!(app.buffer_discard_confirmation.is_none());
    // A replayed sequence is treated as a replayed single key: ordinary
    // confirmations may be accepted by a macro.
    seed(&mut app, "alpha\n");
    app.buffer_discard_confirmation = Some(buffer);
    app.macros.insert(
        'a',
        vec![
            InputEvent::Key(KeyStroke::ctrl('y')),
            InputEvent::Key(KeyStroke::ctrl('y')),
        ],
    );
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);
    assert!(app.buffer_discard_confirmation.is_none());
    // The gates classify a key by the binding it completes.
    app.buffer_discard_confirmation = Some(buffer);
    let ctrl_y = KeyStroke::ctrl('y');
    assert!(!app.key_accepts_decision(ctrl_y), "a prefix is no approval");
    stroke(&mut app, "Ctrl-y");
    assert!(app.key_accepts_decision(ctrl_y));
    assert!(!app.key_accepts_decision(KeyStroke::ctrl('n')));
    assert!(app.input_requires_presented_approval(&InputEvent::Key(ctrl_y)));
    stroke(&mut app, "Ctrl-n");
    assert!(app.buffer_discard_confirmation.is_none());
    assert_eq!(app.displayed_status_message(), "discard cancelled");
}

#[test]
fn an_approving_first_step_ends_the_binding() {
    let (mut app, _root) = project("control-sequence-first-step");
    app.buffer_discard_confirmation = Some(app.active().buffer);
    stroke(&mut app, "F5");
    assert!(app.buffer_discard_confirmation.is_none());
    assert_ne!(app.displayed_status_message(), "discard cancelled");
    assert_eq!(text(&app), "");
}

#[test]
fn a_text_key_after_a_prefix_is_still_typed() {
    const PICKER: &[Decl] = &[
        Decl::new("Ctrl-x Ctrl-y", Some(Next)),
        Decl::new("Any-Esc", Some(Cancel)),
    ];
    let (mut app, _root) = project("control-sequence-text");
    let ui =
        Bindings::with_test_entries(&[(TableId::Picker, PICKER)], KeyStroke::char(' ')).unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    app.open_project_picker().unwrap();
    stroke(&mut app, "Ctrl-x");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "a");
    assert_eq!(app.picker.as_ref().unwrap().query, "a");
    assert_eq!(app.live_pending_display(), None);
}
