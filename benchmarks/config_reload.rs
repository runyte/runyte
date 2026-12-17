// SPDX-License-Identifier: MPL-2.0
//! Fresh-process configured compilation and real semantic config-reload timings.
use runyte::{
    app::App,
    command::parse_colon_command,
    config::Config,
    keymap::{configured, default_keymap},
    test_support::isolated_startup_config,
};
use std::{fs, time::Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    let extended = mode.is_some();
    let store = match mode.as_deref() {
        None | Some("--verification-baseline") => None,
        Some("--verified-cache") => Some(std::sync::Arc::new(
            runyte::verified_keymaps::Store::in_directory(
                args.next().expect("cache directory").into(),
            ),
        )),
        Some(other) => panic!("unknown argument {other}"),
    };
    assert!(args.next().is_none(), "unexpected arguments");
    let root = runyte::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("config.yaml");
    let preset = Instant::now();
    let defaults = default_keymap();
    let preset_ns = preset.elapsed().as_nanos();
    let mut cases = vec![
        ("empty", "mode: ide\nlsp:\n  enable: false\n"),
        // `preset: null` with the smallest keymap it accepts: a way to the
        // command palette and a way back to Normal from every mode.
        (
            "stock-without-defaults",
            "mode: ide\nlsp: {enable: false}\nkeys:\n  preset: null\nkey-tables:\n  text-normal: {bind: {':': open-command-palette}}\n  text-select: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-insert: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  text-replace: {bind: {Esc: [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n  terminal-typing: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}\n",
        ),
        (
            "preview",
            "mode: ide\nlsp:\n  enable: false\neditor:\n  fast_pane_keys: true\n  preview_theme_colors: false\nkey-tables:\n  text-normal:\n    bind:\n      Ctrl-Left: pane-focus-left\n      Ctrl-Right: pane-focus-right\n      Ctrl-Up: pane-focus-up\n      Ctrl-Down: pane-focus-down\n",
        ),
    ];
    let vim = include_str!("../tests/fixtures/keymap/vim-acceptance.yaml");
    let vim_defaults = vim.replace("preset: null", "preset: runyte");
    if extended {
        cases.extend([
            ("vim-defaults-off", vim),
            ("vim-defaults-on", vim_defaults.as_str()),
            // The shipped Vim-style preset, layered under an otherwise
            // empty key configuration.
            (
                "vim-preset",
                "mode: ide\nlsp: {enable: false}\nkeys:\n  preset: vim\n",
            ),
            // Modes with every key of the preset's Normal, one that stays
            // active after each of them and one that returns.
            (
                "vim-large-mode",
                "lsp: {enable: false}\nkey-tables: {vim-normal: {bind: {F10: {action: mode-enter, arg: mine}}}, mine: {inherits: vim-normal, after-each: [move-right], bind: {F5: undo}}}\nkeys: {preset: vim}\n",
            ),
            (
                "vim-large-operator",
                "lsp: {enable: false}\nkey-tables: {vim-normal: {bind: {F10: {action: mode-enter, arg: mine}}}, mine: {inherits: vim-normal, after-each: [cut-selection, {action: mode-enter, arg: normal}], bind: {F5: undo}}}\nkeys: {preset: vim}\n",
            ),
        ]);
    }
    for (case, source) in cases {
        fs::write(&path, source).unwrap();
        let mut config: Config = serde_yaml::from_str(source).unwrap();
        config.verified_keymaps = store.clone();
        configured::take_mode_flow_time_ns();
        let start = Instant::now();
        let compiled = configured::compile_configuration(&config, defaults);
        let compile_ns = start.elapsed().as_nanos();
        let compile_flow_ns = configured::take_mode_flow_time_ns();
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let bindings = compiled.keymap.bindings().len();
        let start = Instant::now();
        let mut app = App::new(isolated_startup_config(config.clone()), None).unwrap();
        let app_ns = start.elapsed().as_nanos();
        let app_flow_ns = configured::take_mode_flow_time_ns();
        let start = Instant::now();
        let cached_app = App::new(isolated_startup_config(config.clone()), None).unwrap();
        let cached_app_ns = start.elapsed().as_nanos();
        let cached_app_flow_ns = configured::take_mode_flow_time_ns();
        std::hint::black_box(cached_app);
        // Measure an edit to a running fixture configuration, after startup
        // has validated both variants. Cold compilation remains separate above.
        if case == "preview" {
            fs::write(&path, format!("{source}      F6: move-right\n")).unwrap();
        }
        app.note_loaded_config(&path);
        configured::take_mode_flow_time_ns();
        let start = Instant::now();
        let outcome = app
            .execute(parse_colon_command("config-reload").unwrap())
            .unwrap();
        let reload_ns = start.elapsed().as_nanos();
        let reload_flow_ns = configured::take_mode_flow_time_ns();
        let start = Instant::now();
        app.execute(parse_colon_command("config-reload").unwrap())
            .unwrap();
        let unchanged_reload_ns = start.elapsed().as_nanos();
        let unchanged_reload_flow_ns = configured::take_mode_flow_time_ns();
        println!(
            "{{\"case\":\"{case}\",\"preset_ns\":{preset_ns},\"compile_ns\":{compile_ns},\"bindings\":{bindings},\"app_ns\":{app_ns},\"app_flow_ns\":{app_flow_ns},\"cached_app_ns\":{cached_app_ns},\"cached_app_flow_ns\":{cached_app_flow_ns},\"compile_flow_ns\":{compile_flow_ns},\"reload_ns\":{reload_ns},\"reload_flow_ns\":{reload_flow_ns},\"unchanged_reload_ns\":{unchanged_reload_ns},\"unchanged_reload_flow_ns\":{unchanged_reload_flow_ns}}}"
        );
        std::hint::black_box(outcome);
    }
}
