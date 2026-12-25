// SPDX-License-Identifier: MPL-2.0

//! The drive list a Windows explorer shows above a drive root.
//!
//! The only drive these tests assume is the one the temporary directory is
//! on. Rows for other drives are built from fixed letters, never opened.

use super::*;

/// The drive the temporary directory is on and that drive's root, spelled as
/// the canonical temporary directory is. `None` on a network share, which is
/// on no drive.
fn temporary_drive() -> Option<(char, PathBuf)> {
    let root = temporary_directory().ancestors().last()?.to_path_buf();
    Some((crate::drive_list::root_letter(&root)?, root))
}

/// An explorer in its own temporary directory, to move from.
fn explorer(name: &str) -> (App, PathBuf) {
    let directory = temporary(name);
    fs::create_dir_all(&directory).unwrap();
    let app = App::new(Config::default(), Some(directory.clone())).unwrap();
    (app, directory)
}

fn selected_row(app: &App) -> String {
    app.active_buffer().line_string(app.cursor_position().row)
}

/// The mode, the pending questions and the text an attempted change must
/// leave alone.
fn assert_untouched_drive_list(app: &App, text: &str) {
    assert!(app.active_buffer().is_drive_list());
    assert_eq!(app.active_buffer().to_string(), text);
    assert!(!app.active_buffer().dirty);
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.fs_confirmation.is_none());
    assert!(app.directory_reload_confirmation.is_none());
}

