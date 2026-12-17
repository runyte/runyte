// SPDX-License-Identifier: MPL-2.0

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use unicode_width::UnicodeWidthStr;

use crate::{
    command::{CommandCapability, EditorCommand, Mode},
    input::{KeyCode, KeyStroke},
    keymap::{
        Binding, BindingAvailability, BindingNamespace, BindingRole, BindingScope, BindingTarget,
        Key, KeySequence, Keymap, Lookup,
    },
    service_health::AppCapabilitySnapshot,
};

pub const DEFAULT_MESSAGE_TIMEOUT: Duration = Duration::from_millis(1_200);
pub const KEY_HINT_KEY_WIDTH: usize = 12;
pub const KEY_HINT_MAX_KEY_WIDTH: usize = 20;
pub const KEY_HINT_MAX_DESCRIPTION_WIDTH: usize = 44;
pub const KEY_HINT_COLUMN_GAP: usize = 2;
pub const KEY_HINT_MAX_POPUP_HEIGHT: usize = 16;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyHintRow {
    pub sequence: KeySequence,
    /// Presentation spelling for a group; `sequence` retains its first binding.
    pub grouped_keys: Option<String>,
    /// A shorter or historical spelling of the same command, when the registry
    /// names one. Discovery shows it so reaching a command through its
    /// namespace still teaches the key someone will want next time.
    pub alias: Option<KeySequence>,
    /// Modes in which a cross-mode alias is active. `None` means the row's
    /// current mode, so ordinary same-mode aliases stay compact.
    pub alias_modes: Option<&'static [Mode]>,
    /// What the status line calls each of `alias_modes` in the active keymap.
    pub alias_mode_labels: Option<String>,
    pub target: Option<BindingTarget>,
    pub description: std::borrow::Cow<'static, str>,
    /// The registry's shorter wording of `description`, when it has one.
    pub short_description: Option<&'static str>,
    pub availability: BindingAvailability,
    pub capability: Option<CommandCapability>,
    pub unavailable_reason: Option<String>,
    /// The plugin commands the row's binding names, looked up when its key is
    /// pressed. The frontend marks the row while one of them cannot run.
    pub plugin_commands: Vec<crate::command::PluginCommandName>,
    pub role: BindingRole,
    pub exact: bool,
    pub namespace: bool,
}

impl KeyHintRow {
    fn from_binding(binding: &Binding, exact: bool) -> Self {
        let description = binding.discovery_description();
        // A program can be described by its first action too.
        let short_description = (description == binding.target.description())
            .then(|| binding.target.id().hint_description())
            .flatten();
        Self {
            sequence: binding.sequence.clone(),
            grouped_keys: None,
            alias: binding.alias.clone(),
            alias_modes: binding.alias_modes,
            alias_mode_labels: None,
            target: (!binding.configured_actions && binding.is_plain_action())
                .then_some(binding.target),
            description,
            short_description,
            availability: binding.availability,
            capability: binding.action_capability(),
            unavailable_reason: None,
            plugin_commands: binding.plugin_commands().collect(),
            role: binding.role,
            exact,
            namespace: false,
        }
    }

    fn from_namespace(namespace: &BindingNamespace) -> Self {
        Self {
            sequence: namespace.sequence.clone(),
            grouped_keys: None,
            alias: None,
            alias_modes: None,
            alias_mode_labels: None,
            target: None,
            description: namespace.description.clone(),
            short_description: None,
            availability: BindingAvailability::Implemented,
            capability: namespace.capability,
            unavailable_reason: None,
            plugin_commands: Vec::new(),
            role: BindingRole::Primary,
            exact: false,
            namespace: true,
        }
    }

    /// A namespace row for bindings that share a prefix no registry entry
    /// labels. It is as prominent as the most prominent binding it holds.
    fn from_fold(sequence: KeySequence, members: &[&Binding]) -> Self {
        Self {
            sequence,
            grouped_keys: None,
            alias: None,
            alias_modes: None,
            alias_mode_labels: None,
            target: None,
            description: fold_label(members).into(),
            short_description: None,
            availability: BindingAvailability::Implemented,
            capability: None,
            unavailable_reason: None,
            plugin_commands: Vec::new(),
            role: members
                .iter()
                .map(|binding| binding.role)
                .min()
                .unwrap_or_default(),
            exact: false,
            namespace: true,
        }
    }

    /// Applies one active-buffer capability snapshot to this presentation row.
    /// Platform refusal takes precedence; other planned/unsupported metadata remains authoritative.
    pub fn apply_capabilities(&mut self, capabilities: &AppCapabilitySnapshot) {
        // Set from the plugin registry, which this snapshot does not cover.
        if !self.plugin_commands.is_empty() && self.unavailable_reason.is_some() {
            return;
        }
        if let Some(reason) = self
            .target
            .and_then(|target| target.id().platform_unavailable())
        {
            self.unavailable_reason = Some(reason.to_owned());
            return;
        }
        self.unavailable_reason = if self.availability.is_implemented() {
            self.capability.and_then(|capability| {
                capabilities
                    .capability_availability(capability)
                    .reason()
                    .map(str::to_owned)
            })
        } else {
            None
        };
    }
}

/// The complete key field shown for one hint, including its advertised alias.
pub fn key_hint_keys(row: &KeyHintRow) -> String {
    if let Some(keys) = &row.grouped_keys {
        return keys.clone();
    }
    match row.alias.as_ref() {
        Some(alias) => match row.alias_modes {
            Some(modes) => {
                let modes = row.alias_mode_labels.clone().unwrap_or_else(|| {
                    modes
                        .iter()
                        .map(|mode| mode.label())
                        .collect::<Vec<_>>()
                        .join("/")
                });
                format!("{}, {modes} {alias}", row.sequence)
            }
            None => format!("{}, {alias}", row.sequence),
        },
        None => row.sequence.to_string(),
    }
}

/// The complete visible description of one hint row.
///
/// The registry's description is shown where it fits, and its shorter wording
/// where only that does. An action that is unavailable keeps its wording and
/// gives the full reason, or a short one, after it. Only an action with no
/// wording that fits is shown by its name.
pub fn key_hint_description(row: &KeyHintRow) -> String {
    let marker = format!(
        "{}{}",
        if row.namespace { " ›" } else { "" },
        if row.exact { "=" } else { "" }
    );
    let full_reason = match (&row.unavailable_reason, row.availability) {
        (Some(reason), _) => format!(" · unavailable: {reason}"),
        (_, BindingAvailability::Implemented) => String::new(),
        (_, BindingAvailability::Planned(reason)) => format!(" · planned: {reason}"),
        (_, BindingAvailability::Unsupported(reason)) => format!(" · unsupported: {reason}"),
    };
    let short_reason = short_reason(row).map_or_else(String::new, |reason| format!(" · {reason}"));
    let compose = |text: &str, reason: &str| format!("{text}{marker}{reason}");
    let fits =
        |text: &String| UnicodeWidthStr::width(text.as_str()) <= KEY_HINT_MAX_DESCRIPTION_WIDTH;
    let wordings = [Some(row.description.as_ref()), row.short_description];
    for reason in [&full_reason, &short_reason] {
        for wording in wordings.into_iter().flatten() {
            let text = compose(wording, reason);
            if fits(&text) {
                return text;
            }
        }
    }

    // Configured action lists and arguments have no shorter semantic name.
    // Keep their complete text in the snapshot/help and abbreviate only the
    // fixed-width hint cell, rather than replacing it with the first action.
    if row.target.is_none() && !row.namespace && row.grouped_keys.is_none() {
        return abbreviated(
            &compose(&row.description, &full_reason),
            KEY_HINT_MAX_DESCRIPTION_WIDTH,
        );
    }
    // A menu's title can be a person's own, up to 64 bytes: it is shortened,
    // and the marker and the reason it is unavailable stay whole.
    if row.namespace {
        let tail = format!("{marker}{short_reason}");
        let room =
            KEY_HINT_MAX_DESCRIPTION_WIDTH.saturating_sub(UnicodeWidthStr::width(tail.as_str()));
        return format!("{}{tail}", abbreviated(&row.description, room));
    }
    let name = match row.target {
        None => row.description.to_string(),
        Some(BindingTarget::Plugin(_)) => row
            .description
            .split(" — ")
            .next()
            .unwrap_or("plugin")
            .to_owned(),
        Some(target) => capitalized(&target.name().replace('-', " ")),
    };
    let text = compose(&name, &short_reason);
    debug_assert!(
        fits(&text),
        "key-hint description exceeds {KEY_HINT_MAX_DESCRIPTION_WIDTH} cells: {text}"
    );
    text
}

/// `text`, or as much of it as fits in `width` cells with an ellipsis after it.
fn abbreviated(text: &str, width: usize) -> String {
    if UnicodeWidthStr::width(text) <= width {
        return text.to_owned();
    }
    let mut shortened = String::new();
    let mut used = 0;
    for character in text.chars() {
        let cells = unicode_width::UnicodeWidthChar::width(character).unwrap_or(0);
        if used + cells >= width {
            break;
        }
        used += cells;
        shortened.push(character);
    }
    if width > 0 {
        shortened.push('…');
    }
    shortened
}

