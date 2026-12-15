// SPDX-License-Identifier: MPL-2.0

//! Typed, presentation-neutral editor settings and conservative YAML writes.
//!
//! This module deliberately does not round-trip YAML through `serde_yaml`.
//! The configuration file is user-authored text, so changing one supported
//! scalar must leave comments, unknown fields, ordering, quoting elsewhere,
//! and line endings alone. Documents using YAML features that cannot be
//! patched with that guarantee are rejected before any file is written.
//!
//! [`write_config`] is the one exception: it writes a whole new document
//! from the effective configuration, which is why it refuses to replace an
//! existing file unless asked to.

use std::{
    collections::HashSet,
    error::Error,
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    config::{
        Config, DEFAULT_THEME, ExplorerSort, IndentStyle, MAX_GIT_REFRESH_INTERVAL_SECONDS,
        MAX_IDLE_RETIREMENT_MINUTES, RunMode, SessionStripVisibility,
    },
    syntax::{Scope, Span},
};

use unicode_width::UnicodeWidthStr;

pub const SETTINGS_BUFFER_NAME: &str = "[config]";
const COLUMN_GAP: &str = "  ";

/// A stable identity shared by configuration discovery and persistence.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SettingId {
    KeysPreset,
    EditorPaneStyle,
    EditorLineNumbers,
    EditorRelativeLineNumbers,
    EditorTabWidth,
    EditorIndent,
    EditorAutoClose,
    EditorSmartNewline,
    EditorScrollOffset,
    EditorMotionRepeatMultiplier,
    EditorShowHiddenFiles,
    EditorDirectoryTreeWidth,
    EditorExplorerSort,
    EditorExplorerDetails,
    EditorSoftWrap,
    EditorAlwaysWrapRenderedMarkdown,
    EditorRenderWhitespace,
    FocusEnabled,
    FocusInactiveTheme,
    EditorZenWidth,
    EditorHardWrapWidth,
    EditorScratchMarkdown,
    EditorTrimTrailingWhitespace,
    EditorMouse,
    EditorFontSize,
    EditorWordCompletion,
    EditorWordCompletionMinimum,
    EditorFastPaneKeys,
    EditorSelectingMotions,
    EditorCommandModeDim,
    EditorTerminalThemeColors,
    EditorNativeCursor,
    EditorPreviewThemeColors,
    EditorAutoCloseTerminal,
    TerminalScrollbackLines,
    RunMode,
    SessionStrip,
    WorkspaceIdleRetirementMinutes,
    Theme,
    LspEnable,
    GitRefreshIntervalSeconds,
    NotificationsHistoryLimit,
}

/// A setting value after parsing, independent of a menu or frontend widget.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SettingValue {
    PaneStyle(crate::config::PaneStyle),
    KeyPreset(KeyPreset),
    Boolean(bool),
    Integer(usize),
    RunMode(RunMode),
    SessionStrip(SessionStripVisibility),
    ExplorerSort(ExplorerSort),
    Indent(IndentStyle),
    Text(String),
    SameAsMainTheme,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingType {
    PaneStyle,
    KeyPreset,
    Boolean,
    Integer {
        minimum: usize,
        maximum: usize,
    },
    Theme,
    RunMode,
    SessionStrip,
    ExplorerSort,
    Indent,
    /// An unrestricted string entered directly rather than chosen from a list.
    Text,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreviewPolicy {
    Immediate,
    /// Applied to the running editor when saved, without a preview while
    /// choosing, because applying it is not instant: a key preset recompiles
    /// and, the first time, verifies the whole keymap.
    OnSave,
    RestartRequired,
}

/// The key bindings a configuration starts from: `keys.preset`.
///
/// `editor.grammar` names the input interpreter, which is Runyte's for every
/// preset; a preset is the set of modes and bindings that interpreter runs.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum KeyPreset {
    #[default]
    Runyte,
    /// Vim-style keys layered under the person's own.
    Vim,
    /// `null`: only the person's own keys. The settings page shows it when it
    /// is configured, but does not offer it otherwise: it needs a `bind` that
    /// the page cannot write.
    Null,
    /// The file `presets.d/<name>.yaml` beside the configuration.
    File(String),
}

impl KeyPreset {
    pub const ALL: &'static [Self] = &[Self::Runyte, Self::Vim];

    pub fn name(&self) -> &str {
        match self {
            Self::Runyte => "runyte",
            Self::Vim => "vim",
            Self::Null => "null",
            Self::File(name) => name,
        }
    }

    fn configured(config: &Config) -> Self {
        let preset = config.keys.as_ref().and_then(|keys| keys.get("preset"));
        match preset {
            Some(serde_yaml::Value::Null) => Self::Null,
            Some(serde_yaml::Value::String(name)) => match name.as_str() {
                "runyte" => Self::Runyte,
                "vim" => Self::Vim,
                // Also one that is missing, so the page says what is set.
                name => Self::File(name.to_owned()),
            },
            _ => Self::Runyte,
        }
    }

    /// What the settings page offers for `config`.
    pub fn choices(config: &Config) -> Vec<Self> {
        let mut choices = Self::ALL.to_vec();
        choices.extend(config.preset_names.iter().cloned().map(Self::File));
        let configured = Self::configured(config);
        if !choices.contains(&configured) {
            choices.push(configured);
        }
        choices
    }
}

