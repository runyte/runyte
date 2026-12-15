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
    // The confirmations that inherit `confirmation` do not take sequences
    // yet, so they are detached from it here.
    let ui = Bindings::with_test_entries(
        &[
            (TableId::FilesystemConfirmation, &[TableId::Navigation]),
            (TableId::TreeDestination, &[]),
            (TableId::ProviderOverwrite, &[]),
            (TableId::PluginConfirmation, &[]),
        ],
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

/// Opens the next buffer discard confirmation the way every opening site
/// does.
fn reopen_discard(app: &mut App) {
    app.note_control_opened();
    app.buffer_discard_confirmation = Some(app.active().buffer);
}

#[test]
fn a_prefix_does_not_reach_a_confirmation_opened_over_its_control() {
    // Probe: a prefix at the buffer discard, a directory reload opened over
    // it without a key; the held-key and presented-frame gates must see the
    // reload's own keys.
    let (mut app, root) = project("control-sequence-covered-gates");
    app.buffer_discard_confirmation = Some(app.active().buffer);
    stroke(&mut app, "Ctrl-y");
    app.directory_reload_confirmation = Some(DirectoryReloadConfirmation {
        buffer: app.active().buffer,
        destination: Some(root.join("child")),
        focus_entry: None,
    });
    let enter = KeyStroke::plain(KeyCode::Enter);
    assert!(app.key_accepts_decision(enter));
    assert!(app.input_requires_presented_approval(&InputEvent::Key(enter)));
    app.handle_repeated_input(InputEvent::Key(enter)).unwrap();
    assert!(
        app.directory_reload_confirmation.is_some(),
        "a held Enter accepts nothing"
    );
    // Nor does the reload's Ctrl-y complete the discard's prefix.
    assert!(!app.key_accepts_decision(KeyStroke::ctrl('y')));
}

#[test]
fn a_prefix_does_not_reach_the_next_instance_of_its_control() {
    // Probe: a prefix at one buffer discard, the confirmation closed
    // without a key, keys typed in the editor, a new one opened: one press
    // must not accept it.
    let (mut app, _root) = project("control-sequence-next-instance");
    app.buffer_discard_confirmation = Some(app.active().buffer);
    stroke(&mut app, "Ctrl-y");
    app.buffer_discard_confirmation = None;
    stroke(&mut app, "l");
    stroke(&mut app, "h");
    reopen_discard(&mut app);
    stroke(&mut app, "Ctrl-y");
    assert!(app.buffer_discard_confirmation.is_some());
    assert!(app.live_pending_display().is_some(), "a new prefix");
    // Replaced without any key in between: the next confirmation of a queue.
    reopen_discard(&mut app);
    assert_eq!(app.live_pending_display(), None);
    assert!(!app.key_accepts_decision(KeyStroke::ctrl('y')));
    stroke(&mut app, "Ctrl-y");
    assert!(app.buffer_discard_confirmation.is_some());
}

#[test]
fn a_presented_frame_does_not_carry_a_prefix_to_a_replaced_instance() {
    // The frame showing the first confirmation was painted before the first
    // key; the instance changed before the second.
    let (mut app, _root) = project("control-sequence-presented");
    app.buffer_discard_confirmation = Some(app.active().buffer);
    let enter = InputEvent::Key(KeyStroke::ctrl('y'));
    assert!(
        !app.input_requires_presented_approval(&enter),
        "a prefix needs no frame"
    );
    stroke(&mut app, "Ctrl-y");
    assert!(app.input_requires_presented_approval(&enter));
    reopen_discard(&mut app);
    assert!(!app.input_requires_presented_approval(&enter));
    stroke(&mut app, "Ctrl-y");
    assert!(
        app.buffer_discard_confirmation.is_some(),
        "only a prefix again"
    );
}

#[test]
fn the_held_first_key_cannot_complete_its_own_sequence() {
    let (mut app, _root) = project("control-sequence-held-first");
    app.buffer_discard_confirmation = Some(app.active().buffer);
    // The first press is physical, its auto-repeat completes `Ctrl-y Ctrl-y`.
    stroke(&mut app, "Ctrl-y");
    for _ in 0..3 {
        app.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('y')))
            .unwrap();
        assert!(app.buffer_discard_confirmation.is_some());
    }
}

