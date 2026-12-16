// SPDX-License-Identifier: MPL-2.0

use super::{App, prompt_backspace, prompt_delete, prompt_insert, prompt_left, prompt_right};
use crate::{
    input::{InputEvent, KeyCode, Modifiers},
    plugin::{
        application::CapturedContext,
        interaction::{
            Field, FieldValidation, Kind, MAX_VALUE_BYTES, Submission, ValidationStatus, Value,
            ValueError,
        },
    },
};

pub(crate) struct Surface {
    pub owner: usize,
    pub handle: String,
    pub context: CapturedContext,
    pub title: String,
    pub fields: Vec<Field>,
    pub values: Vec<Value>,
    pub selected: usize,
    pub completion_selected: usize,
    pub cursor: usize,
    pub error: Option<InputError>,
    pub picker: Option<crate::picker::ListPicker>,
    pub confirmation: bool,
    pub validation: ValidationState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputError {
    Insertion(ValueError),
    Submission(ValueError),
}

impl InputError {
    pub fn feedback(self) -> String {
        let (Self::Insertion(reason) | Self::Submission(reason)) = self;
        let message = match reason {
            ValueError::ControlCharacter => "Control characters are not allowed".into(),
            ValueError::TooManyBytes => {
                format!("This field allows at most {MAX_VALUE_BYTES} bytes")
            }
            ValueError::TooManyCharacters { maximum } => {
                format!("This field allows at most {maximum} characters")
            }
            ValueError::Required => "This field is required".into(),
            ValueError::TooShort { minimum } => {
                format!("This field requires at least {minimum} characters")
            }
            ValueError::InvalidChoice => "Choose one of the listed values".into(),
            ValueError::WrongType => "This field has an invalid value type".into(),
        };
        if matches!(self, Self::Insertion(_)) {
            format!("{message}; nothing was inserted")
        } else {
            message
        }
    }
}

#[derive(Clone)]
pub(crate) struct ValidationIntent {
    pub owner: usize,
    pub surface: String,
    pub revision: String,
    pub fields: Vec<String>,
    pub values: std::collections::BTreeMap<String, Value>,
    pub foreground: u64,
    pub native_handoff_allowed: bool,
}

#[derive(Default)]
pub(crate) struct ValidationState {
    revision: u64,
    queued: Option<ValidationIntent>,
    in_flight: Option<(String, u64, bool)>,
    submit: Option<(u64, u64, bool)>,
    results: Vec<FieldValidation>,
    unavailable: bool,
}

impl Surface {
    pub fn validation_feedback(&self, accept: &str, cancel: &str) -> Option<String> {
        if self.validation.unavailable {
            return Some(format!(
                "Validation unavailable; press {accept} to retry or {cancel} to cancel"
            ));
        }
        if self.validation.queued.is_some()
            || self
                .validation
                .in_flight
                .as_ref()
                .is_some_and(|(revision, _, _)| {
                    revision == &format!("i:{}", self.validation.revision)
                })
        {
            return Some("Checking fields…".into());
        }
        self.validation
            .results
            .iter()
            .find(|result| result.status != ValidationStatus::Valid)
            .and_then(|result| self.fields.iter().find(|field| field.id == result.field))
            .map(|field| {
                format!(
                    "{}: {}",
                    field.label,
                    field.validation_message.as_deref().map_or_else(
                        || format!("Value was not accepted; press {accept} to retry"),
                        str::to_owned
                    )
                )
            })
    }

    pub fn display(&self, index: usize) -> String {
        match &self.values[index] {
            Value::Text(value) if self.fields[index].kind == Kind::Secret => {
                "•".repeat(value.chars().count())
            }
            Value::Text(value) => value.clone(),
            Value::Boolean(value) => value.to_string(),
        }
    }
}
impl App {
    pub(super) fn plugin_path_hints(&self) -> Vec<super::PathHint> {
        let Some(surface) = &self.plugins.input else {
            return Vec::new();
        };
        let field = &surface.fields[surface.selected];
        let Value::Text(value) = &surface.values[surface.selected] else {
            return Vec::new();
        };
        if field.completion.is_none() || surface.cursor != value.chars().count() {
            return Vec::new();
        }
        self.literal_path_hints(value)
            .into_iter()
            .filter(|hint| {
                hint.value != *value && field.validate_text_insertion("", &hint.value).is_ok()
            })
            .collect()
    }

