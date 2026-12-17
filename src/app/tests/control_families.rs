// SPDX-License-Identifier: MPL-2.0

//! Pane geometry and the action menus through the input router: bindings of
//! several keys and steps, conditions, choice keys and approval.
//!
//! No built-in table has a sequence, so these tests give the tables
//! test-only entries through `Bindings::with_test_entries`.

use super::*;
use crate::{
    keymap::ui::{Action::*, Bindings, Condition, Decl, Owner, TableId},
    test_support::TestRuntimeRoot,
};

/// `pane-preview` with its built-in keys and some sequences.
const PANE: &[Decl] = &[
    Decl::new("Tab", Some(Next)),
    Decl::new("Shift-Tab", Some(Previous)),
    Decl::new("Enter", Some(Accept)),
    Decl::new("Esc", Some(Cancel)),
    Decl::new("u", Some(Back)),
    Decl::new("h", Some(MoveLeft)),
    Decl::new("l", Some(MoveRight)),
    Decl::new("k", Some(MoveUp)),
    Decl::new("j", Some(MoveDown)),
    Decl::new("H", Some(ExtendLeft)),
    Decl::new("L", Some(ExtendRight)),
    Decl::new("K", Some(ExtendUp)),
    Decl::new("J", Some(ExtendDown)),
    Decl::new("g l", Some(MoveRight)),
    Decl::new("g g", Some(MoveRight)).then(&[MoveRight, Accept]),
    Decl::new("g c", Some(Cancel)).then(&[MoveRight]),
    Decl::new("g L", Some(ExtendRight)).then(&[Accept]),
    Decl::new("Ctrl-e", Some(Accept)).when(Condition::PersistentSession),
];

fn project(label: &str, entries: &[(TableId, &'static [Decl])]) -> (App, TestRuntimeRoot) {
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
    let ui = Bindings::with_test_entries(&[], entries, KeyStroke::char(' ')).unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    (app, root)
}

fn stroke(app: &mut App, spelling: &str) {
    app.handle_input(InputEvent::Key(KeyStroke::parse(spelling).unwrap()))
        .unwrap();
}

fn strokes(app: &mut App, spellings: &str) {
    for spelling in spellings.split(' ') {
        stroke(app, spelling);
    }
}

fn message(app: &App) -> String {
    app.live_pending_display()
        .unwrap_or_else(|| app.displayed_status_message().to_owned())
}

fn geometry(app: &mut App) {
    app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
        0, 0, 100, 32,
    )));
}

/// Two panes side by side, the left one focused and resized.
fn resizing(label: &str) -> (App, TestRuntimeRoot) {
    let (mut app, root) = project(label, &[(TableId::PanePreview, PANE)]);
    app.split(Axis::Horizontal, None).unwrap();
    app.active_pane = 0;
    geometry(&mut app);
    app.begin_resize();
    assert!(app.pane_resize.is_some());
    (app, root)
}

/// The layout the same keys pressed one at a time leave.
fn layout_after(keys: &str) -> Layout {
    let (mut app, _root) = resizing("control-family-pane-reference");
    strokes(&mut app, keys);
    app.pane_resize
        .as_ref()
        .map_or(app.layout.clone(), |preview| preview.draft_layout())
}

fn draft(app: &App) -> Layout {
    app.pane_resize
        .as_ref()
        .map_or(app.layout.clone(), |preview| preview.draft_layout())
}

#[test]
fn a_two_key_sequence_moves_the_edge_once() {
    let (mut app, _root) = resizing("control-family-pane-two-keys");
    stroke(&mut app, "g");
    assert_eq!(message(&app), "g … (pane-preview; Esc drops the keys)");
    assert_eq!(draft(&app), app.layout, "a prefix does nothing yet");
    stroke(&mut app, "l");
    assert_eq!(draft(&app), layout_after("l"));
    assert_eq!(app.live_pending_display(), None);
}

#[test]
fn grow_grow_accept_runs_on_one_preview() {
    let (mut app, _root) = resizing("control-family-pane-steps");
    let original = app.layout.clone();
    strokes(&mut app, "g g");
    assert!(app.pane_resize.is_none(), "applied");
    assert_ne!(app.layout, original);
    assert_eq!(app.layout, layout_after("l l Enter"));
}

#[test]
fn a_conditional_pane_entry_applies_only_while_it_holds() {
    let (mut app, _root) = resizing("control-family-pane-condition");
    app.persistent_session = false;
    stroke(&mut app, "Ctrl-e");
    assert!(app.pane_resize.is_some());
    app.persistent_session = true;
    stroke(&mut app, "Ctrl-e");
    assert!(app.pane_resize.is_none());
    assert_eq!(app.status, "Pane layout applied");
}