impl fmt::Display for KeyPreset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PersistencePolicy {
    ConfigFile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettingDescriptor {
    pub id: SettingId,
    pub key: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub value_type: SettingType,
    pub preview: PreviewPolicy,
    pub persistence: PersistencePolicy,
}

const DESCRIPTORS: &[SettingDescriptor] = &[
    SettingDescriptor {
        id: SettingId::KeysPreset,
        key: "keys.preset",
        title: "Key preset",
        description: "The keys to start from: Runyte's, Vim-style, or a preset in presets.d",
        value_type: SettingType::KeyPreset,
        preview: PreviewPolicy::OnSave,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorPaneStyle,
        key: "editor.pane_style",
        title: "Pane style",
        description: "Full frames or compact title strips with shared separators",
        value_type: SettingType::PaneStyle,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorLineNumbers,
        key: "editor.line_numbers",
        title: "Line numbers",
        description: "Show line numbers beside editable buffers",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorRelativeLineNumbers,
        key: "editor.relative_line_numbers",
        title: "Relative line numbers",
        description: "Show distances from each pane's cursor, keeping its line number absolute",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorTabWidth,
        key: "editor.tab_width",
        title: "Tab width",
        description: "Display and indentation width of a tab (press Tab to add language overrides)",
        value_type: SettingType::Integer {
            minimum: 1,
            maximum: 16,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorIndent,
        key: "editor.indent",
        title: "Indent style",
        description: "Use spaces or tabs for new indentation (press Tab to add language overrides)",
        value_type: SettingType::Indent,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorAutoClose,
        key: "editor.auto_close",
        title: "Auto-close brackets and quotes",
        description: "Pair typed brackets and quotes in Insert mode",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorSmartNewline,
        key: "editor.smart_newline",
        title: "Smart newline",
        description: "Add syntax indentation, continue Markdown lists, and align Tab below lists",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorScrollOffset,
        key: "editor.scroll_offset",
        title: "Scroll offset",
        description: "Rows kept visible above and below the cursor",
        value_type: SettingType::Integer {
            minimum: 0,
            maximum: 100,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorMotionRepeatMultiplier,
        key: "editor.motion_repeat_multiplier",
        title: "Held-motion speed",
        description: "Cursor motions dispatched for each held-key repeat",
        value_type: SettingType::Integer {
            minimum: 1,
            maximum: 10,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorDirectoryTreeWidth,
        key: "editor.directory_tree_width",
        title: "Directory tree width",
        description: "Preferred sidebar width in terminal columns",
        value_type: SettingType::Integer {
            minimum: 12,
            maximum: 240,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorShowHiddenFiles,
        key: "editor.show_hidden_files",
        title: "Hidden files",
        description: "Show dotfiles in the explorer, finder, and search",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorExplorerSort,
        key: "editor.explorer_sort",
        title: "Explorer order",
        description: "Order an explorer lists entries in, directories first",
        value_type: SettingType::ExplorerSort,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorExplorerDetails,
        key: "editor.explorer_details",
        title: "Explorer details",
        description: "Show mode, owner, size, and time beside each row",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorSoftWrap,
        key: "editor.soft_wrap",
        title: "Soft wrap",
        description: "Wrap long visual lines without changing the buffer",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorAlwaysWrapRenderedMarkdown,
        key: "editor.always_wrap_rendered_markdown",
        title: "Always wrap rendered Markdown",
        description: "Wrap rendered Markdown; when off, follow general soft wrap",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorRenderWhitespace,
        key: "editor.render_whitespace",
        title: "Whitespace markers",
        description: "Show spaces, tabs, and line terminators",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::FocusEnabled,
        key: "focus.enabled",
        title: "Focus mode",
        description: "Fade text away from the cursor and in inactive panes",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::FocusInactiveTheme,
        key: "focus.inactive_theme",
        title: "Inactive pane theme",
        description: "Applies when focus mode is enabled",
        value_type: SettingType::Theme,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorZenWidth,
        key: "editor.zen_width",
        title: "Zen width",
        description: "Maximum text width of the centered zen viewport",
        value_type: SettingType::Integer {
            minimum: 1,
            maximum: 1000,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorHardWrapWidth,
        key: "editor.hard_wrap_width",
        title: "Hard wrap width",
        description: "Default character width for hard-wrap and reflow",
        value_type: SettingType::Integer {
            minimum: 1,
            maximum: 1000,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorScratchMarkdown,
        key: "editor.scratch_markdown",
        title: "Markdown scratchpad",
        description: "Reflow and render the pathless scratch buffer as Markdown",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorTrimTrailingWhitespace,
        key: "editor.trim_trailing_whitespace",
        title: "Trim trailing whitespace",
        description: "Remove spaces and tabs at line ends when saving text files",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorMouse,
        key: "editor.mouse",
        title: "Mouse capture",
        description: "Enable terminal mouse selection, scrolling, and pane resizing",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::RestartRequired,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorFontSize,
        key: "editor.font_size",
        title: "Window font size",
        description: "Native window font size in logical pixels; reopen the window to apply",
        value_type: SettingType::Integer {
            minimum: 8,
            maximum: 48,
        },
        preview: PreviewPolicy::RestartRequired,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorWordCompletion,
        key: "editor.word_completion",
        title: "Word completion",
        description: "Suggest words already open elsewhere in the workspace",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorWordCompletionMinimum,
        key: "editor.word_completion_minimum",
        title: "Word completion trigger length",
        description: "Prefix length before word candidates appear",
        value_type: SettingType::Integer {
            minimum: 1,
            maximum: 32,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorFastPaneKeys,
        key: "editor.fast_pane_keys",
        title: "Fast pane keys",
        description: "Move between panes with Ctrl-h/j/k/l, without entering the window prefix",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorSelectingMotions,
        key: "editor.selecting_motions",
        title: "Selecting motions",
        description: "Let word and find motions select what they cross, as in Helix",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorCommandModeDim,
        key: "editor.command_mode_dim",
        title: "Command mode dim",
        description: "Gray out pane text while a command prompt is open",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorTerminalThemeColors,
        key: "editor.terminal_theme_colors",
        title: "Terminal theme colors",
        description: "Use the active theme for terminal ANSI colours",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorNativeCursor,
        key: "editor.native_cursor",
        title: "Native cursor",
        description: "Use the cursor of the terminal Runyte runs in; the desktop window ignores this",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorPreviewThemeColors,
        key: "editor.preview_theme_colors",
        title: "Preview theme colors",
        description: "Use the active theme for documents shown by :preview",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::TerminalScrollbackLines,
        key: "terminal.scrollback_lines",
        title: "Terminal scrollback lines",
        description: "History rows per terminal; 0 disables history, existing reviews stay intact",
        value_type: SettingType::Integer {
            minimum: 0,
            maximum: crate::config::MAX_TERMINAL_SCROLLBACK_LINES,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::EditorAutoCloseTerminal,
        key: "editor.auto_close_terminal",
        title: "Auto close terminal",
        description: "Forget terminal output on future program exits",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::RunMode,
        key: "mode",
        title: "Mode",
        description: "Default launches to editor, ide, or mux mode",
        value_type: SettingType::RunMode,
        preview: PreviewPolicy::RestartRequired,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::SessionStrip,
        key: "workspace.session_strip",
        title: "Session strip",
        description: "Show running persistent sessions automatically, always, or never",
        value_type: SettingType::SessionStrip,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::WorkspaceIdleRetirementMinutes,
        key: "workspace.idle_retirement_minutes",
        title: "Workspace idle retirement",
        description: "Minutes a clean unattached host lives; zero keeps it",
        value_type: SettingType::Integer {
            minimum: 0,
            maximum: MAX_IDLE_RETIREMENT_MINUTES,
        },
        // The host reads this each time it considers retiring, so a change
        // takes effect without restarting the very host it governs.
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::Theme,
        key: "theme",
        title: "Theme",
        description: "Named color theme used by the editor",
        value_type: SettingType::Theme,
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::LspEnable,
        key: "lsp.enable",
        title: "Language servers",
        description: "Start configured language servers for semantic features",
        value_type: SettingType::Boolean,
        preview: PreviewPolicy::RestartRequired,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::GitRefreshIntervalSeconds,
        key: "git.refresh_interval_seconds",
        title: "Git automatic refresh interval",
        description: "Minimum refresh spacing and maximum visible staleness; zero disables automatic refresh",
        value_type: SettingType::Integer {
            minimum: 0,
            maximum: MAX_GIT_REFRESH_INTERVAL_SECONDS,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
    SettingDescriptor {
        id: SettingId::NotificationsHistoryLimit,
        key: "notifications.history_limit",
        title: "Notification history",
        description: "Newest workspace notifications retained in memory",
        value_type: SettingType::Integer {
            minimum: crate::notification::MIN_HISTORY_LIMIT,
            maximum: crate::notification::MAX_HISTORY_LIMIT,
        },
        preview: PreviewPolicy::Immediate,
        persistence: PersistencePolicy::ConfigFile,
    },
];

impl SettingId {
    pub const ALL: &'static [Self] = &[
        Self::KeysPreset,
        Self::EditorPaneStyle,
        Self::EditorLineNumbers,
        Self::EditorRelativeLineNumbers,
        Self::EditorTabWidth,
        Self::EditorIndent,
        Self::EditorAutoClose,
        Self::EditorSmartNewline,
        Self::EditorScrollOffset,
        Self::EditorMotionRepeatMultiplier,
        Self::EditorDirectoryTreeWidth,
        Self::EditorShowHiddenFiles,
        Self::EditorExplorerSort,
        Self::EditorExplorerDetails,
        Self::EditorSoftWrap,
        Self::EditorAlwaysWrapRenderedMarkdown,
        Self::EditorRenderWhitespace,
        Self::FocusEnabled,
        Self::FocusInactiveTheme,
        Self::EditorZenWidth,
        Self::EditorHardWrapWidth,
        Self::EditorScratchMarkdown,
        Self::EditorTrimTrailingWhitespace,
        Self::EditorMouse,
        Self::EditorFontSize,
        Self::EditorWordCompletion,
        Self::EditorWordCompletionMinimum,
        Self::EditorFastPaneKeys,
        Self::EditorSelectingMotions,
        Self::EditorCommandModeDim,
        Self::EditorTerminalThemeColors,
        Self::EditorNativeCursor,
        Self::EditorPreviewThemeColors,
        Self::TerminalScrollbackLines,
        Self::EditorAutoCloseTerminal,
        Self::RunMode,
        Self::SessionStrip,
        Self::WorkspaceIdleRetirementMinutes,
        Self::Theme,
        Self::LspEnable,
        Self::GitRefreshIntervalSeconds,
        Self::NotificationsHistoryLimit,
    ];

    /// The settings an explorer's own keys and its `Tab` list change, in the
    /// order that list offers them.
    ///
    /// They are grouped here rather than recognised one at a time because
    /// every one of them has to reach the open listings when it changes,
    /// whoever changed it.
    pub const EXPLORER: &'static [Self] = &[
        Self::EditorShowHiddenFiles,
        Self::EditorExplorerDetails,
        Self::EditorExplorerSort,
    ];

    pub fn descriptor(self) -> &'static SettingDescriptor {
        DESCRIPTORS
            .iter()
            .find(|descriptor| descriptor.id == self)
            .expect("every setting identity has one descriptor")
    }

    /// The value written in the typed configuration model.
    ///
    /// This is intentionally not named `current_value`: runtime theme
    /// selection is session state and can differ from persisted YAML.
    /// A settings frontend must obtain those effective values from `App`.
    pub fn configured_value(self, config: &Config) -> SettingValue {
        match self {
            Self::KeysPreset => SettingValue::KeyPreset(KeyPreset::configured(config)),
            Self::EditorLineNumbers => SettingValue::Boolean(config.editor.line_numbers),
            Self::EditorRelativeLineNumbers => {
                SettingValue::Boolean(config.editor.relative_line_numbers)
            }
            Self::EditorTabWidth => SettingValue::Integer(config.editor.tab_width),
            Self::EditorPaneStyle => SettingValue::PaneStyle(config.editor.pane_style),
            Self::EditorIndent => SettingValue::Indent(config.editor.indent),
            Self::EditorAutoClose => SettingValue::Boolean(config.editor.auto_close),
            Self::EditorSmartNewline => SettingValue::Boolean(config.editor.smart_newline),
            Self::EditorScrollOffset => SettingValue::Integer(config.editor.scroll_offset),
            Self::EditorMotionRepeatMultiplier => {
                SettingValue::Integer(config.editor.motion_repeat_multiplier)
            }
            Self::EditorDirectoryTreeWidth => {
                SettingValue::Integer(config.editor.directory_tree_width)
            }
            Self::EditorShowHiddenFiles => SettingValue::Boolean(config.editor.show_hidden_files),
            Self::EditorSoftWrap => SettingValue::Boolean(config.editor.soft_wrap),
            Self::EditorAlwaysWrapRenderedMarkdown => {
                SettingValue::Boolean(config.editor.always_wrap_rendered_markdown)
            }
            Self::EditorRenderWhitespace => SettingValue::Boolean(config.editor.render_whitespace),
            Self::FocusEnabled => SettingValue::Boolean(config.focus.enabled),
            Self::FocusInactiveTheme => config
                .focus
                .inactive_theme
                .clone()
                .map(SettingValue::Text)
                .unwrap_or(SettingValue::SameAsMainTheme),
            Self::EditorZenWidth => SettingValue::Integer(config.editor.zen_width),
            Self::EditorHardWrapWidth => SettingValue::Integer(config.editor.hard_wrap_width),
            Self::EditorScratchMarkdown => SettingValue::Boolean(config.editor.scratch_markdown),
            Self::EditorTrimTrailingWhitespace => {
                SettingValue::Boolean(config.editor.trim_trailing_whitespace)
            }
            Self::EditorFontSize => SettingValue::Integer(config.editor.font_size),
            Self::EditorMouse => SettingValue::Boolean(config.editor.mouse),
            Self::EditorWordCompletion => SettingValue::Boolean(config.editor.word_completion),
            Self::EditorWordCompletionMinimum => {
                SettingValue::Integer(config.editor.word_completion_minimum)
            }
            Self::EditorFastPaneKeys => SettingValue::Boolean(config.editor.fast_pane_keys),
            Self::EditorSelectingMotions => SettingValue::Boolean(config.editor.selecting_motions),
            Self::TerminalScrollbackLines => {
                SettingValue::Integer(config.terminal.scrollback_lines)
            }
            Self::EditorAutoCloseTerminal => {
                SettingValue::Boolean(config.editor.auto_close_terminal)
            }
            Self::EditorTerminalThemeColors => {
                SettingValue::Boolean(config.editor.terminal_theme_colors)
            }
            Self::EditorNativeCursor => SettingValue::Boolean(config.editor.native_cursor),
            Self::EditorPreviewThemeColors => {
                SettingValue::Boolean(config.editor.preview_theme_colors)
            }
            Self::EditorCommandModeDim => SettingValue::Boolean(config.editor.command_mode_dim),
            Self::Theme => SettingValue::Text(
                config
                    .theme
                    .clone()
                    .unwrap_or_else(|| DEFAULT_THEME.to_owned()),
            ),
            Self::LspEnable => SettingValue::Boolean(config.lsp.enable),
            Self::GitRefreshIntervalSeconds => {
                SettingValue::Integer(config.git.refresh_interval_seconds)
            }
            Self::NotificationsHistoryLimit => {
                SettingValue::Integer(config.notifications.history_limit)
            }
            Self::EditorExplorerSort => SettingValue::ExplorerSort(config.editor.explorer_sort),
            Self::EditorExplorerDetails => SettingValue::Boolean(config.editor.explorer_details),
            Self::RunMode => SettingValue::RunMode(config.mode()),
            Self::SessionStrip => SettingValue::SessionStrip(config.workspace.session_strip),
            Self::WorkspaceIdleRetirementMinutes => {
                SettingValue::Integer(config.workspace.idle_retirement_minutes)
            }
        }
    }

    /// Values a discovery surface can present without duplicating policy.
    pub fn allowed_values(self, config: &Config) -> Vec<String> {
        match self.descriptor().value_type {
            SettingType::KeyPreset => KeyPreset::choices(config)
                .iter()
                .map(|value| value.name().to_owned())
                .collect(),
            SettingType::Boolean => vec!["true".to_owned(), "false".to_owned()],
            SettingType::Theme => config
                .theme_names()
                .into_iter()
                .filter(|name| config.resolve_theme(name).is_ok())
                .map(str::to_owned)
                .collect(),
            SettingType::SessionStrip => SessionStripVisibility::ALL
                .iter()
                .map(ToString::to_string)
                .collect(),
            SettingType::RunMode => RunMode::ALL.iter().map(ToString::to_string).collect(),
            SettingType::ExplorerSort => {
                ExplorerSort::ALL.iter().map(ToString::to_string).collect()
            }
            SettingType::PaneStyle => crate::config::PaneStyle::ALL
                .iter()
                .map(ToString::to_string)
                .collect(),
            SettingType::Indent => IndentStyle::ALL.iter().map(ToString::to_string).collect(),
            SettingType::Integer { .. } | SettingType::Text => Vec::new(),
        }
    }

    pub fn validate(self, value: &SettingValue, config: &Config) -> Result<(), SettingError> {
        let invalid_type = || SettingError::InvalidValue {
            setting: self,
            message: format!("expected {}", self.descriptor().value_type),
        };
        match (self.descriptor().value_type, value) {
            (SettingType::Theme, SettingValue::SameAsMainTheme)
                if self == Self::FocusInactiveTheme =>
            {
                Ok(())
            }
            // `keys` is read raw, so a preset can be written only into a
            // section that is absent, empty or a mapping.
            (SettingType::KeyPreset, SettingValue::KeyPreset(_)) => match &config.keys {
                None | Some(serde_yaml::Value::Null | serde_yaml::Value::Mapping(_)) => Ok(()),
                Some(_) => Err(SettingError::InvalidValue {
                    setting: self,
                    message: "keys is not a mapping".to_owned(),
                }),
            },
            (SettingType::Boolean, SettingValue::Boolean(_))
            | (SettingType::RunMode, SettingValue::RunMode(_))
            | (SettingType::SessionStrip, SettingValue::SessionStrip(_))
            | (SettingType::ExplorerSort, SettingValue::ExplorerSort(_)) => Ok(()),
            (SettingType::PaneStyle, SettingValue::PaneStyle(_)) => Ok(()),
            (SettingType::Indent, SettingValue::Indent(_)) => Ok(()),
            (SettingType::Integer { minimum, maximum }, SettingValue::Integer(value)) => {
                if (minimum..=maximum).contains(value) {
                    Ok(())
                } else {
                    Err(SettingError::InvalidValue {
                        setting: self,
                        message: format!("expected an integer from {minimum} through {maximum}"),
                    })
                }
            }
            (SettingType::Theme, SettingValue::Text(value)) => config
                .resolve_theme(value)
                .map(|_| ())
                .map_err(|error| SettingError::InvalidValue {
                    setting: self,
                    message: format!("unusable theme '{value}': {error}"),
                }),
            (SettingType::Text, SettingValue::Text(_)) => Ok(()),
            _ => Err(invalid_type()),
        }
    }

    /// Validate and apply a value to an in-memory configuration.
    ///
    /// Frontends can use this for preview and restore a cloned `Config` when
    /// the preview is cancelled; persistence remains a separate explicit act.
    pub fn apply(self, value: &SettingValue, config: &mut Config) -> Result<(), SettingError> {
        self.validate(value, config)?;
        match (self, value) {
            (Self::KeysPreset, SettingValue::KeyPreset(value)) => {
                let keys = config
                    .keys
                    .get_or_insert_with(|| serde_yaml::Value::Mapping(Default::default()));
                if keys.is_null() {
                    *keys = serde_yaml::Value::Mapping(Default::default());
                }
                if let serde_yaml::Value::Mapping(keys) = keys {
                    let preset = match value {
                        KeyPreset::Null => serde_yaml::Value::Null,
                        _ => value.name().into(),
                    };
                    keys.insert("preset".into(), preset);
                }
            }
            (Self::EditorLineNumbers, SettingValue::Boolean(value)) => {
                config.editor.line_numbers = *value;
            }
            (Self::EditorRelativeLineNumbers, SettingValue::Boolean(value)) => {
                config.editor.relative_line_numbers = *value;
            }
            (Self::EditorTabWidth, SettingValue::Integer(value)) => {
                config.editor.tab_width = *value;
            }
            (Self::EditorPaneStyle, SettingValue::PaneStyle(value)) => {
                config.editor.pane_style = *value;
            }
            (Self::EditorIndent, SettingValue::Indent(value)) => {
                config.editor.indent = *value;
            }
            (Self::EditorAutoClose, SettingValue::Boolean(value)) => {
                config.editor.auto_close = *value;
            }
            (Self::EditorSmartNewline, SettingValue::Boolean(value)) => {
                config.editor.smart_newline = *value;
            }
            (Self::EditorScrollOffset, SettingValue::Integer(value)) => {
                config.editor.scroll_offset = *value;
            }
            (Self::EditorMotionRepeatMultiplier, SettingValue::Integer(value)) => {
                config.editor.motion_repeat_multiplier = *value;
            }
            (Self::EditorDirectoryTreeWidth, SettingValue::Integer(value)) => {
                config.editor.directory_tree_width = *value;
            }
            (Self::EditorShowHiddenFiles, SettingValue::Boolean(value)) => {
                config.editor.show_hidden_files = *value;
            }
            (Self::EditorAlwaysWrapRenderedMarkdown, SettingValue::Boolean(value)) => {
                config.editor.always_wrap_rendered_markdown = *value;
            }
            (Self::EditorSoftWrap, SettingValue::Boolean(value)) => {
                config.editor.soft_wrap = *value;
            }
            (Self::EditorRenderWhitespace, SettingValue::Boolean(value)) => {
                config.editor.render_whitespace = *value;
            }
            (Self::FocusEnabled, SettingValue::Boolean(value)) => {
                config.focus.enabled = *value;
            }
            (Self::EditorZenWidth, SettingValue::Integer(value)) => {
                config.editor.zen_width = *value;
            }
            (Self::EditorHardWrapWidth, SettingValue::Integer(value)) => {
                config.editor.hard_wrap_width = *value;
            }
            (Self::EditorScratchMarkdown, SettingValue::Boolean(value)) => {
                config.editor.scratch_markdown = *value;
            }
            (Self::EditorTrimTrailingWhitespace, SettingValue::Boolean(value)) => {
                config.editor.trim_trailing_whitespace = *value;
            }
            (Self::EditorFontSize, SettingValue::Integer(value)) => {
                config.editor.font_size = *value
            }
            (Self::EditorMouse, SettingValue::Boolean(value)) => config.editor.mouse = *value,
            (Self::EditorWordCompletion, SettingValue::Boolean(value)) => {
                config.editor.word_completion = *value;
            }
            (Self::EditorWordCompletionMinimum, SettingValue::Integer(value)) => {
                config.editor.word_completion_minimum = *value;
            }
            (Self::EditorFastPaneKeys, SettingValue::Boolean(value)) => {
                config.editor.fast_pane_keys = *value;
            }
            (Self::EditorSelectingMotions, SettingValue::Boolean(value)) => {
                config.editor.selecting_motions = *value;
                config.editor.selecting_motions_authored = true;
            }
            (Self::EditorCommandModeDim, SettingValue::Boolean(value)) => {
                config.editor.command_mode_dim = *value;
            }
            (Self::TerminalScrollbackLines, SettingValue::Integer(value)) => {
                config.terminal.scrollback_lines = *value;
            }
            (Self::EditorAutoCloseTerminal, SettingValue::Boolean(value)) => {
                config.editor.auto_close_terminal = *value;
            }
            (Self::EditorTerminalThemeColors, SettingValue::Boolean(value)) => {
                config.editor.terminal_theme_colors = *value;
            }
            (Self::EditorNativeCursor, SettingValue::Boolean(value)) => {
                config.editor.native_cursor = *value;
            }
            (Self::EditorPreviewThemeColors, SettingValue::Boolean(value)) => {
                config.editor.preview_theme_colors = *value;
            }
            (Self::Theme, SettingValue::Text(value)) => config.theme = Some(value.clone()),
            (Self::FocusInactiveTheme, SettingValue::Text(value)) => {
                config.focus.inactive_theme = Some(value.clone())
            }
            (Self::FocusInactiveTheme, SettingValue::SameAsMainTheme) => {
                config.focus.inactive_theme = None
            }
            (Self::LspEnable, SettingValue::Boolean(value)) => config.lsp.enable = *value,
            (Self::GitRefreshIntervalSeconds, SettingValue::Integer(value)) => {
                config.git.refresh_interval_seconds = *value;
            }
            (Self::NotificationsHistoryLimit, SettingValue::Integer(value)) => {
                config.notifications.history_limit = *value;
            }
            (Self::EditorExplorerSort, SettingValue::ExplorerSort(value)) => {
                config.editor.explorer_sort = *value;
            }
            (Self::EditorExplorerDetails, SettingValue::Boolean(value)) => {
                config.editor.explorer_details = *value;
            }
            (Self::SessionStrip, SettingValue::SessionStrip(value)) => {
                config.workspace.session_strip = *value;
            }
            (Self::RunMode, SettingValue::RunMode(value)) => {
                config.mode = Some(*value);
            }
            (Self::WorkspaceIdleRetirementMinutes, SettingValue::Integer(value)) => {
                config.workspace.idle_retirement_minutes = *value;
            }
            _ => unreachable!("validation accepted only the setting's value type"),
        }
        Ok(())
    }
}

impl fmt::Display for SettingType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyPreset => formatter.write_str("a key preset"),
            Self::Boolean => formatter.write_str("a boolean"),
            Self::Integer { minimum, maximum } => {
                write!(formatter, "an integer from {minimum} through {maximum}")
            }
            Self::Theme => formatter.write_str("a theme name"),
            Self::RunMode => formatter.write_str("a mode"),
            Self::SessionStrip => formatter.write_str("a session-strip visibility"),
            Self::ExplorerSort => formatter.write_str("an explorer order"),
            Self::PaneStyle => formatter.write_str("a pane style"),
            Self::Indent => formatter.write_str("an indent style"),
            Self::Text => formatter.write_str("text"),
        }
    }
}

impl fmt::Display for SettingValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyPreset(value) => value.fmt(formatter),
            Self::Boolean(value) => value.fmt(formatter),
            Self::Integer(value) => value.fmt(formatter),
            Self::RunMode(value) => value.fmt(formatter),
            Self::SessionStrip(value) => value.fmt(formatter),
            Self::ExplorerSort(value) => formatter.write_str(value.label()),
            Self::PaneStyle(value) => value.fmt(formatter),
            Self::Indent(value) => value.fmt(formatter),
            Self::Text(value) => formatter.write_str(value),
            Self::SameAsMainTheme => formatter.write_str("Same as main theme"),
        }
    }
}

/// The stable registry consumed by future configuration frontends.
pub struct SettingRegistry;

impl SettingRegistry {
    pub const fn descriptors() -> &'static [SettingDescriptor] {
        DESCRIPTORS
    }

    pub fn find(key: &str) -> Option<&'static SettingDescriptor> {
        DESCRIPTORS.iter().find(|descriptor| descriptor.key == key)
    }
}

