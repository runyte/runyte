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
    assert_eq!(message(&app), "g … (pane-resize; Esc drops the keys)");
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
    assert_eq!(message(&app), "g … (pane-move; Esc drops the keys)");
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
