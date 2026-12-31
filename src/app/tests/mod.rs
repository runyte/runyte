// SPDX-License-Identifier: MPL-2.0

use std::rc::Rc;
use std::{
    collections::HashSet,
    fs,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use super::*;
use crate::command::parse_colon_command;
use crate::command::{CommandExposure, GrammarKind, INTERNAL_EDITOR_COMMANDS};
use crate::file_picker::ScanEntry;
use crate::keymap::{Binding, BindingAvailability, BindingTarget};
use crate::lsp::LspPosition;

fn key(app: &mut App, code: KeyCode, modifiers: Modifiers) {
    app.handle_key(KeyStroke::new(code, modifiers)).unwrap();
}

fn press(app: &mut App, character: char) {
    key(app, KeyCode::Char(character), Modifiers::NONE);
}

fn switch_target_path(request: &WorkspaceSwitchRequest) -> &Path {
    match &request.target {
        WorkspaceSwitchTarget::UserSelector(path) => path,
        WorkspaceSwitchTarget::Selected(selection) => selection.project_root(),
        WorkspaceSwitchTarget::Previous => panic!("previous session has no captured path"),
    }
}

fn finish_macro_replay(app: &mut App) {
    let mut slices = 0;
    while app.macro_replay_pending() {
        app.advance_macro_replay().unwrap();
        slices += 1;
        assert!(
            slices <= 100,
            "macro replay did not reach a bounded outcome"
        );
    }
}

/// Opens `count` distinct clean generated pages so a retention test can reach
/// [`SPECIAL_BUFFER_RETENTION_LIMIT`] without hard-coding what that limit is.
///
/// Each page carries its own generated identity, so none of them reuses
/// another's buffer the way reopening one page would. Explorers cannot serve
/// here: a pane retargets the explorer it already has rather than adopting a
/// second one.
fn open_filler_special_buffers(app: &mut App, count: usize) -> Vec<usize> {
    (0..count)
        .map(|index| {
            app.open_virtual_page(
                GeneratedViewIdentity::Named(format!("retention-filler-{index}")),
                format!("[filler {index}]"),
                "generated page\n",
                ContentAlignment::default(),
            )
        })
        .collect()
}

fn context_action(app: &mut App, mnemonic: char) {
    key(app, KeyCode::Tab, Modifiers::NONE);
    press(app, mnemonic);
}

/// Seeds the active buffer through a transaction, the same path real
/// editing uses, and resets the selection to a caret at the start.
fn seed(app: &mut App, text: &str) {
    app.buffers[0].apply(&Transaction::insert(0, text));
    app.panes.get_mut(&0).unwrap().selection = Selection::point(0);
}

fn text(app: &App) -> String {
    app.active_buffer().to_string()
}

fn syntax_language_name(app: &App, buffer_id: usize) -> Option<&'static str> {
    app.syntax[buffer_id]
        .as_ref()
        .map(DocumentSyntax::language)
        .map(|language| app.registry.language_name(language))
}

fn cursor(app: &App) -> Position {
    app.cursor_position()
}

fn set_cursor(app: &mut App, row: usize, col: usize) {
    let offset = app.active_buffer().offset_of(Position::new(row, col));
    app.panes.get_mut(&0).unwrap().selection = Selection::point(offset);
}

fn confirmation_snapshot(app: &App) -> crate::snapshot::OverlaySnapshot {
    let overlay = app
        .overlay_snapshots()
        .into_iter()
        .find(|overlay| overlay.kind == crate::snapshot::OverlayKind::Confirmation)
        .expect("a generic confirmation overlay");
    let message = overlay.message.as_deref().expect("a confirmation message");
    assert!(
        message.contains('\n'),
        "sentences use separate lines: {message:?}"
    );
    assert!(
        message.chars().next().is_some_and(char::is_uppercase),
        "confirmation messages start with a capital letter: {message:?}"
    );
    assert!(
        message
            .split('\n')
            .all(|line| matches!(line.chars().last(), Some('.' | '?' | '!'))),
        "each confirmation line is a complete sentence: {message:?}"
    );
    overlay
}

