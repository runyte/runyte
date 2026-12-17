// SPDX-License-Identifier: MPL-2.0
//! The control tables against the 0.5 defaults they replaced, and the model's
//! own rules.
use super::defaults::{Decl, TableId};
use super::legacy::{self, GRID};
use super::table::{Condition, Origin, Resolution, Resolver, Table, Tables, control_key, fold_tab};
use super::*;
use Action::*;

fn key(spelling: &str) -> KeyStroke {
    KeyStroke::parse(spelling).unwrap()
}

/// What `key` does for `owner` with the variable entries applying or
/// switched off.
fn lookup_active(map: &Bindings, owner: Owner, key: KeyStroke, active: bool) -> Option<Action> {
    if active {
        map.lookup(owner, key)
    } else {
        map.lookup_without_variables(owner, key)
    }
}

/// The built-in tables with the leader on `leader`, or `None` where the
/// leader lands on keys another entry of a built-in table is written for,
/// which a configuration refuses.
fn with_leader(spelling: &str) -> Option<Bindings> {
    let variables = crate::keymap::variables::Variables::fallback()
        .layer(&[("Leader".into(), spelling.into())], true)
        .0;
    compile(None, &variables)
        .ok()
        .map(|compiled| compiled.bindings)
}

/// The leaders of [`LEADERS`] that land on another entry's keys in the
/// leader entry's table or a nearer one, where the leader's entry cancels:
/// `j` and `k` on the menus' own, `Enter` on the menus' accept, `Tab` on the
/// list menus' back, `Backspace` on the tree destination's, `r` on the path
/// menu's copy target. On the document preview's keys the leader's entry,
/// which only keeps it open, is left out instead.
const CONFLICTING_LEADERS: [&str; 6] = ["j", "k", "r", "Enter", "Tab", "Backspace"];

/// The control tables `source` writes as `TABLE: { KEY: STEPS }`, loaded as
/// `key-tables.TABLE.bind` in a configuration, and what was wrong.
fn configured(source: &str) -> (Bindings, Vec<String>) {
    let tables: Value = serde_yaml::from_str(source).unwrap();
    let mut key_tables = serde_yaml::Mapping::new();
    for (name, bind) in tables.as_mapping().expect("tables by name") {
        let mut table = serde_yaml::Mapping::new();
        table.insert("bind".into(), bind.clone());
        key_tables.insert(name.clone(), table.into());
    }
    let mut document = serde_yaml::Mapping::new();
    document.insert("key-tables".into(), key_tables.into());
    let config: crate::config::Config = serde_yaml::from_value(Value::Mapping(document)).unwrap();
    let compiled =
        crate::keymap::configured::compile_configuration(&config, crate::keymap::default_keymap());
    (compiled.keymap.ui().clone(), compiled.errors)
}

fn grid() -> impl Iterator<Item = KeyStroke> {
    (0..64).flat_map(|bits| {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        GRID.into_iter()
            .map(move |code| KeyStroke::new(code, modifiers))
    })
}

/// The controls that 0.5 kept the leader out of and that take it since D25
/// was decided with the leader as a variable.
const D25_LEADERS: [Owner; 4] = [
    Owner::SessionDirectory,
    Owner::SessionInventory,
    Owner::PluginPicker,
    Owner::PluginConfirmation,
];

/// Leaders compared key by key. A leader spelled `BackTab` or `Shift-Tab` is
/// left out here; `a_shift_tab_leader_is_one_key_too` covers it.
const LEADERS: [&str; 15] = [
    "Space",
    "j",
    "k",
    "r",
    "Enter",
    "Shift-Enter",
    "Esc",
    "Tab",
    "Down",
    "Ctrl-Down",
    "Ctrl-c",
    "Ctrl-n",
    "Alt-j",
    "F8",
    "Backspace",
];

const NAMED: [KeyCode; 12] = [
    KeyCode::Escape,
    KeyCode::Enter,
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::BackTab,
    KeyCode::Tab,
];

/// The approved normalisations of the 0.5 defaults: decision D5, rows 1 to 5
/// of section A of `inventory-0a1-control-defaults.md`. `None` means the
/// 0.5 default stands. `old` is the 0.5 default map without a leader.
///
/// Row 6 (`tree-delete` `y Y n N` exact) and the filesystem confirmation's
/// `P` were matched by their executors in 0.5; they are entries now
/// (`option_key`).
fn approved(owner: Owner, key: KeyStroke, old: &legacy::Bindings) -> Option<Option<Action>> {
    path_copy_key(owner, key)
        .or_else(|| option_key(owner, key))
        .or_else(|| review_scroll(owner, key))
        .or_else(|| shared_parent(owner, key))
        .or_else(|| normalised(owner, key, old))
}

/// The confirmations' option keys, entries since 5d: exact, Shift dropped
/// from a character as on every key.
fn option_key(owner: Owner, key: KeyStroke) -> Option<Option<Action>> {
    let key = control_key(key);
    if !key.modifiers.is_empty() {
        return None;
    }
    match (owner, key.code) {
        (Owner::TreeDelete, KeyCode::Char('y' | 'Y')) => Some(Some(Yes)),
        (Owner::TreeDelete, KeyCode::Char('n' | 'N')) => Some(Some(No)),
        (Owner::FilesystemConfirmation, KeyCode::Char('P')) => Some(Some(AcceptPermanent)),
        // The context review's, entries since the integration fixes.
        (Owner::ContextReview, KeyCode::Char('x')) => Some(Some(Revoke)),
        (Owner::ContextReview, KeyCode::Char('r')) => Some(Some(ToggleRemember)),
        (Owner::ContextReview, KeyCode::Char('n')) => Some(Some(NextIdentity)),
        (Owner::ContextReview, KeyCode::Char('1')) => Some(Some(ToggleRead)),
        (Owner::ContextReview, KeyCode::Char('2')) => Some(Some(ToggleWrite)),
        _ => None,
    }
}

/// The path menu's copy targets, which 0.5 read with any modifiers and its
/// table writes as `Any-` entries since the integration fixes.
fn path_copy_key(owner: Owner, key: KeyStroke) -> Option<Option<Action>> {
    if owner != Owner::PathActions {
        return None;
    }
    match control_key(key).code {
        KeyCode::Char('s') => Some(Some(CopyToClipboard)),
        KeyCode::Char('r') => Some(Some(CopyToRegister)),
        _ => None,
    }
}

/// The context review's scrolling keys, which 0.5 read from the Normal
/// table and its own table declares since 5f: exact.
fn review_scroll(owner: Owner, key: KeyStroke) -> Option<Option<Action>> {
    if owner != Owner::ContextReview {
        return None;
    }
    let key = control_key(key);
    let ctrl = key.modifiers == Modifiers::CONTROL;
    match key.code {
        KeyCode::PageUp if key.modifiers.is_empty() => Some(Some(PageUp)),
        KeyCode::PageDown if key.modifiers.is_empty() => Some(Some(PageDown)),
        KeyCode::Char('b') if ctrl => Some(Some(PageUp)),
        KeyCode::Char('f') if ctrl => Some(Some(PageDown)),
        KeyCode::Char('u') if ctrl => Some(Some(HalfPageUp)),
        KeyCode::Char('d') if ctrl => Some(Some(HalfPageDown)),
        KeyCode::Char('G') if key.modifiers.is_empty() => Some(Some(Last)),
        _ => None,
    }
}

/// The context review's scrolling actions, whose labels gained its own
/// scrolling keys (5f).
fn review_scroll_action(owner: Owner, action: Action) -> bool {
    owner == Owner::ContextReview
        && matches!(
            action,
            PageUp | PageDown | HalfPageUp | HalfPageDown | First | Last
        )
}

/// The context review's scrolling labels: its single keys, in table order.
fn review_scroll_label(owner: Owner, action: Action) -> Option<&'static [&'static str]> {
    if owner != Owner::ContextReview {
        return None;
    }
    match action {
        First => Some(&["Home"]),
        Last => Some(&["End", "G"]),
        PageUp => Some(&["PageUp", "Ctrl-b"]),
        PageDown => Some(&["PageDown", "Ctrl-f"]),
        HalfPageUp => Some(&["Ctrl-u"]),
        HalfPageDown => Some(&["Ctrl-d"]),
        _ => None,
    }
}

