// SPDX-License-Identifier: MPL-2.0

//! Which control reads a key, recorded for every control the input router
//! orders, alone and stacked, over a grid of keys.
//!
//! Each row is one state, one key and what came of it. Before the key: what
//! the approval gates say of it (`key_accepts_decision`,
//! `input_requires_presented_approval`) and which confirmation reads keys.
//! After it, pressed and, from a fresh copy of the state, repeated by the
//! system: the controls open, the mode, the prompt or picker line, the list
//! filter and row, the selected item of menus and confirmations, the message
//! line and the text of the buffer.
//!
//! The record is made on Linux. On macOS each line names the command
//! modifier `Super-`, as Linux does; no key of the grid has a binding only
//! macOS has (`Super-c`, `Super-v`), so nothing else differs. Not on
//! Windows: temporary paths and line endings differ there.
//!
//! Not recorded: a merge review other than one that inspects conflict sides,
//! because every other plan needs a live Git repository whose commit
//! identities change from run to run; and the session directory chooser
//! with a filter typed, whose rows are whatever directories the machine
//! has. The record was made before the
//! control dispatch order became one description
//! (`src/app/control_input.rs`); it must stay as it is through any change
//! that only reorganises that order. If a change is meant to alter what a
//! key does, regenerate it with
//!
//! ```text
//! RUNYTE_CONTROL_ROUTER_DUMP=tests/fixtures cargo test --lib control_router
//! ```
//!
//! and review the diff: every changed row is a key that does something else.

use super::*;
use crate::{
    app::git_merge_review::MergeReview,
    app::git_merges::ReviewPlan,
    buffer::{ProviderDocument, ProviderIdentity},
    git::{BranchDeletionPlan, DeletionAuthorization, Repository, StashMutation},
    plugin::{application::CapturedContext, interaction::Field},
    test_support::TestRuntimeRoot,
};

const VARIABLE: &str = "RUNYTE_CONTROL_ROUTER_DUMP";
const NAME: &str = "control-router.txt";

const KEYS: &[&str] = &[
    "Esc",
    "Enter",
    "Shift-Enter",
    "Tab",
    "BackTab",
    "Space",
    "j",
    "k",
    "x",
    "y",
    "P",
    "1",
    "Ctrl-c",
    "Ctrl-n",
    "Down",
    "Up",
    "Backspace",
    "F8",
    "Alt-x",
    "Super-x",
];

type Open = fn(&mut App, &std::path::Path);

fn project(label: &str) -> (App, TestRuntimeRoot) {
    let root = TestRuntimeRoot::new(label).unwrap();
    let mut app = App::new_in_isolated_project(
        &*root,
        HostPorts::isolated(Box::new(MemoryClipboard(Arc::new(Mutex::new(
            String::new(),
        ))))),
    )
    .unwrap();
    app.programs = crate::external_open::ProgramCache::load(Some(root.join("programs")));
    seed(&mut app, "alpha beta\ngamma delta\n");
    (app, root)
}

fn stroke(app: &mut App, spelling: &str) {
    app.handle_input(InputEvent::Key(KeyStroke::parse(spelling).unwrap()))
        .unwrap();
}

fn hover(app: &mut App, _: &std::path::Path) {
    app.hover = Some(HoverState {
        lines: (0..40).map(|row| format!("documentation {row}")).collect(),
    });
}

fn completion(app: &mut App, _: &std::path::Path) {
    app.set_editing_role(Mode::Insert);
    app.completion = Some(CompletionState {
        items: vec![crate::lsp::Completion {
            label: "alphabet".into(),
            filter_text: None,
            sort_text: None,
            detail: String::new(),
            kind: "word",
            insert: "alphabet".into(),
            edit: None,
            additional: Vec::new(),
        }],
        selected: 0,
        buffer: app.active().buffer,
        anchor: 0,
        filter: "al".into(),
        source: CompletionSource::Word,
        explicit_session: None,
    });
}

fn buffer_discard(app: &mut App, _: &std::path::Path) {
    app.buffer_discard_confirmation = Some(app.active().buffer);
}

fn git_discard(app: &mut App, root: &std::path::Path) {
    app.git_discard_confirmation = Some(GitDiscardConfirmation {
        paths: vec![root.join("tracked.txt")],
        skipped_untracked: 0,
    });
}

fn pull_rebase(app: &mut App, _: &std::path::Path) {
    app.git_pull_rebase = Some(PullRebaseConfirmation {
        branch: "topic".into(),
        upstream: "origin/topic".into(),
        ahead: 1,
        behind: 1,
    });
}

pub(super) fn stash(app: &mut App, _: &std::path::Path) {
    app.git_stash_confirmation = Some(GitStashConfirmation {
        repository: Repository::new("/example"),
        mutation: StashMutation::Drop {
            oid: "a".repeat(40),
        },
        message: "Drop selected stash?".into(),
    });
}