/// Plain settings text, logical-row identities, and semantic colour spans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsPage {
    pub text: String,
    pub rows: Vec<Option<SettingId>>,
    pub spans: Vec<Span>,
    pub overrides: std::collections::BTreeMap<usize, crate::indentation::Scope>,
}

/// One logical line per setting, with content-sized name and saved-value
/// columns. Descriptions remain unwrapped text; each pane applies ordinary
/// visual soft wrapping independently without changing buffer coordinates.
pub fn render_settings_page(values: &[(SettingId, String)]) -> SettingsPage {
    render_settings_with_overrides(values, &crate::indentation::Overrides::default())
}

pub fn render_settings_with_overrides(
    values: &[(SettingId, String)],
    overrides: &crate::indentation::Overrides,
) -> SettingsPage {
    let mut entries = Vec::new();
    for (setting, value) in values {
        let descriptor = setting.descriptor();
        entries.push((
            *setting,
            descriptor.key.to_owned(),
            value.clone(),
            descriptor.description.to_owned(),
            None,
        ));
        for scope in overrides
            .languages
            .keys()
            .cloned()
            .map(crate::indentation::Scope::Language)
            .chain(
                overrides
                    .files
                    .iter()
                    .map(|rule| crate::indentation::Scope::Files(rule.pattern.clone())),
            )
        {
            if let Some(value) = override_value(*setting, &scope, overrides) {
                entries.push((
                    *setting,
                    format!("  {}", scope.label()),
                    value.to_string(),
                    "Enter edits · Tab removes override".into(),
                    Some(scope),
                ));
            }
        }
    }
    let values = entries;
    let name_width = values
        .iter()
        .map(|(_, name, _, _, _)| name.width())
        .max()
        .unwrap_or(0)
        .max("Setting".width());
    let value_width = values
        .iter()
        .map(|(_, _, value, _, _)| value.width())
        .max()
        .unwrap_or(0)
        .max("Saved value".width());
    let row_text = |name: &str, value: &str, description: &str| {
        format!(
            "{}{COLUMN_GAP}{}{COLUMN_GAP}{description}\n",
            pad_cells(name, name_width),
            pad_cells(value, value_width),
        )
    };
    let mut text = row_text("Setting", "Saved value", "Description");
    text.push_str(&"─".repeat(text.trim_end().width()));
    text.push('\n');
    let mut rows = vec![None, None];
    let mut spans = Vec::new();
    let mut offset = text.chars().count();
    let name_scope = Scope::named("function").expect("registered setting name scope");
    let value_scope = Scope::named("constant").expect("registered setting value scope");
    let mut overrides = std::collections::BTreeMap::new();
    for (setting, name, value, description, scope) in &values {
        let row = row_text(name, value, description);
        let name_end = offset + name.chars().count();
        spans.push(Span {
            from: offset,
            to: name_end,
            scope: name_scope,
        });
        let value_start = name_end + name_width - name.width() + COLUMN_GAP.len();
        if !value.is_empty() {
            spans.push(Span {
                from: value_start,
                to: value_start + value.chars().count(),
                scope: value_scope,
            });
        }
        offset += row.chars().count();
        text.push_str(&row);
        if let Some(scope) = scope {
            overrides.insert(rows.len(), scope.clone());
        }
        rows.push(Some(*setting));
    }
    SettingsPage {
        text,
        rows,
        spans,
        overrides,
    }
}

fn pad_cells(value: &str, width: usize) -> String {
    format!("{value}{}", " ".repeat(width.saturating_sub(value.width())))
}

