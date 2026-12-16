// SPDX-License-Identifier: MPL-2.0
//! The 0.5 control defaults, kept for tests only.
//!
//! This is the implementation the declared tables replaced: defaults computed
//! by `action` over every modifier combination, advertised spellings from a
//! separate `labels` list, the leader overlay and the `keys.ui` compiler. The
//! equivalence tests compare the tables against it, so they compare against
//! what 0.5 did rather than against a copy of the new data. Nothing outside
//! tests may use it.

use super::{Action, Owner};
use crate::input::{KeyCode, KeyStroke, Modifiers};
use serde_yaml::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

/// Every key code the 0.5 defaults enumerated.
pub(crate) const GRID: [KeyCode; 50] = [
    // The context review's scrolling keys, entries since stage 5f.
    KeyCode::Char('g'),
    KeyCode::Char('G'),
    KeyCode::Char('z'),
    KeyCode::Char('Z'),
    // The confirmations' option keys (5d).
    KeyCode::Char('y'),
    KeyCode::Char('Y'),
    KeyCode::Char('N'),
    KeyCode::Char('P'),
    KeyCode::Escape,
    KeyCode::Down,
    KeyCode::Up,
    KeyCode::Tab,
    KeyCode::BackTab,
    KeyCode::Enter,
    KeyCode::Char('c'),
    KeyCode::Char('n'),
    KeyCode::Char('p'),
    KeyCode::Char('j'),
    KeyCode::Char('k'),
    KeyCode::PageUp,
    KeyCode::PageDown,
    KeyCode::Char('v'),
    KeyCode::Char('V'),
    KeyCode::Char('C'),
    KeyCode::Char('l'),
    KeyCode::Char(':'),
    KeyCode::Char('+'),
    KeyCode::Char('='),
    KeyCode::Char('-'),
    KeyCode::Char('t'),
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Char('s'),
    KeyCode::Char('b'),
    KeyCode::Char('f'),
    KeyCode::Char('a'),
    KeyCode::Char('e'),
    KeyCode::Char('w'),
    KeyCode::Char('u'),
    KeyCode::Char('h'),
    KeyCode::Char('H'),
    KeyCode::Char('J'),
    KeyCode::Char('K'),
    KeyCode::Char('L'),
    KeyCode::Char('d'),
    KeyCode::Char(' '),
];

fn is_provider(owner: Owner) -> bool {
    matches!(owner, Owner::ProviderReload | Owner::ProviderOverwrite)
}

fn is_plugin_input(owner: Owner) -> bool {
    matches!(
        owner,
        Owner::PluginConfirmation
            | Owner::PluginPicker
            | Owner::PluginForm
            | Owner::PluginChoice
            | Owner::PluginPathCompletion
    )
}

pub(crate) fn inherits_leader(owner: Owner) -> bool {
    !matches!(
        owner,
        Owner::PaneResize
            | Owner::PaneMove
            | Owner::PaneMerge
            | Owner::Completion
            | Owner::ContextReview
            | Owner::MergeAcknowledgment
            | Owner::MergePrefix
            | Owner::MacroReplay
            | Owner::Hover
            | Owner::CharacterInput
            | Owner::ContextLauncher
            | Owner::NativeWindow
            | Owner::NativePreview
            | Owner::GrammarPrefix
            | Owner::KeyHints
    ) && !is_plugin_input(owner)
        && !owner.is_prompt()
        && !owner.is_session_navigation()
}

#[derive(Clone, Debug, Default)]
struct OwnerBindings {
    keys: Arc<HashMap<KeyStroke, Action>>,
    labels: Arc<HashMap<Action, Vec<String>>>,
    configured: std::collections::HashSet<Action>,
    without_leader: Option<Box<OwnerBindings>>,
    inherited_leader: Option<KeyStroke>,
}

/// The 0.5 `ui::Bindings`, with the parts the tests compare.
#[derive(Clone, Debug)]
pub(crate) struct Bindings {
    owners: HashMap<Owner, OwnerBindings>,
}