pub(super) fn directory_reload(app: &mut App, root: &std::path::Path) {
    app.directory_reload_confirmation = Some(DirectoryReloadConfirmation {
        buffer: app.active().buffer,
        destination: Some(root.join("child")),
        focus_entry: None,
    });
}

pub(super) fn path_popup(app: &mut App, _: &std::path::Path) {
    app.path_popup = Some(PathPopup {
        path: "example.txt".into(),
    });
}

fn buffer_list(app: &mut App, _: &std::path::Path) {
    app.open_buffer_picker();
}

fn file_picker(app: &mut App, _: &std::path::Path) {
    app.open_project_picker().unwrap();
}

fn command_prompt(app: &mut App, _: &std::path::Path) {
    stroke(app, ":");
}

fn search_prompt(app: &mut App, _: &std::path::Path) {
    stroke(app, "/");
}

/// The terminal list over one terminal record; no program is started.
fn terminal_list(app: &mut App, _: &std::path::Path) {
    app.terminals.insert_test_session(80, 24);
    app.open_terminal_list();
}

/// A report list: rows to read, no filter.
fn report_list(app: &mut App, _: &std::path::Path) {
    let mut picker = ListPicker::new(
        "Report",
        (0..12)
            .map(|index| PickerItem::new(format!("row {index}"), "", index))
            .collect(),
    );
    picker.purpose = crate::picker::ListPurpose::Report;
    app.list = Some(picker);
}

/// Types `a` into whatever reads text.
fn typed(app: &mut App, _: &std::path::Path) {
    stroke(app, "a");
}

fn path_prompt(app: &mut App, _: &std::path::Path) {
    app.open_prompt(PromptKind::FinderPath);
}

fn program_prompt(app: &mut App, _: &std::path::Path) {
    app.open_prompt(PromptKind::ExternalProgram);
}

