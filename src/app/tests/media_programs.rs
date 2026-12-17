// SPDX-License-Identifier: MPL-2.0
//! Key programs built from the media actions and conditions.

use super::*;
use crate::{
    media::{ViewAction, ViewReport},
    test_support::TestRuntimeRoot,
};

/// An editor showing `name`, whose PDF has five pages, under `source` as its
/// configuration.
fn media_app(root: &TestRuntimeRoot, name: &str, source: &str) -> App {
    let path = root.join(name);
    fs::write(&path, b"media fixture").unwrap();
    let config: Config = serde_yaml::from_str(source).unwrap();
    let mut app = App::new_in_project(config, None, &**root).unwrap();
    assert!(
        app.key_configuration_errors().is_empty(),
        "{:?}",
        app.key_configuration_errors()
    );
    app.native_media = true;
    app.open_file(path.clone()).unwrap();
    if crate::media::is_pdf(&path) {
        app.update_native_media_pages(&path, 5);
    }
    assert_eq!(app.key_binding_scope(), BindingScope::Media);
    app
}

fn type_keys(app: &mut App, keys: &str) {
    for token in keys.split_whitespace() {
        app.handle_key(KeySequence::parse(token).unwrap().as_slice()[0])
            .unwrap();
        while app.macro_replay_pending() {
            app.advance_macro_replay().unwrap();
        }
    }
}

fn taken(app: &mut App) -> Vec<ViewAction> {
    app.media_requests
        .drain(..)
        .map(|request| request.action)
        .collect()
}

#[test]
fn media_conditions_follow_the_view_the_window_reports() {
    let root = TestRuntimeRoot::new("media-conditions").unwrap();
    let source = "key-tables:\n  media-normal:\n    bind:\n      F6: {if: media-at-fit, then: [media-zoom-in], else: [media-fit]}\n      F7: {if: media-has-selection, then: [media-selection-clear], else: [media-select-all]}\n";
    for name in ["pages.pdf", "photo.png"] {
        let mut app = media_app(&root, name, source);
        let report = |app: &App, zoom, selected, revision| ViewReport {
            pane: app.active_pane,
            path: root.join(name),
            page: 1,
            revision,
            state: crate::media::ViewState {
                zoom,
                selected,
                ..Default::default()
            },
        };
        // What the editor expects of its own requests.
        type_keys(&mut app, "F6 F7 F6 F7");
        assert_eq!(
            taken(&mut app),
            [
                ViewAction::ZoomIn,
                ViewAction::SelectAll,
                ViewAction::Fit,
                ViewAction::ClearSelection
            ]
        );
        // What the pointer did in the window.
        let pointed = report(&app, 2., true, 4);
        app.note_media_view(pointed);
        type_keys(&mut app, "F6 F7");
        assert_eq!(
            taken(&mut app),
            [ViewAction::Fit, ViewAction::ClearSelection]
        );
        // A terminal always shows a fitted page with nothing selected.
        let pointed = report(&app, 2., true, 6);
        app.note_media_view(pointed);
        app.native_media = false;
        type_keys(&mut app, "F6 F7");
        assert!(app.media_requests.is_empty());
        assert!(app.media_view().at_fit() && !app.media_view().selected);
        assert!(!app.status_error, "{}", app.status);
    }
}

#[test]
fn media_programs_of_several_steps_see_what_earlier_steps_did() {
    let root = TestRuntimeRoot::new("media-steps").unwrap();
    let mut app = media_app(
        &root,
        "pages.pdf",
        "key-tables:
  media-normal:
    bind:
      F6:
        - media-zoom-in
        - if: media-at-fit
          then: [media-actual-size]
          else:
            - media-select-all
            - if: media-has-selection
              then: [media-selection-clear, media-fit]
              else: [media-zoom-out]
        - if: media-at-fit
          then: [media-leave]
          else: []
",
    );
    type_keys(&mut app, "F6");
    assert_eq!(
        taken(&mut app),
        [
            ViewAction::ZoomIn,
            ViewAction::SelectAll,
            ViewAction::ClearSelection,
            ViewAction::Fit
        ]
    );
    assert!(app.active().shows_pdf_pages());
    assert_eq!(app.key_binding_scope(), BindingScope::PdfPages);
}