impl Bindings {
    fn legacy() -> &'static Self {
        static DEFAULTS: LazyLock<Bindings> = LazyLock::new(|| {
            let owners = Owner::ALL
                .into_iter()
                .map(|owner| {
                    let mut keys = HashMap::new();
                    for bits in 0..64 {
                        let modifiers = Modifiers::from_bits(bits).expect("six-bit modifiers");
                        for code in GRID {
                            let key = KeyStroke::new(code, modifiers);
                            if let Some(action) = action(owner, key) {
                                keys.insert(key.canonical_for_binding(), action);
                            }
                        }
                    }
                    let labels = owner
                        .actions()
                        .iter()
                        .map(|&action| {
                            (
                                action,
                                labels(owner, action)
                                    .iter()
                                    .map(|s| (*s).to_owned())
                                    .collect(),
                            )
                        })
                        .collect();
                    (
                        owner,
                        OwnerBindings {
                            keys: Arc::new(keys),
                            labels: Arc::new(labels),
                            configured: Default::default(),
                            without_leader: None,
                            inherited_leader: None,
                        },
                    )
                })
                .collect();
            Bindings { owners }
        });
        &DEFAULTS
    }

    pub(crate) fn with_leader(leader: KeyStroke) -> Self {
        let mut defaults = Self::legacy().clone();
        for (&owner, bindings) in &mut defaults.owners {
            if inherits_leader(owner) {
                bindings.add_owner_leader(owner, leader);
            }
        }
        defaults
    }

    pub(crate) fn export(&self) -> Value {
        let mut owners = std::collections::BTreeMap::new();
        for (&owner, bindings) in &self.owners {
            let mut actions = std::collections::BTreeMap::new();
            for action in &bindings.configured {
                let mut labels = bindings.labels.get(action).cloned().unwrap_or_default();
                labels.sort();
                actions.insert(action.name(), labels);
            }
            if !actions.is_empty() {
                owners.insert(owner.name(), actions);
            }
        }
        serde_yaml::to_value(owners).expect("string mappings")
    }

    pub(crate) fn explicitly_configured(&self, owner: Owner, action: Action) -> bool {
        self.owners[&owner].configured.contains(&action)
    }

    pub(crate) fn lookup_with_leader(
        &self,
        owner: Owner,
        key: KeyStroke,
        leader_active: bool,
    ) -> Option<Action> {
        let bindings = self.owner_bindings(owner, leader_active);
        let canonical = key.canonical_for_binding();
        let action = bindings.keys.get(&canonical).copied()?;
        if (is_provider(owner)
            || is_plugin_input(owner)
            || matches!(owner, Owner::MacroReplay | Owner::KeyHints))
            && !bindings.configured.contains(&action)
            && bindings.inherited_leader != Some(canonical)
        {
            return bindings.keys.get(&key).copied();
        }
        Some(action)
    }

    pub(crate) fn compact_label_with_leader(
        &self,
        owner: Owner,
        action: Action,
        aliases: usize,
        leader_active: bool,
    ) -> String {
        self.owner_bindings(owner, leader_active)
            .labels
            .get(&action)
            .filter(|keys| !keys.is_empty())
            .map_or_else(
                || "unbound".into(),
                |keys| keys[..keys.len().min(aliases.max(1))].join("/"),
            )
    }

    pub(crate) fn label_with_leader(
        &self,
        owner: Owner,
        action: Action,
        leader_active: bool,
    ) -> String {
        self.owner_bindings(owner, leader_active)
            .labels
            .get(&action)
            .filter(|keys| !keys.is_empty())
            .map_or_else(|| "unbound".into(), |keys| keys.join("/"))
    }

    fn owner_bindings(&self, owner: Owner, leader_active: bool) -> &OwnerBindings {
        let bindings = &self.owners[&owner];
        if !leader_active {
            bindings.without_leader.as_deref().unwrap_or(bindings)
        } else {
            bindings
        }
    }
}

impl OwnerBindings {
    fn add_owner_leader(&mut self, owner: Owner, leader: KeyStroke) {
        if owner == Owner::ProviderOverwrite
            && self.keys.get(&leader.canonical_for_binding()) == Some(&Action::Accept)
        {
            return;
        }
        self.add_leader(leader);
    }

    fn add_leader(&mut self, leader: KeyStroke) {
        self.without_leader = Some(Box::new(self.clone()));
        let leader = leader.canonical_for_binding();
        self.inherited_leader = Some(leader);
        Arc::make_mut(&mut self.keys).insert(leader, Action::Cancel);
        let labels = Arc::make_mut(&mut self.labels);
        for (&action, keys) in labels.iter_mut() {
            keys.retain(|source| {
                KeyStroke::parse(source)
                    .is_ok_and(|key| self.keys.get(&key.canonical_for_binding()) == Some(&action))
            });
        }
        for (&action, labels) in labels.iter_mut() {
            if labels.is_empty() {
                let mut alternatives = self
                    .keys
                    .iter()
                    .filter(|(_, found)| **found == action)
                    .map(|(key, _)| key.label())
                    .filter(|label| {
                        KeyStroke::parse(label).is_ok_and(|key| {
                            self.keys.get(&key.canonical_for_binding()) == Some(&action)
                        })
                    })
                    .collect::<Vec<_>>();
                alternatives.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
                if let Some(label) = alternatives.into_iter().next() {
                    labels.push(label);
                }
            }
        }
        let cancel = labels.entry(Action::Cancel).or_default();
        if !cancel.iter().any(|source| {
            KeyStroke::parse(source).is_ok_and(|key| key.canonical_for_binding() == leader)
        }) {
            cancel.push(leader.label());
        }
    }
}