/// What fits beside a wording when the full reason does not.
fn short_reason(row: &KeyHintRow) -> Option<&'static str> {
    use crate::service_health::{EDITOR_MODE_REASON, PERSISTENT_SESSION_STANDALONE_REASON};
    let Some(reason) = row.unavailable_reason.as_deref() else {
        return match row.availability {
            BindingAvailability::Implemented => None,
            BindingAvailability::Planned(_) => Some("planned"),
            BindingAvailability::Unsupported(_) => Some("unsupported"),
        };
    };
    Some(match (reason, row.capability) {
        (EDITOR_MODE_REASON, _) | (_, Some(CommandCapability::Workspace)) => "no workspace",
        ("Syntax is still parsing", Some(CommandCapability::Syntax)) => "parsing",
        (_, Some(CommandCapability::Syntax)) => "no syntax",
        (_, Some(CommandCapability::LspDocument | CommandCapability::LspManager)) => "no LSP",
        (_, Some(CommandCapability::GitProject | CommandCapability::GitRefresh)) => "no Git",
        (_, Some(CommandCapability::PersistentSession))
        | (PERSISTENT_SESSION_STANDALONE_REASON, Some(CommandCapability::SessionControls)) => {
            "persistent only"
        }
        (
            _,
            Some(
                CommandCapability::GitFetchBranch
                | CommandCapability::GitMergeContinue
                | CommandCapability::GitMergeActive
                | CommandCapability::GitConflict
                | CommandCapability::GitConflictWhole
                | CommandCapability::SessionControls
                | CommandCapability::Terminals,
            )
            | None,
        ) => "unavailable",
    })
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

/// Rows for the continuations of `prefix` that no declared namespace claims.
///
/// Bindings a plugin or configuration adds under a prefix the registry never
/// labelled would otherwise all appear at once, several keys deep. Any next
/// key that leads to more than one of them becomes a namespace row of its
/// own, the way a declared namespace does; pressing it reveals them. A lone
/// binding stays visible in full, since folding it would only hide it, and a
/// prefix that is itself a command keeps its row and its continuations.
fn fold_undeclared_prefixes(prefix: &KeySequence, continuations: Vec<&Binding>) -> Vec<KeyHintRow> {
    let depth = prefix.len() + 1;
    let mut groups: Vec<(KeySequence, Vec<&Binding>)> = Vec::new();
    for binding in continuations {
        let next = KeySequence::new(binding.sequence.as_slice()[..depth].iter().copied());
        match groups.iter_mut().find(|(sequence, _)| *sequence == next) {
            Some((_, members)) => members.push(binding),
            None => groups.push((next, vec![binding])),
        }
    }
    let mut rows = Vec::new();
    for (sequence, members) in groups {
        let foldable =
            members.len() > 1 && members.iter().all(|binding| binding.sequence.len() > depth);
        if foldable {
            rows.push(KeyHintRow::from_fold(sequence, &members));
        } else {
            rows.extend(
                members
                    .into_iter()
                    .map(|binding| KeyHintRow::from_binding(binding, false)),
            );
        }
    }
    rows
}

/// The label for a namespace no one declared: the command name its bindings
/// share, such as `::time` for `::time-add` and `::time-pause`, or how many
/// commands it holds when they share none.
fn fold_label(members: &[&Binding]) -> String {
    let names = members
        .iter()
        .map(|binding| match binding.target {
            BindingTarget::Plugin(_) => binding.description.split(" — ").next().unwrap_or_default(),
            target => target.name(),
        })
        .collect::<Vec<_>>();
    let stem = shared_command_stem(&names);
    let label = stem.map(|stem| format!("{stem} commands"));
    match label {
        // The namespace marker counts toward the description limit.
        Some(label)
            if UnicodeWidthStr::width(label.as_str()) + 2 <= KEY_HINT_MAX_DESCRIPTION_WIDTH =>
        {
            label
        }
        _ => format!("{} commands", members.len()),
    }
}

/// The longest leading name every command shares, ending where a name does
/// or at a `-` or `.` separator, so `time-add` and `time-delete` share `time`
/// rather than `time-`, and `git-log` and `git-local` share `git`, not `git-lo`.
fn shared_command_stem<'a>(names: &[&'a str]) -> Option<&'a str> {
    let separators = ['-', '.'];
    let first = *names.first()?;
    let mut length = names.iter().skip(1).fold(first.len(), |length, name| {
        first[..length]
            .char_indices()
            .zip(name.chars())
            .find(|((_, left), right)| left != right)
            .map_or(length.min(name.len()), |((index, _), _)| index)
    });
    loop {
        let stem = &first[..length];
        if names
            .iter()
            .all(|name| name.len() == length || name[length..].starts_with(separators))
        {
            let stem = stem.trim_end_matches(separators);
            return (!stem.trim_start_matches(':').is_empty()).then_some(stem);
        }
        length = stem.rfind(separators)?;
    }
}

