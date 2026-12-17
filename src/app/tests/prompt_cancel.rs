// SPDX-License-Identifier: MPL-2.0

//! The Vim preset's `collapse-on-prompt-cancel`: cancelling a prompt opened
//! from Visual leaves a caret, and running its command does not (#244).

use super::*;

const ROWS: &str = "alpha beta\n  bravo x\ncharlie\n  delta y\necho\n";
/// The fifth column of the second row.
const START: usize = 15;

fn config(preset: &str) -> Config {
    let mut config: Config = serde_yaml::from_str(&format!("keys: {{preset: {preset}}}")).unwrap();
    config.editor.scratch_markdown = false;
    config
}

fn open(config: Config, path: Option<PathBuf>) -> App {
    let app = App::new(config, path).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    app
}

fn with(preset: &str) -> App {
    let mut app = open(config(preset), None);
    seed(&mut app, ROWS);
    app.replace_active_selection(Selection::point(START));
    prepare(&mut app);
    app
}

/// Lays out the panes, which vertical motions read.
fn prepare(app: &mut App) {
    app.prepare_view(FrameGeometry {
        screen: Rect {
            width: 80,
            height: 24,
            ..Rect::default()
        },
        editor: Rect {
            width: 80,
            height: 22,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    });
}

fn vim() -> App {
    with("vim")
}

fn keys(app: &mut App, source: &str) {
    for key in crate::keymap::KeySequence::parse(source)
        .unwrap()
        .as_slice()
    {
        app.handle_input(InputEvent::Key(*key)).unwrap();
    }
}

/// Types a whole palette command and runs it.
fn command(app: &mut App, name: &str) {
    keys(app, ":");
    for character in name.chars() {
        press(app, character);
    }
    keys(app, "Enter");
}

fn assert_caret(app: &App, caret: usize, label: &str) {
    assert_eq!(app.mode, Mode::Normal, "{label}");
    assert_eq!(app.active().selection, Selection::point(caret), "{label}");
    assert!(app.prompt_selection.is_none(), "{label}");
}

/// Vim 9.2's caret after `:` and Escape, and the area `gv` then selects.
#[test]
fn cancelling_the_palette_leaves_vims_caret_and_gv_reselects() {
    for (visual, caret) in [
        ("v", 15),
        ("v j l", 15),
        ("v j 0", 15),
        ("v j o", 15),
        ("v k h", 3),
        ("v $", 15),
        // V starts at the first column, unless the cursor is above.
        ("V", 11),
        ("V l", 11),
        ("V h", 11),
        ("V j", 11),
        ("V j k", 11),
        ("V j o", 15),
        ("V k", 4),
        ("V k l l", 6),
        ("V k o", 0),
        // A block starts at its top-left corner, which may be neither end.
        ("Ctrl-v", 15),
        ("Ctrl-v h", 14),
        ("Ctrl-v j l", 15),
        ("Ctrl-v j l O", 15),
        ("Ctrl-v j h h", 13),
        ("Ctrl-v k l l", 4),
        ("Ctrl-v k h", 3),
        ("Ctrl-v j $", 15),
    ] {
        for cancel in [": Esc", ": w q Esc", ": Ctrl-c", ": Esc : Esc"] {
            let label = format!("{visual} {cancel}");
            let mut app = vim();
            keys(&mut app, visual);
            let mode = app.binding_mode_name();
            let selection = app.active().selection.clone();
            keys(&mut app, cancel);
            assert_caret(&app, caret, &label);
            assert!(!app.active().selection.is_linewise(), "{label}");
            keys(&mut app, "g v");
            assert_eq!(app.binding_mode_name(), mode, "{label}");
            assert_eq!(app.active().selection, selection, "{label}");
        }
    }
}

#[test]
fn every_prompt_opened_from_visual_leaves_a_caret_when_cancelled() {
    for (prompt, kind) in [
        (":", PromptKind::Command),
        (
            "Space / s",
            PromptKind::GlobalSearch(SearchMode::Insensitive),
        ),
        ("Space / /", PromptKind::GlobalSearch(SearchMode::Regex)),
        ("Space / p", PromptKind::FinderPath),
        ("Space s k", PromptKind::FilterSelections { keep: true }),
        ("Space s r", PromptKind::FilterSelections { keep: false }),
        ("Space p j", PromptKind::JoinDelimiter),
    ] {
        for (visual, caret) in [("v j l", 15), ("V j", 11), ("Ctrl-v j h h", 13)] {
            let mut app = vim();
            keys(&mut app, visual);
            keys(&mut app, prompt);
            assert_eq!(
                (app.mode, app.prompt_kind),
                (Mode::Command, kind),
                "{prompt}"
            );
            keys(&mut app, "x Esc");
            assert_caret(&app, caret, &format!("{visual} {prompt}"));
            keys(&mut app, "d d");
            assert_eq!(
                text(&app),
                "alpha beta\ncharlie\n  delta y\necho\n",
                "{visual} {prompt}"
            );
        }
    }
}

#[test]
fn cancelling_a_rename_opened_from_visual_leaves_a_caret() {
    use super::language::{configured_rust_app, ready};
    let (mut app, _, _queue) = configured_rust_app(config("vim"), "let value = 1;\nlet b = 2;\n");
    ready(&mut app, crate::lsp::Encoding::Utf8);
    app.replace_active_selection(Selection::point(4));
    prepare(&mut app);
    keys(&mut app, "v j Space l r");
    assert_eq!(app.prompt_kind, PromptKind::Rename);
    keys(&mut app, "Esc");
    assert_caret(&app, 4, "rename");
}

#[test]
fn a_cancelled_prompt_keeps_only_the_primary_caret() {
    // Runyte's multiple-cursor keys work in Visual too; Escape there also
    // keeps one cursor.
    let mut app = vim();
    app.replace_active_selection(Selection::new(
        vec![Range::point(0), Range::point(START)],
        1,
    ));
    keys(&mut app, "v l l");
    assert_eq!(app.active().selection.len(), 2);
    keys(&mut app, ": Esc");
    assert_caret(&app, START, "two cursors");
}

#[test]
fn a_command_the_palette_refuses_leaves_a_caret() {
    let mut app = vim();
    keys(&mut app, "V j");
    command(&mut app, "git-status");
    assert!(app.status.contains("git"), "{}", app.status);
    assert_caret(&app, 11, "refused");
}

#[test]
fn the_runyte_preset_keeps_its_selection() {
    for prompt in [":", "s", "/", "Space s k", "Space / s"] {
        let mut app = with("runyte");
        keys(&mut app, "v j");
        assert_eq!(app.mode, Mode::Select);
        let selection = app.active().selection.clone();
        assert!(!selection.primary().is_empty());
        keys(&mut app, prompt);
        assert_eq!(app.mode, Mode::Command, "{prompt}");
        assert!(app.prompt_selection.is_none(), "{prompt}");
        keys(&mut app, "Esc");
        assert_eq!(app.mode, Mode::Normal, "{prompt}");
        assert_eq!(app.active().selection, selection, "{prompt}");
    }
}

#[test]
fn any_mode_can_set_the_property_and_a_child_can_clear_it() {
    let source = "editor: {scratch_markdown: false}\nkey-tables:\n  text-normal:\n    bind: {F6: {action: mode-enter, arg: one}, F7: {action: mode-enter, arg: two}, F8: {action: mode-enter, arg: three}}\n  one: {inherits: text-select, collapse-on-prompt-cancel: true}\n  two: {inherits: one}\n  three: {inherits: one, collapse-on-prompt-cancel: false}\n";
    for (key, collapses) in [("F6", true), ("F7", true), ("F8", false)] {
        let mut app = open(serde_yaml::from_str(source).unwrap(), None);
        seed(&mut app, ROWS);
        keys(&mut app, key);
        app.replace_active_selection(Selection::single(Range::new(START, 3)));
        keys(&mut app, ": Esc");
        assert_eq!(app.mode, Mode::Normal);
        let expected = if collapses {
            Selection::point(3)
        } else {
            Selection::single(Range::new(START, 3))
        };
        assert_eq!(app.active().selection, expected, "{key}");
    }
}

#[test]
fn a_command_run_from_visual_still_gets_the_selection() {
    for (visual, input) in [
        ("v l l", "avo"),
        ("V j", "  bravo x\ncharlie"),
        ("V j o", "  bravo x\ncharlie"),
    ] {
        let mut app = vim();
        keys(&mut app, visual);
        keys(&mut app, ":");
        let selection = app.active().selection.clone();
        for character in "pipe cat".chars() {
            press(&mut app, character);
        }
        keys(&mut app, "Enter");
        let request = app.pipe.request.as_ref().expect("a pipe request");
        assert_eq!(request.inputs, [input], "{visual}");
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.active().selection, selection, "{visual}");
        assert!(app.prompt_selection.is_none());
    }
}