#[test]
fn esc_or_an_unmatched_key_drops_only_the_pane_prefix() {
    let (mut app, _root) = resizing("control-family-pane-drop");
    stroke(&mut app, "g");
    stroke(&mut app, "Esc");
    assert!(app.pane_resize.is_some(), "Esc did not also cancel");
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "g");
    stroke(&mut app, "x");
    assert_eq!(message(&app), "g x is not bound here");
    assert_eq!(draft(&app), app.layout);
    stroke(&mut app, "l");
    assert_eq!(draft(&app), layout_after("l"), "read afresh");
}

#[test]
fn steps_after_the_preview_closes_are_dropped() {
    let (mut app, _root) = resizing("control-family-pane-close");
    let original = app.layout.clone();
    strokes(&mut app, "g c");
    assert!(app.pane_resize.is_none());
    assert_eq!(app.layout, original);
    assert_eq!(app.status, "Resize cancelled");
}

#[test]
fn a_merge_accepted_as_a_later_step_closes_the_pane() {
    let (mut app, _root) = project("control-family-merge", &[(TableId::PanePreview, PANE)]);
    app.split(Axis::Horizontal, None).unwrap();
    app.active_pane = 0;
    geometry(&mut app);
    app.begin_merge();
    assert!(app.pane_resize.is_some());
    // Pane merge approves nothing: its accept closes views, not buffers or
    // terminal sessions, so it may follow another step.
    strokes(&mut app, "g L");
    assert!(app.pane_resize.is_none());
    assert_eq!(app.layout, Layout::Pane(0));
    assert_eq!(app.status, "Panes merged");
}

#[test]
fn a_pane_prefix_belongs_to_the_preview_that_read_it() {
    // A new preview, opened between the keys, is another instance.
    let (mut app, _root) = resizing("control-family-pane-reopened");
    stroke(&mut app, "g");
    stroke(&mut app, "Esc");
    stroke(&mut app, "Esc");
    assert!(app.pane_resize.is_none());
    stroke(&mut app, "g");
    app.begin_resize();
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "g");
    assert_eq!(draft(&app), app.layout, "only a prefix again");
    // A layout changed under the preview closes it; the prefix goes with it.
    let (mut app, _root) = resizing("control-family-pane-layout");
    stroke(&mut app, "g");
    app.layout = app.layout.clone().without(1).unwrap();
    stroke(&mut app, "l");
    assert!(app.pane_resize.is_none());
    assert_eq!(app.pending_control, None);
    assert_eq!(
        app.status,
        "Resize cancelled: pane layout or screen size changed"
    );
    // A pointer press ends the prefix, though the preview ignores it.
    let (mut app, _root) = resizing("control-family-pane-pointer");
    stroke(&mut app, "g");
    let view = app.prepare_view(crate::ui::frame_geometry(ratatui::layout::Rect::new(
        0, 0, 100, 32,
    )));
    let outcome = app
        .handle_pointer_repeated(
            crate::input::PointerEvent {
                kind: crate::input::PointerEventKind::Down(crate::input::PointerButton::Left),
                column: 1,
                row: 1,
                modifiers: Modifiers::NONE,
            },
            &view,
            1,
        )
        .unwrap();
    assert_eq!(outcome, PointerOutcome::Changed);
    assert_eq!(app.pending_control, None);
    assert!(app.pane_resize.is_some());
}

#[test]
fn a_repeated_or_replayed_completing_key_runs_the_pane_binding() {
    let (mut app, _root) = resizing("control-family-pane-repeat");
    stroke(&mut app, "g");
    app.handle_repeated_input(InputEvent::Key(KeyStroke::char('l')))
        .unwrap();
    assert_eq!(draft(&app), layout_after("l"));
    // A held key does not start a prefix.
    app.handle_repeated_input(InputEvent::Key(KeyStroke::char('g')))
        .unwrap();
    assert_eq!(app.live_pending_display(), None);
    let (mut app, _root) = resizing("control-family-pane-replay");
    app.macros.insert(
        'a',
        vec![
            InputEvent::Key(KeyStroke::char('g')),
            InputEvent::Key(KeyStroke::char('g')),
        ],
    );
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);
    assert!(app.pane_resize.is_none());
    assert_eq!(app.layout, layout_after("l l Enter"));
}