fn directory_picker(app: &mut App, _: &std::path::Path) {
    app.open_directory_picker().unwrap();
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

fn worktree_removal(app: &mut App, root: &std::path::Path, authorization: DeletionAuthorization) {
    app.git_worktree_removal = Some(WorktreeRemovalConfirmation {
        plan: crate::git::WorktreeRemovalPlan {
            path: root.join("linked"),
            head: Some("a".repeat(40)),
            branch: Some("topic".into()),
            upstream: None,
            detached_retained: false,
            required_authorization: authorization,
        },
        session: None,
        #[cfg(windows)]
        reviewed_live: None,
        input: String::new(),
        cursor: 0,
    });
}

fn worktree_removal_untyped(app: &mut App, root: &std::path::Path) {
    worktree_removal(app, root, DeletionAuthorization::Enter);
}

fn worktree_removal_typed(app: &mut App, root: &std::path::Path) {
    worktree_removal(app, root, DeletionAuthorization::Typed);
}

fn jump(app: &mut App, _: &std::path::Path) {
    stroke(app, "g");
    stroke(app, "w");
}

fn split(app: &mut App) {
    app.split(Axis::Horizontal, None).unwrap();
    split_geometry(app);
}

fn split_geometry(app: &mut App) {
    let rect = |y, height| Rect {
        x: 0,
        y,
        width: 80,
        height,
    };
    app.prepare_view(FrameGeometry {
        screen: rect(0, 24),
        editor: rect(0, 22),
        status: rect(22, 1),
        message: rect(23, 1),
    });
}

fn resize(app: &mut App, _: &std::path::Path) {
    split(app);
    app.begin_resize();
}

fn placement(app: &mut App, _: &std::path::Path) {
    split(app);
    app.begin_placement_preview(true);
}

fn merge(app: &mut App, _: &std::path::Path) {
    split(app);
    app.begin_merge();
    assert!(app.pane_resize.is_some());
}

/// A floating pane over two docked ones.
fn float(app: &mut App) {
    split(app);
    split(app);
    app.float_active_pane();
    split_geometry(app);
    assert!(app.is_floating(app.active_pane));
}

fn float_resize(app: &mut App, _: &std::path::Path) {
    float(app);
    app.begin_resize();
    assert!(app.placement_preview.is_some());
}

fn float_move(app: &mut App, _: &std::path::Path) {
    float(app);
    app.begin_placement_preview(true);
    assert!(app.placement_preview.is_some());
}

fn program_menu(app: &mut App, _: &std::path::Path) {
    app.program_action_menu = Some(ProgramActionMenu {
        choice: ProgramChoice {
            program: "viewer".into(),
            system: false,
            remembered: true,
            is_default: false,
        },
        actions: vec![ProgramAction::Delete, ProgramAction::SetDefault],
        selected: 0,
    });
}

pub(super) fn context_menu_open(app: &mut App, _: &std::path::Path) {
    let actions = app
        .keymap
        .context_actions(crate::keymap::BindingScope::GitBranches)
        .take(3)
        .cloned()
        .collect::<Vec<_>>();
    assert!(!actions.is_empty());
    app.context_action_menu = Some(ContextActionMenu {
        actions,
        selected: 0,
    });
}

fn describe(app: &mut App, _: &std::path::Path) {
    app.start_describe_key();
}

fn context_menu(app: &mut App, _: &std::path::Path) {
    stroke(app, "Tab");
}

pub(super) struct Trash;

impl crate::fs_plan::TrashBackend for Trash {
    fn delete(&self, _: &std::path::Path) -> Result<()> {
        Ok(())
    }
}

pub(super) fn filesystem(app: &mut App, root: &std::path::Path) {
    let files = root.join("files");
    fs::create_dir_all(&files).unwrap();
    fs::write(files.join("file.txt"), "kept").unwrap();
    app.set_trash_backend(Box::new(Trash));
    app.fs_confirmation = Some(FsConfirmation {
        origin: FsConfirmationOrigin::Explorer {
            buffer: app.active().buffer,
        },
        plan: FsPlan::build(
            files.clone(),
            crate::fs_plan::DirectorySnapshot::read(&files).unwrap(),
            vec![],
        )
        .unwrap(),
        selected: 0,
    });
}

pub(super) fn tree_delete(app: &mut App, root: &std::path::Path) {
    let file = root.join("file.txt");
    fs::write(&file, "kept").unwrap();
    app.set_trash_backend(Box::new(Trash));
    app.open_file(file).unwrap();
    for key in ["Space", "d", "d", "d"] {
        stroke(app, key);
    }
    assert!(app.directory_tree_delete.is_some());
}

pub(super) fn tree_destination(app: &mut App, root: &std::path::Path) {
    let path = root.join("captured.txt");
    fs::write(&path, "captured file").unwrap();
    let first = app.active_pane;
    split(app);
    let second = app.active_pane;
    app.directory_tree_destination = Some(super::super::directory_tree::TreeDestination {
        path,
        panes: vec![second, first],
        digits: String::new(),
        split: None,
    });
}

fn branch_deletion(app: &mut App, authorization: DeletionAuthorization) {
    app.git_branch_deletion = Some(BranchDeletionConfirmation {
        plan: BranchDeletionPlan {
            branch: "topic".into(),
            tip: "a".repeat(40),
            upstream: None,
            retaining_branches: vec!["main".into()],
            required_authorization: authorization,
        },
        cascade: None,
        input: String::new(),
        cursor: 0,
    });
}

fn branch_deletion_untyped(app: &mut App, _: &std::path::Path) {
    branch_deletion(app, DeletionAuthorization::Enter);
}

fn branch_deletion_typed(app: &mut App, _: &std::path::Path) {
    branch_deletion(app, DeletionAuthorization::Typed);
}

pub(super) fn list_close_filtered(app: &mut App, _: &std::path::Path) {
    app.open_buffer_picker();
    stroke(app, "Delete");
    assert!(app.list_close.is_some());
    app.list.as_mut().unwrap().filter = "a".into();
}

fn session_directory(app: &mut App, _: &std::path::Path) {
    app.enable_persistent_session();
    app.open_session_directory_chooser();
    assert!(app.session_directory_chooser_open());
}

pub(super) fn session_inventory(app: &mut App, root: &std::path::Path) {
    session_manager(app, root, false);
    app.open_session_inventory();
    assert!(app.session_inventory_open());
}

/// The session manager's list, over one session.
fn session_manager(app: &mut App, root: &std::path::Path, running: bool) {
    app.enable_persistent_session();
    let path = root.to_path_buf();
    app.workspace_rows = vec![WorkspaceRow {
        publication_key: None,
        unread_terminals: None,
        terminal_bell: None,
        id: crate::workspace::workspace_id(&path),
        name: None,
        number: Some(1),
        last_active_unix_seconds: None,
        project_root: path,
        running,
        incompatible_protocol: None,
        unsaved_buffers: None,
        open_buffers: None,
        pending_wait_requests: None,
        plugin_jobs: None,
        activity_leases: None,
        activities: Vec::new(),
        live_terminals: None,
        terminal_sessions: None,
        terminal_line_activity_unix_seconds: None,
        interactive_attached: Some(false),
        git: None,
        attachment: None,
        missing_directory: false,
    }];
    let mut picker = ListPicker::new("Sessions · loading…", Vec::new());
    picker.primary_action = Some("attach".to_owned());
    app.list = Some(picker);
    app.rebuild_workspace_picker();
}

/// The session menu over a running session, at force close.
pub(super) fn session_actions(app: &mut App, root: &std::path::Path) {
    session_manager(app, root, true);
    app.open_session_actions();
    let menu = app.session_action_menu.as_mut().unwrap();
    menu.selected = menu
        .actions
        .iter()
        .position(|action| *action == SessionAction::ForceClose)
        .unwrap();
}

fn session_actions_armed(app: &mut App, root: &std::path::Path) {
    session_actions(app, root);
    app.session_action_menu.as_mut().unwrap().force_armed = true;
}

/// The terminal menu over the terminal list, at force kill of a running
/// terminal.
fn terminal_actions(app: &mut App, _: &std::path::Path) {
    app.config.editor.auto_close_terminal = false;
    app.open_terminal(Some(terminal_fixture_command()));
    let id = app.active_terminal().unwrap();
    app.open_terminal_list();
    app.open_terminal_actions_for(id);
    let menu = app.terminal_action_menu.as_mut().unwrap();
    menu.selected = menu
        .actions
        .iter()
        .position(|action| *action == TerminalAction::ForceKill)
        .unwrap();
}

fn terminal_actions_armed(app: &mut App, root: &std::path::Path) {
    terminal_actions(app, root);
    app.terminal_action_menu.as_mut().unwrap().close_armed = true;
}

pub(super) fn buffer_actions(app: &mut App, _: &std::path::Path) {
    app.open_buffer_picker();
    stroke(app, "Tab");
    let menu = app.buffer_action_menu.as_mut().expect("buffer menu");
    assert!(menu.actions.len() > 1);
    menu.selected = 1;
}

fn path_actions(app: &mut App, root: &std::path::Path) {
    path_popup(app, root);
    stroke(app, "Tab");
    app.path_action_menu.as_mut().expect("path menu").selected = 1;
}

fn second_item(app: &mut App, _: &std::path::Path) {
    if let Some(menu) = app.context_action_menu.as_mut() {
        menu.selected = 1;
    }
    if let Some(menu) = app.program_action_menu.as_mut() {
        menu.selected = 1;
    }
}

fn merge_review(app: &mut App, focused: bool) {
    let mut review = MergeReview::new(ReviewPlan::Sides, false);
    review.requires_ack = focused;
    app.merge_ui.review = Some(review);
}

fn merge_review_rows(app: &mut App, _: &std::path::Path) {
    merge_review(app, false);
}

fn merge_review_input(app: &mut App, _: &std::path::Path) {
    merge_review(app, true);
}

pub(super) fn provider_document(app: &mut App) -> usize {
    app.note_plugin_frontend(true);
    app.install_provider_document(
        Buffer::provider_document(
            ProviderDocument {
                identity: ProviderIdentity {
                    configured_plugin: "remote".into(),
                    provider: "files".into(),
                    key: "notes".into(),
                },
                label: "Notes".into(),
                syntax_hint: None,
                version: "v1".into(),
                generation: "g1".into(),
                available: true,
                baseline_epoch: 0,
                uncertain: None,
            },
            "original\n".into(),
        ),
        true,
    )
}

pub(super) fn provider_reload(app: &mut App, _: &std::path::Path) {
    let buffer = provider_document(app);
    app.apply_to_buffer(buffer, &Transaction::insert(0, "local "));
    app.execute_command("reload").unwrap();
    let intent = app.take_provider_reload_intents().pop_front().unwrap();
    app.show_provider_reload("j:reload".into(), intent, "Notes".into())
        .unwrap();
    assert!(app.plugins.provider_reload.is_some());
}

pub(super) fn provider_overwrite(app: &mut App, _: &std::path::Path) {
    provider_document(app);
    app.execute_command("write").unwrap();
    let intent = app.take_provider_save_intents().pop_front().unwrap();
    app.show_provider_overwrite(
        "j:test:1".into(),
        intent.buffer,
        intent.expected_revision,
        intent.context.clone(),
        "Notes".into(),
        false,
    )
    .unwrap();
    assert!(app.plugins.provider_overwrite.is_some());
}

pub(super) fn plugin_confirmation(app: &mut App, _: &std::path::Path) {
    plugin_surface(
        app,
        vec![Field::text("choice", "choice".into())],
        true,
        None,
    );
}

/// A plugin surface over the active pane, as `begin` opens one.
pub(super) fn plugin_surface(
    app: &mut App,
    fields: Vec<Field>,
    confirmation: bool,
    picker: Option<ListPicker>,
) {
    app.note_plugin_frontend(true);
    app.plugins.input = Some(crate::app::plugin_interaction::Surface {
        owner: 7,
        handle: "u:test".into(),
        context: CapturedContext {
            foreground_allowed: true,
            native_handoff_allowed: true,
            action: None,
            pane: app.active_pane,
            buffer: app.active().buffer,
            terminal: None,
            attachment: app.plugins.attachment_generation,
            foreground: app.plugins.foreground_generation,
        },
        title: "Account".into(),
        values: fields.iter().map(Field::initial).collect(),
        fields,
        selected: 0,
        completion_selected: 0,
        cursor: 0,
        error: None,
        picker,
        confirmation,
        validation: Default::default(),
    });
}

pub(super) fn plugin_form(app: &mut App, _: &std::path::Path) {
    plugin_surface(
        app,
        vec![
            Field::text("name", "Name".into()),
            Field::text("note", "Note".into()),
        ],
        false,
        None,
    );
}

fn plugin_choice(app: &mut App, _: &std::path::Path) {
    let choice = Field {
        kind: crate::plugin::interaction::Kind::Boolean,
        ..Field::text("flag", "Flag".into())
    };
    plugin_surface(app, vec![choice], false, None);
}

pub(super) fn plugin_picker(app: &mut App, _: &std::path::Path) {
    let items = ["alpha", "beta", "gamma"]
        .into_iter()
        .enumerate()
        .map(|(index, label)| crate::picker::PickerItem::new(label, "", index))
        .collect();
    let mut picker = ListPicker::new("Pick", items);
    picker.selected = 1;
    plugin_surface(
        app,
        vec![Field::text("item", "Item".into())],
        false,
        Some(picker),
    );
}

/// A form whose second field completes local paths, with a prefix typed
/// that two entries of the project root share: path completion is layered
/// over the form (`plugin-path-completion`).
pub(super) fn plugin_path_completion(app: &mut App, root: &std::path::Path) {
    std::fs::write(root.join("zeta-one"), "fixture").unwrap();
    std::fs::write(root.join("zeta-two"), "fixture").unwrap();
    app.project_root = root.to_owned();
    let mut path = Field::text("path", "Path".into());
    path.completion = Some(crate::plugin::interaction::Completion::LocalPath);
    plugin_surface(
        app,
        vec![path, Field::text("note", "Note".into())],
        false,
        None,
    );
    app.handle_input(InputEvent::Text("zeta".into())).unwrap();
    assert_eq!(app.plugin_path_hints().len(), 2);
}

/// The plugin picker with a filter typed.
fn plugin_picker_filtered(app: &mut App, root: &std::path::Path) {
    plugin_picker(app, root);
    app.handle_input(InputEvent::Text("a".into())).unwrap();
}

/// The reload's choice moved off its default.
fn provider_reload_first(app: &mut App, root: &std::path::Path) {
    provider_reload(app, root);
    app.plugins.provider_reload.as_mut().unwrap().selected = 0;
}

/// The overwrite's document changed under it, and the host has put a plugin
/// confirmation in its place: the next key is the stale surface's, and goes
/// nowhere.
fn provider_overwrite_replaced(app: &mut App, root: &std::path::Path) {
    provider_overwrite(app, root);
    let buffer = app.active().buffer;
    app.apply_to_buffer(buffer, &Transaction::insert(0, "later "));
    plugin_confirmation(app, root);
}

fn context_review(app: &mut App, _: &std::path::Path) {
    app.context_ui.surface = Some(crate::app::context_access::Surface::new(
        crate::app::context_access::Grant {
            identity: "agent".into(),
            permissions: std::collections::BTreeSet::new(),
            remember: false,
        },
        "MCP permissions".into(),
        vec![],
        app.plugins.attachment_generation,
    ));
}

/// The states, each a list of openers applied in order: later ones stack
/// over earlier ones.
fn states() -> Vec<(&'static str, Vec<Open>)> {
    vec![
        ("editor", vec![]),
        ("hover", vec![hover]),
        ("completion", vec![completion]),
        ("completion+hover", vec![completion, hover]),
        ("jump", vec![jump]),
        ("jump+hover", vec![hover, jump]),
        ("command-prompt", vec![command_prompt]),
        ("search-prompt", vec![search_prompt]),
        ("file-picker", vec![file_picker]),
        ("buffer-list", vec![buffer_list]),
        ("buffer-list+tab", vec![buffer_list, context_menu]),
        (
            "buffer-list+filter",
            vec![buffer_list, |app, _| stroke(app, "a")],
        ),
        (
            "buffer-list+close",
            vec![buffer_list, |app, _| stroke(app, "Delete")],
        ),
        ("tab", vec![context_menu]),
        ("context-menu", vec![context_menu_open]),
        ("program-menu", vec![program_menu]),
        (
            "program-menu+buffer-discard",
            vec![program_menu, buffer_discard],
        ),
        ("path-popup+program-menu", vec![path_popup, program_menu]),
        (
            "context-menu+path-popup",
            vec![path_popup, context_menu_open],
        ),
        ("path-popup", vec![path_popup]),
        ("path-popup+tab", vec![path_popup, context_menu]),
        ("resize", vec![resize]),
        ("placement", vec![placement]),
        ("describe-key", vec![describe]),
        ("buffer-discard", vec![buffer_discard]),
        ("stash", vec![stash]),
        ("directory-reload", vec![directory_reload]),
        ("stash+buffer-discard", vec![buffer_discard, stash]),
        (
            "buffer-discard+reload",
            vec![directory_reload, buffer_discard],
        ),
        (
            "file-picker+buffer-discard",
            vec![file_picker, buffer_discard],
        ),
        (
            "file-picker+query+buffer-discard",
            vec![file_picker, |app, _| stroke(app, "a"), buffer_discard],
        ),
        (
            "buffer-list+buffer-discard",
            vec![buffer_list, buffer_discard],
        ),
        ("buffer-list+stash", vec![buffer_list, stash]),
        ("path-popup+stash", vec![path_popup, stash]),
        ("file-picker+path-popup", vec![file_picker, path_popup]),
        ("buffer-list+path-popup", vec![buffer_list, path_popup]),
        (
            "command-prompt+buffer-discard",
            vec![command_prompt, buffer_discard],
        ),
        ("hover+buffer-discard", vec![hover, buffer_discard]),
        ("completion+stash", vec![completion, stash]),
        ("resize+buffer-discard", vec![buffer_discard, resize]),
        ("describe-key+stash", vec![stash, describe]),
        ("session-inventory", vec![session_inventory]),
        ("session-directory", vec![session_directory]),
        ("merge-review", vec![merge_review_rows]),
        ("merge-review-input", vec![merge_review_input]),
        ("tree-delete", vec![tree_delete]),
        ("tree-destination", vec![tree_destination]),
        ("filesystem", vec![filesystem]),
        ("branch-deletion", vec![branch_deletion_untyped]),
        ("branch-deletion-typed", vec![branch_deletion_typed]),
        ("list-close+filter", vec![list_close_filtered]),
        ("provider-reload", vec![provider_reload]),
        ("provider-overwrite", vec![provider_overwrite]),
        ("plugin-confirmation", vec![plugin_confirmation]),
        ("context-review", vec![context_review]),
        ("file-picker+filesystem", vec![file_picker, filesystem]),
        (
            "buffer-list+branch-deletion",
            vec![buffer_list, branch_deletion_typed],
        ),
        ("merge", vec![merge]),
        ("float-resize", vec![float_resize]),
        ("float-move", vec![float_move]),
        ("context-menu-second", vec![context_menu_open, second_item]),
        ("program-menu-second", vec![program_menu, second_item]),
        ("path-actions-second", vec![path_actions]),
        ("buffer-actions-second", vec![buffer_actions]),
        ("terminal-actions", vec![terminal_actions]),
        ("terminal-actions-armed", vec![terminal_actions_armed]),
        ("session-actions", vec![session_actions]),
        ("session-actions-armed", vec![session_actions_armed]),
        ("plugin-form", vec![plugin_form]),
        ("plugin-choice", vec![plugin_choice]),
        ("plugin-picker", vec![plugin_picker]),
        ("provider-reload-first", vec![provider_reload_first]),
        (
            "provider-overwrite-replaced",
            vec![provider_overwrite_replaced],
        ),
        (
            "plugin-confirmation+resize",
            vec![resize, plugin_confirmation],
        ),
        ("discard", vec![git_discard]),
        ("pull-rebase", vec![pull_rebase]),
        (
            "buffer-list+filter+buffer-discard",
            vec![buffer_list, |app, _| stroke(app, "a"), buffer_discard],
        ),
        (
            "buffer-list+filter+stash",
            vec![buffer_list, |app, _| stroke(app, "a"), stash],
        ),
        ("list-close+filter+stash", vec![list_close_filtered, stash]),
        // The overlay lists, empty and with a filter typed (5h).
        (
            "session-manager",
            vec![|app, root| session_manager(app, root, true)],
        ),
        (
            "session-manager+filter",
            // A filter no temporary path matches, so that the row is the
            // same on every run.
            vec![|app, root| session_manager(app, root, true), |app, _| {
                stroke(app, "ζ")
            }],
        ),
        ("terminal-list", vec![terminal_list]),
        ("report-list", vec![report_list]),
        ("report-list+filter", vec![report_list, typed]),
        (
            "buffer-list+filter-cleared",
            vec![buffer_list, typed, |app, _| stroke(app, "Backspace")],
        ),
        // The controls that take text, empty and with text typed (5e).
        ("command-prompt+text", vec![command_prompt, typed]),
        ("search-prompt+text", vec![search_prompt, typed]),
        ("path-prompt", vec![path_prompt]),
        ("path-prompt+text", vec![path_prompt, typed]),
        ("program-prompt", vec![program_prompt]),
        ("program-prompt+text", vec![program_prompt, typed]),
        ("file-picker+query", vec![file_picker, typed]),
        ("directory-picker", vec![directory_picker]),
        ("directory-picker+query", vec![directory_picker, typed]),
        ("session-inventory+filter", vec![session_inventory, typed]),
        ("branch-switch", vec![branch_switch]),
        ("branch-switch+text", vec![branch_switch, typed]),
        (
            "branch-deletion-typed+text",
            vec![branch_deletion_typed, typed],
        ),
        ("worktree-removal", vec![worktree_removal_untyped]),
        ("worktree-removal-typed", vec![worktree_removal_typed]),
        (
            "worktree-removal-typed+text",
            vec![worktree_removal_typed, typed],
        ),
        // The plugin controls' layered and filtered states (5f).
        ("plugin-path-completion", vec![plugin_path_completion]),
        ("plugin-picker+filter", vec![plugin_picker_filtered]),
        // A character with Meta or Hyper typed into a list's filter (5h).
        (
            "buffer-list+meta-x",
            vec![buffer_list, |app, _| stroke(app, "Meta-x")],
        ),
        (
            "buffer-list+hyper-x",
            vec![buffer_list, |app, _| stroke(app, "Hyper-x")],
        ),
    ]
}

/// The controls open now, by the fields that hold them.
fn open_controls(app: &App) -> String {
    let mut open = Vec::new();
    let mut add = |shown: bool, name: &'static str| {
        if shown {
            open.push(name);
        }
    };
    add(app.pane_resize.is_some(), "resize");
    add(app.placement_preview.is_some(), "placement");
    add(app.describe_key.is_some(), "describe-key");
    add(app.context_overlay_active(), "context-review");
    add(app.plugins.provider_reload.is_some(), "provider-reload");
    add(
        app.plugins.provider_overwrite.is_some(),
        "provider-overwrite",
    );
    add(app.plugins.input.is_some(), "plugin");
    add(app.session_inventory_open(), "session-inventory");
    add(app.session_directory_chooser_open(), "session-directory");
    add(app.merge_ui.review.is_some(), "merge-review");
    add(app.directory_tree_delete.is_some(), "tree-delete");
    add(app.directory_tree_destination.is_some(), "tree-destination");
    add(app.fs_confirmation.is_some(), "filesystem");
    add(
        app.directory_reload_confirmation.is_some(),
        "directory-reload",
    );
    add(app.file_reload_confirmation.is_some(), "file-reload");
    add(app.git_discard_confirmation.is_some(), "discard");
    add(app.git_stash_confirmation.is_some(), "stash");
    add(app.git_branch_switch.is_some(), "branch-switch");
    add(app.git_branch_deletion.is_some(), "branch-deletion");
    add(app.git_pull_rebase.is_some(), "pull-rebase");
    add(app.git_worktree_removal.is_some(), "worktree-removal");
    add(app.list_close.is_some(), "list-close");
    add(app.buffer_discard_confirmation.is_some(), "buffer-discard");
    add(app.context_action_menu.is_some(), "context-actions");
    add(app.program_action_menu.is_some(), "program-actions");
    add(app.path_action_menu.is_some(), "path-actions");
    add(app.path_popup.is_some(), "path");
    add(app.picker.is_some(), "picker");
    add(app.buffer_action_menu.is_some(), "buffer-actions");
    add(app.terminal_action_menu.is_some(), "terminal-actions");
    add(app.session_action_menu.is_some(), "session-actions");
    add(app.list.is_some(), "list");
    add(app.jump.is_some(), "jump");
    add(app.hover.is_some(), "hover");
    add(app.completion.is_some(), "completion");
    open.join(",")
}

