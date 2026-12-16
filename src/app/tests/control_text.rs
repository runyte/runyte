// SPDX-License-Identifier: MPL-2.0

//! The controls that take text through the input router (5e): the
//! prompts, the pickers, the session pickers and the typed confirmations.
//!
//! No built-in table of theirs has a sequence, so these tests give them
//! test-only entries through the checked seam. The plugin picker inherits
//! `picker` and takes no sequences, so it is detached from it here.

use super::*;
use crate::{
    file_picker::ScanEntry,
    keymap::ui::{Action::*, Bindings, Condition, Decl, TableId},
    test_support::TestRuntimeRoot,
};

const COMMAND: &[Decl] = &[
    Decl::new("Ctrl-g Ctrl-h", Some(Backspace)).then(&[Backspace]),
    Decl::new("Ctrl-g Ctrl-c", Some(Cancel)),
    Decl::new("F5", Some(Cancel)).when(Condition::InputEmpty),
];

const PICKER: &[Decl] = &[
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Any-Enter", Some(Accept)),
    Decl::new("Any-Down", Some(Next)),
    Decl::new("Ctrl-g Ctrl-n", Some(Next)).then(&[Next]),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("F7", Some(Next)).then(&[Accept]),
];

const SESSION: &[Decl] = &[
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Ctrl-g Ctrl-c", Some(Cancel)),
];