/// Decision D25: a control that inherits a shared parent takes the parent's
/// keys and their matching policy (the second table of section A of
/// `inventory-0a1-control-defaults.md`).
fn shared_parent(owner: Owner, key: KeyStroke) -> Option<Option<Action>> {
    // D25: Shift is ignored on a character key as on every other key. 0.5
    // matched these built-in keys against the stroke as pressed, so Shift
    // with them did nothing.
    let pressed = |code, modifiers: Modifiers, action| {
        (key.code == code && key.modifiers == modifiers | Modifiers::SHIFT).then_some(Some(action))
    };
    let shift = match owner {
        Owner::PluginChoice => pressed(KeyCode::Char(' '), Modifiers::NONE, ToggleSelection),
        Owner::MacroReplay => pressed(KeyCode::Char('c'), Modifiers::CONTROL, Cancel),
        Owner::KeyHints => pressed(KeyCode::Char('n'), Modifiers::CONTROL, Next)
            .or_else(|| pressed(KeyCode::Char('p'), Modifiers::CONTROL, Previous)),
        _ => None,
    };
    if shift.is_some() {
        return shift;
    }
    let key = control_key(key);
    let control = key.modifiers.contains(Modifiers::CONTROL);
    let plain = key.modifiers.is_empty();
    let ctrl = |character, action| {
        (control && key.code == KeyCode::Char(character)).then_some(Some(action))
    };
    match owner {
        // D25: list-close and provider-reload take menu's Any- navigation and
        // Any-Enter, and j and k move; Tab stays next.
        Owner::ListClose | Owner::ProviderReload => match key.code {
            KeyCode::Down | KeyCode::Tab => Some(Some(Next)),
            KeyCode::Up => Some(Some(Previous)),
            KeyCode::Enter => Some(Some(Accept)),
            KeyCode::Char('j') => Some(plain.then_some(Next)),
            KeyCode::Char('k') => Some(plain.then_some(Previous)),
            _ => ctrl('c', Cancel)
                .or_else(|| ctrl('n', Next))
                .or_else(|| ctrl('p', Previous)),
        },
        // D25: provider-overwrite and plugin-confirmation accept Any-Enter and
        // cancel on Any-Ctrl-c.
        Owner::ProviderOverwrite | Owner::PluginConfirmation => match key.code {
            KeyCode::Enter => Some(Some(Accept)),
            _ => ctrl('c', Cancel),
        },
        // D25: the plugin picker uses Any- keys and takes Any-Tab next.
        Owner::PluginPicker => match key.code {
            KeyCode::Enter => Some(Some(Accept)),
            KeyCode::Tab => Some(Some(Next)),
            _ => ctrl('c', Cancel)
                .or_else(|| ctrl('n', Next))
                .or_else(|| ctrl('p', Previous)),
        },
        // D25: the plugin form uses Any- keys and gains Ctrl-b/f/a/e.
        Owner::PluginForm => match key.code {
            KeyCode::Enter => Some(Some(Accept)),
            _ => ctrl('c', Cancel)
                .or_else(|| ctrl('b', MoveLeft))
                .or_else(|| ctrl('f', MoveRight))
                .or_else(|| ctrl('a', MoveStart))
                .or_else(|| ctrl('e', MoveEnd)),
        },
        // D25: the plugin choice inherits the form: Any- keys, Any-Left and
        // Any-Right, and Ctrl-b/f move.
        Owner::PluginChoice => match key.code {
            KeyCode::Enter => Some(Some(Accept)),
            KeyCode::Left => Some(Some(MoveLeft)),
            KeyCode::Right => Some(Some(MoveRight)),
            _ => ctrl('c', Cancel)
                .or_else(|| ctrl('b', MoveLeft))
                .or_else(|| ctrl('f', MoveRight)),
        },
        // D25: the stash confirmation and the pane-number question cancel on
        // Any-Ctrl-c.
        Owner::StashConfirmation | Owner::TreeDestination => ctrl('c', Cancel),
        // D25: the context and path menus move on Any-Ctrl-n and Any-Ctrl-p.
        Owner::ContextActions | Owner::PathActions => {
            ctrl('n', Next).or_else(|| ctrl('p', Previous))
        }
        // D25: the program and list menus move on j and k.
        Owner::ProgramActions
        | Owner::BufferActions
        | Owner::TerminalActions
        | Owner::SessionActions => match key.code {
            KeyCode::Char('j') => Some(plain.then_some(Next)),
            KeyCode::Char('k') => Some(plain.then_some(Previous)),
            _ => None,
        },
        // D25: the filesystem review takes Any-BackTab previous.
        Owner::FilesystemConfirmation => (key.code == KeyCode::BackTab).then_some(Some(Previous)),
        // D25: the session inventory takes Any-Tab next.
        Owner::SessionInventory => (key.code == KeyCode::Tab).then_some(Some(Next)),
        // D25: the text confirmation gains Ctrl-b/f/a/e.
        Owner::TextConfirmation => ctrl('b', MoveLeft)
            .or_else(|| ctrl('f', MoveRight))
            .or_else(|| ctrl('a', MoveStart))
            .or_else(|| ctrl('e', MoveEnd)),
        // D25: the finder keeps its exact Tab; a modified Tab is next.
        Owner::Finder => (key.code == KeyCode::Tab && !plain).then_some(Some(Next)),
        _ => None,
    }
}

/// Decision D5, rows 1 to 5.
fn normalised(owner: Owner, key: KeyStroke, old: &legacy::Bindings) -> Option<Option<Action>> {
    let key = control_key(key);
    match owner {
        Owner::ContextActions | Owner::PathActions => match key.code {
            // D5, row 1: Down, Up and Enter become Any-.
            KeyCode::Down => Some(Some(Next)),
            KeyCode::Up => Some(Some(Previous)),
            KeyCode::Enter => Some(Some(Accept)),
            // D5, row 2: j and k become exact.
            KeyCode::Char('j') => Some(key.modifiers.is_empty().then_some(Next)),
            KeyCode::Char('k') => Some(key.modifiers.is_empty().then_some(Previous)),
            _ => None,
        },
        _ if owner.is_prompt() => {
            // D5, row 3: the named keys of the four prompts become Any-.
            if NAMED.contains(&key.code) {
                return Some(old.lookup_with_leader(
                    owner,
                    fold_tab(KeyStroke::plain(key.code)),
                    false,
                ));
            }
            // D5, row 4: Alt-b and Alt-f become exact; with Ctrl held the
            // Ctrl entries decide as before.
            let alt_only = key.modifiers.contains(Modifiers::ALT)
                && !key.modifiers.contains(Modifiers::CONTROL);
            match key.code {
                KeyCode::Char('b') if alt_only => {
                    Some((key.modifiers == Modifiers::ALT).then_some(WordLeft))
                }
                KeyCode::Char('f') if alt_only => {
                    Some((key.modifiers == Modifiers::ALT).then_some(WordRight))
                }
                _ => None,
            }
        }
        // D5, row 5: tree-delete's Enter and Esc (cancel) become Any-.
        Owner::TreeDelete => {
            matches!(key.code, KeyCode::Enter | KeyCode::Escape).then_some(Some(Cancel))
        }
        _ => None,
    }
}

/// What the tables must resolve: the 0.5 result, except for the approved
/// normalisations and for `Shift-Tab`, which is `BackTab` with Shift (plan
/// "Control tables": `Shift-Tab` and `BackTab` are one spelling). The leader
/// keeps its 0.5 precedence over both.
fn expected(
    owner: Owner,
    key: KeyStroke,
    old: &legacy::Bindings,
    defaults: &legacy::Bindings,
    leader_active: bool,
) -> Option<Action> {
    // Shift-Tab: a Tab with Shift and a BackTab are read as BackTab with
    // Shift.
    let key = fold_tab(key);
    let with = old.lookup_with_leader(owner, key, leader_active);
    if with != old.lookup_with_leader(owner, key, false) {
        return with;
    }
    if let Some(normalised) = approved(owner, key, defaults) {
        // A person's list replaces the approved default as it replaced the
        // 0.5 one, and a person's key is theirs.
        let person = with.is_some_and(|action| old.explicitly_configured(owner, action));
        let replaced = normalised.is_some_and(|action| old.explicitly_configured(owner, action));
        return if person {
            with
        } else if replaced {
            None
        } else {
            normalised
        };
    }
    with
}

