// SPDX-License-Identifier: MPL-2.0

use super::*;
use std::sync::{
    Barrier,
    atomic::{AtomicUsize, Ordering},
};

fn result() -> ConfiguredKeymaps {
    ConfiguredKeymaps {
        keymaps: None,
        errors: vec!["retained diagnostic".into()],
        advice: Vec::new(),
        rejected: 2,
    }
}

fn memo_key(index: usize) -> KeymapConfiguration {
    let mut config = Config::default();
    config.macro_errors.push(format!("fixture {index}"));
    KeymapConfiguration::from(&config)
}

#[test]
fn memo_shares_concurrent_compilation_and_preserves_diagnostics() {
    let memo = KeymapMemo::new();
    let barrier = Barrier::new(8);
    let calls = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                barrier.wait();
                let compiled = memo.get_or_init(memo_key(0), || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    result()
                });
                assert_eq!(compiled.errors, ["retained diagnostic"]);
                assert_eq!(compiled.rejected, 2);
            });
        }
    });
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn memo_compiles_without_holding_the_registry_lock() {
    let memo = KeymapMemo::new();
    memo.get_or_init(memo_key(0), || {
        assert!(memo.entries.try_lock().is_ok());
        result()
    });
}

#[test]
fn memo_retries_after_compiler_panic() {
    let memo = KeymapMemo::new();
    assert!(
        std::panic::catch_unwind(|| {
            memo.get_or_init(memo_key(0), || panic!("compiler fixture"));
        })
        .is_err()
    );
    assert_eq!(memo.get_or_init(memo_key(0), result).rejected, 2);
}

#[test]
fn memo_evicts_least_recently_used_configuration() {
    let memo = KeymapMemo::new();
    for index in 0..KeymapMemo::CAPACITY {
        memo.get_or_init(memo_key(index), result);
    }
    memo.get_or_init(memo_key(0), || panic!("recent entry missed"));
    memo.get_or_init(memo_key(KeymapMemo::CAPACITY), result);
    memo.get_or_init(memo_key(0), || panic!("recent entry evicted"));
    let mut recompiled = false;
    memo.get_or_init(memo_key(1), || {
        recompiled = true;
        result()
    });
    assert!(recompiled);
    assert_eq!(memo.entries.lock().unwrap().len(), KeymapMemo::CAPACITY);
}

#[test]
fn memo_reuses_both_compiled_keymaps() {
    let config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {bind: {F6: move-left}}}").unwrap();
    let memo = KeymapMemo::new();
    let first = memo.get_or_init(KeymapConfiguration::from(&config), || {
        compile_configured_keymaps_uncached(&config)
    });
    let second = memo.get_or_init(KeymapConfiguration::from(&config), || panic!("cache miss"));
    for (first, second) in first
        .keymaps
        .unwrap()
        .iter()
        .zip(second.keymaps.unwrap().iter())
    {
        assert!(Arc::ptr_eq(first, second));
    }
    assert_eq!(first.errors, second.errors);
    assert_eq!(first.rejected, second.rejected);
}

#[test]
fn macro_conflict_changes_invalidate_reload_and_process_memo() {
    let mut config: Config =
        serde_yaml::from_str("key-tables: {text-normal: {bind: {F6: {macro: missing}}}}").unwrap();
    config
        .macro_conflicts
        .insert("missing".into(), "first conflict".into());
    let mut app = App::new(config.clone(), None).unwrap();
    assert!(
        app.key_configuration_errors()
            .iter()
            .any(|e| e.contains("first conflict"))
    );
    config
        .macro_conflicts
        .insert("missing".into(), "second conflict".into());
    let changed = app.keymaps_for_reload(&config);
    assert!(changed.errors.iter().any(|e| e.contains("second conflict")));
    assert!(!changed.errors.iter().any(|e| e.contains("first conflict")));
}

#[test]
fn reordered_equivalent_key_spellings_do_not_reuse_compilation() {
    let first: Config = serde_yaml::from_str(
        "key-tables: {text-normal: {bind: {Ctrl-Alt-F6: move-left, Alt-Ctrl-F6: move-right}}}",
    )
    .unwrap();
    let second: Config = serde_yaml::from_str(
        "key-tables: {text-normal: {bind: {Alt-Ctrl-F6: move-right, Ctrl-Alt-F6: move-left}}}",
    )
    .unwrap();
    assert!(
        first.keys == second.keys,
        "fixture must exercise order-insensitive YAML equality"
    );
    let memo = KeymapMemo::new();
    let compiled_first = memo.get_or_init(KeymapConfiguration::from(&first), || {
        compile_configured_keymaps_uncached(&first)
    });
    let compiled_second = memo.get_or_init(KeymapConfiguration::from(&second), || {
        compile_configured_keymaps_uncached(&second)
    });
    assert!(!Arc::ptr_eq(
        &compiled_first.keymaps.as_ref().unwrap()[0],
        &compiled_second.keymaps.as_ref().unwrap()[0]
    ));
    let sequence = crate::keymap::KeySequence::parse("Ctrl-Alt-F6").unwrap();
    assert_ne!(
        format!(
            "{:?}",
            compiled_first.keymaps.unwrap()[0].lookup(Mode::Normal, &sequence)
        ),
        format!(
            "{:?}",
            compiled_second.keymaps.unwrap()[0].lookup(Mode::Normal, &sequence)
        )
    );
}

