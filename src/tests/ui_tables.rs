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

fn grid() -> impl Iterator<Item = KeyStroke> {
    (0..64).flat_map(|bits| {
        let modifiers = Modifiers::from_bits(bits).unwrap();
        GRID.into_iter()
            .map(move |code| KeyStroke::new(code, modifiers))
    })
}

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
    option_key(owner, key)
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
        assert_eq!(
            tables.leader(owner).is_some(),
            legacy::inherits_leader(owner),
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
            | Owner::TreeDelete => Some(None),
            Owner::TextConfirmation
            | Owner::PluginManagerActions
            | Owner::FilePicker
            | Owner::Finder => Some(Some(InputEmpty)),
            _ => None,
        };
        let entry = tables.leader(owner);
        assert_eq!(entry.map(|entry| entry.condition), expected, "{owner:?}");
        assert!(entry.is_none_or(|entry| entry.action == Cancel));
        assert_eq!(
            entry.is_some_and(|entry| entry.yields),
            owner == Owner::ProviderOverwrite
        );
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
                    .map(|entry| entry.spelling)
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
    // The leader stays out of the session and plugin pickers.
    assert_eq!(map.lookup(Owner::SessionInventory, key("Space")), None);
    assert_eq!(map.lookup(Owner::PluginConfirmation, key("Space")), None);
}

#[test]
fn defaults_equal_the_0_5_defaults_apart_from_the_approved_normalisations() {
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    for spelling in LEADERS {
        let leader = key(spelling);
        let old = legacy::Bindings::with_leader(leader);
        let new = Bindings::with_leader(leader);
        for owner in Owner::ALL {
            for key in grid() {
                for active in [true, false] {
                    assert_eq!(
                        new.lookup_with_leader(owner, key, active),
                        expected(owner, key, &old, &defaults, active),
                        "{owner:?} {key:?} leader {spelling} active {active}"
                    );
                }
            }
        }
    }
}

/// A leader spelled `BackTab` or `Shift-Tab` is the key frontends report for
/// Shift-Tab, which 0.5 matched only when the leader was spelled
/// `Shift-BackTab`.
#[test]
fn a_shift_tab_leader_resolves_as_the_0_5_shift_back_tab_leader() {
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    let old = legacy::Bindings::with_leader(key("Shift-BackTab"));
    for spelling in ["BackTab", "Shift-Tab"] {
        let new = Bindings::with_leader(key(spelling));
        for owner in Owner::ALL {
            for key in grid() {
                for active in [true, false] {
                    assert_eq!(
                        new.lookup_with_leader(owner, key, active),
                        expected(owner, key, &old, &defaults, active),
                        "{owner:?} {key:?} leader {spelling} active {active}"
                    );
                }
            }
        }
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
        (Owner::TreeDelete, Yes | No) | (Owner::FilesystemConfirmation, AcceptPermanent)
    )
}