/// A plugin reads the selection after its command has been sent to it.
#[test]
fn a_plugin_command_run_from_visual_still_gets_the_selection() {
    use super::plugin_rich_views::{commands, configured_fixture, model};
    use crate::plugin::{HostMessage, application as api};
    for (visual, span) in [("v l l", (15, 18)), ("V j", (11, 28))] {
        let value = model(&["a"]);
        let (mut app, buffer, projection) = configured_fixture(config("vim"), value.clone());
        app.note_plugin_frontend(true);
        let mut receiver = commands(&mut app, buffer, value, projection);
        app.plugins.commands.get_mut(&2).unwrap().context = api::CommandContext::Buffer;
        app.switch_buffer(0);
        seed(&mut app, ROWS);
        app.replace_active_selection(Selection::point(START));
        prepare(&mut app);
        keys(&mut app, visual);
        command(&mut app, "plugin.test.refresh");
        let HostMessage::Application(api::HostMessage::Request { params, .. }) =
            receiver.try_recv().expect("an invocation")
        else {
            panic!("expected a command request")
        };
        let pane = app.active_pane;
        assert_eq!(
            params.selection_revision,
            format!("q:{}", app.plugin_selection_revision(pane))
        );
        let spans = app.plugin_selection_spans(pane);
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].from, spans[0].to), span, "{visual}");
    }
}

