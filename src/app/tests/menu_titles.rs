// SPDX-License-Identifier: MPL-2.0
//! Menu titles: a `{ menu: TITLE }` entry gives a prefix its title in the key
//! hints, help and `:describe-key`, inherited and removed as keys are.
use super::own_presets::{Directory, runs};
use crate::command::Mode;
use crate::config::Config;
use crate::key_hints::KeyHintState;
use crate::keymap::{
    BindingScope, KeySequence, Keymap, configured::compile_configuration, keymap_for,
    table_section::REMOVED_NAMESPACES,
};
use std::sync::Arc;

/// The keymap and errors of `source`, which both fast-pane variants share.
fn compiled(source: &str) -> (Arc<Keymap>, Vec<String>) {
    let config: Config = serde_yaml::from_str(source).unwrap();
    let [plain, fast] = [false, true].map(|fast| compile_configuration(&config, &keymap_for(fast)));
    assert_eq!(plain.errors, fast.errors, "{source}");
    (plain.keymap, plain.errors)
}

#[track_caller]
fn clean(source: &str) -> Arc<Keymap> {
    let (keymap, errors) = compiled(source);
    assert!(errors.is_empty(), "{errors:?}");
    keymap
}

/// The title of the menu `keys` opens in Normal mode in buffers with `scope`.
fn title(keymap: &Keymap, scope: BindingScope, keys: &str) -> Option<String> {
    keymap
        .menu_title(
            Mode::Normal,
            scope,
            None,
            &KeySequence::parse(keys).unwrap(),
        )
        .map(str::to_owned)
}

/// The rows of the key hints after `keys` in Normal mode in text.
fn hint_titles(keymap: &Keymap, keys: &str) -> Vec<(String, String)> {
    let mut hints = KeyHintState::default();
    for key in KeySequence::parse(keys).unwrap().as_slice() {
        hints.observe(*key, Mode::Normal, keymap);
    }
    hints
        .rows(keymap, Mode::Normal)
        .into_iter()
        .filter(|row| row.namespace)
        .map(|row| (row.sequence.to_string(), row.description.into_owned()))
        .collect()
}

#[test]
fn a_menu_entry_titles_a_prefix_in_hints_help_and_describe_key() {
    let source = "key-tables:\n  text-normal:\n    bind:\n      F5: {menu: My tools}\n      F5 a: select-all\n      Space y: {menu: \"Yank, and more\"}\n      Space y a: select-all\n";
    let keymap = clean(source);
    assert_eq!(
        title(&keymap, BindingScope::Global, "F5").as_deref(),
        Some("My tools")
    );
    assert!(
        hint_titles(&keymap, "Space").contains(&("Space y".into(), "Yank, and more".into())),
        "{:?}",
        hint_titles(&keymap, "Space")
    );
    // Only where the table's keys are.
    assert_eq!(title(&keymap, BindingScope::Directory, "F5"), None);

    let mut app = super::App::new(serde_yaml::from_str(source).unwrap(), None).unwrap();
    let help = crate::help::render(
        crate::help::HelpTopic::Text,
        crate::command::GrammarKind::Runyte,
        BindingScope::Global,
        app.keymap(),
        false,
    );
    assert!(help.contains("F5 …"), "{help}");
    let line = help.lines().find(|line| line.contains("F5 …")).unwrap();
    assert!(line.contains("My tools"), "{line}");

    app.execute_command(crate::command::discovery::DESCRIBE_KEY)
        .unwrap();
    super::press(&mut app, ' ');
    super::press(&mut app, 'y');
    assert_eq!(
        app.status,
        "Describe key: Space y (Yank, and more) … · Esc cancels"
    );
    super::key(
        &mut app,
        crate::input::KeyCode::Escape,
        crate::input::Modifiers::NONE,
    );
    // A built-in menu has its title too.
    app.execute_command(crate::command::discovery::DESCRIBE_KEY)
        .unwrap();
    super::press(&mut app, 'g');
    assert_eq!(app.status, "Describe key: g (Goto) … · Esc cancels");
}

