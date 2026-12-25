// SPDX-License-Identifier: MPL-2.0
use super::*;

fn terminal_app(source: &str) -> (App, TerminalId) {
    let config: Config = serde_yaml::from_str(source).unwrap();
    let mut app = App::new(config, None).unwrap();
    let terminal = app.terminals.insert_test_session(80, 24);
    app.panes.get_mut(&app.active_pane).unwrap().terminal = Some(terminal);
    app.mode = Mode::Insert;
    (app, terminal)
}

fn send(app: &mut App, spelling: &str) {
    app.handle_key(KeyStroke::parse(spelling).unwrap()).unwrap();
}

#[test]
fn scoped_escape_removal_forwards_old_keys_and_remapped_escape_changes_mode() {
    let (mut app, terminal) = terminal_app(
        "key-tables:\n  terminal-insert:\n    bind:\n      F6: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]\n      Ctrl-4: null\n      Ctrl-\\: null\n",
    );
    for spelling in ["Ctrl-4", "Ctrl-\\", "Esc", "a", "Shift-F6"] {
        let before = app.terminals.get(terminal).unwrap().input_generation();
        send(&mut app, spelling);
        assert_eq!(app.mode, Mode::Insert, "{spelling}");
        assert_eq!(
            app.terminals.get(terminal).unwrap().input_generation(),
            before + 1,
            "{spelling}"
        );
    }
    let before = app.terminals.get(terminal).unwrap().input_generation();
    send(&mut app, "F6");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before
    );
}

#[test]
fn scoped_terminal_prefix_executes_and_cancels_without_leaking_suffixes() {
    let (mut app, terminal) =
        terminal_app("key-tables:\n  terminal-insert:\n    bind:\n      F7 z: toggle-zen\n");
    let before = app.terminals.get(terminal).unwrap().input_generation();
    send(&mut app, "F7");
    assert!(!app.grammar.pending_sequence().is_empty());
    send(&mut app, "Esc");
    assert!(app.grammar.pending_sequence().is_empty());
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before
    );
    assert!(app.maximized.is_none());
    send(&mut app, "F7");
    send(&mut app, "z");
    assert!(app.maximized.is_some());
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before
    );
    send(&mut app, "z");
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before + 1
    );
}

/// The side-aligned Zen views have no default key, so a configured binding is
/// the only key that reaches them. The action names are accepted in a text
/// pane, in terminal Normal and in live terminal Insert, where the bound keys
/// stay with the editor instead of reaching the child.
#[test]
fn side_aligned_zen_actions_bind_in_text_and_terminal_tables() {
    let source = "key-tables:\n  text-normal:\n    bind:\n      F7: toggle-zen-left\n      F8: toggle-zen-right\n  terminal-normal:\n    bind:\n      F7: toggle-zen-left\n      F8: toggle-zen-right\n  terminal-insert:\n    bind:\n      F7: toggle-zen-left\n      F8: toggle-zen-right\n";
    let shown = |app: &App| app.maximized.map(|maximized| maximized.view);
    let toggle_through = |app: &mut App| {
        send(app, "F7");
        assert_eq!(shown(app), Some(MaximizedView::ZenLeft), "{}", app.status);
        // The other side switches rather than stacking or leaving Zen.
        send(app, "F8");
        assert_eq!(shown(app), Some(MaximizedView::ZenRight), "{}", app.status);
        send(app, "F8");
        assert_eq!(shown(app), None, "{}", app.status);
    };

    let config: Config = serde_yaml::from_str(source).unwrap();
    let mut text = App::new(config, None).unwrap();
    toggle_through(&mut text);
    assert_eq!(text.mode, Mode::Normal);

    for mode in [Mode::Insert, Mode::Normal] {
        // The fixture starts in live Insert.
        let (mut app, terminal) = terminal_app(source);
        if mode == Mode::Normal {
            app.set_editing_role(Mode::Normal);
        }
        let before = app.terminals.get(terminal).unwrap().input_generation();
        toggle_through(&mut app);
        assert_eq!(app.mode, mode);
        assert_eq!(
            app.terminals.get(terminal).unwrap().input_generation(),
            before,
            "{mode:?} forwarded a bound key to the child"
        );
    }
}

#[test]
#[cfg(any(unix, windows))]
fn explicit_session_action_in_standalone_reports_unavailable_without_child_input() {
    let (mut app, terminal) = terminal_app(
        "key-tables:\n  terminal-insert:\n    bind:\n      F8: session-next-running\n",
    );
    let before = app.terminals.get(terminal).unwrap().input_generation();
    send(&mut app, "F8");
    assert_eq!(app.status, "session navigation needs mux mode");
    assert_eq!(app.mode, Mode::Insert);
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before
    );
}

/// `Shift-Left` and `Shift-Right` are entries only in a persistent session:
/// outside one, text Insert does nothing with them and a terminal's program
/// gets them, rather than either reporting that there is no session.
#[test]
#[cfg(any(unix, windows))]
fn session_keys_are_entries_only_in_a_persistent_session() {
    let (mut app, terminal) = terminal_app("{}");
    let before = app.terminals.get(terminal).unwrap().input_generation();
    send(&mut app, "Shift-Left");
    assert_ne!(app.status, "session navigation needs mux mode");
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before + 1
    );
    app.panes.get_mut(&app.active_pane).unwrap().terminal = None;
    app.status.clear();
    send(&mut app, "Shift-Right");
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.status.is_empty(), "{}", app.status);
}