#[test]
fn a_prompt_accepted_from_visual_still_gets_the_selection() {
    let mut app = vim();
    keys(&mut app, "V j Space p j , Enter");
    assert_eq!(
        text(&app),
        "alpha beta\n  bravo x,charlie\n  delta y\necho\n"
    );
    let mut app = vim();
    app.replace_active_selection(Selection::new(
        vec![Range::point(0), Range::point(START)],
        1,
    ));
    keys(&mut app, "v l l Space s k l p Enter");
    assert_eq!(app.active().selection, Selection::single(Range::new(0, 2)));
}

/// What a prompt was opened over is forgotten with the prompt, so a later
/// one opened over a selection left in Normal does not collapse it.
#[test]
fn the_selection_is_forgotten_when_the_prompt_is_accepted() {
    let mut app = vim();
    keys(&mut app, "v l l");
    command(&mut app, "pipe cat");
    let selection = app.active().selection.clone();
    assert_eq!(selection.primary(), Range::new(START, START + 2));
    assert!(app.prompt_selection.is_none());
    keys(&mut app, ": Esc");
    assert_eq!(app.active().selection, selection);
    // The same when the command itself opens a prompt.
    let mut app = vim();
    keys(&mut app, "v l l");
    command(&mut app, "file-picker-path");
    assert_eq!(
        (app.mode, app.prompt_kind),
        (Mode::Command, PromptKind::FinderPath)
    );
    assert!(app.prompt_selection.is_none());
}

