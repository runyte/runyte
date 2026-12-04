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
    let config: Config = serde_yaml::from_str("keys: {bind: {normal: {F6: move-left}}}").unwrap();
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
        serde_yaml::from_str("keys: {bind: {normal: {F6: {macro: missing}}}}").unwrap();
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
        "keys: {bind: {normal: {Ctrl-Alt-F6: move-left, Alt-Ctrl-F6: move-right}}}",
    )
    .unwrap();
    let second: Config = serde_yaml::from_str(
        "keys: {bind: {normal: {Alt-Ctrl-F6: move-right, Ctrl-Alt-F6: move-left}}}",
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
        |c| c.keys = Some(serde_yaml::from_str("bind: {normal: {F6: move-left}}").unwrap()),
        |c| c.modes = Some(serde_yaml::from_str("custom: {inherits: normal}").unwrap()),
        |c| c.buffer_types = Some(serde_yaml::from_str("text: {normal: custom}").unwrap()),
        |c| {
            c.key_sources.0.insert(
                vec!["modes".into(), "normal".into(), "motions".into()],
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
