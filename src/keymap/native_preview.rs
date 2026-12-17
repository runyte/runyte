// SPDX-License-Identifier: MPL-2.0
//! Bounded semantic navigation for bundled document previews. Media contributes
//! local navigation; the actual source scope and mode own forwarded commands.
use super::{
    Binding, BindingAvailability, BindingScope, BindingTarget, KeySequence, Keymap,
    program::Program, ui,
};
use crate::{
    command::{EditorCommand as C, Mode},
    input::{KeyCode, KeyStroke, Modifiers},
};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Down,
    Up,
    Left,
    Right,
    PageDown,
    PageUp,
    HalfPageDown,
    HalfPageUp,
    Top,
    Bottom,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    Copy,
    Back,
    Forward,
    DismissAndForward,
    ForwardInput,
    ForwardFocus,
}
impl Action {
    pub const ALL: [Self; 19] = [
        Self::Down,
        Self::Up,
        Self::Left,
        Self::Right,
        Self::PageDown,
        Self::PageUp,
        Self::HalfPageDown,
        Self::HalfPageUp,
        Self::Top,
        Self::Bottom,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ResetZoom,
        Self::Copy,
        Self::Back,
        Self::Forward,
        Self::DismissAndForward,
        Self::ForwardInput,
        Self::ForwardFocus,
    ];
    pub fn description(self) -> &'static str {
        match self {
            Self::Down => "Scroll down",
            Self::Up => "Scroll up",
            Self::Left => "Pan left",
            Self::Right => "Pan right",
            Self::PageDown => "Page down",
            Self::PageUp => "Page up",
            Self::HalfPageDown => "Half page down",
            Self::HalfPageUp => "Half page up",
            Self::Top => "Document start",
            Self::Bottom => "Document end",
            Self::ZoomIn => "Zoom in",
            Self::ZoomOut => "Zoom out",
            Self::ResetZoom => "Reset zoom",
            Self::Copy => "Copy selection",
            Self::Back => "Return to source",
            Self::Forward | Self::ForwardInput | Self::ForwardFocus => "Editor input",
            Self::DismissAndForward => "Return to source and continue",
        }
    }
}
/// Whether these are the steps the preset gives the back keys of a page or a
/// page list, which return from a preview. The same steps under another key,
/// as in an exported keymap, do so too. No other program has a local meaning.
fn is_preset_back(program: &Program) -> bool {
    static BACK: LazyLock<Vec<Program>> = LazyLock::new(|| {
        let escape = KeySequence::from(KeyStroke::plain(KeyCode::Escape));
        [BindingScope::Media, BindingScope::PdfPages]
            .into_iter()
            .filter_map(|scope| {
                match super::default_keymap().lookup_in(Mode::Normal, scope, &escape) {
                    super::Lookup::Exact(binding) => Some(binding.program.clone()),
                    _ => None,
                }
            })
            .collect()
    });
    BACK.contains(program)
}
fn local(binding: &Binding) -> Option<Action> {
    if binding.availability != BindingAvailability::Implemented {
        return None;
    }
    if !binding.is_plain_action() {
        return is_preset_back(&binding.program).then_some(Action::Back);
    }
    let BindingTarget::Editor(command) = binding.target else {
        return None;
    };
    Some(match command {
        C::MediaMoveDown | C::MoveDown | C::ScrollViewDown => Action::Down,
        C::MediaMoveUp | C::MoveUp | C::ScrollViewUp => Action::Up,
        C::MoveLeft | C::MoveLeftOnLine | C::MediaPanLeft => Action::Left,
        C::MoveRight | C::MoveRightOnLine | C::MediaPanRight => Action::Right,
        C::PageDown => Action::PageDown,
        C::PageUp => Action::PageUp,
        C::HalfPageDown => Action::HalfPageDown,
        C::HalfPageUp => Action::HalfPageUp,
        C::MoveFileStart => Action::Top,
        C::MoveFileEnd => Action::Bottom,
        C::MediaZoomIn => Action::ZoomIn,
        C::MediaZoomOut => Action::ZoomOut,
        C::MediaFit | C::MediaActualSize => Action::ResetZoom,
        C::MediaCopySelection => Action::Copy,
        C::MediaBack => Action::Back,
        _ => return None,
    })
}
fn pane(binding: &Binding) -> bool {
    binding.is_plain_action()
        && binding.availability == BindingAvailability::Implemented
        && binding.target.id().category() == crate::command::CommandCategory::Window
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bindings {
    entries: Arc<[(KeySequence, Action)]>,
    /// Exact raw compatibility keys; unlike registry keys these keep Shift.
    fallback: Arc<[(KeyStroke, Action)]>,
    index: Arc<HashMap<KeySequence, Action>>,
    prefixes: Arc<HashSet<KeySequence>>,
    pub unavailable: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lookup {
    Action(Action),
    Prefix,
    None,
}
impl Bindings {
    pub const MAX_ENTRIES: usize = 512;
    pub const MAX_FALLBACK: usize = 512;
    pub fn from_entries(
        entries: Vec<(KeySequence, Action)>,
        fallback: Vec<(KeyStroke, Action)>,
    ) -> Result<Self, String> {
        if entries.len() > Self::MAX_ENTRIES || fallback.len() > Self::MAX_FALLBACK {
            return Err("too many preview bindings".into());
        }
        let mut seen = HashSet::new();
        for (sequence, action) in &entries {
            if sequence.is_empty()
                || sequence.len() > 8
                || sequence
                    .as_slice()
                    .iter()
                    .any(|key| *key != key.canonical_for_binding())
                || !seen.insert(sequence)
            {
                return Err("invalid or duplicate preview sequence".into());
            }
            if matches!(
                action,
                Action::Forward
                    | Action::ForwardInput
                    | Action::ForwardFocus
                    | Action::DismissAndForward
            ) && sequence.len() != 1
            {
                return Err("preview forwarding must own its first stroke".into());
            }
        }
        for (sequence, _) in &entries {
            for len in 1..sequence.len() {
                if seen.contains(&KeySequence::new(
                    sequence.as_slice()[..len].iter().copied(),
                )) {
                    return Err("overlapping preview sequences".into());
                }
            }
        }
        let mut seen = HashSet::new();
        for (key, action) in &fallback {
            if !seen.insert(*key)
                || !matches!(
                    action,
                    Action::Back | Action::Copy | Action::Forward | Action::ForwardInput
                )
            {
                return Err("invalid preview fallback".into());
            }
        }
        let index = entries.iter().cloned().collect();
        let prefixes = entries
            .iter()
            .flat_map(|(sequence, _)| {
                (1..sequence.len())
                    .map(|len| KeySequence::new(sequence.as_slice()[..len].iter().copied()))
            })
            .collect();
        Ok(Self {
            entries: entries.into(),
            fallback: fallback.into(),
            index: Arc::new(index),
            prefixes: Arc::new(prefixes),
            unavailable: false,
        })
    }
    pub fn entries(&self) -> &[(KeySequence, Action)] {
        &self.entries
    }
    pub fn fallback(&self) -> &[(KeyStroke, Action)] {
        &self.fallback
    }
    pub fn lookup(&self, keys: &KeySequence) -> Lookup {
        if let Some(action) = self.index.get(keys) {
            Lookup::Action(*action)
        } else if self.prefixes.contains(keys) {
            Lookup::Prefix
        } else {
            Lookup::None
        }
    }
    pub fn fallback_action(&self, key: KeyStroke) -> Option<Action> {
        self.fallback
            .iter()
            .find(|(candidate, _)| *candidate == key)
            .map(|(_, action)| *action)
    }
    pub fn label(&self, action: Action) -> String {
        let reachable = |key| match self.lookup(&KeySequence::from(key)) {
            Lookup::Action(found) => found == action,
            Lookup::None => self.fallback_action(key) == Some(action),
            Lookup::Prefix => false,
        };
        let escape = KeyStroke::plain(KeyCode::Escape);
        if action == Action::Back && reachable(escape) {
            return escape.label();
        }
        let mut labels = self
            .entries
            .iter()
            .filter(|(_, found)| *found == action)
            .map(|(sequence, _)| sequence.to_string())
            .chain(
                self.fallback
                    .iter()
                    .filter(|(key, found)| *found == action && reachable(*key))
                    .map(|(key, _)| key.label()),
            )
            .collect::<Vec<_>>();
        labels.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
        labels
            .into_iter()
            .next()
            .unwrap_or_else(|| "unbound".into())
    }
    pub fn hints(&self, keys: &KeySequence) -> String {
        self.entries
            .iter()
            .filter(|(sequence, action)| {
                sequence.starts_with(keys)
                    && !matches!(
                        action,
                        Action::Forward
                            | Action::ForwardInput
                            | Action::ForwardFocus
                            | Action::DismissAndForward
                    )
            })
            .map(|(sequence, action)| format!("{sequence}: {}", action.description()))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

type SourceContext = (Mode, BindingScope, Option<super::mode_graph::ModeId>);

#[derive(Debug, Default)]
pub(super) struct Cache(Mutex<HashMap<SourceContext, Bindings>>);
impl Clone for Cache {
    fn clone(&self) -> Self {
        Self::default()
    }
}
impl Keymap {
    pub fn native_preview_help(&self, mode: Mode, source: BindingScope) -> String {
        self.native_preview_help_named(mode, source, self.named_mode_for(mode, source))
    }
    pub fn native_preview_help_named(
        &self,
        mode: Mode,
        source: BindingScope,
        named: Option<super::mode_graph::ModeId>,
    ) -> String {
        let bindings = self.native_preview_named(mode, source, named);
        let mut text = String::from("\nNative document preview\n\n");
        if bindings.unavailable {
            text.push_str("  Preview keymap exceeds its limit; input returns to source\n");
            return text;
        }
        for (action, projected, description) in [
            (ui::Action::Back, Action::Back, "Return to source"),
            (ui::Action::Copy, Action::Copy, "Copy selected preview text"),
            (
                ui::Action::KeepOpenAndContinue,
                Action::Forward,
                "Continue editor input with the preview open",
            ),
            (
                ui::Action::ForwardPane,
                Action::Forward,
                "Forward compatibility pane shortcuts",
            ),
        ] {
            let label = self
                .ui()
                .reachable_label(ui::Owner::NativePreview, action, None, |key| match bindings
                    .lookup(&KeySequence::from(key))
                {
                    Lookup::Action(found) => {
                        found == projected
                            || projected == Action::Forward
                                && matches!(found, Action::ForwardInput | Action::ForwardFocus)
                    }
                    Lookup::None => bindings.fallback_action(key).is_some_and(|found| {
                        found == projected
                            || projected == Action::Forward
                                && matches!(found, Action::ForwardInput | Action::ForwardFocus)
                    }),
                    Lookup::Prefix => false,
                });
            text.push_str(&format!("  {label}  {description}\n"));
        }
        // Navigation is projected from the Media bindings, so it is listed
        // from that projection: a reader should not have to know which media
        // keys a document preview accepts.
        for action in [
            Action::Down,
            Action::Up,
            Action::Left,
            Action::Right,
            Action::PageDown,
            Action::PageUp,
            Action::HalfPageDown,
            Action::HalfPageUp,
            Action::Top,
            Action::Bottom,
            Action::ZoomIn,
            Action::ZoomOut,
            Action::ResetZoom,
        ] {
            // Only the shortest sequences: the view-alignment prefixes repeat
            // most motions, and listing those copies would bury the keys.
            let sequences = bindings
                .entries
                .iter()
                .filter(|(_, found)| *found == action)
                .map(|(sequence, _)| sequence)
                .collect::<Vec<_>>();
            let Some(shortest) = sequences.iter().map(|sequence| sequence.len()).min() else {
                continue;
            };
            let mut keys = sequences
                .into_iter()
                .filter(|sequence| sequence.len() == shortest)
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            keys.sort_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b)));
            keys.dedup();
            text.push_str(&format!(
                "  {}  {}\n",
                keys.join(" / "),
                action.description()
            ));
        }
        text.push('\n');
        use super::pointer_actions::Action as Pointer;
        text.push_str(&self.pointer().help(
            "Mouse in a document preview",
            &[
                Pointer::PreviewZoom,
                Pointer::PreviewScroll,
                Pointer::PreviewHorizontal,
                Pointer::PreviewSelect,
            ],
        ));
        text
    }
    pub fn native_preview(&self, mode: Mode, source: BindingScope) -> Bindings {
        self.native_preview_named(mode, source, self.named_mode_for(mode, source))
    }
    pub fn native_preview_named(
        &self,
        mode: Mode,
        source: BindingScope,
        named: Option<super::mode_graph::ModeId>,
    ) -> Bindings {
        let mut cache = self.preview.0.lock().unwrap();
        if cache.len() >= 16 && !cache.contains_key(&(mode, source, named)) {
            cache.clear();
        }
        cache
            .entry((mode, source, named))
            .or_insert_with(|| project(self, mode, source, named))
            .clone()
    }
}
fn authored(
    binding: &Binding,
    configured: &HashSet<KeySequence>,
    factory: &HashMap<KeySequence, (BindingTarget, bool)>,
) -> bool {
    configured.contains(&binding.sequence)
        || binding.configured_actions
        || factory.get(&binding.sequence) != Some(&(binding.target, binding.is_plain_action()))
}
fn project(
    map: &Keymap,
    mode: Mode,
    source: BindingScope,
    named: Option<super::mode_graph::ModeId>,
) -> Bindings {
    use ui::{Action as U, Owner};
    let factory = |mode, scope| {
        super::default_keymap()
            .bindings_for_scope(mode, scope)
            .map(|binding| {
                (
                    binding.sequence.clone(),
                    (binding.target, binding.is_plain_action()),
                )
            })
            .collect::<HashMap<_, _>>()
    };
    let media_factory = factory(Mode::Normal, BindingScope::Media);
    let source_factory = factory(mode, source);
    let configured = |mode, scope| {
        map.overrides
            .governing(mode, scope)
            .keys()
            .map(|sequence| (*sequence).clone())
            .collect::<HashSet<_>>()
    };
    let media_configured = configured(Mode::Normal, BindingScope::Media);
    let source_configured = configured(mode, source);
    let mut entries = Vec::new();
    for binding in map.bindings_for_scope(Mode::Normal, BindingScope::Media) {
        let Some(action) = local(binding) else {
            continue;
        };
        let replaced = match action {
            Action::Back => map
                .ui()
                .explicitly_configured(Owner::NativePreview, U::Back),
            Action::Copy => map
                .ui()
                .explicitly_configured(Owner::NativePreview, U::Copy),
            _ => false,
        };
        if replaced && !authored(binding, &media_configured, &media_factory) {
            continue;
        }
        entries.push((binding.sequence.clone(), action));
    }
    let local_roots: HashSet<_> = entries
        .iter()
        .map(|(sequence, _)| sequence.as_slice()[0])
        .collect();
    let source_bindings = match named {
        Some(id) => map.bindings_for_named_mode(id).collect::<Vec<_>>(),
        None => map.bindings_for_scope(mode, source).collect::<Vec<_>>(),
    };
    let mut forwarding = HashMap::new();
    for binding in &source_bindings {
        let first = binding.sequence.as_slice()[0];
        if pane(binding) {
            forwarding.insert(first, Action::Forward);
        } else if local_roots.contains(&first)
            && local(binding).is_none()
            && authored(binding, &source_configured, &source_factory)
        {
            forwarding.entry(first).or_insert(Action::DismissAndForward);
        }
    }
    // Only an exact implemented focus command proves that the host input may
    // intentionally transfer the following queued keystrokes to another pane.
    for binding in &source_bindings {
        if binding.sequence.len() == 1
            && pane(binding)
            && matches!(
                binding.target,
                BindingTarget::Editor(
                    C::FocusWindowLeft
                        | C::FocusWindowRight
                        | C::FocusWindowUp
                        | C::FocusWindowDown
                )
            )
            && matches!(
                match named {
                    Some(id) => map.lookup_named(id, &binding.sequence),
                    None => map.lookup_in(mode, source, &binding.sequence),
                },
                super::Lookup::Exact(_)
            )
        {
            forwarding.insert(binding.sequence.as_slice()[0], Action::ForwardFocus);
        }
    }
    let mut fallback = Vec::new();
    for (key, action) in map.ui().keys(Owner::NativePreview) {
        let projected = match action {
            U::Back => Action::Back,
            U::Copy => Action::Copy,
            U::KeepOpenAndContinue
                if map.ui().explicitly_configured(Owner::NativePreview, action) =>
            {
                Action::ForwardInput
            }
            U::KeepOpenAndContinue | U::ForwardPane => Action::Forward,
            _ => unreachable!(),
        };
        if action == U::ForwardPane {
            forwarding
                .entry(key.canonical_for_binding())
                .or_insert(Action::Forward);
        } else if map.ui().explicitly_configured(Owner::NativePreview, action) {
            let key = key.canonical_for_binding();
            entries.retain(|(sequence, _)| sequence.as_slice()[0] != key);
            entries.push((KeySequence::from(key), projected));
            fallback.push((key, projected));
            if matches!(key.code, KeyCode::Char(_)) {
                fallback.push((
                    KeyStroke::new(key.code, key.modifiers | Modifiers::SHIFT),
                    projected,
                ));
            }
        } else {
            fallback.push((key, projected));
            if matches!(key.code, KeyCode::Char(_)) {
                let shifted = KeyStroke::new(key.code, key.modifiers | Modifiers::SHIFT);
                if shifted != key && map.ui().ignores_extra_modifiers(Owner::NativePreview, key) {
                    fallback.push((shifted, projected));
                }
            }
        }
    }
    entries.retain(|(sequence, _)| !forwarding.contains_key(&sequence.as_slice()[0]));
    entries.extend(
        forwarding
            .into_iter()
            .map(|(key, action)| (KeySequence::from(key), action)),
    );
    entries.sort_by_key(|(sequence, _)| sequence.to_string());
    fallback.sort_by_key(|(key, _)| key.label());
    Bindings::from_entries(entries, fallback).unwrap_or_else(|_| Bindings {
        unavailable: true,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn configured(source: &str) -> std::sync::Arc<Keymap> {
        let result = super::super::configured::compile_configuration(
            &serde_yaml::from_str(source).unwrap(),
            super::super::default_keymap(),
        );
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        result.keymap
    }
    fn sequence(source: &str) -> KeySequence {
        KeySequence::parse(source).unwrap()
    }
    #[test]
    fn named_source_modes_keep_distinct_preview_forwarding_and_cached_help() {
        let config = serde_yaml::from_str(
            "key-tables:\n  edit-nav: {inherits: text-normal, bind: {j: delete-selection, F8: pane-focus-right}}\n  view-nav: {inherits: text-normal, bind: {F9: pane-focus-left}}\n",
        ).unwrap();
        let compiled = super::super::configured::compile_configuration(
            &config,
            super::super::default_keymap(),
        );
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let map = compiled.keymap;
        let edit = map.mode_graph().unwrap().id("edit-nav");
        let view = map.mode_graph().unwrap().id("view-nav");
        for _ in 0..2 {
            let editing = map.native_preview_named(Mode::Normal, BindingScope::Global, edit);
            let viewing = map.native_preview_named(Mode::Normal, BindingScope::Global, view);
            assert_eq!(
                editing.lookup(&sequence("j")),
                Lookup::Action(Action::DismissAndForward)
            );
            assert_eq!(viewing.lookup(&sequence("j")), Lookup::Action(Action::Down));
            assert_eq!(
                editing.lookup(&sequence("F8")),
                Lookup::Action(Action::ForwardFocus)
            );
            assert_eq!(viewing.lookup(&sequence("F8")), Lookup::None);
            assert_eq!(
                viewing.lookup(&sequence("F9")),
                Lookup::Action(Action::ForwardFocus)
            );
            assert_eq!(editing.lookup(&sequence("F9")), Lookup::None);
            let edit_help = map.native_preview_help_named(Mode::Normal, BindingScope::Global, edit);
            let view_help = map.native_preview_help_named(Mode::Normal, BindingScope::Global, view);
            assert_ne!(edit_help, view_help);
        }
    }
    #[test]
    fn only_exact_effective_focus_bindings_grant_a_focus_handoff() {
        let map = configured(
            "key-tables: {text-normal: {bind: {F8: pane-focus-right, 'F9 h': pane-focus-left, 'F9 x': pane-close}}}",
        );
        let preview = map.native_preview(Mode::Normal, BindingScope::Global);
        assert_eq!(
            preview.lookup(&sequence("F8")),
            Lookup::Action(Action::ForwardFocus)
        );
        assert_eq!(
            preview.lookup(&sequence("F9")),
            Lookup::Action(Action::Forward)
        );
        assert_eq!(
            preview.lookup(&sequence("Ctrl-w")),
            Lookup::Action(Action::Forward)
        );
        assert_eq!(
            preview.fallback_action(KeyStroke::plain(KeyCode::Char(':'))),
            Some(Action::Forward)
        );
    }
    #[test]
    fn preview_projection_uses_effective_media_navigation_and_source_forwarding() {
        let factory =
            super::super::default_keymap().native_preview(Mode::Normal, BindingScope::Global);
        assert_eq!(factory.lookup(&sequence("j")), Lookup::Action(Action::Down));
        assert_eq!(
            factory.lookup(&sequence("g g")),
            Lookup::Action(Action::Top)
        );
        assert_eq!(
            factory.lookup(&sequence("Ctrl-w")),
            Lookup::Action(Action::Forward)
        );
        assert_eq!(
            factory.fallback_action(KeyStroke::plain(KeyCode::Escape)),
            Some(Action::Back)
        );
        let map = configured(
            "key-tables:\n  media-normal:\n    bind:\n      j: null\n      F8: media-move-down\n",
        );
        let preview = map.native_preview(Mode::Normal, BindingScope::Global);
        assert_eq!(preview.lookup(&sequence("j")), Lookup::None);
        assert_eq!(
            preview.lookup(&sequence("F8")),
            Lookup::Action(Action::Down)
        );
        assert!(
            preview
                .hints(&KeySequence::default())
                .contains("F8: Scroll down")
        );
    }
    /// The Vim preset's h, l, Left and Right are its own row-bound motions over
    /// text. They still pan a preview, as the keys they replace do.
    #[test]
    fn vim_horizontal_motions_pan_the_preview() {
        let config = serde_yaml::from_str("keys:\n  preset: vim\n").unwrap();
        for fast in [false, true] {
            let compiled = super::super::configured::compile_configuration(
                &config,
                &super::super::keymap_for(fast),
            );
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            let map = compiled.keymap;
            for (mode, scope, named) in [
                (Mode::Normal, BindingScope::Global, "vim-normal"),
                (Mode::Select, BindingScope::Global, "visual"),
                (Mode::Select, BindingScope::Global, "visual-line"),
                (Mode::Select, BindingScope::Global, "visual-block"),
                (Mode::Normal, BindingScope::Markdown, "markdown-normal"),
                (Mode::Select, BindingScope::Markdown, "markdown-select"),
            ] {
                let id = map.mode_graph().unwrap().id(named);
                assert!(id.is_some(), "{named}");
                let preview = map.native_preview_named(mode, scope, id);
                for (key, action) in [
                    ("h", Action::Left),
                    ("Left", Action::Left),
                    ("l", Action::Right),
                    ("Right", Action::Right),
                    ("j", Action::Down),
                    ("k", Action::Up),
                ] {
                    assert_eq!(
                        preview.lookup(&sequence(key)),
                        Lookup::Action(action),
                        "{key} in {named}, fast={fast}"
                    );
                }
            }
        }
    }
    /// The preset's media back keys are programs. A preview still closes on
    /// them, under any key and from an exported keymap, but reads no other
    /// program.
    #[test]
    fn only_the_preset_back_program_has_a_preview_meaning() {
        let compile = |source: &str| {
            let compiled = super::super::configured::compile_configuration(
                &serde_yaml::from_str(source).unwrap(),
                super::super::default_keymap(),
            );
            assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
            compiled.keymap
        };
        // The Vim preset's text modes have their own Escape and q, so those
        // first return to the source.
        let runyte = compile("keys: {preset: runyte}");
        let vim = compile("keys: {preset: vim}");
        for (map, scope, back) in [
            (&runyte, BindingScope::Global, Action::Back),
            (&runyte, BindingScope::Markdown, Action::Back),
            (&vim, BindingScope::Global, Action::DismissAndForward),
            (&vim, BindingScope::PdfPages, Action::Back),
        ] {
            let preview = map.native_preview(Mode::Normal, scope);
            for (key, action) in [
                ("j", Action::Down),
                ("Down", Action::Down),
                ("k", Action::Up),
                ("Up", Action::Up),
                ("Esc", back),
                ("q", back),
            ] {
                assert_eq!(
                    preview.lookup(&sequence(key)),
                    Lookup::Action(action),
                    "{scope:?} {key}"
                );
            }
        }
        let exported = compile(&super::super::export::yaml(&runyte).unwrap());
        for (scope, key) in [
            (BindingScope::Global, "q"),
            (BindingScope::PdfPages, "q"),
            (BindingScope::PdfPages, "Esc"),
        ] {
            assert_eq!(
                exported
                    .native_preview(Mode::Normal, scope)
                    .lookup(&sequence(key)),
                Lookup::Action(Action::Back),
                "{scope:?} {key}"
            );
        }

        let steps = "{action: mode-enter, arg: normal}, {if: media-at-fit, then: [{if: media-has-selection, then: [media-selection-clear], else: [media-leave]}], else: [media-fit]}";
        let map = configured(&format!(
            "key-tables: {{media-normal: {{bind: {{F8: [{steps}], F9: [media-zoom-in, {steps}], F10: {{if: media-at-fit, then: [move-down], else: [view-scroll-down]}}, F11: [media-fit, media-leave], k: [move-up, move-up]}}}}}}"
        ));
        let preview = map.native_preview(Mode::Normal, BindingScope::Global);
        assert_eq!(
            preview.lookup(&sequence("F8")),
            Lookup::Action(Action::Back)
        );
        for key in ["F9", "F10", "F11", "k"] {
            assert_eq!(preview.lookup(&sequence(key)), Lookup::None, "{key}");
        }

        // Keys spelled out in a page list return to it without acting there.
        let map = configured(
            "key-tables: {pdf-pages-normal: {bind: {q: {if: {mode: select}, then: [{action: mode-enter, arg: normal}, selection-keep-primary, selection-collapse-head], else: [media-leave]}, Esc: media-leave}}}",
        );
        let preview = map.native_preview(Mode::Normal, BindingScope::PdfPages);
        for (key, action) in [("q", Action::Back), ("Esc", Action::DismissAndForward)] {
            assert_eq!(
                preview.lookup(&sequence(key)),
                Lookup::Action(action),
                "{key}"
            );
        }

        // Replacing Back still removes the keys the preset gives it.
        let map = configured("key-tables: {native-preview: {bind: {F8: back, Any-Esc: null}}}");
        let preview = map.native_preview(Mode::Normal, BindingScope::Global);
        assert_eq!(preview.lookup(&sequence("q")), Lookup::None);
        assert_eq!(preview.lookup(&sequence("Esc")), Lookup::None);
        assert_eq!(
            preview.lookup(&sequence("F8")),
            Lookup::Action(Action::Back)
        );
    }
    #[test]
    fn preview_does_not_truncate_action_chains_or_steal_host_prefixes() {
        let map = configured(
            "key-tables: {text-normal: {bind: {'g x': move-word-forward, F8: [move-down, move-up]}}}",
        );
        let preview = map.native_preview(Mode::Normal, BindingScope::Global);
        assert_eq!(
            preview.lookup(&sequence("g")),
            Lookup::Action(Action::DismissAndForward)
        );
        assert_eq!(preview.lookup(&sequence("g g")), Lookup::None);
        assert_eq!(preview.lookup(&sequence("F8")), Lookup::None);
        assert!(!preview.hints(&KeySequence::default()).contains("F8"));
    }
    #[test]
    fn preview_ui_replacement_suppresses_inherited_aliases_and_keeps_authored_media() {
        let map = configured(
            "key-tables:\n  native-preview:\n    bind:\n      F8: back\n      Any-Esc: null\n      Any-Ctrl-c: null\n      Any-Super-c: null\n      Ctrl-Left: null\n      Ctrl-Right: null\n      Ctrl-Up: null\n      Ctrl-Down: null\n      Ctrl-h: null\n      Ctrl-j: null\n      Ctrl-k: null\n      Ctrl-l: null\n  media-normal:\n    bind:\n      F7: media-back\n",
        );
        let preview = map.native_preview(Mode::Normal, BindingScope::Global);
        assert_eq!(
            preview.lookup(&sequence("F8")),
            Lookup::Action(Action::Back)
        );
        assert_eq!(
            preview.lookup(&sequence("F7")),
            Lookup::Action(Action::Back)
        );
        assert!(
            preview
                .fallback_action(KeyStroke::plain(KeyCode::Escape))
                .is_none()
        );
        assert!(preview.fallback_action(KeyStroke::ctrl('c')).is_none());
        assert_eq!(
            preview.lookup(&sequence("Ctrl-w")),
            Lookup::Action(Action::Forward)
        );
    }
    #[test]
    fn preview_back_messages_follow_effective_replacement_and_removal() {
        assert_eq!(
            super::super::default_keymap()
                .native_preview(Mode::Normal, BindingScope::Global)
                .label(Action::Back),
            "Esc"
        );
        let map = configured("key-tables: {native-preview: {bind: {F8: back, Any-Esc: null}}}");
        assert_eq!(
            map.native_preview(Mode::Normal, BindingScope::Global)
                .label(Action::Back),
            "F8"
        );
        let map = configured("key-tables: {native-preview: {bind: {Any-Esc: null}}}");
        assert_eq!(
            map.native_preview(Mode::Normal, BindingScope::Global)
                .label(Action::Back),
            "unbound"
        );
    }

    #[test]
    fn preview_projection_wire_admission_rejects_overlaps_duplicates_and_long_sequences() {
        for entries in [
            vec![(sequence("g"), Action::Top), (sequence("g g"), Action::Top)],
            vec![(sequence("g g"), Action::Forward)],
            vec![(sequence("g"), Action::Top); 2],
            vec![(KeySequence::default(), Action::Top)],
            vec![(sequence("a b c d e f g h i"), Action::Top)],
        ] {
            assert!(Bindings::from_entries(entries, vec![]).is_err());
        }
        assert!(Bindings::from_entries(vec![], vec![(KeyStroke::ctrl('x'), Action::Top)]).is_err());
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;
    #[test]
    fn preview_compatibility_preserves_all_raw_modifier_variants() {
        let map = super::super::default_keymap().native_preview(Mode::Normal, BindingScope::Global);
        assert!(!map.unavailable);
        for bits in 0..64 {
            for code in [
                KeyCode::Escape,
                KeyCode::Char('c'),
                KeyCode::Char('C'),
                KeyCode::Char(':'),
                KeyCode::Char(' '),
                KeyCode::Char('w'),
                KeyCode::Char('h'),
                KeyCode::Left,
            ] {
                let key = KeyStroke::new(code, Modifiers::from_bits(bits).unwrap());
                let expected = match ui::legacy::native_preview_action(key) {
                    Some(ui::Action::Back) => Some(Action::Back),
                    Some(ui::Action::Copy) => Some(Action::Copy),
                    // The leader and the window key keep the preview open
                    // as the variables are: exactly.
                    Some(ui::Action::KeepOpenAndContinue)
                        if code == KeyCode::Char(':')
                            || key == KeyStroke::char(' ')
                            || key == KeyStroke::ctrl('w') =>
                    {
                        Some(Action::Forward)
                    }
                    Some(ui::Action::KeepOpenAndContinue) => None,
                    Some(ui::Action::ForwardPane) => {
                        assert!(matches!(
                            map.lookup(&KeySequence::from(key)),
                            Lookup::Action(Action::Forward | Action::ForwardFocus)
                        ));
                        None
                    }
                    _ => None,
                };
                assert_eq!(map.fallback_action(key), expected, "{key:?}");
            }
        }
    }
    #[test]
    fn preview_projection_budget_is_atomic_visible_and_cache_is_bounded() {
        let bindings = (0..=Bindings::MAX_ENTRIES)
            .map(|index| {
                Binding::implemented_in(
                    &[Mode::Normal],
                    BindingScope::Media,
                    KeyStroke::char(char::from_u32(0x1000 + index as u32).unwrap()),
                    C::MediaMoveDown,
                )
            })
            .collect();
        let map = Keymap::new(bindings).unwrap();
        let preview = map.native_preview(Mode::Normal, BindingScope::Global);
        assert!(preview.unavailable);
        assert!(preview.entries().is_empty());
        assert!(preview.fallback().is_empty());
        assert!(
            map.native_preview_help(Mode::Normal, BindingScope::Global)
                .contains("exceeds its limit")
        );
        for id in 0..40 {
            map.native_preview(Mode::Normal, BindingScope::Plugin(id));
            assert!(map.preview.0.lock().unwrap().len() <= 16);
        }
    }
}