fn observe(app: &mut App, root: &std::path::Path) -> String {
    let picker = app
        .picker
        .as_ref()
        .map(|picker| picker.query.clone())
        .unwrap_or_default();
    let filter = app
        .list
        .as_ref()
        .map(|list| list.filter.clone())
        .unwrap_or_default();
    let selected = app
        .list
        .as_ref()
        .map_or(String::new(), |list| list.selected.to_string());
    let menu = [
        app.context_action_menu.as_ref().map(|menu| menu.selected),
        app.program_action_menu.as_ref().map(|menu| menu.selected),
        app.path_action_menu.as_ref().map(|menu| menu.selected),
        app.buffer_action_menu.as_ref().map(|menu| menu.selected),
        app.terminal_action_menu.as_ref().map(|menu| menu.selected),
        app.list_close.as_ref().map(|close| close.selected),
        app.fs_confirmation
            .as_ref()
            .map(|confirmation| confirmation.selected),
    ]
    .map(|selected| selected.map_or("-".to_owned(), |selected| selected.to_string()))
    .join("/");
    let status = app.displayed_status_message().replace('\n', " ");
    let text = text(app).replace('\n', "⏎");
    let line = format!(
        "[{}] {:?} cmd={:?} picker={picker:?} filter={filter:?} row={selected} menu={menu} status={status:?} text={text:?} sel={:?}",
        open_controls(app),
        app.mode,
        app.command,
        app.active().selection.primary(),
    );
    // What only some states have, so that the others' rows read as before.
    let mut line = line;
    if let Some(preview) = &app.pane_resize {
        line.push_str(&format!(" resize[{}]", preview.describe()));
    }
    if let Some(preview) = &app.placement_preview {
        line.push_str(&format!(" placement[{}]", preview.describe()));
    }
    let typed = [
        app.git_branch_switch
            .as_ref()
            .map(|confirmation| &confirmation.input),
        app.git_branch_deletion
            .as_ref()
            .map(|confirmation| &confirmation.input),
        app.git_worktree_removal
            .as_ref()
            .map(|confirmation| &confirmation.input),
    ];
    if let Some(input) = typed.into_iter().flatten().find(|input| !input.is_empty()) {
        line.push_str(&format!(" typed={input:?}"));
    }
    if let Some(menu) = &app.terminal_action_menu {
        line.push_str(&format!(
            " terminal-menu={} armed={}",
            menu.selected, menu.close_armed
        ));
    }
    if let Some(menu) = &app.session_action_menu {
        line.push_str(&format!(
            " session-menu={} armed={}",
            menu.selected, menu.force_armed
        ));
    }
    if let Some(surface) = &app.plugins.input {
        line.push_str(&format!(
            " plugin[field={} values={:?} picker={:?}]",
            surface.selected,
            surface.values,
            surface
                .picker
                .as_ref()
                .map(|picker| (picker.selected, picker.filter.clone())),
        ));
        if !app.plugin_path_hints().is_empty() {
            line.push_str(&format!(" completion={}", surface.completion_selected));
        }
    }
    if let Some(surface) = &app.plugins.provider_reload {
        line.push_str(&format!(" reload={}", surface.selected));
    }
    if let Some(decision) = &app.plugins.provider_reload_decision {
        line.push_str(&format!(
            " reload-decision={:?}/{}",
            decision.choice,
            decision.context.is_some()
        ));
    }
    if let Some(decision) = &app.plugins.provider_overwrite_decision {
        line.push_str(&format!(
            " overwrite-decision={}",
            decision.context.is_some()
        ));
    }
    if let Some(finished) = app.plugins.input_finished.last() {
        line.push_str(&format!(" plugin-finished={:?}", finished.2.accepted));
        // What the plugin worker receives: the submission and the flags of
        // its context, nothing about the keys.
        let (owner, context, submission) = finished;
        line.push_str(&format!(
            " sent[owner={owner} surface={} values={:?} sensitive={} foreground={} handoff={}]",
            submission.surface,
            submission.values,
            submission.sensitive,
            context.foreground_allowed,
            context.native_handoff_allowed,
        ));
    }
    // The temporary root differs from run to run.
    let line = line.replace(&root.display().to_string(), "<root>");
    // macOS names the command modifier Cmd in messages; the record, made on
    // Linux, calls it Super, as the key column does.
    if cfg!(target_os = "macos") {
        line.replace("Cmd-", "Super-")
    } else {
        line
    }
}