#[test]
fn media_leave_and_selection_clear_do_one_thing_and_keep_the_mode() {
    let root = TestRuntimeRoot::new("media-leave").unwrap();
    let source = "key-tables:\n  media-normal: {bind: {F6: media-leave, F7: media-selection-clear, F8: [media-leave, pane-split-vertical]}}\n";
    for name in ["pages.pdf", "photo.png"] {
        let mut app = media_app(&root, name, source);
        // Neither looks at the zoom or the other's state, unlike the back key.
        type_keys(&mut app, "v + F7");
        assert_eq!(app.mode, Mode::Select);
        assert_eq!(
            taken(&mut app),
            [
                ViewAction::BeginSelection,
                ViewAction::ZoomIn,
                ViewAction::ClearSelection
            ]
        );
        type_keys(&mut app, "Esc % + F6");
        assert_eq!(app.active().shows_pdf_pages(), name == "pages.pdf");
        assert_eq!(app.active_buffer().is_directory(), name == "photo.png");
        assert_eq!(app.mode, Mode::Normal);
    }

    // A page list keeps the editing role its page had.
    let mut app = media_app(&root, "pages.pdf", source);
    type_keys(&mut app, "v F6");
    assert_eq!(app.key_binding_scope(), BindingScope::PdfPages);
    assert_eq!(app.mode, Mode::Select);

    // Leaving the page list opens the directory. Elsewhere the actions only
    // say where they belong.
    let run = |app: &mut App, command| {
        app.execute(CommandInvocation::editor(command, Default::default()).unwrap())
            .unwrap();
    };
    let refused = |app: &mut App, command| {
        taken(app);
        run(app, command);
        assert_eq!(app.status, "media commands require an image or PDF pane");
        assert!(app.status_error && app.media_requests.is_empty());
    };
    refused(&mut app, EditorCommand::MediaSelectionClear);
    assert!(app.active().shows_pdf_pages());
    run(&mut app, EditorCommand::MediaLeave);
    assert!(app.active_buffer().is_directory());
    refused(&mut app, EditorCommand::MediaSelectionClear);
    refused(&mut app, EditorCommand::MediaLeave);
    assert!(app.active_buffer().is_directory());

    // A directory that cannot be opened fails the step and ends the program.
    let directory = root.join("gone");
    fs::create_dir(&directory).unwrap();
    let mut app = media_app(&root, "gone/photo.png", source);
    fs::remove_dir_all(&directory).unwrap();
    type_keys(&mut app, "F8");
    assert!(app.status_error, "{}", app.status);
    assert_eq!(app.key_binding_scope(), BindingScope::Media);
    assert_eq!(app.panes.len(), 1);
}

#[test]
fn macros_replay_media_programs_against_the_view_they_meet() {
    let root = TestRuntimeRoot::new("media-macros").unwrap();
    let mut app = media_app(
        &root,
        "pages.pdf",
        "keys:
  macros: {step-back: '<F6><F6>'}
key-tables:
  media-normal:
    bind:
      F6: {if: media-at-fit, then: [{if: media-has-selection, then: [media-selection-clear], else: [media-leave]}], else: [media-fit]}
      F7: {macro: step-back}
      F8: {macro-keys: '<F6><F6><F6>'}
",
    );
    type_keys(&mut app, "% + F7");
    assert_eq!(
        taken(&mut app),
        [
            ViewAction::SelectAll,
            ViewAction::ZoomIn,
            ViewAction::Fit,
            ViewAction::ClearSelection
        ]
    );
    assert_eq!(app.key_binding_scope(), BindingScope::Media);
    type_keys(&mut app, "% + F8");
    assert!(app.active().shows_pdf_pages());

    // A recorded macro decides again at each replay.
    type_keys(&mut app, "Enter + Space m m F6 Space m m");
    taken(&mut app);
    type_keys(&mut app, "% Space m r");
    assert_eq!(
        taken(&mut app),
        [ViewAction::SelectAll, ViewAction::ClearSelection]
    );
    type_keys(&mut app, "Space m r");
    assert!(app.active().shows_pdf_pages());
}

