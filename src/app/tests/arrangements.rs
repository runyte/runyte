// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    git::{MemoryGitProvider, Repository},
    terminal::{TerminalId, TerminalOutput},
};

fn geometry(height: u16) -> FrameGeometry {
    crate::ui::frame_geometry(ratatui::layout::Rect::new(0, 0, 100, height))
}

fn draw(app: &mut App) -> Vec<usize> {
    let view = app.prepare_view(geometry(40));
    let mut panes = view
        .panes
        .iter()
        .map(|pane| pane.pane_id)
        .collect::<Vec<_>>();
    panes.sort_unstable();
    panes
}

fn app() -> App {
    let mut app = App::new(Config::default(), None).unwrap();
    let repository = Repository::new(app.project_root.clone());
    app.ports
        .replace_git(Box::new(MemoryGitProvider::new(repository.clone())));
    app.git.attach(Some(repository));
    draw(&mut app);
    app
}

fn terminal(app: &mut App) -> TerminalId {
    let id = app.terminals.insert_test_session(80, 24);
    app.show_terminal(id);
    draw(app);
    id
}

fn ctrl_w(app: &mut App, second: char) {
    key(app, KeyCode::Char('w'), Modifiers::CONTROL);
    press(app, second);
}

/// Leaves the terminal running and shown only in the person's own panes.
fn close_terminal_area(app: &mut App, id: TerminalId) {
    let pane = app.find_pane(|pane| pane.terminal == Some(id)).unwrap();
    assert!(app.remove_pane(pane));
    assert!(app.is_parked(app.find_pane(|pane| pane.terminal == Some(id)).unwrap()));
}

fn size(app: &App, id: TerminalId) -> usize {
    app.terminals.get(id).unwrap().columns()
}

/// Every pane is in exactly one arrangement, and each arrangement names only
/// panes that exist.
fn assert_consistent(app: &mut App) {
    let visible = app.arranged_pane_ids();
    let parked = app.parked_pane().map_or_else(Vec::new, |pane| {
        app.in_arrangement_of(pane, |app| {
            assert!(app.arranged_pane_ids().contains(&app.active_pane));
            app.arranged_pane_ids()
        })
    });
    assert!(visible.contains(&app.active_pane));
    let mut arranged = [visible, parked].concat();
    arranged.sort_unstable();
    let mut panes = app.panes.keys().copied().collect::<Vec<_>>();
    panes.sort_unstable();
    assert_eq!(arranged, panes);
}

#[test]
fn a_review_leaves_the_persons_panes_as_they_were() {
    let mut app = app();
    seed(&mut app, "one\ntwo\nthree\n");
    app.split_window(Axis::Horizontal).unwrap();
    app.new_float();
    app.focus_placement(0);
    set_cursor(&mut app, 1, 2);
    app.toggle_maximized(MaximizedView::Zen);
    let before = draw(&mut app);
    let (layout, focus) = (app.layout.clone(), app.active_pane);

    app.execute_command("agent-review").unwrap();
    assert!(app.reviewing());
    let review = draw(&mut app);
    assert!(review.iter().all(|pane| !before.contains(pane)));
    assert!(app.active_buffer().is_read_only());
    assert_eq!(app.maximized_view(app.active_pane), None);
    app.split_window(Axis::Vertical).unwrap();
    assert_consistent(&mut app);
    let review = draw(&mut app);

    app.execute_command("review").unwrap();
    assert!(!app.reviewing());
    assert_eq!(draw(&mut app), before);
    assert_eq!((app.layout.clone(), app.active_pane), (layout, focus));
    assert_eq!(app.maximized_view(focus), Some(MaximizedView::Zen));
    assert_eq!(cursor(&app), Position { row: 1, col: 2 });

    // The review is kept too.
    app.execute_command("review").unwrap();
    assert_eq!(draw(&mut app), review);
    assert_consistent(&mut app);
}

#[test]
fn a_review_needs_a_repository_but_going_back_does_not() {
    let mut app = App::new(Config::default(), None).unwrap();
    draw(&mut app);
    let layout = app.layout.clone();
    app.toggle_agent_review();
    assert!(app.status_error, "{}", app.status);
    assert!(!app.reviewing());
    assert_eq!((app.layout.clone(), app.panes.len()), (layout, 1));

    let mut app = self::app();
    app.toggle_agent_review();
    app.git.attach(None);
    app.execute_command("agent-review").unwrap();
    assert!(!app.reviewing(), "{}", app.status);
}