#[test]
fn a_title_is_inherited_and_a_child_retitles_or_drops_it() {
    let built_in = keymap_for(false);
    for scope in [BindingScope::Global, BindingScope::Directory] {
        assert_eq!(title(&built_in, scope, "g").as_deref(), Some("Goto"));
        assert_eq!(title(&built_in, scope, "Space g").as_deref(), Some("Git"));
    }

    // A title in a shared table reaches every table that inherits it.
    let keymap = clean("key-tables: {modal: {bind: {g: {menu: Go places}}}}");
    for scope in [BindingScope::Global, BindingScope::Directory] {
        assert_eq!(title(&keymap, scope, "g").as_deref(), Some("Go places"));
    }
    assert_eq!(
        hint_titles(&keymap, "Space"),
        hint_titles(&built_in, "Space")
    );

    // One that inherits it gives its own, for itself alone.
    let keymap = clean("key-tables: {text-normal: {bind: {g: {menu: Jump}}}}");
    assert_eq!(
        title(&keymap, BindingScope::Global, "g").as_deref(),
        Some("Jump")
    );
    assert_eq!(
        title(&keymap, BindingScope::Directory, "g").as_deref(),
        Some("Goto")
    );

    // A null drops the title there and keeps the keys.
    let keymap = clean("key-tables: {text-normal: {bind: {g: null}}}");
    assert_eq!(title(&keymap, BindingScope::Global, "g"), None);
    assert_eq!(
        runs(&keymap, "text-normal", "g g").as_deref(),
        Some("move-file-start")
    );
    assert_eq!(
        title(&keymap, BindingScope::Directory, "g").as_deref(),
        Some("Goto")
    );
    let keymap = clean("key-tables: {modal: {bind: {Space g: null}}}");
    for scope in [BindingScope::Global, BindingScope::Directory] {
        assert_eq!(title(&keymap, scope, "Space g"), None);
    }
    // The capability is the preset's, whoever titles the menu.
    let keymap = clean("key-tables: {text-normal: {bind: {Space g: {menu: Version control}}}}");
    let menu = keymap
        .namespaces_for_scope(Mode::Normal, BindingScope::Global)
        .find(|menu| menu.sequence == KeySequence::parse("Space g").unwrap())
        .unwrap();
    assert_eq!(menu.description, "Version control");
    assert_eq!(
        menu.capability,
        Some(crate::command::CommandCapability::GitProject)
    );
}

#[test]
fn a_title_on_a_prefix_whose_keys_a_child_removes_goes_with_them() {
    let source = "key-tables:\n  modal: {bind: {F5: {menu: Tools}, F5 a: select-all}}\n  text-normal: {bind: {F5 a: null}}\n";
    let keymap = clean(source);
    assert_eq!(title(&keymap, BindingScope::Global, "F5"), None);
    assert_eq!(
        title(&keymap, BindingScope::Directory, "F5").as_deref(),
        Some("Tools")
    );
    // Removed everywhere, the title has no menu, which is reported.
    let (keymap, errors) = compiled("key-tables: {modal: {bind: {F5: {menu: Tools}}}}");
    assert_eq!(
        errors,
        [
            "key-tables.modal.bind.F5: no key of table modal or of a table that inherits it begins with F5; the title is left out"
        ]
    );
    assert_eq!(title(&keymap, BindingScope::Global, "F5"), None);
}

const BAD_TITLE: &str = "key-tables.text-normal.bind.g: a menu title is 1 through 64 bytes, with a visible character and no control or invisible format characters";