/// What help leaves out of the terminal page is exactly what review refuses
/// with "needs a buffer"; every other command is either consumed by review or
/// passed on to ordinary dispatch, never refused.
#[test]
fn terminal_review_refuses_exactly_what_help_leaves_out() {
    use crate::keymap::admission::admits_command;
    let mut mismatches = Vec::new();
    let mut refused = 0;
    let (mut app, terminal) = terminal_app("{}");
    for &command in EditorCommand::ALL {
        // Only the terminal handler runs, so one app serves every command.
        app.mode = Mode::Normal;
        app.status.clear();
        app.panes.get_mut(&app.active_pane).unwrap().terminal = Some(terminal);
        assert_eq!(app.key_binding_scope(), BindingScope::Terminal);
        let consumed = app.execute_terminal_command_count(terminal, command, false, 1);
        let refusal = app.status.contains("needs a buffer");
        if admits_command(BindingScope::Terminal, command) {
            if refusal {
                mismatches.push(format!("{command:?} admitted but refused: {}", app.status));
            }
        } else {
            refused += 1;
            if !(consumed && refusal) {
                mismatches.push(format!("{command:?} not refused: {}", app.status));
            }
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:#?}");
    assert!(refused > 100, "only {refused} refused");
}

/// The same agreement through real keys. Some commands are resolved before
/// the terminal handler runs — a counted `g g`, a replayed macro, anything
/// that takes a character — so a key help leaves out must still be refused
/// when it is pressed rather than called. A refusal changes nothing, so one
/// app serves every key.
#[test]
fn terminal_keys_help_leaves_out_are_refused_when_pressed() {
    use crate::keymap::admission::admits;
    let (mut app, terminal) = terminal_app("{}");
    let bindings = app
        .keymap()
        .bindings_for_scope(Mode::Normal, BindingScope::Terminal)
        .filter(|binding| !admits(BindingScope::Terminal, binding.target))
        .map(|binding| (binding.sequence.clone(), binding.target))
        .collect::<Vec<_>>();
    let mut mismatches = Vec::new();
    for (sequence, target) in &bindings {
        // The context launcher owns its key before command dispatch.
        if app.keymap().ui().lookup(
            crate::keymap::ui::Owner::ContextLauncher,
            sequence.as_slice()[0],
        ) == Some(crate::keymap::ui::Action::OpenActions)
        {
            continue;
        }
        app.mode = Mode::Normal;
        app.status.clear();
        app.grammar.reset();
        app.panes.get_mut(&app.active_pane).unwrap().terminal = Some(terminal);
        assert_eq!(app.key_binding_scope(), BindingScope::Terminal);
        for &key in sequence.as_slice() {
            app.handle_key(key).unwrap();
        }
        for _ in 0..2 {
            if app.grammar.awaiting_character().is_some() {
                send(&mut app, "x");
            }
        }
        // A command missing its syntax tree or language server is refused
        // before the terminal is asked.
        let refused = app.status.contains("needs an editable buffer")
            || app.status.contains("needs a buffer")
            || app.status.contains("is unavailable for this buffer")
            || app.status.contains("is unsupported");
        if !refused {
            mismatches.push(format!(
                "{sequence} ({target:?}) not refused: {}",
                app.status
            ));
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:#?}");
    assert!(bindings.len() > 50, "only {} refused keys", bindings.len());
}

/// A macro recorded in a terminal is stopped, replayed and listed there too.
#[test]
fn the_default_macro_records_and_replays_in_a_terminal() {
    let (mut app, _) = terminal_app("{}");
    app.mode = Mode::Normal;
    for spelling in ["Space", "m", "m"] {
        send(&mut app, spelling);
    }
    assert!(app.recording_macro.is_some(), "{}", app.status);
    for spelling in ["Space", "m", "m"] {
        send(&mut app, spelling);
    }
    assert!(app.recording_macro.is_none(), "{}", app.status);
    for spelling in ["Space", "m", "r"] {
        send(&mut app, spelling);
    }
    assert!(!app.status.contains("needs a buffer"), "{}", app.status);
}

#[test]
fn review_movement_selection_and_copy_survive_multiple_busy_terminals() {
    let (mut app, terminal) = terminal_app("{}");
    app.terminals.set_scrollback_lines(2);
    let other = app.terminals.insert_test_session(80, 24);
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"first\r\nsecond\r\nthird".to_vec(),
    });
    send(&mut app, "Ctrl-\\");
    assert_eq!(app.mode, Mode::Normal);
    send(&mut app, "k");
    send(&mut app, "x");
    assert_eq!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text(),
        "second"
    );
    let frozen = app.terminals.get(terminal).unwrap().view(24).rows;
    for id in [terminal, other] {
        app.apply_terminal_output(TerminalOutput::Bytes {
            id,
            bytes: b"\r\nnew output".repeat(100),
        });
        assert_eq!(app.terminals.get(id).unwrap().scrollback_rows(), 2);
    }
    app.terminals.set_scrollback_lines(0);
    assert_eq!(app.terminals.get(terminal).unwrap().view(24).rows, frozen);
    send(&mut app, "y");
    assert_eq!(app.registers.get(&'"').unwrap().text, "second\n");
    assert!(app.terminals.get(terminal).unwrap().reviewing());
    send(&mut app, "i");
    assert_eq!(app.mode, Mode::Insert);
    assert!(!app.terminals.get(terminal).unwrap().reviewing());
}

/// Selection undo works on a terminal's review just as it does in a buffer,
/// and a fresh review snapshot starts a fresh history rather than applying
/// offsets recorded against different text.
#[test]
fn selection_history_undoes_and_redoes_terminal_review_selections() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"first\r\nsecond\r\nthird".to_vec(),
    });
    let selected = |app: &mut App| {
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text()
    };
    send(&mut app, "Ctrl-\\");
    // Live output has no selection to go back from, and is not refused.
    send(&mut app, "Alt-u");
    assert_eq!(app.status, "no earlier selection");
    send(&mut app, "k");
    let caret = selected(&mut app);
    assert_eq!(caret.chars().count(), 1, "{caret:?}");
    send(&mut app, "x");
    send(&mut app, "x");
    assert_eq!(selected(&mut app), "second\nthird");
    assert_eq!(app.mode, Mode::Select);

    send(&mut app, "Alt-u");
    assert_eq!(app.status, "selection undo");
    assert_eq!(selected(&mut app), "second");
    assert_eq!(app.mode, Mode::Select);
    send(&mut app, "Alt-u");
    assert_eq!(selected(&mut app), caret);
    assert_eq!(app.mode, Mode::Normal);
    send(&mut app, "Alt-u");
    assert_eq!(app.status, "no earlier selection");

    send(&mut app, "Alt-U");
    assert_eq!(app.status, "selection redo");
    assert_eq!(selected(&mut app), "second");
    // A restored line selection still extends by line, as in a buffer.
    send(&mut app, "x");
    assert_eq!(selected(&mut app), "second\nthird");
    send(&mut app, "Alt-u");
    assert_eq!(selected(&mut app), "second");

    // Returning to live output discards the snapshot the offsets addressed.
    send(&mut app, "i");
    send(&mut app, "Ctrl-\\");
    send(&mut app, "k");
    send(&mut app, "Alt-u");
    assert_eq!(app.status, "no earlier selection");
    assert!(app.terminals.get(terminal).unwrap().reviewing());
}