#[test]
fn the_agents_terminal_comes_along_and_keeps_its_own_pane() {
    let mut app = app();
    let id = terminal(&mut app);
    let pane = app.active_pane;
    assert_eq!(app.mode, Mode::Insert);
    let wide = size(&app, id);
    app.split_window(Axis::Horizontal).unwrap();
    app.focus_placement(pane);
    draw(&mut app);
    assert_eq!(app.active_terminal(), Some(id));
    let narrow = size(&app, id);
    assert!(narrow < wide);

    ctrl_w(&mut app, 'r');
    assert!(app.reviewing());
    // It has its real size before the first frame, not a guessed one.
    let beside_the_changes = size(&app, id);
    assert!(beside_the_changes > narrow && beside_the_changes < wide);
    let shown = draw(&mut app);
    assert_eq!(size(&app, id), beside_the_changes);
    assert_eq!(shown.len(), 2);
    let below = app.find_pane(|pane| pane.terminal == Some(id)).unwrap();
    assert!(shown.contains(&below));
    let (diff, terminal_area) = (app.areas[&app.active_pane], app.areas[&below]);
    assert_eq!(terminal_area.y, diff.y + diff.height);
    assert!(diff.height > terminal_area.height);
    // Typing ends with the terminal it was in.
    assert_eq!((app.active_terminal(), app.mode), (None, Mode::Normal));

    ctrl_w(&mut app, 'r');
    assert_eq!(app.active_pane, pane);
    assert_eq!((app.active_terminal(), app.mode), (Some(id), Mode::Insert));
    draw(&mut app);
    assert_eq!(size(&app, id), narrow);

    // Another terminal takes the same place.
    app.focus_placement(1);
    let other = terminal(&mut app);
    app.toggle_agent_review();
    assert_eq!(app.panes[&below].terminal, Some(other));
    assert_eq!(draw(&mut app).len(), 2);
    assert_consistent(&mut app);
}

#[test]
fn a_document_has_no_terminal_to_bring_and_a_low_screen_no_room() {
    let mut app = app();
    app.toggle_agent_review();
    assert_eq!(draw(&mut app).len(), 1);
    app.toggle_agent_review();

    let id = terminal(&mut app);
    app.prepare_view(geometry(12));
    app.toggle_agent_review();
    assert_eq!(app.prepare_view(geometry(12)).panes.len(), 1);
    assert_eq!(app.panes[&0].terminal, Some(id));
}

#[test]
fn a_terminal_that_ends_leaves_both_arrangements() {
    for in_review in [true, false] {
        for floating in [true, false] {
            let mut app = app();
            if floating {
                app.new_float();
            }
            let id = terminal(&mut app);
            app.toggle_agent_review();
            if !in_review {
                app.toggle_agent_review();
            }
            app.apply_terminal_output_observed(TerminalOutput::Exited { id, code: Some(0) }, true);
            let case = format!("review {in_review}, floating {floating}");
            assert!(
                app.panes.values().all(|pane| pane.terminal.is_none()),
                "{case}"
            );
            assert_consistent(&mut app);
            assert_eq!(app.mode, Mode::Normal, "{case}");
            if !in_review {
                app.toggle_agent_review();
            }
            assert_eq!(draw(&mut app).len(), 1, "the terminal area closed: {case}");
            app.toggle_agent_review();
            draw(&mut app);
            assert_eq!(app.mode, Mode::Normal, "{case}");
            assert_consistent(&mut app);
        }
    }
}

#[test]
fn an_edit_and_a_closed_buffer_reach_the_parked_panes() {
    let mut app = app();
    seed(&mut app, "one\ntwo\n");
    set_cursor(&mut app, 1, 0);
    let buffer = app.active().buffer;
    app.toggle_agent_review();
    app.leave_directory_tree();
    app.switch_buffer(buffer);
    app.active_mut().replace_selection(Selection::point(0));
    press(&mut app, 'i');
    press(&mut app, 'X');
    key(&mut app, KeyCode::Enter, Modifiers::NONE);
    // Typing ends when the panes change.
    app.toggle_agent_review();
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(text(&app), "X\none\ntwo\n");
    assert_eq!(cursor(&app), Position { row: 2, col: 0 });

    app.toggle_agent_review();
    app.close_buffer_discarding(buffer);
    assert!(app.panes.values().all(|pane| pane.buffer != buffer));
    app.toggle_agent_review();
    draw(&mut app);
    assert_consistent(&mut app);
}