#[test]
fn built_in_tables_parse_validate_and_cover_every_owner() {
    let tables = Tables::built_in().unwrap();
    assert_eq!(TableId::ALL.len(), defaults::TABLES.len());
    assert_eq!(TableId::ALL.len(), 38, "the proposal's 38 tables");
    for owner in Owner::ALL {
        let chain = tables.chain(owner);
        assert_eq!(chain[0], defaults::table_of(owner), "{owner:?}");
        assert!(
            !chain.contains(&TableId::Navigation) || chain[0] != TableId::Navigation,
            "navigation is no control's own table"
        );
        // The document preview's leader entry keeps it open (item 5 of the
        // 5i review), where 0.5 kept `Space` open whatever the leader was.
        // D25's exception is closed: the session pickers, the plugin picker
        // and the plugin confirmation take their parents' or their own.
        assert_eq!(
            tables.leader(owner).is_some(),
            legacy::inherits_leader(owner)
                || owner == Owner::NativePreview
                || D25_LEADERS.contains(&owner),
            "{owner:?} takes the leader exactly as in 0.5"
        );
    }
    // Every key code a table names is in the grid the equivalence tests
    // enumerate, so no entry escapes them.
    for &id in TableId::ALL {
        for entry in &tables.table(id).entries {
            assert!(
                GRID.contains(&entry.key.code),
                "{}: {} is outside the grid",
                id.name(),
                entry.spelling
            );
        }
    }
    // Every table is some owner's table or a parent of one.
    for &id in TableId::ALL {
        assert!(
            Owner::ALL
                .into_iter()
                .any(|owner| tables.chain(owner).contains(&id)),
            "{} is unused",
            id.name()
        );
    }
}

#[test]
fn leader_entries_record_the_condition_their_callers_evaluate() {
    use super::table::Condition::*;
    let tables = Tables::built_in().unwrap();
    for owner in Owner::ALL {
        // `None` inside: the entry has no condition. The confirmations and
        // the plugin manager's return evaluate `input-empty` as
        // `App::space_dismisses_input_overlay`, the pickers as their query
        // being empty.
        let expected = match owner {
            Owner::ContextActions
            | Owner::Path
            | Owner::PathActions
            | Owner::ProgramActions
            | Owner::BufferActions
            | Owner::TerminalActions
            | Owner::SessionActions
            | Owner::ListClose
            | Owner::ProviderReload
            | Owner::ProviderOverwrite
            // D27: unconditional at the ordinary confirmations.
            | Owner::Confirmation
            | Owner::StashConfirmation
            | Owner::FilesystemConfirmation
            | Owner::TreeDestination
            | Owner::TreeDelete
            | Owner::PluginConfirmation
            | Owner::NativePreview => Some(None),
            Owner::TextConfirmation
            | Owner::PluginManagerActions
            | Owner::FilePicker
            | Owner::Finder
            | Owner::SessionDirectory
            | Owner::SessionInventory
            | Owner::PluginPicker => Some(Some(InputEmpty)),
            _ => None,
        };
        let entry = tables.leader(owner);
        assert_eq!(entry.map(|entry| entry.condition), expected, "{owner:?}");
        let action = if owner == Owner::NativePreview {
            KeepOpenAndContinue
        } else {
            Cancel
        };
        assert!(entry.is_none_or(|entry| entry.action == action));
    }
}

#[test]
fn a_table_reached_by_two_paths_is_refused() {
    let tables = Tables::built_in().unwrap();
    assert!(tables.check().is_ok());
    // command-prompt -> program-prompt -> prompt, and command-prompt ->
    // prompt.
    let diamond = Tables::built_in().unwrap().with_parents(
        TableId::CommandPrompt,
        &[TableId::ProgramPrompt, TableId::Prompt],
    );
    assert_eq!(
        diamond.check(),
        Err("command-prompt reaches prompt by two paths".to_owned())
    );
    // prompt -> command-prompt -> prompt.
    let cycle = Tables::built_in()
        .unwrap()
        .with_parents(TableId::Prompt, &[TableId::CommandPrompt]);
    assert!(cycle.check().is_err());
}