#[test]
fn memo_key_tracks_compiler_inputs_and_diagnostic_locations() {
    let base = Config::default();
    let key = KeymapConfiguration::from(&base);
    let changes: &[fn(&mut Config)] = &[
        |c| c.editor.selecting_motions = !c.editor.selecting_motions,
        |c| c.editor.selecting_motions_authored = !c.editor.selecting_motions_authored,
        |c| c.macro_errors.push("macro error".into()),
        |c| {
            c.macro_conflicts.insert("macro".into(), "conflict".into());
        },
        |c| c.keys = Some(serde_yaml::from_str("preset: vim").unwrap()),
        |c| c.tables = Some(serde_yaml::from_str("text-normal: {bind: {F6: move-left}}").unwrap()),
        |c| c.tables = Some(serde_yaml::from_str("custom: {inherits: text-normal}").unwrap()),
        |c| c.removed_modes = Some(serde_yaml::from_str("custom: {inherits: normal}").unwrap()),
        |c| c.buffer_types = Some(serde_yaml::from_str("text: {normal: custom}").unwrap()),
        |c| {
            c.key_sources.0.insert(
                vec!["modes".into(), "text-normal".into(), "motions".into()],
                crate::config::KeySourceLocation {
                    file: PathBuf::from("fixture.yaml"),
                    line: Some(3),
                },
            );
        },
    ];
    for (index, change) in changes.iter().enumerate() {
        let mut changed = base.clone();
        change(&mut changed);
        assert!(
            key != KeymapConfiguration::from(&changed),
            "compiler input {index} was omitted"
        );
    }
    let mut unrelated = base.clone();
    unrelated.editor.fast_pane_keys = !unrelated.editor.fast_pane_keys;
    unrelated.editor.scratch_markdown = !unrelated.editor.scratch_markdown;
    assert!(key == KeymapConfiguration::from(&unrelated));
}

#[test]
fn disk_verification_preserves_compilation_and_skips_no_flow_configs() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let directory = root.path().join("keymaps");
    let store = Arc::new(crate::verified_keymaps::Store::in_directory(
        directory.clone(),
    ));
    let empty = Config {
        verified_keymaps: Some(store.clone()),
        ..Config::default()
    };
    compile_configured_keymaps_uncached(&empty);
    assert!(!directory.exists());

    for source in [
        "key-tables: {text-normal: {bind: {F6: move-left}}}",
        include_str!("../../../tests/fixtures/keymap/no-select-acceptance.yaml"),
        include_str!("../../../tests/fixtures/keymap/vim-acceptance.yaml"),
        "key-tables: {text-normal: {bind: {Ctrl-Alt-F6: move-left, Alt-Ctrl-F6: move-right}}}",
    ] {
        let mut config: Config = serde_yaml::from_str(source).unwrap();
        config.verified_keymaps = Some(store.clone());
        let cold = compile_configured_keymaps_uncached(&config);
        let key = crate::verified_keymaps::Store::key(&config).unwrap();
        assert!(
            store.contains(&key),
            "clean fixture did not record: {:?}",
            cold.errors
        );
        let warm = compile_configured_keymaps_uncached(&config);
        assert_eq!(cold.errors, warm.errors);
        assert_eq!(cold.rejected, warm.rejected);
        for (verified, trusted) in cold
            .keymaps
            .unwrap()
            .iter()
            .zip(warm.keymaps.unwrap().iter())
        {
            assert_eq!(
                crate::keymap::export::yaml(verified).unwrap(),
                crate::keymap::export::yaml(trusted).unwrap()
            );
            for binding in verified.bindings() {
                assert_eq!(
                    format!("{:?}", verified.lookup(Mode::Normal, &binding.sequence)),
                    format!("{:?}", trusted.lookup(Mode::Normal, &binding.sequence))
                );
            }
        }
    }
}