/// A terminal's selection history belongs to the terminal, so a buffer shown
/// in the same pane keeps its own and neither restores into the other.
#[test]
fn terminal_and_buffer_selection_histories_stay_separate() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"first\r\nsecond".to_vec(),
    });
    send(&mut app, "Ctrl-\\");
    send(&mut app, "k");
    send(&mut app, "x");
    app.panes.get_mut(&app.active_pane).unwrap().terminal = None;
    app.mode = Mode::Normal;
    send(&mut app, "Alt-u");
    assert_eq!(app.status, "no earlier selection");
    app.panes.get_mut(&app.active_pane).unwrap().terminal = Some(terminal);
    send(&mut app, "Alt-u");
    assert_eq!(app.status, "selection undo");
    assert_eq!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text()
            .chars()
            .count(),
        1
    );
}

/// A pointer drag across terminal review is one selection-history step, as a
/// drag across a document is.
#[test]
fn a_terminal_review_drag_is_one_selection_history_step() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"first\r\nsecond".to_vec(),
    });
    send(&mut app, "Ctrl-\\");
    send(&mut app, "k");
    let caret = app
        .terminals
        .get_mut(terminal)
        .unwrap()
        .review_selection_text();
    let geometry = FrameGeometry {
        screen: Rect {
            width: 40,
            height: 6,
            ..Rect::default()
        },
        editor: Rect {
            width: 40,
            height: 4,
            ..Rect::default()
        },
        status: Rect::default(),
        message: Rect::default(),
    };
    let view = app.prepare_view(geometry);
    let body = view.pane(app.active_pane).unwrap().body;
    for (kind, column, row) in [
        (PointerEventKind::Down(PointerButton::Left), 1, 0),
        (PointerEventKind::Drag(PointerButton::Left), 3, 0),
        (PointerEventKind::Drag(PointerButton::Left), 2, 1),
        (PointerEventKind::Up(PointerButton::Left), 2, 1),
    ] {
        app.handle_pointer(
            PointerEvent {
                kind,
                column: body.x + column,
                row: body.y + row,
                modifiers: Modifiers::NONE,
            },
            &view,
        )
        .unwrap();
    }
    assert_eq!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text(),
        "irst\nsec"
    );
    send(&mut app, "Alt-u");
    assert_eq!(app.status, "selection undo");
    assert_eq!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text(),
        caret
    );
    send(&mut app, "Alt-u");
    assert_eq!(app.status, "no earlier selection");
}

/// Restoring a selection keeps search navigation in step with it: a restored
/// match is the active one again, and from any other selection `n` / `N`
/// step to the nearest match past the caret.
#[test]
fn selection_history_keeps_terminal_search_steps_in_step() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"foo one\r\nfoo two\r\nfoo three".to_vec(),
    });
    let anchor = |app: &App| {
        app.terminals
            .get(terminal)
            .unwrap()
            .review_selection_anchor()
            .unwrap()
    };
    for spelling in ["Ctrl-\\", "g", "g", "l"] {
        send(&mut app, spelling);
    }
    assert_eq!(anchor(&app), 1);
    for spelling in ["/", "f", "o", "o", "Enter"] {
        send(&mut app, spelling);
    }
    assert_eq!(anchor(&app), 0, "{}", app.status);
    send(&mut app, "n");
    assert_eq!(anchor(&app), 8);

    send(&mut app, "Alt-u");
    assert_eq!(anchor(&app), 0);
    send(&mut app, "n");
    assert_eq!(anchor(&app), 8);

    // Back past the search to the caret, which is not a match.
    send(&mut app, "Alt-u");
    send(&mut app, "Alt-u");
    assert_eq!(anchor(&app), 1);
    send(&mut app, "n");
    assert_eq!(anchor(&app), 8);
    send(&mut app, "Alt-u");
    assert_eq!(anchor(&app), 1);
    send(&mut app, "N");
    assert_eq!(anchor(&app), 0);
}

#[test]
fn terminal_yank_and_failed_counted_paste_preserve_review_and_modes() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"foo bar foo".to_vec(),
    });
    app.mode = Mode::Select;
    app.terminals
        .get_mut(terminal)
        .unwrap()
        .search_review("foo", false)
        .unwrap();
    let selected = app
        .terminals
        .get_mut(terminal)
        .unwrap()
        .review_selection_text();
    send(&mut app, "y");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text(),
        selected
    );
    for key in ["n", "N"] {
        send(&mut app, key);
        assert_eq!(app.mode, Mode::Normal);
    }
    app.registers.insert(
        '"',
        Register {
            text: "x".into(),
            linewise: false,
            directory: None,
            block: None,
            literal_returns: false,
        },
    );
    for key in ["p", "P"] {
        app.mode = Mode::Select;
        send(&mut app, "3");
        send(&mut app, key);
        assert_eq!(app.mode, Mode::Select);
        assert!(app.status.contains("terminal input queue"));
    }
    app.set_system_clipboard(Box::new(MemoryClipboard(Arc::new(Mutex::new("x".into())))));
    for key in ["p", "P"] {
        app.mode = Mode::Select;
        for key in ["3", "Space", "c", key] {
            send(&mut app, key);
        }
        assert_eq!(app.mode, Mode::Select);
    }
}

#[test]
fn configured_modal_terminal_binding_replaces_the_default() {
    for mode in ["normal", "select"] {
        let owner = if mode == "normal" {
            "terminal-normal"
        } else {
            "terminal-select"
        };
        let (mut app, terminal) =
            terminal_app(&format!("key-tables: {{{owner}: {{bind: {{p: yank}}}}}}"));
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"foo".to_vec(),
        });
        app.mode = if mode == "normal" {
            Mode::Normal
        } else {
            Mode::Select
        };
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .search_review("foo", false)
            .unwrap();
        let before = app.terminals.get(terminal).unwrap().input_generation();
        send(&mut app, "p");
        assert_eq!(
            app.terminals.get(terminal).unwrap().input_generation(),
            before
        );
        assert_eq!(app.registers[&'"'].text, "foo");
        assert_eq!(
            app.mode,
            if mode == "normal" {
                Mode::Normal
            } else {
                Mode::Select
            }
        );
    }
}