#[test]
fn a_search_opened_from_visual_still_returns_to_it() {
    for visual in ["v j", "V j", "Ctrl-v j l"] {
        for search in ["/ x Esc", "? x Ctrl-c"] {
            let mut app = vim();
            keys(&mut app, visual);
            let mode = app.binding_mode_name();
            let selection = app.active().selection.clone();
            keys(&mut app, search);
            assert_eq!(app.binding_mode_name(), mode, "{visual} {search}");
            assert_eq!(app.active().selection, selection, "{visual} {search}");
            assert!(app.prompt_selection.is_none());
        }
    }
}

/// A search prompt whose text changed under it cannot return to Visual.
#[test]
fn a_search_that_lost_its_text_leaves_a_caret() {
    for end in ["Esc", "Enter"] {
        let mut app = vim();
        keys(&mut app, "v j / x");
        app.apply_to_buffer(0, &Transaction::insert(0, "new\n"));
        keys(&mut app, end);
        assert_caret(&app, START + 4, end);
    }
}

#[test]
fn a_prompt_that_replaces_another_still_belongs_to_visual() {
    let mut app = vim();
    keys(&mut app, "V j :");
    app.open_prompt(PromptKind::FinderPath);
    app.open_prompt(PromptKind::GlobalSearch(SearchMode::Regex));
    keys(&mut app, "x Esc");
    assert_caret(&app, 11, "replaced");
}

#[test]
fn an_edit_while_the_prompt_is_up_moves_the_caret_with_the_text() {
    for (label, visual, change, caret) in [
        ("before", "v j", Transaction::insert(0, "new\n"), START + 4),
        ("before rows", "V j", Transaction::insert(0, "new\n"), 15),
        // The block's corner is no longer known: the anchor's end stands in.
        (
            "before a block",
            "Ctrl-v j h h",
            Transaction::insert(0, "new\n"),
            START + 4,
        ),
        ("after", "v j", Transaction::insert(40, "new\n"), START),
        (
            "around",
            "v j",
            Transaction::delete(0, ROWS.chars().count() - 5),
            0,
        ),
        (
            "all",
            "v j",
            Transaction::delete(0, ROWS.chars().count()),
            0,
        ),
        (
            "all rows",
            "V j",
            Transaction::delete(0, ROWS.chars().count()),
            0,
        ),
        (
            "all of a block",
            "Ctrl-v j h h",
            Transaction::delete(0, ROWS.chars().count()),
            0,
        ),
    ] {
        let mut app = vim();
        keys(&mut app, visual);
        keys(&mut app, ":");
        app.apply_to_buffer(0, &change);
        keys(&mut app, "Esc");
        assert_caret(&app, caret, label);
        keys(&mut app, "i Z Esc");
    }
}

#[test]
fn another_pane_focused_while_the_prompt_is_up_keeps_its_selection() {
    let mut app = vim();
    let first = app.active_pane;
    app.split(crate::layout::Axis::Vertical, None).unwrap();
    let second = app.active_pane;
    app.replace_active_selection(Selection::single(Range::new(0, 3)));
    app.activate_pane(first);
    keys(&mut app, "V j :");
    app.activate_pane(second);
    keys(&mut app, "Esc");
    assert_eq!(app.active_pane, second);
    assert_eq!(app.active().selection, Selection::single(Range::new(0, 3)));
    assert_eq!(app.panes[&first].selection, Selection::point(11));
}

#[test]
fn a_pane_that_shows_something_else_by_then_is_left_alone() {
    // Another buffer, and the same one after a visit elsewhere.
    for back in [false, true] {
        let mut app = vim();
        app.open_scratch_buffer();
        let other = app.active().buffer;
        app.apply_to_buffer(other, &Transaction::insert(0, "other text\n"));
        app.switch_buffer(0);
        app.replace_active_selection(Selection::point(START));
        keys(&mut app, "V j :");
        app.switch_buffer(other);
        app.replace_active_selection(Selection::single(Range::new(0, 4)));
        if back {
            app.switch_buffer(0);
            app.replace_active_selection(Selection::single(Range::new(0, 4)));
        }
        keys(&mut app, "Esc");
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.active().selection, Selection::single(Range::new(0, 4)));
        assert!(app.prompt_selection.is_none());
    }
}

