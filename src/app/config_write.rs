// SPDX-License-Identifier: MPL-2.0

//! Writing the effective configuration out as a complete YAML file.
//!
//! What is written is the saved configuration, [`App::persisted_config`],
//! rather than the running one. The two differ only for a setting read before
//! the editor existed and changed since: the running editor keeps its launch
//! value, but the file should carry the choice that was made, or writing it
//! back over the loaded file would quietly undo that choice.
//!
//! The `keys` section is written inline, as the explicit assignments the
//! configuration has; built-in keys are not repeated. Custom themes are
//! written as files of their own beside the configuration file, in
//! `themes.d`, and the preset `keys.preset` names in `presets.d`.

use std::path::PathBuf;

use super::App;
use crate::settings::{SettingError, write_config};

impl App {
    pub(super) fn export_keymap(&mut self, path: Option<PathBuf>) {
        let Some(target) = path.map(|p| self.resolve_working_path(p)).or_else(|| {
            self.default_config_target
                .as_ref()
                .map(|p| p.with_file_name("keymap.yaml"))
        }) else {
            self.action_failed("no configuration directory is known; give :keymap-export a path");
            return;
        };
        let format = crate::keymap::table_section::Format::of(&self.config);
        let source = match crate::keymap::export::yaml_in(&self.keymap, format) {
            Ok(source) => source,
            Err(error) => {
                self.action_failed(format!("keymap export failed: {error}"));
                return;
            }
        };
        match crate::settings::write_new_fragment(&target, &source) {
            Ok(()) => self.status(format!("wrote keymap to {}", target.display())),
            Err(SettingError::AlreadyExists(path)) => self.action_warning(
                "Keymap not written",
                format!("{} already exists · choose another path", path.display()),
            ),
            Err(error) => self.error_from("Runyte", "Keymap export failed", error.to_string()),
        }
    }

    /// Writes the configuration to `path`, or to the per-user configuration
    /// file when no path is given. An existing file is kept unless `replace`.
    pub(super) fn write_configuration(&mut self, path: Option<PathBuf>, replace: bool) {
        let Some(target) = path
            .map(|path| self.resolve_working_path(path))
            .or_else(|| self.default_config_target.clone())
        else {
            self.action_failed(
                "no configuration directory is known; set XDG_CONFIG_HOME or HOME, or give :write-config a path",
            );
            return;
        };
        match write_config(&target, &self.persisted_config, replace) {
            Ok(written) => {
                let beside = written.len().saturating_sub(1);
                let directories = [
                    crate::config::THEMES_DIRECTORY,
                    crate::config::PRESETS_DIRECTORY,
                ]
                .into_iter()
                .filter(|directory| {
                    written.iter().any(|path| {
                        path.parent()
                            .is_some_and(|parent| parent.ends_with(directory))
                    })
                })
                .collect::<Vec<_>>();
                self.status(if beside == 0 {
                    format!("wrote configuration to {}", target.display())
                } else {
                    format!(
                        "wrote configuration to {} and {beside} file{} beside it in {}",
                        target.display(),
                        if beside == 1 { "" } else { "s" },
                        directories.join(" and "),
                    )
                })
            }
            Err(SettingError::AlreadyExists(path)) => self.action_warning(
                "Configuration not written",
                format!(
                    "{} already exists · :write-config! replaces it",
                    path.display()
                ),
            ),
            Err(error) => {
                self.error_from("Runyte", "Configuration write failed", error.to_string())
            }
        }
    }
}
