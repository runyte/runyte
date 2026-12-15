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