#[test]
fn terminal_actions_do_not_fall_through_to_the_hidden_document() {
    let mut app = App::new(Config::default(), None).unwrap();
    let before = app.active().selection.clone();
    for command in [
        EditorCommand::TerminalUndoPaste,
        EditorCommand::TerminalEnterInput,
        EditorCommand::TerminalPaste,
        EditorCommand::TerminalClipboardPasteText,
        EditorCommand::TerminalSearch,
        EditorCommand::TerminalSearchRegex,
        EditorCommand::TerminalSearchNext,
        EditorCommand::TerminalSearchPrevious,
    ] {
        app.execute_editor_command(command).unwrap();
        assert!(app.status_error, "{command:?}: {}", app.status);
        assert_eq!(app.status, "this action needs a terminal");
        assert_eq!(app.active().selection, before);
        assert_eq!(app.mode, Mode::Normal);
    }
}

#[test]
fn terminal_review_search_actions_preserve_mode_and_document_query() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"foo bar foo".to_vec(),
    });
    app.search.pattern = "document query".into();
    app.terminals
        .get_mut(terminal)
        .unwrap()
        .search_review("foo", false)
        .unwrap();
    for mode in [Mode::Normal, Mode::Select] {
        app.set_editing_role(mode);
        for command in [
            EditorCommand::TerminalSearchNext,
            EditorCommand::TerminalSearchPrevious,
        ] {
            app.execute_editor_command(command).unwrap();
            assert!(!app.status_error, "{}", app.status);
            assert_eq!(app.mode, mode);
            assert_eq!(app.search.pattern, "document query");
        }
    }
}

/// Independent dispatch inventory: a new terminal branch needs a meaning audit.
#[test]
fn every_terminal_dispatch_branch_has_a_reviewed_meaning() {
    use EditorCommand as C;
    use std::collections::BTreeSet;
    let terminal = [
        C::TerminalUndoPaste,
        C::TerminalEnterInput,
        C::TerminalClipboardPasteText,
        C::TerminalPaste,
        C::TerminalSearch,
        C::TerminalSearchNext,
        C::TerminalSearchPrevious,
        C::TerminalSearchRegex,
    ];
    let shared = [
        C::ClipboardYank,
        C::CollapseSelection,
        C::CopySelectionDown,
        C::CopySelectionUp,
        C::ExtendByCount,
        C::ExtendLineAbove,
        C::ExtendLineBelow,
        C::FitSelectionForNormalMode,
        C::GotoCountedLine,
        C::GotoFile,
        C::GotoNextParagraph,
        C::GotoPreviousParagraph,
        C::GotoWindowBottom,
        C::GotoWindowCenter,
        C::GotoWindowTop,
        C::GotoWord,
        C::HalfPageDown,
        C::HalfPageUp,
        C::JumpBackward,
        C::JumpBackwardBuffer,
        C::JumpForward,
        C::JumpForwardBuffer,
        C::KeepPrimarySelection,
        C::MoveDown,
        C::MoveFileEnd,
        C::MoveFileStart,
        C::MoveFirstNonBlank,
        C::MoveFirstNonWhitespace,
        C::MoveLeft,
        C::MoveLeftOnLine,
        C::MoveLineEnd,
        C::MoveLineEndDown,
        C::MoveLineStart,
        C::MoveLongWordBackward,
        C::MoveLongWordEnd,
        C::MoveLongWordEndForward,
        C::MoveLongWordForward,
        C::MoveLongWordOrEmptyRowBackward,
        C::MoveLongWordOrEmptyRowForward,
        C::MoveRight,
        C::MoveRightOnLine,
        C::MoveUp,
        C::MoveWordBackward,
        C::MoveWordEnd,
        C::MoveWordEndForward,
        C::MoveWordForward,
        C::MoveWordOrEmptyRowBackward,
        C::MoveWordOrEmptyRowForward,
        C::PageDown,
        C::PageUp,
        C::ScrollViewDown,
        C::ScrollViewUp,
        C::SelectAll,
        C::SelectLine,
        C::SelectLineUp,
        C::SelectionRedo,
        C::SelectionUndo,
        C::Yank,
        C::YankLine,
    ];
    let pending_4c2: [C; 0] = [];
    let expected = terminal
        .iter()
        .chain(&shared)
        .chain(&pending_4c2)
        .map(|command| format!("{command:?}"))
        .collect::<BTreeSet<_>>();
    let source = include_str!("../terminal_workflows.rs").replace("\r\n", "\n");
    for source in [source.clone(), source.replace("\n", "\r\n")] {
        let source = source.replace("\r\n", "\n");
        let source = source
            .split_once("pub(super) fn execute_terminal_command_count(")
            .expect("terminal workflow source must contain the counted command dispatcher")
            .1
            .split_once("\n    }\n")
            .expect("terminal command dispatcher must end with an indented closing brace")
            .0;
        let actual = source
            .lines()
            .filter_map(|line| {
                let line = line.trim().strip_prefix("| ").unwrap_or(line.trim());
                line.starts_with("Command::")
                    .then_some(line.split("=>").next().unwrap())
            })
            .flat_map(|pattern| {
                pattern.split("Command::").skip(1).map(|command| {
                    command
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect::<String>()
                })
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(
            actual, expected,
            "audit new terminal meanings before adding dispatch branches"
        );
    }
    for command in shared {
        assert!(
            command
                .descriptor()
                .view_overrides
                .iter()
                .any(|view| view.scope == BindingScope::Terminal),
            "{command:?} needs terminal view prose"
        );
    }
    for command in terminal {
        assert!(command.metadata().name.starts_with("terminal-"));
    }
}

#[test]
fn terminal_yank_line_preserves_review_until_default_y_collapses_it() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"alpha beta\r\ngamma".to_vec(),
    });
    app.terminals
        .get_mut(terminal)
        .unwrap()
        .search_review("beta", false)
        .unwrap();
    app.set_editing_role(Mode::Select);
    let before = app
        .terminals
        .get_mut(terminal)
        .unwrap()
        .review_selection_text();
    app.execute_editor_command(EditorCommand::YankLine).unwrap();
    assert_eq!(app.registers[&'"'].text, "alpha beta\n");
    assert!(app.registers[&'"'].linewise);
    assert_eq!(app.mode, Mode::Select);
    assert_eq!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .review_selection_text(),
        before
    );
    send(&mut app, "Y");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.registers[&'"'].text, "alpha beta\n");
    assert!(
        app.terminals
            .get(terminal)
            .unwrap()
            .review_selection_state()
            .unwrap()
            .1
            .primary()
            .is_empty()
    );
}

