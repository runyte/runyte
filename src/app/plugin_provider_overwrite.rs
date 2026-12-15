// SPDX-License-Identifier: MPL-2.0

//! Host-owned approval for one captured best-effort remote overwrite.

use super::App;
use crate::{
    input::{InputEvent, KeyStroke},
    plugin::application::CapturedContext,
};

pub(crate) struct ProviderOverwrite {
    job: String,
    buffer: usize,
    expected_revision: u64,
    context: CapturedContext,
    label: String,
    atomic_replace: bool,
}

impl ProviderOverwrite {
    /// The request this surface decides: its job, document and revision,
    /// and the context it was captured in. Not the context's foreground
    /// generation or action, which every key renews.
    pub(super) fn identity(&self) -> String {
        format!(
            "{} {} {} {}",
            self.job,
            self.buffer,
            self.expected_revision,
            super::control_input::captured_identity(&self.context)
        )
    }

    pub(super) fn message(&self, accept: &str, cancel: &str) -> String {
        let replacement = if self.atomic_replace {
            "Replacement is atomic, but changes made remotely since the saved version was read can still be overwritten."
        } else {
            "Replacement is not atomic. Changes made remotely since the saved version was read can be overwritten, and a failed write can leave partial content."
        };
        format!(
            "Overwrite {} with the captured Runyte text?\nThis provider cannot guarantee conditional writes.\n{replacement}\n{accept} confirms.\n{cancel} cancels.",
            self.label
        )
    }
}

pub(crate) struct ProviderOverwriteDecision {
    pub job: String,
    /// Present only after a fresh physical acceptance accepted the surface.
    pub context: Option<CapturedContext>,
}

impl App {
    pub(super) fn provider_ui_owner(&self) -> Option<crate::keymap::ui::Owner> {
        use crate::keymap::ui::Owner;
        if self.context_overlay_active() || self.macro_replay.is_some() {
            return None;
        }
        if self.plugins.provider_reload.is_some() {
            Some(Owner::ProviderReload)
        } else if self.plugins.provider_overwrite.is_some() {
            Some(Owner::ProviderOverwrite)
        } else {
            None
        }
    }

    pub(super) fn provider_accept_key(&self, key: KeyStroke) -> bool {
        self.provider_ui_owner().is_some_and(|owner| {
            self.control_action(owner, key) == Some(crate::keymap::ui::Action::Accept)
        })
    }

    pub(super) fn provider_repeat_suppressed(&self, key: KeyStroke) -> bool {
        use crate::{
            input::{KeyCode, Modifiers},
            keymap::ui::{Action, Owner},
        };
        self.provider_accept_key(key)
            // Read alone, as a held key after a dropped prefix would be.
            || self
                .provider_ui_owner()
                .is_some_and(|owner| self.control_lookup(owner, key) == Some(Action::Accept))
            || (self.provider_ui_owner() == Some(Owner::ProviderReload)
                && key == KeyStroke::new(KeyCode::Enter, Modifiers::NONE)
                && self.keymap.leader() == key
                && !self
                    .keymap
                    .ui()
                    .explicitly_configured(Owner::ProviderReload, Action::Cancel)
                && !self
                    .keymap
                    .ui()
                    .explicitly_configured(Owner::ProviderReload, Action::Accept))
    }

    /// Notes that the open provider surface read a key, so that its
    /// captured context continues: a prefix the router holds is input the
    /// surface consumed.
    pub(super) fn continue_provider_context(&mut self) {
        let generation = self.plugins.foreground_generation;
        if let Some(surface) = self.plugins.provider_overwrite.as_mut() {
            surface.context.foreground = generation;
        }
        self.continue_provider_reload_context(generation);
    }

    /// Runs one action of the open provider surface.
    pub(super) fn provider_step(&mut self, action: Option<crate::keymap::ui::Action>) {
        if self.plugins.provider_reload.is_some() {
            self.provider_reload_step(action);
        } else {
            self.provider_overwrite_step(action);
        }
    }

    pub(super) fn retain_provider_overwrite_after_repeat(&mut self) {
        if let Some(surface) = self.plugins.provider_overwrite.as_mut() {
            surface.context.foreground = self.plugins.foreground_generation;
        }
    }