#[test]
fn built_in_tables_have_no_tie_on_any_key() {
    let tables = Tables::built_in().unwrap();
    for &id in TableId::ALL {
        let table = tables.table(id);
        for key in grid().map(control_key) {
            let mut matching = table
                .entries
                .iter()
                .filter(|entry| entry.matches(key))
                .collect::<Vec<_>>();
            let Some(best) = matching.iter().map(|entry| entry.rank()).min() else {
                continue;
            };
            matching.retain(|entry| entry.rank() == best);
            assert!(
                matching
                    .windows(2)
                    .all(|pair| pair[0].action == pair[1].action),
                "{}: {key:?} ties between {:?}",
                id.name(),
                matching
                    .iter()
                    .map(|entry| entry.spelling.clone())
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn a_tie_between_different_actions_is_refused() {
    let decl = Decl::new;
    for entries in [
        vec![
            decl("Any-Ctrl-b", Some(MoveLeft)),
            decl("Any-Alt-b", Some(WordLeft)),
        ],
        vec![decl("Enter", Some(Accept)), decl("Enter", Some(Cancel))],
        vec![decl("Any-Esc", Some(Cancel)), decl("Any-Esc", None)],
    ] {
        let table = Table::declared("tie", &[], &entries).unwrap();
        assert!(table.validate().is_err(), "{entries:?}");
    }
    for entries in [
        vec![
            decl("Any-Ctrl-c", Some(Copy)),
            decl("Any-Super-c", Some(Copy)),
        ],
        vec![decl("Enter", Some(Accept)), decl("Any-Enter", None)],
        vec![
            decl("Any-Ctrl-b", Some(MoveLeft)),
            decl("Alt-b", Some(WordLeft)),
        ],
    ] {
        let table = Table::declared("no tie", &[], &entries).unwrap();
        assert!(table.validate().is_ok(), "{entries:?}");
    }
}

impl std::fmt::Debug for Decl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {:?}", self.spelling, self.action)
    }
}

#[test]
fn resolution_orders_exact_specific_own_and_skips_or_stops() {
    let decl = Decl::new;
    let child = Table::declared(
        "child",
        &[],
        &[
            decl("Any-Ctrl-Down", Some(PageDown)),
            decl("Any-Down", Some(Next)),
            decl("Ctrl-Alt-Down", Some(Last)),
            decl("Any-Ctrl-n", None),
            decl("Any-Home", Some(SplitVertical)),
        ],
    )
    .unwrap();
    let parent = Table::declared(
        "parent",
        &[],
        &[
            decl("Up", Some(Previous)),
            decl("Any-Ctrl-n", Some(Next)),
            decl("Any-Home", Some(First)),
            decl("Any-Shift-Down", Some(Accept)),
        ],
    )
    .unwrap();
    // The session inventory has every action used here except
    // split-vertical.
    let resolver = Resolver::over(Owner::SessionInventory, vec![&child, &parent]);
    let resolve = |spelling| {
        resolver
            .resolve(control_key(key(spelling)))
            .and_then(|e| e.action)
    };
    // Exact before Any-.
    assert_eq!(resolve("Ctrl-Alt-Down"), Some(Last));
    // More required modifiers first.
    assert_eq!(resolve("Ctrl-Shift-Down"), Some(PageDown));
    assert_eq!(resolve("Alt-Down"), Some(Next));
    // Own before inherited, even an inherited entry with more modifiers.
    assert_eq!(resolve("Shift-Down"), Some(Next));
    // Inherited when the child has nothing.
    assert_eq!(resolve("Up"), Some(Previous));
    assert_eq!(resolve("Shift-Up"), None);
    // null stops the search.
    assert_eq!(resolve("Ctrl-n"), None);
    // An action the owner lacks is skipped and the search continues.
    assert_eq!(resolve("Home"), Some(First));
}

#[test]
fn built_in_rules_appear_where_the_proposal_needs_them() {
    let map = Bindings::default();
    // Exact over Any-: the finder's plain Tab toggles, a modified Tab is
    // next.
    assert_eq!(map.lookup(Owner::Finder, key("Tab")), Some(ToggleMode));
    assert_eq!(map.lookup(Owner::Finder, key("Ctrl-Tab")), Some(Next));
    // Skipping: the file picker has no toggle-mode, so Tab reaches Any-Tab.
    assert_eq!(map.lookup(Owner::FilePicker, key("Tab")), Some(Next));
    assert_eq!(map.lookup(Owner::TextPrompt, key("Up")), None);
    // Own before inherited: the command prompt's Home is first.
    assert_eq!(map.lookup(Owner::CommandPrompt, key("Home")), Some(First));
    assert_eq!(map.lookup(Owner::PathPrompt, key("Home")), Some(MoveStart));
    // Navigation before the prompt in pickers.
    assert_eq!(map.lookup(Owner::FilePicker, key("Ctrl-u")), Some(PageUp));
    assert_eq!(
        map.lookup(Owner::PathPrompt, key("Ctrl-u")),
        Some(DeleteToStart)
    );
    // Depth before rank: question's Any-Tab decides Tab before menu's
    // Any-Tab cancel.
    assert_eq!(map.lookup(Owner::ListClose, key("Tab")), Some(Next));
    assert_eq!(map.lookup(Owner::ProgramActions, key("Tab")), Some(Cancel));
    // D25: the session and plugin pickers and the plugin confirmation take
    // the leader too.
    assert_eq!(
        map.lookup(Owner::SessionInventory, key("Space")),
        Some(Cancel)
    );
    assert_eq!(map.lookup(Owner::PluginPicker, key("Space")), Some(Cancel));
    assert_eq!(
        map.lookup(Owner::PluginConfirmation, key("Space")),
        Some(Cancel)
    );
}

#[test]
fn defaults_equal_the_0_5_defaults_apart_from_the_approved_normalisations() {
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    for spelling in LEADERS {
        let leader = key(spelling);
        let Some(new) = with_leader(spelling) else {
            assert!(CONFLICTING_LEADERS.contains(&spelling), "leader {spelling}");
            continue;
        };
        assert!(
            !CONFLICTING_LEADERS.contains(&spelling),
            "leader {spelling}"
        );
        let old = legacy::Bindings::with_leader(leader);
        compare_with_0_5(&new, &old, &defaults, leader, spelling);
    }
}

/// `new` against the 0.5 defaults under `leader`. The leader is an entry of
/// the tables that had its role: a table's own entry for its key comes
/// before the leader's entry it inherits, where 0.5 let the leader win.
fn compare_with_0_5(
    new: &Bindings,
    old: &legacy::Bindings,
    defaults: &legacy::Bindings,
    leader: KeyStroke,
    spelling: &str,
) {
    for owner in Owner::ALL {
        for key in grid() {
            for active in [true, false] {
                let found = lookup_active(new, owner, key, active);
                let expected = expected(owner, key, old, defaults, active);
                if found != expected
                    && active
                    && control_key(key) == control_key(leader)
                    && found == new.lookup_without_variables(owner, key)
                {
                    continue;
                }
                // D25: these cancel with the leader now.
                if found != expected
                    && active
                    && D25_LEADERS.contains(&owner)
                    && control_key(key) == control_key(leader)
                    && found == Some(Cancel)
                {
                    continue;
                }
                // The preview keeps the leader and the window key open, as
                // the variables are and exactly, where 0.5 kept `Space` and
                // `Ctrl-w` open with any modifiers;
                // `the_preview_keeps_the_leader_and_the_window_key_open`.
                if owner == Owner::NativePreview
                    && (found == Some(KeepOpenAndContinue) || expected == Some(KeepOpenAndContinue))
                    && key.code != KeyCode::Char(':')
                {
                    continue;
                }
                assert_eq!(
                    found, expected,
                    "{owner:?} {key:?} leader {spelling} active {active}"
                );
            }
        }
    }
}

#[test]
fn a_shift_tab_leader_resolves_as_the_0_5_shift_back_tab_leader() {
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    let old = legacy::Bindings::with_leader(key("Shift-BackTab"));
    for spelling in ["BackTab", "Shift-Tab"] {
        let new = with_leader(spelling).expect("no conflict");
        compare_with_0_5(&new, &old, &defaults, key(spelling), spelling);
    }
}

/// D25: hints that list keys a control now inherits.
const SHARED_PARENT_LABELS: &[(Owner, Action, &[&str])] = &[
    (Owner::ContextActions, Next, &["Down", "Ctrl-n", "j"]),
    (
        Owner::ContextActions,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::PathActions, Next, &["Down", "Ctrl-n", "j"]),
    (
        Owner::PathActions,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::ProgramActions, Next, &["Down", "Ctrl-n", "j"]),
    (
        Owner::ProgramActions,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::BufferActions, Next, &["Down", "Ctrl-n", "j"]),
    (
        Owner::BufferActions,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::TerminalActions, Next, &["Down", "Ctrl-n", "j"]),
    (
        Owner::TerminalActions,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::SessionActions, Next, &["Down", "Ctrl-n", "j"]),
    (
        Owner::SessionActions,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::ListClose, Next, &["Down", "Tab", "Ctrl-n", "j"]),
    (
        Owner::ListClose,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::ProviderReload, Next, &["Down", "Tab", "Ctrl-n", "j"]),
    (
        Owner::ProviderReload,
        Previous,
        &["Up", "Ctrl-p", "k", "BackTab"],
    ),
    (Owner::PluginForm, MoveLeft, &["Left", "Ctrl-b"]),
    (Owner::PluginForm, MoveRight, &["Right", "Ctrl-f"]),
    (Owner::PluginForm, MoveStart, &["Home", "Ctrl-a"]),
    (Owner::PluginForm, MoveEnd, &["End", "Ctrl-e"]),
    (Owner::PluginChoice, MoveLeft, &["Left", "Ctrl-b"]),
    (Owner::PluginChoice, MoveRight, &["Right", "Ctrl-f"]),
    (Owner::PluginPicker, Next, &["Down", "Tab", "Ctrl-n"]),
    (Owner::StashConfirmation, Cancel, &["Esc", "Ctrl-c"]),
    (Owner::TreeDestination, Cancel, &["Esc", "Ctrl-c"]),
    (
        Owner::FilesystemConfirmation,
        Previous,
        &["Up", "Ctrl-p", "BackTab"],
    ),
    (Owner::SessionInventory, Next, &["Down", "Tab", "Ctrl-n"]),
    (Owner::TextConfirmation, MoveLeft, &["Left", "Ctrl-b"]),
    (Owner::TextConfirmation, MoveRight, &["Right", "Ctrl-f"]),
    (Owner::TextConfirmation, MoveStart, &["Home", "Ctrl-a"]),
    (Owner::TextConfirmation, MoveEnd, &["End", "Ctrl-e"]),
];

/// Whether D25 changed any default of this owner.
/// The actions whose built-in labels gained the confirmations' option keys
/// when they became entries (5d).
fn option_key_action(owner: Owner, action: Action) -> bool {
    matches!(
        (owner, action),
        (Owner::TreeDelete, Yes | No)
            | (Owner::FilesystemConfirmation, AcceptPermanent)
            | (
                Owner::ContextReview,
                Revoke | ToggleRemember | NextIdentity | ToggleRead | ToggleWrite
            )
            | (Owner::PathActions, CopyToClipboard | CopyToRegister)
    )
}

fn option_key_label(owner: Owner, action: Action) -> Option<&'static [&'static str]> {
    match (owner, action) {
        (Owner::TreeDelete, Yes) => Some(&["y", "Y"]),
        (Owner::TreeDelete, No) => Some(&["n", "N"]),
        (Owner::FilesystemConfirmation, AcceptPermanent) => Some(&["P"]),
        (Owner::ContextReview, Revoke) => Some(&["x"]),
        (Owner::ContextReview, ToggleRemember) => Some(&["r"]),
        (Owner::ContextReview, NextIdentity) => Some(&["n"]),
        (Owner::ContextReview, ToggleRead) => Some(&["1"]),
        (Owner::ContextReview, ToggleWrite) => Some(&["2"]),
        (Owner::PathActions, CopyToClipboard) => Some(&["s"]),
        (Owner::PathActions, CopyToRegister) => Some(&["r"]),
        _ => None,
    }
}

fn inherits_shared_keys(owner: Owner) -> bool {
    grid().any(|key| shared_parent(owner, key).is_some())
}

fn shared_parent_label(owner: Owner, action: Action) -> Option<&'static [&'static str]> {
    SHARED_PARENT_LABELS
        .iter()
        .find(|(found, with, _)| *found == owner && *with == action)
        .map(|(_, _, labels)| *labels)
}