#[test]
fn terminal_yank_line_deduplicates_rows_touched_by_disjoint_ranges() {
    let (mut app, terminal) = terminal_app("{}");
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"alpha beta\r\ngamma delta".to_vec(),
    });
    let session = app.terminals.get_mut(terminal).unwrap();
    session.begin_review();
    let generation = session.review_selection_state().unwrap().0;
    let selection = Selection::new(
        vec![Range::point(0), Range::new(6, 13), Range::point(18)],
        1,
    );
    assert!(session.restore_review_selection(generation, selection.clone()));
    assert_eq!(
        session.review_selected_lines_text(),
        "alpha beta\ngamma delta\n"
    );
    assert_eq!(session.review_selection_state().unwrap().1, &selection);
}

#[test]
fn terminal_input_keys_resume_the_child_without_editing_the_hidden_document() {
    for spelling in ["i", "a", "I", "A", "o", "O"] {
        let (mut app, terminal) = terminal_app("{}");
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"review output".to_vec(),
        });
        app.terminals.get_mut(terminal).unwrap().select_all_review();
        app.set_editing_role(Mode::Select);
        let text = app.active_buffer().text().to_string();
        let selection = app.active().selection.clone();
        let generation = app.terminals.get(terminal).unwrap().input_generation();
        send(&mut app, spelling);
        assert!(!app.status_error, "{spelling}: {}", app.status);
        assert_eq!(app.mode, Mode::Insert, "{spelling}");
        assert!(!app.terminals.get(terminal).unwrap().reviewing());
        assert_eq!(
            app.terminals.get(terminal).unwrap().input_generation(),
            generation
        );
        assert_eq!(app.active_buffer().text().to_string(), text);
        assert_eq!(app.active().selection, selection);
    }
}

#[test]
fn document_editing_actions_are_not_terminal_input_aliases() {
    let (mut app, terminal) = terminal_app("{}");
    for command in [
        EditorCommand::Undo,
        EditorCommand::AppendAfter,
        EditorCommand::InsertLineStart,
        EditorCommand::InsertLineEnd,
        EditorCommand::OpenLineAbove,
        EditorCommand::OpenLineBelow,
    ] {
        app.terminals.get_mut(terminal).unwrap().begin_review();
        app.set_editing_role(Mode::Normal);
        let generation = app.terminals.get(terminal).unwrap().input_generation();
        app.execute_editor_command(command).unwrap();
        assert!(app.status_error, "{command:?}: {}", app.status);
        assert_eq!(app.mode, Mode::Normal);
        assert!(app.terminals.get(terminal).unwrap().reviewing());
        assert_eq!(
            app.terminals.get(terminal).unwrap().input_generation(),
            generation
        );
    }
}

#[cfg(unix)]
#[test]
fn terminal_undo_paste_is_separate_from_document_undo_and_preserves_mode() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_terminal(Some("/bin/cat".into()));
    let terminal = app.active_terminal().unwrap();
    assert!(app.terminals.get_mut(terminal).unwrap().send_text("paste"));
    app.set_editing_role(Mode::Normal);
    send(&mut app, "u");
    assert!(!app.status_error, "{}", app.status);
    assert!(app.status.contains("erase 5 pasted characters"));
    assert_eq!(app.mode, Mode::Normal);
    app.execute_editor_command(EditorCommand::TerminalUndoPaste)
        .unwrap();
    assert!(!app.status_error);
    assert!(app.status.contains("nothing Runyte sent"));
    assert!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .send_text("already run\n")
    );
    app.execute_editor_command(EditorCommand::TerminalUndoPaste)
        .unwrap();
    assert!(app.status_error);
    assert!(app.status.contains("already run"));
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn whole_row_yank_handles_trimmed_blank_review_rows() {
    let (mut app, terminal) = terminal_app("{}");
    let session = app.terminals.get_mut(terminal).unwrap();
    session.begin_review();
    session.move_review(crate::terminal::ReviewMotion::HalfPageDown, false);
    assert_eq!(
        session.review_selection_state().unwrap().1.primary().head,
        12
    );
    assert_eq!(session.review_selected_lines_text(), "\n");
}

#[cfg(unix)]
#[test]
fn counted_terminal_undo_consumes_line_gesture_without_restoring_mode() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_terminal(Some("/bin/cat".into()));
    let terminal = app.active_terminal().unwrap();
    assert!(app.terminals.get_mut(terminal).unwrap().send_text("one"));
    app.set_editing_role(Mode::Normal);
    send(&mut app, "x");
    assert_eq!(app.mode, Mode::Select);
    send(&mut app, "2");
    send(&mut app, "u");
    assert_eq!(app.mode, Mode::Select);
    assert!(!app.status_error, "{}", app.status);
    assert!(app.status.contains("nothing Runyte sent"));
    send(&mut app, "x");
    app.execute_editor_command(EditorCommand::TerminalUndoPaste)
        .unwrap();
    assert_eq!(app.mode, Mode::Select);
    assert!(!app.status_error);
}

#[test]
fn terminal_input_refuses_missing_insert_role_before_discarding_review() {
    let config: Config = serde_yaml::from_str(
        "buffer-types:\n  terminal: {normal: terminal-normal, insert: null, replace: null}\nkeys:\n  preset: null\nkey-tables:\n  text-normal: {bind: {F6: open-command-palette}}\n  text-select: {bind: {Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]}}\n  text-insert: {bind: {Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]}}\n  text-replace: {bind: {Esc: [fit-selection-for-normal-mode, { action: mode-enter, arg: normal }]}}\n  terminal-normal: {bind: {p: null, P: null, i: null, a: null, I: null, A: null, o: null, O: null}}\n",
    ).unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let mut app = App::new(config, None).unwrap();
    let terminal = app.terminals.insert_test_session(80, 24);
    app.panes.get_mut(&app.active_pane).unwrap().terminal = Some(terminal);
    app.set_editing_role(Mode::Normal);
    app.terminals.get_mut(terminal).unwrap().select_all_review();
    let before = app
        .terminals
        .get(terminal)
        .unwrap()
        .review_selection_state()
        .map(|(generation, selection)| (generation, selection.clone()));
    app.execute_editor_command(EditorCommand::TerminalEnterInput)
        .unwrap();
    assert!(app.status_error);
    assert_eq!(app.mode, Mode::Normal);
    assert!(app.terminals.get(terminal).unwrap().reviewing());
    assert_eq!(
        app.terminals
            .get(terminal)
            .unwrap()
            .review_selection_state()
            .map(|(generation, selection)| (generation, selection.clone())),
        before
    );
}