#[test]
fn repeated_parent_navigation_from_a_temporary_directory_reaches_the_drive_list() {
    let Some((drive, root)) = temporary_drive() else {
        return;
    };
    let (mut app, directory) = explorer("drive-list-ascent");

    // Every level on the way is a real directory other programs write to, so
    // one listing may fail because an entry went away while it was read. A
    // refused step leaves the pane where it was, and the next key retries it.
    let mut left = None;
    for _ in 0..64 {
        if app.active_buffer().is_drive_list() {
            break;
        }
        left = app.active_buffer().path.clone();
        let _ = app.handle_key(KeyStroke::new(KeyCode::Char('-'), Modifiers::NONE));
    }

    assert!(app.active_buffer().is_drive_list(), "{}", app.status);
    assert_eq!(left.as_deref(), Some(root.as_path()));
    assert_eq!(app.active_buffer().display_name(), "[drives]");
    assert_eq!(app.active_buffer().path, None);
    assert!(app.active_buffer().is_read_only());
    assert!(!app.active_buffer().is_directory());
    assert_eq!(app.key_binding_scope(), BindingScope::Directory);
    assert_eq!(app.mode, Mode::Normal);
    let text = app.active_buffer().to_string();
    let drives = text
        .lines()
        .map(crate::drive_list::row_letter)
        .collect::<Option<Vec<_>>>()
        .expect("every row names a drive");
    assert!(drives.contains(&drive), "{drives:?} lacks {drive}");
    assert!(drives.is_sorted());
    assert_eq!(selected_row(&app), format!("{drive}:\\"));

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_drive_list_selects_the_drive_left_and_enter_returns_to_its_root() {
    let Some((drive, root)) = temporary_drive() else {
        return;
    };
    // A canonical root is spelled verbatim; one typed into `:open` is not.
    for root in [root, crate::drive_list::root(drive, false)] {
        let (mut app, directory) = explorer("drive-list-return");
        app.open_file(root.clone()).unwrap();
        let explorer = app.active().buffer;

        press(&mut app, '-');
        assert!(app.active_buffer().is_drive_list(), "{}", app.status);
        assert_eq!(selected_row(&app), format!("{drive}:\\"));

        key(&mut app, KeyCode::Enter, Modifiers::NONE);
        assert_eq!(app.active().buffer, explorer);
        assert!(app.active_buffer().is_directory());
        assert_eq!(app.active_buffer().path.as_deref(), Some(root.as_path()));
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.directory_reload_confirmation.is_none());

        fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn the_parent_key_reports_the_filesystem_root_in_the_drive_list() {
    let Some((drive, root)) = temporary_drive() else {
        return;
    };
    let (mut app, directory) = explorer("drive-list-root");
    app.open_file(root).unwrap();
    press(&mut app, '-');
    let list = app.active().buffer;
    let text = app.active_buffer().to_string();

    for parent in [KeyCode::Char('-'), KeyCode::Backspace] {
        app.status.clear();
        key(&mut app, parent, Modifiers::NONE);
        assert_eq!(app.active().buffer, list);
        assert_eq!(app.status, "already at the filesystem root");
        assert_eq!(selected_row(&app), format!("{drive}:\\"));
        assert_untouched_drive_list(&app, &text);
    }

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_drive_list_refuses_every_change_and_stays_as_it_was() {
    let (mut app, directory) = explorer("drive-list-read-only");
    let explorer = app.active().buffer;
    app.show_drive_list(&['C', 'D', 'E'], 'D');
    let text = "C:\\\nD:\\\nE:\\\n";
    assert_eq!(selected_row(&app), "D:\\");
    assert_untouched_drive_list(&app, text);

    // What an explorer answers by editing its listing: deleting rows,
    // opening new ones, appending to a name, pasting entries, joining and
    // indenting.
    for edit in ['d', 'o', 'O', 'a', 'p', 'P', 'J', '>'] {
        app.status.clear();
        app.status_error = false;
        press(&mut app, edit);
        assert_eq!(app.status, "the drive list is read-only", "{edit}");
        assert!(app.status_error, "{edit}");
        assert_untouched_drive_list(&app, text);
    }

    // Text that arrives without a key, as a paste does, changes nothing.
    app.handle_input(InputEvent::Text("F:\\\n".to_owned()))
        .unwrap();
    assert_untouched_drive_list(&app, text);

    // Writing has no file and no directory plan to apply.
    for command in ["write", "write drives.txt"] {
        app.status.clear();
        let refusal = app
            .execute_command(command)
            .err()
            .map_or_else(|| app.status.clone(), |error| error.to_string());
        assert!(
            refusal.contains("the drive list is read-only"),
            "{command}: {refusal}"
        );
        assert_untouched_drive_list(&app, text);
    }
    assert!(!directory.join("drives.txt").exists());

    // The explorer's display settings describe a listing, which this is not.
    for setting in ['.', '?'] {
        app.status.clear();
        app.status_error = false;
        press(&mut app, setting);
        assert!(
            app.status.ends_with("can only be changed in an explorer"),
            "{setting}: {}",
            app.status
        );
        assert!(app.status_error, "{setting}");
        assert_untouched_drive_list(&app, text);
    }

    // The list is no directory to anything that asks for one.
    assert_eq!(app.active_buffer().directory_root(), None);
    assert!(app.active_buffer().directory_plan().is_err());
    assert!(app.selected_directory_entry().is_err());
    assert_ne!(app.active().buffer, explorer);
    assert!(app.buffers[explorer].is_directory());

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_drive_that_cannot_be_opened_reports_its_error_and_keeps_the_list() {
    let Some((drive, _)) = temporary_drive() else {
        return;
    };
    let mounted = crate::drive_list::mounted();
    let Some(absent) = ('A'..='Z').find(|letter| !mounted.contains(letter)) else {
        return;
    };
    let (mut app, directory) = explorer("drive-list-absent");
    let mut drives = vec![drive, absent];
    drives.sort_unstable();
    app.show_drive_list(&drives, absent);
    let list = app.active().buffer;
    let buffers = app.buffers.len();
    let text = app.active_buffer().to_string();
    assert_eq!(selected_row(&app), format!("{absent}:\\"));

    key(&mut app, KeyCode::Enter, Modifiers::NONE);

    assert!(
        app.status
            .starts_with(&format!("cannot open {absent}:\\: ")),
        "{}",
        app.status
    );
    assert!(app.status_error);
    assert_eq!(app.active().buffer, list);
    assert_eq!(app.buffers.len(), buffers);
    assert_eq!(selected_row(&app), format!("{absent}:\\"));
    assert_untouched_drive_list(&app, &text);

    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn showing_the_drive_list_again_reuses_its_buffer_and_follows_the_drives() {
    let (mut app, directory) = explorer("drive-list-reuse");
    app.show_drive_list(&['C', 'D', 'E'], 'E');
    let list = app.active().buffer;
    let buffers = app.buffers.len();
    assert_eq!(selected_row(&app), "E:\\");

    // A drive that went away takes its row with it, and a drive that is not
    // listed leaves the caret on the first row.
    app.show_drive_list(&['C', 'D'], 'E');

    assert_eq!(app.active().buffer, list);
    assert_eq!(app.buffers.len(), buffers);
    assert_eq!(app.active_buffer().to_string(), "C:\\\nD:\\\n");
    assert_eq!(selected_row(&app), "C:\\");

    fs::remove_dir_all(directory).unwrap();
}