#[test]
fn labels_equal_the_0_5_labels_apart_from_inherited_keys() {
    for spelling in LEADERS {
        let leader = key(spelling);
        let old = legacy::Bindings::with_leader(leader);
        let Some(new) = with_leader(spelling) else {
            continue;
        };
        for owner in Owner::ALL {
            for &action in owner.actions() {
                if option_key_action(owner, action)
                    || review_scroll_action(owner, action)
                    || (owner, action) == (Owner::NativePreview, KeepOpenAndContinue)
                {
                    // The option keys are in the label now, and the
                    // preview's leader and window key move with them; every
                    // key it names does what it says.
                    for active in [true, false] {
                        let label = new.label_with_variables(owner, action, active);
                        for label in label.split('/').filter(|label| *label != "unbound") {
                            assert_eq!(
                                lookup_active(&new, owner, key(label), active),
                                Some(action),
                                "{owner:?} {action:?} leader {spelling} {label}"
                            );
                        }
                    }
                    continue;
                }
                if shared_parent_label(owner, action).is_some() {
                    // Every key the hint names does what it says.
                    for label in new.label_with_variables(owner, action, true).split('/') {
                        assert_eq!(new.lookup(owner, key(label)), Some(action), "{label}");
                    }
                    continue;
                }
                for active in [true, false] {
                    let label = new.label_with_variables(owner, action, active);
                    // D25: where the leader hides every listed key, the hint
                    // falls back to a key that is still bound, and inherited
                    // Any- keys can now be that key. Where a table's own
                    // entry comes before the leader it inherits, the leader
                    // no longer hides it.
                    let leader_shadowed = (0..64).any(|bits| {
                        let key = KeyStroke::new(
                            leader.code,
                            Modifiers::from_bits(bits).expect("six-bit modifiers"),
                        );
                        new.lookup(owner, key) != old.lookup_with_leader(owner, key, true)
                    });
                    if (inherits_shared_keys(owner) || leader_shadowed)
                        && label != old.label_with_variables(owner, action, active)
                    {
                        for label in label.split('/').filter(|label| *label != "unbound") {
                            assert_eq!(
                                lookup_active(&new, owner, key(label), active),
                                Some(action),
                                "{owner:?} {action:?} leader {spelling} {label}"
                            );
                        }
                        continue;
                    }
                    assert_eq!(
                        label,
                        old.label_with_variables(owner, action, active),
                        "{owner:?} {action:?} leader {spelling} active {active}"
                    );
                    assert_eq!(
                        new.compact_label_with_variables(owner, action, 2, active),
                        old.compact_label_with_variables(owner, action, 2, active),
                    );
                }
            }
        }
    }
    // Without a leader overlay the labels are the 0.5 lists themselves.
    let built_in = Bindings::built_in();
    for owner in Owner::ALL {
        for &action in owner.actions() {
            assert_eq!(
                built_in.owners[&owner].labels[&action],
                option_key_label(owner, action)
                    .or_else(|| review_scroll_label(owner, action))
                    .or_else(|| shared_parent_label(owner, action))
                    // Without the variables the preview keeps only `:`.
                    .or_else(|| {
                        ((owner, action) == (Owner::NativePreview, KeepOpenAndContinue))
                            .then_some(&[":"][..])
                    })
                    .unwrap_or(legacy::labels(owner, action)),
                "{owner:?} {action:?}"
            );
        }
    }
}

#[test]
fn shift_tab_and_back_tab_are_one_key() {
    let back_tab = KeyStroke::new(KeyCode::BackTab, Modifiers::SHIFT);
    for spelling in ["Shift-Tab", "BackTab", "Shift-BackTab"] {
        assert_eq!(control_key(key(spelling)), back_tab, "{spelling}");
    }
    assert_eq!(
        control_key(key("Ctrl-Shift-Tab")),
        control_key(key("Ctrl-BackTab"))
    );
    assert_eq!(control_key(key("Tab")), key("Tab"));
    let map = Bindings::default();
    for owner in Owner::ALL {
        for modifiers in (0..64).map(|bits| Modifiers::from_bits(bits).unwrap()) {
            let shifted = modifiers | Modifiers::SHIFT;
            let real = map.lookup(owner, KeyStroke::new(KeyCode::BackTab, shifted));
            assert_eq!(
                map.lookup(owner, KeyStroke::new(KeyCode::Tab, shifted)),
                real,
                "{owner:?} {modifiers:?}"
            );
            assert_eq!(
                map.lookup(owner, KeyStroke::new(KeyCode::BackTab, modifiers)),
                real,
                "{owner:?} {modifiers:?}"
            );
        }
    }
    // The resize preview's previous is spelled Shift-Tab and matches the key
    // a frontend reports.
    assert_eq!(map.lookup(Owner::PaneResize, back_tab), Some(Previous));
    assert_eq!(map.label(Owner::PaneResize, Previous), "Shift-Tab");
    // A person's Shift-Tab matches a real Shift-Tab and keeps its spelling.
    let (map, errors) = configured("program-actions: {Shift-Tab: previous}");
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(map.lookup(Owner::ProgramActions, back_tab), Some(Previous));
    assert_eq!(
        map.lookup(Owner::ProgramActions, key("Shift-Tab")),
        Some(Previous)
    );
    assert!(
        map.label(Owner::ProgramActions, Previous)
            .starts_with("Shift-Tab/")
    );
}

#[test]
fn a_shift_tab_leader_is_one_key_too() {
    let back_tab = KeyStroke::new(KeyCode::BackTab, Modifiers::SHIFT);
    for spelling in ["Shift-Tab", "BackTab"] {
        let map = with_leader(spelling).expect("no conflict");
        assert_eq!(map.lookup(Owner::ContextActions, back_tab), Some(Cancel));
        assert_eq!(
            map.lookup_without_variables(Owner::FilePicker, back_tab),
            Some(Previous)
        );
        assert!(
            map.label(Owner::ContextActions, Cancel)
                .ends_with(&key(spelling).label())
        );
    }
}

#[test]
fn entries_keep_their_origin() {
    let map = Bindings::default();
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Down")),
        Some((Next, Origin::BuiltIn))
    );
    assert_eq!(
        map.lookup_entry(Owner::PathActions, key("Space")),
        Some((Cancel, Origin::BuiltIn)),
        "the leader is built in"
    );
    // An entry written as the built-in one of its table is written counts
    // as built in.
    let (map, errors) = configured(
        "prefix: {Down: next, Alt-F11: next}\nmacro-running: {Ctrl-c: cancel, Ctrl-q: cancel}",
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Down")),
        Some((Next, Origin::BuiltIn))
    );
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Alt-F11")),
        Some((Next, Origin::Person))
    );
    assert!(map.explicitly_configured(Owner::KeyHints, Next));
    assert!(!map.explicitly_configured(Owner::KeyHints, Previous));
    assert_eq!(
        map.lookup_entry(Owner::MacroReplay, key("Ctrl-q")),
        Some((Cancel, Origin::Person))
    );
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Ctrl-p")),
        Some((Previous, Origin::BuiltIn))
    );
    // D25: Shift is ignored on a character key, in built-in entries as in a
    // person's.
    let shift = |character| {
        KeyStroke::new(
            KeyCode::Char(character),
            Modifiers::CONTROL | Modifiers::SHIFT,
        )
    };
    assert_eq!(map.lookup(Owner::KeyHints, shift('n')), Some(Next));
    assert_eq!(map.lookup(Owner::MacroReplay, shift('c')), Some(Cancel));
    let defaults = Bindings::default();
    assert_eq!(defaults.lookup(Owner::KeyHints, shift('n')), Some(Next));
    assert_eq!(defaults.lookup(Owner::KeyHints, shift('p')), Some(Previous));
    assert_eq!(
        defaults.lookup(Owner::MacroReplay, shift('c')),
        Some(Cancel)
    );
    let shifted_space = KeyStroke::new(KeyCode::Char(' '), Modifiers::SHIFT);
    assert_eq!(
        defaults.lookup(Owner::PluginChoice, shifted_space),
        Some(ToggleSelection)
    );
    // Exact entries still refuse other modifiers.
    assert_eq!(defaults.lookup(Owner::MacroReplay, key("Ctrl-Alt-c")), None);
    // The provider and plugin owners inherit Any- keys.
    assert_eq!(
        defaults.lookup(Owner::ProviderReload, shift('n')),
        Some(Next)
    );
    assert_eq!(defaults.lookup(Owner::ListClose, shift('n')), Some(Next));
    assert_eq!(
        defaults.lookup(Owner::ProviderOverwrite, shift('c')),
        Some(Cancel)
    );
}

#[test]
fn shifted_preview_fallbacks_follow_the_entries_that_ignore_modifiers() {
    let map = Bindings::default();
    for key in grid() {
        let Some(action) = map.lookup(Owner::NativePreview, key) else {
            continue;
        };
        // The leader's and the window key's entries are exact, as the
        // variables are.
        if action == ForwardPane
            || !matches!(key.code, KeyCode::Char(_))
            || action == KeepOpenAndContinue && key.code != KeyCode::Char(':')
        {
            continue;
        }
        let shifted = KeyStroke::new(key.code, key.modifiers | Modifiers::SHIFT);
        assert_eq!(
            map.ignores_extra_modifiers(Owner::NativePreview, key),
            legacy::native_preview_action(shifted) == Some(action),
            "{key:?}"
        );
    }
}

