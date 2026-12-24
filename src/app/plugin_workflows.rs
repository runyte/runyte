// SPDX-License-Identifier: MPL-2.0

use super::{App, CommandOutcome, Mode};
use crate::{
    command::{CommandId, CommandInvocation, InvocationParameters, PluginCommandName},
    keymap::{Binding, BindingTarget, KeySequence, Keymap},
    plugin::{self, HostMessage, PluginConfig},
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub(crate) struct RuntimeCommand {
    pub presentation: Option<plugin::presentation::Presentation>,
    pub alias: Option<String>,
    /// Active palette spelling, including its second colon. Collisions clear it.
    pub alias_name: Option<String>,
    pub arguments: Vec<plugin::arguments::Argument>,
    pub id: u64,
    pub plugin: usize,
    pub name: String,
    pub usage: String,
    pub local: String,
    pub description: String,
    /// The key `plugins[].bindings` gives the command.
    pub binding: Option<KeySequence>,
    /// The negotiated default key, or `Enter` for a primary command. It
    /// applies only while neither `plugins[].bindings` nor a key table binds
    /// the command, so a configuration reload can turn it off and on again.
    pub default_binding: Option<KeySequence>,
    pub context: plugin::application::CommandContext,
}

impl RuntimeCommand {
    pub(crate) fn palette_name(&self) -> &str {
        self.alias_name.as_deref().unwrap_or(&self.name)
    }
}

/// Resolve all claimants together, so process startup order never picks a winner.
pub(crate) fn resolve_aliases(
    commands: &mut BTreeMap<u64, RuntimeCommand>,
) -> BTreeMap<String, Vec<String>> {
    let mut claims: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for command in commands.values() {
        if let Some(alias) = &command.alias {
            claims
                .entry(alias.clone())
                .or_default()
                .push(command.name.clone());
        }
    }
    for command in commands.values_mut() {
        command.alias_name = command
            .alias
            .as_ref()
            .filter(|alias| claims[*alias].len() == 1)
            .map(|alias| format!(":{alias}"));
    }
    claims.retain(|_, names| names.len() > 1);
    claims
}

pub(crate) struct Instance {
    pub config: PluginConfig,
    pub sender: plugin::Sender,
    pub registered: bool,
    pub application: plugin::application::Instance,
}

#[derive(Default)]
pub(crate) struct Plugins {
    pub alias_conflicts: BTreeMap<String, Vec<String>>,
    pub manager_entries: Vec<plugin::manager::Entry>,
    pub manager_intents: VecDeque<plugin::manager::Intent>,
    /// Set when a configuration reload replaced `config.plugins`. The host
    /// owns plugin processes and the work in flight that a restart would
    /// interrupt, so it reconciles the change on its next turn.
    pub configuration_reload: bool,
    pub(super) manager_return: Option<super::plugin_manager::ManagerReturn>,
    pub state_orphans: usize,
    pub document_saves: BTreeSet<usize>,
    pub provider_save_intents: VecDeque<super::plugin_providers::ProviderSaveIntent>,
    pub provider_inspect_intents: VecDeque<super::plugin_providers::ProviderInspectIntent>,
    pub provider_reload_cleanup: usize,
    pub provider_reload_intents: VecDeque<super::plugin_recovery::ProviderReloadIntent>,
    pub provider_reload: Option<super::plugin_recovery::ProviderReload>,
    pub provider_reload_decision: Option<super::plugin_recovery::ProviderReloadDecision>,
    pub provider_overwrite: Option<super::plugin_provider_overwrite::ProviderOverwrite>,
    pub provider_overwrite_decision:
        Option<super::plugin_provider_overwrite::ProviderOverwriteDecision>,
    pub filesystem_accepted: Option<crate::fs_plan::DeletionMode>,
    pub filesystem_applying: bool,
    pub orphaned_payload: usize,
    pub input: Option<super::plugin_interaction::Surface>,
    pub input_finished: Vec<(
        usize,
        plugin::application::CapturedContext,
        plugin::interaction::Submission,
    )>,
    pub filesystem_confirmation: Option<(usize, String, u64, usize)>,
    pub filesystem_finished: Vec<(usize, plugin::filesystem::Finished)>,
    pub commands: BTreeMap<u64, RuntimeCommand>,
    pub instances: BTreeMap<usize, Instance>,
    pub cancellations: BTreeSet<usize>,
    pub next_command: u64,
    pub next_invocation: u64,
    pub frontend_attached: bool,
    pub presentation_dirty: bool,
    pub attachment_generation: u64,
    pub foreground_generation: u64,
    /// Asynchronous frontends acknowledge the revisions their input observed.
    pub deferred_presentation: bool,
    pub presented_views: BTreeMap<usize, (usize, u64)>,
    pub viewport_watches: BTreeSet<(usize, String, usize)>,
    pub viewport_cache: BTreeMap<(usize, String, usize), plugin::observation::Snapshot>,
}

impl crate::help::LiveBindings for App {
    fn description(&self, target: BindingTarget) -> Option<String> {
        self.plugin_binding_description(target).map(str::to_owned)
    }

    fn plugin_unavailable(&self, name: PluginCommandName) -> Option<String> {
        self.plugin_command_unavailable(name)
    }
}

impl App {
    pub(crate) fn plugin_command_presentation<'a>(
        &'a self,
        command: &'a RuntimeCommand,
    ) -> Option<&'a plugin::presentation::Presentation> {
        if command.context == plugin::application::CommandContext::View
            && let Some(view) = self
                .plugins
                .instances
                .get(&command.plugin)
                .and_then(|instance| {
                    instance
                        .application
                        .views
                        .values()
                        .find(|view| view.buffer == self.active().buffer)
                })
            && let Some(presentation) = view
                .model
                .action_presentation
                .as_ref()
                .and_then(|presentations| presentations.get(&command.local))
        {
            return Some(presentation);
        }
        command.presentation.as_ref()
    }
    pub(crate) fn plugin_binding_description(&self, target: BindingTarget) -> Option<&str> {
        let BindingTarget::Plugin(id) = target else {
            return None;
        };
        let command = self.plugins.commands.get(&id)?;
        self.plugin_command_presentation(command)
            .map(|presentation| presentation.label.as_str())
    }

    pub(crate) fn present_plugin_key_hints(&self, rows: &mut [crate::key_hints::KeyHintRow]) {
        for row in rows {
            if let Some(reason) = row
                .plugin_commands
                .iter()
                .find_map(|&name| self.plugin_command_unavailable(name))
            {
                row.unavailable_reason = Some(reason);
            }
            if let Some(description) = row
                .target
                .and_then(|target| self.plugin_binding_description(target))
            {
                row.description = description.to_owned().into();
            }
        }
    }

    /// Native operative ranges for an explicit pane, including its retained
    /// half-open/linewise selection semantics. Presentation does not retarget it.
    pub(crate) fn plugin_selection_spans(&self, pane: usize) -> Vec<plugin::editor::Span> {
        let pane = &self.panes[&pane];
        pane.selection
            .ranges()
            .iter()
            .map(|range| {
                let (from, to) = super::movement::selection_span(
                    &self.buffers[pane.buffer],
                    range,
                    pane.selection_semantics(),
                    pane.selection.mode_imposed_linewise(),
                );
                plugin::editor::Span { from, to }
            })
            .collect()
    }

    pub(crate) fn plugin_alias_conflicts(&mut self, conflicts: BTreeMap<String, Vec<String>>) {
        for (alias, names) in &conflicts {
            if self.plugins.alias_conflicts.get(alias) != Some(names) {
                self.push_background_notification(crate::notification::NotificationDraft::new(
                    crate::notification::NotificationSeverity::Warning,
                    "Plugins",
                    format!("Plugin alias ::{alias} is ambiguous"),
                    format!(
                        "Short name disabled; use the full commands: {}",
                        names
                            .iter()
                            .map(|name| format!(":{name}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
        self.plugins.alias_conflicts = conflicts;
    }

    pub(crate) fn plugin_command_named(&self, name: &str) -> Option<&RuntimeCommand> {
        self.plugins
            .commands
            .values()
            .find(|command| command.name == name || command.alias_name.as_deref() == Some(name))
    }

    /// The registered command a key table names, by its full name alone:
    /// a table never reaches a command through its alias.
    pub(crate) fn plugin_command_by_full_name(
        &self,
        name: PluginCommandName,
    ) -> Option<&RuntimeCommand> {
        self.plugins
            .commands
            .values()
            .find(|command| command.name == name.as_str())
    }

    /// Why the plugin command a key table names cannot run now, or `None`
    /// while its plugin has registered it. Whether the command then accepts
    /// the pane it is pressed in is its own preflight's answer.
    pub(crate) fn plugin_command_unavailable(&self, name: PluginCommandName) -> Option<String> {
        // Editor mode runs no plugins at all, whatever the configuration says.
        if self.editor_mode {
            return Some(crate::service_health::EDITOR_MODE_REASON.to_owned());
        }
        if self.plugin_command_by_full_name(name).is_some() {
            return None;
        }
        let id = name.plugin();
        let state = if let Some(instance) = self
            .plugins
            .instances
            .values()
            .find(|instance| instance.config.id == id)
        {
            if instance.registered {
                format!("has no command {}", name.local())
            } else {
                "is starting".to_owned()
            }
        } else {
            use plugin::manager::Phase;
            match self
                .plugins
                .manager_entries
                .iter()
                .find(|entry| entry.configured_id == id)
            {
                None => "is not configured".to_owned(),
                Some(entry) => match entry.phase {
                    Phase::Disabled => "is disabled".to_owned(),
                    Phase::Starting | Phase::Running => "is starting".to_owned(),
                    Phase::Stopping => "is stopping".to_owned(),
                    Phase::RestartPending => "is restarting".to_owned(),
                    Phase::Stopped => "is not running".to_owned(),
                    // A message shows the start of the diagnostic, without
                    // control characters, as the plugin manager does.
                    Phase::Failed => match entry.diagnostic.as_deref() {
                        Some(diagnostic) => {
                            let mut shown = diagnostic.chars().filter(|c| !c.is_control());
                            let mut text = shown.by_ref().take(159).collect::<String>();
                            if shown.next().is_some() {
                                text.push('…');
                            }
                            format!("is not running: {text}")
                        }
                        None => "is not running".to_owned(),
                    },
                },
            }
        };
        Some(format!("plugin {id} {state}"))
    }

    /// Why a binding that names a plugin command cannot run now: the first of
    /// its plugin commands that is unavailable. The key then runs none of its
    /// steps.
    pub(crate) fn binding_plugin_unavailable(&self, binding: &Binding) -> Option<String> {
        binding.plugin_commands().find_map(|name| {
            self.plugin_command_unavailable(name)
                .map(|reason| self.plugin_unavailable_message(name, &reason))
        })
    }

    /// What a key that names `name` says while it cannot run.
    fn plugin_unavailable_message(&self, name: PluginCommandName, reason: &str) -> String {
        if self.editor_mode {
            format!("{name} is {reason}")
        } else {
            format!("{name} is unavailable: {reason}; see :plugins")
        }
    }

    /// Runs the plugin command a key table names, through the same captured
    /// invocation as the palette, or says why it cannot.
    pub(crate) fn invoke_named_plugin(
        &mut self,
        name: PluginCommandName,
        arguments: &str,
    ) -> Result<CommandOutcome> {
        match self
            .plugin_command_by_full_name(name)
            .map(|command| command.id)
        {
            Some(id) => self.invoke_plugin_arguments(id, arguments),
            None => {
                let reason = self
                    .plugin_command_unavailable(name)
                    .unwrap_or_else(|| "it is not registered".to_owned());
                self.action_failed(self.plugin_unavailable_message(name, &reason));
                Ok(CommandOutcome::UserError(self.status.clone()))
            }
        }
    }

    pub(crate) fn plugin_keymaps(
        &self,
        commands: &BTreeMap<u64, RuntimeCommand>,
    ) -> Result<[Arc<Keymap>; 2]> {
        let bindings = |base: &Keymap| {
            // A command a key table names keeps no default key: the table
            // entry is where the person put it.
            let named = base.table_plugin_commands();
            commands
                .values()
                .filter_map(|command| {
                    command
                        .binding
                        .clone()
                        .or_else(|| {
                            command
                                .default_binding
                                .clone()
                                .filter(|_| !named.contains(command.name.as_str()))
                        })
                        .map(|sequence| (command, sequence))
                })
                .map(|(command, sequence)| {
                    let mut binding = Binding::implemented(
                        &[Mode::Normal, Mode::Select],
                        sequence,
                        BindingTarget::Plugin(command.id),
                    );
                    if command.context == plugin::application::CommandContext::View {
                        binding.scope = crate::keymap::BindingScope::Plugin(command.plugin);
                    }
                    binding.description = command
                        .presentation
                        .as_ref()
                        .map_or_else(
                            || format!(":{} — {}", command.palette_name(), command.description),
                            |presentation| presentation.label.clone(),
                        )
                        .into();
                    (binding, command.name.clone())
                })
                .collect::<Vec<_>>()
        };
        let build = |fast: bool| {
            let base = self
                .configured_keymaps
                .as_ref()
                .map(|maps| Arc::clone(&maps[usize::from(fast)]))
                .unwrap_or_else(|| crate::keymap::keymap_for(fast));
            base.with_plugin_keys(bindings(&base)).map(Arc::new)
        };
        Ok([build(false)?, build(true)?])
    }

    pub(crate) fn install_plugin_keymaps(&mut self, maps: [Arc<Keymap>; 2]) {
        self.keymap = Arc::new(
            maps[usize::from(self.config.editor.fast_pane_keys)]
                .with_indent_style(self.config.editor.indent)
                .with_indent_overrides(
                    !self.config.indentation.languages.is_empty()
                        || !self.config.indentation.files.is_empty(),
                ),
        );
        self.configured_keymaps = Some(maps);
        self.reset_program_input();
        self.rebind_named_mode();
        self.reset_program_input();
    }

    pub fn parse_command(
        &self,
        text: &str,
    ) -> Result<CommandInvocation, crate::command::CommandParseError> {
        if matches!(text.split_whitespace().next(), Some("pipe" | "|")) {
            return crate::command::parse_colon_command(text);
        }
        let text = text.trim();
        let (name, arguments) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        if let Some(command) = self.plugin_command_named(name) {
            plugin::arguments::parse(&command.arguments, arguments).map_err(|_| {
                crate::command::CommandParseError::InvalidArgument {
                    command: "plugin command",
                    value: arguments.chars().take(160).collect(),
                    expected: "declared arguments with balanced quotes",
                }
            })?;
            return Ok(CommandInvocation::from_parts(
                CommandId::Plugin(command.id),
                if arguments.is_empty() {
                    InvocationParameters::None
                } else {
                    InvocationParameters::OptionalText(Some(arguments.into()))
                },
                Default::default(),
            )
            .expect("plugin takes no arguments"));
        }
        crate::command::parse_colon_command(text)
    }

    pub(crate) fn invoke_plugin(&mut self, id: u64) -> Result<CommandOutcome> {
        self.invoke_plugin_arguments(id, "")
    }

    pub(crate) fn invoke_plugin_arguments(
        &mut self,
        id: u64,
        arguments: &str,
    ) -> Result<CommandOutcome> {
        if let Some(command) = self.plugins.commands.get(&id)
            && command.local == "stop"
        {
            let owner = command.plugin;
            if let Some(entry) = self
                .plugins
                .manager_entries
                .iter()
                .find(|entry| entry.owner == Some(owner))
            {
                self.queue_plugin_manager_action(plugin::manager::Intent {
                    config_index: entry.config_index,
                    expected_owner: Some(owner),
                    action: plugin::manager::Action::Stop,
                })?;
            } else {
                self.plugins.cancellations.insert(owner);
            }
            self.status("Plugin stop requested");
            return Ok(CommandOutcome::Completed);
        }
        let result = self.submit_plugin(id, arguments);
        match result {
            Ok(token) => {
                self.status(format!("Plugin invocation {token} accepted"));
                Ok(CommandOutcome::AsynchronousRequest(Some(
                    self.status.clone(),
                )))
            }
            Err(error) => {
                self.action_failed(error.to_string());
                Ok(CommandOutcome::UserError(self.status.clone()))
            }
        }
    }

    fn submit_plugin(&mut self, id: u64, arguments: &str) -> Result<String> {
        let command = self
            .plugins
            .commands
            .get(&id)
            .ok_or_else(|| anyhow::anyhow!("plugin command is no longer registered"))?
            .clone();
        self.plugin_command_preflight(&command)?;
        let arguments = plugin::arguments::parse(&command.arguments, arguments)
            .map_err(|error| anyhow::anyhow!(error.message))?;
        #[cfg(test)]
        self.plugin_submission_physical
            .push(self.plugin_physical_input);
        let capture = plugin::application::CapturedContext {
            foreground_allowed: true,
            native_handoff_allowed: !cfg!(windows) || self.plugin_physical_input,
            action: self.active_action_id,
            pane: self.active_pane,
            buffer: self.active().buffer,
            terminal: self.active().terminal,
            attachment: self.plugins.attachment_generation,
            foreground: self.plugins.foreground_generation,
        };
        let view = self.plugins.instances[&command.plugin]
            .application
            .views
            .iter()
            .find(|(_, view)| {
                view.buffer == self.active().buffer && self.active_terminal().is_none()
            });
        let (view_handle, model_revision, query_revision, rows) = if let Some((handle, view)) = view
        {
            let primary = command.context == plugin::application::CommandContext::View
                && self.plugins.instances[&command.plugin]
                    .application
                    .primary_commands
                    .contains(&command.local);
            let rows = self.plugin_view_selected_rows(view);
            if primary {
                ensure!(
                    !rows.is_empty(),
                    "Select an application row before invoking its primary action"
                );
            }
            (
                Some(handle.clone()),
                Some(format!("m:{}", view.revision)),
                view.query
                    .as_ref()
                    .map(|query| format!("qv:{}", query.revision)),
                rows,
            )
        } else {
            (None, None, None, Vec::new())
        };
        let selection_revision = format!("q:{}", self.plugin_selection_revision(capture.pane));
        let buffer_revision = capture
            .terminal
            .is_none()
            .then(|| format!("r:{}", self.buffers[capture.buffer].revision()));
        let instance = self.plugins.instances.get_mut(&command.plugin).unwrap();
        let pane = instance
            .application
            .pane_handle(capture.pane)
            .map_err(|error| anyhow::anyhow!(error.message))?;
        let buffer = if capture.terminal.is_none() {
            Some(
                instance
                    .application
                    .buffer_handle(capture.buffer)
                    .map_err(|error| anyhow::anyhow!(error.message))?,
            )
        } else {
            None
        };
        self.plugins.next_invocation += 1;
        let token = format!("h:{}", self.plugins.next_invocation);
        let accepted_action = if command.context == plugin::application::CommandContext::View {
            let handle = view_handle.as_ref().expect("owned view command");
            let action = plugin::observation::Action {
                id: format!(
                    "a:{}",
                    instance.application.views[handle]
                        .accepted_actions
                        .checked_add(1)
                        .ok_or_else(|| anyhow::anyhow!("View action identity exhausted"))?
                ),
                request: token.clone(),
                command: command.local.clone(),
                pane: pane.clone(),
                model_revision: model_revision.clone().expect("owned view model"),
                query_revision: query_revision.clone(),
                selection_revision: selection_revision.clone(),
                selected_count: rows.len(),
            };
            let source = plugin::observation::Source::ViewActions {
                view: handle.clone(),
            };
            instance
                .application
                .observations
                .preflight_action(&source, &action)
                .map_err(|error| anyhow::anyhow!(error.message))?;
            Some((source, action))
        } else {
            None
        };
        let callback = HostMessage::Application(plugin::application::HostMessage::Request {
            id: token.clone(),
            method: "command.invoke",
            params: plugin::application::Invocation {
                arguments,
                command: command.local,
                context: command.context,
                pane,
                selection_revision,
                buffer,
                buffer_revision,
                view: view_handle,
                model_revision,
                query_revision,
                rows,
            },
        });
        ensure!(
            plugin::Sender::message_fits(&callback)?,
            "Application action is too large; select fewer rows"
        );
        if let Err(error) = instance.sender.try_send(callback) {
            self.plugins.cancellations.insert(command.plugin);
            return Err(error);
        }
        if let Err(error) = instance.sender.try_send(HostMessage::Deadline {
            token: token.clone(),
            after_ms: Some(10000),
        }) {
            // The callback may already be visible to the child; retiring its
            // owner prevents an untracked callback from gaining authority.
            self.plugins.cancellations.insert(command.plugin);
            return Err(error);
        }
        instance.application.requests.insert(token.clone(), capture);
        if let Some((source, action)) = accepted_action {
            let plugin::observation::Source::ViewActions { view } = &source else {
                unreachable!()
            };
            instance
                .application
                .views
                .get_mut(view)
                .unwrap()
                .accepted_actions += 1;
            if let Err(error) = instance
                .application
                .observations
                .record_action(&source, action)
            {
                self.plugins.cancellations.insert(command.plugin);
                return Err(anyhow::anyhow!(error.message));
            }
        }
        Ok(token)
    }
}

impl App {
    /// Shared discovery/admission checks include negotiated row availability.
    /// Snapshot encoding and queue admission remain execution-time checks.
    pub(super) fn plugin_command_preflight(&self, command: &RuntimeCommand) -> Result<()> {
        // Native Stop must remain available while work is busy or cancelling.
        if command.local == "stop" {
            return Ok(());
        }
        let instance = self
            .plugins
            .instances
            .get(&command.plugin)
            .ok_or_else(|| anyhow::anyhow!("plugin command is no longer registered"))?;
        ensure!(
            !self.plugins.cancellations.contains(&command.plugin),
            "Plugin is stopping"
        );
        {
            use plugin::application::CommandContext;
            if command.context == CommandContext::Buffer {
                ensure!(
                    self.active_terminal().is_none()
                        && !self.host_buffer_is_closed(self.active().buffer),
                    "command requires a buffer"
                );
            }
            if command.context == CommandContext::View {
                let view = instance
                    .application
                    .views
                    .values()
                    .find(|view| {
                        view.buffer == self.active().buffer && self.active_terminal().is_none()
                    })
                    .ok_or_else(|| anyhow::anyhow!("command requires an owned application view"))?;
                ensure!(
                    self.plugin_view_actions(command.plugin, view)
                        .is_none_or(|actions| actions.contains(command.local.as_str())),
                    "Application view does not offer this action"
                );
                ensure!(
                    self.plugins.presented_views.get(&self.active_pane)
                        == Some(&(view.buffer, view.revision)),
                    "Application view changed; wait for refresh"
                );
                ensure!(
                    !view.query.as_ref().is_some_and(|query| query.pending)
                        || !instance
                            .application
                            .primary_commands
                            .contains(&command.local),
                    "Application query pending; wait for matching results"
                );
            }
            ensure!(
                instance.application.requests.len() + instance.application.provider_requests
                    < plugin::application::MAX_REQUESTS,
                "application request limit reached"
            );
        }
        Ok(())
    }

    pub(super) fn plugin_command_matches(&self, query: &str) -> Vec<super::CommandMatch<'_>> {
        let query = query.strip_prefix(':').unwrap_or(query);
        let (word, _) = query.split_once(char::is_whitespace).unwrap_or((query, ""));
        let exact = self.plugins.commands.values().find(|c| {
            c.name == word
                || c.alias_name
                    .as_deref()
                    .is_some_and(|name| name.strip_prefix(':') == Some(word))
        });
        self.plugins
            .commands
            .values()
            .filter(|c| {
                if self
                    .plugin_command_presentation(c)
                    .is_some_and(|p| !p.listed)
                {
                    return false;
                }
                // The runtime applicability the invocation itself checks,
                // so a command that would be refused here is not offered.
                if self.plugin_command_preflight(c).is_err() {
                    return false;
                }
                if query.chars().any(char::is_whitespace) && exact.is_some() {
                    return exact.is_some_and(|exact| exact.id == c.id);
                }
                let haystack = format!(
                    "{} {} {} {} editing",
                    c.name,
                    c.alias_name.as_deref().unwrap_or(""),
                    c.description,
                    self.plugin_command_presentation(c)
                        .map_or("", |p| p.label.as_str())
                )
                .to_lowercase();
                query
                    .split_whitespace()
                    .all(|term| haystack.contains(&term.to_lowercase()))
            })
            .map(|command| super::CommandMatch {
                spec: super::MatchedCommandSpec {
                    id: CommandId::Plugin(command.id),
                    name: &command.name,
                    aliases: &[],
                    usage: &command.usage,
                    description: self
                        .plugin_command_presentation(command)
                        .map_or(command.description.as_str(), |p| p.label.as_str()),
                    arguments: if command.arguments.is_empty() {
                        crate::command::CommandArguments::None
                    } else {
                        crate::command::CommandArguments::Required(
                            crate::command::ArgumentKind::FreeText,
                        )
                    },
                },
                name: if word.starts_with("plugin.") {
                    &command.name
                } else {
                    command.palette_name()
                },
                category: crate::command::CommandCategory::Editing,
            })
            .collect()
    }
}

impl App {
    pub(crate) fn plugin_job_feedback(
        &mut self,
        owner: usize,
        action: Option<u64>,
        job: &plugin::application::Job,
        notify: bool,
    ) {
        let Some(message) = job.message.as_deref() else {
            return;
        };
        if matches!(
            job.state,
            plugin::application::JobState::Failed | plugin::application::JobState::OutcomeUnknown
        ) {
            self.mark_action_feedback_failed(action, message);
            if notify {
                self.push_notification(crate::notification::NotificationDraft::new(
                    crate::notification::NotificationSeverity::Error,
                    format!("Plugin {}", self.plugins.instances[&owner].config.id),
                    &job.title,
                    message,
                ));
            }
            self.plugins.presentation_dirty = true;
        } else {
            self.plugin_application_feedback(action, message);
        }
    }

    pub(crate) fn plugin_application_feedback(&mut self, action: Option<u64>, detail: &str) {
        if self.update_action_feedback(action, detail) {
            self.plugins.presentation_dirty = true;
        }
    }

    pub(crate) fn plugin_completion_feedback(
        &mut self,
        action: Option<u64>,
        token: &str,
        code: &str,
        message: &str,
    ) {
        if code == "applied" {
            let detail = format!("Plugin invocation {token} applied");
            self.update_action_feedback(action, &detail);
            self.status(detail);
        } else {
            self.mark_action_feedback_failed(action, message);
            let class = if matches!(code, "stale" | "closed" | "read_only") {
                super::FailureClass::Protective
            } else {
                super::FailureClass::Fault
            };
            self.failure_from(
                class,
                "Plugins",
                "Plugin result rejected",
                format!("Plugin invocation {token}: {message}"),
            );
        }
    }

    pub(crate) fn plugin_stopped_feedback(
        &mut self,
        action: Option<u64>,
        message: String,
        requested: bool,
    ) {
        self.mark_action_feedback_failed(action, &message);
        if requested {
            self.status(&message);
            self.info_from("Plugins", "Plugin stopped", message);
        } else {
            self.error_from("Plugins", "Plugin stopped", message);
        }
    }
}