fn option_key_label(owner: Owner, action: Action) -> Option<&'static [&'static str]> {
    match (owner, action) {
        (Owner::TreeDelete, Yes) => Some(&["y", "Y"]),
        (Owner::TreeDelete, No) => Some(&["n", "N"]),
        (Owner::FilesystemConfirmation, AcceptPermanent) => Some(&["P"]),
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
        let new = Bindings::with_leader(leader);
        for owner in Owner::ALL {
            for &action in owner.actions() {
                if option_key_action(owner, action) || review_scroll_action(owner, action) {
                    // The option keys are in the label now; every key it
                    // names does what it says.
                    for active in [true, false] {
                        let label = new.label_with_leader(owner, action, active);
                        for label in label.split('/').filter(|label| *label != "unbound") {
                            assert_eq!(
                                new.lookup_with_leader(owner, key(label), active),
                                Some(action),
                                "{owner:?} {action:?} leader {spelling} {label}"
                            );
                        }
                    }
                    continue;
                }
                if shared_parent_label(owner, action).is_some() {
                    // Every key the hint names does what it says.
                    for label in new.label_with_leader(owner, action, true).split('/') {
                        assert_eq!(new.lookup(owner, key(label)), Some(action), "{label}");
                    }
                    continue;
                }
                for active in [true, false] {
                    let label = new.label_with_leader(owner, action, active);
                    if inherits_shared_keys(owner)
                        && label != old.label_with_leader(owner, action, active)
                    {
                        // D25: where the leader hides every listed key, the
                        // hint falls back to a key that is still bound, and
                        // inherited Any- keys can now be that key.
                        for label in label.split('/') {
                            assert_eq!(
                                new.lookup_with_leader(owner, key(label), active),
                                Some(action),
                                "{owner:?} {action:?} leader {spelling} {label}"
                            );
                        }
                        continue;
                    }
                    assert_eq!(
                        label,
                        old.label_with_leader(owner, action, active),
                        "{owner:?} {action:?} leader {spelling} active {active}"
                    );
                    assert_eq!(
                        new.compact_label_with_leader(owner, action, 2, active),
                        old.compact_label_with_leader(owner, action, 2, active),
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
                    .unwrap_or(legacy::labels(owner, action)),
                "{owner:?} {action:?}"
            );
        }
    }
}

/// The full grid is compared for the defaults; a compiled owner is compared
/// over every key code with a representative set of modifiers.
fn sample_keys() -> impl Iterator<Item = KeyStroke> {
    let modifiers = [
        Modifiers::NONE,
        Modifiers::SHIFT,
        Modifiers::CONTROL,
        Modifiers::ALT,
        Modifiers::CONTROL | Modifiers::SHIFT,
        Modifiers::SUPER | Modifiers::ALT,
        Modifiers::HYPER | Modifiers::META,
        Modifiers::ALL,
    ];
    GRID.into_iter()
        .flat_map(move |code| modifiers.map(|modifiers| KeyStroke::new(code, modifiers)))
}

fn compile_both(
    source: &str,
    leader: KeyStroke,
) -> (Bindings, Vec<String>, legacy::Bindings, Vec<String>) {
    let section: Value = serde_yaml::from_str(source).unwrap();
    let (mut errors, mut old_errors) = (Vec::new(), Vec::new());
    let new = compile(Some(&section), leader, &mut errors);
    let old = legacy::compile(Some(&section), leader, &mut old_errors);
    (new, errors, old, old_errors)
}

fn assert_compiled_alike(source: &str, leader: KeyStroke, extra: Option<KeyStroke>) {
    let defaults = legacy::Bindings::with_leader(KeyStroke::char(' '));
    let (new, errors, old, old_errors) = compile_both(source, leader);
    assert_eq!(errors, old_errors, "{source}");
    assert_eq!(new.export(), old.export(), "{source}");
    let owners = serde_yaml::from_str::<Value>(source)
        .ok()
        .and_then(|value| value.as_mapping().cloned())
        .into_iter()
        .flat_map(|mapping| mapping.into_iter().map(|(name, _)| name))
        .filter_map(|name| {
            Owner::ALL
                .into_iter()
                .find(|owner| Some(owner.name()) == name.as_str())
        })
        .collect::<Vec<_>>();
    for owner in owners {
        for &action in owner.actions() {
            assert_eq!(
                new.explicitly_configured(owner, action),
                old.explicitly_configured(owner, action),
                "{source} {action:?}"
            );
            // D25 changed the built-in hints of these owners; the labels test
            // covers them, and a person's list still shows as written.
            if (inherits_shared_keys(owner)
                || option_key_action(owner, action)
                || review_scroll_action(owner, action))
                && !old.explicitly_configured(owner, action)
            {
                continue;
            }
            for active in [true, false] {
                assert_eq!(
                    new.label_with_leader(owner, action, active),
                    old.label_with_leader(owner, action, active),
                    "{source} {action:?} {active}"
                );
            }
        }
        for key in sample_keys().chain(extra) {
            for active in [true, false] {
                assert_eq!(
                    new.lookup_with_leader(owner, key, active),
                    expected(owner, key, &old, &defaults, active),
                    "{source} {key:?} {active}"
                );
            }
        }
    }
}

/// Whether a person's `key` for `action` meets a built-in `Any-` entry that
/// reaches it only through modifiers it ignores, where the person's key now
/// takes precedence.
fn takes_precedence(owner: Owner, action: Action, key: KeyStroke) -> bool {
    Bindings::built_in()
        .resolved(owner, key)
        .is_some_and(|built_in| built_in.action != action && !built_in.written)
}

/// A single-key list for a key the precedence rule or a D5 normalisation
/// decides: it loads, the key does what the person wrote, and no other key
/// changes meaning except those of the replaced action.
fn assert_compiled_by_rule(owner: Owner, action: Action, spelling: &str, leader: KeyStroke) {
    let source = format!("{}: {{{}: [\"{spelling}\"]}}", owner.name(), action.name());
    let (new, errors, ..) = compile_both(&source, leader);
    assert!(errors.is_empty(), "{source}: {errors:?}");
    assert!(new.explicitly_configured(owner, action), "{source}");
    let written = key(spelling);
    assert_eq!(new.lookup(owner, written), Some(action), "{source}");
    let defaults = Bindings::with_leader(leader);
    for key in sample_keys() {
        // The leader key's meaning depends on what is bound under it, which
        // the leader tests cover.
        if control_key(key) == control_key(written) || control_key(key) == control_key(leader) {
            continue;
        }
        for active in [true, false] {
            // A person's cancel list removes the leader entry.
            let default = defaults.lookup_with_leader(owner, key, active && action != Cancel);
            let expected = default.filter(|found| *found != action);
            assert_eq!(
                new.lookup_with_leader(owner, key, active),
                expected,
                "{source} {key:?} {active}"
            );
        }
    }
}

fn assert_compiled(source: &str, leader: KeyStroke, spelling: &str) {
    let written = key(spelling);
    let action = serde_yaml::from_str::<Value>(source).unwrap();
    let (name, actions) = action.as_mapping().unwrap().iter().next().unwrap();
    let owner = Owner::ALL
        .into_iter()
        .find(|owner| Some(owner.name()) == name.as_str())
        .unwrap();
    let action = owner
        .actions()
        .iter()
        .copied()
        .find(|action| {
            Some(action.name())
                == actions
                    .as_mapping()
                    .unwrap()
                    .keys()
                    .next()
                    .unwrap()
                    .as_str()
        })
        .unwrap();
    let built_in = Bindings::built_in().resolved(owner, written);
    let normalised = approved(owner, written, &legacy::Bindings::with_leader(leader)).is_some();
    // A list for the leader entry's action removes the leader.
    let at_leader = Tables::built_in()
        .unwrap()
        .leader(owner)
        .is_some_and(|entry| entry.action != action)
        && control_key(written) == control_key(leader);
    if at_leader || !(normalised || takes_precedence(owner, action, written)) {
        // The leader's overlap and every key no rule touched: as in 0.5.
        assert_compiled_alike(source, leader, Some(written));
    } else if built_in.is_some_and(|found| found.written && found.action != action) {
        // A normalised key whose written form is bound overlaps.
        let (_, errors, ..) = compile_both(source, leader);
        assert_eq!(
            errors,
            [format!(
                "ui.{} rejected: overlapping action bindings; defaults retained",
                owner.name()
            )],
            "{source}"
        );
    } else {
        assert_compiled_by_rule(owner, action, spelling, leader);
    }
}

/// `keys.ui` compiles as in 0.5, with three stated differences:
///
/// - A person's key takes precedence over a built-in `Any-` entry that
///   reaches it only through modifiers it ignores. 0.5 rejected such a list
///   as overlapping wherever its default ignored that modifier
///   (`completion: {next: [Ctrl-Tab]}`, `command-prompt: {save:
///   [Shift-Enter]}`).
/// - A key a D5 normalisation freed is free (`context-actions: {cancel:
///   [Alt-j]}`), and one D5 widened is still taken where its written form is
///   (`context-actions: {cancel: [Enter]}`).
/// - `Shift-Tab` and `BackTab` are one key.
#[test]
fn configured_lists_compile_as_in_0_5_apart_from_the_stated_differences() {
    let spellings = [
        "F8",
        "Ctrl-F8",
        "x",
        "Space",
        "Enter",
        "Shift-Enter",
        "Ctrl-Enter",
        "Esc",
        "Alt-Esc",
        "Ctrl-c",
        "Ctrl-Alt-c",
        "Ctrl-n",
        "Down",
        "Ctrl-Down",
        "j",
        "Alt-j",
        "Alt-b",
        "Super-Alt-b",
        "Tab",
        "Ctrl-Tab",
        "Home",
        "Super-Home",
        "Ctrl-u",
        "Backspace",
        "Ctrl-Backspace",
    ];
    let space = KeyStroke::char(' ');
    for owner in Owner::ALL {
        for &action in owner.actions() {
            let empty = format!("{}: {{{}: []}}", owner.name(), action.name());
            assert_compiled_alike(&empty, space, None);
            for spelling in spellings {
                let source = format!("{}: {{{}: [\"{spelling}\"]}}", owner.name(), action.name());
                assert_compiled(&source, space, spelling);
            }
        }
    }
    for leader in ["j", "Enter", "F8"] {
        for owner in Owner::ALL
            .into_iter()
            .filter(|owner| legacy::inherits_leader(*owner))
        {
            for &action in owner.actions() {
                for spelling in ["F8", "j", "Enter", "Esc", "Ctrl-Enter"] {
                    let source =
                        format!("{}: {{{}: [\"{spelling}\"]}}", owner.name(), action.name());
                    assert_compiled(&source, key(leader), spelling);
                }
            }
        }
    }
    for source in [
        "completion: {next: [Up], previous: [Down], cancel: []}",
        "provider-overwrite: {accept: [Enter, Space], cancel: [Esc]}",
        "provider-reload: {next: [Ctrl-n], previous: [], cancel: [F9]}",
        "plugin-choice: {toggle-selection: [Ctrl-Space], move-left: [Ctrl-Left]}",
        "key-hints: {next: [F6], previous: []}\ngrammar-prefix: {cancel: [F8]}",
        "native-preview: {back: [F7], copy: [], keep-open-and-continue: [Alt-x]}",
        "native-window: {paste-text: [Ctrl-Alt-v], font-increase: []}",
        "file-picker: {next: [F6]}\nfinder: {toggle-mode: [F7]}",
        "session-directory: {enter-directory: [F5]}\nsession-inventory: {next: [F6]}",
        "pane-move: {back: [Backspace]}\npane-merge: {back: [F2]}",
        "pane-move: {back: [Tab]}",
        "context-review: {toggle-selection: [F3], page-down: [PageDown]}",
        "text-confirmation: {move-start: [Ctrl-a]}",
        "list-close: {next: [F4], accept: [Ctrl-Enter]}",
        "buffer-actions: {back: [F9]}\nterminal-actions: {cancel: []}",
        "unknown: {}",
        "[]",
        // Limits and duplicates are reported as in 0.5.
        "completion: {next: [F8, F8]}",
        "completion: {next: [Cmd-v, Super-v]}",
        "completion: {next: [Ctrl-Shift-n]}",
        "completion: {next: F8}",
        "completion: {next: [7]}",
        "completion: {accept: [F1], cancel: [F2], next: [F3], previous: [F4], cancel-or-continue: [F5], dismiss-and-continue: [F6], back: [F7]}",
        "completion: {nonsense: [F1]}",
    ] {
        for leader in ["Space", "Enter", "Ctrl-n"] {
            assert_compiled_alike(source, key(leader), None);
        }
    }
    let many_keys = (1..=33)
        .map(|n| format!("F{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let long_spelling = "x".repeat(65);
    let many_owners = (0..65)
        .map(|n| format!("owner{n}: {{}}"))
        .collect::<Vec<_>>()
        .join(", ");
    for source in [
        format!("completion: {{next: [{many_keys}]}}"),
        format!("completion: {{next: [\"{long_spelling}\"]}}"),
        format!("{{{many_owners}}}"),
    ] {
        assert_compiled_alike(&source, space, None);
        let (_, errors, ..) = compile_both(&source, space);
        assert_eq!(errors.len(), 1, "{source}");
    }
}

/// The configurations whose result differs from 0.5, each with what it does
/// now.
#[test]
fn configured_lists_that_differ_from_0_5() {
    let space = KeyStroke::char(' ');
    // (source, loads now, loaded in 0.5)
    for (source, now, before) in [
        // A person's key takes precedence over an Any- entry.
        ("text-prompt: {word-left: [Alt-b, Ctrl-Left]}", true, true),
        ("command-prompt: {save: [Ctrl-Enter]}", true, true),
        ("context-actions: {cancel: [Esc, Ctrl-Enter]}", true, true),
        ("command-prompt: {save: [Shift-Enter]}", true, false),
        ("command-prompt: {save: [Alt-Esc]}", true, true),
        ("command-prompt: {save: [Ctrl-Tab]}", true, true),
        ("command-prompt: {save: [Ctrl-Down]}", true, true),
        ("command-prompt: {save: [Super-Home]}", true, false),
        ("command-prompt: {save: [Ctrl-Backspace]}", true, true),
        ("completion: {next: [Ctrl-Tab]}", true, false),
        ("completion: {next: [Ctrl-Alt-c]}", true, false),
        ("path-actions: {next: [Ctrl-Tab]}", true, false),
        // A written form still overlaps.
        ("command-prompt: {save: [Enter]}", false, false),
        ("command-prompt: {save: [Esc]}", false, false),
        ("command-prompt: {save: [Tab]}", false, false),
        ("command-prompt: {save: [Down]}", false, false),
        ("command-prompt: {save: [Home]}", false, false),
        ("command-prompt: {save: [Backspace]}", false, false),
        ("context-actions: {cancel: [Enter]}", false, false),
        // D5 freed Alt-j.
        ("context-actions: {cancel: [Alt-j]}", true, false),
        // Shift-Tab is BackTab with Shift.
        ("program-actions: {cancel: [Esc, Shift-Tab]}", false, true),
        ("provider-reload: {next: [Shift-Tab]}", false, true),
        ("plugin-form: {next: [Shift-Tab]}", false, true),
        ("file-picker: {next: [Shift-Tab]}", false, true),
        ("context-actions: {previous: [Shift-Tab]}", true, false),
        (
            "program-actions: {previous: [Shift-Tab, BackTab]}",
            false,
            false,
        ),
    ] {
        let (new, errors, _, old_errors) = compile_both(source, space);
        assert_eq!(errors.is_empty(), now, "{source}: {errors:?}");
        assert_eq!(old_errors.is_empty(), before, "{source}: {old_errors:?}");
        if !now {
            continue;
        }
        let section = serde_yaml::from_str::<Value>(source).unwrap();
        let (name, actions) = section.as_mapping().unwrap().iter().next().unwrap();
        let owner = Owner::ALL
            .into_iter()
            .find(|owner| Some(owner.name()) == name.as_str())
            .unwrap();
        for (action, keys) in actions.as_mapping().unwrap() {
            let action = owner
                .actions()
                .iter()
                .copied()
                .find(|found| Some(found.name()) == action.as_str())
                .unwrap();
            for spelling in keys.as_sequence().unwrap() {
                let spelling = spelling.as_str().unwrap();
                assert_eq!(new.lookup(owner, key(spelling)), Some(action), "{source}");
            }
        }
    }
    // The written forms keep their built-in meaning beside a person's key.
    let (map, ..) = compile_both("text-prompt: {word-left: [Alt-b, Ctrl-Left]}", space);
    assert_eq!(map.lookup(Owner::TextPrompt, key("Left")), Some(MoveLeft));
    assert_eq!(
        map.lookup(Owner::TextPrompt, key("Alt-Left")),
        Some(MoveLeft)
    );
    let (map, ..) = compile_both("context-actions: {cancel: [Esc, Ctrl-Enter]}", space);
    assert_eq!(
        map.lookup(Owner::ContextActions, key("Enter")),
        Some(Accept)
    );
    assert_eq!(
        map.lookup(Owner::ContextActions, key("Alt-Enter")),
        Some(Accept)
    );
    assert_eq!(map.lookup(Owner::ContextActions, key("Tab")), None);
    // Two spellings of one key are one key twice.
    let (_, errors, ..) = compile_both("program-actions: {previous: [Shift-Tab, BackTab]}", space);
    assert_eq!(
        errors,
        ["ui.program-actions rejected: duplicate normalized key; defaults retained"]
    );
    // A leader spelled Shift-Tab overlaps a person's BackTab.
    let (_, errors, _, old_errors) =
        compile_both("context-actions: {previous: [BackTab]}", key("Shift-Tab"));
    assert_eq!(
        errors,
        ["ui.context-actions rejected: overlapping action bindings; defaults retained"]
    );
    assert!(old_errors.is_empty());
}

/// A person's key never gives an approving action to a key they did not
/// write: with the leader active or not, under leaders that sit on `Enter`,
/// and with lists for one or two actions.
#[test]
fn a_person_s_key_cannot_widen_an_approval() {
    const APPROVING: [Action; 2] = [Accept, AcceptOrContinue];
    for leader in ["Space", "Enter", "Shift-Enter"] {
        let leader = key(leader);
        let defaults = Bindings::with_leader(leader);
        for owner in Owner::ALL
            .into_iter()
            .filter(|owner| owner.actions().iter().any(|a| APPROVING.contains(a)))
        {
            let others = owner
                .actions()
                .iter()
                .filter(|action| !APPROVING.contains(action))
                .collect::<Vec<_>>();
            let mut sources = Vec::new();
            for &action in owner.actions() {
                for spelling in [
                    "Shift-Enter",
                    "Ctrl-Enter",
                    "Alt-Esc",
                    "Ctrl-Tab",
                    "Super-Down",
                ] {
                    sources.push(format!(
                        "{}: {{{}: [\"{spelling}\"]}}",
                        owner.name(),
                        action.name()
                    ));
                }
            }
            // Two actions at once: the first two that don't approve, or one
            // of them beside an approving list of its own.
            let second = others.get(1).map_or(
                format!(
                    "{}: [F8]",
                    APPROVING
                        .iter()
                        .find(|a| owner.actions().contains(a))
                        .unwrap()
                        .name()
                ),
                |action| format!("{}: [Ctrl-Enter]", action.name()),
            );
            if let Some(first) = others.first() {
                sources.push(format!(
                    "{}: {{{}: [Shift-Enter], {second}}}",
                    owner.name(),
                    first.name()
                ));
            }
            for source in sources {
                let section = serde_yaml::from_str(&source).unwrap();
                let mut errors = Vec::new();
                let new = compile(Some(&section), leader, &mut errors);
                if !errors.is_empty() {
                    continue;
                }
                let written = section
                    .as_mapping()
                    .unwrap()
                    .values()
                    .flat_map(|actions| actions.as_mapping().unwrap().iter())
                    .flat_map(|(action, keys)| {
                        keys.as_sequence().unwrap().iter().map(move |spelling| {
                            (
                                action.as_str().unwrap().to_owned(),
                                control_key(key(spelling.as_str().unwrap())),
                            )
                        })
                    })
                    .collect::<Vec<_>>();
                for key in grid() {
                    for active in [true, false] {
                        let Some(now) = new
                            .lookup_with_leader(owner, key, active)
                            .filter(|action| APPROVING.contains(action))
                        else {
                            continue;
                        };
                        let named = written.iter().any(|(action, found)| {
                            action == now.name() && *found == control_key(key)
                        });
                        // A list for cancel removes the leader, which gives
                        // back what the leader covered, as in 0.5: still a
                        // built-in approving key.
                        let built_in = defaults.lookup_with_leader(owner, key, active) == Some(now)
                            || defaults.lookup_with_leader(owner, key, false) == Some(now);
                        assert!(
                            named || built_in,
                            "{source} {key:?} leader {leader:?} active {active}"
                        );
                    }
                }
            }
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
    let (map, errors, ..) = compile_both(
        "program-actions: {previous: [Shift-Tab]}",
        KeyStroke::char(' '),
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(map.lookup(Owner::ProgramActions, back_tab), Some(Previous));
    assert_eq!(
        map.lookup(Owner::ProgramActions, key("Shift-Tab")),
        Some(Previous)
    );
    assert_eq!(map.label(Owner::ProgramActions, Previous), "Shift-Tab");
}

#[test]
fn the_overwrite_leader_yields_only_to_a_written_accept_key() {
    // A modified Enter that the leader cancelled with in 0.5 still cancels.
    let map = Bindings::with_leader(key("Shift-Enter"));
    assert_eq!(
        map.lookup(Owner::ProviderOverwrite, key("Shift-Enter")),
        Some(Cancel)
    );
    assert_eq!(
        map.lookup(Owner::ProviderOverwrite, key("Enter")),
        Some(Accept)
    );
    // Plain Enter is accept's written key, so an Enter leader yields.
    let map = Bindings::with_leader(key("Enter"));
    assert_eq!(
        map.lookup(Owner::ProviderOverwrite, key("Enter")),
        Some(Accept)
    );
    assert_eq!(
        map.lookup(Owner::ProviderOverwrite, key("Ctrl-Enter")),
        Some(Accept)
    );
    assert_eq!(
        map.lookup(Owner::ProviderReload, key("Enter")),
        Some(Cancel)
    );
    // A person's accept key is written too.
    let (map, errors, ..) = compile_both(
        "provider-overwrite: {accept: [Shift-Enter]}",
        key("Shift-Enter"),
    );
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        map.lookup(Owner::ProviderOverwrite, key("Shift-Enter")),
        Some(Accept)
    );
}

#[test]
fn a_shift_tab_leader_is_one_key_too() {
    let back_tab = KeyStroke::new(KeyCode::BackTab, Modifiers::SHIFT);
    for spelling in ["Shift-Tab", "BackTab"] {
        let map = Bindings::with_leader(key(spelling));
        assert_eq!(map.lookup(Owner::ContextActions, back_tab), Some(Cancel));
        assert_eq!(
            map.lookup_with_leader(Owner::FilePicker, back_tab, false),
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
    let (map, errors, ..) = compile_both(
        "key-hints: {next: [Down, Ctrl-n]}\nmacro-replay: {cancel: [Ctrl-c]}",
        KeyStroke::char(' '),
    );
    assert!(errors.is_empty());
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Down")),
        Some((Next, Origin::Person))
    );
    assert_eq!(
        map.lookup_entry(Owner::KeyHints, key("Ctrl-n")),
        Some((Next, Origin::Person))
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
        if action == ForwardPane || !matches!(key.code, KeyCode::Char(_)) {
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
    let defaults = Bindings::with_leader(result.keymap.leader());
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
    // Typed text stays text: no literal entry of a control that takes text
    // uses a key that types a character, at any position, under any
    // condition; elsewhere no key of a sequence is a choice key.
    const TEXT: &[Decl] = &[Decl::new("Ctrl-x a", Some(Accept))];
    refused(TableId::Prompt, TEXT, "text or a choice");
    const SINGLE_TEXT: &[Decl] = &[Decl::new("a", Some(Accept))];
    refused(TableId::Prompt, SINGLE_TEXT, "text or a choice");
    const PICKER_TEXT: &[Decl] = &[Decl::new("a b", Some(Next))];
    refused(TableId::Picker, PICKER_TEXT, "text or a choice");
    const EMPTY: &[Decl] = &[Decl::new("Ctrl-x a", Some(Accept)).when(Condition::InputEmpty)];
    refused(TableId::Prompt, EMPTY, "text or a choice");
    const EMPTY_SINGLE: &[Decl] = &[Decl::new("a", Some(Accept)).when(Condition::InputEmpty)];
    refused(TableId::Prompt, EMPTY_SINGLE, "text or a choice");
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
    // The leader's own entry is the one character-key entry a text control
    // may have.
    const LEADER_TEXT: &[Decl] = &[Decl::new("Leader", Some(Cancel)).when(Condition::InputEmpty)];
    assert!(tables_with(TableId::Prompt, LEADER_TEXT).is_ok());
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
    const VARIABLE_STEPS: &[Decl] = &[Decl::new("Leader", Some(Cancel)).then(&[Next])];
    refused(TableId::ProgramActions, VARIABLE_STEPS, "runs one action");
    const TWICE: &[Decl] = &[Decl::new("Leader", Some(Cancel)), Decl::new("Leader", None)];
    refused(TableId::ProgramActions, TWICE, "declared twice");
    const YIELD: &[Decl] = &[Decl {
        yields: true,
        ..Decl::new("F1", Some(Next))
    }];
    refused(
        TableId::ProgramActions,
        YIELD,
        "only an entry spelled with a variable",
    );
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
    // Dropped where 0.5 had none.
    assert_eq!(
        map.lookup_when(Owner::SessionInventory, key("F8"), empty),
        None
    );
    assert_eq!(
        map.lookup_when(Owner::PluginConfirmation, key("F8"), empty),
        None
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