#[test]
fn control_tables_survive_a_preset_less_keymap() {
    let source = serde_yaml::from_str(
        "keys: {preset: null}\nkey-tables: {common: {bind: {'Ctrl-\\': [fit-selection-for-normal-mode, {action: mode-enter, arg: normal}]}}, text-normal: {bind: {':': open-command-palette}}}",
    )
    .unwrap();
    let result =
        crate::keymap::configured::compile_configuration(&source, crate::keymap::default_keymap());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    let ui = result.keymap.ui();
    let defaults = Bindings::with_leader(result.keymap.variables().single_key("Leader").unwrap());
    for owner in Owner::ALL {
        for key in grid() {
            assert_eq!(
                ui.lookup(owner, key),
                defaults.lookup(owner, key),
                "{owner:?} {key:?}"
            );
        }
        for &action in owner.actions() {
            assert_eq!(ui.label(owner, action), defaults.label(owner, action));
        }
    }
}

/// A control with test-only entries: sequences, steps and conditions that no
/// built-in table has.
fn tables_with(id: TableId, entries: &'static [Decl]) -> Result<Tables, String> {
    Tables::built_in().unwrap().with_entries(id, entries)
}

fn keys(spellings: &str) -> Vec<KeyStroke> {
    spellings.split_whitespace().map(key).collect()
}

fn steps(resolution: Resolution<'_>) -> Option<Vec<Action>> {
    match resolution {
        Resolution::Bound(candidate) => Some(candidate.steps().collect()),
        _ => None,
    }
}

fn pending(resolution: Resolution<'_>) -> bool {
    matches!(resolution, Resolution::Pending)
}

#[test]
fn sequences_steps_and_conditions_resolve_at_lookup() {
    const ENTRIES: &[Decl] = &[
        Decl::new("g g", Some(Next)).then(&[Next]),
        Decl::new("g Any-k", Some(Previous)),
        Decl::new("g Ctrl-k", Some(Cancel)),
        Decl::new("F5", Some(Cancel)).when(Condition::InputEmpty),
        Decl::new("F6", Some(Next)).when(Condition::PersistentSession),
        Decl::new("Esc", Some(Next)).when(Condition::InputEmpty),
    ];
    let tables = tables_with(TableId::ProgramActions, ENTRIES).unwrap();
    let map = Bindings::for_tables(&tables, KeyStroke::char(' '));
    let owner = Owner::ProgramActions;
    let all = Conditions::ALL;
    // A prefix is pending and runs nothing on its own.
    assert!(pending(map.resolve(owner, &keys("g"), all)));
    assert_eq!(map.lookup(owner, key("g")), None);
    // Several steps.
    assert_eq!(
        steps(map.resolve(owner, &keys("g g"), all)),
        Some(vec![Next, Next])
    );
    // Later keys prefer exact over Any-.
    assert_eq!(
        steps(map.resolve(owner, &keys("g Ctrl-k"), all)),
        Some(vec![Cancel])
    );
    assert_eq!(
        steps(map.resolve(owner, &keys("g Alt-k"), all)),
        Some(vec![Previous])
    );
    // An unmatched later key resolves nothing.
    assert!(matches!(
        map.resolve(owner, &keys("g x"), all),
        Resolution::Unbound
    ));
    assert!(matches!(
        map.resolve(owner, &keys("g g g"), all),
        Resolution::Unbound
    ));
    // Conditions: a false one skips the entry and the search goes on.
    let none = Conditions::NONE;
    assert_eq!(
        steps(map.resolve(owner, &keys("F5"), all)),
        Some(vec![Cancel])
    );
    assert!(matches!(
        map.resolve(owner, &keys("F5"), none),
        Resolution::Unbound
    ));
    assert_eq!(
        map.lookup_when(
            owner,
            key("F6"),
            none.with(Condition::PersistentSession, true)
        ),
        Some(Next)
    );
    assert_eq!(
        map.lookup_when(
            owner,
            key("F6"),
            all.with(Condition::PersistentSession, false)
        ),
        None
    );
    assert_eq!(map.lookup_when(owner, key("Esc"), all), Some(Next));
    assert_eq!(
        map.lookup_when(owner, key("Esc"), none),
        Some(Cancel),
        "menu's Any-Esc"
    );
    // Single keys of the parent are untouched.
    assert_eq!(map.lookup(owner, key("Enter")), Some(Accept));
    assert!(Conditions::ALL.holds(Condition::InputEmpty));
    assert!(!Conditions::NONE.holds(Condition::PersistentSession));
    assert_eq!(Condition::InputEmpty.name(), "input-empty");
    assert_eq!(Condition::PersistentSession.name(), "persistent-session");
}

#[test]
fn a_nearer_entry_shadows_an_inherited_sequence_whole() {
    const MENU: &[Decl] = &[
        Decl::new("Ctrl-g Ctrl-g", Some(Next)),
        Decl::new("Any-Enter", Some(Accept)),
        Decl::new("Any-Esc", Some(Cancel)),
        Decl::new("Leader", Some(Cancel)),
    ];
    const PROGRAM: &[Decl] = &[Decl::new("Ctrl-g", Some(Cancel))];
    const PATH: &[Decl] = &[Decl::new("Ctrl-g Ctrl-h", Some(Previous))];
    // Resolution only: `menu` does not take sequences while `list-close`
    // and `provider-reload` inherit it, which the owner checks would refuse.
    let tables = Tables::built_in()
        .unwrap()
        .with_entries_unchecked(TableId::Menu, MENU)
        .and_then(|tables| tables.with_entries_unchecked(TableId::ProgramActions, PROGRAM))
        .and_then(|tables| tables.with_entries_unchecked(TableId::PathActions, PATH))
        .unwrap();
    let map = Bindings::for_tables(&tables, KeyStroke::char(' '));
    let all = Conditions::ALL;
    // The menu's own sequence where nothing nearer has `Ctrl-g`.
    assert!(pending(map.resolve(
        Owner::ContextActions,
        &keys("Ctrl-g"),
        all
    )));
    assert_eq!(
        steps(map.resolve(Owner::ContextActions, &keys("Ctrl-g Ctrl-g"), all)),
        Some(vec![Next])
    );
    // A child's `Ctrl-g` decides the key; the parent's `Ctrl-g Ctrl-g` is unreachable.
    assert_eq!(
        map.lookup(Owner::ProgramActions, key("Ctrl-g")),
        Some(Cancel)
    );
    assert!(matches!(
        map.resolve(Owner::ProgramActions, &keys("Ctrl-g Ctrl-g"), all),
        Resolution::Unbound
    ));
    // A child's `Ctrl-g Ctrl-h` shadows the parent's `Ctrl-g Ctrl-g` too.
    assert_eq!(
        steps(map.resolve(Owner::PathActions, &keys("Ctrl-g Ctrl-h"), all)),
        Some(vec![Previous])
    );
    assert!(matches!(
        map.resolve(Owner::PathActions, &keys("Ctrl-g Ctrl-g"), all),
        Resolution::Unbound
    ));
    // The leader is a variable entry, before every literal one.
    assert!(matches!(
        map.resolve(Owner::ContextActions, &keys("Space"), all),
        Resolution::Bound(candidate) if candidate.variable && candidate.action == Some(Cancel)
    ));
}