    /// Opens a plugin input surface. It is a new control instance, so no
    /// prefix typed at an earlier control applies to it.
    pub(crate) fn open_plugin_input(&mut self, surface: Surface) {
        self.note_control_opened();
        self.plugins.input = Some(surface);
    }

    /// Whether nothing is typed where the plugin surface takes text, for the
    /// `input-empty` condition: the picker's filter, or the selected text
    /// field. A confirmation, or a boolean or choice field, takes no text,
    /// so nothing is typed there.
    pub(super) fn plugin_input_empty(&self) -> bool {
        let Some(surface) = self.plugins.input.as_ref() else {
            return true;
        };
        if surface.confirmation {
            return true;
        }
        if let Some(picker) = &surface.picker {
            return picker.filter.is_empty();
        }
        match (
            &surface.fields[surface.selected].kind,
            &surface.values[surface.selected],
        ) {
            (Kind::Boolean | Kind::Choice, _) | (_, Value::Boolean(_)) => true,
            (_, Value::Text(value)) => value.is_empty(),
        }
    }

    pub fn plugin_input_active(&self) -> bool {
        self.plugins.input.is_some()
    }
    pub(crate) fn cancel_plugin_input(&mut self, owner: usize, handle: Option<&str>) {
        if self
            .plugins
            .input
            .as_ref()
            .is_some_and(|s| s.owner == owner && handle.is_none_or(|h| h == s.handle))
        {
            self.finish_plugin_input(false);
        }
    }
    fn finish_plugin_input(&mut self, accepted: bool) {
        let Some(surface) = self.plugins.input.take() else {
            return;
        };
        let validated_native_handoff =
            surface
                .validation
                .submit
                .is_some_and(|(revision, foreground, allowed)| {
                    revision == surface.validation.revision
                        && foreground == self.plugins.foreground_generation
                        && allowed
                });
        let mut context = surface.context;
        context.foreground_allowed = accepted;
        context.native_handoff_allowed =
            accepted && (!cfg!(windows) || self.plugin_physical_input || validated_native_handoff);
        context.foreground = self.plugins.foreground_generation;
        context.action = self.active_action_id;
        let sensitive = accepted
            && surface
                .fields
                .iter()
                .any(|field| field.kind == Kind::Secret);
        let values = if accepted {
            surface
                .fields
                .into_iter()
                .zip(surface.values)
                .map(|(f, v)| (f.id, v))
                .collect()
        } else {
            Default::default()
        };
        self.plugins.input_finished.push((
            surface.owner,
            context,
            Submission {
                surface: surface.handle,
                accepted,
                sensitive,
                values,
            },
        ));
        self.plugins.presentation_dirty = true;
    }
    pub(crate) fn sync_plugin_input(&mut self) {
        if self
            .plugins
            .input
            .as_ref()
            .and_then(|surface| surface.validation.submit)
            .is_some_and(|(_, foreground, _)| foreground != self.plugins.foreground_generation)
        {
            self.cancel_plugin_validation_intent();
        }
        if let Some(surface) = &self.plugins.input
            && (self.has_native_input_overlay()
                || self.mode == super::Mode::Command
                || !self.plugins.frontend_attached
                || self.plugins.attachment_generation != surface.context.attachment
                || self.active_pane != surface.context.pane
                || self.active().buffer != surface.context.buffer
                || self.active().terminal != surface.context.terminal
                || self.host_buffer_is_closed(surface.context.buffer))
        {
            self.finish_plugin_input(false);
        }
    }
    pub(super) fn plugin_input_ui_owner(&self) -> Option<crate::keymap::ui::Owner> {
        use crate::keymap::ui::Owner;
        let surface = self.plugins.input.as_ref()?;
        Some(if surface.confirmation {
            Owner::PluginConfirmation
        } else if surface.picker.is_some() {
            Owner::PluginPicker
        } else if matches!(
            surface.fields[surface.selected].kind,
            Kind::Boolean | Kind::Choice
        ) {
            Owner::PluginChoice
        } else {
            Owner::PluginForm
        })
    }

    pub(super) fn plugin_input_route(
        &self,
        key: crate::input::KeyStroke,
        hints: bool,
        partial: bool,
    ) -> Option<(crate::keymap::ui::Owner, crate::keymap::ui::Action)> {
        use crate::keymap::ui::{Action, Owner};
        let owner = self.plugin_input_ui_owner()?;
        if owner == Owner::PluginForm
            && hints
            && let Some(action) = self.control_lookup(Owner::PluginPathCompletion, key)
            && (action != Action::AcceptOrContinue || partial)
        {
            return Some((Owner::PluginPathCompletion, action));
        }
        self.control_lookup(owner, key)
            .map(|action| (owner, action))
    }

