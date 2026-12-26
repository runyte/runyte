// SPDX-License-Identifier: MPL-2.0

use super::live_diff::{NEW, content, draw, names, open, review, run, with_terminal};
use super::*;
use crate::terminal::{TerminalId, TerminalOutput};

const ASKS: &str = "[feedback] → sending asks which terminal";

fn feedback(app: &App) -> String {
    let buffer = app.buffers.iter().find(|buffer| buffer.is_agent_feedback());
    buffer.map(ToString::to_string).unwrap_or_default()
}

fn title(app: &App) -> String {
    let buffer = app.buffers.iter().find(|buffer| buffer.is_agent_feedback());
    buffer.expect("a feedback buffer").display_name()
}

/// The entry quoted last. No entry of these tests has an empty line.
fn last_entry(app: &App) -> String {
    feedback(app).rsplit("\n\n").next().unwrap().to_owned()
}

/// Selects from the first character of one row into another row.
fn select_rows(app: &mut App, first: usize, last: usize) {
    let buffer = app.active_buffer();
    let end = (buffer.line_to_offset(last) + 1).min(buffer.len_chars());
    let range = Range::new(buffer.line_to_offset(first), end);
    app.active_mut().replace_selection(Selection::single(range));
}

/// A saved file of the workspace in the first pane, without a file on disk.
fn file(app: &mut App, name: &str, text: &str) {
    let root = temporary_directory().join("feedback-workspace");
    app.buffers[0].path = Some(root.join(name));
    app.buffers[0].kind = BufferKind::File;
    app.project_root = root;
    seed(app, text);
    app.buffers[0].mark_saved();
}

/// A running program that keeps what it is sent.
fn terminal(app: &mut App, name: &str, bracketed_paste: bool) -> TerminalId {
    let id = app.terminals.insert_test_session(80, 24);
    app.rename_terminal_id(id, name);
    app.terminals.get_mut(id).unwrap().record_input();
    if bracketed_paste {
        turn_on_bracketed_paste(app, id);
    }
    id
}

fn turn_on_bracketed_paste(app: &mut App, id: TerminalId) {
    app.apply_terminal_output(TerminalOutput::Bytes {
        id,
        bytes: b"\x1b[?2004h".to_vec(),
    });
}

fn received(app: &App, id: TerminalId) -> String {
    String::from_utf8(app.terminals.get(id).unwrap().recorded_input().to_vec()).unwrap()
}

fn recipients(app: &App) -> Vec<TerminalId> {
    let actions = app.list_actions.iter();
    actions
        .map(|action| match action {
            ListAction::FeedbackRecipient(terminal) => *terminal,
            _ => panic!("a list of recipients"),
        })
        .collect()
}

#[test]
fn lines_of_both_sides_are_quoted_below_the_diff() {
    let mut app = review(140);
    open(&mut app, "a.txt", content(NEW));
    run(&mut app, 'c');
    assert!(!app.status_error, "{}", app.status);
    let first = "a.txt:6 (working tree)\n```\nSIX\n```\n";
    assert_eq!(feedback(&app), first);
    // It is where the terminal would be, and the caret is below the quote.
    draw(&mut app, 140, 40);
    assert_eq!(names(&app), ["[1a2b3c4 a.txt]", "[on disk a.txt]", ASKS]);
    assert!(app.active_buffer().is_agent_feedback());
    assert!(!app.active_buffer().is_read_only());
    assert_eq!(app.cursor_position().row, 4);

    let old = app
        .arranged_pane_ids()
        .into_iter()
        .find(|pane| app.buffers[app.panes[pane].buffer].display_name() == "[1a2b3c4 a.txt]");
    app.activate_pane(old.unwrap());
    select_rows(&mut app, 1, 2);
    run(&mut app, 'c');
    assert_eq!(
        feedback(&app),
        format!("{first}\na.txt:2-3 (commit 1a2b3c4)\n```\ntwo\nthree\n```\n")
    );
    assert_eq!(
        app.arranged_pane_ids().len(),
        3,
        "the one buffer is used again"
    );
    assert_eq!(app.cursor_position().row, 10);
    assert_eq!(draw(&mut app, 140, 40).len(), 3, "the diff stays open");

    // A quote is one change.
    press(&mut app, 'u');
    assert_eq!(feedback(&app), first);
}