#[test]
fn a_floating_resize_and_a_move_run_sequences_too() {
    let (mut app, _root) = project("control-family-placement", &[(TableId::PanePreview, PANE)]);
    app.split(Axis::Horizontal, None).unwrap();
    geometry(&mut app);
    app.float_active_pane();
    geometry(&mut app);
    let pane = app.active_pane;
    let before = app
        .floating
        .panes
        .iter()
        .find(|f| f.pane == pane)
        .unwrap()
        .bounds;
    app.begin_resize();
    assert!(app.placement_preview.is_some());
    strokes(&mut app, "g g");
    assert!(app.placement_preview.is_none());
    let after = app
        .floating
        .panes
        .iter()
        .find(|f| f.pane == pane)
        .unwrap()
        .bounds;
    assert_eq!(after.width, before.width + 2, "grow, grow, accept");
    app.begin_placement_preview(true);
    stroke(&mut app, "g");
    assert_eq!(message(&app), "g … (pane-preview; Esc drops the keys)");
    stroke(&mut app, "l");
    stroke(&mut app, "Enter");
    let moved = app
        .floating
        .panes
        .iter()
        .find(|f| f.pane == pane)
        .unwrap()
        .bounds;
    assert_eq!(moved.x, after.x + 1);
}

#[test]
fn pane_hints_list_the_same_keys() {
    let (app, _root) = resizing("control-family-pane-hints");
    let ui = app.keymap.ui();
    assert_eq!(ui.label(Owner::PaneResize, MoveRight), "l");
    assert_eq!(ui.label(Owner::PaneResize, Accept), "Enter");
}

// The action menus. `menu` is inherited by `list-close` and
// `provider-reload`, which do not take sequences yet, so the entries go into
// the menus' own tables.

const CONTEXT: &[Decl] = &[
    Decl::new("Ctrl-g Ctrl-g", Some(Next)).then(&[Next, Accept]),
    Decl::new("Ctrl-g Ctrl-n", Some(Next)),
    Decl::new("Ctrl-g Ctrl-c", Some(Cancel)).then(&[Next]),
    Decl::new("Ctrl-g 2", Some(Previous)),
    Decl::new("1 Ctrl-n", Some(Next)),
    Decl::new("Ctrl-e", Some(Cancel)).when(Condition::PersistentSession),
];

const PATH: &[Decl] = &[
    Decl::new("Any-Tab", Some(OpenActions)),
    Decl::new("Ctrl-g Ctrl-g", Some(OpenActions)).then(&[Cancel]),
];

const PATH_ACTIONS: &[Decl] = &[
    Decl::new("Any-s", Some(CopyToClipboard)),
    Decl::new("Any-r", Some(CopyToRegister)),
    Decl::new("Ctrl-g Ctrl-g", Some(Next)).then(&[Accept]),
    Decl::new("Ctrl-g Ctrl-n", Some(Next)),
];

const LIST_ACTIONS: &[Decl] = &[
    Decl::new("Any-Tab", Some(Back)),
    Decl::new("Ctrl-g Ctrl-g", Some(Next)).then(&[Next, Accept]),
    Decl::new("Ctrl-g Ctrl-a", Some(Accept)).then(&[Accept]),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("F5", Some(Accept)).then(&[Next]),
    Decl::new("Ctrl-g Ctrl-b", Some(Accept)).then(&[Next, Previous, Accept]),
    Decl::new("Ctrl-g Ctrl-o", Some(Next)).then(&[Previous, Accept]),
];

const MENUS: &[(TableId, &[Decl])] = &[
    (TableId::ContextActions, CONTEXT),
    (TableId::Path, PATH),
    (TableId::PathActions, PATH_ACTIONS),
    (TableId::ListActions, LIST_ACTIONS),
];

fn menus(label: &str) -> (App, TestRuntimeRoot) {
    project(label, MENUS)
}

/// A context menu of three git branch actions, the first two lettered `1`
/// and `2`, which validation cannot keep out of a sequence.
fn context_menu(app: &mut App, root: &std::path::Path) {
    super::control_router::context_menu_open(app, root);
    let menu = app.context_action_menu.as_mut().unwrap();
    assert_eq!(menu.actions.len(), 3);
    menu.actions[0].mnemonic = KeyStroke::char('1');
    menu.actions[1].mnemonic = KeyStroke::char('2');
}

fn context_selected(app: &App) -> Option<usize> {
    app.context_action_menu.as_ref().map(|menu| menu.selected)
}