#[test]
fn only_media_buffer_types_accept_the_media_programs() {
    let compile = |mode: &str, binding: &str| {
        let config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{{mode}: {{bind: {{F6: {binding}}}}}}}"
        ))
        .unwrap();
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap())
            .errors
    };
    let bindings = [
        "media-selection-clear",
        "media-leave",
        "[media-selection-clear, media-leave]",
        "{if: media-at-fit, then: [show-help], else: []}",
        "{if: media-has-selection, then: [show-help], else: []}",
    ];
    for binding in bindings {
        for mode in ["media-normal", "media-select"] {
            let errors = compile(mode, binding);
            assert!(errors.is_empty(), "{mode} {binding}: {errors:?}");
        }
        for mode in [
            "text-normal",
            "text-select",
            "text-insert",
            "pdf-pages-normal",
            "pdf-pages-select",
            "directory-normal",
            "directory-tree-normal",
            "terminal-normal",
            "help-normal",
            "list",
        ] {
            let page_list = mode.starts_with("pdf-pages") && binding == "media-leave";
            assert_eq!(
                compile(mode, binding).is_empty(),
                page_list,
                "{mode} {binding}"
            );
        }
    }
    // The default keys spell out media-back, which other keys may still name.
    for mode in [
        "media-normal",
        "media-select",
        "pdf-pages-normal",
        "pdf-pages-select",
    ] {
        let errors = compile(mode, "media-back");
        assert!(errors.is_empty(), "{mode}: {errors:?}");
    }
    assert!(!compile("text-normal", "media-back").is_empty());
    // Leaving reaches a page list or a directory, so only what works in both
    // can follow.
    for (tail, accepted) in [
        ("pane-split-vertical", true),
        ("move-down", true),
        ("media-zoom-in", false),
        ("media-show-page", false),
        ("directory-open-parent", false),
    ] {
        let errors = compile("media-normal", &format!("[media-leave, {tail}]"));
        assert_eq!(errors.is_empty(), accepted, "{tail}: {errors:?}");
    }
    let errors = compile("pdf-pages-normal", "[media-leave, directory-open-parent]");
    assert!(errors.is_empty(), "{errors:?}");
    assert!(!compile("pdf-pages-normal", "[media-leave, media-show-page]").is_empty());
    // A guard keeps a shared binding's condition away from other buffer types.
    let errors = compile(
        "text-normal",
        "{if: {buffer-type: media}, then: [{if: media-at-fit, then: [show-help], else: []}], else: []}",
    );
    assert!(errors.is_empty(), "{errors:?}");
}