pub(crate) fn compile(
    section: Option<&Value>,
    leader: KeyStroke,
    errors: &mut Vec<String>,
) -> Bindings {
    let mut result = Bindings::with_leader(leader);
    let Some(section) = section else {
        return result;
    };
    let Some(owners) = section.as_mapping() else {
        errors.push("ui rejected: expected owner mappings".into());
        return result;
    };
    if owners.len() > 64 {
        errors.push("ui rejected: too many owners".into());
        return result;
    }
    for (name, mapping) in owners {
        let Some(owner) = Owner::ALL
            .into_iter()
            .find(|owner| Some(owner.name()) == name.as_str())
        else {
            errors.push("ui rejected: unknown owner".into());
            continue;
        };
        let parsed = (|| -> Result<OwnerBindings, String> {
            let mapping = mapping.as_mapping().ok_or("expected action mappings")?;
            if mapping.len() > owner.actions().len() {
                return Err("too many actions".into());
            }
            let mut assignments = HashMap::new();
            for (name, value) in mapping {
                let action = owner
                    .actions()
                    .iter()
                    .copied()
                    .find(|a| Some(a.name()) == name.as_str())
                    .ok_or("unknown action")?;
                let keys = value
                    .as_sequence()
                    .ok_or("expected a list of keys; use [] to unbind")?;
                if keys.len() > 32 {
                    return Err("at most 32 keys per action".into());
                }
                let mut parsed = Vec::new();
                for key in keys {
                    let source = key.as_str().ok_or("keys must be strings")?;
                    if source.len() > 64 {
                        return Err("key spelling exceeds 64 bytes".into());
                    }
                    let key = KeyStroke::parse(source)?.canonical_for_binding();
                    if owner.structural(key) || option_key_0_5(owner, key) {
                        return Err("key belongs to structural text or a menu choice".into());
                    }
                    if parsed.contains(&key) {
                        return Err("duplicate normalized key".into());
                    }
                    parsed.push(key);
                }
                assignments.insert(action, parsed);
            }
            let mut candidate = Bindings::legacy().owners[&owner].clone();
            Arc::make_mut(&mut candidate.keys)
                .retain(|_, action| !assignments.contains_key(action));
            let inherited_leader =
                inherits_leader(owner) && !assignments.contains_key(&Action::Cancel);
            if inherited_leader
                && assignments.iter().any(|(action, keys)| {
                    !(owner == Owner::ProviderOverwrite && *action == Action::Accept)
                        && keys
                            .iter()
                            .any(|key| *key == leader.canonical_for_binding())
                })
            {
                return Err("overlapping action bindings".into());
            }
            candidate.configured = assignments.keys().copied().collect();
            for (action, keys) in assignments {
                Arc::make_mut(&mut candidate.labels)
                    .insert(action, keys.iter().map(|key| key.label()).collect());
                for key in keys {
                    if Arc::make_mut(&mut candidate.keys)
                        .insert(key, action)
                        .is_some()
                    {
                        return Err("overlapping action bindings".into());
                    }
                }
            }
            if inherited_leader {
                candidate.add_owner_leader(owner, leader);
            }
            Ok(candidate)
        })();
        match parsed {
            Ok(candidate) => {
                result.owners.insert(owner, candidate);
            }
            Err(error) => errors.push(format!(
                "ui.{} rejected: {error}; defaults retained",
                owner.name()
            )),
        }
    }
    result
}

/// The 0.5 default action of one key, evaluated on the raw stroke.
pub(crate) fn action(owner: Owner, key: KeyStroke) -> Option<Action> {
    use Action::*;
    if matches!(owner, Owner::PaneResize | Owner::PaneMove) {
        return resize_action(key);
    }
    if owner == Owner::PaneMerge {
        return resize_merge_action(key);
    }
    if matches!(owner, Owner::GrammarPrefix | Owner::KeyHints) {
        return grammar_action(owner, key);
    }
    if owner == Owner::NativePreview {
        return native_preview_action(key);
    }
    if owner == Owner::NativeWindow {
        return super::super::native_window::lookup(key).map(|binding| match binding.action {
            super::super::native_window::Action::FontSize(1) => FontIncrease,
            super::super::native_window::Action::FontSize(-1) => FontDecrease,
            super::super::native_window::Action::PasteText => PasteText,
            _ => unreachable!("factory window action"),
        });
    }
    if owner == Owner::ContextLauncher {
        return (key == KeyStroke::plain(KeyCode::Tab)).then_some(OpenActions);
    }
    if owner == Owner::CharacterInput {
        return (key.code == KeyCode::Escape).then_some(Cancel);
    }
    if owner == Owner::Hover {
        return (key == KeyStroke::plain(KeyCode::Enter)).then_some(Accept);
    }
    if owner == Owner::MacroReplay {
        return (key.code == KeyCode::Escape || key == KeyStroke::ctrl('c')).then_some(Cancel);
    }
    if matches!(owner, Owner::MergeAcknowledgment | Owner::MergePrefix) {
        return merge_action(owner, key);
    }
    if is_plugin_input(owner) {
        return plugin_input_action(owner, key);
    }
    if is_provider(owner) || owner == Owner::ListClose {
        return provider_action(owner, key);
    }
    if owner == Owner::ContextReview {
        return context_review_action(key);
    }
    if owner.is_confirmation() {
        return confirmation_action(owner, key);
    }
    if owner.is_session_navigation() {
        return session_navigation_action(owner, key);
    }
    if owner.is_prompt() {
        return prompt_action(owner, key);
    }
    if owner.is_picker() {
        return picker_action(owner, key);
    }
    let control = key.modifiers.contains(Modifiers::CONTROL);
    if owner == Owner::Completion {
        return match (key.code, control) {
            (KeyCode::Escape, _) => Some(CancelOrContinue),
            (KeyCode::Down, _) | (KeyCode::Char('n'), true) => Some(Next),
            (KeyCode::Up, _) | (KeyCode::Char('p'), true) => Some(Previous),
            (KeyCode::Tab, _) => Some(Accept),
            (KeyCode::Enter, _) => Some(DismissAndContinue),
            (KeyCode::Char('c'), true) => Some(Cancel),
            _ => None,
        };
    }
    if owner.is_list_menu() && key.code == KeyCode::Tab {
        return Some(Back);
    }
    if owner == Owner::ProgramActions || owner.is_list_menu() {
        return match (key.code, control) {
            (KeyCode::Escape | KeyCode::Tab, _) | (KeyCode::Char('c'), true) => Some(Cancel),
            (KeyCode::Down, _) | (KeyCode::Char('n'), true) => Some(Next),
            (KeyCode::Up | KeyCode::BackTab, _) | (KeyCode::Char('p'), true) => Some(Previous),
            (KeyCode::Enter, _) => Some(Accept),
            _ => None,
        };
    }
    if owner == Owner::PluginManagerActions {
        return match (key.code, control) {
            (KeyCode::Escape, _) | (KeyCode::Char('c'), true) => Some(Cancel),
            _ => None,
        };
    }
    if owner == Owner::Path {
        return match (key.code, control) {
            (KeyCode::Tab, _) => Some(OpenActions),
            (KeyCode::Escape, _) | (KeyCode::Char('c'), true) => Some(Cancel),
            _ => None,
        };
    }
    match (key.code, control) {
        (KeyCode::Escape | KeyCode::Tab, _) | (KeyCode::Char('c'), true) => Some(Cancel),
        (KeyCode::Down | KeyCode::Char('j'), false) => Some(Next),
        (KeyCode::Up | KeyCode::Char('k'), false) | (KeyCode::BackTab, _) => Some(Previous),
        (KeyCode::Enter, false) => Some(Accept),
        _ => None,
    }
}