fn launch_position(line: usize, column: Option<usize>) -> LaunchPosition {
    LaunchPosition {
        line: std::num::NonZeroUsize::new(line).unwrap(),
        column: column.map(|column| std::num::NonZeroUsize::new(column).unwrap()),
    }
}

/// The system temporary directory under its filesystem identity.
///
/// macOS commonly advertises `/var/...` through `TMPDIR` while resolving the
/// same directory as `/private/var/...`. Application paths are canonicalized
/// when they become buffer and workspace identities, so fixtures must begin
/// from that same spelling or assertions accidentally compare aliases.
fn temporary_directory() -> PathBuf {
    std::env::temp_dir()
        .canonicalize()
        .unwrap_or_else(|_| std::env::temp_dir())
}

/// All production source that implements the application coordinator.
fn production_source() -> String {
    fn collect_modules(directory: &std::path::Path, sources: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(directory).expect("application source directory") {
            let path = entry.expect("application source entry").path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "tests") {
                    collect_modules(&path, sources);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                sources.push(path);
            }
        }
    }

    let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let app = fs::read_to_string(source_root.join("app.rs"))
        .expect("application coordinator source")
        .replace("\r\n", "\n")
        .split("\n#[cfg(test)]\nmod tests")
        .next()
        .unwrap()
        .to_owned();
    let mut paths = Vec::new();
    collect_modules(&source_root.join("app"), &mut paths);
    paths.sort();

    std::iter::once(app)
        .chain(paths.into_iter().map(|path| {
            fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()))
                .replace("\r\n", "\n")
                .split("\n#[cfg(test)]\nmod tests")
                .next()
                .unwrap()
                .to_owned()
        }))
        .collect::<Vec<_>>()
        .join("\n")
}

mod arrangements;
mod async_syntax;
mod buffer_type_default;
mod changes_tree;
mod command_discovery;
mod commands;
mod compact_panes;
mod comparisons;
mod config_reload;
mod config_write;
mod cursor_search;
mod diff_latency;
mod directory_tree;
#[cfg(windows)]
mod drive_list;
mod editing;
mod editing_and_buffers;
mod editor_mode;
mod emoji;
mod external_dispatch;
mod feedback;
mod final_line_break;
mod floating;
mod git;
mod git_commit_keys;
mod git_comparison;
mod git_discovery;
mod git_lists;
mod git_merge_lifecycle;
mod git_merges;
mod guide_examples;
mod horizontal_view;
mod indentation;
mod jump_word_viewport;
mod language;
mod late_answers;
mod late_changes;
mod late_deletions;
mod late_git_pages;
mod late_results;
#[cfg(unix)]
mod late_sessions;
mod line_endings;
mod live_diff;
mod markdown_list_continuation;
mod markdown_page_memory;
mod markdown_positions;
mod markdown_tables;
mod merge_review_keys;
mod mouse_autoscroll;
mod native_cursor;
mod navigation_and_files;
mod owner_program;
mod pane_moves;
mod pane_resize;
mod paste_many_selections;
mod plugin_activity_health;
mod plugin_document_lifecycle;
#[cfg(not(windows))]
mod plugin_manager;
mod plugin_provider_inspection;
mod plugin_provider_overwrite;
mod plugin_provider_save_preview;
mod plugin_provider_saves;
mod plugin_recovery;
mod plugin_rich_views;
mod plugin_table_commands;
#[cfg(unix)]
mod plugin_terminal_handoffs;
mod plugin_validation;
mod plugin_view_queries;
mod presentation_and_settings;
#[cfg(unix)]
mod prompt_cancel;
mod prompt_continuation;
mod prompt_input;
mod provider_documents;
mod register_prefix;
mod review_comparison;
mod review_snapshots;
mod review_worktree;
mod search_and_pickers;
mod search_region_boundaries;
mod search_region_cost;
mod selection_history;
mod session_navigation;
mod standalone_overlays;
mod surround;
mod terminal_input;
mod terminal_previews;
mod tutorial;
mod view_scrolling;
mod visual_block;
#[cfg(windows)]
mod windows_session_manager;
mod workspace;
mod workspace_startup;

