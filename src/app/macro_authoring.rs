// SPDX-License-Identifier: MPL-2.0
//! Lossless persistence and discovery of recorded and configured macros.
use super::App;
use crate::{keymap::macros, settings::SettingError};

impl App {
    pub(super) fn save_macro(&mut self, argument: &str) {
        let result = (|| -> Result<(std::path::PathBuf, String), String> {
            let (name, register) = macros::save_arguments(argument)?;
            let register = register
                .or(self.last_recorded_macro)
                .ok_or("no completed macro recording; give a recorded register")?;
            if self.recording_macro == Some(register) {
                return Err("stop recording the macro before saving it".into());
            }
            let inputs = self
                .macros
                .get(&register)
                .ok_or_else(|| format!("no macro recorded in register {register:?}"))?;
            let definition = macros::recorded_definition(inputs)?;
            let target = self
                .config_path
                .as_ref()
                .or(self.default_config_target.as_ref())
                .and_then(|path| path.parent())
                .ok_or("no configuration directory is known")?
                .join(crate::config::MACROS_DIRECTORY)
                .join(format!("{name}.yaml"));
            let source = serde_yaml::to_string(&definition.yaml()).map_err(|e| e.to_string())?;
            Ok((target, source))
        })();
        let (target, source) = match result {
            Ok(value) => value,
            Err(error) => {
                self.action_failed(error);
                return;
            }
        };
        match crate::settings::write_new_fragment(&target, &source) {
            Ok(()) => self.status(format!(
                "wrote macro to {} · :config-reload makes it available",
                target.display()
            )),
            Err(SettingError::AlreadyExists(path)) => self.action_warning(
                "Macro not written",
                format!("{} already exists · choose another name", path.display()),
            ),
            Err(error) => self.error_from("Runyte", "Macro save failed", error.to_string()),
        }
    }
}

impl App {
    fn recorded_macro_definition(&self, register: char) -> Result<macros::Definition, String> {
        if self.recording_macro == Some(register) {
            return Err("stop recording the macro before copying or saving it".into());
        }
        let inputs = self
            .macros
            .get(&register)
            .ok_or_else(|| format!("no macro recorded in register {register:?}"))?;
        macros::recorded_definition(inputs)
    }

    pub(super) fn copy_macro(&mut self, argument: Option<&str>) {
        let result = (|| -> Result<String, String> {
            let (name, definition) = match macros::copy_arguments(argument)? {
                macros::CopySelection::Configured(name) => {
                    let definition = self
                        .keymap
                        .macros
                        .get(&name)
                        .ok_or_else(|| format!("unknown configured macro {name:?}"))?;
                    (name, definition.clone())
                }
                macros::CopySelection::Recorded { register, name } => {
                    let register = register
                        .or(self.last_recorded_macro)
                        .ok_or("no completed macro recording")?;
                    (
                        name.unwrap_or_else(|| macros::recording_name(register)),
                        self.recorded_macro_definition(register)?,
                    )
                }
            };
            macros::definition_yaml(&name, &definition)
        })();
        match result {
            Ok(yaml) => match self.ports.clipboard().write(&yaml) {
                Ok(()) => self.status("Copied macro as YAML"),
                Err(error) => self.action_failed(error.to_string()),
            },
            Err(error) => self.action_failed(error),
        }
    }

    pub(super) fn open_macro_list(&mut self) {
        use super::{ListAction, ListPicker, PickerItem};
        let mut items = Vec::new();
        let mut actions = Vec::new();
        let mut registers = self.macros.keys().copied().collect::<Vec<_>>();
        registers.sort_unstable_by_key(|register| {
            (*register != super::DEFAULT_MACRO_REGISTER, *register)
        });
        for register in registers {
            let label = macros::register_selector(register);
            let keys = self
                .recorded_macro_definition(register)
                .map(|definition| macros::print(&definition.keys))
                .unwrap_or_else(|error| format!("Unavailable: {error}"));
            let description = if register == super::DEFAULT_MACRO_REGISTER {
                "Default recording"
            } else {
                "Recorded macro"
            };
            let detail = format!("{keys} · {description} · recorded");
            let preview = format!(
                "Name: {label}\nKeys: {keys}\nDescription: {description}\nSource: recorded\n"
            );
            items.push(PickerItem::new(label, detail, actions.len()).with_preview(preview));
            actions.push(ListAction::Macro(register));
        }
        for (name, definition) in &self.keymap.macros {
            let keys = macros::print(&definition.keys);
            let description = definition.description.as_deref().unwrap_or("—");
            let source = self
                .config
                .key_sources
                .location(&["macros".into(), name.clone()])
                .map(|location| {
                    let kind = if location
                        .file
                        .parent()
                        .and_then(|p| p.file_name())
                        .is_some_and(|name| name == crate::config::MACROS_DIRECTORY)
                    {
                        "macros.d"
                    } else {
                        "config"
                    };
                    format!("{kind}: {}", location.file.display())
                })
                .unwrap_or_else(|| "config".into());
            let preview = format!(
                "Name: {name}\nKeys: {keys}\nDescription: {description}\nSource: {source}\n"
            );
            items.push(
                PickerItem::new(
                    name,
                    format!("{keys} · {description} · {source}"),
                    actions.len(),
                )
                .with_preview(preview),
            );
            actions.push(ListAction::ConfiguredMacro(name.clone()));
        }
        if items.is_empty() {
            self.status("no macros recorded or configured");
            return;
        }
        self.list_actions = actions;
        self.settings_view = None;
        self.list = Some(
            ListPicker::new("Macros", items)
                .as_manager("replay", "Tab", "actions")
                .with_preview("Macro"),
        );
        self.list.as_mut().unwrap().show_preview = true;
    }

    pub(super) fn open_macro_actions(&mut self, selected: super::ListAction) {
        use super::{ListAction, ListPicker, PickerItem};
        let (selector, register) = match selected {
            ListAction::Macro(register) => (macros::register_selector(register), Some(register)),
            ListAction::ConfiguredMacro(name) => (name, None),
            _ => return,
        };
        let mut items = vec![PickerItem::new("Copy as YAML", "keys.macros entry", 0)];
        let mut actions = vec![ListAction::CopyMacro(selector)];
        if let Some(register) = register {
            items.push(PickerItem::new(
                "Save recording",
                "Choose a name in :macro-save",
                actions.len(),
            ));
            actions.push(ListAction::SaveMacro(register));
        }
        items.push(PickerItem::new("Back to macros", "", actions.len()));
        actions.push(ListAction::MacroListBack);
        self.list_actions = actions;
        self.list = Some(ListPicker::new("Macro actions", items).as_choice("choose"));
    }
}