    pub(crate) fn show_provider_overwrite(
        &mut self,
        job: String,
        buffer: usize,
        expected_revision: u64,
        context: CapturedContext,
        label: String,
        atomic_replace: bool,
    ) -> anyhow::Result<()> {
        self.sync_provider_overwrite();
        self.plugin_foreground(&context)
            .map_err(|error| anyhow::anyhow!(error.message))?;
        anyhow::ensure!(
            self.recording_macro.is_none() && self.macro_replay.is_none(),
            "Remote overwrite confirmation requires input outside a macro"
        );
        anyhow::ensure!(
            context.buffer == buffer
                && context.terminal.is_none()
                && buffer < self.buffers.len()
                && !self.host_buffer_is_closed(buffer)
                && self.buffers[buffer].provider().is_some()
                && self.buffers[buffer].revision() == expected_revision,
            "Remote overwrite target changed"
        );
        anyhow::ensure!(
            !self.plugin_has_input_surface() && self.plugins.provider_overwrite_decision.is_none(),
            "An input surface or previous overwrite decision is pending"
        );
        anyhow::ensure!(
            crate::plugin::provider::safe_text(&job, 256)
                && crate::plugin::provider::safe_text(&label, 160),
            "Invalid remote overwrite label"
        );
        self.note_control_opened();
        self.plugins.provider_overwrite = Some(ProviderOverwrite {
            job,
            buffer,
            expected_revision,
            context,
            label,
            atomic_replace,
        });
        self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
        self.plugins.presentation_dirty = true;
        self.status("Review the remote overwrite before continuing");
        Ok(())
    }

    pub(crate) fn sync_provider_overwrite(&mut self) {
        let Some(surface) = self.plugins.provider_overwrite.take() else {
            return;
        };
        // Taking our own surface out makes the shared input-owner check include
        // every competing native/plugin surface without treating us as a conflict.
        let valid = self.recording_macro.is_none()
            && self.macro_replay.is_none()
            && self.plugin_foreground(&surface.context).is_ok()
            && surface.context.terminal.is_none()
            && surface.buffer < self.buffers.len()
            && !self.host_buffer_is_closed(surface.buffer)
            && self.buffers[surface.buffer].provider().is_some()
            && self.buffers[surface.buffer].revision() == surface.expected_revision
            && !self.has_input_overlay()
            && self.mode != super::Mode::Command;
        if valid {
            self.plugins.provider_overwrite = Some(surface);
        } else {
            self.plugins.provider_overwrite_decision = Some(ProviderOverwriteDecision {
                job: surface.job,
                context: None,
            });
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            self.plugins.presentation_dirty = true;
        }
    }

    pub(crate) fn clear_provider_overwrite(&mut self, job: &str) {
        if self
            .plugins
            .provider_overwrite
            .as_ref()
            .is_some_and(|surface| surface.job == job)
        {
            self.plugins.provider_overwrite = None;
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            self.plugins.presentation_dirty = true;
        }
        if self
            .plugins
            .provider_overwrite_decision
            .as_ref()
            .is_some_and(|decision| decision.job == job)
        {
            self.plugins.provider_overwrite_decision = None;
        }
    }

    pub(crate) fn take_provider_overwrite_decisions(&mut self) -> Vec<ProviderOverwriteDecision> {
        self.plugins
            .provider_overwrite_decision
            .take()
            .into_iter()
            .collect()
    }

    /// Only the physical frontend input entry point calls this method.
    pub(super) fn handle_provider_overwrite_input(&mut self, input: InputEvent) {
        let action = match input {
            InputEvent::Key(key) => {
                self.control_lookup(crate::keymap::ui::Owner::ProviderOverwrite, key)
            }
            _ => None,
        };
        self.provider_overwrite_step(action);
    }

    /// Runs one action of the overwrite surface; any input it reads, an
    /// action or not, continues its captured context.
    pub(super) fn provider_overwrite_step(&mut self, action: Option<crate::keymap::ui::Action>) {
        let Some(mut surface) = self.plugins.provider_overwrite.take() else {
            return;
        };
        let accepted = action == Some(crate::keymap::ui::Action::Accept);
        let cancelled = action == Some(crate::keymap::ui::Action::Cancel);
        // Input consumed by the surface continues its context. A semantic
        // command bypassing this owner changes the generation and cancels it.
        surface.context.foreground = self.plugins.foreground_generation;
        if accepted || cancelled {
            surface.context.action = self.active_action_id;
            self.plugins.provider_overwrite_decision = Some(ProviderOverwriteDecision {
                job: surface.job,
                context: accepted.then_some(surface.context),
            });
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            self.plugins.presentation_dirty = true;
        } else {
            self.plugins.provider_overwrite = Some(surface);
        }
    }
}