#[derive(Debug)]
pub enum SettingError {
    InvalidValue {
        setting: SettingId,
        message: String,
    },
    UnsafeYaml {
        line: usize,
        reason: &'static str,
    },
    InvalidYaml(String),
    InvalidConfig(String),
    /// A whole-document write would have replaced a file without being asked.
    AlreadyExists(PathBuf),
    Io {
        operation: &'static str,
        path: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for SettingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidValue { setting, message } => {
                write!(
                    formatter,
                    "invalid value for {}: {message}",
                    setting.descriptor().key
                )
            }
            Self::UnsafeYaml { line, reason } => write!(
                formatter,
                "cannot safely update configuration at line {line}: {reason}"
            ),
            Self::InvalidYaml(message) => write!(formatter, "invalid YAML: {message}"),
            Self::InvalidConfig(message) => write!(formatter, "invalid Runyte config: {message}"),
            Self::AlreadyExists(path) => write!(formatter, "{} already exists", path.display()),
            Self::Io {
                operation,
                path,
                source,
            } => write!(
                formatter,
                "failed to {operation} {}: {source}",
                path.display()
            ),
        }
    }
}

impl Error for SettingError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Patch one supported scalar and atomically replace the resolved config file.
///
/// If `path` is a symlink, its target is replaced and the link remains intact.
/// The returned configuration has the same built-in map merging as
/// [`Config::load`].
pub fn persist_setting(
    path: &Path,
    setting: SettingId,
    value: &SettingValue,
) -> Result<Config, SettingError> {
    let target = resolve_write_target(path)?;
    let source = match Config::read_source(&target) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(io_error("read", &target, source)),
    };
    // Safety-shape validation deliberately precedes deserialization so an
    // anchor or duplicate is reported as the unsupported construct it is.
    scan_document(&source)?;
    let current = parse_config_at(&source, path)?;
    setting.validate(value, &current)?;
    if setting == SettingId::KeysPreset {
        return persist_key_preset(path, &target, &source, setting, value);
    }
    let patched = patch_scalar(&source, setting, value)?;
    let updated = parse_config_at(&patched, path)?;
    check_persisted(setting, value, &updated)?;
    atomic_write(&target, patched.as_bytes())?;
    Ok(updated)
}

fn check_persisted(
    setting: SettingId,
    value: &SettingValue,
    updated: &Config,
) -> Result<(), SettingError> {
    setting.validate(value, updated)?;
    if setting.configured_value(updated) != *value {
        return Err(SettingError::InvalidConfig(format!(
            "patched {} did not resolve to the requested value",
            setting.descriptor().key
        )));
    }
    Ok(())
}

/// Sets `keys.preset` in every file that sets it: the main file and each
/// `keybinds.d` file, so none keeps a value that would come back when a later
/// file is removed. With no file setting it, the main file gains it. The
/// configuration is checked as it will load before anything is written, and
/// files are written in load order, so a failed write leaves the file that
/// decides the preset unchanged.
fn persist_key_preset(
    path: &Path,
    main_target: &Path,
    main_source: &str,
    setting: SettingId,
    value: &SettingValue,
) -> Result<Config, SettingError> {
    let scalar = yaml_scalar(value);
    let directory = path.parent().unwrap_or(Path::new("."));
    let sets_preset = |document: Option<&serde_yaml::Value>| {
        document.and_then(|keys| keys.get("preset")).is_some()
    };
    let mut fragments = Vec::new();
    let files = crate::config::key_files(path)
        .map_err(|error| SettingError::InvalidConfig(format!("{error:#}")))?;
    for file in files {
        let target = resolve_write_target(&file)?;
        let source =
            Config::read_source(&target).map_err(|error| io_error("read", &target, error))?;
        let document = serde_yaml::from_str::<serde_yaml::Value>(&source).ok();
        if !sets_preset(document.as_ref()) {
            continue;
        }
        let lines = scan_document(&source)?;
        let patched = patch_root_scalar(&source, &lines, "preset", &scalar)?;
        let relative = file
            .strip_prefix(directory)
            .expect("key files are listed beneath the configuration directory")
            .to_owned();
        fragments.push((relative, target, patched));
    }
    let main_document = serde_yaml::from_str::<serde_yaml::Value>(main_source).ok();
    let main_sets = sets_preset(
        main_document
            .as_ref()
            .and_then(|document| document.get("keys")),
    );
    let patched_main = (main_sets || fragments.is_empty())
        .then(|| patch_scalar(main_source, setting, value))
        .transpose()?;
    let generated = fragments
        .iter()
        .map(|(relative, _, patched)| (relative.clone(), patched.clone()))
        .collect::<Vec<_>>();
    let updated = parse_config_with(patched_main.as_deref().unwrap_or(main_source), |config| {
        config
            .merge_prospective_fragments(path, &generated)
            .map_err(|error| SettingError::InvalidConfig(format!("{error:#}")))
    })?;
    check_persisted(setting, value, &updated)?;
    if let Some(patched) = &patched_main {
        atomic_write(main_target, patched.as_bytes())?;
    }
    for (_, target, patched) in &fragments {
        atomic_write(target, patched.as_bytes())?;
    }
    Ok(updated)
}

/// Create a new standalone configuration fragment without following an existing
/// symlink or replacing a file. An I/O failure can leave an incomplete new file.
pub(crate) fn write_new_fragment(path: &Path, source: &str) -> Result<(), SettingError> {
    use std::io::Write;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| io_error("create directory", parent, e))?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                SettingError::AlreadyExists(path.to_owned())
            } else {
                io_error("create", path, e)
            }
        })?;
    file.write_all(source.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| io_error("write", path, e))
}

/// Write `config` to `path` and, beside it, its custom themes in `themes.d`
/// its `keys` section in `keybinds.d` and the preset it names in `presets.d`,
/// returning every file written.
///
/// Nothing is written if any of those files, or a link to one, exists,
/// unless `replace` is set. When it is, they are replaced, a symlink's target
/// rather than the link as [`persist_setting`] does, and any other file in the
/// directories is left alone. Before writing, validate the generated files
/// together with retained destination fragments in load order, including file
/// counts and both keymap variants. Validation failure changes no files; an I/O
/// failure while writing can leave a partial export. The main file is last.
pub fn write_config(
    path: &Path,
    config: &Config,
    replace: bool,
) -> Result<Vec<PathBuf>, SettingError> {
    let file_name = path.file_name().ok_or_else(|| {
        SettingError::InvalidConfig(format!("{} does not name a file", path.display()))
    })?;
    let directory = path.parent().unwrap_or(Path::new(""));
    let mut files = config
        .to_files(Path::new(file_name))
        .map_err(|error| SettingError::InvalidConfig(format!("{error:#}")))?;
    // A preset is written by hand. Where it already is, it stays as it is now,
    // with any change made since it was loaded.
    if let Some(preset) = &config.preset_file {
        let copy = PathBuf::from(preset.path());
        let in_place = match (
            fs::canonicalize(directory.join(&copy)),
            fs::canonicalize(&preset.file),
        ) {
            (Ok(copy), Ok(original)) => copy == original,
            _ => false,
        };
        if in_place {
            files.retain(|(relative, _)| *relative != copy);
        }
    }
    if !replace {
        for (relative, _) in &files {
            let target = directory.join(relative);
            match fs::symlink_metadata(&target) {
                Ok(_) => return Err(SettingError::AlreadyExists(target)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(io_error("inspect", &target, source)),
            }
        }
    }
    let (main, fragments) = files
        .split_first()
        .expect("the configuration file is always among the files written");
    let prospective = parse_config_with(&main.1, |config| {
        config
            .merge_prospective_fragments(path, fragments)
            .map_err(|error| SettingError::InvalidConfig(format!("{error:#}")))
    })?;
    // Bindings may name modes that only `modes`, `buffer-types` or the
    // Vim-style preset declare, so they are checked as loading them does.
    if prospective.keys.is_some() {
        for fast in [false, true] {
            let compiled = crate::keymap::configured::compile_configuration_bindings(
                &prospective,
                &crate::keymap::keymap_for(fast),
            );
            if let Some(error) = compiled.errors.first() {
                let remaining = compiled.errors.len() - 1;
                let suffix = if remaining == 0 {
                    String::new()
                } else {
                    let plural = if remaining == 1 { "" } else { "s" };
                    format!(" ({remaining} more key error{plural})")
                };
                return Err(SettingError::InvalidConfig(format!(
                    "keys with editor.fast_pane_keys={fast}: {error}{suffix}"
                )));
            }
        }
    }
    let mut written = Vec::new();
    for (relative, text) in fragments.iter().chain([main]) {
        let target = directory.join(relative);
        atomic_write(&resolve_write_target(&target)?, text.as_bytes())?;
        written.push(target);
    }
    Ok(written)
}

#[cfg(all(test, unix))]
fn parse_config(source: &str) -> Result<Config, SettingError> {
    parse_config_with(source, |_| Ok(()))
}

/// A configuration document for the file at `path`, with the `themes.d` and
/// `keybinds.d` beside it, so a setting is checked against, and returns, the
/// configuration a load of that file produces.
fn parse_config_at(source: &str, path: &Path) -> Result<Config, SettingError> {
    parse_config_with(source, |config| {
        config
            .merge_fragments(path)
            .map_err(|error| SettingError::InvalidConfig(format!("{error:#}")))
    })
}

fn parse_config_with(
    source: &str,
    merge: impl FnOnce(&mut Config) -> Result<(), SettingError>,
) -> Result<Config, SettingError> {
    if !source.is_empty() {
        serde_yaml::from_str::<serde_yaml::Value>(source)
            .map_err(|error| SettingError::InvalidYaml(error.to_string()))?;
    }
    let mut config = if source.is_empty() {
        Config::default()
    } else {
        serde_yaml::from_str::<Config>(source)
            .map_err(|error| SettingError::InvalidConfig(error.to_string()))?
    };
    merge(&mut config)?;
    let config = config.with_builtin_defaults();
    config
        .validate_settings()
        .map_err(SettingError::InvalidConfig)?;
    Ok(config)
}

fn patch_scalar(
    source: &str,
    setting: SettingId,
    value: &SettingValue,
) -> Result<String, SettingError> {
    let lines = scan_document(source)?;
    let scalar = yaml_scalar(value);
    let path = setting.descriptor().key.split('.').collect::<Vec<_>>();
    match path.as_slice() {
        [key] => patch_root_scalar(source, &lines, key, &scalar),
        [parent, key] => patch_child_scalar(source, &lines, parent, key, &scalar),
        _ => unreachable!("setting registry paths have at most two components"),
    }
}

#[derive(Clone, Debug)]
struct Line<'a> {
    number: usize,
    end: usize,
    indent: usize,
    text: &'a str,
    entry: Option<Entry>,
}

#[derive(Clone, Debug)]
struct Entry {
    key: String,
    value_start: usize,
    value_end: usize,
}

fn scan_document(source: &str) -> Result<Vec<Line<'_>>, SettingError> {
    let mut lines: Vec<Line<'_>> = Vec::new();
    let mut offset = 0;
    let mut scopes = vec![(0usize, HashSet::<String>::new())];
    let mut flow = FlowScan::default();
    for (index, chunk) in source.split_inclusive('\n').enumerate() {
        let end = offset + chunk.len();
        let content_end = end - usize::from(chunk.ends_with('\n'));
        let content_end = content_end - usize::from(source[..content_end].ends_with('\r'));
        let text = &source[offset..content_end];
        let indent = text
            .bytes()
            .take_while(|byte| *byte == b' ' || *byte == b'\t')
            .count();
        if text[..indent].contains('\t') {
            return Err(SettingError::UnsafeYaml {
                line: index + 1,
                reason: "tab indentation is not losslessly patchable; use spaces",
            });
        }
        let continuation = flow.depth > 0;
        reject_unsafe_tokens(text, index + 1, &mut flow)?;
        if continuation {
            // A flow collection is one opaque value, regardless of how its
            // continuation lines are indented or which keys they contain.
            let line = lines
                .last_mut()
                .expect("flow collection has an opening line");
            line.end = end;
            if let Some(entry) = &mut line.entry {
                entry.value_end = offset + scalar_end(text, 0);
            }
            offset = end;
            continue;
        }
        let entry = parse_entry(text, offset, indent);
        if let Some(entry) = &entry {
            while scopes.len() > 1 && scopes.last().is_some_and(|(level, _)| *level > indent) {
                scopes.pop();
            }
            if scopes.last().is_none_or(|(level, _)| *level < indent) {
                scopes.push((indent, HashSet::new()));
            }
            let seen = &mut scopes.last_mut().expect("root scope exists").1;
            if !seen.insert(entry.key.to_owned()) {
                return Err(SettingError::UnsafeYaml {
                    line: index + 1,
                    reason: "duplicate mapping keys are ambiguous",
                });
            }
        } else if text[indent..].starts_with('-') {
            while scopes.len() > 1 && scopes.last().is_some_and(|(level, _)| *level > indent) {
                scopes.pop();
            }
        }
        lines.push(Line {
            number: index + 1,
            end,
            indent,
            text,
            entry,
        });
        offset = end;
    }
    if source.is_empty() {
        return Ok(lines);
    }
    // `split_inclusive` covers a final unterminated line, so `offset` is exact.
    debug_assert_eq!(offset, source.len());
    Ok(lines)
}

