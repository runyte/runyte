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
        .menu_title(Mode::Normal, scope, &KeySequence::parse(keys).unwrap())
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
    let source = "tables:\n  text-normal:\n    bind:\n      F5: {menu: My tools}\n      F5 a: select-all\n      Space y: {menu: \"Yank, and more\"}\n      Space y a: select-all\n";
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
    let keymap = clean("tables: {modal: {bind: {g: {menu: Go places}}}}");
    for scope in [BindingScope::Global, BindingScope::Directory] {
        assert_eq!(title(&keymap, scope, "g").as_deref(), Some("Go places"));
    }
    assert_eq!(
        hint_titles(&keymap, "Space"),
        hint_titles(&built_in, "Space")
    );

    // One that inherits it gives its own, for itself alone.
    let keymap = clean("tables: {text-normal: {bind: {g: {menu: Jump}}}}");
    assert_eq!(
        title(&keymap, BindingScope::Global, "g").as_deref(),
        Some("Jump")
    );
    assert_eq!(
        title(&keymap, BindingScope::Directory, "g").as_deref(),
        Some("Goto")
    );

    // A null drops the title there and keeps the keys.
    let keymap = clean("tables: {text-normal: {bind: {g: null}}}");
    assert_eq!(title(&keymap, BindingScope::Global, "g"), None);
    assert_eq!(
        runs(&keymap, "text-normal", "g g").as_deref(),
        Some("move-file-start")
    );
    assert_eq!(
        title(&keymap, BindingScope::Directory, "g").as_deref(),
        Some("Goto")
    );
    let keymap = clean("tables: {modal: {bind: {Space g: null}}}");
    for scope in [BindingScope::Global, BindingScope::Directory] {
        assert_eq!(title(&keymap, scope, "Space g"), None);
    }
    // The capability is the preset's, whoever titles the menu.
    let keymap = clean("tables: {text-normal: {bind: {Space g: {menu: Version control}}}}");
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
    let source = "tables:\n  modal: {bind: {F5: {menu: Tools}, F5 a: select-all}}\n  text-normal: {bind: {F5 a: null}}\n";
    let keymap = clean(source);
    assert_eq!(title(&keymap, BindingScope::Global, "F5"), None);
    assert_eq!(
        title(&keymap, BindingScope::Directory, "F5").as_deref(),
        Some("Tools")
    );
    // Removed everywhere, the title has no menu, which is reported.
    let (keymap, errors) = compiled("tables: {modal: {bind: {F5: {menu: Tools}}}}");
    assert_eq!(
        errors,
        [
            "tables.modal.bind.F5: no key of table modal or of a table that inherits it begins with F5; the title is left out"
        ]
    );
    assert_eq!(title(&keymap, BindingScope::Global, "F5"), None);
}

#[test]
fn a_title_that_cannot_be_one_is_reported_and_the_rest_loads() {
    let long = "x".repeat(65);
    let cases = [
        (
            "w: {menu: Words}".to_owned(),
            "tables.text-normal.bind.w: w runs an action in table text-normal; a key that runs an action is no menu",
        ),
        (
            "g: {menu: Goto, description: Go}".to_owned(),
            "tables.text-normal.bind.g: a menu entry has only menu",
        ),
        (
            "g: {menu: [Goto]}".to_owned(),
            "tables.text-normal.bind.g: menu must be the menu's title, a text",
        ),
        (
            "g: {menu: \" \"}".to_owned(),
            "tables.text-normal.bind.g: a menu title is 1 through 64 bytes, not only spaces, without control characters",
        ),
        (
            "g: {menu: \"Go\\tto\"}".to_owned(),
            "tables.text-normal.bind.g: a menu title is 1 through 64 bytes, not only spaces, without control characters",
        ),
        (
            format!("g: {{menu: {long}}}"),
            "tables.text-normal.bind.g: a menu title is 1 through 64 bytes, not only spaces, without control characters",
        ),
        (
            "Nope: {menu: Goto}".to_owned(),
            "tables.text-normal.bind.Nope: unknown key code",
        ),
    ];
    for (entry, expected) in cases {
        let source = format!("tables: {{text-normal: {{bind: {{{entry}, F6: undo}}}}}}");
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
    let (_, errors) = compiled("tables: {list: {bind: {F5: {menu: Rows}, F5 a: list-accept}}}");
    assert!(
        errors.contains(&"tables.list.bind.F5: the overlay lists have no menus".to_owned()),
        "{errors:?}"
    );
    // The longest title there can be.
    let keymap = clean(&format!(
        "tables: {{text-normal: {{bind: {{g: {{menu: {}}}}}}}}}",
        "é".repeat(32)
    ));
    assert_eq!(
        title(&keymap, BindingScope::Global, "g"),
        Some("é".repeat(32))
    );
}

#[test]
fn exported_titles_load_to_the_same_hints() {
    let source = "tables:\n  modal: {bind: {F5: {menu: Tools}, F5 a: select-all}}\n  text-normal: {bind: {g: {menu: Jump}, Space g: null}}\n";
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
            "keys: {preset: runyte}\nnamespaces: [{scope: global, modes: [normal], key: g, description: Elsewhere}]\ntables: {modal: {bind: {F5: {menu: Mine}, F5 a: select-all}}}\n",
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
        "keys: {preset: vim}\ntables: {vim-normal: {bind: {Space g: {menu: Version control}}}}",
    );
    assert_eq!(
        title(&keymap, BindingScope::Global, "Space g").as_deref(),
        Some("Version control")
    );
}