/// The 0.5 advertised spellings, kept apart from the defaults.
pub(crate) fn labels(owner: Owner, action: Action) -> &'static [&'static str] {
    if matches!(owner, Owner::PaneResize | Owner::PaneMove) {
        return resize_labels(action);
    }
    if owner == Owner::PaneMerge {
        return resize_merge_labels(action);
    }
    if owner == Owner::NativePreview {
        return match action {
            Action::Back => &["Esc"],
            Action::Copy => &["Ctrl-c", "Super-c"],
            Action::KeepOpenAndContinue => &["Space", ":", "Ctrl-w"],
            Action::ForwardPane => &[
                "Ctrl-Left",
                "Ctrl-Right",
                "Ctrl-Up",
                "Ctrl-Down",
                "Ctrl-h",
                "Ctrl-j",
                "Ctrl-k",
                "Ctrl-l",
            ],
            _ => &[],
        };
    }
    if owner == Owner::NativeWindow {
        return match action {
            Action::FontIncrease => &["Ctrl-+", "Ctrl-="],
            Action::FontDecrease => &["Ctrl--"],
            Action::PasteText => {
                if cfg!(target_os = "macos") {
                    &["Super-v", "Ctrl-V"]
                } else {
                    &["Ctrl-V"]
                }
            }
            _ => &[],
        };
    }
    if owner == Owner::ContextLauncher {
        return &["Tab"];
    }
    if matches!(owner, Owner::GrammarPrefix | Owner::KeyHints) {
        return grammar_labels(owner, action);
    }
    if owner == Owner::CharacterInput {
        return &["Esc"];
    }
    if owner == Owner::Hover {
        return &["Enter"];
    }
    if owner == Owner::MacroReplay {
        return &["Esc", "Ctrl-c"];
    }
    if matches!(owner, Owner::MergeAcknowledgment | Owner::MergePrefix) {
        return merge_labels(action);
    }
    if is_plugin_input(owner) {
        return plugin_input_labels(owner, action);
    }
    if is_provider(owner) || owner == Owner::ListClose {
        return provider_labels(action);
    }
    if owner == Owner::ContextReview {
        return context_review_labels(action);
    }
    if owner.is_confirmation() {
        return confirmation_labels(owner, action);
    }
    if owner.is_session_navigation() {
        return session_navigation_labels(action);
    }
    if owner.is_prompt() {
        return prompt_labels(owner, action);
    }
    if owner.is_picker() {
        return picker_labels(owner, action);
    }
    use Action::*;
    if owner.is_list_menu() {
        return match action {
            Next => &["Down", "Ctrl-n"],
            Previous => &["Up", "Ctrl-p", "BackTab"],
            Accept => &["Enter"],
            Back => &["Tab"],
            Cancel => &["Esc", "Ctrl-c"],
            _ => &[],
        };
    }
    match (owner, action) {
        (Owner::Completion, Next) => &["Down", "Ctrl-n"],
        (Owner::Completion, Previous) => &["Up", "Ctrl-p"],
        (Owner::Completion, Accept) => &["Tab"],
        (Owner::Completion, Cancel) => &["Ctrl-c"],
        (Owner::Completion, CancelOrContinue) => &["Esc"],
        (Owner::Completion, DismissAndContinue) => &["Enter"],
        (Owner::ProgramActions, Next) => &["Down", "Ctrl-n"],
        (Owner::ProgramActions, Previous) => &["Up", "Ctrl-p", "BackTab"],
        (_, Next) => &["Down", "j"],
        (_, Previous) => &["Up", "k", "BackTab"],
        (_, Accept) => &["Enter"],
        (Owner::Path | Owner::PluginManagerActions, Cancel) => &["Esc", "Ctrl-c"],
        (_, Cancel) => &["Tab", "Esc", "Ctrl-c"],
        (_, OpenActions) => &["Tab"],
        _ => &[],
    }
}

pub(crate) fn native_preview_action(key: KeyStroke) -> Option<Action> {
    use Action::*;
    if (key.modifiers == Modifiers::CONTROL
        && matches!(
            key.code,
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
        ))
        || super::super::is_fast_pane_key(key)
    {
        return Some(ForwardPane);
    }
    if key.code == KeyCode::Escape {
        return Some(Back);
    }
    if matches!(key.code, KeyCode::Char('c' | 'C'))
        && key
            .modifiers
            .intersects(Modifiers::CONTROL | Modifiers::SUPER)
    {
        return Some(Copy);
    }
    if matches!(key.code, KeyCode::Char(':' | ' '))
        || key.code == KeyCode::Char('w') && key.modifiers.contains(Modifiers::CONTROL)
    {
        return Some(KeepOpenAndContinue);
    }
    None
}