#[test]
fn a_step_that_opens_another_menu_ends_the_binding() {
    let (mut app, _root) = project("control-sequence-step-opens");
    open_menu(&mut app);
    // The first `next` opens another program menu the way the editor opens
    // one; the second `next` must not move it.
    app.after_control_step = Some(|app| {
        if selected(app) == Some(1) {
            app.note_control_opened();
            open_menu(app);
        }
    });
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-g");
    assert_eq!(selected(&app), Some(0));
}

#[test]
fn a_prefix_is_dropped_by_every_input_it_does_not_continue() {
    let start = |label| {
        let (mut app, root) = project(label);
        open_menu(&mut app);
        stroke(&mut app, "Ctrl-g");
        assert!(app.live_pending_display().is_some());
        (app, root)
    };
    // Text, a paste, a pointer press.
    for input in [InputEvent::Text("x".into()), InputEvent::ClipboardPaste] {
        let (mut app, _root) = start("control-sequence-drop-input");
        app.handle_input(input).unwrap();
        assert_eq!(app.pending_control, None);
    }
    // Focus lost, or no frontend attached.
    let (mut app, _root) = start("control-sequence-drop-focus");
    app.cancel_frontend_input();
    assert_eq!(app.pending_control, None);
    // A frontend attaches.
    let (mut app, _root) = start("control-sequence-drop-attach");
    app.note_frontend_attached();
    assert_eq!(app.pending_control, None);
    // A pane change makes another instance.
    let (mut app, _root) = start("control-sequence-drop-pane");
    let pane = app.active_pane;
    app.split(Axis::Horizontal, None).unwrap();
    assert_ne!(app.active_pane, pane);
    assert_eq!(app.live_pending_display(), None);
    // A key no control reads.
    let (mut app, _root) = start("control-sequence-drop-editor");
    app.program_action_menu = None;
    stroke(&mut app, "l");
    assert_eq!(app.pending_control, None);
    // The first layer: pane geometry, context review, macro replay, the
    // provider surfaces, plugin input, a repeat under list-close.
    let (mut app, _root) = start("control-sequence-drop-describe");
    app.split(Axis::Horizontal, None).unwrap();
    app.begin_resize();
    stroke(&mut app, "Esc");
    assert_eq!(app.pending_control, None);
    let (mut app, _root) = start("control-sequence-drop-context");
    app.context_ui.surface = Some(crate::app::context_access::Surface::new(
        crate::app::context_access::Grant {
            identity: "agent".into(),
            permissions: std::collections::BTreeSet::new(),
            remember: false,
        },
        "MCP permissions".into(),
        vec![],
        app.plugins.attachment_generation,
    ));
    stroke(&mut app, "Down");
    assert_eq!(app.pending_control, None);
    let (mut app, _root) = start("control-sequence-drop-replay");
    app.macros
        .insert('a', vec![InputEvent::Key(KeyStroke::ctrl('g'))]);
    app.replay_macro('a', 1).unwrap();
    stroke(&mut app, "Down");
    assert_eq!(app.pending_control, None);
    finish_macro_replay(&mut app);
    let (mut app, _root) = start("control-sequence-drop-list-close");
    app.program_action_menu = None;
    app.open_buffer_picker();
    stroke(&mut app, "Delete");
    assert!(app.list_close.is_some());
    // A prefix left over from the menu stays dead under the list close.
    app.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('g')))
        .unwrap();
    assert_eq!(app.pending_control, None);
    // A replayed text event drops it too.
    let (mut app, _root) = start("control-sequence-drop-replayed-text");
    app.handle_replayed_input(InputEvent::Text("x".into()))
        .unwrap();
    assert_eq!(app.pending_control, None);
}