#[test]
fn discarded_flow_failures_never_record_a_marker() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let store = Arc::new(crate::verified_keymaps::Store::in_directory(
        root.path().join("keymaps"),
    ));
    for program in [
        "[{action: mode-enter, arg: normal}, insert-newline]",
        "[insert-newline, {action: mode-enter, arg: insert}]",
    ] {
        let mut config: Config = serde_yaml::from_str(&format!(
            "key-tables: {{text-normal: {{bind: {{F6: {program}, F7: move-left}}}}}}"
        ))
        .unwrap();
        config.verified_keymaps = Some(store.clone());
        let compiled = compile_configured_keymaps_uncached(&config);
        assert!(!compiled.errors.is_empty());
        assert!(!store.contains(&crate::verified_keymaps::Store::key(&config).unwrap()));
        assert!(!root.path().join("keymaps").exists());
    }
}

#[test]
fn disk_verification_fresh_process() {
    const CHILD: &str = "RUNYTE_VERIFIED_KEYMAP_TEST_ROOT";
    if let Some(directory) = std::env::var_os(CHILD) {
        let store = Arc::new(crate::verified_keymaps::Store::in_directory(
            directory.into(),
        ));
        let mut config: Config =
            serde_yaml::from_str("key-tables: {text-normal: {bind: {F9: move-left}}}").unwrap();
        config.verified_keymaps = Some(store.clone());
        let key = crate::verified_keymaps::Store::key(&config).unwrap();
        let warm = std::env::var_os("RUNYTE_VERIFIED_KEYMAP_TEST_WARM").is_some();
        assert_eq!(store.contains(&key), warm);
        let compiled = compile_configured_keymaps_uncached(&config);
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert!(store.contains(&key));
        return;
    }
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    for warm in [false, true] {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args([
            "--exact",
            "app::tests::keymap_compilation::disk_verification_fresh_process",
            "--nocapture",
        ]);
        crate::test_support::isolate_user_paths(&mut command, root.path());
        command.env(CHILD, root.path().join("keymaps"));
        if warm {
            command.env("RUNYTE_VERIFIED_KEYMAP_TEST_WARM", "1");
        } else {
            command.env_remove("RUNYTE_VERIFIED_KEYMAP_TEST_WARM");
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn reload_retains_explicit_store_and_uses_new_configuration_identity() {
    let root = crate::test_support::OwnedTempDir::new().unwrap();
    let store = Arc::new(crate::verified_keymaps::Store::in_directory(
        root.path().join("keymaps"),
    ));
    let path = root.path().join("config.yaml");
    let config = Config {
        verified_keymaps: Some(store.clone()),
        ..Config::default()
    };
    let mut app = App::new(crate::test_support::isolated_startup_config(config), None).unwrap();
    app.note_loaded_config(&path);
    // Distinct from other process-memo fixtures so this reload must compile.
    std::fs::write(
        &path,
        "key-tables: {text-normal: {bind: {Ctrl-Alt-F11: move-word-forward}}}",
    )
    .unwrap();
    app.execute(crate::command::parse_colon_command("config-reload").unwrap())
        .unwrap();
    assert!(Arc::ptr_eq(
        app.config.verified_keymaps.as_ref().unwrap(),
        &store
    ));
    let first = crate::verified_keymaps::Store::key(&app.config).unwrap();
    assert!(store.contains(&first));
    std::fs::write(
        &path,
        "key-tables: {text-normal: {bind: {Ctrl-Alt-F11: move-word-backward}}}",
    )
    .unwrap();
    app.execute(crate::command::parse_colon_command("config-reload").unwrap())
        .unwrap();
    let second = crate::verified_keymaps::Store::key(&app.config).unwrap();
    assert_ne!(first, second);
    assert!(store.contains(&second));
    assert!(store.contains(&first));
}

/// What is left out of the rejected count is known from the configuration,
/// not from the text: a key whose report ends like that of a removed member
/// still counts, and advice never does.
#[test]
fn the_rejected_count_tells_reports_apart_by_what_they_are() {
    let message = crate::keymap::table_section::REMOVED_LEADER;
    let config: Config = serde_yaml::from_str(&format!(
        "keys: {{leader: x, variables: {{Unused: F5}}}}\nkey-tables: {{text-normal: {{bind: {{F6: '{message}', Space: save}}}}}}\n"
    ))
    .unwrap();
    let compiled = compile_configured_keymaps_uncached(&config);
    assert!(
        compiled.errors.iter().any(|error| error == message),
        "{:?}",
        compiled.errors
    );
    assert_eq!(compiled.advice.len(), 2, "{:?}", compiled.advice);
    assert_eq!(compiled.rejected, 1, "{:?}", compiled.errors);
}