#[test]
fn a_title_that_cannot_be_one_is_reported_and_the_rest_loads() {
    let long = "x".repeat(65);
    let cases = [
        (
            "w: {menu: Words}".to_owned(),
            "key-tables.text-normal.bind.w: w runs an action in table text-normal; a key that runs an action is no menu",
        ),
        (
            "g: {menu: Goto, description: Go}".to_owned(),
            "key-tables.text-normal.bind.g: a menu entry has only menu",
        ),
        (
            "g: {menu: [Goto]}".to_owned(),
            "key-tables.text-normal.bind.g: menu must be the menu's title, a text",
        ),
        ("g: {menu: \" \"}".to_owned(), BAD_TITLE),
        ("g: {menu: \"Go\\tto\"}".to_owned(), BAD_TITLE),
        (format!("g: {{menu: {long}}}"), BAD_TITLE),
        ("g: {menu: \"Go\\u200Bto\"}".to_owned(), BAD_TITLE),
        ("g: {menu: \"Go\\u202Eto\"}".to_owned(), BAD_TITLE),
        ("g: {menu: \"Go\\u2028to\"}".to_owned(), BAD_TITLE),
        ("g: {menu: \"\\uFEFF\"}".to_owned(), BAD_TITLE),
        ("g: {menu: \"\\u0301\"}".to_owned(), BAD_TITLE),
        (
            "g: {menu: Goto, capability: GitProject}".to_owned(),
            "key-tables.text-normal.bind.g: capability belongs to the built-in presets",
        ),
        (
            "Nope: {menu: Goto}".to_owned(),
            "key-tables.text-normal.bind.Nope: unknown key or variable \"Nope\"",
        ),
    ];
    for (entry, expected) in cases {
        let source = format!("key-tables: {{text-normal: {{bind: {{{entry}, F6: undo}}}}}}");
        let (keymap, errors) = compiled(&source);
        assert_eq!(errors.len(), 1, "{source}: {errors:?}");
        assert!(errors[0].starts_with(expected), "{source}: {errors:?}");
        assert_eq!(runs(&keymap, "text-normal", "F6").as_deref(), Some("undo"));
        assert_eq!(
            runs(&keymap, "text-normal", "w").as_deref(),
            Some("move-word-forward")
        );
        assert_eq!(
            title(&keymap, BindingScope::Global, "g").as_deref(),
            Some("Goto"),
            "{source}"
        );
    }
    // The overlay lists take sequences, so their prefixes take titles too.
    let keymap = clean("key-tables: {list: {bind: {F5: {menu: Rows}, F5 Down: list-accept}}}");
    assert_eq!(
        keymap.menu_title(
            Mode::List,
            BindingScope::Global,
            None,
            &KeySequence::parse("F5").unwrap()
        ),
        Some("Rows")
    );
    // The longest title there can be.
    let keymap = clean(&format!(
        "key-tables: {{text-normal: {{bind: {{g: {{menu: {}}}}}}}}}",
        "é".repeat(32)
    ));
    assert_eq!(
        title(&keymap, BindingScope::Global, "g"),
        Some("é".repeat(32))
    );
    // An emoji joined by a zero-width joiner shows as one character.
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let keymap = clean(&format!(
        "key-tables: {{text-normal: {{bind: {{g: {{menu: \"{family} Goto\"}}}}}}}}"
    ));
    assert_eq!(
        title(&keymap, BindingScope::Global, "g"),
        Some(format!("{family} Goto"))
    );
    // Two spellings of one key in one table, as for keys.
    let (keymap, errors) = compiled(
        "key-tables: {text-normal: {bind: {F5: {menu: One}, \"F5 \": {menu: Two}, F5 a: undo}}}",
    );
    assert_eq!(
        errors,
        ["key-tables.text-normal.bind.F5 : duplicate normalized key"]
    );
    assert_eq!(
        title(&keymap, BindingScope::Global, "F5").as_deref(),
        Some("One")
    );
}

#[test]
fn exported_titles_load_to_the_same_hints() {
    let source = "key-tables:\n  modal: {bind: {F5: {menu: Tools}, F5 a: select-all}}\n  text-normal: {bind: {g: {menu: Jump}, Space g: null}}\n";
    let keymap = clean(source);
    let exported = crate::keymap::export::yaml(&keymap).unwrap();
    assert!(
        exported.contains("      F5:\n        menu: Tools\n"),
        "{exported}"
    );
    let reloaded = clean(&exported);
    for scope in [BindingScope::Global, BindingScope::Directory] {
        let titles = |keymap: &Keymap| {
            keymap
                .namespaces_for_scope(Mode::Normal, scope)
                .map(|menu| (menu.sequence.to_string(), menu.description.to_string()))
                .collect::<Vec<_>>()
        };
        let mut before = titles(&keymap);
        let mut after = titles(&reloaded);
        before.sort();
        after.sort();
        assert_eq!(before, after, "{scope:?}");
    }
    for keys in ["Space", "g", "m"] {
        assert_eq!(
            hint_titles(&keymap, keys),
            hint_titles(&reloaded, keys),
            "{keys}"
        );
    }
    assert_eq!(title(&reloaded, BindingScope::Global, "Space g"), None);
}