/// Collapse only a complete numbered family in the effective registry. A
/// remapped destination must remain individually discoverable.
fn collapse_session_hints(rows: &mut Vec<KeyHintRow>, prefix: &KeySequence) {
    let commands = [
        EditorCommand::Session1,
        EditorCommand::Session2,
        EditorCommand::Session3,
        EditorCommand::Session4,
        EditorCommand::Session5,
        EditorCommand::Session6,
        EditorCommand::Session7,
        EditorCommand::Session8,
        EditorCommand::Session9,
    ];
    let mut indices = Vec::with_capacity(commands.len());
    for (digit, command) in ('1'..='9').zip(commands) {
        let mut sequence = prefix.clone();
        sequence.push(Key::char(digit));
        let Some(index) = rows.iter().position(|row| {
            row.sequence == sequence
                && row.target == Some(BindingTarget::Editor(command))
                && row.alias.is_none()
                && row.availability == BindingAvailability::Implemented
                && row.role == BindingRole::Primary
                && !row.exact
        }) else {
            return;
        };
        indices.push(index);
    }
    let mut group = rows[indices[0]].clone();
    group.grouped_keys = Some(format!("{prefix} 1-9"));
    group.target = None;
    group.description = "Attach to persistent session".into();
    group.short_description = Some("Attach to a session");
    indices.sort_unstable();
    for index in indices.into_iter().rev() {
        rows.remove(index);
    }
    rows.push(group);
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyHintLayout {
    pub columns: usize,
    pub key_width: usize,
    pub description_width: usize,
    pub capacity: usize,
    pub offset: usize,
    pub visible_rows: usize,
    pub content_rows: usize,
    pub height: u16,
}

/// Resolves the responsive grid shared by standalone and attached frontends.
pub fn key_hint_layout(
    editor_width: u16,
    editor_height: u16,
    row_count: usize,
    widest_key: usize,
    widest_description: usize,
    requested_offset: usize,
) -> KeyHintLayout {
    let key_width = widest_key.clamp(KEY_HINT_KEY_WIDTH, KEY_HINT_MAX_KEY_WIDTH);
    // The source invariant keeps this at or below 44 for built-in rows. Do
    // not clamp here: an unexpected wider row must cost a column rather than
    // letting the renderer clip it to preserve a denser grid.
    let description_width = widest_description;
    let stride = key_width + 1 + description_width + KEY_HINT_COLUMN_GAP;
    let columns = (1..=3)
        .rev()
        .find(|columns| {
            *columns <= row_count
                && 2usize.saturating_add(*columns * stride) <= usize::from(editor_width)
        })
        .unwrap_or(1);
    let maximum_content_rows = usize::from(editor_height)
        .saturating_sub(2)
        .min(KEY_HINT_MAX_POPUP_HEIGHT.saturating_sub(2))
        .max(1);
    let capacity = maximum_content_rows * columns;
    let offset = requested_offset.min(row_count.saturating_sub(capacity));
    let visible_rows = row_count.saturating_sub(offset).min(capacity);
    let content_rows = visible_rows.div_ceil(columns).max(1);
    let height = (content_rows + 2).min(usize::from(editor_height)) as u16;
    KeyHintLayout {
        columns,
        key_width,
        description_width,
        capacity,
        offset,
        visible_rows,
        content_rows,
        height,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HintEventResult {
    Forward,
    Consumed,
}

/// Presentation-neutral state for modal key discovery.
///
/// Discovery is an exploration tool, not a report of what just ran: the popup
/// is open only while a prefix is pending and more keys are expected. A
/// binding that resolves on its first key executes without ever opening it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyHintState {
    pending: KeySequence,
    message: Option<String>,
    expires_at: Option<Instant>,
    message_timeout: Duration,
    scroll_offset: usize,
    scroll_limit: Cell<Option<usize>>,
    counting: bool,
    binding_mode: Option<crate::keymap::mode_graph::ModeId>,
}

impl Default for KeyHintState {
    fn default() -> Self {
        Self::with_timeout(DEFAULT_MESSAGE_TIMEOUT)
    }
}

impl KeyHintState {
    pub fn with_timeout(message_timeout: Duration) -> Self {
        Self {
            pending: KeySequence::default(),
            message: None,
            expires_at: None,
            message_timeout,
            scroll_offset: 0,
            scroll_limit: Cell::new(None),
            counting: false,
            binding_mode: None,
        }
    }

    fn literal_input(&self, mode: Mode, scope: BindingScope, keymap: &Keymap) -> bool {
        self.binding_mode
            .or_else(|| keymap.named_mode_for(mode, scope))
            .and_then(|id| keymap.mode_graph()?.get(id))
            .map(|mode| mode.unbound_keys() != crate::keymap::mode_graph::UnboundKeys::Report)
            .unwrap_or(matches!(mode, Mode::Insert | Mode::Replace))
    }

    fn lookup<'a>(
        &self,
        keymap: &'a Keymap,
        mode: Mode,
        scope: BindingScope,
        sequence: &KeySequence,
    ) -> Lookup<'a> {
        match self.binding_mode {
            Some(id) => keymap.lookup_named(id, sequence),
            None => keymap.lookup_in(mode, scope, sequence),
        }
    }

    pub fn observe_named(
        &mut self,
        key: impl Into<KeyStroke>,
        mode: Mode,
        scope: BindingScope,
        named: Option<crate::keymap::mode_graph::ModeId>,
        keymap: &Keymap,
    ) -> HintEventResult {
        self.observe_at_named(key, mode, scope, named, keymap, Instant::now())
    }

    pub fn rows_named(
        &self,
        keymap: &Keymap,
        mode: Mode,
        scope: BindingScope,
        named: Option<crate::keymap::mode_graph::ModeId>,
    ) -> Vec<KeyHintRow> {
        if self.binding_mode.is_some() && self.binding_mode != named {
            return Vec::new();
        }
        self.rows_for(keymap, mode, scope, named)
    }

    pub fn pending(&self) -> &KeySequence {
        &self.pending
    }

    pub fn is_pending(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn is_visible(&self) -> bool {
        self.is_pending() || self.message.is_some()
    }

    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    pub fn scroll_offset(&self) -> usize {
        self.scroll_limit
            .get()
            .map_or(self.scroll_offset, |limit| self.scroll_offset.min(limit))
    }

    /// Records the maximum offset for the geometry used by the latest frame.
    ///
    /// Geometry remains a renderer concern; retaining only its resolved bound
    /// lets repeated input saturate without teaching this state about rows,
    /// columns, or terminal cells.
    pub fn note_scroll_limit(&self, maximum_offset: usize) {
        self.scroll_limit.set(Some(maximum_offset));
    }

    /// Whether a plain vertical arrow is free to scroll the open hint popup.
    ///
    /// Registered continuations win so bindings such as `z Down` still reach
    /// the grammar. `Ctrl-n`/`Ctrl-p` remain available when an arrow is claimed
    /// by the pending sequence.
    pub fn scrolls_with_arrow_in(
        &self,
        code: KeyCode,
        mode: Mode,
        scope: BindingScope,
        keymap: &Keymap,
    ) -> bool {
        if !self.is_pending()
            || matches!(mode, Mode::Command | Mode::List)
            || self.literal_input(mode, scope, keymap)
            || !matches!(code, KeyCode::Up | KeyCode::Down)
        {
            return false;
        }

        let mut candidate = self.pending.clone();
        candidate.push(KeyStroke::plain(code));
        matches!(
            self.lookup(keymap, mode, scope, &candidate),
            Lookup::NoMatch
        )
    }

    fn scroll_action(
        &self,
        key: KeyStroke,
        mode: Mode,
        scope: BindingScope,
        keymap: &Keymap,
    ) -> Option<crate::keymap::ui::Action> {
        use crate::keymap::ui::Owner;
        if !self.is_pending() {
            return None;
        }
        if let Some(action) = keymap.ui().unconditional_hint_action(key) {
            return Some(action);
        }
        let action = keymap.ui().lookup_unconditional(Owner::KeyHints, key)?;
        (key.modifiers.is_empty() && self.scrolls_with_arrow_in(key.code, mode, scope, keymap))
            .then_some(action)
    }

    pub(crate) fn cancel_key_label(&self, mode: Mode, keymap: &Keymap) -> String {
        if !self.literal_input(mode, BindingScope::Global, keymap) {
            keymap.ui().label(
                crate::keymap::ui::Owner::GrammarPrefix,
                crate::keymap::ui::Action::Cancel,
            )
        } else {
            "Esc".into()
        }
    }

    pub(crate) fn scroll_key_label(
        &self,
        mode: Mode,
        scope: BindingScope,
        keymap: &Keymap,
    ) -> String {
        use crate::keymap::ui::{Action, Owner};
        if !keymap
            .ui()
            .explicitly_configured(Owner::KeyHints, Action::Next)
            && !keymap
                .ui()
                .explicitly_configured(Owner::KeyHints, Action::Previous)
        {
            let arrows = self.scrolls_with_arrow_in(KeyCode::Up, mode, scope, keymap)
                && self.scrolls_with_arrow_in(KeyCode::Down, mode, scope, keymap);
            return if arrows {
                "Ctrl-n/p ↑/↓"
            } else {
                "Ctrl-n/p"
            }
            .into();
        }
        [Action::Next, Action::Previous]
            .map(|action| {
                keymap
                    .ui()
                    .reachable_label(Owner::KeyHints, action, None, |key| {
                        self.scroll_action(key, mode, scope, keymap) == Some(action)
                    })
            })
            .join(" / ")
    }

    /// Low-level mutation retained for callers that reconstruct state.
    pub fn push(&mut self, key: Key) {
        self.dismiss_transient();
        self.pending.push(key);
        self.reset_scroll();
        self.counting = false;
    }

    pub fn backspace(&mut self) -> Option<Key> {
        self.reset_scroll();
        self.pending.pop()
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.message = None;
        self.expires_at = None;
        self.reset_scroll();
        self.counting = false;
    }

    pub fn display_pending(&self) -> String {
        self.pending.to_string()
    }

    pub fn observe(
        &mut self,
        key: impl Into<KeyStroke>,
        mode: Mode,
        keymap: &Keymap,
    ) -> HintEventResult {
        self.observe_in(key, mode, BindingScope::Global, keymap)
    }

    pub fn observe_in(
        &mut self,
        key: impl Into<KeyStroke>,
        mode: Mode,
        scope: BindingScope,
        keymap: &Keymap,
    ) -> HintEventResult {
        self.observe_at_in(key, mode, scope, keymap, Instant::now())
    }

    pub fn observe_at(
        &mut self,
        key: impl Into<KeyStroke>,
        mode: Mode,
        keymap: &Keymap,
        now: Instant,
    ) -> HintEventResult {
        self.observe_at_in(key, mode, BindingScope::Global, keymap, now)
    }

    pub fn observe_at_in(
        &mut self,
        key: impl Into<KeyStroke>,
        mode: Mode,
        scope: BindingScope,
        keymap: &Keymap,
        now: Instant,
    ) -> HintEventResult {
        self.observe_at_named(
            key,
            mode,
            scope,
            keymap.named_mode_for(mode, scope),
            keymap,
            now,
        )
    }

    fn observe_at_named(
        &mut self,
        key: impl Into<KeyStroke>,
        mode: Mode,
        scope: BindingScope,
        named: Option<crate::keymap::mode_graph::ModeId>,
        keymap: &Keymap,
        now: Instant,
    ) -> HintEventResult {
        if self.binding_mode.is_some() && self.binding_mode != named {
            self.clear();
        }
        self.binding_mode = named;
        let key = key.into();
        self.expire_at(now);
        // While typing, only a key the current table binds as a prefix opens
        // the hints: the same lookup that decides what a terminal takes.
        if self.literal_input(mode, scope, keymap)
            && !self.is_pending()
            && !named.is_some_and(|named| keymap.is_typing_prefix(named, key))
        {
            self.clear();
            return HintEventResult::Forward;
        }
        if !matches!(
            mode,
            Mode::Normal | Mode::Select | Mode::Insert | Mode::Replace
        ) {
            self.clear();
            return HintEventResult::Forward;
        }

        let scroll_down = self
            .scroll_action(key, mode, scope, keymap)
            .map(|action| action == crate::keymap::ui::Action::Next);
        if let Some(down) = scroll_down {
            self.scroll(down);
            return HintEventResult::Consumed;
        }

        let prefix_action = if !self.literal_input(mode, scope, keymap) {
            self.is_pending()
                .then(|| {
                    keymap
                        .ui()
                        .lookup_unconditional(crate::keymap::ui::Owner::GrammarPrefix, key)
                })
                .flatten()
        } else {
            // Insert/Replace preserve their existing observation behavior;
            // their grammar uses fallback/reprocessing, not modal cancellation.
            match key.code {
                KeyCode::Escape => Some(crate::keymap::ui::Action::Cancel),
                KeyCode::Backspace => Some(crate::keymap::ui::Action::Back),
                _ => None,
            }
        };
        if prefix_action == Some(crate::keymap::ui::Action::Cancel) {
            self.clear();
            return HintEventResult::Forward;
        }

        if self.pending.is_empty()
            && key.modifiers.is_empty()
            && let KeyCode::Char(digit @ '0'..='9') = key.code
            && (digit != '0' || self.counting)
        {
            self.dismiss_transient();
            self.counting = true;
            return HintEventResult::Forward;
        }
        self.counting = false;

        self.dismiss_transient();
        if prefix_action == Some(crate::keymap::ui::Action::Back) && self.pending.len() > 1 {
            self.pending.pop();
            self.reset_scroll();
            return HintEventResult::Forward;
        }

        let inside_prefix = !self.pending.is_empty();
        let mut candidate = self.pending.clone();
        candidate.push(key);
        match self.lookup(keymap, mode, scope, &candidate) {
            Lookup::NoMatch => {
                self.pending.clear();
                self.reset_scroll();
                // Only report a dead end that was reached from an open menu; a
                // stray unbound key outside one is not worth a popup.
                if inside_prefix {
                    let candidate = candidate.to_string();
                    self.message = Some(format!("No binding: {candidate}"));
                    self.expires_at = Some(now + self.message_timeout);
                }
            }
            Lookup::Exact(_) => {
                self.pending.clear();
                self.expires_at = None;
                self.reset_scroll();
            }
            Lookup::Prefix(_) | Lookup::ExactAndPrefix { .. } => {
                self.pending = candidate;
                self.expires_at = None;
                self.reset_scroll();
            }
        }
        HintEventResult::Forward
    }

    pub fn rows(&self, keymap: &Keymap, mode: Mode) -> Vec<KeyHintRow> {
        self.rows_in(keymap, mode, BindingScope::Global)
    }

    pub fn rows_in(&self, keymap: &Keymap, mode: Mode, scope: BindingScope) -> Vec<KeyHintRow> {
        self.rows_for(keymap, mode, scope, keymap.named_mode_for(mode, scope))
    }
    fn rows_for(
        &self,
        keymap: &Keymap,
        mode: Mode,
        scope: BindingScope,
        named: Option<crate::keymap::mode_graph::ModeId>,
    ) -> Vec<KeyHintRow> {
        let mut context = self.clone();
        context.binding_mode = named;
        context.build_rows_in(keymap, mode, scope)
    }
    fn build_rows_in(&self, keymap: &Keymap, mode: Mode, scope: BindingScope) -> Vec<KeyHintRow> {
        if self.pending.is_empty() {
            return Vec::new();
        }
        // A `Ctrl-4` that nothing here begins with is read as `Ctrl-\`, as
        // dispatch reads it, so the rows are those of the keys as written.
        let aliased = |bindings: &[&crate::keymap::Binding]| {
            !bindings.is_empty()
                && bindings
                    .iter()
                    .all(|binding| !binding.sequence.starts_with(&self.pending))
        };
        if let Some(alias) = crate::keymap::legacy_control_alias(&self.pending)
            && match self.lookup(keymap, mode, scope, &self.pending) {
                Lookup::Prefix(bindings) => aliased(&bindings),
                Lookup::ExactAndPrefix { continuations, .. } => aliased(&continuations),
                Lookup::NoMatch | Lookup::Exact(_) => false,
            }
        {
            let mut aliased = self.clone();
            aliased.pending = alias;
            return aliased.build_rows_in(keymap, mode, scope);
        }
        let namespaces = keymap
            .menus_in(mode, scope, self.binding_mode, |keys| {
                keys.len() == self.pending.len() + 1 && keys.starts_with(&self.pending)
            })
            .into_iter()
            // A group is offered only when something in it works in this view,
            // by the rule dispatch refuses by and help lists by.
            .filter(
                |namespace| match self.lookup(keymap, mode, scope, &namespace.sequence) {
                    Lookup::NoMatch => false,
                    Lookup::Exact(binding) => binding.admitted_in(scope),
                    Lookup::Prefix(bindings) => {
                        bindings.iter().any(|binding| binding.admitted_in(scope))
                    }
                    Lookup::ExactAndPrefix { .. } => true,
                },
            )
            .collect::<Vec<_>>();
        let (exact, continuations) = match self.lookup(keymap, mode, scope, &self.pending) {
            Lookup::NoMatch => (None, Vec::new()),
            Lookup::Exact(binding) => (Some(binding), Vec::new()),
            Lookup::Prefix(bindings) => (None, bindings),
            Lookup::ExactAndPrefix {
                exact,
                continuations,
            } => (Some(exact), continuations),
        };
        let exact = exact.filter(|binding| binding.admitted_in(scope));
        let continuations = continuations
            .into_iter()
            .filter(|binding| binding.admitted_in(scope))
            .filter(|binding| {
                binding.sequence.len() == self.pending.len() + 1
                    || !namespaces
                        .iter()
                        .any(|namespace| binding.sequence.starts_with(&namespace.sequence))
            })
            .collect::<Vec<_>>();
        let mut rows = exact
            .map(|binding| KeyHintRow::from_binding(binding, true))
            .into_iter()
            .collect::<Vec<_>>();
        rows.extend(fold_undeclared_prefixes(&self.pending, continuations));
        rows.extend(namespaces.into_iter().map(KeyHintRow::from_namespace));
        // Aliases belong to the effective view: a child can suppress or change
        // the alias without changing what siblings advertise.
        for row in &mut rows {
            if let Some(alias) = &row.alias {
                let valid = row
                    .alias_modes
                    .unwrap_or(std::slice::from_ref(&mode))
                    .iter()
                    .all(|&alias_mode| {
                        matches!(if alias_mode == mode { self.lookup(keymap, mode, scope, alias) } else { keymap.lookup_in(alias_mode, scope, alias) }, Lookup::Exact(binding)
                        if Some(binding.target) == row.target && binding.is_plain_action())
                    });
                if !valid {
                    row.alias = None;
                    row.alias_modes = None;
                } else if let Some(modes) = row.alias_modes {
                    row.alias_mode_labels = Some(
                        modes
                            .iter()
                            .map(|&alias_mode| {
                                crate::key_spelling::role_label(keymap, alias_mode, scope)
                            })
                            .collect::<Vec<_>>()
                            .join("/"),
                    );
                }
            }
        }
        collapse_session_hints(&mut rows, &self.pending);
        rows.sort_by(|left, right| {
            left.role
                .cmp(&right.role)
                .then_with(|| left.sequence.to_string().cmp(&right.sequence.to_string()))
        });
        rows
    }

    pub fn time_until_expiry(&self, now: Instant) -> Option<Duration> {
        self.expires_at
            .map(|deadline| deadline.saturating_duration_since(now))
    }

    pub fn expire_at(&mut self, now: Instant) -> bool {
        if self.expires_at.is_some_and(|deadline| deadline <= now) {
            self.message = None;
            self.expires_at = None;
            self.reset_scroll();
            true
        } else {
            false
        }
    }

    fn dismiss_transient(&mut self) {
        self.message = None;
        self.expires_at = None;
    }

    fn reset_scroll(&mut self) {
        self.scroll_offset = 0;
        self.scroll_limit.set(None);
    }

    fn scroll(&mut self, down: bool) {
        let limit = self.scroll_limit.get().unwrap_or(usize::MAX);
        self.scroll_offset = self.scroll_offset.min(limit);
        if down {
            self.scroll_offset = self.scroll_offset.saturating_add(1).min(limit);
        } else {
            self.scroll_offset = self.scroll_offset.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::input::Modifiers;
    use std::time::{Duration, Instant};

    use crate::{
        command::{COMMANDS, ColonCommand, CommandId, EditorCommand, Mode},
        input::{KeyCode, KeyStroke},
        keymap::{
            Binding, BindingAvailability, BindingRole, BindingScope, BindingTarget, Key,
            KeySequence, Keymap, default_keymap,
        },
        service_health::{AppCapabilitySnapshot, CommandAvailability},
    };

    use super::KeyHintRow;

    use super::{
        HintEventResult, KEY_HINT_MAX_DESCRIPTION_WIDTH, KeyHintState, key_hint_description,
        key_hint_layout,
    };

    #[test]
    fn responsive_layout_uses_only_complete_columns() {
        for (key_width, two_columns, three_columns) in [(12, 120, 179), (20, 136, 203)] {
            assert_eq!(
                key_hint_layout(two_columns - 1, 20, 20, key_width, 44, 0).columns,
                1
            );
            assert_eq!(
                key_hint_layout(two_columns, 20, 20, key_width, 44, 0).columns,
                2
            );
            assert_eq!(
                key_hint_layout(three_columns - 1, 20, 20, key_width, 44, 0).columns,
                2
            );
            assert_eq!(
                key_hint_layout(three_columns, 20, 20, key_width, 44, 0).columns,
                3
            );
        }
        assert_eq!(key_hint_layout(u16::MAX, 20, 2, 12, 10, 0).columns, 2);
    }

    #[test]
    fn responsive_layout_shares_capacity_offset_and_column_major_height() {
        let layout = key_hint_layout(120, 10, 20, 12, 44, usize::MAX);

        assert_eq!(layout.columns, 2);
        assert_eq!(layout.capacity, 16);
        assert_eq!(layout.offset, 4);
        assert_eq!(layout.visible_rows, 16);
        assert_eq!(layout.content_rows, 8);
        assert_eq!(layout.height, 10);
    }

    #[test]
    fn every_complete_hint_description_fits_forty_four_terminal_cells() {
        use unicode_width::UnicodeWidthStr as _;

        let unavailable = AppCapabilitySnapshot {
            syntax: CommandAvailability::Unavailable(
                "syntax is unavailable for this buffer".to_owned(),
            ),
            lsp_manager: CommandAvailability::Unavailable(
                "language-server manager is not attached".to_owned(),
            ),
            lsp_document: CommandAvailability::Unavailable(
                "language servers are disabled in settings".to_owned(),
            ),
            git_project: CommandAvailability::Unavailable(
                "Git repository discovery failed".to_owned(),
            ),
            git_refresh: CommandAvailability::Available,
            git_fetch_branch: CommandAvailability::Available,
            git_merge_active: CommandAvailability::Available,
            git_merge_continue: CommandAvailability::Available,
            git_conflict: CommandAvailability::Available,
            git_conflict_whole: CommandAvailability::Available,
            persistent_session: CommandAvailability::Unavailable("needs mux mode".to_owned()),
            session_controls: CommandAvailability::Unavailable("needs mux mode".to_owned()),
            workspace: CommandAvailability::Unavailable(
                crate::service_health::EDITOR_MODE_REASON.to_owned(),
            ),
            terminals: CommandAvailability::Unavailable(
                crate::service_health::EDITOR_MODE_REASON.to_owned(),
            ),
            contexts: crate::service_health::ContextSnapshot::default(),
        };
        let assert_fits = |row: &KeyHintRow| {
            let description = key_hint_description(row);
            assert!(
                description.width() <= KEY_HINT_MAX_DESCRIPTION_WIDTH,
                "{} cells: {description}",
                description.width()
            );
        };

        for binding in default_keymap().bindings() {
            for exact in [false, true] {
                let mut row = KeyHintRow::from_binding(binding, exact);
                assert_fits(&row);
                row.apply_capabilities(&unavailable);
                assert_fits(&row);
            }
        }
        let targets = EditorCommand::ALL
            .iter()
            .copied()
            .map(BindingTarget::Editor)
            .chain(COMMANDS.iter().filter_map(|spec| match spec.id {
                CommandId::Colon(command) => Some(BindingTarget::Colon(command)),
                CommandId::Editor(_) | CommandId::Plugin(_) | CommandId::PluginName(_) => None,
            }))
            .collect::<Vec<_>>();
        assert_eq!(targets.len(), 564, "the command inventory changed");
        for target in targets {
            let mut row = KeyHintRow {
                sequence: KeySequence::default(),
                grouped_keys: None,
                alias: None,
                alias_modes: None,
                alias_mode_labels: None,
                target: Some(target),
                description: target.description().into(),
                short_description: target.id().hint_description(),
                availability: BindingAvailability::Implemented,
                capability: target.id().capability(),
                unavailable_reason: None,
                plugin_commands: Vec::new(),
                role: BindingRole::Primary,
                exact: true,
                namespace: false,
            };
            assert_fits(&row);
            if row.capability.is_some() {
                row.unavailable_reason =
                    Some("a dynamically reported capability failure".to_owned());
                assert_fits(&row);
            }
        }
        for namespace in default_keymap().namespaces() {
            let mut row = KeyHintRow::from_namespace(namespace);
            assert_fits(&row);
            row.apply_capabilities(&unavailable);
            assert_fits(&row);
        }

        let mut variants = KeyHintRow::from_binding(&default_keymap().bindings()[0], false);
        variants.description = "A deliberately expansive registry description".into();
        variants.availability = BindingAvailability::Planned("requires a parser");
        assert_fits(&variants);
        variants.availability = BindingAvailability::Unsupported("not on this platform");
        assert_fits(&variants);
        variants.availability = BindingAvailability::Implemented;
        variants.capability = None;
        variants.unavailable_reason = Some("a dynamically reported capability failure".to_owned());
        assert_fits(&variants);
    }

    /// Every capability unavailable: in an editor with a workspace, while
    /// syntax is parsing, and in editor mode, which does offer syntax.
    fn unavailable_capabilities() -> [AppCapabilitySnapshot; 3] {
        use crate::service_health::{EDITOR_MODE_REASON, PERSISTENT_SESSION_STANDALONE_REASON};
        const SERVICE: &str = "the service is not attached to this workspace";
        const SYNTAX: &str = "syntax is unavailable for this buffer";
        [
            (SYNTAX, SERVICE, PERSISTENT_SESSION_STANDALONE_REASON),
            (
                "Syntax is still parsing",
                SERVICE,
                "session service is unavailable",
            ),
            (SYNTAX, EDITOR_MODE_REASON, EDITOR_MODE_REASON),
        ]
        .map(|(syntax, reason, session)| {
            let reason = || CommandAvailability::Unavailable(reason.to_owned());
            let session = || CommandAvailability::Unavailable(session.to_owned());
            AppCapabilitySnapshot {
                syntax: CommandAvailability::Unavailable(syntax.to_owned()),
                lsp_manager: reason(),
                lsp_document: reason(),
                git_project: reason(),
                git_refresh: reason(),
                git_fetch_branch: reason(),
                git_merge_active: reason(),
                git_merge_continue: reason(),
                git_conflict: reason(),
                git_conflict_whole: reason(),
                persistent_session: session(),
                session_controls: session(),
                workspace: reason(),
                terminals: reason(),
                contexts: Default::default(),
            }
        })
    }

    #[test]
    fn preset_menus_show_every_action_by_its_description_or_shorter_wording() {
        let mut unseen = Vec::new();
        let mut checked = 0;
        for fast in [false, true] {
            let keymap = crate::keymap::keymap_for(fast);
            let prefixes = keymap
                .bindings()
                .iter()
                .flat_map(|binding| {
                    let keys = binding.sequence.as_slice();
                    (1..keys.len()).map(|end| KeySequence::new(keys[..end].iter().copied()))
                })
                .collect::<std::collections::HashSet<_>>();
            for prefix in &prefixes {
                let mut hints = KeyHintState::default();
                for &key in prefix.as_slice() {
                    hints.push(key);
                }
                for mode in [Mode::Normal, Mode::Select, Mode::Insert, Mode::Replace] {
                    for &scope in BindingScope::ALL {
                        for mut row in hints.rows_in(&keymap, mode, scope) {
                            for capabilities in [None]
                                .into_iter()
                                .chain(unavailable_capabilities().map(Some))
                            {
                                if let Some(capabilities) = &capabilities {
                                    row.apply_capabilities(capabilities);
                                }
                                let shown = key_hint_description(&row);
                                checked += 1;
                                let worded = shown.starts_with(row.description.as_ref())
                                    || row
                                        .short_description
                                        .is_some_and(|short| shown.starts_with(short));
                                if !worded || shown.ends_with('…') {
                                    unseen.push(format!("{}: {shown}", row.sequence));
                                }
                            }
                        }
                    }
                }
            }
        }
        unseen.sort();
        unseen.dedup();
        assert!(checked > 0);
        assert!(unseen.is_empty(), "{unseen:#?}");
    }

    #[test]
    fn every_action_starts_with_a_capital_and_shorter_wordings_are_shorter() {
        use unicode_width::UnicodeWidthStr as _;

        for id in EditorCommand::ALL
            .iter()
            .copied()
            .map(CommandId::Editor)
            .chain(COMMANDS.iter().map(|spec| spec.id))
        {
            let target = match id {
                CommandId::Editor(command) => BindingTarget::Editor(command),
                CommandId::Colon(command) => BindingTarget::Colon(command),
                CommandId::Plugin(_) | CommandId::PluginName(_) => continue,
            };
            let mut row = KeyHintRow::from_binding(
                &Binding::implemented(&[Mode::Normal], KeySequence::from(Key::char('x')), target),
                false,
            );
            assert_eq!(row.short_description, id.hint_description());
            if let Some(short) = id.hint_description() {
                assert!(short.width() < target.description().width(), "{short}");
                assert!(short.width() <= KEY_HINT_MAX_DESCRIPTION_WIDTH, "{short}");
            }
            for capabilities in [None]
                .into_iter()
                .chain(unavailable_capabilities().map(Some))
            {
                if let Some(capabilities) = &capabilities {
                    row.apply_capabilities(capabilities);
                }
                let shown = key_hint_description(&row);
                assert!(shown.starts_with(char::is_uppercase), "{shown}");
            }
        }
    }

    #[test]
    fn an_unavailable_action_keeps_its_wording_beside_a_short_reason() {
        let keymap = default_keymap();
        let row = |keys: &str| {
            let sequence = KeySequence::parse(keys).unwrap();
            let mut hints = KeyHintState::default();
            for &key in &sequence.as_slice()[..sequence.len() - 1] {
                hints.push(key);
            }
            hints
                .rows(keymap, Mode::Normal)
                .into_iter()
                .find(|row| row.sequence == sequence)
                .unwrap()
        };
        let [unavailable, parsing, editor] = unavailable_capabilities();
        for (keys, available, reasons) in [
            (
                "Space g g",
                "Open the changed-file list",
                ["no Git", "no Git", "no workspace"],
            ),
            (
                "Ctrl-w a",
                "Go to the previous session",
                ["persistent only", "persistent only", "no workspace"],
            ),
            (
                "Space x s",
                "Shrink the syntax selection",
                ["no syntax", "parsing", "no syntax"],
            ),
        ] {
            let mut row = row(keys);
            assert_eq!(key_hint_description(&row), available);
            for (capabilities, reason) in [&unavailable, &parsing, &editor].into_iter().zip(reasons)
            {
                row.apply_capabilities(capabilities);
                assert_eq!(
                    key_hint_description(&row),
                    format!("{available} · {reason}")
                );
            }
        }
        // The shorter wording is for the reason alone, and a reason that fits
        // is given in full.
        let mut manager = row("Space Space");
        manager.apply_capabilities(&unavailable);
        assert_eq!(
            key_hint_description(&manager),
            "Open the session manager · persistent only"
        );
        let mut symbol = row("Space l r");
        symbol.unavailable_reason = Some("no server".to_owned());
        assert_eq!(
            key_hint_description(&symbol),
            "Rename symbol · unavailable: no server"
        );
    }

    fn event(character: char) -> KeyStroke {
        KeyStroke::char(character)
    }

    #[test]
    fn rows_are_derived_from_the_registry_prefix() {
        let mut hints = KeyHintState::default();
        hints.observe(event(' '), Mode::Normal, default_keymap());

        let rows = hints.rows(default_keymap(), Mode::Normal);
        assert!(
            rows.iter()
                .any(|row| row.target == Some(BindingTarget::Editor(EditorCommand::OpenExplorer)))
        );
        assert!(rows.iter().any(|row| {
            row.namespace
                && row.sequence == KeySequence::from([Key::char(' '), Key::char('/')])
                && row.description == "Look past this buffer"
        }));
    }

    #[test]
    fn reload_hint_reads_its_description_from_the_registry() {
        let mut hints = KeyHintState::default();
        hints.observe(event(' '), Mode::Normal, default_keymap());

        let reload = hints
            .rows(default_keymap(), Mode::Normal)
            .into_iter()
            .find(|row| row.target == Some(BindingTarget::Colon(ColonCommand::Reload)))
            .expect("the Space namespace lists reload");
        assert_eq!(reload.description, "Reload the active buffer");
    }

    #[test]
    fn cross_mode_aliases_name_the_modes_the_status_line_shows() {
        let completion_keys = |keymap: &Keymap| {
            let mut hints = KeyHintState::default();
            hints.observe(event(' '), Mode::Normal, keymap);
            hints.observe(event('l'), Mode::Normal, keymap);
            let rows = hints.rows(keymap, Mode::Normal);
            let row = rows
                .iter()
                .find(|row| {
                    row.target == Some(BindingTarget::Editor(EditorCommand::TriggerCompletion))
                })
                .expect("the language namespace lists completion");
            super::key_hint_keys(row)
        };
        assert_eq!(
            completion_keys(default_keymap()),
            "Space l c, INS/REP Ctrl-x"
        );
        let config: crate::config::Config = serde_yaml::from_str(
            "key-tables: {text-insert: {display-name: TYPE}, text-replace: {display-name: OVER}}",
        )
        .unwrap();
        let compiled = crate::keymap::configured::compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        assert_eq!(
            completion_keys(&compiled.keymap),
            "Space l c, TYPE/OVER Ctrl-x"
        );
    }

    /// A prefix written `Ctrl-\\` and received as `Ctrl-4`, as terminals
    /// without the kitty keyboard protocol report it, shows its keys.
    #[test]
    fn a_ctrl_4_prefix_shows_the_rows_of_ctrl_backslash() {
        let config: crate::config::Config = serde_yaml::from_str(
            "key-tables: {modal: {bind: {Ctrl-4: null, 'Ctrl-\\': null, 'Ctrl-\\ x': select-all}}}",
        )
        .unwrap();
        let compiled = crate::keymap::configured::compile_configuration(&config, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let mut hints = KeyHintState::default();
        hints.observe(KeyStroke::ctrl('4'), Mode::Normal, &compiled.keymap);
        let rows = hints.rows(&compiled.keymap, Mode::Normal);
        assert!(
            rows.iter().any(
                |row| row.sequence == KeySequence::parse("Ctrl-\\ x").unwrap()
                    && row.description == "select-all"
            ),
            "{rows:?}"
        );
    }

    #[test]
    fn nested_space_namespaces_collapse_then_reveal_registry_leaves() {
        let mut hints = KeyHintState::default();
        hints.observe(event(' '), Mode::Normal, default_keymap());
        let root = hints.rows(default_keymap(), Mode::Normal);
        for (suffix, description) in [
            ('c', "Clipboard"),
            ('l', "Language (LSP)"),
            ('w', "Windows"),
            ('x', "Syntax (Tree-sitter)"),
        ] {
            assert!(root.iter().any(|row| {
                row.namespace
                    && row.target.is_none()
                    && row.sequence == KeySequence::from([Key::char(' '), Key::char(suffix)])
                    && row.description == description
            }));
        }
        assert!(!root.iter().any(|row| {
            row.target == Some(BindingTarget::Editor(EditorCommand::ExpandSyntaxSelection))
        }));

        hints.observe(event('l'), Mode::Normal, default_keymap());
        let language = hints.rows(default_keymap(), Mode::Normal);
        assert!(language.iter().any(|row| {
            row.namespace
                && row.sequence
                    == KeySequence::from([Key::char(' '), Key::char('l'), Key::char('g')])
        }));
        assert!(language.iter().any(|row| {
            row.target == Some(BindingTarget::Editor(EditorCommand::ShowDocumentation))
        }));
        let completion = language
            .iter()
            .find(|row| row.target == Some(BindingTarget::Editor(EditorCommand::TriggerCompletion)))
            .expect("the language namespace lists completion");
        assert_eq!(completion.alias, Some(KeySequence::from(Key::ctrl('x'))));
        assert_eq!(
            completion.alias_modes,
            Some(&[Mode::Insert, Mode::Replace][..])
        );

        hints.observe(event('g'), Mode::Normal, default_keymap());
        let navigation = hints.rows(default_keymap(), Mode::Normal);
        assert_eq!(navigation.len(), 5);
        assert!(
            navigation
                .iter()
                .all(|row| !row.namespace && row.target.is_some())
        );
    }

    #[test]
    fn language_namespace_keeps_manager_recovery_available() {
        let capabilities = AppCapabilitySnapshot {
            syntax: CommandAvailability::Available,
            lsp_manager: CommandAvailability::Available,
            lsp_document: CommandAvailability::Unavailable(
                "the active file is not attached".to_owned(),
            ),
            git_project: CommandAvailability::Unavailable("not a Git repository".to_owned()),
            git_refresh: CommandAvailability::Unavailable("not a Git repository".to_owned()),
            git_fetch_branch: CommandAvailability::Unavailable("not a Git repository".to_owned()),
            git_merge_active: CommandAvailability::Available,
            git_merge_continue: CommandAvailability::Available,
            git_conflict: CommandAvailability::Available,
            git_conflict_whole: CommandAvailability::Available,
            persistent_session: CommandAvailability::Available,
            session_controls: CommandAvailability::Available,
            workspace: CommandAvailability::Available,
            terminals: CommandAvailability::Available,
            contexts: crate::service_health::ContextSnapshot::default(),
        };
        let mut hints = KeyHintState::default();
        hints.observe(event(' '), Mode::Normal, default_keymap());
        let mut root = hints.rows(default_keymap(), Mode::Normal);
        for row in &mut root {
            row.apply_capabilities(&capabilities);
        }
        let language = root
            .iter()
            .find(|row| row.description == "Language (LSP)")
            .expect("the Space menu lists Language (LSP)");
        assert_eq!(
            language.unavailable_reason.as_deref(),
            Some("the active file is not attached")
        );

        hints.observe(event('l'), Mode::Normal, default_keymap());
        let mut children = hints.rows(default_keymap(), Mode::Normal);
        for row in &mut children {
            row.apply_capabilities(&capabilities);
        }
        let status = children
            .iter()
            .find(|row| row.target == Some(BindingTarget::Colon(ColonCommand::LspStatus)))
            .expect("the Language namespace lists LSP status");
        assert_eq!(status.unavailable_reason.as_deref(), None);
        let completion = children
            .iter()
            .find(|row| row.target == Some(BindingTarget::Editor(EditorCommand::TriggerCompletion)))
            .expect("the Language namespace lists completion");
        assert_eq!(
            completion.unavailable_reason.as_deref(),
            Some("the active file is not attached")
        );
    }

    /// `Space Space` is an exact binding with no namespace of its own, so its
    /// availability has to come from the command it targets. Unix standalone
    /// mode and a missing Windows catalog service grey it out like a missing
    /// language server greys `Space l`.
    #[test]
    fn the_session_manager_greys_out_in_standalone_mode() {
        let snapshot = |persistent_session: CommandAvailability| AppCapabilitySnapshot {
            syntax: CommandAvailability::Available,
            lsp_manager: CommandAvailability::Available,
            lsp_document: CommandAvailability::Available,
            git_project: CommandAvailability::Available,
            git_refresh: CommandAvailability::Available,
            git_fetch_branch: CommandAvailability::Available,
            git_merge_active: CommandAvailability::Available,
            git_merge_continue: CommandAvailability::Available,
            git_conflict: CommandAvailability::Available,
            git_conflict_whole: CommandAvailability::Available,
            session_controls: persistent_session.clone(),
            persistent_session,
            workspace: CommandAvailability::Available,
            terminals: CommandAvailability::Available,
            contexts: crate::service_health::ContextSnapshot::default(),
        };
        let manager_row = |capabilities: &AppCapabilitySnapshot| {
            let mut hints = KeyHintState::default();
            hints.observe(event(' '), Mode::Normal, default_keymap());
            let mut rows = hints.rows(default_keymap(), Mode::Normal);
            for row in &mut rows {
                row.apply_capabilities(capabilities);
            }
            rows.into_iter()
                .find(|row| row.target == Some(BindingTarget::Colon(ColonCommand::SessionList)))
                .expect("the Space menu lists the session manager")
        };

        assert_eq!(
            manager_row(&snapshot(CommandAvailability::Unavailable(
                crate::service_health::PERSISTENT_SESSION_STANDALONE_REASON.to_owned(),
            )))
            .unavailable_reason
            .as_deref(),
            Some(crate::service_health::PERSISTENT_SESSION_STANDALONE_REASON)
        );
        assert_eq!(
            manager_row(&snapshot(CommandAvailability::Available))
                .unavailable_reason
                .as_deref(),
            None
        );
    }

    #[test]
    fn namespace_rows_carry_the_aliases_their_bindings_advertise() {
        let rows_under = |key: char| {
            let mut hints = KeyHintState::default();
            hints.observe(event(' '), Mode::Normal, default_keymap());
            hints.observe(event(key), Mode::Normal, default_keymap());
            hints.rows(default_keymap(), Mode::Normal)
        };
        let alias_of = |rows: &[KeyHintRow], command: EditorCommand| {
            rows.iter()
                .find(|row| row.target == Some(BindingTarget::Editor(command)))
                .unwrap_or_else(|| panic!("the namespace lists {command:?}"))
                .alias
                .clone()
        };

        let selections = rows_under('s');
        for (command, key) in [
            (EditorCommand::AlignSelections, '&'),
            (EditorCommand::KeepPrimarySelection, ','),
        ] {
            assert_eq!(
                alias_of(&selections, command),
                Some(KeySequence::from(Key::char(key)))
            );
        }
        // A command reachable only through the namespace has nothing to name,
        // and a namespace row is not a command at all.
        assert_eq!(
            alias_of(&selections, EditorCommand::KeepMatchingSelections),
            None
        );
        assert!(
            selections
                .iter()
                .all(|row| !row.namespace || row.alias.is_none())
        );

        // A two-key alias is advertised the same way a one-key alias is.
        let project = rows_under('/');
        assert_eq!(
            alias_of(&project, EditorCommand::OpenFilePicker),
            Some(KeySequence::from([Key::char(' '), Key::char('f')]))
        );
        assert_eq!(alias_of(&project, EditorCommand::GlobalSearchRegex), None);
        assert_eq!(
            alias_of(&rows_under('p'), EditorCommand::ToggleWhitespace),
            None
        );
    }

    #[test]
    fn resolved_bindings_never_open_the_popup() {
        let mut hints = KeyHintState::default();

        // A single-key binding executes with no post factum trace.
        hints.observe(event('k'), Mode::Normal, default_keymap());
        assert!(!hints.is_visible());
        assert!(hints.rows(default_keymap(), Mode::Normal).is_empty());

        // An unbound key outside a menu stays silent too.
        hints.observe(event('~'), Mode::Normal, default_keymap());
        assert!(!hints.is_visible());
        assert!(hints.message().is_none());
    }

    #[test]
    fn completing_a_prefix_sequence_closes_the_popup() {
        let mut hints = KeyHintState::default();
        hints.observe(event(' '), Mode::Normal, default_keymap());
        assert!(hints.is_visible());

        hints.observe(event('e'), Mode::Normal, default_keymap());
        assert!(!hints.is_visible());
        assert!(hints.time_until_expiry(Instant::now()).is_none());
    }

    #[test]
    fn exact_and_prefix_waits_while_showing_both_choices() {
        const NORMAL: &[Mode] = &[Mode::Normal];
        let keymap = Keymap::new(vec![
            Binding::implemented(NORMAL, Key::char('g'), EditorCommand::MoveFileStart),
            Binding::implemented(
                NORMAL,
                [Key::char('g'), Key::char('e')],
                EditorCommand::MoveFileEnd,
            ),
        ])
        .unwrap();
        let mut hints = KeyHintState::default();

        hints.observe(event('g'), Mode::Normal, &keymap);

        assert!(hints.is_pending());
        let rows = hints.rows(&keymap, Mode::Normal);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|row| row.exact));
        assert!(rows.iter().any(|row| !row.exact));
        assert!(hints.time_until_expiry(Instant::now()).is_none());
    }

    #[test]
    fn dead_ends_inside_a_menu_report_and_expire() {
        let start = Instant::now();
        let timeout = Duration::from_millis(500);
        let mut hints = KeyHintState::with_timeout(timeout);

        hints.observe_at(event('g'), Mode::Normal, default_keymap(), start);
        hints.observe_at(event('~'), Mode::Normal, default_keymap(), start);
        assert_eq!(hints.message(), Some("No binding: g ~"));
        assert_eq!(hints.time_until_expiry(start), Some(timeout));
        assert!(!hints.expire_at(start + timeout - Duration::from_millis(1)));
        assert!(hints.expire_at(start + timeout));
        assert!(!hints.is_visible());
    }

    #[test]
    fn escape_backspace_and_non_modal_modes_are_deterministic() {
        let mut hints = KeyHintState::default();
        hints.push(Key::char('g'));
        hints.push(Key::char('e'));
        assert_eq!(
            hints.observe(
                KeyStroke::plain(KeyCode::Backspace),
                Mode::Normal,
                default_keymap(),
            ),
            HintEventResult::Forward
        );
        assert_eq!(hints.pending().to_string(), "g");

        hints.observe(
            KeyStroke::plain(KeyCode::Escape),
            Mode::Normal,
            default_keymap(),
        );
        assert!(!hints.is_visible());

        hints.observe(event('g'), Mode::Insert, default_keymap());
        assert!(!hints.is_visible());
    }

    #[test]
    fn configured_window_prefix_opens_insert_hints_from_canonical_input() {
        let section: serde_yaml::Value =
            serde_yaml::from_str("variables: {Window: Ctrl-Q}\n").unwrap();
        let compiled = crate::keymap::configured::compile(&section, default_keymap());
        assert!(compiled.errors.is_empty(), "{:?}", compiled.errors);
        let mut hints = KeyHintState::default();
        let result = hints.observe(
            KeyStroke::new(KeyCode::Char('Q'), Modifiers::CONTROL | Modifiers::SHIFT),
            Mode::Insert,
            &compiled.keymap,
        );
        assert_eq!(result, HintEventResult::Forward);
        assert_eq!(hints.pending().to_string(), "Ctrl-Q");
    }

    #[test]
    fn count_digits_forward_without_showing_an_invalid_binding() {
        let mut hints = KeyHintState::default();
        hints.observe(event('3'), Mode::Normal, default_keymap());
        hints.observe(event('0'), Mode::Normal, default_keymap());
        assert!(!hints.is_visible());

        hints.observe(event(' '), Mode::Normal, default_keymap());
        assert!(hints.is_pending());
        assert!(hints.message().is_none());
    }

    #[test]
    fn unavailable_rows_preserve_registry_status() {
        const NORMAL: &[Mode] = &[Mode::Normal];
        let unavailable = Binding {
            binding_mode: None,
            program: crate::keymap::program::Program::single(BindingTarget::Editor(
                EditorCommand::SelectLine,
            )),
            macro_binding: None,
            configured_actions: false,
            retained_default: false,
            retained_modes: None,
            source_paths: Vec::new(),
            from_preset: false,
            from_preset_file: false,
            modes: NORMAL,
            scope: BindingScope::Global,
            sequence: [Key::char('x'), Key::char('y')].into(),
            target: BindingTarget::Editor(EditorCommand::SelectLine),
            description: "Unavailable action".into(),
            availability: BindingAvailability::Planned("requires a parser"),
            role: BindingRole::Primary,
            alias: None,
            alias_modes: None,
            authored: None,
            alias_authored: None,
            when: None,
        };
        let keymap = Keymap::new(vec![unavailable]).unwrap();
        let mut hints = KeyHintState::default();
        hints.observe(event('x'), Mode::Normal, &keymap);

        let rows = hints.rows(&keymap, Mode::Normal);
        assert!(matches!(
            rows[0].availability,
            BindingAvailability::Planned("requires a parser")
        ));
    }

    #[test]
    fn alt_j_and_k_do_not_scroll_or_hold_a_pending_sequence() {
        for character in ['j', 'k'] {
            let mut hints = KeyHintState::default();
            hints.observe(event(' '), Mode::Normal, default_keymap());

            assert_eq!(
                hints.observe(
                    KeyStroke::new(KeyCode::Char(character), Modifiers::ALT),
                    Mode::Normal,
                    default_keymap(),
                ),
                HintEventResult::Forward
            );
            assert_eq!(hints.scroll_offset(), 0);
            assert!(!hints.is_pending());
        }
    }

    #[test]
    fn control_n_and_p_scroll_a_terminal_insert_prefix() {
        let mut hints = KeyHintState::default();
        hints.observe_in(
            KeyStroke::ctrl('w'),
            Mode::Insert,
            BindingScope::Terminal,
            default_keymap(),
        );

        assert_eq!(
            hints.observe_in(
                KeyStroke::ctrl('n'),
                Mode::Insert,
                BindingScope::Terminal,
                default_keymap(),
            ),
            HintEventResult::Consumed
        );
        assert_eq!(hints.scroll_offset(), 1);
        assert_eq!(hints.pending().to_string(), "Ctrl-w");
        assert_eq!(
            hints.observe_in(
                KeyStroke::ctrl('p'),
                Mode::Insert,
                BindingScope::Terminal,
                default_keymap(),
            ),
            HintEventResult::Consumed
        );
        assert_eq!(hints.scroll_offset(), 0);
        assert_eq!(hints.pending().to_string(), "Ctrl-w");
    }

    #[test]
    fn arrows_scroll_only_when_the_pending_sequence_does_not_claim_them() {
        let mut hints = KeyHintState::default();
        hints.observe(event(' '), Mode::Normal, default_keymap());
        hints.observe(event('g'), Mode::Normal, default_keymap());

        assert_eq!(
            hints.observe(
                KeyStroke::plain(KeyCode::Down),
                Mode::Normal,
                default_keymap(),
            ),
            HintEventResult::Consumed
        );
        assert_eq!(hints.scroll_offset(), 1);
        assert_eq!(hints.pending().to_string(), "Space g");
        assert_eq!(
            hints.observe(
                KeyStroke::plain(KeyCode::Up),
                Mode::Normal,
                default_keymap(),
            ),
            HintEventResult::Consumed
        );
        assert_eq!(hints.scroll_offset(), 0);

        let mut bound = KeyHintState::default();
        bound.observe(event('z'), Mode::Normal, default_keymap());
        assert_eq!(
            bound.observe(
                KeyStroke::plain(KeyCode::Down),
                Mode::Normal,
                default_keymap(),
            ),
            HintEventResult::Forward
        );
        assert_eq!(bound.scroll_offset(), 0);
        assert!(!bound.is_pending());
    }

    #[test]
    fn directory_scope_reports_the_contextual_command() {
        const NORMAL: &[Mode] = &[Mode::Normal];
        let keymap = Keymap::new(vec![
            Binding::implemented(
                NORMAL,
                [Key::char(' '), Key::char('e')],
                EditorCommand::OpenExplorer,
            ),
            Binding::implemented_in(
                NORMAL,
                BindingScope::Directory,
                [Key::char(' '), Key::char('o')],
                EditorCommand::OpenDirectoryEntry,
            ),
        ])
        .unwrap();
        let mut hints = KeyHintState::default();
        hints.observe_in(event(' '), Mode::Normal, BindingScope::Directory, &keymap);

        let rows = hints.rows_in(&keymap, Mode::Normal, BindingScope::Directory);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(
            |row| row.target == Some(BindingTarget::Editor(EditorCommand::OpenDirectoryEntry))
        ));
        assert_eq!(
            hints
                .rows_in(&keymap, Mode::Normal, BindingScope::Global)
                .len(),
            1
        );
    }

    /// The default keymap plus plugin bindings, each spelled as configured
    /// and described the way the runtime registry describes plugin commands.
    fn with_plugin_bindings(bindings: &[(&str, &str)]) -> Keymap {
        const MODES: &[Mode] = &[Mode::Normal, Mode::Select];
        default_keymap()
            .with_plugin_bindings(
                bindings
                    .iter()
                    .zip(1..)
                    .map(|((keys, description), id)| {
                        let mut binding = Binding::implemented(
                            MODES,
                            KeySequence::parse(keys).unwrap(),
                            BindingTarget::Plugin(id),
                        );
                        binding.description = (*description).to_owned().into();
                        binding
                    })
                    .collect(),
            )
            .unwrap()
    }

    fn rows_after(keymap: &Keymap, keys: &str) -> Vec<KeyHintRow> {
        let mut hints = KeyHintState::default();
        for key in KeySequence::parse(keys).unwrap().as_slice() {
            hints.observe(*key, Mode::Normal, keymap);
        }
        hints.rows(keymap, Mode::Normal)
    }

    /// The popup offers what help lists: nothing a view refuses, and no group
    /// in which nothing works.
    #[test]
    fn hint_rows_leave_out_what_the_view_refuses() {
        use crate::keymap::admission::admits;
        let keymap = default_keymap();
        let rows_in = |keys: &str, scope: BindingScope| {
            let mut hints = KeyHintState::default();
            for key in KeySequence::parse(keys).unwrap().as_slice() {
                hints.observe_in(*key, Mode::Normal, scope, keymap);
            }
            hints.rows_in(keymap, Mode::Normal, scope)
        };
        for (keys, scope) in [
            ("Space", BindingScope::Media),
            ("Space", BindingScope::DirectoryTree),
            ("Space", BindingScope::Terminal),
            ("g", BindingScope::Media),
            ("z", BindingScope::Media),
        ] {
            let rows = rows_in(keys, scope);
            assert!(!rows.is_empty(), "{keys} in {scope:?}");
            for row in &rows {
                if let Some(target) = row.target {
                    assert!(
                        admits(scope, target),
                        "{keys} in {scope:?} offers {target:?}"
                    );
                }
            }
        }
        // The match group is selection and text objects, all refused on media.
        assert!(rows_in("m", BindingScope::Media).is_empty());
        assert!(!rows_in("m", BindingScope::Global).is_empty());
        // Space offers the finder in a text view but not from the focused tree,
        // which swallows it.
        let finder = |scope| {
            rows_in("Space", scope)
                .iter()
                .any(|row| row.target == Some(BindingTarget::Editor(EditorCommand::OpenFilePicker)))
        };
        assert!(finder(BindingScope::Global));
        assert!(!finder(BindingScope::DirectoryTree));
    }

    #[test]
    fn plugin_bindings_under_an_undeclared_prefix_fold_into_one_namespace_row() {
        let keymap = with_plugin_bindings(&[
            ("Space = =", "::time — Open time tracker"),
            ("Space = a", "::time-add — Add a task"),
            ("Space = d", "::time-delete"),
            ("Space = n", "::time-note — Add or edit this task’s note"),
            ("Space = p", "::time-pause — Pause the running timer"),
        ]);
        let root = rows_after(&keymap, "Space");
        let prefix = KeySequence::parse("Space =").unwrap();
        let folded = root
            .iter()
            .filter(|row| row.sequence.starts_with(&prefix))
            .collect::<Vec<_>>();
        assert_eq!(folded.len(), 1, "{folded:?}");
        assert!(folded[0].namespace && folded[0].target.is_none());
        assert_eq!(folded[0].sequence, prefix);
        assert_eq!(key_hint_description(folded[0]), "::time commands ›");
        // Declared namespaces are untouched beside the folded one.
        assert!(
            root.iter()
                .any(|row| row.namespace && row.description == "Buffers")
        );

        let inside = rows_after(&keymap, "Space =");
        assert_eq!(inside.len(), 5);
        assert!(
            inside
                .iter()
                .all(|row| !row.namespace && matches!(row.target, Some(BindingTarget::Plugin(_))))
        );
    }

    #[test]
    fn undeclared_prefixes_fold_only_groups_and_name_them_by_what_they_share() {
        let keymap = with_plugin_bindings(&[
            ("Space ; a", ":plugin.notes.append — Append"),
            ("Space ; b", ":plugin.notes.browse — Browse"),
            ("Space ' x", "::alpha — First"),
            ("Space ' y", "::beta — Second"),
            ("Space - z", "::lonely — Only one"),
            ("Space , a", "::task-add"),
            ("Space , l", "::tasking-list"),
        ]);
        let root = rows_after(&keymap, "Space");
        let row = |keys: &str| {
            let sequence = KeySequence::parse(keys).unwrap();
            root.iter()
                .find(|row| row.sequence == sequence)
                .unwrap_or_else(|| panic!("no row for {keys}: {root:?}"))
        };
        assert_eq!(row("Space ;").description, ":plugin.notes commands");
        assert_eq!(row("Space '").description, "2 commands");
        // `task` is not a stem of `tasking`; the shared text stops at a separator.
        assert_eq!(row("Space ,").description, "2 commands");
        // A single binding would only be hidden by folding.
        let lonely = row("Space - z");
        assert!(!lonely.namespace);
        assert!(
            !root
                .iter()
                .any(|row| row.sequence == KeySequence::parse("Space -").unwrap())
        );
    }

    #[test]
    fn built_in_keymaps_declare_every_namespace_their_hints_show() {
        for keymap in [default_keymap(), &*crate::keymap::keymap_for(true)] {
            for binding in keymap.bindings() {
                let keys = binding.sequence.as_slice();
                for mode in binding.modes {
                    for length in 1..keys.len() {
                        let mut hints = KeyHintState::default();
                        for key in &keys[..length] {
                            hints.push(*key);
                        }
                        for row in hints.rows_in(keymap, *mode, binding.scope) {
                            if !row.namespace || row.grouped_keys.is_some() {
                                continue;
                            }
                            assert!(
                                keymap
                                    .namespaces_for_scope(*mode, binding.scope)
                                    .any(|namespace| namespace.sequence == row.sequence),
                                "{mode:?} {} folds undeclared prefix {} as {:?}",
                                binding.sequence,
                                row.sequence,
                                row.description
                            );
                        }
                    }
                }
            }
        }
    }
}