#[test]
fn closing_the_buffer_or_the_pane_under_the_prompt_is_safe() {
    let mut app = vim();
    app.open_scratch_buffer();
    let closing = app.active().buffer;
    app.apply_to_buffer(closing, &Transaction::insert(0, ROWS));
    app.replace_active_selection(Selection::point(START));
    keys(&mut app, "V j :");
    app.close_buffer_discarding(closing);
    keys(&mut app, "Esc");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.active().buffer, 0);
    assert!(app.active().selection.primary().is_empty());
    assert!(app.prompt_selection.is_none());

    let mut app = vim();
    app.split(crate::layout::Axis::Vertical, None).unwrap();
    let closing = app.active_pane;
    keys(&mut app, "V j :");
    app.execute_editor_command(EditorCommand::CloseWindow)
        .unwrap();
    assert!(!app.panes.contains_key(&closing));
    keys(&mut app, "Esc");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.active().selection, Selection::point(START));
}

#[test]
fn a_prompt_that_outlives_its_frontend_or_its_macro_can_be_cancelled() {
    let mut app = vim();
    app.note_plugin_frontend(true);
    keys(&mut app, "V j :");
    app.note_plugin_frontend(false);
    app.note_plugin_frontend(true);
    keys(&mut app, "Esc");
    assert_caret(&app, 11, "reattached");

    let source = "editor: {scratch_markdown: false}\nkeys: {preset: vim, macros: {open: 'Vj:w'}}\nkey-tables: {vim-normal: {bind: {F6: {macro: open}}}}\n";
    let mut app = open(serde_yaml::from_str(source).unwrap(), None);
    seed(&mut app, ROWS);
    app.replace_active_selection(Selection::point(START));
    prepare(&mut app);
    keys(&mut app, "F6");
    while app.macro_replay_pending() {
        app.advance_macro_replay().unwrap();
    }
    assert_eq!((app.mode, app.command.as_str()), (Mode::Command, "w"));
    keys(&mut app, "Esc");
    assert_caret(&app, 11, "macro");
}

#[test]
fn a_directory_listing_drops_the_selected_rows() {
    let directory = temporary("cancelled-prompt");
    fs::create_dir_all(&directory).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(directory.join(name), "x\n").unwrap();
    }
    for visual in ["v j", "V j", "Ctrl-v j"] {
        let mut app = open(config("vim"), Some(directory.clone()));
        prepare(&mut app);
        assert_eq!(app.key_binding_scope(), BindingScope::Directory);
        keys(&mut app, visual);
        assert_ne!(app.binding_mode_name().as_deref(), Some("directory-normal"));
        keys(&mut app, ": Esc");
        assert_caret(&app, 0, visual);
        assert_eq!(app.binding_mode_name().as_deref(), Some("directory-normal"));
        keys(&mut app, "d d");
        assert_eq!(text(&app), "b.txt\nc.txt\nd.txt\n", "{visual}");
    }
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn terminal_review_collapses_as_its_escape_does() {
    for leave in ["Esc", ": Esc", "Space t r Esc"] {
        let mut app = vim();
        let terminal = app.terminals.insert_test_session(80, 24);
        app.active_mut().terminal = Some(terminal);
        app.set_editing_role(Mode::Insert);
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"first\r\nsecond".to_vec(),
        });
        keys(&mut app, "Ctrl-\\ k v l l");
        assert_eq!(app.mode, Mode::Select);
        keys(&mut app, leave);
        assert_eq!(app.mode, Mode::Normal, "{leave}");
        let text = app
            .terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text();
        assert_eq!(text.chars().count(), 1, "{leave}");
        assert_eq!(
            app.panes[&app.active_pane].selection,
            Selection::point(START)
        );
    }
}
