// SPDX-License-Identifier: MPL-2.0

//! The controls that take text through the input router (5e): the
//! prompts, the pickers, the session pickers and the typed confirmations.
//!
//! No built-in table of theirs has a sequence, so these tests give them
//! test-only entries through the checked seam. The plugin picker inherits
//! `picker` and takes no sequences, so it is detached from it here.

use super::*;
use crate::{
    file_picker::{FilePickerEvent, FuzzyMatch, ScanEntry},
    finder::{
        FinderMatch, FinderMatchSource, FinderMode, ResourceFinder, ResourceItem, ResourceKind,
        ResourceTarget,
    },
    keymap::ui::{Action::*, Bindings, Condition, Decl, TableId},
    test_support::TestRuntimeRoot,
};

const COMMAND: &[Decl] = &[
    Decl::new("Ctrl-g Ctrl-h", Some(Backspace)).then(&[Backspace]),
    Decl::new("Ctrl-g Ctrl-c", Some(Cancel)),
    Decl::new("F5", Some(Cancel)).when(Condition::InputEmpty),
];

const PICKER: &[Decl] = &[
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Any-Enter", Some(Accept)),
    Decl::new("Any-Down", Some(Next)),
    Decl::new("Ctrl-g Ctrl-n", Some(Next)).then(&[Next]),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("F7", Some(Next)).then(&[Accept]),
    Decl::new("Ctrl-g Ctrl-s", Some(SplitHorizontal)),
    Decl::new("Ctrl-g Ctrl-c", Some(Cancel)),
    Decl::new("F8", Some(ToggleMode)).then(&[Accept]),
];

const SESSION: &[Decl] = &[
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Ctrl-g Ctrl-c", Some(Cancel)),
];

