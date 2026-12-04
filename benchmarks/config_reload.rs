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
    let root = runyte::test_support::OwnedTempDir::new().unwrap();
    let path = root.path().join("config.yaml");
    let preset = Instant::now();
    let defaults = default_keymap();
    let preset_ns = preset.elapsed().as_nanos();
    for (case, source) in [
        ("empty", "mode: ide\nlsp:\n  enable: false\n"),
        (
            "stock-without-defaults",
            "mode: ide\nlsp: {enable: false}\nkeys:\n  defaults: false\n  bind:\n    normal: {':': open-command-palette}\n",
        ),
        (
            "preview",
            "mode: ide\nlsp:\n  enable: false\neditor:\n  fast_pane_keys: true\n  preview_theme_colors: false\nkeys:\n  bind:\n    normal:\n      Ctrl-Left: pane-focus-left\n      Ctrl-Right: pane-focus-right\n      Ctrl-Up: pane-focus-up\n      Ctrl-Down: pane-focus-down\n",
        ),
    ] {
        fs::write(&path, source).unwrap();
        let config: Config = serde_yaml::from_str(source).unwrap();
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
        configured::take_mode_flow_time_ns();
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
            "{{\"case\":\"{case}\",\"preset_ns\":{preset_ns},\"compile_ns\":{compile_ns},\"bindings\":{bindings},\"app_ns\":{app_ns},\"cached_app_ns\":{cached_app_ns},\"cached_app_flow_ns\":{cached_app_flow_ns},\"compile_flow_ns\":{compile_flow_ns},\"reload_ns\":{reload_ns},\"reload_flow_ns\":{reload_flow_ns},\"unchanged_reload_ns\":{unchanged_reload_ns},\"unchanged_reload_flow_ns\":{unchanged_reload_flow_ns}}}"
        );
        std::hint::black_box(outcome);
    }
}