#[test]
fn rows_of_a_unified_diff_are_quoted_as_the_lines_they_show() {
    let mut app = review(90);
    open(&mut app, "a.txt", content(NEW));
    let diff = app.active_pane;
    assert_eq!(app.active_buffer().line_string(4), "-six");
    let quote = |app: &mut App, first: usize, last: usize| {
        app.activate_pane(diff);
        select_rows(app, first, last);
        run(app, 'c');
        assert!(!app.status_error, "{}", app.status);
        last_entry(app)
    };

    // A deleted line is a line of the old file.
    assert_eq!(
        quote(&mut app, 4, 4),
        "a.txt:6 (commit 1a2b3c4)\n```\nsix\n```\n"
    );
    assert_eq!(
        quote(&mut app, 5, 6),
        "a.txt:6-7 (working tree)\n```\nSIX\nseven\n```\n"
    );
    // Rows of both files are a diff, at the lines of the new one.
    assert_eq!(
        quote(&mut app, 3, 5),
        "a.txt:5-6 (commit 1a2b3c4 → working tree)\n```diff\n five\n-six\n+SIX\n```\n"
    );
    let before = feedback(&app);
    // The header of a hunk is no line of either file.
    quote(&mut app, 0, 0);
    assert_eq!(app.status, "feedback · nothing to quote here");
    assert_eq!(feedback(&app), before);
    assert!(app.active_buffer().is_agent_feedback());
}

#[test]
fn lines_of_a_file_are_quoted_in_a_split_with_a_fence_they_cannot_close() {
    let mut app = App::new(Config::default(), None).unwrap();
    file(
        &mut app,
        "src/lib.rs",
        "fn main() {\n    let fence = \"```\";\n}\n",
    );
    let source = app.active_pane;
    select_rows(&mut app, 0, 1);
    run(&mut app, 'c');
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(
        feedback(&app),
        "src/lib.rs:1-2 (working tree)\n````rust\nfn main() {\n    let fence = \"```\";\n````\n"
    );
    assert_eq!(app.arranged_pane_ids().len(), 2);
    assert_ne!(app.active_pane, source);
    assert!(app.active_buffer().is_agent_feedback());
    assert_eq!(title(&app), ASKS);
    let written = app.buffers.iter().position(Buffer::is_agent_feedback);
    assert!(!app.context_buffer_is_private(written.unwrap()));

    // The row after the last line break is no line, and edits that are not
    // on disk are named. A quote of a file that context readers don't get
    // makes the feedback one they don't get.
    app.activate_pane(source);
    app.mark_context_buffer_private(0);
    app.edit(Transaction::insert(0, "// new\n"));
    let rows = app.active_buffer().last_row();
    select_rows(&mut app, 0, rows);
    run(&mut app, 'c');
    assert!(
        last_entry(&app).starts_with("src/lib.rs:1-4 (unsaved)\n````rust\n// new\nfn main() {\n"),
        "{}",
        last_entry(&app)
    );
    assert_eq!(
        app.arranged_pane_ids().len(),
        2,
        "the buffer is on screen already"
    );
    assert!(app.context_buffer_is_private(written.unwrap()));
    // A caret after the last line break acts on that break, as it does for
    // every other operation, so it quotes the last line.
    app.activate_pane(source);
    let end = app.active_buffer().len_chars();
    app.active_mut().replace_selection(Selection::point(end));
    run(&mut app, 'c');
    assert_eq!(
        last_entry(&app),
        "src/lib.rs:4 (unsaved)\n```rust\n}\n```\n"
    );

    // A caret quotes its line. A file outside the workspace has its way there.
    app.activate_pane(source);
    app.buffers[0].path = Some(temporary_directory().join("notes.txt"));
    app.active_mut().replace_selection(Selection::point(0));
    run(&mut app, 'c');
    assert_eq!(
        last_entry(&app),
        "../notes.txt:1 (unsaved)\n```\n// new\n```\n"
    );
}

