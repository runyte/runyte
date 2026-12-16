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