fn resize_action(key: KeyStroke) -> Option<Action> {
    use Action::*;
    use KeyCode::*;
    let key = key.canonical_for_binding();
    if key.modifiers != Modifiers::NONE && key.modifiers != Modifiers::SHIFT {
        return None;
    }
    let shift = key.modifiers.contains(Modifiers::SHIFT);
    Some(match key.code {
        Escape if !shift => Cancel,
        Enter if !shift => Accept,
        Tab if !shift => Next,
        Tab | BackTab => Previous,
        Char('u') if !shift => Back,
        Left | Char('h' | 'H') if shift || key.code == Char('H') => ExtendLeft,
        Right | Char('l' | 'L') if shift || key.code == Char('L') => ExtendRight,
        Up | Char('k' | 'K') if shift || key.code == Char('K') => ExtendUp,
        Down | Char('j' | 'J') if shift || key.code == Char('J') => ExtendDown,
        Left | Char('h') => MoveLeft,
        Right | Char('l') => MoveRight,
        Up | Char('k') => MoveUp,
        Down | Char('j') => MoveDown,
        _ => return None,
    })
}

fn resize_labels(action: Action) -> &'static [&'static str] {
    use Action::*;
    match action {
        Next => &["Tab"],
        Previous => &["Shift-Tab"],
        Accept => &["Enter"],
        Cancel => &["Esc"],
        Back => &["u"],
        MoveLeft => &["h", "Left"],
        MoveRight => &["l", "Right"],
        MoveUp => &["k", "Up"],
        MoveDown => &["j", "Down"],
        ExtendLeft => &["H", "Shift-Left"],
        ExtendRight => &["L", "Shift-Right"],
        ExtendUp => &["K", "Shift-Up"],
        ExtendDown => &["J", "Shift-Down"],
        _ => &[],
    }
}

fn resize_merge_action(key: KeyStroke) -> Option<Action> {
    use Action::*;
    use KeyCode::*;
    let key = key.canonical_for_binding();
    if key.modifiers != Modifiers::NONE && key.modifiers != Modifiers::SHIFT {
        return None;
    }
    let shift = key.modifiers.contains(Modifiers::SHIFT);
    Some(match key.code {
        Escape if !shift => Cancel,
        Enter if !shift => Accept,
        Char('u') | KeyCode::Backspace if !shift => Back,
        Left | Char('h' | 'H') => ExtendLeft,
        Right | Char('l' | 'L') => ExtendRight,
        Up | Char('k' | 'K') => ExtendUp,
        Down | Char('j' | 'J') => ExtendDown,
        _ => return None,
    })
}

fn resize_merge_labels(action: Action) -> &'static [&'static str] {
    use Action::*;
    match action {
        Accept => &["Enter"],
        Cancel => &["Esc"],
        Back => &["u", "Backspace"],
        ExtendLeft => &["h", "Left"],
        ExtendRight => &["l", "Right"],
        ExtendUp => &["k", "Up"],
        ExtendDown => &["j", "Down"],
        _ => &[],
    }
}

pub(crate) fn grammar_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    if owner == Owner::GrammarPrefix {
        return match key.code {
            KeyCode::Escape => Some(Action::Cancel),
            KeyCode::Backspace => Some(Action::Back),
            _ => None,
        };
    }
    if key == KeyStroke::ctrl('n') || key == KeyStroke::plain(KeyCode::Down) {
        Some(Action::Next)
    } else if key == KeyStroke::ctrl('p') || key == KeyStroke::plain(KeyCode::Up) {
        Some(Action::Previous)
    } else {
        None
    }
}

fn grammar_labels(owner: Owner, action: Action) -> &'static [&'static str] {
    match (owner, action) {
        (Owner::GrammarPrefix, Action::Cancel) => &["Esc"],
        (Owner::GrammarPrefix, Action::Back) => &["Backspace"],
        (Owner::KeyHints, Action::Next) => &["Ctrl-n", "Down"],
        (Owner::KeyHints, Action::Previous) => &["Ctrl-p", "Up"],
        _ => &[],
    }
}

pub(crate) fn merge_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    if owner == Owner::MergePrefix {
        return (key.code == KeyCode::Escape).then_some(Action::ResetAndContinue);
    }
    match key.code {
        KeyCode::Backspace => Some(Action::Backspace),
        KeyCode::Delete => Some(Action::Delete),
        KeyCode::Left => Some(Action::MoveLeft),
        KeyCode::Right => Some(Action::MoveRight),
        _ => None,
    }
}

fn merge_labels(action: Action) -> &'static [&'static str] {
    match action {
        Action::Backspace => &["Backspace"],
        Action::Delete => &["Delete"],
        Action::MoveLeft => &["Left"],
        Action::MoveRight => &["Right"],
        Action::ResetAndContinue => &["Esc"],
        _ => &[],
    }
}