#[test]
fn navigation_then_accept_in_a_menu_is_one_binding() {
    let (mut app, root) = menus("control-family-menu-steps");
    context_menu(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    assert_eq!(
        message(&app),
        "Ctrl-g … (context-actions; Esc drops the keys)"
    );
    stroke(&mut app, "Ctrl-g");
    assert!(app.context_action_menu.is_none(), "the third action ran");
    let (mut reference, root) = menus("control-family-menu-reference");
    context_menu(&mut reference, &root);
    strokes(&mut reference, "Down Down Enter");
    assert_eq!(
        app.displayed_status_message(),
        reference.displayed_status_message()
    );
    assert!(app.displayed_status_message().starts_with("Tab "));
    // A two-key sequence of one step.
    let (mut app, root) = menus("control-family-menu-two-keys");
    context_menu(&mut app, &root);
    strokes(&mut app, "Ctrl-g Ctrl-n");
    assert_eq!(context_selected(&app), Some(1));
}

#[test]
fn esc_an_unmatched_key_and_a_closing_step_in_a_menu() {
    let (mut app, root) = menus("control-family-menu-drop");
    context_menu(&mut app, &root);
    strokes(&mut app, "Ctrl-g Esc");
    assert_eq!(context_selected(&app), Some(0), "Esc did not also cancel");
    assert_eq!(app.live_pending_display(), None);
    strokes(&mut app, "Ctrl-g Down");
    assert_eq!(context_selected(&app), Some(0), "Down did not also move");
    assert_eq!(message(&app), "Ctrl-g Down is not bound here");
    stroke(&mut app, "Down");
    assert_eq!(context_selected(&app), Some(1), "read afresh");
    // Cancel closes the menu; the `next` after it is dropped.
    strokes(&mut app, "Ctrl-g Ctrl-c");
    assert!(app.context_action_menu.is_none());
    assert_eq!(app.live_pending_display(), None);
}

#[test]
fn a_conditional_menu_entry_applies_only_while_it_holds() {
    let (mut app, root) = menus("control-family-menu-condition");
    context_menu(&mut app, &root);
    app.persistent_session = false;
    stroke(&mut app, "Ctrl-e");
    assert!(app.context_action_menu.is_some());
    app.persistent_session = true;
    stroke(&mut app, "Ctrl-e");
    assert!(app.context_action_menu.is_none());
}

#[test]
fn a_choice_key_neither_starts_nor_continues_a_sequence() {
    // `1` starts `1 Ctrl-n` in the table, but this menu reads it as the
    // first action's letter.
    let (mut app, root) = menus("control-family-menu-choice-start");
    context_menu(&mut app, &root);
    stroke(&mut app, "1");
    assert!(app.context_action_menu.is_none(), "the first action ran");
    assert!(app.displayed_status_message().starts_with("Tab 1"));
    assert_eq!(app.pending_control, None);
    // `2` would complete `Ctrl-g 2`; it chooses instead.
    let (mut app, root) = menus("control-family-menu-choice-inside");
    context_menu(&mut app, &root);
    strokes(&mut app, "Ctrl-g 2");
    assert!(app.context_action_menu.is_none(), "the second action ran");
    assert!(app.displayed_status_message().starts_with("Tab 2"));
    // Where the menu has no such letter, the sequences apply.
    let (mut app, root) = menus("control-family-menu-choice-none");
    context_menu(&mut app, &root);
    let menu = app.context_action_menu.as_mut().unwrap();
    menu.actions[0].mnemonic = KeyStroke::char('y');
    menu.actions[1].mnemonic = KeyStroke::char('z');
    menu.selected = 2;
    strokes(&mut app, "Ctrl-g 2");
    assert_eq!(context_selected(&app), Some(1), "previous");
    strokes(&mut app, "1 Ctrl-n");
    assert_eq!(context_selected(&app), Some(2), "next");
    // The path menu's option keys, read with any modifiers, end a prefix
    // and choose.
    let (mut app, root) = menus("control-family-path-choice");
    super::control_router::path_popup(&mut app, &root);
    stroke(&mut app, "Tab");
    strokes(&mut app, "Ctrl-g Ctrl-r");
    assert!(app.path_action_menu.is_none());
    assert_eq!(app.status, "copied path to register");
}

#[test]
fn validation_keeps_static_choice_keys_out_of_menu_sequences() {
    const CONTEXT_LETTER: &[Decl] = &[Decl::new("Ctrl-g x", Some(Next))];
    // The path menu's copy targets are option keys, read alone.
    const PATH_OPTION: &[Decl] = &[
        Decl::new("Any-s", Some(CopyToClipboard)),
        Decl::new("Ctrl-g Ctrl-s", Some(Next)),
    ];
    const PATH_START: &[Decl] = &[
        Decl::new("Any-r", Some(CopyToRegister)),
        Decl::new("r Ctrl-g", Some(Next)),
    ];
    for (table, entries) in [
        (TableId::ContextActions, CONTEXT_LETTER),
        (TableId::PathActions, PATH_OPTION),
        (TableId::PathActions, PATH_START),
    ] {
        assert!(
            Bindings::with_test_entries(&[], &[(table, entries)], KeyStroke::char(' ')).is_err(),
            "{table:?}"
        );
    }
    // The shared parent takes one since every control that inherits it
    // runs sequences (5d).
    const MENU: &[Decl] = &[
        Decl::new("j", Some(Next)),
        Decl::new("Ctrl-g Ctrl-g", Some(Next)),
    ];
    assert!(
        Bindings::with_test_entries(&[], &[(TableId::Menu, MENU)], KeyStroke::char(' ')).is_ok()
    );
}

#[test]
fn a_menu_refilled_or_reopened_is_another_instance() {
    // Items replaced in place, as a background refresh would.
    let (mut app, root) = menus("control-family-menu-refilled");
    context_menu(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    app.context_action_menu.as_mut().unwrap().actions.reverse();
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "Ctrl-n");
    assert_eq!(context_selected(&app), Some(1), "Ctrl-n alone");
    // Replaced between two steps: the rest are dropped.
    let (mut app, root) = menus("control-family-menu-refilled-step");
    context_menu(&mut app, &root);
    app.after_control_step = Some(|app| {
        if let Some(menu) = app.context_action_menu.as_mut()
            && menu.selected == 1
        {
            menu.actions.pop();
        }
    });
    strokes(&mut app, "Ctrl-g Ctrl-g");
    assert_eq!(context_selected(&app), Some(1), "only the first next ran");
    // Navigating does not make another instance: the selection is no part
    // of it.
    let (mut app, root) = menus("control-family-menu-navigated");
    context_menu(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    app.context_action_menu.as_mut().unwrap().selected = 1;
    assert!(app.live_pending_display().is_some());
    // A buffer menu reopened on another buffer, through its setter or not.
    let (mut app, root) = menus("control-family-menu-reopened");
    super::control_router::buffer_actions(&mut app, &root);
    let menu = app.buffer_action_menu.clone().unwrap();
    stroke(&mut app, "Ctrl-g");
    app.set_buffer_action_menu(menu.clone());
    assert_eq!(app.live_pending_display(), None, "opened anew");
    stroke(&mut app, "Ctrl-g");
    app.buffer_action_menu.as_mut().unwrap().buffer += 1;
    assert_eq!(app.live_pending_display(), None, "retargeted in place");
}

#[test]
fn a_step_that_opens_the_path_menu_ends_the_popups_binding() {
    let (mut app, root) = menus("control-family-path-popup");
    super::control_router::path_popup(&mut app, &root);
    strokes(&mut app, "Ctrl-g Ctrl-g");
    assert!(app.path_action_menu.is_some(), "opened");
    assert!(app.path_popup.is_some(), "the cancel did not reach either");
    strokes(&mut app, "Ctrl-g Ctrl-n");
    assert_eq!(app.path_action_menu.as_ref().unwrap().selected, 1);
    strokes(&mut app, "Ctrl-g Ctrl-g");
    assert!(app.path_popup.is_none());
    assert_eq!(app.status, "copied path to system clipboard");
}

#[test]
fn navigation_then_accept_in_a_list_menu_matches_single_keys() {
    let observe = |app: &App| {
        (
            app.buffer_action_menu.is_some(),
            app.buffer_discard_confirmation.is_some(),
            app.status.clone(),
        )
    };
    let (mut app, root) = menus("control-family-buffer-steps");
    super::control_router::buffer_actions(&mut app, &root);
    app.buffer_action_menu.as_mut().unwrap().selected = 0;
    strokes(&mut app, "Ctrl-g Ctrl-g");
    let (mut reference, root) = menus("control-family-buffer-reference");
    super::control_router::buffer_actions(&mut reference, &root);
    reference.buffer_action_menu.as_mut().unwrap().selected = 0;
    strokes(&mut reference, "Down Down Enter");
    assert_eq!(observe(&app), observe(&reference));
}

fn session_menu(label: &str) -> (App, TestRuntimeRoot) {
    let (mut app, root) = menus(label);
    super::control_router::session_actions(&mut app, &root);
    (app, root)
}

fn session_armed(app: &App) -> Option<bool> {
    app.session_action_menu
        .as_ref()
        .map(|menu| menu.force_armed)
}

#[test]
fn an_accept_that_arms_cannot_be_followed_by_the_accept_it_asks_for() {
    let (mut app, _root) = session_menu("control-family-session-arm");
    strokes(&mut app, "Ctrl-g Ctrl-a");
    assert_eq!(session_armed(&app), Some(true), "the first accept armed");
    assert_eq!(
        app.status,
        "accept approves this choice and must be the binding's first step"
    );
    // Unarmed, an accept first runs on: here it arms, and `next` disarms.
    let (mut app, _root) = session_menu("control-family-session-first-unarmed");
    let selected = app.session_action_menu.as_ref().unwrap().selected;
    stroke(&mut app, "F5");
    let menu = app.session_action_menu.as_ref().unwrap();
    assert_eq!((menu.selected, menu.force_armed), (selected + 1, false));
}

#[test]
fn an_armed_menus_accept_reached_by_a_sequence_meets_the_gates() {
    let (mut app, _root) = session_menu("control-family-session-armed");
    app.session_action_menu.as_mut().unwrap().force_armed = true;
    let selected = app.session_action_menu.as_ref().unwrap().selected;
    let ctrl_y = KeyStroke::ctrl('y');
    assert!(!app.key_accepts_decision(ctrl_y), "a prefix is no approval");
    assert!(!app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::ctrl('g'))));
    stroke(&mut app, "Ctrl-g");
    assert!(app.key_accepts_decision(ctrl_y));
    assert!(app.input_requires_presented_approval(&InputEvent::Key(ctrl_y)));
    // A held key cannot complete it, and the prefix goes with it.
    app.handle_repeated_input(InputEvent::Key(ctrl_y)).unwrap();
    assert_eq!(app.live_pending_display(), None);
    assert_eq!(session_armed(&app), Some(true));
    // A fresh one does: the force close is attempted.
    strokes(&mut app, "Ctrl-g Ctrl-y");
    assert_eq!(app.status, "session service is unavailable");
    // An approving first step ends the binding: `next` does not run.
    stroke(&mut app, "F5");
    assert_eq!(app.session_action_menu.as_ref().unwrap().selected, selected);
}