    pub(super) fn plugin_effective_input_route(
        &self,
        key: crate::input::KeyStroke,
    ) -> Option<(crate::keymap::ui::Owner, crate::keymap::ui::Action)> {
        let (hints, partial) = self.plugin_hint_state();
        self.plugin_input_route(key, !hints.is_empty(), partial)
    }

    /// The path completions the form shows now, and whether Enter would
    /// complete a prefix of one rather than submit: what layers path
    /// completion over the form for the next key. Read once per key
    /// (`handle_plugin_frontend_input`), since it reads the filesystem.
    pub(super) fn plugin_hint_state(&self) -> (Vec<super::PathHint>, bool) {
        let hints = self.plugin_path_hints();
        let partial = !hints.is_empty()
            && self.plugins.input.as_ref().is_some_and(|surface| {
                matches!(&surface.values[surface.selected], Value::Text(value)
                    if self.plugin_enter_accepts_path_hint(value))
            });
        (hints, partial)
    }

    pub(super) fn plugin_input_requires_presented_approval(
        &self,
        key: crate::input::KeyStroke,
    ) -> bool {
        use crate::keymap::ui::{Action, Owner};
        // Filesystem completion can disappear between host admission and input
        // dispatch. A masked submission key still requires a presented frame.
        self.plugin_input_ui_owner()
            .is_some_and(|owner| self.control_action(owner, key) == Some(Action::Accept))
            || self
                .plugin_effective_input_route(key)
                .is_some_and(|(owner, action)| {
                    owner == Owner::PluginPathCompletion && action == Action::AcceptOrContinue
                })
    }

    pub(super) fn plugin_input_key_label(
        &self,
        owner: crate::keymap::ui::Owner,
        action: crate::keymap::ui::Action,
        hints: bool,
        partial: bool,
    ) -> String {
        use crate::keymap::ui::{Action, Owner};
        // While path hints show, plain Tab, Up and Down belong to the hints.
        // Shift-Down still reaches the form's `next` through `Any-Down` and
        // is delivered by terminals and the desktop window alike, where
        // Ctrl-Down is taken by macOS and Alt-Tab by window managers.
        let preferred = (hints && owner == Owner::PluginForm && action == Action::Next).then_some(
            crate::input::KeyStroke::new(KeyCode::Down, Modifiers::SHIFT),
        );
        self.keymap
            .ui()
            .reachable_label(owner, action, preferred, |key| {
                self.plugin_input_route(key, hints, partial) == Some((owner, action))
            })
    }

    /// Reads one input at the plugin surface as a single key, with the
    /// path completions the caller read for it (`plugin_hint_state`).
    pub(super) fn handle_plugin_input(
        &mut self,
        input: InputEvent,
        fresh: bool,
        hints: Vec<super::PathHint>,
        enter_accepts_hint: bool,
    ) {
        self.cancel_plugin_validation_intent();
        use crate::keymap::ui::{Action, Owner};
        let route = match &input {
            InputEvent::Key(key) => {
                self.plugin_input_route(*key, !hints.is_empty(), enter_accepts_hint)
            }
            _ => None,
        };
        let action = route.map(|(_, action)| action);
        let submission = route.is_some_and(|(owner, action)| {
            owner != Owner::PluginPathCompletion && action == Action::Accept
        });
        // Resolve the filesystem-dependent completion layer once, then apply
        // freshness to that same route before any submission or validation.
        if !fresh && (submission || action == Some(Action::AcceptOrContinue)) {
            if let Some(surface) = self.plugins.input.as_mut() {
                surface.context.foreground = self.plugins.foreground_generation;
            }
            return;
        }
        self.plugin_physical_input = fresh && submission;
        self.plugin_act(route, Some(input), &hints);
    }

    /// Runs one action of the plugin control reading keys, as a step of a
    /// binding of several keys or steps (`control_input`). The route is
    /// evaluated again for each step: the owner is the one reading keys
    /// now, which the router has checked is the one the binding was typed
    /// at. A step brings no key, so it types nothing, and it never reaches
    /// path completion, which reads single keys only.
    pub(super) fn plugin_step(&mut self, action: crate::keymap::ui::Action) {
        let Some(owner) = self.plugin_input_ui_owner() else {
            return;
        };
        self.plugin_act(Some((owner, action)), None, &[]);
    }