#[cfg(unix)]
#[test]
fn terminal_undo_paste_replays_against_only_the_latest_child_input() {
    let mut app = App::new(Config::default(), None).unwrap();
    app.open_terminal(Some("/bin/cat".into()));
    let terminal = app.active_terminal().unwrap();
    app.set_editing_role(Mode::Normal);
    assert!(app.terminals.get_mut(terminal).unwrap().send_text("first"));
    for spelling in ["Space", "m", "m", "u", "Space", "m", "m"] {
        send(&mut app, spelling);
    }
    assert!(app.recording_macro.is_none());
    assert!(app.terminals.get_mut(terminal).unwrap().send_text("second"));
    for spelling in ["Space", "m", "r"] {
        send(&mut app, spelling);
    }
    finish_macro_replay(&mut app);
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(app.mode, Mode::Normal);
    assert!(matches!(
        app.terminals.get_mut(terminal).unwrap().undo_sent_text(),
        SentTextUndo::NothingSent
    ));
}

#[test]
fn terminal_configuration_rejects_document_editing_identities() {
    for name in [
        "undo",
        "enter-insert-mode",
        "append-after",
        "insert-line-start",
        "insert-line-end",
        "open-line-above",
        "open-line-below",
        "enter-replace-mode",
    ] {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables:\n  terminal-normal:\n    bind:\n      F6: {name}\n"
        ))
        .unwrap();
        let result = crate::keymap::configured::compile_configuration(
            &config,
            crate::keymap::default_keymap(),
        );
        assert!(!result.errors.is_empty(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn terminal_undo_refusal_stops_its_program_before_leaving_the_terminal() {
    let config: Config = serde_yaml::from_str(
        "key-tables: {terminal-normal: {bind: {F6: [terminal-undo-paste, terminal-leave]}}}",
    )
    .unwrap();
    let mut app = App::new(config, None).unwrap();
    app.open_terminal(Some("/bin/cat".into()));
    let terminal = app.active_terminal().unwrap();
    assert!(
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .send_text("submitted\n")
    );
    app.set_editing_role(Mode::Normal);
    send(&mut app, "F6");
    assert!(app.status_error);
    assert_eq!(app.active_terminal(), Some(terminal));
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn switching_terminal_sessions_discards_a_temporary_mode() {
    let (mut app, first) = terminal_app("{}");
    let second = app.terminals.insert_test_session(80, 24);
    app.set_editing_role(Mode::Normal);
    send(&mut app, "x");
    assert!(app.line_select.is_some());
    app.show_terminal(second);
    assert_ne!(app.active_terminal(), Some(first));
    assert!(app.line_select.is_none());
}

#[test]
fn supplied_terminal_search_continues_only_after_a_match() {
    for (pattern, found) in [("foo", true), ("absent", false), ("[", false)] {
        let (mut app, terminal) = terminal_app(&format!(
            "key-tables: {{terminal-normal: {{bind: {{F6: [{{action: terminal-search-regex, arg: '{pattern}'}}, toggle-zen]}}}}}}"
        ));
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"foo bar foo".to_vec(),
        });
        app.search.pattern = "document query".into();
        app.set_editing_role(Mode::Normal);
        send(&mut app, "F6");
        assert_eq!(app.mode, Mode::Normal);
        assert_eq!(app.maximized.is_some(), found);
        assert_eq!(app.search.pattern, "document query");
    }
}

#[test]
fn a_typed_terminal_search_runs_the_steps_after_it() {
    let (mut app, terminal) = terminal_app(
        "key-tables: {terminal-normal: {bind: {F6: [terminal-search, yank], F7: [terminal-search-regex, yank], F8: terminal-search}}}",
    );
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"foo bar foo".to_vec(),
    });
    app.search.pattern = "document query".into();
    app.set_editing_role(Mode::Normal);
    for (opener, typed, yanked, message) in [
        ("F6", "BAR", Some("bar"), "yanked"),
        ("F7", "b.r", Some("bar"), "yanked"),
        ("F6", "absent", None, "no terminal review matches"),
        ("F7", "[", None, "invalid terminal search"),
        ("F6", "", None, "terminal search pattern is empty"),
    ] {
        for live in [false, true] {
            let label = format!("{opener} {typed:?} {live}");
            app.registers.clear();
            app.terminals.get_mut(terminal).unwrap().scroll_to_live();
            if !live {
                app.terminals.get_mut(terminal).unwrap().begin_review();
            }
            send(&mut app, opener);
            assert!(app.prompt_continuation.is_some(), "{label}");
            // Neither the program's output nor the buffer behind the terminal
            // belongs to the prompt.
            app.apply_terminal_output(TerminalOutput::Bytes {
                id: terminal,
                bytes: b".".to_vec(),
            });
            let buffer = app.active().buffer;
            app.apply_to_buffer(buffer, &Transaction::insert(0, "x"));
            assert!(app.prompt_continuation.is_some(), "{label}");
            app.handle_input(InputEvent::Text(typed.into())).unwrap();
            send(&mut app, "Enter");
            assert!(app.status.contains(message), "{label}: {}", app.status);
            assert_eq!(
                app.registers
                    .get(&'"')
                    .map(|register| register.text.as_str()),
                yanked,
                "{label}"
            );
            assert_eq!(app.mode, Mode::Normal, "{label}");
            assert!(app.prompt_continuation.is_none(), "{label}");
            assert_eq!(app.search.pattern, "document query");
        }
    }
    send(&mut app, "F8");
    assert!(app.prompt_continuation.is_none());
    send(&mut app, "Esc");
}

#[test]
fn a_terminal_search_prompt_ends_its_binding_when_cancelled_or_overtaken() {
    for change in ["cancel", "review", "left"] {
        let (mut app, terminal) = terminal_app(
            "key-tables: {terminal-normal: {bind: {F6: [terminal-search, toggle-zen]}}}",
        );
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"foo bar foo".to_vec(),
        });
        app.set_editing_role(Mode::Normal);
        app.terminals.get_mut(terminal).unwrap().begin_review();
        send(&mut app, "F6");
        app.handle_input(InputEvent::Text("foo".into())).unwrap();
        match change {
            "review" => app.terminals.get_mut(terminal).unwrap().select_all_review(),
            "left" => app.panes.get_mut(&app.active_pane).unwrap().terminal = None,
            _ => {}
        }
        send(&mut app, if change == "cancel" { "Esc" } else { "Enter" });
        assert!(app.maximized.is_none(), "{change}: {}", app.status);
        assert_eq!(app.status_error, change != "cancel", "{change}");
        assert_eq!(app.mode, Mode::Normal, "{change}");
        assert!(app.prompt_continuation.is_none(), "{change}");
        assert!(app.grammar.program_description().is_none(), "{change}");
    }
}