/// Escape and `q` run a program that spells out `media-back`, which configured
/// keys may still name.
#[test]
fn media_back_keys_do_what_media_back_does() {
    let root = TestRuntimeRoot::new("media-parity").unwrap();
    let state = |app: &mut App| {
        let requests = taken(app);
        let mode = app.binding_mode_name();
        format!(
            "{:?} {mode:?} {:?} {:?} {:?} {:?} {:?} {requests:?}",
            app.mode,
            app.key_binding_scope(),
            app.active().selection,
            app.media_view(),
            app.status,
            app.status_error,
        )
    };
    let spelled = |token| match token {
        "q" | "Esc" => "F7",
        other => other,
    };
    for preset in ["runyte", "vim"] {
        let source = format!(
            "key-tables:
  media-normal:
    bind:
      F7: media-back
      F8: {{action: mode-enter, arg: hooked}}
  hooked: {{inherits: media-normal, after-each: [media-zoom-in]}}
keys:
  preset: {preset}
"
        );
        for name in ["pages.pdf", "photo.png"] {
            for native in [true, false] {
                for setup in ["", "v", "+", "v +", "% +", "F8", "F8 +"] {
                    for script in [
                        "q Esc q",
                        "2 q",
                        "v j q j q",
                        "% j q Esc",
                        "Space m m + q Space m m 9 Space m r",
                    ] {
                        let mut key = media_app(&root, name, &source);
                        let mut action = media_app(&root, name, &source);
                        key.native_media = native;
                        action.native_media = native;
                        for token in setup.split_whitespace().chain(script.split_whitespace()) {
                            type_keys(&mut key, token);
                            type_keys(&mut action, spelled(token));
                            assert_eq!(
                                state(&mut key),
                                state(&mut action),
                                "{preset} {name} native={native} [{setup}] {script}: {token}"
                            );
                            if key.key_binding_scope() != BindingScope::Media
                                && key.mode != Mode::Command
                            {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn media_keys_keep_their_descriptions_in_help_and_hints() {
    use crate::keymap::Lookup;
    let root = TestRuntimeRoot::new("media-descriptions").unwrap();
    for preset in ["runyte", "vim"] {
        let mut app = media_app(&root, "pages.pdf", &format!("keys:\n  preset: {preset}\n"));
        let down = EditorCommand::MediaMoveDown.metadata().description;
        let up = EditorCommand::MediaMoveUp.metadata().description;
        let back = EditorCommand::MediaBack.metadata().description;
        let keys = [
            ("j", down),
            ("Down", down),
            ("k", up),
            ("Up", up),
            ("Esc", back),
            ("q", back),
        ];
        for mode in [Mode::Normal, Mode::Select] {
            for (key, description) in keys {
                let sequence = KeySequence::parse(key).unwrap();
                let Lookup::Exact(binding) =
                    app.keymap().lookup_in(mode, BindingScope::Media, &sequence)
                else {
                    panic!("{preset} {mode:?} {key}");
                };
                assert_eq!(binding.discovery_description(), description);
                assert!(binding.admitted_in(BindingScope::Media));
            }
        }
        app.open_help();
        let help = app.active_buffer().to_string();
        for (key, description) in keys {
            assert!(
                help.lines().any(|line| {
                    line.trim_start().starts_with(key) && line.contains(description)
                }),
                "{preset} {key}: {help}"
            );
        }

        // The page list's back keys say what they do there.
        let mut app = media_app(&root, "pages.pdf", &format!("keys:\n  preset: {preset}\n"));
        type_keys(&mut app, "Esc");
        assert!(app.active().shows_pdf_pages());
        app.open_help();
        let help = app.active_buffer().to_string();
        for key in ["Esc", "q"] {
            assert!(
                help.lines().any(|line| {
                    line.trim_start().starts_with(key)
                        && line.contains("Return to Normal mode or open the containing directory")
                }),
                "{preset} {key}: {help}"
            );
        }
        assert!(!help.contains(back), "{preset}: {help}");
    }
}

/// In the page list too, Escape and `q` run a program that spells out
/// `media-back`.
#[test]
fn page_list_back_keys_do_what_media_back_does() {
    let root = TestRuntimeRoot::new("page-list-parity").unwrap();
    let directory = root.join("held");
    let state = |app: &App| {
        let notes = app
            .notifications()
            .entries()
            .iter()
            .map(|note| (note.severity, &note.title, &note.body))
            .collect::<Vec<_>>();
        format!(
            "{:?} {:?} {:?} {:?} {} {} {notes:?}",
            app.mode,
            app.binding_mode_name(),
            app.key_binding_scope(),
            app.active().selection,
            app.active_buffer().text(),
            app.status_error,
        )
    };
    for preset in ["runyte", "vim"] {
        let source = format!(
            "keys:\n  preset: {preset}\nkey-tables: {{pdf-pages-normal: {{bind: {{F7: media-back}}}}}}\n"
        );
        for gone in [false, true] {
            for setup in ["", "v", "v j", "v C j", "C", "x"] {
                for back in ["Esc", "q"] {
                    fs::create_dir_all(&directory).unwrap();
                    let open = || {
                        let mut app = media_app(&root, "held/pages.pdf", &source);
                        type_keys(&mut app, "j Esc");
                        assert!(app.active().shows_pdf_pages());
                        app
                    };
                    let mut key = open();
                    let mut action = open();
                    if gone {
                        fs::remove_dir_all(&directory).unwrap();
                    }
                    type_keys(&mut key, setup);
                    type_keys(&mut action, setup);
                    // The line gesture ends before the key looks at the mode.
                    let collapses = key.mode == Mode::Select && setup != "x";
                    type_keys(&mut key, back);
                    type_keys(&mut action, "F7");
                    let context = format!("{preset} gone={gone} [{setup}] {back}");
                    assert_eq!(state(&key), state(&action), "{context}");
                    assert_eq!(
                        key.key_binding_scope() == BindingScope::PdfPages,
                        collapses || gone,
                        "{context}"
                    );
                    // One selection undo restores what the key collapsed.
                    type_keys(&mut key, "Alt-u");
                    type_keys(&mut action, "Alt-u");
                    assert_eq!(state(&key), state(&action), "{context} Alt-u");
                }
            }
        }
    }
}