    /// Applies `route` to the open plugin surface, and types `input`'s text
    /// where no action applies. Whether this approves with physical
    /// authority was decided from the key before (`plugin_physical_input`).
    fn plugin_act(
        &mut self,
        route: Option<(crate::keymap::ui::Owner, crate::keymap::ui::Action)>,
        input: Option<InputEvent>,
        hints: &[super::PathHint],
    ) {
        use crate::keymap::ui::{Action, Owner};
        let action = route.map(|(_, action)| action);
        let foreground = self.plugins.foreground_generation;
        let Some(surface) = self.plugins.input.as_mut() else {
            return;
        };
        if surface.confirmation {
            match action {
                Some(Action::Accept) => {
                    surface.values[0] = Value::Boolean(true);
                    self.finish_plugin_input(true);
                }
                Some(Action::Cancel) => self.finish_plugin_input(false),
                _ => {}
            }
            return;
        }
        if let Some(picker) = &mut surface.picker {
            match input {
                _ if action == Some(Action::Cancel) => self.finish_plugin_input(false),
                _ if action == Some(Action::Accept) => {
                    if let Some(item) = picker.selected_item() {
                        surface.values[0] = Value::Text(item.label.clone());
                        self.finish_plugin_input(true);
                    }
                }
                _ if matches!(action, Some(Action::Next | Action::Previous)) => {
                    let n = picker.visible_indices().len();
                    picker.selected = if action == Some(Action::Previous) {
                        picker.selected.saturating_sub(1)
                    } else {
                        (picker.selected + 1).min(n.saturating_sub(1))
                    };
                }
                _ if action == Some(Action::Backspace) => {
                    picker.filter.pop();
                    picker.selected = 0;
                }
                input => {
                    let text = match input {
                        Some(InputEvent::Text(text)) => text,
                        Some(InputEvent::Key(key))
                            if key.modifiers.is_empty() || key.modifiers == Modifiers::SHIFT =>
                        {
                            match key.code {
                                KeyCode::Char(c) => c.to_string(),
                                _ => String::new(),
                            }
                        }
                        _ => String::new(),
                    };
                    if !text.is_empty()
                        && picker.filter.len() + text.len() <= 4096
                        && !text.chars().any(char::is_control)
                    {
                        picker.filter.push_str(&text);
                        picker.selected = 0;
                    }
                }
            }
            self.plugins.presentation_dirty = true;
            return;
        }
        let i = surface.selected;
        let before = surface.values[i].clone();
        match input {
            _ if route.is_some_and(|(owner, _)| owner == Owner::PluginPathCompletion) => {
                let selected = surface.completion_selected.min(hints.len() - 1);
                if matches!(action, Some(Action::Accept | Action::AcceptOrContinue)) {
                    let value = hints[selected].value.clone();
                    surface.cursor = value.chars().count();
                    surface.values[i] = Value::Text(value);
                    surface.error = None;
                } else {
                    surface.completion_selected = (selected
                        + if action == Some(Action::Previous) {
                            hints.len() - 1
                        } else {
                            1
                        })
                        % hints.len();
                }
            }
            _ if action == Some(Action::Cancel) => self.finish_plugin_input(false),
            _ if action == Some(Action::Accept) => {
                surface.error = None;
                if let Some((index, reason)) = surface
                    .fields
                    .iter()
                    .zip(&surface.values)
                    .enumerate()
                    .find_map(|(index, (f, v))| {
                        f.validate_value(v).err().map(|reason| (index, reason))
                    })
                {
                    surface.selected = index;
                    surface.error = Some(InputError::Submission(reason));
                    surface.cursor = match &surface.values[index] {
                        Value::Text(v) => v.chars().count(),
                        _ => 0,
                    };
                } else if surface.fields.iter().any(|field| field.validate) {
                    let native_handoff_allowed = !cfg!(windows) || self.plugin_physical_input;
                    surface.validation.results.clear();
                    surface.validation.unavailable = false;
                    surface.validation.submit = Some((
                        surface.validation.revision,
                        foreground,
                        native_handoff_allowed,
                    ));
                    surface.validation.queued = Some(ValidationIntent {
                        owner: surface.owner,
                        surface: surface.handle.clone(),
                        revision: format!("i:{}", surface.validation.revision),
                        fields: surface
                            .fields
                            .iter()
                            .filter(|field| field.validate)
                            .map(|field| field.id.clone())
                            .collect(),
                        values: surface
                            .fields
                            .iter()
                            .zip(&surface.values)
                            .filter(|(field, _)| field.kind != Kind::Secret || field.validate)
                            .map(|(field, value)| (field.id.clone(), value.clone()))
                            .collect(),
                        foreground,
                        native_handoff_allowed,
                    });
                } else {
                    self.finish_plugin_input(true);
                }
            }
            _ if matches!(action, Some(Action::Next | Action::Previous)) => {
                let back = action == Some(Action::Previous);
                surface.selected =
                    (i + if back { surface.fields.len() - 1 } else { 1 }) % surface.fields.len();
                surface.completion_selected = 0;
                surface.cursor = match &surface.values[surface.selected] {
                    Value::Text(v) => v.chars().count(),
                    _ => 0,
                };
                surface.error = None;
            }
            input => {
                let field = &surface.fields[i];
                if matches!(field.kind, Kind::Boolean | Kind::Choice) {
                    if matches!(
                        action,
                        Some(Action::MoveLeft | Action::MoveRight | Action::ToggleSelection)
                    ) {
                        match &mut surface.values[i] {
                            Value::Boolean(v) => *v = !*v,
                            Value::Text(v) => {
                                let current =
                                    field.choices.iter().position(|c| c == v).unwrap_or(0);
                                let step = if action == Some(Action::MoveLeft) {
                                    field.choices.len() - 1
                                } else {
                                    1
                                };
                                *v = field.choices[(current + step) % field.choices.len()].clone();
                            }
                        }
                    }
                } else if let Value::Text(value) = &mut surface.values[i] {
                    // A key's action is applied first; only a key without
                    // one, or pasted text, types. Text input has no action.
                    let text = match action {
                        Some(Action::Backspace) => {
                            prompt_backspace(value, &mut surface.cursor);
                            None
                        }
                        Some(Action::Delete) => {
                            prompt_delete(value, surface.cursor);
                            None
                        }
                        Some(Action::MoveLeft) => {
                            surface.cursor = prompt_left(value, surface.cursor);
                            None
                        }
                        Some(Action::MoveRight) => {
                            surface.cursor = prompt_right(value, surface.cursor);
                            None
                        }
                        Some(Action::MoveStart) => {
                            surface.cursor = 0;
                            None
                        }
                        Some(Action::MoveEnd) => {
                            surface.cursor = value.chars().count();
                            None
                        }
                        _ => match input {
                            Some(InputEvent::Text(text)) => Some(text),
                            Some(InputEvent::Key(key)) => match key.code {
                                KeyCode::Char(c)
                                    if key.modifiers.is_empty()
                                        || key.modifiers == Modifiers::SHIFT =>
                                {
                                    Some(c.to_string())
                                }
                                _ => None,
                            },
                            _ => None,
                        },
                    };
                    if let Some(text) = text {
                        match field.validate_text_insertion(value, &text) {
                            Ok(()) => {
                                for c in text.chars() {
                                    prompt_insert(value, surface.cursor, c);
                                    surface.cursor += 1;
                                }
                                surface.error = None;
                            }
                            Err(reason) => {
                                surface.error = Some(InputError::Insertion(reason));
                            }
                        }
                    }
                }
            }
        }
        if let Some(surface) = &mut self.plugins.input
            && surface.values[i] != before
        {
            surface.error = None;
            surface.completion_selected = 0;
            surface.validation.revision += 1;
            surface.validation.results.clear();
            surface.validation.unavailable = false;
        }
        self.plugins.presentation_dirty = true;
    }
}

impl App {
    pub(crate) fn cancel_plugin_validation_intent(&mut self) {
        if let Some(surface) = &mut self.plugins.input {
            if surface.validation.queued.take().is_some() {
                self.plugins.presentation_dirty = true;
            }
            surface.validation.submit = None;
        }
    }