/// What the gates say of `key` before it is pressed.
fn gates(app: &App, key: KeyStroke) -> String {
    format!(
        "accepts={} presented={} confirmation={}",
        app.key_accepts_decision(key),
        app.input_requires_presented_approval(&InputEvent::Key(key)),
        app.confirmation_ui_owner()
            .map_or("-", crate::keymap::ui::Owner::name),
    )
}

fn record() -> String {
    let mut lines = Vec::new();
    for (name, openers) in states() {
        let start = || {
            let (mut app, root) = project("control-router");
            for open in &openers {
                open(&mut app, &root);
            }
            (app, root)
        };
        let (mut app, root) = start();
        // Every state but these opens a control or leaves Normal mode: an
        // opener that silently did nothing would record the editor's keys
        // under another name.
        assert!(
            matches!(name, "editor" | "tab")
                || !open_controls(&app).is_empty()
                || app.mode != Mode::Normal,
            "{name}: its openers opened nothing"
        );
        lines.push(format!("{name} | (open) | {}", observe(&mut app, &root)));
        for spelling in KEYS {
            let key = KeyStroke::parse(spelling).unwrap();
            let (mut app, root) = start();
            let gates = gates(&app, key);
            stroke(&mut app, spelling);
            let pressed = observe(&mut app, &root);
            let (mut app, root) = start();
            app.handle_repeated_input(InputEvent::Key(key)).unwrap();
            let repeated = observe(&mut app, &root);
            let repeated = if repeated == pressed {
                "same".to_owned()
            } else {
                repeated
            };
            lines.push(format!(
                "{name} | {spelling} | {gates} | press {pressed} | repeat {repeated}"
            ));
        }
    }
    lines.join("\n") + "\n"
}

#[test]
#[cfg_attr(
    windows,
    ignore = "the record holds Linux temporary paths and line endings"
)]
fn every_control_reads_the_keys_it_read_before_the_router() {
    let actual = record();
    if let Some(directory) = std::env::var_os(VARIABLE) {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).expect("dump directory");
        std::fs::write(directory.join(NAME), &actual).expect("dump written");
        panic!(
            "wrote {}; this run compared nothing. Unset {VARIABLE} and run the tests again.",
            directory.join(NAME).display()
        );
    }
    let expected = include_str!("../../../tests/fixtures/control-router.txt").replace("\r\n", "\n");
    if actual != expected {
        let line = actual
            .lines()
            .zip(expected.lines())
            .position(|(actual, expected)| actual != expected)
            .unwrap_or_else(|| actual.lines().count().min(expected.lines().count()));
        panic!(
            "tests/fixtures/{NAME} differs first at line {}:\nrecorded: {:?}\nactual:   {:?}",
            line + 1,
            expected.lines().nth(line).unwrap_or("<end of file>"),
            actual.lines().nth(line).unwrap_or("<end of file>"),
        );
    }
}