#[test]
fn feedback_is_pasted_without_enter_and_one_undo_brings_it_back() {
    let (mut app, id) = with_terminal();
    open(&mut app, "a.txt", content(NEW));
    app.rename_terminal_id(id, "claude");
    app.terminals.get_mut(id).unwrap().record_input();
    let area = app.find_pane(|pane| pane.terminal == Some(id)).unwrap();

    run(&mut app, 'c');
    // The buffer covers the terminal of the review and names it.
    assert_eq!(app.active_pane, area);
    assert_eq!(app.terminal_of_pane(area), None);
    assert_eq!(title(&app), "[feedback] → #1 claude");
    assert_eq!(app.arranged_pane_ids().len(), 3);
    let end = app.active_buffer().len_chars();
    app.edit(Transaction::insert(end, "Check the length.\n"));
    let text = feedback(&app);
    assert_eq!(
        text,
        "a.txt:6 (working tree)\n```\nSIX\n```\nCheck the length.\n"
    );

    // Without bracketed paste every line break would be Enter.
    run(&mut app, 's');
    assert!(
        app.status_error
            && app
                .status
                .contains("#1 claude has not turned on bracketed paste"),
        "{}",
        app.status
    );
    assert_eq!(feedback(&app), text);
    assert_eq!(received(&app, id), "");
    assert_eq!(app.active_pane, area);
    assert!(app.active_buffer().is_agent_feedback());

    turn_on_bracketed_paste(&mut app, id);
    run(&mut app, 's');
    assert!(!app.status_error, "{}", app.status);
    // The paste ends with its closing bracket: nothing presses Enter.
    assert_eq!(
        received(&app, id),
        format!("\x1b[200~{}\x1b[201~", text.trim_end())
    );
    assert_eq!(feedback(&app), "");
    // The terminal is back where it was, ready for the person's Enter.
    assert_eq!(
        (app.active_pane, app.active_terminal(), app.mode),
        (area, Some(id), Mode::Insert)
    );
    assert_eq!(draw(&mut app, 140, 40).len(), 3);

    app.set_editing_role(Mode::Normal);
    app.quote_for_feedback();
    assert_eq!(app.terminal_of_pane(area), None);
    press(&mut app, 'u');
    assert_eq!(feedback(&app), text);
    // Leaving the buffer shows the terminal again and keeps the text.
    type_command(&mut app, "q");
    assert_eq!(app.terminal_of_pane(area), Some(id));
    assert_eq!(feedback(&app), text);
}

#[test]
fn one_line_reaches_a_program_without_bracketed_paste() {
    let mut app = App::new(Config::default(), None).unwrap();
    let id = terminal(&mut app, "shell", false);
    // A buffer without a file has nothing to quote. The key opens the buffer.
    run(&mut app, 'c');
    assert_eq!(app.status, "feedback · nothing to quote here");
    assert!(app.active_buffer().is_agent_feedback());
    run(&mut app, 's');
    assert_eq!(app.status, "there is no feedback to send");

    // An escape character would end a bracketed paste early, so none is sent.
    app.edit(Transaction::insert(0, "Looks right.\u{1b}\n"));
    run(&mut app, 's');
    assert_eq!(recipients(&app), [id]);
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(received(&app, id), "Looks right.");
    assert_eq!(app.active_terminal(), Some(id));
}