#[test]
fn a_namespaces_section_in_a_preset_file_is_reported_once_and_not_read() {
    let directory = Directory::new(
        "keys: {preset: mine}\n",
        &[(
            "mine",
            "keys: {preset: runyte}\nnamespaces: [{scope: global, modes: [normal], key: g, description: Elsewhere}]\nkey-tables: {modal: {bind: {F5: {menu: Mine}, F5 a: select-all}}}\n",
        )],
    );
    let (keymap, errors) = directory.compiled();
    assert_eq!(
        errors,
        [format!("presets.d/mine.yaml: {REMOVED_NAMESPACES}")]
    );
    assert_eq!(
        title(&keymap, BindingScope::Global, "g").as_deref(),
        Some("Goto")
    );
    assert_eq!(
        title(&keymap, BindingScope::Global, "F5").as_deref(),
        Some("Mine")
    );
}

#[test]
fn the_vim_preset_shows_the_runyte_titles_where_its_keys_are() {
    let keymap = clean("keys: {preset: vim}");
    assert_eq!(
        title(&keymap, BindingScope::Global, "Space g").as_deref(),
        Some("Git")
    );
    let keymap = clean(
        "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {Space g: {menu: Version control}}}}",
    );
    assert_eq!(
        title(&keymap, BindingScope::Global, "Space g").as_deref(),
        Some("Version control")
    );
}

/// The help window shows a title as it is written, braces and all: nothing a
/// person writes is read as a key marker.
#[test]
fn a_title_that_looks_like_a_key_marker_is_shown_as_written() {
    for written in [
        "{key:",
        "{prefix:Nope}",
        "{ui:zzz}",
        "{binding:Space f}",
        "{{key:x}",
    ] {
        let source = format!(
            "key-tables: {{text-normal: {{bind: {{F5: {{menu: {}}}, F5 a: select-all}}}}}}",
            serde_json::to_string(written).unwrap()
        );
        let keymap = clean(&source);
        let help = crate::help::render(
            crate::help::HelpTopic::Text,
            crate::command::GrammarKind::Runyte,
            BindingScope::Global,
            &keymap,
            false,
        );
        let line = help
            .lines()
            .find(|line| line.contains("F5 …"))
            .unwrap_or_else(|| panic!("{help}"));
        assert!(line.ends_with(written), "{written}: {line}");
    }
}

/// A marker that does not resolve against a person's keymap is shown as it is
/// written rather than stopping the page.
#[test]
fn a_marker_that_does_not_resolve_is_kept_as_written() {
    let keymap = clean("key-tables: {modal: {bind: {F5 a: undo}}}");
    let (resolved, offsets) =
        crate::key_spelling::resolve_leniently("a {ui:zzz} b {binding:Space f} c {key:", &keymap);
    assert!(
        resolved.text.starts_with("a {ui:zzz} b "),
        "{}",
        resolved.text
    );
    assert!(resolved.text.ends_with(" c {key:"), "{}", resolved.text);
    assert_eq!(resolved.substitutions.len(), 1);
    assert_eq!(
        offsets.len(),
        "a {ui:zzz} b {binding:Space f} c {key:".chars().count() + 1
    );
}

/// What a hint row shows for the menu `keys` opens after `pending`, with the
/// capability of the active buffer unavailable for `reason`, if given.
fn hint_text(keymap: &Keymap, pending: &str, keys: &str, reason: Option<&str>) -> String {
    let mut hints = KeyHintState::default();
    for key in KeySequence::parse(pending).unwrap().as_slice() {
        hints.observe(*key, Mode::Normal, keymap);
    }
    let mut row = hints
        .rows(keymap, Mode::Normal)
        .into_iter()
        .find(|row| row.sequence == KeySequence::parse(keys).unwrap())
        .unwrap();
    assert!(row.namespace);
    row.unavailable_reason = reason.map(str::to_owned);
    crate::key_hints::key_hint_description(&row)
}

