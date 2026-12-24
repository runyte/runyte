// SPDX-License-Identifier: MPL-2.0
//! Native read-only discovery over the current keymap.
use super::{
    App, Buffer, InputEvent, KeyCode, KeySequence, KeyStroke, ListAction, ListPicker, Mode,
    PickerItem, Selection,
};
use crate::{
    command::discovery,
    keymap::{BindingScope, Lookup},
};
use std::sync::Arc;

pub(super) struct Capture {
    pane: usize,
    buffer: usize,
    mode: Mode,
    named_mode: Option<crate::keymap::mode_graph::ModeId>,
    scope: BindingScope,
    map: Arc<crate::keymap::Keymap>,
    sequence: KeySequence,
}

impl Capture {
    fn lookup(&self, sequence: &KeySequence) -> Lookup<'_> {
        match self.named_mode {
            Some(id) => self.map.lookup_named(id, sequence),
            None => self.map.lookup_in(self.mode, self.scope, sequence),
        }
    }
    fn mode_name(&self) -> &str {
        self.named_mode
            .and_then(|id| self.map.mode_graph()?.get(id))
            .map(|mode| mode.name())
            .unwrap_or(crate::keymap::actions::mode_name(self.mode))
    }
}

impl App {
    pub(super) fn describe_mode(&mut self) {
        let Some((graph, id)) = self.keymap.mode_graph().zip(self.current_binding_mode()) else {
            self.open_discovery_page(&format!("UI input state: {}\n", self.mode.label()));
            return;
        };
        let mode = graph.get(id).expect("current graph identity");
        let chain = graph
            .chain(id)
            .map(|id| graph.get(id).unwrap().name())
            .collect::<Vec<_>>()
            .join(" → ");
        let mut text = format!("Describe mode: {}\n\nInheritance: {chain}\n\n", mode.name());
        let authored = mode.authored();
        let values = [
            (
                "inherits",
                authored.inherits.clone().unwrap_or_else(|| "none".into()),
                authored.inherits.is_some(),
            ),
            (
                "use-bindings",
                format!(
                    "[{}]",
                    authored
                        .use_bindings
                        .as_deref()
                        .unwrap_or_default()
                        .join(", ")
                ),
                authored.use_bindings.is_some(),
            ),
            (
                "unbound-keys",
                match mode.unbound_keys() {
                    crate::keymap::mode_graph::UnboundKeys::PassToBuffer => "pass-to-buffer",
                    crate::keymap::mode_graph::UnboundKeys::Overwrite => "overwrite",
                    crate::keymap::mode_graph::UnboundKeys::Report => "report",
                }
                .into(),
                authored.unbound_keys.is_some(),
            ),
            (
                "display-name",
                mode.display_name().into(),
                authored.display_name.is_some(),
            ),
        ];
        for (property, value, declared) in values {
            let source = if graph.property_is_configured(mode.name(), property) {
                if let Some(location) = graph.property_source(mode.name(), property) {
                    match location.line {
                        Some(line) => format!("{}:{line}", location.file.display()),
                        None => location.file.display().to_string(),
                    }
                } else {
                    format!(
                        "configuration {}",
                        crate::keymap::table_section::property_path(mode.name(), property)
                    )
                }
            } else if declared {
                format!(
                    "preset {}",
                    crate::keymap::table_section::property_path(mode.name(), property)
                )
            } else {
                "schema default".into()
            };
            text.push_str(&format!("{property}: {value}\n  Source: {source}\n"));
        }
        let motion_source = graph.chain(id).find(|&candidate| {
            let mode = graph.get(candidate).unwrap();
            mode.authored().motions.is_some() || graph.motion_shorthand_applies(mode.name())
        });
        let source = motion_source
            .map(|source| {
                let owner = graph.get(source).unwrap();
                if graph.motion_shorthand_applies(owner.name()) {
                    format!(
                        "editor.selecting_motions shorthand for {}",
                        crate::keymap::table_section::property_path(owner.name(), "motions")
                    )
                } else if graph.property_is_configured(owner.name(), "motions") {
                    match graph.property_source(owner.name(), "motions") {
                        Some(location) => match location.line {
                            Some(line) => format!(
                                "{}:{line} ({})",
                                location.file.display(),
                                crate::keymap::table_section::property_path(
                                    owner.name(),
                                    "motions"
                                )
                            ),
                            None => format!(
                                "{} ({})",
                                location.file.display(),
                                crate::keymap::table_section::property_path(
                                    owner.name(),
                                    "motions"
                                )
                            ),
                        },
                        None => format!(
                            "configuration {}",
                            crate::keymap::table_section::property_path(owner.name(), "motions")
                        ),
                    }
                } else {
                    format!(
                        "preset {}",
                        crate::keymap::table_section::property_path(owner.name(), "motions")
                    )
                }
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "motions: {}\n  Source: {source}\n",
            self.motion_policy().name()
        ));
        let source = graph
            .selection_extent_source(id)
            .map(|source| {
                let owner = graph.get(source).unwrap();
                if graph.property_is_configured(owner.name(), "selection-extent") {
                    match graph.property_source(owner.name(), "selection-extent") {
                        Some(location) => match location.line {
                            Some(line) => format!(
                                "{}:{line} ({})",
                                location.file.display(),
                                crate::keymap::table_section::property_path(
                                    owner.name(),
                                    "selection-extent"
                                )
                            ),
                            None => format!(
                                "{} ({})",
                                location.file.display(),
                                crate::keymap::table_section::property_path(
                                    owner.name(),
                                    "selection-extent"
                                )
                            ),
                        },
                        None => format!(
                            "configuration {}",
                            crate::keymap::table_section::property_path(
                                owner.name(),
                                "selection-extent"
                            )
                        ),
                    }
                } else {
                    format!(
                        "preset {}",
                        crate::keymap::table_section::property_path(
                            owner.name(),
                            "selection-extent"
                        )
                    )
                }
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "selection-extent: {}\n  Source: {source}\n",
            graph.selection_extent(id).name()
        ));
        let source = graph
            .leave_on_failure_source(id)
            .map(|id| {
                let name = graph.get(id).unwrap().name();
                let origin = if graph.property_is_configured(name, "leave-on-failure") {
                    "configuration"
                } else {
                    "preset"
                };
                let location = graph
                    .property_source(name, "leave-on-failure")
                    .map(|location| match location.line {
                        Some(line) => format!("{}:{line} ", location.file.display()),
                        None => format!("{} ", location.file.display()),
                    })
                    .unwrap_or_default();
                format!(
                    "{location}{origin} {}",
                    crate::keymap::table_section::property_path(name, "leave-on-failure")
                )
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "leave-on-failure: {}\n  Source: {source}\n",
            graph.leave_on_failure(id)
        ));
        let source = graph
            .insert_exit_previous_source(id)
            .map(|id| {
                let name = graph.get(id).unwrap().name();
                let origin = if graph.property_is_configured(name, "insert-exit-previous") {
                    "configuration"
                } else {
                    "preset"
                };
                let location = graph
                    .property_source(name, "insert-exit-previous")
                    .map(|location| match location.line {
                        Some(line) => format!("{}:{line} ", location.file.display()),
                        None => format!("{} ", location.file.display()),
                    })
                    .unwrap_or_default();
                format!(
                    "{location}{origin} {}",
                    crate::keymap::table_section::property_path(name, "insert-exit-previous")
                )
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "insert-exit-previous: {}\n  Source: {source}\n",
            graph.insert_exit_previous(id)
        ));
        let source = graph
            .include_empty_row_break_source(id)
            .map(|id| {
                let name = graph.get(id).unwrap().name();
                let origin = if graph.property_is_configured(name, "include-empty-row-break") {
                    "configuration"
                } else {
                    "preset"
                };
                let location = graph
                    .property_source(name, "include-empty-row-break")
                    .map(|location| match location.line {
                        Some(line) => format!("{}:{line} ", location.file.display()),
                        None => format!("{} ", location.file.display()),
                    })
                    .unwrap_or_default();
                format!(
                    "{location}{origin} {}",
                    crate::keymap::table_section::property_path(name, "include-empty-row-break")
                )
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "include-empty-row-break: {}\n  Source: {source}\n",
            graph.include_empty_row_break(id)
        ));
        let source = graph
            .stop_at_final_line_break_source(id)
            .map(|id| {
                let name = graph.get(id).unwrap().name();
                let origin = if graph.property_is_configured(name, "stop-at-final-line-break") {
                    "configuration"
                } else {
                    "preset"
                };
                let location = graph
                    .property_source(name, "stop-at-final-line-break")
                    .map(|location| match location.line {
                        Some(line) => format!("{}:{line} ", location.file.display()),
                        None => format!("{} ", location.file.display()),
                    })
                    .unwrap_or_default();
                format!(
                    "{location}{origin} {}",
                    crate::keymap::table_section::property_path(name, "stop-at-final-line-break")
                )
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "stop-at-final-line-break: {}\n  Source: {source}\n",
            graph.stop_at_final_line_break(id)
        ));
        let source = graph
            .collapse_on_prompt_cancel_source(id)
            .map(|id| {
                let name = graph.get(id).unwrap().name();
                let origin = if graph.property_is_configured(name, "collapse-on-prompt-cancel") {
                    "configuration"
                } else {
                    "preset"
                };
                let location = graph
                    .property_source(name, "collapse-on-prompt-cancel")
                    .map(|location| match location.line {
                        Some(line) => format!("{}:{line} ", location.file.display()),
                        None => format!("{} ", location.file.display()),
                    })
                    .unwrap_or_default();
                format!(
                    "{location}{origin} {}",
                    crate::keymap::table_section::property_path(name, "collapse-on-prompt-cancel")
                )
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "collapse-on-prompt-cancel: {}\n  Source: {source}\n",
            graph.collapse_on_prompt_cancel(id)
        ));
        let source = graph
            .escape_runs_after_count_source(id)
            .map(|id| {
                let name = graph.get(id).unwrap().name();
                let origin = if graph.property_is_configured(name, "escape-runs-after-count") {
                    "configuration"
                } else {
                    "preset"
                };
                let location = graph
                    .property_source(name, "escape-runs-after-count")
                    .map(|location| match location.line {
                        Some(line) => format!("{}:{line} ", location.file.display()),
                        None => format!("{} ", location.file.display()),
                    })
                    .unwrap_or_default();
                format!(
                    "{location}{origin} {}",
                    crate::keymap::table_section::property_path(name, "escape-runs-after-count")
                )
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!(
            "escape-runs-after-count: {}\n  Source: {source}\n",
            graph.escape_runs_after_count(id)
        ));
        let hook_source = graph
            .chain(id)
            .find(|&id| graph.get(id).unwrap().authored().after_each.is_some());
        let hook = graph
            .after_each(id)
            .map(|program| {
                crate::keymap::program_yaml(program)
                    .and_then(|value| {
                        serde_yaml::to_string(&value).map_err(|error| error.to_string())
                    })
                    .unwrap_or_else(|error| format!("unavailable: {error}"))
                    .trim()
                    .to_owned()
            })
            .unwrap_or_else(|| "none".into());
        let source = hook_source
            .map(|id| {
                let name = graph.get(id).unwrap().name();
                let origin = if graph.property_is_configured(name, "after-each") {
                    "configuration"
                } else {
                    "preset"
                };
                format!(
                    "{origin} {}",
                    crate::keymap::table_section::property_path(name, "after-each")
                )
            })
            .unwrap_or_else(|| "schema default".into());
        text.push_str(&format!("after-each: {hook}\n  Source: {source}\n"));
        self.open_discovery_page(&text);
    }

    pub(super) fn start_describe_key(&mut self) {
        if self.has_input_overlay() || self.macro_replay.is_some() {
            self.action_failed("Close the active overlay before describing a key");
            return;
        }
        self.reset_program_input();
        self.described_binding = None;
        self.describe_key = Some(Capture {
            pane: self.active_pane,
            buffer: self.active().buffer,
            mode: self.mode,
            named_mode: self.current_binding_mode(),
            scope: self.key_binding_scope(),
            map: self.keymap.clone(),
            sequence: KeySequence::default(),
        });
        self.status("Describe key: press a key sequence · Esc cancels");
    }

    pub(super) fn capture_described_input(&mut self, input: InputEvent) {
        let Some(mut capture) = self.describe_key.take() else {
            return;
        };
        if capture.pane != self.active_pane
            || capture.buffer != self.active().buffer
            || capture.mode != self.mode
            || capture.named_mode != self.current_binding_mode()
            || capture.scope != self.key_binding_scope()
            || !Arc::ptr_eq(&capture.map, &self.keymap)
        {
            self.status("Describe key cancelled: buffer type, mode or bindings changed");
            return;
        }
        let key = match input {
            InputEvent::Key(key) => key,
            InputEvent::Text(text) if text.chars().count() == 1 => {
                KeyStroke::char(text.chars().next().unwrap())
            }
            _ => {
                self.status("Describe key cancelled");
                return;
            }
        };
        if key.code == KeyCode::Escape {
            self.reset_program_input();
            self.status("Describe key cancelled");
            return;
        }
        let child = capture.sequence.is_empty()
            && capture.scope == BindingScope::Terminal
            && capture.map.terminal_input_route_named(
                capture.named_mode,
                key,
                self.persistent_session,
            ) == crate::keymap::terminal_input::Route::Child;
        capture.sequence.push(key.canonical_for_binding());
        let mut text = format!(
            "Describe key: {}\n\nBuffer type: {}\nMode: {}\n\n",
            capture.sequence,
            capture.scope.name(),
            capture.mode_name()
        );
        if child {
            text.push_str("Terminal input: this key is sent to the child process. Nothing was sent during inspection.\n");
        } else {
            match capture.lookup(&capture.sequence) {
                Lookup::Prefix(_) if capture.sequence.len() < 8 => {
                    // A menu's title says what the keys after it are for.
                    let title = capture
                        .map
                        .menu_title(
                            capture.mode,
                            capture.scope,
                            capture.named_mode,
                            &capture.sequence,
                        )
                        .map(|title| format!(" ({title})"))
                        .unwrap_or_default();
                    self.status(format!(
                        "Describe key: {}{title} … · Esc cancels",
                        capture.sequence
                    ));
                    self.describe_key = Some(capture);
                    return;
                }
                Lookup::ExactAndPrefix { exact, .. } if capture.sequence.len() < 8 => {
                    self.status(format!(
                        "Describe key: {} … (exact: {}; longer chord pending) · Esc cancels",
                        capture.sequence, exact.description
                    ));
                    self.describe_key = Some(capture);
                    return;
                }
                Lookup::Exact(binding) | Lookup::ExactAndPrefix { exact: binding, .. } => {
                    let mut binding = binding.clone();
                    if let Some((graph, mode)) = capture.map.mode_graph().zip(capture.named_mode) {
                        binding.binding_mode = binding.owner_in(graph, mode).map(Into::into);
                        binding.retained_modes = None;
                    }
                    let binding = &binding;
                    if let Some(owner) = &binding.binding_mode {
                        text.push_str(&format!("Supplying mode: {owner}\n"));
                    }
                    // The keys pressed are above; a binding written with key
                    // variables moves with them.
                    if let Some(authored) = &binding.authored {
                        text.push_str(&format!("Written as: {authored}\n"));
                    }
                    // A plugin command the binding runs that cannot run now
                    // makes the binding unavailable, whatever it is.
                    let availability = match binding
                        .plugin_commands()
                        .find_map(|name| self.plugin_command_unavailable(name))
                    {
                        Some(reason) => format!("unavailable: {reason}"),
                        None => discovery::display::binding_availability(binding.availability)
                            .to_string(),
                    };
                    text.push_str(&format!(
                        "Binding: {}\nAvailability: {availability}\n",
                        binding.description,
                    ));
                    // Looked up when the key is pressed, so the answer is now's.
                    for name in binding.plugin_commands() {
                        let state = self
                            .plugin_command_unavailable(name)
                            .unwrap_or_else(|| "registered".to_owned());
                        text.push_str(&format!("Plugin command: {name} ({state})\n"));
                    }
                    // The keys section that supplies the binding, with the
                    // keys of `key-tables` under `bind`.
                    let preset_file = binding
                        .from_preset_file
                        .then(|| crate::keymap::presets::file(&self.config))
                        .flatten();
                    let keys = if let Some(file) = preset_file {
                        file.document.get("keys").cloned()
                    } else if binding.from_preset {
                        crate::keymap::presets::vim_keys().cloned()
                    } else {
                        crate::keymap::table_section::normalised(&self.config)
                            .0
                            .keys
                            .clone()
                    };
                    if let crate::keymap::BindingTarget::Plugin(id) = binding.target {
                        text.push_str(&format!("Source: runtime plugin action {id}\n"));
                    } else if binding.source_paths.is_empty() {
                        text.push_str("Source: built-in keymap\n");
                    } else {
                        for path in &binding.source_paths {
                            if binding.from_preset && preset_file.is_none() {
                                text.push_str(&format!(
                                    "Source: Vim-style preset ({})\n",
                                    crate::keymap::table_section::source_path(path)
                                ));
                                continue;
                            }
                            let sources = preset_file
                                .map_or(&self.config.key_sources, |file| &file.key_sources);
                            match sources.location(path) {
                                Some(location) => text.push_str(&format!(
                                    "Source: {}{} ({})\n",
                                    location.file.display(),
                                    location
                                        .line
                                        .map(|line| format!(":{line}"))
                                        .unwrap_or_else(|| " (line unavailable)".into()),
                                    crate::keymap::table_section::source_path(path)
                                )),
                                None => text.push_str(&format!(
                                    "Source: configuration {} (file/line unavailable)\n",
                                    crate::keymap::table_section::source_path(path)
                                )),
                            }
                        }
                    }
                    text.push('\n');
                    text.push_str(&discovery::binding_steps(binding, capture.scope));
                    match discovery::binding_yaml_from(
                        binding,
                        capture.mode,
                        keys.as_ref(),
                        &capture.map,
                    ) {
                        Ok(yaml) => {
                            text.push_str(&format!(
                                "\nCopy with :{}\n\n{}",
                                discovery::COPY_BINDING,
                                yaml
                            ));
                            self.described_binding = Some(yaml);
                        }
                        Err(reason) => {
                            text.push_str(&format!("\nYAML copy unavailable: {reason}\n"))
                        }
                    }
                }
                _ => {
                    let mut prefix = capture.sequence.clone();
                    prefix.pop();
                    if let Lookup::ExactAndPrefix { exact, .. } = capture.lookup(&prefix) {
                        text.push_str(&format!("Prefix {prefix} also binds {}. In Insert/Replace, an unmatched suffix resolves that exact binding and reprocesses the suffix; modal input reports no binding. Neither was executed here.\n", exact.description));
                    }
                    let literal = capture
                        .named_mode
                        .and_then(|id| capture.map.mode_graph()?.get(id))
                        .is_some_and(|mode| {
                            mode.unbound_keys() != crate::keymap::mode_graph::UnboundKeys::Report
                        });
                    text.push_str(if literal {
                        "No keymap binding. Literal text and editing fallback remain owned by the input grammar.\n"
                    } else {
                        "No keymap binding. Counts, registers and UI-owned keys retain their input-layer meaning.\n"
                    });
                }
            }
        }
        text.push_str("\nInspection did not execute the binding.\n");
        self.open_discovery_page(&text);
    }

    pub(super) fn open_discovery_page(&mut self, text: &str) {
        self.leave_directory_tree();
        let buffer = self
            .discovery_buffer
            .filter(|id| !self.closed_buffers.contains(id));
        let buffer = match buffer {
            Some(id) => {
                self.buffers[id].replace_virtual_text(text);
                id
            }
            None => {
                self.buffers
                    .push(Buffer::virtual_text("[key discovery]", text));
                self.syntax.push(None);
                self.buffers.len() - 1
            }
        };
        self.discovery_buffer = Some(buffer);
        self.push_jump();
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(0));
        pane.scroll_row = 0;
        pane.scroll_col = 0;
        pane.scroll_wrap = 0;
        self.set_editing_role(Mode::Normal);
    }