#[test]
fn step_extension_and_register_overrides_apply_to_terminal_review() {
    let (mut app, terminal) = terminal_app(
        "key-tables: {terminal-normal: {bind: {F6: [{action: move-right, count: 2, extend: true}, {action: yank, register: a}], F7: {action: move-right, extend: false}}}}",
    );
    app.apply_terminal_output(TerminalOutput::Bytes {
        id: terminal,
        bytes: b"abcdef".to_vec(),
    });
    app.set_editing_role(Mode::Normal);
    app.terminals
        .get_mut(terminal)
        .unwrap()
        .search_review("a", false)
        .unwrap();
    send(&mut app, "F6");
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.registers[&'a'].text, "abc");
    send(&mut app, "F7");
    let selection = app
        .terminals
        .get(terminal)
        .unwrap()
        .review_selection_state()
        .unwrap()
        .1;
    assert!(selection.primary().is_empty());
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn conditions_read_terminal_review_instead_of_the_backing_buffer() {
    for (condition, ranges, expected) in [
        ("selection-has-text", vec![Range::point(0)], false),
        ("selection-has-text", vec![Range::new(0, 2)], true),
        (
            "multiple-selections",
            vec![Range::point(0), Range::point(4)],
            true,
        ),
        ("read-only", vec![Range::point(0)], true),
        ("{buffer-type: terminal}", vec![Range::point(0)], true),
    ] {
        let (mut app, terminal) = terminal_app(&format!(
            "key-tables: {{terminal-normal: {{bind: {{F6: {{if: {condition}, then: [yank], else: []}}}}}}}}"
        ));
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"abcdef".to_vec(),
        });
        app.set_editing_role(Mode::Normal);
        let session = app.terminals.get_mut(terminal).unwrap();
        session.begin_review();
        let generation = session.review_selection_state().unwrap().0;
        assert!(session.restore_review_selection(generation, Selection::new(ranges, 0)));
        send(&mut app, "F6");
        assert_eq!(
            app.registers.contains_key(&'"'),
            expected,
            "{condition}: {}",
            app.status
        );
    }
}

#[test]
fn mode_entry_captures_and_focuses_terminal_review_without_editing_hidden_buffer() {
    for temporary in [false, true] {
        let (mut app, terminal) = terminal_app("{}");
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: (0..60)
                .map(|i| format!("line {i}\r\n"))
                .collect::<String>()
                .into_bytes(),
        });
        app.terminals.get_mut(terminal).unwrap().begin_review();
        let generation = app
            .terminals
            .get(terminal)
            .unwrap()
            .review_selection_state()
            .unwrap()
            .0;
        app.terminals
            .get_mut(terminal)
            .unwrap()
            .restore_review_selection(generation, Selection::point(0));
        let before = app.active().selection.clone();
        let text = app.active_buffer().text().to_string();
        let invocation = if temporary {
            CommandInvocation::from_parts(
                crate::command::CommandId::Editor(EditorCommand::ModeEnter),
                crate::command::InvocationParameters::TemporaryMode("select".into()),
                Default::default(),
            )
            .unwrap()
        } else {
            CommandInvocation::mode_entry(Mode::Select)
        };
        app.execute(invocation).unwrap();
        assert_eq!(app.mode, Mode::Select);
        assert!(app.terminals.get(terminal).unwrap().reviewing());
        assert!(app.terminals.get(terminal).unwrap().scroll() > 0);
        assert_eq!(app.active().selection, before);
        assert_eq!(app.active_buffer().text().to_string(), text);
        assert_eq!(app.line_select.is_some(), temporary);
    }
}

#[test]
fn configured_terminal_macro_replays_into_the_live_pty_route() {
    let (mut app, terminal) =
        terminal_app("key-tables: {terminal-insert: {bind: {F6: {macro-keys: 'hello<Enter>'}}}}");
    let before = app.terminals.get(terminal).unwrap().input_generation();
    send(&mut app, "F6");
    finish_macro_replay(&mut app);
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before + 6
    );
    assert_eq!(app.mode, Mode::Insert);
}

#[test]
fn text_boundary_actions_do_not_touch_the_buffer_behind_terminal_review() {
    for command in [
        EditorCommand::MoveLastLine,
        EditorCommand::GotoNextParagraphBoundary,
        EditorCommand::GotoPreviousParagraphBoundary,
    ] {
        for count in [None, std::num::NonZeroUsize::new(2)] {
            let (mut app, _) = terminal_app("");
            seed(&mut app, "first\n\nlast\n");
            app.set_editing_role(Mode::Normal);
            let before = app.active().selection.clone();
            let execution = match count {
                Some(count) => crate::command::CommandExecutionContext::resolved(count, None),
                None => Default::default(),
            };
            app.execute(CommandInvocation::editor(command, execution).unwrap())
                .unwrap();
            assert_eq!(app.active().selection, before, "{command:?}, {count:?}");
        }
    }
}

#[test]
fn shared_exclusive_motion_is_admitted_per_buffer_without_running_a_refused_tail() {
    let source = r#"
key-tables:
  shared:
    bind:
      F6: [{action: move-right, extend: true, exclusive: true}, toggle-zen]
  text-normal: {use-bindings: [shared]}
  terminal-normal: {use-bindings: [shared], after-each: [toggle-zen]}
  media-normal: {use-bindings: [shared]}
"#;
    let config: Config = serde_yaml::from_str(source).unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
    let sequence = crate::keymap::KeySequence::parse("F6").unwrap();
    for scope in [
        BindingScope::Global,
        BindingScope::Terminal,
        BindingScope::Media,
    ] {
        let crate::keymap::Lookup::Exact(binding) =
            compiled.keymap.lookup_in(Mode::Normal, scope, &sequence)
        else {
            panic!("{scope:?}")
        };
        assert_eq!(binding.admitted_in(scope), scope == BindingScope::Global);
    }
    let mut app = App::new(config, None).unwrap();
    seed(&mut app, "abcd\n");
    send(&mut app, "F6");
    assert_eq!(app.active().head(), 1);
    assert!(app.maximized.is_some());
    app.maximized = None;
    let terminal = app.terminals.insert_test_session(80, 24);
    app.active_mut().terminal = Some(terminal);
    app.set_editing_role(Mode::Normal);
    let before = app.active().selection.clone();
    send(&mut app, "F6");
    assert_eq!(app.active().selection, before);
    assert!(app.maximized.is_none());
    assert!(
        app.status.contains("exclusive is unavailable"),
        "{}",
        app.status
    );
}