#[test]
fn control_entries_are_validated_when_tables_are_built() {
    let refused = |id, entries: &'static [Decl], reason: &str| {
        let error = tables_with(id, entries).unwrap_err();
        assert!(error.contains(reason), "{error}");
    };
    const PREFIX: &[Decl] = &[Decl::new("g", Some(Next)), Decl::new("g g", Some(Previous))];
    refused(TableId::ProgramActions, PREFIX, "a binding and a prefix");
    const TIE: &[Decl] = &[
        Decl::new("g g", Some(Next)),
        Decl::new("g g", Some(Previous)),
    ];
    refused(TableId::ProgramActions, TIE, "tie for different actions");
    const STEPS_TIE: &[Decl] = &[
        Decl::new("g g", Some(Next)),
        Decl::new("g g", Some(Next)).then(&[Next]),
    ];
    refused(
        TableId::ProgramActions,
        STEPS_TIE,
        "tie for different actions",
    );
    const SAME: &[Decl] = &[Decl::new("g g", Some(Next)), Decl::new("g g", Some(Next))];
    assert!(tables_with(TableId::ProgramActions, SAME).is_ok());
    const DIFFERENT_RANK: &[Decl] = &[
        Decl::new("g", Some(Next)),
        Decl::new("Any-Alt-g g", Some(Previous)),
    ];
    assert!(tables_with(TableId::ProgramActions, DIFFERENT_RANK).is_ok());
    const SINGLE_KEY: &[Decl] = &[Decl::new("Ctrl-x Ctrl-y", Some(Accept))];
    refused(TableId::Completion, SINGLE_KEY, "reads one key");
    const SINGLE_STEP: &[Decl] = &[Decl::new("Enter", Some(Accept)).then(&[Accept])];
    refused(TableId::Hover, SINGLE_STEP, "reads one key");
    const LATER_APPROVAL: &[Decl] = &[Decl::new("F5", Some(Cancel)).then(&[Accept])];
    refused(
        TableId::Confirmation,
        LATER_APPROVAL,
        "must be the binding's first step",
    );
    // Every control that inherits `confirmation` runs sequences since 5d,
    // so an approving first step with more steps loads there.
    const FIRST_APPROVAL: &[Decl] = &[
        Decl::new("F5", Some(Accept)).then(&[Cancel]),
        Decl::new("Any-Esc", Some(Cancel)),
    ];
    assert!(tables_with(TableId::Confirmation, FIRST_APPROVAL).is_ok());
    // Only the controls the router runs take compound bindings.
    const MENU_SEQUENCE: &[Decl] = &[Decl::new("Ctrl-x Ctrl-y", Some(Next))];
    assert!(tables_with(TableId::Question, MENU_SEQUENCE).is_ok());
    // The plugin owners run them since 5f, but path completion, layered
    // over the form, reads single keys.
    const PLUGIN_SEQUENCE: &[Decl] = &[Decl::new("Ctrl-x Ctrl-y", Some(Accept))];
    assert!(tables_with(TableId::PluginConfirmation, PLUGIN_SEQUENCE).is_ok());
    refused(
        TableId::PluginPathCompletion,
        PLUGIN_SEQUENCE,
        "does not take sequences",
    );
    // Typed text stays text: no entry of a control that takes text uses a
    // key that types a character, at any position, but one key alone under
    // `input-empty`; elsewhere no key of a sequence is a choice key.
    const TEXT: &[Decl] = &[Decl::new("Ctrl-x a", Some(Accept))];
    refused(TableId::Prompt, TEXT, "types text here");
    const SINGLE_TEXT: &[Decl] = &[Decl::new("a", Some(Accept))];
    refused(TableId::Prompt, SINGLE_TEXT, "types text here");
    const PICKER_TEXT: &[Decl] = &[Decl::new("a b", Some(Next))];
    refused(TableId::Picker, PICKER_TEXT, "types text here");
    const EMPTY: &[Decl] = &[Decl::new("Ctrl-x a", Some(Accept)).when(Condition::InputEmpty)];
    refused(TableId::Prompt, EMPTY, "types text here");
    const EMPTY_SINGLE: &[Decl] = &[Decl::new("a", Some(Accept)).when(Condition::InputEmpty)];
    assert!(tables_with(TableId::Prompt, EMPTY_SINGLE).is_ok());
    // An option key is whatever the table binds alone to an option action:
    // no sequence continues with it, and a key no option uses is free.
    const OPTION: &[Decl] = &[
        Decl::new("P", Some(AcceptPermanent)),
        Decl::new("Ctrl-x P", Some(Accept)),
    ];
    refused(TableId::FilesystemConfirmation, OPTION, "option key");
    const REBOUND: &[Decl] = &[
        Decl::new("Q", Some(AcceptPermanent)),
        Decl::new("Ctrl-x Q", Some(Accept)),
    ];
    refused(TableId::FilesystemConfirmation, REBOUND, "option key");
    const FREE: &[Decl] = &[
        Decl::new("Q", Some(AcceptPermanent)),
        Decl::new("Ctrl-x P", Some(Accept)),
    ];
    tables_with(TableId::FilesystemConfirmation, FREE).unwrap();
    // A text control takes a character key only alone, while nothing is
    // typed, as the leader's entry does in a picker.
    const LEADER_TEXT: &[Decl] = &[Decl::new("Leader", Some(Cancel)).when(Condition::InputEmpty)];
    assert!(tables_with(TableId::Prompt, LEADER_TEXT).is_ok());
    const LETTER_WHILE_EMPTY: &[Decl] = &[Decl::new("x", Some(Cancel)).when(Condition::InputEmpty)];
    assert!(tables_with(TableId::Prompt, LETTER_WHILE_EMPTY).is_ok());
    const LETTER: &[Decl] = &[Decl::new("x", Some(Cancel))];
    refused(TableId::Prompt, LETTER, "types text here");
    // Shadowing within one table is refused.
    const RANKS: &[Decl] = &[
        Decl::new("Ctrl-x Ctrl-a", Some(Next)),
        Decl::new("Any-Ctrl-x Ctrl-b", Some(Previous)),
    ];
    refused(TableId::ProgramActions, RANKS, "at different ranks");
    const ESCAPE: &[Decl] = &[
        Decl::new("Esc Esc", Some(Next)),
        Decl::new("Any-Esc", Some(Cancel)),
    ];
    refused(TableId::ProgramActions, ESCAPE, "at different ranks");
    // A variable entry may not hide a sequence: the menus' leader is Space.
    const UNDER_LEADER: &[Decl] = &[Decl::new("Space x", Some(Next))];
    refused(
        TableId::ProgramActions,
        UNDER_LEADER,
        "key of a variable entry",
    );
    // Owners read outside the input path take no conditions.
    const CONDITIONAL_HOVER: &[Decl] =
        &[Decl::new("Enter", Some(Accept)).when(Condition::InputEmpty)];
    refused(TableId::Hover, CONDITIONAL_HOVER, "takes no conditions");
    // Limits.
    const LONG: &[Decl] = &[Decl::new("F1 F2 F3 F4 F5", Some(Next))];
    refused(TableId::ProgramActions, LONG, "at most 4 keys");
    const MANY: &[Decl] = &[Decl::new("F1", Some(Next)).then(&[Next; 8])];
    refused(TableId::ProgramActions, MANY, "at most 8 steps");
    const NULL_STEPS: &[Decl] = &[Decl::new("F1", None).then(&[Next])];
    refused(TableId::ProgramActions, NULL_STEPS, "null runs no steps");
    const TWICE: &[Decl] = &[Decl::new("Leader", Some(Cancel)), Decl::new("Leader", None)];
    refused(TableId::ProgramActions, TWICE, "declared twice");
    const EMPTY_SPELLING: &[Decl] = &[Decl::new(" ", Some(Next))];
    refused(TableId::ProgramActions, EMPTY_SPELLING, "needs a key");
}

#[test]
fn the_leader_is_an_entry_with_its_condition() {
    let map = Bindings::with_leader(key("F8"));
    let none = Conditions::NONE;
    let empty = none.with(Condition::InputEmpty, true);
    // Unconditional in menus.
    assert_eq!(
        map.lookup_when(Owner::ContextActions, key("F8"), none),
        Some(Cancel)
    );
    // input-empty in pickers and confirmations.
    assert_eq!(map.lookup_when(Owner::FilePicker, key("F8"), none), None);
    assert_eq!(
        map.lookup_when(Owner::FilePicker, key("F8"), empty),
        Some(Cancel)
    );
    assert_eq!(
        map.lookup_when(Owner::Confirmation, key("F8"), empty),
        Some(Cancel)
    );
    // D25: the session pickers under the picker's condition, the plugin
    // confirmation unconditionally, as the other confirmations.
    assert_eq!(
        map.lookup_when(Owner::SessionInventory, key("F8"), none),
        None
    );
    assert_eq!(
        map.lookup_when(Owner::SessionInventory, key("F8"), empty),
        Some(Cancel)
    );
    assert_eq!(
        map.lookup_when(Owner::PluginConfirmation, key("F8"), none),
        Some(Cancel)
    );
    // A false condition leaves the key to the literal entries.
    let map = Bindings::with_leader(key("Down"));
    assert_eq!(
        map.lookup_when(Owner::Finder, key("Down"), none),
        Some(Next)
    );
    assert_eq!(
        map.lookup_when(Owner::Finder, key("Down"), empty),
        Some(Cancel)
    );
}