#[test]
fn feedback_goes_to_the_shown_terminal_else_the_last_recipient_else_asks() {
    let mut app = review(140);
    app.toggle_agent_review();
    file(&mut app, "notes.txt", "one\ntwo\n");
    let source = app.active_pane;
    let claude = terminal(&mut app, "claude", true);
    let codex = terminal(&mut app, "codex", true);
    // The one used last is offered first.
    for id in [claude, codex] {
        app.show_terminal(id);
        app.activate_pane(source);
    }
    app.leave_terminal();
    let quote = |app: &mut App| {
        app.activate_pane(source);
        app.active_mut().replace_selection(Selection::point(0));
        run(app, 'c');
    };

    quote(&mut app);
    assert_eq!(title(&app), ASKS);
    run(&mut app, 's');
    assert_eq!(
        app.list.as_ref().map(|list| list.title.as_str()),
        Some("send feedback to")
    );
    assert_eq!(recipients(&app), [codex, claude]);
    assert_eq!(received(&app, codex), "", "asking sends nothing");
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    assert!(!app.status_error, "{}", app.status);
    let entry = "\x1b[200~notes.txt:1 (working tree)\n```\none\n```\x1b[201~";
    assert_eq!(received(&app, codex), entry);
    assert_eq!(app.active_terminal(), Some(codex));
    assert_eq!(title(&app), "[feedback] → #2 codex");

    // The same one receives the next feedback without a question.
    app.set_editing_role(Mode::Normal);
    quote(&mut app);
    run(&mut app, 's');
    assert!(app.list.is_none());
    assert_eq!(received(&app, codex), format!("{entry}{entry}"));
    assert_eq!(received(&app, claude), "");

    // A review opened from a document shows the terminal feedback went to.
    app.set_editing_role(Mode::Normal);
    app.activate_pane(source);
    app.toggle_agent_review();
    let shown = |app: &App| app.arranged_panes().find_map(|(_, pane)| pane.terminal);
    assert_eq!(shown(&app), Some(codex));
    app.toggle_agent_review();

    // The terminal the review shows comes first.
    app.activate_pane(source);
    app.show_terminal(claude);
    app.toggle_agent_review();
    assert_eq!(shown(&app), Some(claude));
    draw(&mut app, 140, 40);
    assert_eq!(title(&app), "[feedback] → #1 claude");
    app.toggle_agent_review();
    app.leave_terminal();
    quote(&mut app);
    assert_eq!(title(&app), "[feedback] → #2 codex");
    app.toggle_agent_review();
    app.send_feedback();
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(received(&app, claude), entry);
    assert_eq!(app.active_terminal(), Some(claude));
}

#[test]
fn a_recipient_whose_program_ended_is_forgotten() {
    let mut app = review(140);
    app.toggle_agent_review();
    file(&mut app, "notes.txt", "one\ntwo\n");
    let source = app.active_pane;
    let id = terminal(&mut app, "claude", true);
    let quote = |app: &mut App| {
        app.activate_pane(source);
        app.active_mut().replace_selection(Selection::point(0));
        run(app, 'c');
    };
    quote(&mut app);
    app.send_feedback_to(id);
    assert!(!app.status_error, "{}", app.status);
    assert_eq!(title(&app), "[feedback] → #1 claude");

    app.apply_terminal_output_observed(TerminalOutput::Exited { id, code: Some(0) }, true);
    draw(&mut app, 140, 40);
    assert_eq!(title(&app), ASKS);

    // Nothing runs that could be asked for, and the text stays.
    quote(&mut app);
    let text = feedback(&app);
    run(&mut app, 's');
    assert!(app.list.is_none());
    assert!(
        app.status.starts_with("no running terminals"),
        "{}",
        app.status
    );
    app.send_feedback_to(id);
    assert!(app.status_error, "{}", app.status);
    assert_eq!(feedback(&app), text);

    // A review opened from a document has no terminal to show.
    app.activate_pane(source);
    app.toggle_agent_review();
    assert!(
        app.arranged_panes()
            .all(|(_, pane)| pane.terminal.is_none())
    );
    assert_eq!(app.arranged_pane_ids().len(), 1);
}