use commands::{type_command, type_text};
use editing_and_buffers::MemoryClipboard;
use language::{drain, ready, rust_app, server_id, temporary, tracked};

fn terminal_fixture_command() -> String {
    #[cfg(windows)]
    {
        format!(
            "\"{}\" --exact terminal::pty::tests::native_console_fixture --ignored --nocapture",
            std::env::current_exe().unwrap().display()
        )
    }
    #[cfg(not(windows))]
    {
        "/bin/cat".into()
    }
}

fn terminal_cleanup(app: &App, id: TerminalId) -> Box<dyn FnOnce()> {
    #[cfg(windows)]
    {
        app.terminals
            .get(id)
            .and_then(|terminal| terminal.cleanup_waiter())
            .unwrap_or_else(|| Box::new(|| {}))
    }
    #[cfg(not(windows))]
    {
        let _ = (app, id);
        Box::new(|| {})
    }
}

fn close_test_terminal(app: &mut App, id: TerminalId) {
    let cleanup = terminal_cleanup(app, id);
    app.close_terminal_id(id);
    cleanup();
}

fn close_test_terminals(app: &mut App) {
    let cleanups: Vec<_> = app
        .terminals
        .iter()
        .map(|terminal| terminal_cleanup(app, terminal.id()))
        .collect();
    app.terminals.close_all();
    for cleanup in cleanups {
        cleanup();
    }
}

/// A `:plugins` row as the host publishes it, for tests that drive the plugin
/// manager's list without starting a plugin.
fn plugin_manager_entry(
    index: usize,
    id: &str,
    phase: crate::plugin::manager::Phase,
    owner: Option<usize>,
) -> crate::plugin::manager::Entry {
    crate::plugin::manager::Entry {
        config_index: index,
        configured_id: id.into(),
        enabled: phase != crate::plugin::manager::Phase::Disabled,
        valid: true,
        phase,
        owner,
        granted: vec!["views".into(), "jobs".into()],
        jobs: 1,
        activities: 2,
        helpers: 3,
        cleanup: 0,
        diagnostic: None,
        compatibility: "Host 0.3.0; runyte-1; effective >=0.3.0, <0.4.0".into(),
    }
}

#[test]
fn configured_leader_is_owned_by_the_app_and_space_becomes_insertable() {
    let config = Config {
        keys: Some(
            serde_yaml::from_str("variables: {Leader: Ctrl-x}\n")
                .expect("valid raw key configuration"),
        ),
        ..Config::default()
    };
    let mut app = App::new(config, None).unwrap();
    assert_eq!(
        app.keymap().variables().single_key("Leader").unwrap(),
        KeyStroke::ctrl('x')
    );
    assert!(matches!(
        app.keymap().lookup(
            Mode::Normal,
            &KeySequence::parse("Ctrl-x e").expect("valid sequence")
        ),
        crate::keymap::Lookup::Exact(binding)
            if binding.target == BindingTarget::Editor(EditorCommand::OpenExplorer)
    ));
    assert!(matches!(
        app.keymap().lookup(
            Mode::Normal,
            &KeySequence::parse("Space e").expect("valid sequence")
        ),
        crate::keymap::Lookup::NoMatch
    ));

    app.mode = Mode::Insert;
    press(&mut app, ' ');
    assert_eq!(text(&app), " ");
}