    pub(super) fn open_action_browser(&mut self) {
        let mode = self.mode;
        let scope = self.key_binding_scope();
        let capabilities = self.command_capabilities();
        let defaults = discovery::BindingIndex::new(
            &crate::keymap::keymap_for(self.keymap.fast_pane_keys()),
            mode,
            scope,
        );
        let effective = discovery::BindingIndex::new_named(
            self.keymap(),
            mode,
            scope,
            self.current_binding_mode(),
        );
        let mut items = Vec::new();
        let mut actions = Vec::new();
        for id in discovery::identities() {
            let d = id.descriptor().unwrap();
            let availability = capabilities.id_availability(id);
            let bindable = discovery::admitted_here(id, mode, scope);
            let writable = self.active_terminal().is_some()
                || scope == BindingScope::DirectoryTree
                || !self.active_buffer().is_read_only()
                || !d.policy.requires_writable_buffer;
            let usable = bindable && writable && availability.is_available();
            let details = format!(
                "{}\nBinding admission here: {}\nWritable-buffer gate: {}\nCapability/context: {}\n",
                discovery::details_indexed(id, mode, scope, &defaults, &effective),
                bindable,
                writable,
                discovery::display::command_availability(&availability)
            );
            let index = actions.len();
            let mut item = PickerItem::new(d.metadata.name, d.metadata.description, index)
                .with_preview(&details);
            if usable {
                item = item.with_tag("Current buffer type and mode");
            }
            items.push(item);
            actions.push(ListAction::ActionDetails(details));
        }
        self.list_actions = actions;
        self.settings_view = None;
        self.list = Some(
            ListPicker::new("Actions", items)
                .with_primary_action("inspect")
                .with_tags(vec!["Current buffer type and mode".into()])
                .with_key_legend(),
        );
        self.list.as_mut().unwrap().show_preview = true;
    }

    pub(super) fn copy_described_binding(&mut self) {
        let Some(yaml) = self.described_binding.as_ref() else {
            self.action_failed(format!(
                "Inspect a copyable binding with :{} first",
                discovery::DESCRIBE_KEY
            ));
            return;
        };
        match self.ports.clipboard().write(yaml) {
            Ok(()) => self.status("Copied binding as YAML"),
            Err(error) => self.action_failed(error.to_string()),
        }
    }
}
