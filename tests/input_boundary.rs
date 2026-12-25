// SPDX-License-Identifier: MPL-2.0

use std::{fs, path::Path};

fn rust_sources_below(directory: &Path, sources: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources_below(&path, sources);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            sources.push(path);
        }
    }
}

#[test]
fn crossterm_is_confined_to_frontend_acquisition_and_adapters() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let cli = source_root.join("cli.rs");
    let window = source_root.join("cli/window.rs");
    let adapter = source_root.join("tui/input.rs");
    // Writes finished frames, so it speaks the same protocol on the way out.
    let output_adapter = source_root.join("tui/frame_backend.rs");
    let output_tests = source_root.join("tui/tests/frame_backend.rs");
    let windows_adapter = source_root.join("tui/windows_input.rs");
    let windows_tests = source_root.join("tui/windows_input");
    let windows_console_tests = source_root.join("tui/windows_console_acceptance.rs");
    let windows_frontend = source_root.join("tui/windows_frontend.rs");
    // A scripted desktop window: it produces the events a real window's
    // frontend would acquire.
    let windows_frontend_window = source_root.join("tui/windows_frontend_acceptance/window.rs");
    let mut sources = Vec::new();
    rust_sources_below(&source_root, &mut sources);

    for source in sources {
        if source == cli
            || source == window
            || source == adapter
            || source == output_adapter
            || source == output_tests
            || source == windows_adapter
            || source == windows_console_tests
            || source == windows_frontend
            || source == windows_frontend_window
            || source.starts_with(&windows_tests)
        {
            continue;
        }
        let contents = fs::read_to_string(&source).unwrap();
        assert!(
            !contents.contains("crossterm"),
            "{} crosses the frontend input boundary",
            source.display()
        );
    }
}

#[test]
fn core_input_consumers_do_not_name_frontend_key_events() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = vec![
        source_root.join("app.rs"),
        source_root.join("keymap.rs"),
        source_root.join("key_hints.rs"),
    ];
    rust_sources_below(&source_root.join("app"), &mut sources);

    for source in sources {
        let contents = fs::read_to_string(&source).unwrap();
        assert!(
            !contents.contains("KeyEvent"),
            "{} names KeyEvent",
            source.display()
        );
        assert!(
            !contents.contains("KeyModifiers"),
            "{} names KeyModifiers",
            source.display()
        );
    }
}