#[test]
fn a_title_wider_than_a_hint_row_is_shortened_by_cells() {
    use unicode_width::UnicodeWidthStr;
    let width = crate::key_hints::KEY_HINT_MAX_DESCRIPTION_WIDTH;
    for title in [
        "x".repeat(64),
        "漢x".repeat(16),
        format!("{}漢", "x".repeat(42)),
    ] {
        let keymap = clean(&format!(
            "key-tables: {{modal: {{bind: {{Space y: {{menu: {title}}}, Space y a: select-all}}}}}}"
        ));
        let text = hint_text(&keymap, "Space", "Space y", None);
        assert!(text.width() <= width, "{text}");
        assert!(text.ends_with("… ›"), "{text}");
        assert!(title.starts_with(text.trim_end_matches("… ›")), "{text}");
    }
    // The reason the menu is unavailable stays whole.
    let keymap = clean(&format!(
        "key-tables: {{modal: {{bind: {{Space g: {{menu: {}}}}}}}}}",
        "Version control ".repeat(4).trim_end()
    ));
    let text = hint_text(&keymap, "Space", "Space g", Some("no Git repository"));
    assert!(text.width() <= width, "{text}");
    assert!(text.ends_with("… › · no Git"), "{text}");
    // A short title is shown whole.
    let keymap = clean("key-tables: {modal: {bind: {Space g: {menu: Version control}}}}");
    assert_eq!(
        hint_text(&keymap, "Space", "Space g", Some("no Git repository")),
        "Version control › · no Git"
    );
}

/// A null in both trees lets `vim-normal` bind the key their own menu starts
/// with, and keeps that menu.
#[test]
fn a_null_in_both_trees_lets_vim_normal_bind_g() {
    let keymap = clean(
        "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {g: undo}}, directory-tree-normal: {bind: {g: null}}, changes-tree-normal: {bind: {g: null}}}",
    );
    assert_eq!(runs(&keymap, "text-normal", "g").as_deref(), Some("undo"));
    for tree in ["directory-tree-normal", "changes-tree-normal"] {
        assert_eq!(runs(&keymap, tree, "g"), None, "{tree}");
        for keys in ["g g", "g e"] {
            assert!(runs(&keymap, tree, keys).is_some(), "{tree} {keys}");
        }
    }
}

/// A null on a prefix removes its title and keeps the keys after it, with a
/// layered preset as without one.
#[test]
fn a_null_on_a_prefix_keeps_the_keys_of_a_layered_preset() {
    let keymap = clean("keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {g: null}}}");
    for keys in ["g v", "g u", "g g"] {
        assert!(runs(&keymap, "text-normal", keys).is_some(), "{keys}");
    }
    assert_eq!(title(&keymap, BindingScope::Global, "g"), None);
    let built_in = clean("keys: {preset: vim}");
    assert_eq!(
        title(&built_in, BindingScope::Global, "g").as_deref(),
        Some("Goto")
    );
    // A binding on the prefix still takes the place of the keys it begins.
    let source = "keys: {preset: vim}\nkey-tables: {text-normal: {bind: {g: undo}}}";
    let (keymap, errors) = compiled(source);
    assert!(errors.is_empty(), "{errors:?}");
    let config: Config = serde_yaml::from_str(source).unwrap();
    assert_eq!(
        compile_configuration(&config, &keymap_for(false)).advice,
        ["key-tables.text-normal.bind.g: the menu g (Goto) of table modal is hidden in this table"]
    );
    assert_eq!(runs(&keymap, "text-normal", "g").as_deref(), Some("undo"));
    assert_eq!(runs(&keymap, "text-normal", "g v"), None);
    // The title's null goes through the export and back.
    let keymap = clean(
        "keys: {preset: vim}\nkey-tables: {vim-normal: {bind: {g: null, F5: {menu: Mine}, F5 a: undo}}}",
    );
    let reloaded = clean(&crate::keymap::export::yaml(&keymap).unwrap());
    assert_eq!(title(&reloaded, BindingScope::Global, "g"), None);
    assert_eq!(
        title(&reloaded, BindingScope::Global, "F5").as_deref(),
        Some("Mine")
    );
    assert!(runs(&reloaded, "text-normal", "g v").is_some());

    // A preset of your own.
    let directory = Directory::new(
        "keys: {preset: mine}\nkey-tables: {modal: {bind: {F5: null}}}\n",
        &[(
            "mine",
            "keys: {preset: runyte}\nkey-tables: {modal: {bind: {F5: {menu: Mine}, F5 a: select-all, F5 b: undo}}}\n",
        )],
    );
    let keymap = directory.clean();
    assert_eq!(
        runs(&keymap, "text-normal", "F5 a").as_deref(),
        Some("select-all")
    );
    assert_eq!(
        runs(&keymap, "text-normal", "F5 b").as_deref(),
        Some("undo")
    );
    assert_eq!(title(&keymap, BindingScope::Global, "F5"), None);
}