/// In the directory tree these steps leave the rest of their binding to say
/// what it says without them.
#[test]
fn vim_preset_counts_do_nothing_in_the_directory_tree() {
    for (keys, status) in [
        ("V", ""),
        ("Ctrl-v", ""),
        (
            "z z",
            "center the cursor line in the view does not apply to the directory tree",
        ),
    ] {
        let config: Config = serde_yaml::from_str("keys: {preset: vim}").unwrap();
        let mut app = App::new(config, None).unwrap();
        app.directory_tree.focused = true;
        app.status.clear();
        for key in keys.split(' ') {
            send(&mut app, key);
        }
        assert_eq!(app.status, status, "{keys}");
    }
}

/// The Vim preset's `v`, `V`, `Ctrl-v`, `zz`, `zt` and `zb` have a step that
/// only applies their count.
#[test]
fn vim_preset_counts_work_in_terminal_review() {
    let run = |keys: &str| {
        let config: Config = serde_yaml::from_str("keys: {preset: vim}").unwrap();
        let mut app = App::new(config, None).unwrap();
        let terminal = app.terminals.insert_test_session(80, 24);
        app.panes.get_mut(&app.active_pane).unwrap().terminal = Some(terminal);
        app.apply_terminal_output(TerminalOutput::Bytes {
            id: terminal,
            bytes: b"abcd\r\nefgh\r\nijkl".to_vec(),
        });
        app.mode = Mode::Insert;
        for key in std::iter::once("Ctrl-\\").chain("g g".split(' ')) {
            send(&mut app, key);
        }
        let hidden = app.active().selection.clone();
        for key in keys.split(' ') {
            send(&mut app, key);
        }
        assert!(!app.status_error, "{keys}: {}", app.status);
        assert_eq!(app.active().selection, hidden, "{keys}");
        let mode = app.mode_display_name().to_owned();
        let session = app.terminals.get_mut(terminal).unwrap();
        (mode, session.review_selection_text())
    };
    for (keys, mode, text) in [
        ("v", "VISUAL", "a"),
        ("3 v", "VISUAL", "abc"),
        ("9 v", "VISUAL", "abcd"),
        ("l 2 v", "VISUAL", "bc"),
        ("z z", "NORMAL", "a"),
        ("z t", "NORMAL", "a"),
        ("z b", "NORMAL", "a"),
        ("2 z z", "NORMAL", "e"),
        ("3 z b", "NORMAL", "i"),
        ("v 2 z t", "VISUAL", "abcd\ne"),
    ] {
        assert_eq!(run(keys), (mode.to_owned(), text.to_owned()), "{keys}");
    }
    assert_eq!(run("V").0, "V-LINE");
    assert!(run("2 V").1.contains("abcd\ne"));
    assert!(run("2 V").1.len() < 11);
    run("Ctrl-v");
}

/// While typing, a pending prefix shows the key hints, as in Normal: in text
/// Insert and in a terminal alike, and for a prefix of the person's own.
#[test]
fn a_pending_prefix_shows_the_hints_while_typing() {
    let (mut app, _) = terminal_app("key-tables: {typing: {bind: {F5 a: save}}}");
    for (prefix, terminal) in [("Ctrl-w", true), ("F5", true), ("Ctrl-w", false)] {
        if !terminal {
            app.panes.get_mut(&app.active_pane).unwrap().terminal = None;
        }
        assert_eq!(app.key_hint_mode(), None, "{prefix}");
        let key = KeyStroke::parse(prefix).unwrap();
        assert_eq!(
            app.key_hint_mode_for_key(key),
            Some(Mode::Insert),
            "{prefix}"
        );
        app.handle_key(key).unwrap();
        assert_eq!(app.key_hint_mode(), Some(Mode::Insert), "{prefix}");
        send(&mut app, "F12");
        assert_eq!(app.key_hint_mode(), None, "{prefix}");
    }
}

/// The window key twice sends it to the program, wherever the window key
/// is; a key of your own can send any key; and outside a terminal the action
/// says it needs one.
#[test]
fn terminal_send_key_sends_one_key_to_the_program() {
    // A window key of several keys is sent whole.
    for (source, keys, sent) in [
        ("{}", &["Ctrl-w", "Ctrl-w"][..], 1),
        (
            "keys: {variables: {Window: Ctrl-a}}",
            &["Ctrl-a", "Ctrl-a"],
            1,
        ),
        (
            "keys: {variables: {Window: 'Ctrl-a b'}}",
            &["Ctrl-a", "b", "Ctrl-a", "b"],
            2,
        ),
    ] {
        let (mut app, terminal) = terminal_app(source);
        let before = app.terminals.get(terminal).unwrap().input_generation();
        for key in keys {
            send(&mut app, key);
        }
        assert_eq!(
            app.terminals.get(terminal).unwrap().input_generation(),
            before + sent,
            "{source}: {}",
            app.status
        );
        assert_eq!(app.mode, Mode::Insert);
    }
    let (mut app, terminal) = terminal_app(
        "key-tables: {typing: {bind: {F8: {action: terminal-send-key, arg: Ctrl-x}}}}",
    );
    let before = app.terminals.get(terminal).unwrap().input_generation();
    send(&mut app, "F8");
    assert_eq!(
        app.terminals.get(terminal).unwrap().input_generation(),
        before + 1
    );
    app.panes.get_mut(&app.active_pane).unwrap().terminal = None;
    send(&mut app, "F8");
    assert_eq!(app.status, "terminal-send-key needs a terminal");
}

/// Describing `Ctrl-w Ctrl-w` in a terminal shows the entry as written,
/// without the key it sends filled in, so a copy of it follows a moved
/// window key.
#[test]
fn describing_the_send_key_shows_no_filled_in_arg() {
    let (mut app, _) = terminal_app("keys: {variables: {Window: Ctrl-a}}");
    app.execute_command(crate::command::discovery::DESCRIBE_KEY)
        .unwrap();
    send(&mut app, "Ctrl-a");
    send(&mut app, "Ctrl-a");
    let described = app.described_binding.clone().unwrap_or_default();
    assert!(described.contains("terminal-send-key"), "{described}");
    assert!(!described.contains("arg"), "{described}");
}