#[test]
fn malformed_key_configuration_reports_an_error_and_keeps_defaults() {
    let config = Config {
        keys: Some(serde_yaml::Value::Bool(true)),
        ..Config::default()
    };
    let app = App::new(config, None).unwrap();
    assert_eq!(
        app.keymap().variables().single_key("Leader").unwrap(),
        KeyStroke::char(' ')
    );
    let entries = app.notifications.entries();
    assert_eq!(
        entries
            .iter()
            .filter(|entry| entry.title == "Key bindings")
            .count(),
        1
    );
    assert!(entries[0].body.contains("expected a mapping"));
    assert!(
        !entries
            .iter()
            .any(|entry| entry.title == "Startup configuration")
    );
    assert!(app.status.contains("1 key binding entry rejected"));
}

#[test]
fn explicit_null_key_configuration_is_reported_instead_of_treated_as_absent() {
    let config: Config = serde_yaml::from_str("keys: null\n").unwrap();
    let app = App::new(config, None).unwrap();
    let notification = app
        .notifications
        .entries()
        .iter()
        .find(|entry| entry.title == "Key bindings")
        .expect("an explicit null keys section is rejected");
    assert!(notification.body.contains("expected a mapping"));
}

#[test]
fn variant_specific_key_rejection_is_named_once_before_settings_change() {
    let config = Config {
        keys: Some(
            serde_yaml::from_str("variables: {Leader: Ctrl-h}\n")
                .expect("valid raw key configuration"),
        ),
        ..Config::default()
    };
    let app = App::new(config, None).unwrap();
    let notification = app
        .notifications
        .entries()
        .iter()
        // The error, not the advice that the document preview's leader entry
        // was left out where the leader stands.
        .find(|entry| {
            entry.title == "Key bindings"
                && entry.severity != crate::notification::NotificationSeverity::Info
        })
        .expect("variant rejection is reported");
    assert!(
        notification.body.contains("fast_pane_keys=true:"),
        "{}",
        notification.body
    );
    assert!(!notification.body.contains("fast_pane_keys=false:"));
    assert!(app.status.contains("1 key binding entry rejected"));
}

#[test]
fn configured_spellings_reach_about_manual_help_and_the_tutorial() {
    let configured = || Config {
        keys: Some(
            serde_yaml::from_str("variables: {Leader: Ctrl-x, Window: Ctrl-a}\n")
                .expect("valid raw key configuration"),
        ),
        ..Config::default()
    };

    let mut about = App::new(configured(), None).unwrap();
    about.execute_command("about").unwrap();
    assert!(text(&about).contains("Ctrl-x ?"));
    assert!(text(&about).contains("Ctrl-x f"));

    let mut manual = App::new(configured(), None).unwrap();
    manual.execute_command("help").unwrap();
    assert!(text(&manual).contains("Use Ctrl-x ? for contextual help"));
    assert!(text(&manual).contains("Press Ctrl-x and pause"));

    let mut contextual = App::new(configured(), None).unwrap();
    key(&mut contextual, KeyCode::Char('x'), Modifiers::CONTROL);
    press(&mut contextual, '?');
    assert!(text(&contextual).contains("Ctrl-x ?"));
    assert!(text(&contextual).contains("Ctrl-a"));

    let mut tutorial = App::new(configured(), None).unwrap();
    tutorial.execute_command("tutorial").unwrap();
    key(&mut tutorial, KeyCode::Enter, Modifiers::NONE);
    tutorial.tutorial.as_mut().unwrap().lesson = 8;
    tutorial.refresh_tutorial_document();
    let instructions = tutorial.tutorial.as_ref().unwrap().instruction_buffer;
    let instructions = tutorial.buffers[instructions].to_string();
    assert!(instructions.contains("Ctrl-x s c"));
    assert!(instructions.contains("Ctrl-a"));
}

mod counted_insert;
mod key_actions;
mod keymap_compilation;
mod longer_keys;
mod menu_titles;
mod own_presets;
mod program_undo;
mod renamed_tables;
mod table_section;
mod temporary_command;
mod vim_preset_mistakes;

mod pointer_scrolled_tabs;

mod finder_disk_budget;

mod pasted_completion;

mod media_programs;
mod native_media;
mod pointer_links;

mod document_preview;

mod list_close;
mod ui_list_menus;