pub(crate) fn plugin_input_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    use Action::*;
    let plain = key.modifiers.is_empty();
    let control = key.modifiers == Modifiers::CONTROL;
    if owner == Owner::PluginPathCompletion {
        return if plain {
            match key.code {
                KeyCode::Tab => Some(Accept),
                KeyCode::Enter => Some(AcceptOrContinue),
                KeyCode::Up => Some(Previous),
                KeyCode::Down => Some(Next),
                _ => None,
            }
        } else {
            None
        };
    }
    match key.code {
        KeyCode::Escape => Some(Cancel),
        KeyCode::Char('c') if control => Some(Cancel),
        KeyCode::Enter if plain => Some(Accept),
        _ if owner == Owner::PluginConfirmation => None,
        KeyCode::Up | KeyCode::BackTab => Some(Previous),
        KeyCode::Down => Some(Next),
        KeyCode::Char('n') if owner == Owner::PluginPicker && control => Some(Next),
        KeyCode::Char('p') if owner == Owner::PluginPicker && control => Some(Previous),
        KeyCode::Backspace if owner != Owner::PluginChoice => Some(Backspace),
        _ if owner == Owner::PluginPicker => None,
        KeyCode::Tab => Some(Next),
        KeyCode::Left if owner != Owner::PluginChoice || plain => Some(MoveLeft),
        KeyCode::Right if owner != Owner::PluginChoice || plain => Some(MoveRight),
        KeyCode::Char(' ') if owner == Owner::PluginChoice && plain => Some(ToggleSelection),
        _ if owner == Owner::PluginChoice => None,
        KeyCode::Delete => Some(Delete),
        KeyCode::Home => Some(MoveStart),
        KeyCode::End => Some(MoveEnd),
        _ => None,
    }
}

fn plugin_input_labels(owner: Owner, action: Action) -> &'static [&'static str] {
    use Action::*;
    match (owner, action) {
        (Owner::PluginPathCompletion, Accept) => &["Tab"],
        (_, Accept | AcceptOrContinue) => &["Enter"],
        (_, Cancel) => &["Esc", "Ctrl-c"],
        (Owner::PluginPicker, Next) => &["Down", "Ctrl-n"],
        (Owner::PluginPicker, Previous) => &["Up", "BackTab", "Ctrl-p"],
        (Owner::PluginPathCompletion, Next) => &["Down"],
        (Owner::PluginPathCompletion, Previous) => &["Up"],
        (_, Next) => &["Tab", "Down"],
        (_, Previous) => &["Up", "BackTab"],
        (_, Backspace) => &["Backspace"],
        (_, Delete) => &["Delete"],
        (_, MoveLeft) => &["Left"],
        (_, MoveRight) => &["Right"],
        (_, MoveStart) => &["Home"],
        (_, MoveEnd) => &["End"],
        (_, ToggleSelection) => &["Space"],
        _ => &[],
    }
}

pub(crate) fn provider_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    use Action::*;
    let plain = key.modifiers.is_empty();
    let control = key.modifiers == Modifiers::CONTROL;
    match key.code {
        KeyCode::Escape => Some(Cancel),
        KeyCode::Char('c') if control => Some(Cancel),
        KeyCode::Enter if plain => Some(Accept),
        _ if owner == Owner::ProviderOverwrite => None,
        KeyCode::Down | KeyCode::Tab if plain => Some(Next),
        KeyCode::Char('n') if control => Some(Next),
        KeyCode::BackTab => Some(Previous),
        KeyCode::Up if plain => Some(Previous),
        KeyCode::Char('p') if control => Some(Previous),
        _ => None,
    }
}

fn provider_labels(action: Action) -> &'static [&'static str] {
    match action {
        Action::Accept => &["Enter"],
        Action::Cancel => &["Esc", "Ctrl-c"],
        Action::Next => &["Down", "Tab", "Ctrl-n"],
        Action::Previous => &["Up", "BackTab", "Ctrl-p"],
        _ => &[],
    }
}

pub(crate) fn context_review_action(key: KeyStroke) -> Option<Action> {
    use Action::*;
    if key.code == KeyCode::BackTab
        || (key.code == KeyCode::Tab && key.modifiers == Modifiers::SHIFT)
    {
        return Some(ToggleSelection);
    }
    if !key.modifiers.is_empty() {
        return None;
    }
    match key.code {
        KeyCode::Up => Some(Previous),
        KeyCode::Down => Some(Next),
        KeyCode::Tab => Some(ToggleSelection),
        KeyCode::Enter => Some(Accept),
        KeyCode::Escape => Some(Cancel),
        KeyCode::Home => Some(First),
        KeyCode::End => Some(Last),
        _ => None,
    }
}

fn context_review_labels(action: Action) -> &'static [&'static str] {
    use Action::*;
    match action {
        Next => &["Down"],
        Previous => &["Up"],
        ToggleSelection => &["Tab", "Shift-Tab", "BackTab"],
        Accept => &["Enter"],
        Cancel => &["Esc"],
        First => &["Home"],
        Last => &["End"],
        _ => &[],
    }
}