/// The terminal menu over the terminal list, at force kill of a running
/// terminal.
fn terminal_menu(label: &str) -> (App, TestRuntimeRoot, TerminalId) {
    let (mut app, root) = menus(label);
    app.config.editor.auto_close_terminal = false;
    app.open_terminal(Some(terminal_fixture_command()));
    let id = app.active_terminal().unwrap();
    app.open_terminal_list();
    app.open_terminal_actions_for(id);
    let menu = app.terminal_action_menu.as_mut().unwrap();
    menu.selected = menu
        .actions
        .iter()
        .position(|action| *action == TerminalAction::ForceKill)
        .unwrap();
    (app, root, id)
}

fn terminal_live(app: &App, id: TerminalId) -> bool {
    app.terminals.get(id).is_some_and(TerminalSession::live)
}

fn terminal_armed(app: &App) -> Option<bool> {
    app.terminal_action_menu
        .as_ref()
        .map(|menu| menu.close_armed)
}

#[test]
fn an_armed_terminal_menu_kills_only_on_an_accept_that_comes_first() {
    // Unarmed: the first accept arms, the second is refused.
    let (mut app, _root, id) = terminal_menu("control-family-terminal-arm");
    strokes(&mut app, "Ctrl-g Ctrl-a");
    assert_eq!(terminal_armed(&app), Some(true));
    assert_eq!(
        app.status,
        "accept approves this choice and must be the binding's first step"
    );
    assert!(terminal_live(&app, id));
    close_test_terminals(&mut app);
    // Unarmed: accept arms, next disarms, previous returns, accept arms
    // again; nothing is killed.
    let (mut app, _root, id) = terminal_menu("control-family-terminal-rearm");
    strokes(&mut app, "Ctrl-g Ctrl-b");
    assert_eq!(terminal_armed(&app), Some(true));
    assert!(terminal_live(&app, id));
    close_test_terminals(&mut app);
    // Armed: next disarms, so the later accept only arms again.
    let (mut app, _root, id) = terminal_menu("control-family-terminal-armed-steps");
    app.terminal_action_menu.as_mut().unwrap().close_armed = true;
    strokes(&mut app, "Ctrl-g Ctrl-o");
    assert_eq!(terminal_armed(&app), Some(true));
    assert!(terminal_live(&app, id));
    close_test_terminals(&mut app);
    // Armed: an accept that comes first kills it.
    let (mut app, _root, id) = terminal_menu("control-family-terminal-kill");
    app.terminal_action_menu.as_mut().unwrap().close_armed = true;
    strokes(&mut app, "Ctrl-g Ctrl-y");
    assert!(!terminal_live(&app, id));
    assert!(app.terminal_action_menu.is_none());
    close_test_terminals(&mut app);
}