/// Tens of thousands of titles cost no more effective-table computations than
/// one, and finding the menus after a prefix looks at that prefix's alone.
/// The bound is on the structure of the work, not on time.
#[test]
fn many_titles_cost_work_by_the_prefixes_asked_for() {
    use crate::keymap::WORK;
    let letters = ('a'..='z').collect::<Vec<_>>();
    let mut bind = String::from("key-tables:\n  text-normal:\n    bind:\n");
    let mut titled = std::collections::HashSet::new();
    for n in 0..5000 {
        let (x, y, z) = (letters[n % 26], letters[n / 26 % 26], letters[n / 676 % 26]);
        let keys = format!("F1 {x} {y} {z} a b c d");
        bind.push_str(&format!("      {keys}: undo\n"));
        let parts = keys.split(' ').collect::<Vec<_>>();
        for length in 1..parts.len() {
            titled.insert(parts[..length].join(" "));
        }
    }
    let without = bind.clone();
    for (n, keys) in titled.iter().enumerate() {
        bind.push_str(&format!("      {keys}: {{menu: T{n}}}\n"));
    }
    assert!(titled.len() > 20_000);
    // The built-in keymaps, and what compiling a configuration first builds
    // once, load on first use: compile once before counting, so that neither
    // measurement pays for them, whichever test ran first.
    for fast in [false, true] {
        let _ = keymap_for(fast);
    }
    let one_title = format!("{without}      F1: {{menu: One}}\n");
    let _ = clean(&one_title);
    let count = |source: &str| {
        WORK.with(|work| work.indices.set(0));
        let keymap = clean(source);
        (keymap, WORK.with(|work| work.indices.get()))
    };
    let (_, one) = count(&one_title);
    let (keymap, many) = count(&bind);
    assert_eq!(one, many);
    WORK.with(|work| work.menu_lookups.set(0));
    let rows = hint_titles(&keymap, "F1");
    assert_eq!(rows.len(), 26);
    assert_eq!(WORK.with(|work| work.menu_lookups.get()), 26);
}

#[test]
fn a_prefix_marker_spells_a_prefix_whose_title_is_gone() {
    for source in [
        "key-tables: {modal: {bind: {Space g: null}}}",
        "key-tables: {modal: {bind: {Space: null}}}",
        "key-tables: {modal: {bind: {Space l: null}}}",
    ] {
        let keymap = clean(source);
        for prefix in ["Space g", "Space", "Space l"] {
            assert_eq!(
                crate::key_spelling::resolve(&format!("{{prefix:{prefix}}}"), &keymap)
                    .unwrap()
                    .text,
                prefix,
                "{source}"
            );
        }
    }
}