    pub(crate) fn plugin_validation_current(
        &self,
        owner: usize,
        handle: &str,
        revision: &str,
    ) -> bool {
        self.plugins.input.as_ref().is_some_and(|surface| {
            surface.owner == owner
                && surface.handle == handle
                && revision == format!("i:{}", surface.validation.revision)
        })
    }

    pub(crate) fn peek_plugin_validation(&self) -> Option<ValidationIntent> {
        let surface = self.plugins.input.as_ref()?;
        if surface.validation.in_flight.is_some() {
            return None;
        }
        surface
            .validation
            .queued
            .as_ref()
            .filter(|intent| intent.foreground == self.plugins.foreground_generation)
            .cloned()
    }

    pub(crate) fn plugin_validation_pending(&mut self, intent: &ValidationIntent) -> bool {
        self.sync_plugin_input();
        let Some(surface) = &mut self.plugins.input else {
            return false;
        };
        if surface.owner != intent.owner
            || surface.handle != intent.surface
            || surface.validation.in_flight.is_some()
            || intent.foreground != self.plugins.foreground_generation
            || !surface.validation.queued.as_ref().is_some_and(|queued| {
                queued.revision == intent.revision
                    && queued.foreground == intent.foreground
                    && queued.native_handoff_allowed == intent.native_handoff_allowed
            })
        {
            return false;
        }
        surface.validation.queued = None;
        surface.validation.unavailable = false;
        surface.validation.results.clear();
        surface.validation.in_flight = Some((
            intent.revision.clone(),
            intent.foreground,
            intent.native_handoff_allowed,
        ));
        self.plugins.presentation_dirty = true;
        true
    }