const TYPED: &[Decl] = &[
    Decl::new("Any-Enter", Some(Accept)),
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Any-Backspace", Some(Backspace)),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
    Decl::new("Ctrl-g Ctrl-h", Some(Backspace)).then(&[Backspace]),
];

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
    let ui = Bindings::with_test_entries(
        &[(TableId::PluginPicker, &[])],
        &[
            (TableId::CommandPrompt, COMMAND),
            (TableId::Picker, PICKER),
            (TableId::SessionPicker, SESSION),
            (TableId::TextConfirmation, TYPED),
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

fn typed(app: &mut App, text: &str) {
    for character in text.chars() {
        app.handle_input(InputEvent::Key(KeyStroke::char(character)))
            .unwrap();
    }
}

/// A picker over five files, ranked and finished.
fn picker(app: &mut App, root: &std::path::Path) {
    let directory = root.join("files");
    fs::create_dir_all(&directory).unwrap();
    for index in 0..5 {
        fs::write(directory.join(format!("{index}.txt")), "kept").unwrap();
    }
    let mut picker = FilePicker::new(
        1,
        directory.clone(),
        crate::file_picker::ScanScope::ignoring(&directory),
    );
    picker.add_paths(
        (0..5)
            .map(|index| ScanEntry::file(directory.join(format!("{index}.txt"))))
            .collect(),
    );
    picker.finish(0, false);
    app.set_picker(picker);
}

fn selected(app: &App) -> usize {
    app.picker.as_ref().unwrap().selected
}

#[test]
fn a_prompt_runs_a_sequence_and_its_steps() {
    let (mut app, _root) = project("control-text-prompt");
    stroke(&mut app, ":");
    typed(&mut app, "abc");
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "Ctrl-h");
    assert_eq!(app.command, "a", "backspace, backspace");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-c");
    assert_eq!(app.mode, Mode::Normal);
}

/// The text rule with a prefix pending: a key that types drops the prefix
/// and is typed, and so is pasted text.
#[test]
fn text_typed_or_pasted_under_a_prefix_drops_it_and_is_typed() {
    let (mut app, _root) = project("control-text-typed-under-prefix");
    stroke(&mut app, ":");
    typed(&mut app, "ab");
    stroke(&mut app, "Ctrl-g");
    typed(&mut app, "x");
    assert_eq!(app.command, "abx");
    assert_eq!(app.pending_control, None);
    stroke(&mut app, "Ctrl-g");
    app.handle_input(InputEvent::Text("yz".into())).unwrap();
    assert_eq!(app.command, "abxyz");
    assert_eq!(app.pending_control, None);
    // The same in a typed confirmation.
    let (mut app, root) = project("control-text-typed-confirmation");
    branch_switch(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    typed(&mut app, "t");
    assert_eq!(app.git_branch_switch.as_ref().unwrap().input, "t");
    assert_eq!(app.pending_control, None);
}

#[test]
fn a_conditional_entry_applies_only_while_the_input_is_empty() {
    let (mut app, _root) = project("control-text-condition");
    stroke(&mut app, ":");
    typed(&mut app, "a");
    stroke(&mut app, "F5");
    assert_eq!(app.mode, Mode::Command, "input-empty does not hold");
    stroke(&mut app, "Backspace");
    stroke(&mut app, "F5");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn validation_keeps_text_out_of_sequences_and_approval_first() {
    const TEXT: &[Decl] = &[Decl::new("Ctrl-g a", Some(MoveEnd))];
    for id in [TableId::CommandPrompt, TableId::TextConfirmation] {
        let error = Bindings::with_test_entries(&[], &[(id, TEXT)], KeyStroke::char(' '))
            .err()
            .unwrap();
        assert!(error.contains("types text here"), "{error}");
    }
    // A prompt's and a typed confirmation's accept approve: never a later
    // step.
    const LATER: &[Decl] = &[Decl::new("F6", Some(MoveEnd)).then(&[Accept])];
    for id in [
        TableId::TextConfirmation,
        TableId::CommandPrompt,
        TableId::ProgramPrompt,
    ] {
        let error = Bindings::with_test_entries(&[], &[(id, LATER)], KeyStroke::char(' '))
            .err()
            .unwrap();
        assert!(error.contains("first step"), "{id:?}: {error}");
    }
}

/// The shared `prompt` table, for the text, path and program prompts. The
/// plugin form and, through `picker`, the plugin picker inherit it and take
/// no sequences, so they are detached here.
const PROMPT: &[Decl] = &[
    Decl::new("Any-Enter", Some(Accept)),
    Decl::new("Any-Esc", Some(Cancel)),
    Decl::new("Any-Backspace", Some(Backspace)),
    Decl::new("Ctrl-g Ctrl-h", Some(Backspace)).then(&[Backspace]),
    Decl::new("Ctrl-g Ctrl-y", Some(Accept)),
];

fn prompts(label: &str) -> (App, TestRuntimeRoot) {
    let (mut app, root) = project(label);
    let ui = Bindings::with_test_entries(
        &[(TableId::PluginForm, &[]), (TableId::PluginPicker, &[])],
        &[(TableId::Prompt, PROMPT)],
        KeyStroke::char(' '),
    )
    .unwrap();
    app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
    (app, root)
}

#[test]
fn the_text_path_and_program_prompts_run_sequences() {
    for kind in [
        PromptKind::Search(SearchMode::Insensitive),
        PromptKind::FinderPath,
        PromptKind::ExternalProgram,
    ] {
        let (mut app, _root) = prompts("control-text-prompts");
        app.open_prompt(kind);
        typed(&mut app, "abc");
        stroke(&mut app, "Ctrl-g");
        assert!(app.live_pending_display().is_some(), "{kind:?}");
        stroke(&mut app, "Ctrl-h");
        assert_eq!(app.command, "a", "{kind:?}: backspace, backspace");
    }
    // An accepting sequence runs the search.
    let (mut app, _root) = prompts("control-text-prompt-accept");
    stroke(&mut app, "/");
    typed(&mut app, "alpha");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    assert_ne!(app.mode, Mode::Command, "the search ran");
}

/// A held key completes no approving sequence, at a prompt as elsewhere;
/// a held single key there is read as in 0.5.
#[test]
fn a_held_key_completes_no_accepting_sequence_at_a_prompt() {
    for kind in [
        PromptKind::ExternalProgram,
        PromptKind::Search(SearchMode::Insensitive),
    ] {
        let (mut app, _root) = prompts("control-text-prompt-held");
        app.open_prompt(kind);
        typed(&mut app, "x");
        stroke(&mut app, "Ctrl-g");
        app.handle_repeated_input(InputEvent::Key(KeyStroke::ctrl('y')))
            .unwrap();
        assert_eq!(app.mode, Mode::Command, "{kind:?}: still open");
        assert_eq!(app.command, "x");
        assert_eq!(app.pending_control, None);
    }
}

/// Text typed under a prefix is typed with no complaint; a control
/// character drops the prefix as text does.
#[test]
fn text_under_a_prefix_reports_nothing_and_a_control_character_drops_it() {
    let (mut app, _root) = project("control-text-no-complaint");
    stroke(&mut app, ":");
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    typed(&mut app, "x");
    assert_eq!(app.command, "x");
    assert!(!app.status.contains("not bound"), "{}", app.status);
    stroke(&mut app, "Ctrl-g");
    app.handle_input(InputEvent::Key(KeyStroke::char('\u{7}')))
        .unwrap();
    assert_eq!(app.pending_control, None);
}

#[test]
fn the_session_directory_and_the_finder_run_sequences() {
    let (mut app, _root) = project("control-text-session-directory");
    app.enable_persistent_session();
    app.open_session_directory_chooser();
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "Ctrl-c");
    assert!(!app.session_directory_chooser_open());
    // The finder reads its keys through the resource picker.
    let (mut app, _root) = project("control-text-finder");
    app.open_project_picker().unwrap();
    assert!(app.finder.is_some());
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "Ctrl-c");
    assert!(app.picker.is_none());
}

#[test]
fn a_picker_runs_steps_on_one_instance() {
    let (mut app, root) = project("control-text-picker");
    picker(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-n");
    assert_eq!(selected(&app), 2, "next, next");
    // Retargeted in place under a prefix, it is another instance.
    stroke(&mut app, "Ctrl-g");
    app.picker.as_mut().unwrap().root = root.join("elsewhere");
    assert_eq!(app.live_pending_display(), None);
    stroke(&mut app, "Ctrl-n");
    assert_eq!(selected(&app), 3, "Ctrl-n alone");
}

/// An answer of the ranker that keeps only `entry` of the five rows.
fn only(app: &App, entry: usize) -> FilePickerEvent {
    let picker = app.picker.as_ref().unwrap();
    let mut positions = vec![None; 5];
    positions[entry] = Some(0);
    FilePickerEvent::Ranked {
        scan_id: picker.scan_id,
        query_revision: picker.query_revision,
        matches: vec![FuzzyMatch {
            entry,
            score: 0,
            positions: Vec::new(),
        }],
        match_positions: positions,
        finder_matches: None,
        finder_revision: None,
        finder_positions: std::collections::HashMap::new(),
        flushed: true,
    }
}

/// The same five rows again.
fn same(app: &App) -> FilePickerEvent {
    let picker = app.picker.as_ref().unwrap();
    FilePickerEvent::Ranked {
        scan_id: picker.scan_id,
        query_revision: picker.query_revision,
        matches: picker.matches.clone(),
        match_positions: (0..5).map(Some).collect(),
        finder_matches: None,
        finder_revision: None,
        finder_positions: std::collections::HashMap::new(),
        flushed: true,
    }
}

/// An answer that pacing holds back: the rows count as published an hour
/// from now, so the pacing window cannot run out during the test.
fn hold(app: &mut App, event: FilePickerEvent) {
    app.picker_rows_published =
        Some(std::time::Instant::now() + std::time::Duration::from_secs(3600));
    app.apply_file_picker_event(event);
    assert!(app.held_rank.is_some(), "held by pacing");
}

/// An answer applied as it arrives.
fn apply(app: &mut App, event: FilePickerEvent) {
    app.picker_rows_published = None;
    app.apply_file_picker_event(event);
    assert!(app.held_rank.is_none());
}

const REFUSED: &str = "the list changed while the keys were typed; choose again";

/// Accept, and the splits, open the row the person saw: a binding of
/// several keys or steps is refused if the rows changed since its first
/// key, including rows the opening step itself would publish.
#[test]
fn a_picker_refuses_to_open_a_row_after_its_rows_changed() {
    // An answer held back while the prefix is pending: `Ctrl-y` alone
    // would publish it and open `3.txt`, a row never shown.
    let (mut app, root) = project("control-text-picker-held");
    picker(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    let event = only(&app, 3);
    hold(&mut app, event);
    stroke(&mut app, "Ctrl-y");
    assert!(app.picker.is_some(), "nothing opened");
    assert_eq!(app.status, REFUSED);
    // An answer applied between the keys.
    let (mut app, root) = project("control-text-picker-applied");
    picker(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    let event = only(&app, 3);
    apply(&mut app, event);
    stroke(&mut app, "Ctrl-y");
    assert!(app.picker.is_some(), "nothing opened");
    assert_eq!(app.status, REFUSED);
    // A split, the same.
    let (mut app, root) = project("control-text-picker-split");
    picker(&mut app, &root);
    let panes = app.panes.len();
    stroke(&mut app, "Ctrl-g");
    let event = only(&app, 3);
    apply(&mut app, event);
    stroke(&mut app, "Ctrl-s");
    assert!(app.picker.is_some() && app.panes.len() == panes, "no split");
    assert_eq!(app.status, REFUSED);
    // Rows a navigation step publishes before the accept.
    let (mut app, root) = project("control-text-picker-during-steps");
    picker(&mut app, &root);
    let event = only(&app, 3);
    hold(&mut app, event);
    stroke(&mut app, "F7");
    assert!(app.picker.is_some(), "nothing opened");
    assert_eq!(app.status, REFUSED);
    // The same rows again refuse nothing.
    let (mut app, root) = project("control-text-picker-same");
    picker(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    let event = same(&app);
    apply(&mut app, event);
    stroke(&mut app, "Ctrl-y");
    assert!(app.picker.is_none(), "opened");
    // A single key is unchanged: Enter publishes the held answer and opens
    // its row, as in 0.5.
    let (mut app, root) = project("control-text-picker-single-key");
    picker(&mut app, &root);
    let event = only(&app, 3);
    hold(&mut app, event);
    stroke(&mut app, "Enter");
    assert!(app.picker.is_none());
    assert!(
        app.active_buffer()
            .path
            .as_ref()
            .is_some_and(|path| path.ends_with("3.txt"))
    );
}

#[test]
fn a_session_picker_runs_a_sequence() {
    let (mut app, root) = project("control-text-session");
    super::control_router::session_inventory(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    assert!(app.live_pending_display().is_some());
    stroke(&mut app, "Ctrl-c");
    assert!(!app.session_inventory_open());
}

fn branch_switch(app: &mut App, root: &std::path::Path) {
    app.git_branch_switch = Some(BranchSwitchConfirmation {
        repository: Repository::new(root),
        action: BranchSwitch::Checkout {
            branch: "topic".into(),
        },
        input: String::new(),
        cursor: 0,
    });
}

/// The typed name is the gate: no sequence accepts without it, and a step
/// types nothing.
#[test]
fn a_typed_confirmation_takes_sequences_but_not_without_the_name() {
    let (mut app, root) = project("control-text-confirmation");
    branch_switch(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    assert!(app.key_accepts_decision(KeyStroke::ctrl('y')));
    stroke(&mut app, "Ctrl-y");
    assert!(app.git_branch_switch.is_some());
    assert_eq!(
        app.status,
        "type the exact branch name before switching branches"
    );
    typed(&mut app, "topix");
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-h");
    assert_eq!(app.git_branch_switch.as_ref().unwrap().input, "top");
    // Retargeted to another branch under a prefix, it is another instance.
    stroke(&mut app, "Ctrl-g");
    app.git_branch_switch.as_mut().unwrap().action = BranchSwitch::Checkout {
        branch: "other".into(),
    };
    assert_eq!(app.live_pending_display(), None);
}

/// The text rule: a key with Meta or Hyper types nothing, as one with
/// Super does not.
#[test]
fn meta_and_hyper_type_nothing() {
    let (mut app, root) = project("control-text-meta");
    stroke(&mut app, ":");
    for modifiers in [Modifiers::META, Modifiers::HYPER, Modifiers::SUPER] {
        app.handle_input(InputEvent::Key(KeyStroke::new(
            KeyCode::Char('x'),
            modifiers,
        )))
        .unwrap();
    }
    typed(&mut app, "y");
    assert_eq!(app.command, "y");
    stroke(&mut app, "Esc");
    picker(&mut app, &root);
    app.handle_input(InputEvent::Key(KeyStroke::new(
        KeyCode::Char('x'),
        Modifiers::META,
    )))
    .unwrap();
    assert_eq!(app.picker.as_ref().unwrap().query, "");
}

/// A finder over `a.txt` and `b.txt`, its file rows ranked against scan 1.
fn finder(app: &mut App, root: &std::path::Path) {
    let directory = root.join("found");
    fs::create_dir_all(&directory).unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt"] {
        fs::write(directory.join(name), name).unwrap();
    }
    let mut picker = FilePicker::new(
        1,
        directory.clone(),
        crate::file_picker::ScanScope::ignoring(&directory),
    );
    picker.add_paths(vec![
        ScanEntry::file(directory.join("a.txt")),
        ScanEntry::file(directory.join("b.txt")),
    ]);
    picker.finish(0, false);
    app.set_picker(picker);
    let mut finder = ResourceFinder::new(FinderMode::Names);
    finder.apply_background_matches(1, file_rows(), &std::collections::HashMap::new());
    app.finder = Some(finder);
}

fn file_rows() -> Vec<FinderMatch> {
    [0, 1]
        .map(|entry| FinderMatch {
            source: FinderMatchSource::File(entry),
            emphasis: Vec::new(),
            detail_emphasis: Vec::new(),
            score: 0,
            type_boost: false,
        })
        .into()
}

/// A content re-scan to scan 2 that has found `c.txt` and `d.txt` so far;
/// the finder's rows still name scan 1's entries.
fn rescan(app: &mut App, root: &std::path::Path) {
    let directory = root.join("found");
    let picker = app.picker.as_mut().unwrap();
    let _ = picker.restart_content_scan(2);
    picker.add_paths(vec![
        ScanEntry::file(directory.join("c.txt")),
        ScanEntry::file(directory.join("d.txt")),
    ]);
}

fn opened(app: &App) -> Option<String> {
    app.picker.is_none().then(|| {
        app.active_buffer()
            .path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    })
}

/// The re-scan's entries `c.txt` and `d.txt` arriving, from a step hook.
/// Once only: the hook runs after every step, the last one included.
fn entries_step(app: &mut App) {
    let Some(picker) = app.picker.as_mut() else {
        return;
    };
    if picker.entries.len() >= 2 {
        return;
    }
    let directory = picker.root.clone();
    picker.add_paths(vec![
        ScanEntry::file(directory.join("c.txt")),
        ScanEntry::file(directory.join("d.txt")),
    ]);
}

/// Those entries and the re-scan's answer with the same entry indices as
/// the rows on screen, which name `c.txt` and `d.txt` now.
fn replaced_step(app: &mut App) {
    entries_step(app);
    let Some(finder) = app.finder.as_mut() else {
        return;
    };
    finder.apply_background_matches(2, file_rows(), &std::collections::HashMap::new());
}

/// A content re-scan to scan 2 that has found nothing yet; the finder's
/// rows still name scan 1's entries.
fn restart(app: &mut App) {
    let _ = app.picker.as_mut().unwrap().restart_content_scan(2);
}

/// The finder resolves its file rows in the scan they were ranked against,
/// which a re-scan leaves behind the picker's: the guard reads them the
/// same way.
#[test]
fn the_finder_guard_reads_file_rows_in_their_own_scan() {
    // A re-scan has started under the rows on screen. Between the steps
    // of `F7` (next, accept) its entries arrive and its answer replaces the
    // rows with the same entry indices: refused. Read through the current
    // scan's entries, the rows would have looked the same.
    let (mut app, root) = project("control-text-finder-replaced");
    finder(&mut app, &root);
    restart(&mut app);
    let shown = app.picker_rows();
    app.after_control_step = Some(replaced_step);
    stroke(&mut app, "F7");
    assert_eq!(opened(&app), None);
    assert_eq!(app.status, REFUSED);
    assert_ne!(app.picker_rows(), shown);
    // Only the new scan's entries arrive: the rows on screen read the same,
    // so the guard refuses nothing and the row shown opens. Read through the
    // current scan, they would have changed.
    let (mut app, root) = project("control-text-finder-unchanged");
    finder(&mut app, &root);
    restart(&mut app);
    app.after_control_step = Some(entries_step);
    stroke(&mut app, "F7");
    assert_eq!(
        opened(&app).as_deref(),
        Some("b.txt"),
        "the row shown, after next: {}",
        app.status
    );
    // A prefix does not outlive a re-scan: the picker's scan is part of the
    // instance.
    let (mut app, root) = project("control-text-finder-prefix");
    finder(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    rescan(&mut app, &root);
    assert_eq!(app.live_pending_display(), None);
    // Without a re-scan the sequence opens the row shown, `a.txt`.
    let (mut app, root) = project("control-text-finder-open");
    finder(&mut app, &root);
    stroke(&mut app, "Ctrl-g");
    stroke(&mut app, "Ctrl-y");
    assert_eq!(opened(&app).as_deref(), Some("a.txt"), "{}", app.status);
}

#[test]
fn the_finder_guard_reads_resource_rows_and_stops_after_a_mode_switch() {
    fn resources(app: &mut App, buffers: [usize; 2]) {
        let finder = app.finder.as_mut().unwrap();
        finder.items = buffers
            .map(|buffer| {
                ResourceItem::new(
                    format!("buffer {buffer}"),
                    "",
                    ResourceTarget::Buffer(buffer),
                    ResourceKind::Buffer,
                    Vec::new(),
                )
            })
            .into();
        finder.matches = [0, 1]
            .map(|index| FinderMatch {
                source: FinderMatchSource::Resource(index),
                emphasis: Vec::new(),
                detail_emphasis: Vec::new(),
                score: 0,
                type_boost: false,
            })
            .into();
    }
    // A resource row that names another buffer under a prefix: refused.
    let (mut app, root) = project("control-text-finder-resource");
    app.open_scratch_buffer();
    finder(&mut app, &root);
    resources(&mut app, [0, 1]);
    stroke(&mut app, "Ctrl-g");
    resources(&mut app, [1, 0]);
    stroke(&mut app, "Ctrl-y");
    assert!(app.picker.is_some(), "nothing opened");
    assert_eq!(app.status, REFUSED);
    // A mode switch before the accept makes another instance: the binding
    // stops there and opens nothing.
    let (mut app, root) = project("control-text-finder-toggle");
    finder(&mut app, &root);
    stroke(&mut app, "F8");
    assert!(app.picker.is_some(), "nothing opened");
    assert_ne!(app.status, REFUSED);
}

/// A menu's choice key after a prefix is read alone when fresh, and by
/// nobody when held, as an option key is.
#[test]
fn a_held_choice_key_after_a_prefix_chooses_nothing() {
    const MENU: &[Decl] = &[
        Decl::new("Any-Esc", Some(Cancel)),
        Decl::new("Any-r", Some(CopyToRegister)),
        Decl::new("Ctrl-g Ctrl-n", Some(Next)).then(&[Next]),
    ];
    for held in [true, false] {
        let (mut app, _root) = project("control-text-choice");
        let ui =
            Bindings::with_test_entries(&[], &[(TableId::PathActions, MENU)], KeyStroke::char(' '))
                .unwrap();
        app.keymap = Arc::new((*app.keymap).clone().with_ui(ui));
        app.set_path_popup(PathPopup {
            path: "example.txt".into(),
        });
        stroke(&mut app, "Tab");
        assert!(app.path_action_menu.is_some());
        stroke(&mut app, "Ctrl-g");
        let r = InputEvent::Key(KeyStroke::char('r'));
        if held {
            app.handle_repeated_input(r).unwrap();
            assert!(app.path_action_menu.is_some(), "nothing chosen");
            assert!(!app.registers.contains_key(&'"'));
        } else {
            app.handle_input(r).unwrap();
            assert_eq!(app.registers.get(&'"').unwrap().text, "example.txt");
        }
        assert_eq!(app.pending_control, None);
    }
}