fn confirmation_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    use Action::*;
    if owner == Owner::TreeDelete {
        return (!key
            .modifiers
            .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER)
            && matches!(key.code, KeyCode::Enter | KeyCode::Escape))
        .then_some(Cancel);
    }
    if owner == Owner::FilesystemConfirmation {
        let control = key.modifiers.contains(Modifiers::CONTROL);
        let navigation = match (key.code, control) {
            (KeyCode::Down, _) | (KeyCode::Char('n'), true) => Some(Next),
            (KeyCode::Up, _) | (KeyCode::Char('p'), true) => Some(Previous),
            (KeyCode::PageDown, _) | (KeyCode::Char('d'), true) => Some(PageDown),
            (KeyCode::PageUp, _) | (KeyCode::Char('u'), true) => Some(PageUp),
            (KeyCode::Home, _) => Some(First),
            (KeyCode::End, _) => Some(Last),
            _ => None,
        };
        if navigation.is_some() {
            return navigation;
        }
    }
    match key.code {
        KeyCode::Enter => Some(Accept),
        KeyCode::Escape => Some(Cancel),
        KeyCode::Char('c')
            if !matches!(owner, Owner::StashConfirmation | Owner::TreeDestination)
                && key.modifiers.contains(Modifiers::CONTROL) =>
        {
            Some(Cancel)
        }
        KeyCode::Backspace if matches!(owner, Owner::TextConfirmation | Owner::TreeDestination) => {
            Some(Backspace)
        }
        KeyCode::Delete if owner == Owner::TextConfirmation => Some(Delete),
        KeyCode::Left if owner == Owner::TextConfirmation => Some(MoveLeft),
        KeyCode::Right if owner == Owner::TextConfirmation => Some(MoveRight),
        KeyCode::Home if owner == Owner::TextConfirmation => Some(MoveStart),
        KeyCode::End if owner == Owner::TextConfirmation => Some(MoveEnd),
        _ => None,
    }
}

fn confirmation_labels(owner: Owner, action: Action) -> &'static [&'static str] {
    use Action::*;
    match action {
        Accept => &["Enter"],
        Cancel if matches!(owner, Owner::StashConfirmation | Owner::TreeDestination) => &["Esc"],
        Cancel if owner == Owner::TreeDelete => &["Enter", "Esc"],
        Cancel => &["Esc", "Ctrl-c"],
        Next => &["Down", "Ctrl-n"],
        Previous => &["Up", "Ctrl-p"],
        PageDown => &["PageDown", "Ctrl-d"],
        PageUp => &["PageUp", "Ctrl-u"],
        First => &["Home"],
        Last => &["End"],
        Backspace => &["Backspace"],
        Delete => &["Delete"],
        MoveLeft => &["Left"],
        MoveRight => &["Right"],
        MoveStart => &["Home"],
        MoveEnd => &["End"],
        _ => &[],
    }
}

fn session_navigation_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    use Action::*;
    let control = key.modifiers.contains(Modifiers::CONTROL);
    match (key.code, control) {
        (KeyCode::Escape, _) | (KeyCode::Char('c'), true) => Some(Cancel),
        (KeyCode::Up | KeyCode::BackTab, _) | (KeyCode::Char('p'), true) => Some(Previous),
        (KeyCode::Down, _) | (KeyCode::Char('n'), true) => Some(Next),
        (KeyCode::PageUp, _) | (KeyCode::Char('u'), true) => Some(PageUp),
        (KeyCode::PageDown, _) | (KeyCode::Char('d'), true) => Some(PageDown),
        (KeyCode::Home, _) => Some(First),
        (KeyCode::End, _) => Some(Last),
        (KeyCode::Enter, _) => Some(Accept),
        (KeyCode::Tab, _) if owner == Owner::SessionDirectory => Some(EnterDirectory),
        (KeyCode::Backspace, _) => Some(Backspace),
        _ => None,
    }
}

fn session_navigation_labels(action: Action) -> &'static [&'static str] {
    use Action::*;
    match action {
        Next => &["Down", "Ctrl-n"],
        Previous => &["Up", "Ctrl-p", "BackTab"],
        PageUp => &["PageUp", "Ctrl-u"],
        PageDown => &["PageDown", "Ctrl-d"],
        First => &["Home"],
        Last => &["End"],
        Accept => &["Enter"],
        EnterDirectory => &["Tab"],
        Cancel => &["Esc", "Ctrl-c"],
        Backspace => &["Backspace"],
        _ => &[],
    }
}

fn prompt_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    use Action::*;
    if key.modifiers.contains(Modifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('c') => Some(Cancel),
            KeyCode::Char('s') => Some(Save),
            KeyCode::Char('b') => Some(MoveLeft),
            KeyCode::Char('f') => Some(MoveRight),
            KeyCode::Char('a') => Some(MoveStart),
            KeyCode::Char('e') => Some(MoveEnd),
            KeyCode::Char('w') => Some(DeleteWordBackward),
            KeyCode::Char('u') => Some(DeleteToStart),
            KeyCode::Char('k') => Some(DeleteToEnd),
            KeyCode::Char('h') => Some(DeleteBackward),
            KeyCode::Char('d') => Some(DeleteForward),
            _ => None,
        };
    }
    if key.modifiers.contains(Modifiers::ALT) {
        return match key.code {
            KeyCode::Char('b') => Some(WordLeft),
            KeyCode::Char('f') => Some(WordRight),
            _ => None,
        };
    }
    match key.code {
        KeyCode::Escape => Some(Cancel),
        KeyCode::Enter => Some(Accept),
        KeyCode::Backspace => Some(Backspace),
        KeyCode::Delete if owner != Owner::CommandPrompt => Some(Delete),
        KeyCode::Left => Some(MoveLeft),
        KeyCode::Right => Some(MoveRight),
        KeyCode::Home => Some(if owner == Owner::CommandPrompt {
            First
        } else {
            MoveStart
        }),
        KeyCode::End => Some(if owner == Owner::CommandPrompt {
            Last
        } else {
            MoveEnd
        }),
        KeyCode::Up | KeyCode::BackTab if owner != Owner::TextPrompt => Some(Previous),
        KeyCode::Down if owner != Owner::TextPrompt => Some(Next),
        KeyCode::Tab if owner == Owner::ProgramPrompt => Some(OpenActions),
        KeyCode::Tab if owner != Owner::TextPrompt => Some(Complete),
        _ => None,
    }
}