    pub(crate) fn apply_plugin_validation(
        &mut self,
        owner: usize,
        handle: &str,
        revision: &str,
        foreground: u64,
        fields: &[FieldValidation],
    ) -> bool {
        self.sync_plugin_input();
        let Some(surface) = &mut self.plugins.input else {
            return false;
        };
        let Some((pending_revision, pending_foreground, native_handoff_allowed)) =
            surface.validation.in_flight.as_ref()
        else {
            return false;
        };
        if surface.owner != owner
            || surface.handle != handle
            || pending_revision != revision
            || *pending_foreground != foreground
        {
            return false;
        }
        let native_handoff_allowed = *native_handoff_allowed;
        surface.validation.in_flight = None;
        if revision != format!("i:{}", surface.validation.revision) {
            self.plugins.presentation_dirty = true;
            return true;
        }
        let expected = surface
            .fields
            .iter()
            .filter(|field| field.validate)
            .map(|field| field.id.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let received = fields
            .iter()
            .map(|field| field.field.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        if expected != received || received.len() != fields.len() {
            surface.validation.unavailable = true;
            if surface.validation.submit
                == Some((
                    surface.validation.revision,
                    foreground,
                    native_handoff_allowed,
                ))
            {
                surface.validation.submit = None;
            }
            self.plugins.presentation_dirty = true;
            return true;
        }
        surface.validation.results = fields.to_vec();
        surface.validation.unavailable = fields
            .iter()
            .any(|field| field.status == ValidationStatus::Unavailable);
        let valid = fields
            .iter()
            .all(|field| field.status == ValidationStatus::Valid);
        let current_intent = surface.validation.submit
            == Some((
                surface.validation.revision,
                foreground,
                native_handoff_allowed,
            ))
            && self.plugins.foreground_generation == foreground;
        if current_intent
            && let Some(invalid) = fields
                .iter()
                .find(|field| field.status != ValidationStatus::Valid)
            && let Some(index) = surface
                .fields
                .iter()
                .position(|field| field.id == invalid.field)
        {
            surface.selected = index;
            surface.cursor = match &surface.values[index] {
                Value::Text(value) => value.chars().count(),
                Value::Boolean(_) => 0,
            };
        }
        let submit = valid
            && surface.validation.submit
                == Some((
                    surface.validation.revision,
                    foreground,
                    native_handoff_allowed,
                ))
            && self.plugins.foreground_generation == foreground;
        if submit {
            self.finish_plugin_input(true);
        } else if surface.validation.submit
            == Some((
                surface.validation.revision,
                foreground,
                native_handoff_allowed,
            ))
        {
            surface.validation.submit = None;
        }
        self.plugins.presentation_dirty = true;
        true
    }

    pub(crate) fn plugin_validation_failed(
        &mut self,
        owner: usize,
        handle: &str,
        revision: &str,
        foreground: u64,
    ) -> bool {
        self.sync_plugin_input();
        let Some(surface) = &mut self.plugins.input else {
            return false;
        };
        let Some((pending_revision, pending_foreground, native_handoff_allowed)) =
            surface.validation.in_flight.as_ref()
        else {
            return false;
        };
        if surface.owner != owner
            || surface.handle != handle
            || pending_revision != revision
            || *pending_foreground != foreground
        {
            return false;
        }
        let native_handoff_allowed = *native_handoff_allowed;
        surface.validation.in_flight = None;
        if revision == format!("i:{}", surface.validation.revision) {
            surface.validation.unavailable = true;
            if surface.validation.submit
                == Some((
                    surface.validation.revision,
                    foreground,
                    native_handoff_allowed,
                ))
            {
                surface.validation.submit = None;
            }
        }
        self.plugins.presentation_dirty = true;
        true
    }
}
