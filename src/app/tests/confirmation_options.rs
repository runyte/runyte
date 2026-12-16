// SPDX-License-Identifier: MPL-2.0

//! The confirmations' option keys as a person's frontend delivers them.

use super::*;
use crate::test_support::TestRuntimeRoot;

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

/// A terminal and the desktop window both report `P` typed with Shift as
/// `P` with the Shift modifier (`src/tui/input.rs`,
/// `crates/runyte-native`).
#[test]
fn shift_p_deletes_permanently_at_the_filesystem_confirmation() {
    let (mut app, root) = project("confirmation-option-shift-p");
    super::control_router::filesystem(&mut app, &root);
    assert!(app.fs_confirmation.is_some());
    app.handle_input(InputEvent::Key(KeyStroke::new(
        KeyCode::Char('P'),
        Modifiers::SHIFT,
    )))
    .unwrap();
    assert!(app.fs_confirmation.is_none(), "{}", app.status);
    assert_eq!(app.status, "applied 1 filesystem operation");
}

/// The option keys are entries: rebound, they answer and the prompt names
/// them.
#[test]
fn rebound_option_keys_answer_and_show_in_the_prompt() {
    use crate::keymap::ui::{Action::*, Bindings, Decl, TableId};
    const TREE: &[Decl] = &[
        Decl::new("j", Some(Yes)),
        Decl::new("x", Some(No)),
        Decl::new("Any-Enter", Some(Cancel)),
        Decl::new("Any-Esc", Some(Cancel)),
    ];
    const FILESYSTEM: &[Decl] = &[Decl::new("Q", Some(AcceptPermanent))];
    let (mut app, root) = project("confirmation-option-rebound");
    let ui = Bindings::with_test_entries(
        &[],
        &[
            (TableId::TreeDelete, TREE),
            (TableId::FilesystemConfirmation, FILESYSTEM),
        ],
        KeyStroke::char(' '),
    )
    .unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    super::control_router::filesystem(&mut app, &root);
    assert!(
        app.filesystem_confirmation_actions()
            .iter()
            .any(|action| action.key_hint == "Q" && action.label.contains("permanent"))
    );
    app.handle_input(InputEvent::Key(KeyStroke::char('P')))
        .unwrap();
    assert!(app.fs_confirmation.is_some(), "P is no answer any more");
    app.handle_input(InputEvent::Key(KeyStroke::char('Q')))
        .unwrap();
    assert!(app.fs_confirmation.is_none());
    assert_eq!(app.status, "applied 1 filesystem operation");
    // The tree's question, opened the way the tree opens it.
    let file = root.join("file.txt");
    fs::write(&file, "kept").unwrap();
    app.set_trash_backend(Box::new(super::control_router::Trash));
    app.open_file(file.clone()).unwrap();
    for key in ["Space", "d", "d", "d"] {
        app.handle_input(InputEvent::Key(KeyStroke::parse(key).unwrap()))
            .unwrap();
    }
    assert!(app.directory_tree_delete.is_some());
    let prompt = app.tree_interaction().unwrap();
    assert!(prompt.contains("[j/x]"), "{prompt}");
    app.handle_input(InputEvent::Key(KeyStroke::char('y')))
        .unwrap();
    assert!(
        app.directory_tree_delete.is_some(),
        "y is no answer any more"
    );
    app.handle_input(InputEvent::Key(KeyStroke::char('x')))
        .unwrap();
    assert!(app.directory_tree_delete.is_none());
    assert!(file.exists());
}

mod sequences {
    use super::*;
    use crate::keymap::ui::{Action::*, Bindings, Decl, TableId};