#[test]
fn every_declared_hint_names_a_key_that_does_what_it_says() {
    let tables = Tables::built_in().unwrap();
    let map = Bindings::built_in();
    for &id in TableId::ALL {
        for (action, spellings) in tables.table(id).hints {
            for spelling in *spellings {
                assert!(
                    Owner::ALL
                        .into_iter()
                        .filter(|owner| tables.chain(*owner).contains(&id))
                        .any(|owner| map.lookup(owner, key(spelling)) == Some(*action)),
                    "{}: {spelling} for {}",
                    id.name(),
                    action.name()
                );
            }
        }
    }
}

/// The keys the approval property is probed with: the approving keys of
/// the confirmations, their modified forms, option letters, the leader's
/// key and keys nothing binds.
const APPROVAL_PROBES: [&str; 18] = [
    "x",
    "1",
    "2",
    "r",
    "n",
    "Ctrl-x",
    "Enter",
    "Shift-Enter",
    "Ctrl-Enter",
    "Esc",
    "Tab",
    "Space",
    "y",
    "Y",
    "P",
    "Ctrl-c",
    "F5",
    "Alt-y",
];

/// The keys that approve for some owner, and the keys that run one of the
/// permission review's options, which grant or revoke what the review
/// holds, with the action each runs.
fn approving(map: &Bindings) -> Vec<(Owner, KeyStroke, Action)> {
    let mut found = Vec::new();
    for owner in Owner::ALL {
        for probe in APPROVAL_PROBES {
            let probe = key(probe);
            if let Some(action) = map.lookup(owner, probe).filter(|action| {
                owner.approves(*action)
                    || (owner == Owner::ContextReview && owner.option_actions().contains(action))
            }) {
                found.push((owner, probe, action));
            }
        }
    }
    found
}

/// A person's entry that approves nothing, a `null`, an `Any-` entry or a
/// moved variable never makes a key approve that did not before, in any
/// control table, nor makes a key run one of the permission review's
/// options that did not run it before, unless the entry names that option.
#[test]
fn a_person_s_key_cannot_widen_an_approval() {
    let before = approving(&Bindings::default());
    let widened = |map: &Bindings, what: &str| {
        for (owner, probe, action) in approving(map) {
            let named = owner == Owner::ContextReview && what.contains(action.name());
            assert!(
                named || before.contains(&(owner, probe, action)),
                "{what}: {probe:?} runs {} in {} now",
                action.name(),
                owner.name()
            );
        }
    };
    let tables = Tables::built_in().unwrap();
    // How many of the entries tried loaded without an error, so that
    // refused entries cannot leave the property untested.
    let mut clean = 0;
    let mut check = |source: &str, variables: &crate::keymap::variables::Variables| {
        let section: serde_yaml::Value = serde_yaml::from_str(source).unwrap();
        if let Ok(compiled) = compile(Some(&section), variables) {
            if compiled.errors.is_empty() {
                clean += 1;
            }
            widened(&compiled.bindings, source);
        }
    };
    for &id in TableId::ALL {
        let owners = tables.owners_of(id);
        // An action of the table's controls that none of them approves with.
        let Some(action) = owners
            .iter()
            .flat_map(|owner| owner.actions().iter().copied())
            .find(|action| !owners.iter().any(|owner| owner.approves(*action)))
        else {
            continue;
        };
        let fallback = crate::keymap::variables::Variables::fallback();
        for probe in ["Enter", "Shift-Enter", "y", "P", "Space", "F5"] {
            for value in [action.name(), "null"] {
                // The key alone, with any modifiers, and ending a sequence.
                for spelling in [
                    probe.to_owned(),
                    format!("Any-{probe}"),
                    format!("Ctrl-g {probe}"),
                ] {
                    check(
                        &format!("{}: {{'{spelling}': {value}}}", id.name()),
                        &fallback,
                    );
                }
            }
            // A person's own variable on the key.
            let picked = fallback.layer(&[("Pick".into(), probe.into())], true).0;
            check(
                &format!("{}: {{Pick: {}}}", id.name(), action.name()),
                &picked,
            );
        }
    }
    // The permission review's option keys, against entries of the review
    // that name another action, `null`, `Any-` forms, sequences, a moved
    // option and a person's variable.
    let fallback = crate::keymap::variables::Variables::fallback();
    for probe in ["x", "1", "2", "r", "n", "Ctrl-x", "F5", "Enter"] {
        for value in ["next", "null", "toggle-read"] {
            for spelling in [
                probe.to_owned(),
                format!("Any-{probe}"),
                format!("g {probe}"),
            ] {
                check(
                    &format!("context-review: {{'{spelling}': {value}}}"),
                    &fallback,
                );
            }
        }
        let picked = fallback.layer(&[("Pick".into(), probe.into())], true).0;
        check("context-review: {Pick: next}", &picked);
        check("context-review: {Pick: toggle-write}", &picked);
    }
    check("context-review: {x: null, F5: revoke}", &fallback);
    check("context-review: {'1': null, '2': toggle-read}", &fallback);
    assert!(clean >= 300, "only {clean} entries loaded cleanly");
    for probe in APPROVAL_PROBES {
        if let Some(map) = with_leader(probe) {
            widened(&map, &format!("Leader: {probe}"));
        }
    }
}

/// The same broken tables report the same errors in the same order, the
/// order the entries are written in.
#[test]
fn a_broken_table_reports_in_the_order_written() {
    let source = "menu: {F5 F6: no-such, 'Ctrl-g x': next, F7: [next, accept], F8 F9: next, F8: cancel}\nhover: {F5 F6: accept, F7: [accept, accept]}\nprompt: {'Ctrl-g a': accept, 'Ctrl-g b': accept}";
    let section: serde_yaml::Value = serde_yaml::from_str(source).unwrap();
    let variables = crate::keymap::variables::Variables::fallback();
    let first = compile(Some(&section), &variables).unwrap().errors;
    assert!(first.len() >= 5, "{first:?}");
    for _ in 0..8 {
        assert_eq!(compile(Some(&section), &variables).unwrap().errors, first);
    }
    // Source order: the menu's entries, then hover's, then the prompt's.
    let position = |path: &str| {
        first
            .iter()
            .position(|error| error.starts_with(path))
            .unwrap_or_else(|| panic!("{path}: {first:?}"))
    };
    assert!(position("key-tables.menu.bind.F5 F6") < position("key-tables.hover.bind"));
    assert!(position("key-tables.hover.bind") < position("key-tables.prompt.bind"));
}

/// A large configuration with many refused entries settles in a bounded
/// number of passes: the work does not grow with the entries refused.
#[test]
fn a_large_broken_configuration_settles_in_bounded_work() {
    use std::fmt::Write;
    let mut source = String::new();
    let modifiers = [
        "",
        "Ctrl-",
        "Alt-",
        "Shift-",
        "Ctrl-Alt-",
        "Ctrl-Shift-",
        "Alt-Shift-",
    ];
    for (index, (table, action)) in [
        ("menu", "next"),
        ("prompt", "move-end"),
        ("picker", "next"),
        ("confirmation", "cancel"),
        ("question", "next"),
    ]
    .into_iter()
    .enumerate()
    {
        writeln!(source, "{table}:").unwrap();
        for n in 0..250 {
            // Every other entry ends with a letter, which types in the
            // prompts and is a choice or input elsewhere: refused. The
            // confirmation takes no sequences, so all of its are refused.
            let pair = n / 2;
            let first = if pair < 84 { "Ctrl-" } else { "Ctrl-Alt-" };
            let second = format!("{}F{}", modifiers[pair % 7], pair / 7 % 12 + 1);
            let last = if n % 2 == 0 { "x" } else { "F12" };
            writeln!(
                source,
                "  '{first}F{} {second} {last}': {action}",
                index + 1
            )
            .unwrap();
        }
    }
    let section: serde_yaml::Value = serde_yaml::from_str(&source).unwrap();
    let variables = crate::keymap::variables::Variables::fallback();
    table::BUILDS.with(|builds| builds.set(0));
    let compiled = compile(Some(&section), &variables).unwrap();
    let builds = table::BUILDS.with(std::cell::Cell::get);
    assert!(!compiled.errors.is_empty());
    // Each pass builds every owner once; settling, the advice and the
    // bindings take a few passes, whatever the number of entries.
    assert!(
        builds <= (SETTLE_PASSES + 3) * Owner::ALL.len(),
        "{builds} builds for {} errors",
        compiled.errors.len()
    );
}