const TYPED: &[Decl] = &[
    Decl::new("Any-Enter", Some(Accept)),
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Any-Backspace", Some(Backspace)),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("Ctrl-g Ctrl-h", Some(Backspace)).then(&[Backspace]),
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
    let ui = Bindings::with_test_entries(
        &[(TableId::PluginPicker, &[])],
        &[
            (TableId::CommandPrompt, COMMAND),
            (TableId::Picker, PICKER),
            (TableId::SessionPicker, SESSION),
            (TableId::TextConfirmation, TYPED),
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

fn typed(app: &mut App, text: &str) {
    for character in text.chars() {
        app.handle_input(InputEvent::Key(KeyStroke::char(character)))
            .unwrap();
    }
}

/// A picker over five files, ranked and finished.
fn picker(app: &mut App, root: &std::path::Path) {
    let directory = root.join("files");
    fs::create_dir_all(&directory).unwrap();
    for index in 0..5 {
        fs::write(directory.join(format!("{index}.txt")), "kept").unwrap();
    }
    let mut picker = FilePicker::new(
        1,
        directory.clone(),
        crate::file_picker::ScanScope::ignoring(&directory),
    );
    picker.add_paths(
        (0..5)
            .map(|index| ScanEntry::file(directory.join(format!("{index}.txt"))))
            .collect(),
    );
    picker.finish(0, false);
    app.set_picker(picker);
}

fn selected(app: &App) -> usize {
    app.picker.as_ref().unwrap().selected
}

#[test]
fn a_prompt_runs_a_sequence_and_its_steps() {
    let (mut app, _root) = project("control-text-prompt");
    stroke(&mut app, ":");
    typed(&mut app, "abc");
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "Ctrl-h");
    assert_eq!(app.command, "a", "backspace, backspace");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-c");
    assert_eq!(app.mode, Mode::Normal);
}

/// The text rule with a prefix pending: a key that types drops the prefix
/// and is typed, and so is pasted text.
#[test]
fn text_typed_or_pasted_under_a_prefix_drops_it_and_is_typed() {
    let (mut app, _root) = project("control-text-typed-under-prefix");
    stroke(&mut app, ":");
    typed(&mut app, "ab");
    stroke(&mut app, "Ctrl-g");
    typed(&mut app, "x");
    assert_eq!(app.command, "abx");
    assert_eq!(app.pending_control, None);
    stroke(&mut app, "Ctrl-g");
    app.handle_input(InputEvent::Text("yz".into())).unwrap();
    assert_eq!(app.command, "abxyz");
    assert_eq!(app.pending_control, None);
    // The same in a typed confirmation.
    let (mut app, root) = project("control-text-typed-confirmation");
    branch_switch(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    typed(&mut app, "t");
    assert_eq!(app.git_branch_switch.as_ref().unwrap().input, "t");
    assert_eq!(app.pending_control, None);
}

#[test]
fn a_conditional_entry_applies_only_while_the_input_is_empty() {
    let (mut app, _root) = project("control-text-condition");
    stroke(&mut app, ":");
    typed(&mut app, "a");
    stroke(&mut app, "F5");
    assert_eq!(app.mode, Mode::Command, "input-empty does not hold");
    stroke(&mut app, "Backspace");
    stroke(&mut app, "F5");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn validation_keeps_text_out_of_sequences_and_approval_first() {
    const TEXT: &[Decl] = &[Decl::new("Ctrl-g a", Some(MoveEnd))];
    for id in [TableId::CommandPrompt, TableId::TextConfirmation] {
        let error = Bindings::with_test_entries(&[], &[(id, TEXT)], KeyStroke::char(' '))
            .err()
            .unwrap();
        assert!(error.contains("text or a choice"), "{error}");
    }
    // A typed confirmation's accept approves: never a later step.
    const LATER: &[Decl] = &[Decl::new("F6", Some(MoveEnd)).then(&[Accept])];
    let error = Bindings::with_test_entries(
        &[],
        &[(TableId::TextConfirmation, LATER)],
        KeyStroke::char(' '),
    )
    .err()
    .unwrap();
    assert!(error.contains("first step"), "{error}");
}

#[test]
fn a_picker_runs_steps_on_one_instance() {
    let (mut app, root) = project("control-text-picker");
    picker(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-n");
    assert_eq!(selected(&app), 2, "next, next");
    // Retargeted in place under a prefix, it is another instance.
    stroke(&mut app, "Ctrl-g");
    app.picker.as_mut().unwrap().root = root.join("elsewhere");
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "Ctrl-n");
    assert_eq!(selected(&app), 3, "Ctrl-n alone");
}

/// Accept acts on the row the person saw: a binding of several keys or
/// steps is refused if the rows changed since its first key.
#[test]
fn a_picker_refuses_an_accept_after_its_rows_changed() {
    // Rows that arrive between a prefix and the key completing it.
    let (mut app, root) = project("control-text-picker-rows-between-keys");
    picker(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    app.picker_items_revision += 1;
    stroke(&mut app, "Ctrl-y");
    assert!(app.picker.is_some(), "nothing opened");
    assert_eq!(
        app.status,
        "the list changed while the keys were typed; choose again"
    );
    // Rows published by a step before the accept.
    let (mut app, root) = project("control-text-picker-rows-during-steps");
    picker(&mut app, &root);
    app.after_control_step = Some(|app| app.picker_items_revision += 1);
    stroke(&mut app, "F7");
    assert!(app.picker.is_some(), "nothing opened");
    assert_eq!(selected(&app), 1, "the navigation ran");
    // Unchanged rows: the sequence opens the row.
    let (mut app, root) = project("control-text-picker-rows-unchanged");
    picker(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    assert!(app.picker.is_none());
    // A single key is unchanged: Enter after new rows opens the row.
    let (mut app, root) = project("control-text-picker-single-key");
    picker(&mut app, &root);
    app.picker_items_revision += 1;
    stroke(&mut app, "Enter");
    assert!(app.picker.is_none());
}

#[test]
fn a_session_picker_runs_a_sequence() {
    let (mut app, root) = project("control-text-session");
    super::control_router::session_inventory(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "Ctrl-c");
    assert!(!app.session_inventory_open());
}

fn branch_switch(app: &mut App, root: &std::path::Path) {
    app.git_branch_switch = Some(BranchSwitchConfirmation {
        repository: Repository::new(root),
        action: BranchSwitch::Checkout {
            branch: "topic".into(),
        },
        input: String::new(),
        cursor: 0,
    });
}

/// The typed name is the gate: no sequence accepts without it, and a step
/// types nothing.
#[test]
fn a_typed_confirmation_takes_sequences_but_not_without_the_name() {
    let (mut app, root) = project("control-text-confirmation");
    branch_switch(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    assert!(app.key_accepts_decision(KeyStroke::ctrl('y')));
    stroke(&mut app, "Ctrl-y");
    assert!(app.git_branch_switch.is_some());
    assert_eq!(
        app.status,
        "type the exact branch name before switching branches"
    );
    typed(&mut app, "topix");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-h");
    assert_eq!(app.git_branch_switch.as_ref().unwrap().input, "top");
    // Retargeted to another branch under a prefix, it is another instance.
    stroke(&mut app, "Ctrl-g");
    app.git_branch_switch.as_mut().unwrap().action = BranchSwitch::Checkout {
        branch: "other".into(),
    };
    assert_eq!(app.live_pending_display(), None);
}