    const TREE: &[Decl] = &[
        Decl::new("y", Some(Yes)),
        Decl::new("n", Some(No)),
        Decl::new("Any-Enter", Some(Cancel)),
        Decl::new("Any-Esc", Some(Cancel)),
        Decl::new("Ctrl-g Ctrl-n", Some(No)),
    ];
    const CONFIRMATION: &[Decl] = &[
        Decl::new("Any-Enter", Some(Accept)),
        Decl::new("Any-Esc", Some(Cancel)),
        Decl::new("Ctrl-g Ctrl-c", Some(Cancel)),
        Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    ];
    const QUESTION: &[Decl] = &[
        Decl::new("Any-Tab", Some(Next)),
        Decl::new("Ctrl-g Ctrl-n", Some(Next)).then(&[Next]),
    ];

    /// The shared parents take sequences: every control that inherits them
    /// runs them now.
    fn tables(label: &str) -> (App, TestRuntimeRoot) {
        let (mut app, root) = project(label);
        let ui = Bindings::with_test_entries(
            &[],
            &[
                (TableId::TreeDelete, TREE),
                (TableId::Confirmation, CONFIRMATION),
                (TableId::Question, QUESTION),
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

    fn tree_delete(app: &mut App, root: &std::path::Path) -> std::path::PathBuf {
        let file = root.join("file.txt");
        fs::write(&file, "kept").unwrap();
        app.set_trash_backend(Box::new(super::super::control_router::Trash));
        app.open_file(file.clone()).unwrap();
        for key in ["Space", "d", "d", "d"] {
            stroke(app, key);
        }
        assert!(app.directory_tree_delete.is_some());
        file
    }

    #[test]
    fn the_tree_delete_takes_a_sequence_and_reads_an_option_key_alone() {
        let (mut app, root) = tables("confirmation-sequence-tree");
        let file = tree_delete(&mut app, &root);
        stroke(&mut app, "Ctrl-g");
        assert!(app.live_pending_display().is_some());
        stroke(&mut app, "Ctrl-n");
        assert!(app.directory_tree_delete.is_none() && file.exists());
        // An option key the prefix does not continue is read alone, and the
        // gates classify it so: `y` after a prefix needs a presented frame.
        let (mut app, root) = tables("confirmation-sequence-tree-option");
        let file = tree_delete(&mut app, &root);
        stroke(&mut app, "Ctrl-g");
        assert!(app.key_accepts_decision(KeyStroke::char('y')));
        assert!(app.input_requires_presented_approval(&InputEvent::Key(KeyStroke::char('y'))));
        // Held, it is read by nobody.
        app.handle_repeated_input(InputEvent::Key(KeyStroke::char('y')))
            .unwrap();
        assert!(app.directory_tree_delete.is_some() && file.exists());
        assert_eq!(app.pending_control, None);
        // Fresh, it answers.
        stroke(&mut app, "Ctrl-g");
        stroke(&mut app, "y");
        assert!(app.directory_tree_delete.is_none());
        assert!(app.status.starts_with("applied 1 filesystem operation"));
    }

    #[test]
    fn the_filesystem_confirmation_and_the_pane_destination_take_sequences() {
        let (mut app, root) = tables("confirmation-sequence-filesystem");
        super::super::control_router::filesystem(&mut app, &root);
        stroke(&mut app, "Ctrl-g");
        // Held `P` after a prefix is read by nobody.
        app.handle_repeated_input(InputEvent::Key(KeyStroke::char('P')))
            .unwrap();
        assert!(app.fs_confirmation.is_some());
        stroke(&mut app, "Ctrl-g");
        stroke(&mut app, "Ctrl-y");
        assert!(app.fs_confirmation.is_none());
        assert_eq!(app.status, "applied 1 filesystem operation");
        let (mut app, root) = tables("confirmation-sequence-destination");
        super::super::control_router::tree_destination(&mut app, &root);
        stroke(&mut app, "Ctrl-g");
        stroke(&mut app, "Ctrl-c");
        assert!(app.directory_tree_destination.is_none());
    }

    #[test]
    fn the_close_question_runs_steps_on_one_question() {
        let (mut app, root) = tables("confirmation-sequence-close");
        super::super::control_router::list_close_filtered(&mut app, &root);
        let before = app.list_close.as_ref().unwrap().selected;
        let count = app.list_close.as_ref().unwrap().labels().len();
        stroke(&mut app, "Ctrl-g");
        stroke(&mut app, "Ctrl-n");
        assert_eq!(
            app.list_close.as_ref().unwrap().selected,
            (before + 2) % count,
            "next, next"
        );
    }

    /// The key that opened the close question answers it through no
    /// binding: not one of one key and several steps, which the router runs,
    /// and not a sequence it starts.
    #[test]
    fn the_opening_key_answers_the_close_question_through_no_binding() {
        const OPENING: &[Decl] = &[
            Decl::new("Any-Tab", Some(Next)),
            Decl::new("Any-Esc", Some(Cancel)),
            Decl::new("Delete", Some(Accept)).then(&[Next]),
            Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
        ];
        const STARTED: &[Decl] = &[
            Decl::new("Any-Tab", Some(Next)),
            Decl::new("Delete Delete", Some(Accept)),
        ];
        for (label, table) in [
            ("close-opening-steps", OPENING),
            ("close-opening-seq", STARTED),
        ] {
            let (mut app, _root) = project(label);
            let ui = Bindings::with_unchecked_entries(
                &[(TableId::Question, table)],
                KeyStroke::char(' '),
            )
            .unwrap();
            app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
            assert!(app.active_buffer().dirty);
            app.open_buffer_picker();
            stroke(&mut app, "Delete");
            let close = app.list_close.as_ref().unwrap();
            assert_eq!(close.opened_by, Some(KeyStroke::parse("Delete").unwrap()));
            assert_eq!(close.labels()[2], "Discard changes and close");
            stroke(&mut app, "Tab");
            stroke(&mut app, "Tab");
            stroke(&mut app, "Delete");
            stroke(&mut app, "Delete");
            assert_eq!(app.list_close.as_ref().map(|close| close.selected), Some(2));
            assert!(!app.closed_buffers.contains(&0), "{label}: edits kept");
            assert_eq!(app.pending_control, None);
        }
        // Another binding still answers.
        let (mut app, _root) = project("close-opening-other");
        let ui =
            Bindings::with_unchecked_entries(&[(TableId::Question, OPENING)], KeyStroke::char(' '))
                .unwrap();
        app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
        app.open_buffer_picker();
        stroke(&mut app, "Delete");
        stroke(&mut app, "Ctrl-g");
        stroke(&mut app, "Ctrl-y");
        assert!(
            app.list_close.is_none(),
            "Cancel is selected: nothing closes"
        );
        assert!(!app.closed_buffers.contains(&0));
    }
}

/// D27: the leader cancels an ordinary confirmation whatever is typed
/// beneath it; a typed confirmation still reads it as text.
#[test]
fn d27_leader_cancels_whatever_is_typed() {
    // Over a list with a filter.
    let (mut app, _root) = project("confirmation-option-d27-list");
    app.open_buffer_picker();
    app.handle_input(InputEvent::Key(KeyStroke::char('a')))
        .unwrap();
    assert_eq!(app.list.as_ref().unwrap().filter, "a");
    app.buffer_discard_confirmation = Some(app.active().buffer);
    app.handle_input(InputEvent::Key(KeyStroke::char(' ')))
        .unwrap();
    assert!(app.buffer_discard_confirmation.is_none());
    assert_eq!(app.list.as_ref().unwrap().filter, "a", "nothing typed");
    // Over a picker with a query.
    let (mut app, _root) = project("confirmation-option-d27-picker");
    app.open_project_picker().unwrap();
    app.handle_input(InputEvent::Key(KeyStroke::char('a')))
        .unwrap();
    app.buffer_discard_confirmation = Some(app.active().buffer);
    app.handle_input(InputEvent::Key(KeyStroke::char(' ')))
        .unwrap();
    assert!(app.buffer_discard_confirmation.is_none());
    assert_eq!(app.picker.as_ref().unwrap().query, "a");
}