#[test]
fn a_lost_destination_refuses_an_accept_at_any_step() {
    // Both accepts of `accept, accept` reach the list's refusal; neither
    // shows the terminal.
    let (mut app, _root, id) = terminal_menu("control-family-lost-destination");
    app.terminal_action_menu.as_mut().unwrap().selected = 0;
    assert!(app.navigator_open());
    app.navigator_selection_lost = true;
    // Counted after each step: the hook is a plain function.
    thread_local! {
        static REFUSALS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    REFUSALS.with(|count| count.set(0));
    app.after_control_step = Some(|app| {
        if app.status == "selected destination closed; select a destination again" {
            REFUSALS.with(|count| count.set(count.get() + 1));
        }
    });
    strokes(&mut app, "Ctrl-g Ctrl-a");
    assert_eq!(REFUSALS.with(std::cell::Cell::get), 2, "both steps refused");
    assert!(app.terminal_action_menu.is_some());
    assert!(app.list.is_some(), "the terminal was not shown");
    assert!(terminal_live(&app, id));
    close_test_terminals(&mut app);
}

#[test]
fn an_armed_menus_sequence_waits_for_its_painted_frame() {
    let (mut app, _root) = session_menu("control-family-session-painted");
    app.session_action_menu.as_mut().unwrap().force_armed = true;
    let mut host = crate::workspace::WorkspaceHost::new(app);
    host.defer_frontend_presentation(true);
    let geometry = crate::ui::frame_geometry(ratatui::layout::Rect::new(0, 0, 100, 32));
    let painted = host.prepare_frame(geometry).id;
    // What the frontend loop does with each key (`cli.rs`): a key the host
    // does not accept goes nowhere.
    let deliver = |host: &mut crate::workspace::WorkspaceHost, key: &str, presented| {
        let input = InputEvent::Key(KeyStroke::parse(key).unwrap());
        let accepted = host.accepts_frontend_input(&input, Some(presented), false);
        if accepted {
            host.execute_frontend_input(input, false).unwrap();
        }
        accepted
    };
    assert!(
        deliver(&mut host, "Ctrl-g", painted),
        "a prefix needs no frame"
    );
    let shown = host.prepare_frame(geometry).id;
    assert_ne!(shown, painted);
    // The frontend has not painted the frame with the prefix yet.
    assert!(!deliver(&mut host, "Ctrl-y", painted));
    assert_ne!(host.app().status, "session service is unavailable");
    assert!(host.app().live_pending_display().is_some(), "still pending");
    assert_eq!(session_armed(host.app()), Some(true));
    // Painted, the same key completes it.
    assert!(deliver(&mut host, "Ctrl-y", shown));
    assert_eq!(host.app().status, "session service is unavailable");
}

#[test]
fn a_merge_accepted_as_a_later_step_keeps_buffers_and_terminals() {
    let (mut app, _root) = project(
        "control-family-merge-intact",
        &[(TableId::PanePreview, PANE)],
    );
    app.config.editor.auto_close_terminal = false;
    app.split(Axis::Horizontal, None).unwrap();
    assert_eq!(app.active_pane, 1);
    app.open_terminal(Some(terminal_fixture_command()));
    let id = app.active_terminal().unwrap();
    app.active_pane = 0;
    let buffer = app.active().buffer;
    app.apply_to_buffer(buffer, &Transaction::insert(0, "unsaved "));
    assert!(app.buffers[buffer].dirty);
    geometry(&mut app);
    app.begin_merge();
    strokes(&mut app, "g L");
    assert_eq!(app.layout, Layout::Pane(0), "the terminal's pane closed");
    assert!(app.buffers[buffer].dirty);
    assert_eq!(text(&app), "unsaved alpha\n");
    assert!(terminal_live(&app, id), "the terminal session runs on");
    close_test_terminals(&mut app);
}

#[test]
fn a_replayed_or_repeated_completing_menu_key() {
    // A repeated key completes a binding that approves nothing.
    let (mut app, root) = menus("control-family-menu-repeat");
    context_menu(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    app.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('n')))
        .unwrap();
    assert_eq!(context_selected(&app), Some(1));
    // A replayed sequence runs as the keys pressed would.
    let (mut app, root) = menus("control-family-menu-replay");
    context_menu(&mut app, &root);
    app.macros.insert(
        'a',
        vec![
            InputEvent::Key(KeyStroke::ctrl('g')),
            InputEvent::Key(KeyStroke::ctrl('n')),
        ],
    );
    app.replay_macro('a', 1).unwrap();
    finish_macro_replay(&mut app);
    assert_eq!(context_selected(&app), Some(1));
    // At an armed menu a replayed approval goes where a replayed single
    // accept goes.
    let replay = |keys: Vec<KeyStroke>| {
        let (mut app, _root) = session_menu("control-family-session-replay");
        app.session_action_menu.as_mut().unwrap().force_armed = true;
        app.macros
            .insert('a', keys.into_iter().map(InputEvent::Key).collect());
        app.replay_macro('a', 1).unwrap();
        finish_macro_replay(&mut app);
        (session_armed(&app), app.status.clone())
    };
    let replayed = replay(vec![KeyStroke::ctrl('g'), KeyStroke::ctrl('y')]);
    assert_eq!(replayed, replay(vec![KeyStroke::plain(KeyCode::Enter)]));
    // Both reached the force close, which this isolated editor cannot do.
    assert_eq!(
        replayed,
        (Some(true), "session service is unavailable".to_owned())
    );
}