#[derive(Default)]
struct FlowScan {
    depth: usize,
    single: bool,
    double: bool,
}

fn reject_unsafe_tokens(
    line: &str,
    number: usize,
    flow: &mut FlowScan,
) -> Result<(), SettingError> {
    if flow.depth == 0 {
        flow.single = false;
        flow.double = false;
    }
    let mut chars = line.char_indices().peekable();
    while let Some((index, character)) = chars.next() {
        if flow.single {
            if character == '\'' {
                if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                    chars.next();
                } else {
                    flow.single = false;
                }
            }
            continue;
        }
        if flow.double {
            if character == '\\' {
                chars.next();
            } else if character == '"' {
                flow.double = false;
            }
            continue;
        }
        match character {
            '\'' => flow.single = true,
            '"' => flow.double = true,
            '#' if index == 0 || line[..index].ends_with(char::is_whitespace) => break,
            '{' | '[' => flow.depth += 1,
            '}' | ']' => flow.depth = flow.depth.saturating_sub(1),
            '&' | '*' => {
                return Err(SettingError::UnsafeYaml {
                    line: number,
                    reason: "anchors and aliases cannot be updated safely",
                });
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_entry(text: &str, line_start: usize, indent: usize) -> Option<Entry> {
    let content = &text[indent..];
    if content.is_empty() || content.starts_with('#') || content.starts_with('-') {
        return None;
    }
    let colon = content
        .char_indices()
        .filter(|(_, c)| *c == ':')
        .find_map(|(index, _)| {
            if content
                .as_bytes()
                .get(index + 1)
                .is_some_and(|c| !c.is_ascii_whitespace())
            {
                return None;
            }
            serde_yaml::from_str::<String>(&content[..index])
                .ok()
                .map(|key| (index, key))
        })?;
    let (colon, key) = colon;
    if key.is_empty() {
        return None;
    }
    let after_colon = indent + colon + 1;
    let relative_start = after_colon
        + text[after_colon..]
            .bytes()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
    let value_end = scalar_end(text, relative_start);
    Some(Entry {
        key,
        value_start: line_start + relative_start,
        value_end: line_start + value_end,
    })
}

fn scalar_end(text: &str, start: usize) -> usize {
    let mut single = false;
    let mut double = false;
    let mut comment = text.len();
    let mut chars = text[start..].char_indices().peekable();
    while let Some((relative, character)) = chars.next() {
        let index = start + relative;
        if single {
            if character == '\'' {
                if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                    chars.next();
                } else {
                    single = false;
                }
            }
        } else if double {
            if character == '\\' {
                chars.next();
            } else if character == '"' {
                double = false;
            }
        } else {
            match character {
                '\'' => single = true,
                '"' => double = true,
                '#' if index == start || text[..index].ends_with(char::is_whitespace) => {
                    comment = index;
                    break;
                }
                _ => {}
            }
        }
    }
    text[..comment].trim_end().len().max(start)
}

fn patch_root_scalar(
    source: &str,
    lines: &[Line<'_>],
    key: &str,
    scalar: &str,
) -> Result<String, SettingError> {
    if let Some(line) = direct_entry(lines, 0, key) {
        return replace_scalar(source, line, scalar);
    }
    Ok(append_block(source, &format!("{key}: {scalar}")))
}

fn patch_child_scalar(
    source: &str,
    lines: &[Line<'_>],
    parent: &str,
    key: &str,
    scalar: &str,
) -> Result<String, SettingError> {
    let Some(parent_index) = lines.iter().position(|line| {
        line.indent == 0 && line.entry.as_ref().is_some_and(|entry| entry.key == parent)
    }) else {
        let newline = newline(source);
        return Ok(append_block(
            source,
            &format!("{parent}:{newline}  {key}: {scalar}"),
        ));
    };
    let parent_line = &lines[parent_index];
    // `keys: ~` or `keys: null` is an empty section, so the null is removed
    // and the child added as it would be under a bare `keys:`.
    if let Some(entry) = parent_line.entry.as_ref()
        && matches!(
            &source[entry.value_start..entry.value_end],
            "~" | "null" | "Null" | "NULL"
        )
    {
        let colon = source[..entry.value_start]
            .trim_end_matches([' ', '\t'])
            .len();
        let cleared = format!("{}{}", &source[..colon], &source[entry.value_end..]);
        let lines = scan_document(&cleared)?;
        return patch_child_scalar(&cleared, &lines, parent, key, scalar);
    }
    ensure_mapping(parent_line)?;
    let block_end = lines[parent_index + 1..]
        .iter()
        .position(|line| is_content(line) && line.indent <= parent_line.indent)
        .map_or(lines.len(), |offset| parent_index + 1 + offset);
    let child_indent = lines[parent_index + 1..block_end]
        .iter()
        .filter(|line| line.entry.is_some())
        .map(|line| line.indent)
        .min()
        .unwrap_or(parent_line.indent + 2);
    if let Some(line) = lines[parent_index + 1..block_end].iter().find(|line| {
        line.indent == child_indent && line.entry.as_ref().is_some_and(|entry| entry.key == key)
    }) {
        return replace_scalar(source, line, scalar);
    }
    // Insert immediately after the parent's last semantic child. Root-level
    // comments before the next mapping therefore remain attached to that
    // following section rather than appearing inside the setting block.
    let insertion = lines[parent_index + 1..block_end]
        .iter()
        .rfind(|line| is_content(line))
        .map_or(parent_line.end, |line| line.end);
    let prefix = if insertion > 0 && !source[..insertion].ends_with('\n') {
        newline(source)
    } else {
        ""
    };
    let addition = format!(
        "{prefix}{}{key}: {scalar}{}",
        " ".repeat(child_indent),
        newline(source)
    );
    Ok(insert_at(source, insertion, &addition))
}

fn direct_entry<'a>(lines: &'a [Line<'a>], indent: usize, key: &str) -> Option<&'a Line<'a>> {
    lines.iter().find(|line| {
        line.indent == indent && line.entry.as_ref().is_some_and(|entry| entry.key == key)
    })
}

fn is_content(line: &Line<'_>) -> bool {
    let trimmed = line.text.trim();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

fn ensure_mapping(line: &Line<'_>) -> Result<(), SettingError> {
    let entry = line.entry.as_ref().expect("caller found a mapping entry");
    if entry.value_start == entry.value_end {
        Ok(())
    } else {
        Err(SettingError::UnsafeYaml {
            line: line.number,
            reason: "the setting parent must be an ordinary block mapping",
        })
    }
}

fn replace_scalar(source: &str, line: &Line<'_>, scalar: &str) -> Result<String, SettingError> {
    let entry = line.entry.as_ref().expect("caller found a mapping entry");
    let existing = &source[entry.value_start..entry.value_end];
    if existing.starts_with(['|', '>', '[', '{']) || existing.contains('\n') {
        return Err(SettingError::UnsafeYaml {
            line: line.number,
            reason: "the setting value is not an ordinary scalar",
        });
    }
    let mut patched = String::with_capacity(source.len() + scalar.len());
    patched.push_str(&source[..entry.value_start]);
    // An empty value, as in `preset:`, starts right after the colon.
    if source[..entry.value_start].ends_with(':') {
        patched.push(' ');
    }
    patched.push_str(scalar);
    if entry.value_start == entry.value_end && source[entry.value_end..].starts_with('#') {
        patched.push(' ');
    }
    patched.push_str(&source[entry.value_end..]);
    Ok(patched)
}

fn append_block(source: &str, block: &str) -> String {
    let separator = if source.is_empty() || source.ends_with('\n') {
        ""
    } else {
        newline(source)
    };
    format!("{source}{separator}{block}{}", newline(source))
}

fn insert_at(source: &str, offset: usize, addition: &str) -> String {
    let mut patched = String::with_capacity(source.len() + addition.len());
    patched.push_str(&source[..offset]);
    patched.push_str(addition);
    patched.push_str(&source[offset..]);
    patched
}

fn newline(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn yaml_scalar(value: &SettingValue) -> String {
    match value {
        SettingValue::KeyPreset(KeyPreset::File(name)) => quoted(name),
        SettingValue::KeyPreset(value) => value.to_string(),
        SettingValue::Boolean(value) => value.to_string(),
        SettingValue::Integer(value) => value.to_string(),
        SettingValue::RunMode(value) => value.to_string(),
        SettingValue::SessionStrip(value) => value.to_string(),
        SettingValue::ExplorerSort(value) => value.to_string(),
        SettingValue::PaneStyle(value) => value.to_string(),
        SettingValue::Indent(value) => value.to_string(),
        SettingValue::SameAsMainTheme => "null".to_owned(),
        SettingValue::Text(value) => quoted(value),
    }
}

fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn resolve_write_target(path: &Path) -> Result<PathBuf, SettingError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => fs::canonicalize(path)
            .map_err(|source| io_error("resolve config symlink", path, source)),
        Ok(_) => Ok(path.to_path_buf()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(path.to_path_buf()),
        Err(source) => Err(io_error("inspect", path, source)),
    }
}

fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), SettingError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| io_error("create directory", parent, source))?;
    let permissions = fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());
    let stem = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("config");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut temporary = None;
    let mut file = None;
    for attempt in 0..100u32 {
        let candidate = parent.join(format!(".{stem}.runyte-{nonce}-{attempt}.tmp"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(opened) => {
                temporary = Some(candidate);
                file = Some(opened);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(io_error("create temporary config", &candidate, source)),
        }
    }
    let temporary = temporary.ok_or_else(|| SettingError::Io {
        operation: "create unique temporary config",
        path: parent.to_path_buf(),
        source: io::Error::new(io::ErrorKind::AlreadyExists, "temporary names exhausted"),
    })?;
    let result = (|| {
        let mut file = file.expect("temporary path and file are set together");
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)
                .map_err(|source| io_error("preserve permissions on", &temporary, source))?;
        }
        file.write_all(contents)
            .map_err(|source| io_error("write", &temporary, source))?;
        file.sync_all()
            .map_err(|source| io_error("sync", &temporary, source))?;
        drop(file);
        fs::rename(&temporary, path).map_err(|source| io_error("replace", path, source))?;
        // Some platforms do not allow directory handles. When the handle is
        // available, a failed directory-entry sync is a persistence failure,
        // not a success that happens to be less durable than advertised.
        if let Ok(directory) = fs::File::open(parent) {
            directory
                .sync_all()
                .map_err(|source| io_error("sync directory", parent, source))?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn io_error(operation: &'static str, path: &Path, source: io::Error) -> SettingError {
    SettingError::Io {
        operation,
        path: path.to_path_buf(),
        source,
    }
}

/// Returns only an explicitly saved value, never a fallback.
pub fn override_value(
    setting: SettingId,
    scope: &crate::indentation::Scope,
    overrides: &crate::indentation::Overrides,
) -> Option<SettingValue> {
    let values = scope.values(overrides)?;
    match setting {
        SettingId::EditorTabWidth => values.tab_width.map(SettingValue::Integer),
        SettingId::EditorIndent => values.indent.map(SettingValue::Indent),
        _ => None,
    }
}

pub fn persist_override(
    path: &Path,
    setting: SettingId,
    scope: &crate::indentation::Scope,
    value: Option<&SettingValue>,
) -> Result<Config, SettingError> {
    let field = match setting {
        SettingId::EditorTabWidth => "tab_width",
        SettingId::EditorIndent => "indent",
        _ => {
            return Err(SettingError::InvalidConfig(
                "only indentation settings support overrides".into(),
            ));
        }
    };
    let target = resolve_write_target(path)?;
    let source = match Config::read_source(&target) {
        Ok(source) => source,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(source) => return Err(io_error("read", &target, source)),
    };
    let lines = scan_document(&source)?;
    let current = parse_config_at(&source, path)?;
    if let Some(value) = value {
        setting.validate(value, &current)?;
    }
    let scalar = value.map_or_else(|| "null".to_owned(), yaml_scalar);
    let patched = patch_mapping_path(&source, &lines, &scope.path(field), &scalar, 0)?;
    let updated = parse_config_at(&patched, path)?;
    if override_value(setting, scope, &updated.indentation).as_ref() != value {
        return Err(SettingError::InvalidConfig(
            "override did not resolve to the requested value".into(),
        ));
    }
    atomic_write(&target, patched.as_bytes())?;
    Ok(updated)
}

/// Patch one leaf of a block mapping. Quoted path keys are decoded by the same
/// scanner used for duplicate detection. Flow parents remain refused.
fn patch_mapping_path(
    source: &str,
    lines: &[Line<'_>],
    path: &[String],
    scalar: &str,
    indent: usize,
) -> Result<String, SettingError> {
    let key = &path[0];
    if let Some(index) = lines.iter().position(|line| {
        line.indent == indent && line.entry.as_ref().is_some_and(|entry| entry.key == *key)
    }) {
        let line = &lines[index];
        if path.len() == 1 {
            return replace_scalar(source, line, scalar);
        }
        ensure_mapping(line)?;
        let end = lines[index + 1..]
            .iter()
            .position(|line| is_content(line) && line.indent <= indent)
            .map_or(lines.len(), |offset| index + 1 + offset);
        let children = &lines[index + 1..end];
        let child_indent = children
            .iter()
            .filter(|line| line.entry.is_some())
            .map(|line| line.indent)
            .min()
            .unwrap_or(indent + 2);
        if children.iter().any(|line| is_content(line)) {
            return patch_mapping_path(source, children, &path[1..], scalar, child_indent);
        }
        return Ok(insert_at(
            source,
            line.end,
            &mapping_addition(source, &path[1..], scalar, child_indent, line.end),
        ));
    }
    let insertion = lines
        .iter()
        .rfind(|line| is_content(line))
        .map_or(source.len(), |line| line.end);
    Ok(insert_at(
        source,
        insertion,
        &mapping_addition(source, path, scalar, indent, insertion),
    ))
}

fn mapping_addition(
    source: &str,
    path: &[String],
    scalar: &str,
    indent: usize,
    insertion: usize,
) -> String {
    let newline = newline(source);
    let mut addition = if insertion > 0 && !source[..insertion].ends_with('\n') {
        newline.to_owned()
    } else {
        String::new()
    };
    for (index, key) in path.iter().enumerate() {
        let quoted = format!("'{}'", key.replace('\'', "''"));
        // The penultimate component is the user-selected language or filename
        // pattern. Even `123` and `true` must remain YAML string keys.
        let key = if path.len() - index != 2
            && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            key
        } else {
            &quoted
        };
        addition.push_str(&format!("{}{key}:", " ".repeat(indent + index * 2)));
        if index == path.len() - 1 {
            addition.push_str(&format!(" {scalar}"));
        }
        addition.push_str(newline);
    }
    addition
}

/// Applies one scoped setting without changing the other inherited field.
pub fn apply_override(
    config: &mut Config,
    setting: SettingId,
    scope: &crate::indentation::Scope,
    value: Option<&SettingValue>,
) -> Result<(), String> {
    if let Some(value) = value {
        setting
            .validate(value, config)
            .map_err(|error| error.to_string())?;
    }
    let mut values = scope
        .values(&config.indentation)
        .cloned()
        .unwrap_or_default();
    match (setting, value) {
        (SettingId::EditorTabWidth, Some(SettingValue::Integer(width))) => {
            values.tab_width = Some(*width)
        }
        (SettingId::EditorTabWidth, None) => values.tab_width = None,
        (SettingId::EditorIndent, Some(SettingValue::Indent(style))) => {
            values.indent = Some(*style)
        }
        (SettingId::EditorIndent, None) => values.indent = None,
        _ => return Err("unsupported indentation override".into()),
    }
    let mut updated = config.indentation.clone();
    updated.set(scope, values)?;
    config.indentation = updated;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEMP_ID: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("runyte-settings-{}-{id}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn registry_has_stable_unique_keys_ids_and_typed_configured_values() {
        let config = Config::default();
        assert_eq!(SettingRegistry::descriptors().len(), SettingId::ALL.len());
        let keys = SettingRegistry::descriptors()
            .iter()
            .map(|descriptor| descriptor.key)
            .collect::<HashSet<_>>();
        assert_eq!(keys.len(), SettingId::ALL.len());
        let ids = SettingRegistry::descriptors()
            .iter()
            .map(|descriptor| descriptor.id)
            .collect::<HashSet<_>>();
        assert_eq!(ids.len(), SettingId::ALL.len());
        assert_eq!(
            SettingRegistry::descriptors()
                .iter()
                .map(|descriptor| descriptor.id)
                .collect::<Vec<_>>(),
            SettingId::ALL
        );
        assert_eq!(
            SettingId::KeysPreset.configured_value(&config),
            SettingValue::KeyPreset(KeyPreset::Runyte)
        );
        assert_eq!(
            SettingId::EditorTrimTrailingWhitespace.configured_value(&config),
            SettingValue::Boolean(true)
        );
        assert_eq!(
            SettingId::RunMode.configured_value(&config),
            SettingValue::RunMode(RunMode::Ide)
        );
        assert_eq!(
            SettingId::RunMode.allowed_values(&config),
            vec!["editor", "ide", "mux"]
        );
        assert_eq!(
            SettingId::Theme.allowed_values(&config),
            vec![
                "atom-one-dark",
                "atom-one-light",
                "ayu-dark",
                "ayu-light",
                "ayu-mirage",
                "base16",
                "carbonfox",
                "dark",
                "dawnfox",
                "dayfox",
                "doom-one",
                "dracula",
                "duckbones-dark",
                "duskfox",
                "ember-dark",
                "ember-light",
                "everforest-dark-hard",
                "everforest-dark-medium",
                "everforest-dark-soft",
                "everforest-light-hard",
                "everforest-light-medium",
                "everforest-light-soft",
                "flexoki-dark",
                "flexoki-light",
                "forestbones-dark",
                "forestbones-light",
                "frappe",
                "github-dark",
                "github-dark-dimmed",
                "github-dark-high-contrast",
                "github-light",
                "graphite-dark",
                "graphite-light",
                "gruvbox",
                "gruvbox-light",
                "gruvbox-material-dark",
                "gruvbox-material-light",
                "iceberg-dark",
                "iceberg-light",
                "kanagawa-dragon",
                "kanagawa-lotus",
                "kanagawa-wave",
                "kanagawabones-dark",
                "latte",
                "light",
                "macchiato",
                "matrix",
                "mocha",
                "neobones-dark",
                "neobones-light",
                "neon",
                "night-owl",
                "nightfox",
                "nord",
                "nordbones-dark",
                "nordbones-dark-soft",
                "nordfox",
                "nordfox-warm",
                "ocean-dark",
                "ocean-light",
                "oxocarbon-dark",
                "oxocarbon-light",
                "paper",
                "papercolor-dark",
                "papercolor-light",
                "rose-pine",
                "rose-pine-dawn",
                "rose-pine-moon",
                "rosebones-dark",
                "rosebones-light",
                "seoulbones-dark",
                "seoulbones-light",
                "solarized-dark",
                "solarized-light",
                "synthwave-84",
                "terafox",
                "terafox-soft",
                "tokyobones-dark",
                "tokyobones-light",
                "tomorrow",
                "tomorrow-night",
                "tomorrow-night-blue",
                "tomorrow-night-bright",
                "tomorrow-night-eighties",
                "vimbones-light",
                "zenbones-dark",
                "zenbones-light",
                "zenburned-dark",
                "zenwritten-dark",
                "zenwritten-light",
            ]
        );
        assert_eq!(
            SettingId::KeysPreset.allowed_values(&config),
            vec!["runyte", "vim"]
        );
    }

    #[test]
    fn validation_is_typed_and_bounded() {
        let mut config = Config::default();
        assert!(
            SettingId::EditorTabWidth
                .validate(&SettingValue::Integer(16), &config)
                .is_ok()
        );
        assert!(
            SettingId::EditorTabWidth
                .validate(&SettingValue::Integer(0), &config)
                .is_err()
        );
        let mut preview = config.clone();
        SettingId::EditorTabWidth
            .apply(&SettingValue::Integer(2), &mut preview)
            .unwrap();
        assert_eq!(preview.editor.tab_width, 2);
        assert_eq!(config.editor.tab_width, 4);
        assert_eq!(config.editor.motion_repeat_multiplier, 2);
        assert!(
            SettingId::EditorTabWidth
                .validate(&SettingValue::Boolean(true), &config)
                .is_err()
        );
        assert!(
            SettingId::EditorMotionRepeatMultiplier
                .validate(&SettingValue::Integer(10), &config)
                .is_ok()
        );
        assert!(
            SettingId::EditorMotionRepeatMultiplier
                .validate(&SettingValue::Integer(11), &config)
                .is_err()
        );
        assert!(
            SettingId::EditorHardWrapWidth
                .validate(&SettingValue::Integer(1000), &config)
                .is_ok()
        );
        assert!(
            SettingId::EditorHardWrapWidth
                .validate(&SettingValue::Integer(0), &config)
                .is_err()
        );
        assert!(
            SettingId::EditorZenWidth
                .validate(&SettingValue::Integer(1000), &config)
                .is_ok()
        );
        assert!(
            SettingId::EditorZenWidth
                .validate(&SettingValue::Integer(0), &config)
                .is_err()
        );
        assert!(
            SettingId::Theme
                .validate(&SettingValue::Text("missing".into()), &config)
                .is_err()
        );
        config.themes.get_mut("paper").unwrap().accent = "not-a-color".to_owned();
        assert!(
            SettingId::Theme
                .validate(&SettingValue::Text("paper".into()), &config)
                .is_err()
        );
        assert!(
            !SettingId::Theme
                .allowed_values(&config)
                .contains(&"paper".to_owned())
        );
    }

    #[test]
    fn native_font_size_is_bounded_persisted_and_read_on_next_launch() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "# retained\neditor:\n  mouse: false\n").unwrap();
        let mut config = Config::default();
        let id = SettingId::EditorFontSize;
        assert_eq!(id.configured_value(&config), SettingValue::Integer(15));
        assert_eq!(id.descriptor().preview, PreviewPolicy::RestartRequired);
        for size in [0, 7, 49, usize::MAX] {
            assert!(id.apply(&SettingValue::Integer(size), &mut config).is_err());
            fs::write(&path, format!("editor:\n  font_size: {size}\n")).unwrap();
            assert!(Config::load(Some(&path)).is_err());
        }
        for size in [8, 19, 48] {
            id.apply(&SettingValue::Integer(size), &mut config).unwrap();
            assert_eq!(config.editor.font_size, size);
        }
        fs::write(&path, "# retained\neditor:\n  mouse: false\n").unwrap();
        persist_setting(&path, id, &SettingValue::Integer(19)).unwrap();
        let (loaded, _) = Config::load(Some(&path)).unwrap();
        assert_eq!(loaded.editor.font_size, 19);
        assert!(!loaded.editor.mouse);
        assert!(
            fs::read_to_string(path)
                .unwrap()
                .starts_with("# retained\n")
        );
    }

    #[test]
    fn equal_keys_in_distinct_mapping_scopes_are_not_duplicates() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(
            &path,
            "editor:\n  tab_width: 2\nprivate:\n  tab_width: 99\n",
        )
        .unwrap();
        persist_setting(&path, SettingId::EditorTabWidth, &SettingValue::Integer(8)).unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "editor:\n  tab_width: 8\nprivate:\n  tab_width: 99\n"
        );
    }

    #[test]
    fn replacing_a_scalar_preserves_every_other_byte() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(
            &path,
            "# mine\neditor:\n    tab_width: 2   # keep this\n    private_option: 'yes'\nunknown: [one, two]\n",
        )
        .unwrap();
        let config =
            persist_setting(&path, SettingId::EditorTabWidth, &SettingValue::Integer(8)).unwrap();
        assert_eq!(config.editor.tab_width, 8);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "# mine\neditor:\n    tab_width: 8   # keep this\n    private_option: 'yes'\nunknown: [one, two]\n"
        );
    }

    #[test]
    fn comment_only_scalar_is_replaced_without_losing_its_comment() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "theme: # pick one\n").unwrap();

        let config =
            persist_setting(&path, SettingId::Theme, &SettingValue::Text("paper".into())).unwrap();

        assert_eq!(config.theme.as_deref(), Some("paper"));
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "theme: 'paper' # pick one\n"
        );
    }

    #[test]
    fn commented_mapping_header_remains_a_writable_parent() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "editor: # settings\n  tab_width: 2\n").unwrap();

        let config =
            persist_setting(&path, SettingId::EditorTabWidth, &SettingValue::Integer(8)).unwrap();

        assert_eq!(config.editor.tab_width, 8);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "editor: # settings\n  tab_width: 8\n"
        );
    }

    #[test]
    fn inserts_missing_keys_and_blocks_without_rewriting_comments() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(
            &path,
            "# heading\neditor:\n  tab_width: 2\n# root\ntheme: paper\n",
        )
        .unwrap();
        persist_setting(
            &path,
            SettingId::EditorSoftWrap,
            &SettingValue::Boolean(true),
        )
        .unwrap();
        persist_setting(&path, SettingId::LspEnable, &SettingValue::Boolean(false)).unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "# heading\neditor:\n  tab_width: 2\n  soft_wrap: true\n# root\ntheme: paper\nlsp:\n  enable: false\n"
        );
    }

    #[test]
    fn lsp_enable_persistence_preserves_flat_and_legacy_server_blocks() {
        for (name, source, expected) in [
            (
                "flat",
                "lsp: # services\n  markdown:\n    command: marksman # keep\n    args: [\"server\"]\n",
                "lsp: # services\n  markdown:\n    command: marksman # keep\n    args: [\"server\"]\n  enable: false\n",
            ),
            (
                "legacy",
                "lsp: # services\n  servers:\n    markdown:\n      command: marksman # keep\n      args: [\"server\"]\n",
                "lsp: # services\n  servers:\n    markdown:\n      command: marksman # keep\n      args: [\"server\"]\n  enable: false\n",
            ),
        ] {
            let directory = TempDir::new();
            let path = directory.path("config.yaml");
            fs::write(&path, source).unwrap();

            let config =
                persist_setting(&path, SettingId::LspEnable, &SettingValue::Boolean(false))
                    .unwrap_or_else(|error| panic!("{name} LSP block was not writable: {error}"));

            assert!(!config.lsp.enable);
            assert_eq!(
                config.lsp.servers["markdown"].command,
                PathBuf::from("marksman")
            );
            assert_eq!(fs::read_to_string(path).unwrap(), expected, "{name}");
        }
    }

    /// The realistic first use: the key is not in the file yet, because it is
    /// off by default and nobody has ever written it down.
    #[test]
    fn fast_pane_keys_is_written_into_a_config_that_never_mentioned_it() {
        assert!(!Config::default().editor.fast_pane_keys);

        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "# mine\neditor:\n  tab_width: 2\n").unwrap();

        let config = persist_setting(
            &path,
            SettingId::EditorFastPaneKeys,
            &SettingValue::Boolean(true),
        )
        .unwrap();

        assert!(config.editor.fast_pane_keys);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "# mine\neditor:\n  tab_width: 2\n  fast_pane_keys: true\n"
        );
    }

    #[test]
    fn run_mode_persists_as_a_typed_unquoted_top_level_choice() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "# keep\nworkspace:\n  state: .editor-state # mine\n").unwrap();

        let config = persist_setting(
            &path,
            SettingId::RunMode,
            &SettingValue::RunMode(RunMode::Mux),
        )
        .unwrap();

        assert_eq!(config.mode(), RunMode::Mux);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "# keep\nworkspace:\n  state: .editor-state # mine\nmode: mux\n"
        );
    }

    #[test]
    fn indent_style_persists_as_a_typed_unquoted_yaml_choice() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "# keep\neditor:\n  tab_width: 4 # mine\n").unwrap();

        let config = persist_setting(
            &path,
            SettingId::EditorIndent,
            &SettingValue::Indent(IndentStyle::Tabs),
        )
        .unwrap();

        assert_eq!(config.editor.indent, IndentStyle::Tabs);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "# keep\neditor:\n  tab_width: 4 # mine\n  indent: tabs\n"
        );
    }

    /// Retirement is what turns a running host into a stopped row, so it is
    /// reachable from the settings view rather than only from the config file.
    /// Zero stays inside the accepted range because it is how "never retire"
    /// is spelled.
    #[test]
    fn idle_retirement_is_an_editable_setting_that_admits_zero() {
        let mut config = Config::default();
        assert_eq!(
            SettingId::WorkspaceIdleRetirementMinutes.configured_value(&config),
            SettingValue::Integer(0)
        );
        assert!(SettingId::ALL.contains(&SettingId::WorkspaceIdleRetirementMinutes));

        for minutes in [30, 0, MAX_IDLE_RETIREMENT_MINUTES] {
            let value = SettingValue::Integer(minutes);
            SettingId::WorkspaceIdleRetirementMinutes
                .apply(&value, &mut config)
                .unwrap();
            assert_eq!(config.workspace.idle_retirement_minutes, minutes);
        }

        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "# keep\nworkspace:\n  mode: persistent\n").unwrap();
        let persisted = persist_setting(
            &path,
            SettingId::WorkspaceIdleRetirementMinutes,
            &SettingValue::Integer(45),
        )
        .unwrap();
        assert_eq!(persisted.workspace.idle_retirement_minutes, 45);
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "# keep\nworkspace:\n  mode: persistent\n  idle_retirement_minutes: 45\n"
        );
    }

    #[test]
    fn insertions_preserve_crlf_line_endings() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "theme: light\r\n").unwrap();
        persist_setting(
            &path,
            SettingId::EditorSoftWrap,
            &SettingValue::Boolean(true),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "theme: light\r\neditor:\r\n  soft_wrap: true\r\n"
        );
    }

    #[test]
    fn creates_a_missing_config_and_quotes_theme_names() {
        let directory = TempDir::new();
        let path = directory.path("nested/config.yaml");
        // Persist validation reads the themes from the file, so first create
        // an ordinary config containing the custom theme.
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "themes:\n  writer's room:\n    accent: '#123456'\n").unwrap();
        persist_setting(
            &path,
            SettingId::Theme,
            &SettingValue::Text("writer's room".into()),
        )
        .unwrap();
        assert!(
            fs::read_to_string(path)
                .unwrap()
                .ends_with("theme: 'writer''s room'\n")
        );

        let fresh = directory.path("fresh/config.yaml");
        persist_setting(
            &fresh,
            SettingId::EditorLineNumbers,
            &SettingValue::Boolean(false),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(fresh).unwrap(),
            "editor:\n  line_numbers: false\n"
        );
    }

    #[test]
    fn refuses_unsafe_yaml_without_modifying_it() {
        let cases = [
            ("editor:\n\ttab_width: 2\n", "tab indentation"),
            ("editor: { tab_width: 2 }\n", "ordinary block mapping"),
            (
                "defaults: &defaults\neditor: *defaults\n",
                "anchors and aliases",
            ),
            (
                "editor:\n  tab_width: 2\n  tab_width: 4\n",
                "duplicate mapping keys",
            ),
        ];
        for (index, (source, expected)) in cases.into_iter().enumerate() {
            let directory = TempDir::new();
            let path = directory.path(&format!("config-{index}.yaml"));
            fs::write(&path, source).unwrap();
            let error =
                persist_setting(&path, SettingId::EditorTabWidth, &SettingValue::Integer(8))
                    .unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
            assert_eq!(fs::read_to_string(path).unwrap(), source);
        }
    }

    #[test]
    fn invalid_typed_result_is_never_written() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        let source = "editor:\n  tab_width: nope\n";
        fs::write(&path, source).unwrap();
        let error = persist_setting(
            &path,
            SettingId::EditorLineNumbers,
            &SettingValue::Boolean(false),
        )
        .unwrap_err();
        assert!(matches!(error, SettingError::InvalidConfig(_)));
        assert_eq!(fs::read_to_string(path).unwrap(), source);
    }

    #[cfg(unix)]
    #[test]
    fn follows_symlink_and_preserves_target_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let directory = TempDir::new();
        let target = directory.path("actual.yaml");
        let link = directory.path("config.yaml");
        fs::write(&target, "editor:\n  soft_wrap: false\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        persist_setting(
            &link,
            SettingId::EditorSoftWrap,
            &SettingValue::Boolean(true),
        )
        .unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            "editor:\n  soft_wrap: true\n"
        );
        assert_eq!(
            fs::metadata(target).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[test]
    fn a_setting_sees_and_keeps_the_themes_and_keys_beside_the_file() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "editor:\n  tab_width: 4\n").unwrap();
        fs::create_dir(directory.path("themes.d")).unwrap();
        fs::write(directory.path("themes.d/mine.yaml"), "accent: '#000002'\n").unwrap();
        fs::create_dir(directory.path("keybinds.d")).unwrap();
        fs::write(
            directory.path("keybinds.d/00-prefixes.yaml"),
            "leader: Ctrl-x\n",
        )
        .unwrap();

        let config =
            persist_setting(&path, SettingId::Theme, &SettingValue::Text("mine".into())).unwrap();

        assert_eq!(config.theme.as_deref(), Some("mine"));
        assert_eq!(config.themes["mine"].accent, "#000002");
        assert_eq!(
            serde_yaml::to_string(config.keys.as_ref().unwrap()).unwrap(),
            "leader: Ctrl-x\n"
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "editor:\n  tab_width: 4\ntheme: 'mine'\n"
        );
    }

    #[test]
    fn the_key_preset_is_saved_under_keys_and_read_back() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "# mine\nkeys:\n  leader: Ctrl-x\n").unwrap();
        let vim = SettingValue::KeyPreset(KeyPreset::Vim);

        let config = persist_setting(&path, SettingId::KeysPreset, &vim).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&config), vim);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# mine\nkeys:\n  leader: Ctrl-x\n  preset: vim\n"
        );

        let runyte = SettingValue::KeyPreset(KeyPreset::Runyte);
        let config = persist_setting(&path, SettingId::KeysPreset, &runyte).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&config), runyte);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# mine\nkeys:\n  leader: Ctrl-x\n  preset: runyte\n"
        );

        // A file without a keys section gains one.
        let bare = directory.path("bare.yaml");
        fs::write(&bare, "editor:\n  tab_width: 4\n").unwrap();
        persist_setting(&bare, SettingId::KeysPreset, &vim).unwrap();
        assert_eq!(
            fs::read_to_string(&bare).unwrap(),
            "editor:\n  tab_width: 4\nkeys:\n  preset: vim\n"
        );
    }

    #[test]
    fn starting_without_a_preset_is_shown_and_kept() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        let null = SettingValue::KeyPreset(KeyPreset::Null);
        let source = "keys:\n  preset: null # only mine\n";
        fs::write(&path, source).unwrap();
        let (config, _) = Config::load(Some(&path)).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&config), null);
        assert_eq!(
            SettingId::KeysPreset.allowed_values(&config),
            ["runyte", "vim", "null"]
        );
        // It is offered only while it is configured.
        assert_eq!(
            SettingId::KeysPreset.allowed_values(&Config::default()),
            ["runyte", "vim"]
        );

        // Saving it again keeps it a null, not the name "null".
        let saved = persist_setting(&path, SettingId::KeysPreset, &null).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&saved), null);
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        let mut applied = Config::default();
        SettingId::KeysPreset.apply(&null, &mut applied).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&applied), null);

        // Each spelling of a null can be changed, the empty one too.
        let vim = SettingValue::KeyPreset(KeyPreset::Vim);
        for (null, patched) in [
            ("preset: null # only mine", "preset: vim # only mine"),
            ("preset: ~", "preset: vim"),
            ("preset:", "preset: vim"),
            ("preset: ", "preset: vim"),
            ("preset: # only mine", "preset: vim # only mine"),
        ] {
            fs::write(&path, format!("keys:\n  {null}\n  leader: Ctrl-x\n")).unwrap();
            let saved = persist_setting(&path, SettingId::KeysPreset, &vim).unwrap();
            assert_eq!(SettingId::KeysPreset.configured_value(&saved), vim);
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                format!("keys:\n  {patched}\n  leader: Ctrl-x\n")
            );
        }
    }

    #[test]
    fn the_last_key_file_decides_between_a_null_and_a_named_preset() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "keys:\n  preset: vim\n").unwrap();
        fs::create_dir(directory.path("keybinds.d")).unwrap();
        let (first, last) = (
            directory.path("keybinds.d/10-first.yaml"),
            directory.path("keybinds.d/20-last.yaml"),
        );
        for (one, two, expected) in [
            ("runyte", "null", KeyPreset::Null),
            ("null", "vim", KeyPreset::Vim),
        ] {
            fs::write(&first, format!("preset: {one}\n")).unwrap();
            fs::write(&last, format!("preset: {two}\n")).unwrap();
            let (config, _) = Config::load(Some(&path)).unwrap();
            assert_eq!(
                SettingId::KeysPreset.configured_value(&config),
                SettingValue::KeyPreset(expected)
            );
        }

        // Saving changes every file that sets it, the nulls too.
        let runyte = SettingValue::KeyPreset(KeyPreset::Runyte);
        persist_setting(&path, SettingId::KeysPreset, &runyte).unwrap();
        for file in [&first, &last] {
            assert_eq!(fs::read_to_string(file).unwrap(), "preset: runyte\n");
        }
    }

    #[test]
    fn a_key_preset_set_in_a_key_file_is_changed_in_that_file() {
        // `:write-config` puts `preset` in keybinds.d/00-prefixes.yaml, which
        // is read after the main file and wins over it.
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "editor:\n  tab_width: 4\n").unwrap();
        fs::create_dir(directory.path("keybinds.d")).unwrap();
        let prefixes = directory.path("keybinds.d/00-prefixes.yaml");
        fs::write(&prefixes, "# generated\npreset: vim\nleader: Ctrl-x\n").unwrap();
        fs::write(
            directory.path("keybinds.d/normal.yaml"),
            "bind:\n  normal:\n    F5: save\n",
        )
        .unwrap();

        let runyte = SettingValue::KeyPreset(KeyPreset::Runyte);
        let config = persist_setting(&path, SettingId::KeysPreset, &runyte).unwrap();

        assert_eq!(SettingId::KeysPreset.configured_value(&config), runyte);
        assert_eq!(
            fs::read_to_string(&prefixes).unwrap(),
            "# generated\npreset: runyte\nleader: Ctrl-x\n"
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "editor:\n  tab_width: 4\n"
        );
        let (loaded, _) = Config::load(Some(&path)).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&loaded), runyte);
    }

    #[test]
    fn a_key_preset_is_changed_in_every_file_that_sets_it() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "keys:\n  preset: runyte\n").unwrap();
        fs::create_dir(directory.path("keybinds.d")).unwrap();
        let first = directory.path("keybinds.d/10-first.yaml");
        let other = directory.path("keybinds.d/15-other.yaml");
        let last = directory.path("keybinds.d/20-last.yaml");
        fs::write(&first, "preset: runyte\n").unwrap();
        fs::write(&other, "leader: Ctrl-x\n").unwrap();
        fs::write(&last, "# mine\npreset: runyte\nleader: Ctrl-x\n").unwrap();

        let vim = SettingValue::KeyPreset(KeyPreset::Vim);
        let config = persist_setting(&path, SettingId::KeysPreset, &vim).unwrap();

        assert_eq!(SettingId::KeysPreset.configured_value(&config), vim);
        assert_eq!(fs::read_to_string(&path).unwrap(), "keys:\n  preset: vim\n");
        assert_eq!(fs::read_to_string(&first).unwrap(), "preset: vim\n");
        assert_eq!(fs::read_to_string(&other).unwrap(), "leader: Ctrl-x\n");
        assert_eq!(
            fs::read_to_string(&last).unwrap(),
            "# mine\npreset: vim\nleader: Ctrl-x\n"
        );
        // Removing the file that decided it leaves the same preset.
        fs::remove_file(&last).unwrap();
        let (loaded, _) = Config::load(Some(&path)).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&loaded), vim);
        fs::remove_file(&first).unwrap();
        let (loaded, _) = Config::load(Some(&path)).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&loaded), vim);
    }

    #[test]
    fn a_key_file_that_cannot_be_patched_leaves_every_file_unchanged() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "keys:\n  preset: runyte\n").unwrap();
        fs::create_dir(directory.path("keybinds.d")).unwrap();
        let flow = directory.path("keybinds.d/20-flow.yaml");
        fs::write(&flow, "{preset: runyte}\n").unwrap();

        let vim = SettingValue::KeyPreset(KeyPreset::Vim);
        persist_setting(&path, SettingId::KeysPreset, &vim).unwrap_err();

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "keys:\n  preset: runyte\n"
        );
        assert_eq!(fs::read_to_string(&flow).unwrap(), "{preset: runyte}\n");
    }

    #[test]
    fn a_key_preset_is_saved_under_an_empty_or_null_keys_section() {
        let directory = TempDir::new();
        let vim = SettingValue::KeyPreset(KeyPreset::Vim);
        for (name, keys, expected) in [
            ("empty.yaml", "keys:", "keys:\n  preset: vim"),
            ("tilde.yaml", "keys: ~", "keys:\n  preset: vim"),
            (
                "null.yaml",
                "keys: null # none yet",
                "keys: # none yet\n  preset: vim",
            ),
        ] {
            let path = directory.path(name);
            fs::write(&path, format!("{keys}\neditor:\n  tab_width: 4\n")).unwrap();

            let config = persist_setting(&path, SettingId::KeysPreset, &vim)
                .unwrap_or_else(|error| panic!("{keys}: {error}"));

            assert_eq!(
                SettingId::KeysPreset.configured_value(&config),
                vim,
                "{keys}"
            );
            assert_eq!(config.editor.tab_width, 4, "{keys}");
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                format!("{expected}\neditor:\n  tab_width: 4\n"),
                "{keys}"
            );
        }
    }

    #[test]
    fn a_key_preset_is_refused_when_keys_is_not_a_mapping() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        let source = "keys: [not, a, mapping]\n";
        fs::write(&path, source).unwrap();
        let vim = SettingValue::KeyPreset(KeyPreset::Vim);

        let error = persist_setting(&path, SettingId::KeysPreset, &vim).unwrap_err();
        assert!(
            error.to_string().contains("keys is not a mapping"),
            "{error}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), source);

        let mut config = Config {
            keys: Some(serde_yaml::Value::Null),
            ..Config::default()
        };
        SettingId::KeysPreset.apply(&vim, &mut config).unwrap();
        assert_eq!(SettingId::KeysPreset.configured_value(&config), vim);
    }

    #[test]
    fn write_config_refuses_when_any_file_it_would_write_exists() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        let mut config = Config::default().with_builtin_defaults();
        config.keys = Some(serde_yaml::from_str("bind:\n  normal:\n    F5: save\n").unwrap());
        fs::create_dir(directory.path("keybinds.d")).unwrap();
        fs::write(directory.path("keybinds.d/normal.yaml"), "# mine\n").unwrap();
        fs::write(directory.path("keybinds.d/50-extra.yaml"), "# extra\n").unwrap();

        let error = write_config(&path, &config, false).unwrap_err();
        assert!(
            matches!(error, SettingError::AlreadyExists(ref existing) if *existing == directory.path("keybinds.d/normal.yaml"))
        );
        assert!(!path.exists());

        let written = write_config(&path, &config, true).unwrap();
        assert_eq!(
            written,
            [
                directory.path("keybinds.d/insert.yaml"),
                directory.path("keybinds.d/normal.yaml"),
                directory.path("keybinds.d/replace.yaml"),
                directory.path("keybinds.d/select.yaml"),
                path.clone(),
            ]
        );
        assert!(
            fs::read_to_string(directory.path("keybinds.d/normal.yaml"))
                .unwrap()
                .starts_with("bind:\n  normal:\n    F5: save\n")
        );
        // A file it did not write is left where it was.
        assert_eq!(
            fs::read_to_string(directory.path("keybinds.d/50-extra.yaml")).unwrap(),
            "# extra\n"
        );
    }

    #[test]
    fn write_config_accepts_bindings_in_the_vim_presets_modes() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        let mut config = Config::default().with_builtin_defaults();
        config.keys = Some(
            serde_yaml::from_str("preset: vim\nbind:\n  vim-normal:\n    F5: save\n").unwrap(),
        );
        let written = write_config(&path, &config, true).unwrap();
        assert!(
            written
                .iter()
                .any(|file| fs::read_to_string(file).unwrap().contains("vim-normal:"))
        );
        // Load reports a conflicting motion shorthand without refusing the
        // file, so writing does not refuse it either.
        config.editor.selecting_motions = true;
        config.editor.selecting_motions_authored = true;
        config.modes = Some(serde_yaml::from_str("directory: {motions: move}\n").unwrap());
        write_config(&path, &config, true).unwrap();
        config.modes = None;
        // Bindings are still validated against the preset's graph.
        config.keys = Some(
            serde_yaml::from_str("preset: vim\nbind:\n  vim-normal:\n    F5: no-such-action\n")
                .unwrap(),
        );
        assert!(matches!(
            write_config(&path, &config, true),
            Err(SettingError::InvalidConfig(message)) if message.contains("no-such-action")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn write_config_refuses_a_link_and_replaces_its_target_when_forced() {
        use std::os::unix::fs::PermissionsExt;
        let directory = TempDir::new();
        let target = directory.path("actual.yaml");
        let link = directory.path("config.yaml");
        fs::write(&target, "# mine\n").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let mut config = Config::default().with_builtin_defaults();
        config.editor.tab_width = 7;

        let error = write_config(&link, &config, false).unwrap_err();
        assert!(matches!(error, SettingError::AlreadyExists(ref path) if *path == link));
        assert_eq!(fs::read_to_string(&target).unwrap(), "# mine\n");

        write_config(&link, &config, true).unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            parse_config(&fs::read_to_string(&target).unwrap())
                .unwrap()
                .editor
                .tab_width,
            7
        );
        assert_eq!(
            fs::metadata(target).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[cfg(unix)]
    #[test]
    fn broken_symlink_is_rejected_without_replacing_the_link() {
        let directory = TempDir::new();
        let target = directory.path("missing.yaml");
        let link = directory.path("config.yaml");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let error = persist_setting(
            &link,
            SettingId::EditorSoftWrap,
            &SettingValue::Boolean(true),
        )
        .unwrap_err();

        assert!(matches!(error, SettingError::Io { .. }));
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!target.exists());
    }

    #[test]
    fn failed_validation_leaves_no_temporary_file() {
        let directory = TempDir::new();
        let path = directory.path("config.yaml");
        fs::write(&path, "theme: light\n").unwrap();
        let error = persist_setting(
            &path,
            SettingId::Theme,
            &SettingValue::Text("not-installed".into()),
        )
        .unwrap_err();
        assert!(matches!(error, SettingError::InvalidValue { .. }));
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
    }
}
