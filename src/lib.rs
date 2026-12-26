// SPDX-License-Identifier: MPL-2.0

//! Runyte is an editor-first, agent-ready terminal workspace for software
//! development. It combines modal text editing, file management, terminal
//! multiplexing, a Git interface with worktree support, and persistent sessions
//! with detachable clients.

pub mod about;
pub mod app;
pub mod block_selection;
pub mod buffer;
pub mod changes_tree;
pub mod cli;
pub mod clipboard;
pub mod command;
pub mod config;
pub mod content_alignment;
#[cfg(windows)]
pub mod cwd_handoff;
pub mod diff;
pub mod diff_view;
pub mod directory_buffer;
pub mod directory_listing;
pub mod directory_tree;
#[cfg(windows)]
mod drive_list;
pub mod external_open;
pub mod feedback;
pub mod file_monitor;
pub mod file_picker;
pub mod finder;
pub mod fs_plan;
pub mod git;
pub mod git_monitor;
pub mod grapheme;
pub mod hash;
pub mod headless;
pub mod help;
pub(crate) mod help_document;
#[cfg(windows)]
pub mod helper_job;
pub mod indentation;
pub mod input;
pub mod input_grammar;
pub mod jump_labels;
pub mod jumplist;
pub mod key_hints;
pub mod key_spelling;
pub mod keymap;
pub mod launch;
pub mod layout;
pub mod log;
#[cfg(unix)]
pub mod login_environment;
pub mod lsp;
pub mod lsp_trust;
pub mod manual;
pub mod markdown;
#[cfg(any(unix, windows))]
pub mod mcp;
pub mod media;
pub(crate) mod merge_review_layout;
#[cfg(any(unix, windows))]
mod native_path;
mod navigation_target;
pub mod notification;
pub mod pasted_image;
pub mod path_safety;
pub mod picker;
pub mod pipe;
mod private_storage;
#[cfg(unix)]
pub mod process_group;
pub mod project_root;
#[cfg(any(unix, windows))]
pub mod protocol;
pub mod review_diff;
pub mod review_file;
pub mod review_hunks;
pub mod row_hints;
pub mod scan_boundary;
pub mod selection;
pub mod service_health;
mod session_strip;
pub mod settings;
pub mod snapshot;
pub mod startup;
mod structural_selection;
pub mod syntax;
pub mod table;
mod table_layout;
pub mod terminal;
#[doc(hidden)]
pub mod test_support;
pub mod text;
pub(crate) mod text_object;
pub mod tui;
pub mod tutorial;
pub mod ui;
#[cfg(any(unix, windows))]
pub(crate) mod user_paths;
pub mod verified_keymaps;
#[cfg(windows)]
mod windows_executable;
#[cfg(windows)]
mod windows_fs;
#[cfg(windows)]
mod windows_process;
pub(crate) mod word_class;
pub mod word_index;
pub mod workspace;
pub mod workspace_search;
pub mod workspace_state;
pub mod wrap;

/// Experimental extension wire contract and process service.
pub mod plugin;

pub mod document_preview;

/// The editor release shared by all bundled executables and protocols.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