#[test]
fn menu_hints_list_the_same_keys() {
    let (app, _root) = menus("control-family-menu-hints");
    let ui = app.keymap.ui();
    assert_eq!(ui.label(Owner::ContextActions, Next), "Down/Ctrl-n/j");
    assert_eq!(ui.label(Owner::TerminalActions, Accept), "Enter");
    assert_eq!(ui.label(Owner::Path, OpenActions), "Tab");
}

#[test]
fn a_held_accept_after_a_prefix_approves_no_armed_menu() {
    // Session menu, armed at force close: `Ctrl-g Enter` is no binding.
    let (mut app, _root) = session_menu("control-family-session-held-after-prefix");
    app.session_action_menu.as_mut().unwrap().force_armed = true;
    stroke(&mut app, "Ctrl-g");
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert_eq!(session_armed(&app), Some(true), "still open and armed");
    assert_ne!(app.status, "session service is unavailable");
    assert_eq!(app.pending_control, None);
    // Terminal menu, armed at force kill of a running terminal.
    let (mut app, _root, id) = terminal_menu("control-family-terminal-held-after-prefix");
    app.terminal_action_menu.as_mut().unwrap().close_armed = true;
    stroke(&mut app, "Ctrl-g");
    app.handle_repeated_input(InputEvent::Key(KeyStroke::plain(KeyCode::Enter)))
        .unwrap();
    assert_eq!(terminal_armed(&app), Some(true));
    assert!(terminal_live(&app, id));
    assert_eq!(app.pending_control, None);
    close_test_terminals(&mut app);
}

#[test]
fn the_path_menus_copy_targets_are_entries_of_its_table() {
    // A new copy target must be given an action here, or this does not
    // compile.
    let targets = [PathClipboardTarget::System, PathClipboardTarget::Register];
    for target in targets {
        match target {
            PathClipboardTarget::System | PathClipboardTarget::Register => {}
        }
    }
    let ui = crate::keymap::default_keymap().ui();
    for (target, key) in targets.iter().zip(['s', 'r']) {
        // With any modifiers, as 0.5 read them.
        for modifiers in [Modifiers::NONE, Modifiers::CONTROL, Modifiers::ALT] {
            assert_eq!(
                ui.lookup(
                    Owner::PathActions,
                    KeyStroke::new(KeyCode::Char(key), modifiers)
                ),
                Some(target.action()),
                "{key} {modifiers:?}"
            );
        }
        // An option key: validation keeps it out of every sequence.
        assert!(ui.option_key(Owner::PathActions, KeyStroke::char(key)));
    }
    // No letter is a fixed choice any more.
    assert!(
        ('a'..='z')
            .chain('A'..='Z')
            .all(|c| !Owner::PathActions.structural(KeyStroke::char(c)))
    );
}