/// A table no buffer type starts in has its titles where the editor is in it.
#[test]
fn an_entered_mode_shows_its_own_titles() {
    let keymap = clean(
        "key-tables:\n  mine: {inherits: common, bind: {F5: {menu: Mine}, F5 a: select-all}}\n  text-normal: {bind: {F6: {action: mode-enter, arg: mine}}}\n",
    );
    let mine = keymap.mode_graph().unwrap().id("mine");
    let f5 = KeySequence::parse("F5").unwrap();
    assert_eq!(
        keymap.menu_title(Mode::Normal, BindingScope::Global, mine, &f5),
        Some("Mine")
    );
    assert_eq!(
        keymap.menu_title(Mode::Normal, BindingScope::Global, None, &f5),
        None
    );
    // And in the key hints the editor shows there.
    let keymap = clean(
        "key-tables:\n  mine: {inherits: common, bind: {Space y: {menu: Yours}, Space y a: undo}}\n  text-normal: {bind: {F6: {action: mode-enter, arg: mine}}}\n",
    );
    let mine = keymap.mode_graph().unwrap().id("mine");
    let mut hints = KeyHintState::default();
    hints.observe_named(
        crate::input::KeyStroke::char(' '),
        Mode::Normal,
        BindingScope::Global,
        mine,
        &keymap,
    );
    assert!(
        hints
            .rows_named(&keymap, Mode::Normal, BindingScope::Global, mine)
            .iter()
            .any(|row| row.namespace && row.description == "Yours")
    );
    let mut app = super::App::new(
        serde_yaml::from_str(
            "key-tables:\n  mine: {inherits: common, bind: {F5: {menu: Mine}, F5 a: select-all, Space y: {menu: Yours}, Space y a: undo}}\n  text-normal: {bind: {F6: {action: mode-enter, arg: mine}}}\n",
        )
        .unwrap(),
        None,
    )
    .unwrap();
    super::key(
        &mut app,
        crate::input::KeyCode::Function(6),
        crate::input::Modifiers::NONE,
    );
    app.execute_command(crate::command::discovery::DESCRIBE_KEY)
        .unwrap();
    super::press(&mut app, ' ');
    super::press(&mut app, 'y');
    assert_eq!(app.status, "Describe key: Space y (Yours) … · Esc cancels");

    // A Vim operator's pending table.
    let keymap =
        clean("keys: {preset: vim}\nkey-tables: {operator-pending: {bind: {g: {menu: Go to}}}}");
    let graph = keymap.mode_graph().unwrap();
    let g = KeySequence::parse("g").unwrap();
    assert_eq!(
        keymap.menu_title(
            Mode::Normal,
            BindingScope::Global,
            graph.id("delete-pending"),
            &g
        ),
        Some("Go to")
    );
    assert_eq!(
        keymap.menu_title(Mode::Normal, BindingScope::Global, None, &g),
        Some("Goto")
    );
}

/// Titles follow the keys when the leader or the window prefix moves.
#[test]
fn titles_follow_a_moved_leader_and_window_key() {
    let keymap = clean("keys: {variables: {Leader: Ctrl-x, Window: Ctrl-q}}");
    assert_eq!(
        title(&keymap, BindingScope::Global, "Ctrl-x g").as_deref(),
        Some("Git")
    );
    assert_eq!(
        title(&keymap, BindingScope::Global, "Ctrl-q").as_deref(),
        Some("Pane commands")
    );
    let keymap = clean(
        "keys: {variables: {Leader: Ctrl-x}}\nkey-tables: {modal: {bind: {Leader y: {menu: Yours}, Leader y a: undo}}}",
    );
    assert_eq!(
        title(&keymap, BindingScope::Global, "Ctrl-x y").as_deref(),
        Some("Yours")
    );
}

#[test]
fn titles_go_through_the_export_without_the_preset() {
    let source = "keys: {preset: null}\nkey-tables:\n  text-normal: {bind: {\":\": open-command-palette, i: [{action: mode-enter, arg: insert}], F5: {menu: Mine}, F5 a: undo}}\n  text-select: {bind: {Esc: {action: mode-enter, arg: normal}}}\n  text-insert: {bind: {Esc: {action: mode-enter, arg: normal}}}\n  text-replace: {bind: {Esc: {action: mode-enter, arg: normal}}}\n  terminal-typing: {bind: {'Ctrl-\\': {action: mode-enter, arg: normal}}}\n";
    let keymap = clean(source);
    assert_eq!(
        title(&keymap, BindingScope::Global, "F5").as_deref(),
        Some("Mine")
    );
    let reloaded = clean(&crate::keymap::export::yaml(&keymap).unwrap());
    assert_eq!(
        title(&reloaded, BindingScope::Global, "F5").as_deref(),
        Some("Mine")
    );
}