mod confirmation_options;
mod confirmation_repeat;
mod control_decisions;
mod control_families;
mod control_plugin;
mod control_router;
mod control_sequences;
mod control_text;
mod paste_under_controls;
mod ui_confirmations;

#[test]
fn startup_constructor_refusals_name_the_configured_mode_and_search_directory() {
    let root = crate::test_support::TestRuntimeRoot::new("app-startup-refusal").unwrap();
    let directory = root.join("plain");
    std::fs::create_dir(&directory).unwrap();
    for mode in [crate::config::RunMode::Ide, crate::config::RunMode::Mux] {
        let config = crate::config::Config {
            mode: Some(mode),
            ..Default::default()
        };
        let error = super::App::discover_startup_workspace(&config, &directory, None).unwrap_err();
        let name = if mode == crate::config::RunMode::Ide {
            "ide"
        } else {
            "mux"
        };
        let recovery = if mode == crate::config::RunMode::Ide {
            format!(
                "\n  Open a project:      {}\n  Create one:          runyte --init DIRECTORY\n  Edit without one:    runyte --editor",
                crate::project_root::ide_open_command("DIRECTORY")
            )
        } else {
            "\n  Open or create one:  runyte --mux DIRECTORY\n  Create one only:     runyte --init DIRECTORY".into()
        };
        assert_eq!(
            error.to_string(),
            format!(
                "runyte needs a workspace in {name} mode (the mode setting), and none was found in {} or any directory above it.{recovery}",
                crate::project_root::display_workspace_path(&directory, None)
            )
        );
    }
}

mod action_discovery;
mod word_classes;

/// Advice both variants give is shown as it is; advice only one variant
/// gives is labelled with it, as errors are. `Ctrl-j` in `common` is hidden
/// in `text-typing` in both, and in `modal` and `typing` as well where the
/// fast pane keys put their own `Ctrl-j`, so the two lines differ.
#[test]
fn advice_names_the_variant_that_gives_it() {
    let config: crate::config::Config =
        serde_yaml::from_str("key-tables: {common: {bind: {Ctrl-j: save}}}").unwrap();
    let keymaps = crate::app::compile_configured_keymaps(&config);
    assert!(keymaps.errors.is_empty(), "{:?}", keymaps.errors);
    let hidden = |tables: &str| {
        format!(
            "key-tables.common.bind.Ctrl-j: the preset's own Ctrl-j comes first in {tables}; to change the key there, write it in that table"
        )
    };
    assert_eq!(
        keymaps.advice,
        [
            format!("fast_pane_keys=false: {}", hidden("text-typing")),
            format!(
                "fast_pane_keys=true: {}",
                hidden("modal, text-typing and typing")
            ),
        ]
    );
    // Both variants: unlabelled, and past three tables shortened to a count.
    let config: crate::config::Config =
        serde_yaml::from_str("key-tables: {modal: {bind: {Enter: save}}}").unwrap();
    let keymaps = crate::app::compile_configured_keymaps(&config);
    assert_eq!(keymaps.advice.len(), 1, "{:?}", keymaps.advice);
    let line = &keymaps.advice[0];
    assert!(
        line.starts_with("key-tables.modal.bind.Enter: the preset's own Enter comes first in ")
            && line.contains(" more tables; to change the key there, write it in that table"),
        "{line}"
    );
}

/// Under the Vim preset `w` in `modal` is hidden by Vim's `op-motions`,
/// which every Normal and Visual mode reads before `modal`; that is said.
#[test]
fn a_key_hidden_by_a_table_read_through_use_bindings_is_said() {
    let config: crate::config::Config =
        serde_yaml::from_str("keys: {preset: vim}\nkey-tables: {modal: {bind: {w: save}}}")
            .unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    assert_eq!(compiled.advice.len(), 1, "{:?}", compiled.advice);
    assert!(
        compiled.advice[0]
            .starts_with("key-tables.modal.bind.w: the preset's own w comes first in op-motions"),
        "{:?}",
        compiled.advice
    );
}