#[test]
fn closing_panes_in_a_review_never_touches_the_persons_panes() {
    let mut app = app();
    app.split_window(Axis::Horizontal).unwrap();
    let before = draw(&mut app);
    app.toggle_agent_review();
    app.split_window(Axis::Horizontal).unwrap();
    app.split_window(Axis::Horizontal).unwrap();
    app.only_window();
    assert_eq!(draw(&mut app).len(), 1);
    assert_consistent(&mut app);

    // One pane is one pane, whatever is parked.
    app.toggle_maximized(MaximizedView::Fullscreen);
    assert_eq!(app.maximized_view(app.active_pane), None);
    app.close_pane();
    assert!(app.reviewing());
    assert_eq!(app.arranged_pane_ids().len(), 1);

    // `:q` in it goes back rather than leaving Runyte.
    app.leave_directory_tree();
    app.execute_command("q").unwrap();
    assert!(!app.should_quit);
    assert!(!app.reviewing());
    assert_eq!(draw(&mut app), before);

    // The other way round, the review keeps its pane.
    app.only_window();
    assert_consistent(&mut app);
    app.toggle_agent_review();
    assert_eq!(draw(&mut app).len(), 1);
}

#[test]
fn what_the_person_sees_ignores_the_parked_panes() {
    let mut app = app();
    let id = terminal(&mut app);
    app.toggle_agent_review();
    close_terminal_area(&mut app, id);
    let shown = app
        .open_destination_inventory()
        .into_iter()
        .find(|entry| entry.destination == OpenDestination::Terminal(id))
        .unwrap();
    assert!(!shown.detail.contains("pane"), "{}", shown.detail);

    // Asking for the terminal shows it here, and leaves the parked pane alone.
    app.visit_destination(OpenDestination::Terminal(id), false);
    assert_eq!(app.active_terminal(), Some(id));
    assert!(app.reviewing());
    assert_eq!(app.panes[&0].terminal, Some(id));
    assert_consistent(&mut app);
}

#[test]
fn a_program_waiting_in_a_parked_terminal_gets_its_file_there() {
    let mut app = app();
    let id = terminal(&mut app);
    app.toggle_agent_review();
    close_terminal_area(&mut app, id);
    app.buffers.push(Buffer::scratch());
    let last = app.buffers.len() - 1;
    app.buffers[last].apply(&Transaction::insert(0, "message"));
    app.buffers[last].dirty = false;
    app.syntax.push(None);
    let buffer = app.buffers.len() - 1;
    let shown = draw(&mut app);

    app.begin_parent_wait(id, &[buffer]).unwrap();
    app.set_parent_wait_buffers(HashMap::from([(buffer, 1)]));
    assert_eq!(draw(&mut app), shown);
    assert_eq!(app.mode, Mode::Normal);
    assert_eq!(app.unread_notification_counts().total(), 1);

    app.toggle_agent_review();
    assert_eq!(app.active().buffer, buffer);
    assert_eq!((app.active_terminal(), app.mode), (None, Mode::Normal));
    app.execute_command("q").unwrap();
    assert_eq!((app.active_terminal(), app.mode), (Some(id), Mode::Insert));
    assert_eq!(app.take_parent_wait_actions(), [(buffer, false)]);
    assert_consistent(&mut app);
}

#[test]
fn both_keys_open_the_review_and_a_drag_does_not_survive_it() {
    let mut app = app();
    press(&mut app, ' ');
    press(&mut app, 'a');
    press(&mut app, 'r');
    assert!(app.reviewing());
    ctrl_w(&mut app, 'r');
    assert!(!app.reviewing());

    app.split_window(Axis::Horizontal).unwrap();
    draw(&mut app);
    app.begin_placement_preview(true);
    assert!(app.placement_preview.is_some());
    app.toggle_agent_review();
    assert!(app.placement_preview.is_none());
}

#[test]
fn something_that_happens_in_the_parked_panes_keeps_the_keys_typed_here() {
    let mut app = app();
    let id = terminal(&mut app);
    app.toggle_agent_review();
    close_terminal_area(&mut app, id);
    app.leave_directory_tree();
    let parked = app.find_pane(|pane| pane.terminal == Some(id)).unwrap();
    press(&mut app, ' ');
    press(&mut app, 'a');
    let pending = app.grammar.pending_sequence().clone();
    assert!(!pending.is_empty());
    app.in_arrangement_of(parked, |app| {
        let own = app.active_pane;
        let other = app.duplicate_pane(own);
        app.layout.split(own, other, Axis::Horizontal);
        app.activate_pane(other);
        app.remove_pane(other);
    });
    assert_eq!(app.grammar.pending_sequence().clone(), pending);
    assert_consistent(&mut app);
}