fn prompt_labels(owner: Owner, action: Action) -> &'static [&'static str] {
    use Action::*;
    match action {
        Accept => &["Enter"],
        Cancel => &["Esc", "Ctrl-c"],
        Save => &["Ctrl-s"],
        MoveLeft => &["Left", "Ctrl-b"],
        MoveRight => &["Right", "Ctrl-f"],
        MoveStart if owner == Owner::CommandPrompt => &["Ctrl-a"],
        MoveStart => &["Home", "Ctrl-a"],
        MoveEnd if owner == Owner::CommandPrompt => &["Ctrl-e"],
        MoveEnd => &["End", "Ctrl-e"],
        WordLeft => &["Alt-b"],
        WordRight => &["Alt-f"],
        DeleteBackward => &["Ctrl-h"],
        DeleteForward => &["Ctrl-d"],
        DeleteWordBackward => &["Ctrl-w"],
        DeleteToStart => &["Ctrl-u"],
        DeleteToEnd => &["Ctrl-k"],
        Backspace => &["Backspace"],
        Delete => &["Delete"],
        Next => &["Down"],
        Previous => &["Up", "BackTab"],
        First => &["Home"],
        Last => &["End"],
        Complete | OpenActions => &["Tab"],
        _ => &[],
    }
}

fn picker_action(owner: Owner, key: KeyStroke) -> Option<Action> {
    use Action::*;
    let control = key.modifiers.contains(Modifiers::CONTROL);
    match key.code {
        KeyCode::Escape => Some(Cancel),
        KeyCode::Char('c') if control => Some(Cancel),
        KeyCode::Char('p') if control => Some(Previous),
        KeyCode::Char('n') if control => Some(Next),
        KeyCode::Char('u') if control => Some(PageUp),
        KeyCode::Char('d') if control => Some(PageDown),
        KeyCode::Char('s') if control => Some(SplitHorizontal),
        KeyCode::Char('v') if control => Some(SplitVertical),
        KeyCode::Char('t') if control => Some(TogglePreview),
        KeyCode::Char('b') if control => Some(MoveLeft),
        KeyCode::Char('f') if control => Some(MoveRight),
        KeyCode::Char('h') if control => Some(DeleteBackward),
        KeyCode::Char('w') if control => Some(DeleteWordBackward),
        KeyCode::Char('k') if control => Some(DeleteToEnd),
        KeyCode::Char('a') if control => Some(MoveStart),
        KeyCode::Char('e') if control => Some(MoveEnd),
        KeyCode::Tab if owner == Owner::Finder && key.modifiers.is_empty() => Some(ToggleMode),
        KeyCode::Tab if owner == Owner::FilePicker => Some(Next),
        KeyCode::Down => Some(Next),
        KeyCode::Up | KeyCode::BackTab => Some(Previous),
        KeyCode::PageUp => Some(PageUp),
        KeyCode::PageDown => Some(PageDown),
        KeyCode::Home => Some(First),
        KeyCode::End => Some(Last),
        KeyCode::Left => Some(MoveLeft),
        KeyCode::Right => Some(MoveRight),
        KeyCode::Backspace => Some(Backspace),
        KeyCode::Delete => Some(Delete),
        KeyCode::Enter => Some(Accept),
        _ => None,
    }
}

fn picker_labels(owner: Owner, action: Action) -> &'static [&'static str] {
    use Action::*;
    match action {
        Accept => &["Enter"],
        Cancel => &["Esc", "Ctrl-c"],
        Next if owner == Owner::FilePicker => &["Down", "Tab", "Ctrl-n"],
        Next => &["Down", "Ctrl-n"],
        Previous => &["Up", "BackTab", "Ctrl-p"],
        PageUp => &["PageUp", "Ctrl-u"],
        PageDown => &["PageDown", "Ctrl-d"],
        First => &["Home"],
        Last => &["End"],
        MoveLeft => &["Left", "Ctrl-b"],
        MoveRight => &["Right", "Ctrl-f"],
        MoveStart => &["Ctrl-a"],
        MoveEnd => &["Ctrl-e"],
        Backspace => &["Backspace"],
        DeleteBackward => &["Ctrl-h"],
        Delete => &["Delete"],
        DeleteWordBackward => &["Ctrl-w"],
        DeleteToEnd => &["Ctrl-k"],
        SplitVertical => &["Ctrl-v"],
        SplitHorizontal => &["Ctrl-s"],
        TogglePreview => &["Ctrl-t"],
        ToggleMode => &["Tab"],
        _ => &[],
    }
}

/// The option keys 0.5 matched in the executors, which its `keys.ui`
/// refused as structural.
fn option_key_0_5(owner: Owner, key: KeyStroke) -> bool {
    key.modifiers.is_empty()
        && match owner {
            Owner::TreeDelete => matches!(key.code, KeyCode::Char('y' | 'Y' | 'n' | 'N')),
            Owner::FilesystemConfirmation => key.code == KeyCode::Char('P'),
            _ => false,
        }
}
