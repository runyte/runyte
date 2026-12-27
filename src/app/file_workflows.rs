// SPDX-License-Identifier: MPL-2.0

//! File, directory-buffer, pane, and side-by-side comparison workflows.

#[cfg(all(test, unix))]
#[path = "tests/host_directory_identity.rs"]
mod host_directory_identity;
#[cfg(all(test, unix))]
#[path = "tests/host_open_atomicity.rs"]
mod host_open_atomicity;

// Application-module dependencies:
use super::{
    App, Axis, Buffer, BufferKind, CommandRefusal, ContentAlignment, ContentLayout, DiffSession,
    DiffSide, DirectoryReloadConfirmation, DirectoryView, Edge, FileObservation,
    FileReloadConfirmation, FsConfirmation, FsOperation, FsPlan, GeneratedViewIdentity, HashSet,
    InputGrammar, Layout, ListAction, ListPicker, MAX_DIFF_BYTES, MaximizedPane, MaximizedView,
    Mode, PaneDirectory, Path, PathBuf, PickerItem, PromptKind, Result, Selection,
    SelectionSemantics, Side, TerminalId, Transaction, TransferMode, bail, buffer_language,
    diff_row_for_identity, diff_row_identity, ensure, expand_home_path, external_open,
    external_opening, fs, open_or_new_at_identity, resolved_operation_path,
    trailing_whitespace_changes,
};
use crate::{
    directory_buffer::ListingView,
    settings::{SettingId, SettingValue},
};

/// Whether a native save actually completed an ordinary file write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SaveDisposition {
    Written,
    NotWritten,
}

/// Bounds retained hook metadata before a native overwrite is approved.
pub(crate) const PROVIDER_SAVE_HOOK_LIMIT: usize = 4096;

#[derive(Debug)]
pub(crate) struct ProviderSavePreviewLimit;

impl std::fmt::Display for ProviderSavePreviewLimit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(
            "Overwrite preview exceeds 4096 whitespace changes; trim the document before saving",
        )
    }
}

impl std::error::Error for ProviderSavePreviewLimit {}

/// An immutable hook preview; only this module constructs its transaction.
pub(crate) struct ProviderSavePreview {
    pub source_revision: u64,
    pub snapshot: crate::buffer::ProviderSave,
    hooks: Transaction,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReloadDispatch {
    Provider,
    Directory,
    GitStatus,
    GitBranches,
    GitWorktrees,
    GitLog,
    GitNetwork,
    GitStash,
    File,
}

/// What a split reports, named for the border it draws rather than for the
/// axis it splits along.
fn split_status(axis: Axis) -> &'static str {
    match axis {
        Axis::Horizontal => "vertical split",
        Axis::Vertical => "horizontal split",
    }
}

pub(super) fn reload_dispatch(kind: &BufferKind) -> ReloadDispatch {
    match kind {
        BufferKind::Provider(_) => ReloadDispatch::Provider,
        BufferKind::Directory => ReloadDispatch::Directory,
        BufferKind::GitStatus => ReloadDispatch::GitStatus,
        BufferKind::GitBranches => ReloadDispatch::GitBranches,
        BufferKind::GitWorktrees => ReloadDispatch::GitWorktrees,
        BufferKind::GitNetwork => ReloadDispatch::GitNetwork,
        BufferKind::GitLog => ReloadDispatch::GitLog,
        BufferKind::GitStash => ReloadDispatch::GitStash,
        _ => ReloadDispatch::File,
    }
}

impl App {
    /// Opens the selected path, or the complete path-like token under a bare
    /// caret. Relative paths use the same two editor contexts as path
    /// completion: beside the active file or explorer, then the project root.
    pub(super) fn goto_file_under_cursor(&mut self) -> Result<()> {
        let buffer = self.active().buffer;
        let range = self.active().selection.primary();
        let source = self.buffers[buffer].markdown_render_source();
        let directory = self.buffer_directory(source.unwrap_or(buffer));
        let (requested_text, inferred) = if range.is_empty()
            && !self.active().selection.mode_imposed_linewise()
        {
            let markdown_link = if let Some(source) = source {
                self.markdown_positions.get(&buffer).and_then(|positions| {
                    self.markdown_link_at(source, positions.to_source(range.head))
                })
            } else if self.is_markdown_document(buffer) {
                self.markdown_link_at(buffer, range.head)
            } else {
                None
            };
            if let Some(link) = &markdown_link
                && crate::navigation_target::web_url(link).is_none()
                && let Some((path, fragment)) = link.split_once('#')
            {
                return self.follow_markdown_anchor(path, fragment, directory);
            }
            let row = self.buffers[buffer].offset_to_row(range.head);
            let start = self.buffers[buffer].line_to_offset(row);
            let line =
                self.buffers[buffer].slice(start, start + self.buffers[buffer].line_len(row));
            let inferred = markdown_link.is_none();
            (
                markdown_link
                    .or_else(|| crate::navigation_target::under_cursor(&line, range.head - start)),
                inferred,
            )
        } else {
            let (from, to) = self.operative_range(&range);
            (Some(self.buffers[buffer].slice(from, to)), false)
        };
        self.open_navigation_target(requested_text, directory, inferred)
    }

    /// Follows a Markdown link that names a heading: `#heading` in the
    /// document under the cursor, or `file.md#heading` in another one. The
    /// file part resolves exactly as any other `gf` path; the heading is found
    /// by its anchor in the Markdown source, so no language server is needed.
    fn follow_markdown_anchor(
        &mut self,
        path: &str,
        fragment: &str,
        directory: Option<PathBuf>,
    ) -> Result<()> {
        if path.is_empty() {
            let page = self.active().buffer;
            let source = self.buffers[page].markdown_render_source().unwrap_or(page);
            let text = self.buffers[source].text().to_string();
            let Some(offset) = crate::markdown::heading_anchor(&text, fragment) else {
                self.action_failed(format!("heading not found: #{fragment}"));
                return Ok(());
            };
            let offset = if source == page {
                offset.line
            } else {
                self.markdown_positions
                    .get(&page)
                    .map_or(offset.line, |positions| positions.to_page(offset.text))
            };
            self.push_jump();
            let pane = self.active_mut();
            pane.replace_selection(Selection::point(offset));
            pane.preserve_scroll = false;
            return Ok(());
        }
        let candidates = self.navigation_candidates(path, directory);
        match candidates.as_slice() {
            [file] => self.open_file_at_heading(file.clone(), fragment),
            [] => self.open_navigation_candidates(path, candidates),
            _ => {
                self.open_navigation_candidates(path, candidates)?;
                // The choice still has a heading to land on once it is made.
                for action in &mut self.list_actions {
                    if let ListAction::OpenPath(file) = action {
                        *action = ListAction::OpenPathAtHeading(
                            std::mem::take(file),
                            fragment.to_owned(),
                        );
                    }
                }
                Ok(())
            }
        }
    }

    /// Opens `file` and puts the caret on the heading `fragment` names. A
    /// directory opens as an explorer with nothing to look for.
    pub(super) fn open_file_at_heading(&mut self, file: PathBuf, fragment: &str) -> Result<()> {
        if !file.is_file() {
            return self.open_file(file);
        }
        let was_showing = self.active().buffer;
        self.open_file(file.clone())?;
        let buffer = self.active().buffer;
        // A binary file is handed to an external program instead and leaves
        // no document to look for the heading in.
        let opened = self.buffers[buffer]
            .path
            .as_deref()
            .and_then(|opened| opened.canonicalize().ok());
        if opened != Some(file) {
            return Ok(());
        }
        let text = self.buffers[buffer].text().to_string();
        let heading = crate::markdown::heading_anchor(&text, fragment);
        if let Some(offset) = heading {
            let pane = self.active_mut();
            pane.replace_selection(Selection::point(offset.line));
            pane.preserve_scroll = false;
        }
        self.resume_markdown_page(was_showing);
        let page = self.active().buffer;
        match heading {
            // The page shows the heading's text without its markers, so the
            // caret lands there, as `#heading` does within a page.
            Some(offset) if page != buffer => {
                let offset = self
                    .markdown_positions
                    .get(&page)
                    .map_or(0, |positions| positions.to_page(offset.text));
                let pane = self.active_mut();
                pane.replace_selection(Selection::point(offset));
                pane.preserve_scroll = false;
            }
            Some(_) => {}
            None => self.action_failed(format!("heading not found: #{fragment}")),
        }
        Ok(())
    }

    fn markdown_link_at(&self, buffer: usize, offset: usize) -> Option<String> {
        let buffer = &self.buffers[buffer];
        let offset = offset.min(buffer.len_chars());
        let row = buffer.offset_to_row(offset);
        let start = buffer.line_to_offset(row);
        let line = buffer.slice(start, start + buffer.line_len(row));
        crate::markdown::link_under_cursor(&line, offset - start)
    }

    pub(super) fn open_navigation_target(
        &mut self,
        requested_text: Option<String>,
        directory: Option<PathBuf>,
        inferred: bool,
    ) -> Result<()> {
        let Some(requested_text) =
            requested_text.filter(|text| !text.is_empty() && !text.contains(['\n', '\r']))
        else {
            self.action_failed("no path or link under the cursor");
            return Ok(());
        };
        if let Some(url) = crate::navigation_target::web_url(&requested_text) {
            self.dispatch_external_open(external_opening::Intent::Browser(url));
            return Ok(());
        }

        let candidates = if inferred {
            self.inferred_navigation_candidates(&requested_text, directory)
        } else {
            self.navigation_candidates(&requested_text, directory)
        };
        self.open_navigation_candidates(&requested_text, candidates)
    }

    /// Sentence punctuation is optional only for a target inferred from a
    /// caret. Prefer the literal name, including its punctuation, when it
    /// exists; then try successively shorter names until one resolves.
    fn inferred_navigation_candidates(
        &self,
        requested_text: &str,
        directory: Option<PathBuf>,
    ) -> Vec<PathBuf> {
        let candidates = self.navigation_candidates(requested_text, directory.clone());
        if !candidates.is_empty() {
            return candidates;
        }
        let mut trimmed = requested_text;
        while let Some(shorter) =
            trimmed.strip_suffix(['.', ',', ':', ';', '!', '?', ')', ']', '}'])
        {
            if shorter.is_empty() {
                break;
            }
            trimmed = shorter;
            let candidates = self.navigation_candidates(trimmed, directory.clone());
            if !candidates.is_empty() {
                return candidates;
            }
        }
        candidates
    }

    /// The existing files and directories a relative or absolute path names,
    /// beside `directory` first and then under the project root.
    ///
    /// A link usually spells a space as `%20` and a non-ASCII name in escaped
    /// UTF-8, but `%` is also an ordinary file-name character. The path as
    /// written is tried first; only when nothing has that name is it decoded.
    fn navigation_candidates(
        &self,
        requested_text: &str,
        directory: Option<PathBuf>,
    ) -> Vec<PathBuf> {
        let candidates = self.literal_navigation_candidates(requested_text, directory.clone());
        let decoded = crate::navigation_target::percent_decode(requested_text);
        if candidates.is_empty() && decoded != requested_text {
            return self.literal_navigation_candidates(&decoded, directory);
        }
        candidates
    }

    pub(super) fn literal_navigation_candidates(
        &self,
        requested_text: &str,
        directory: Option<PathBuf>,
    ) -> Vec<PathBuf> {
        let requested = expand_home_path(
            PathBuf::from(requested_text),
            self.home_directory.as_deref(),
        );
        let mut unresolved = Vec::new();
        if requested.is_absolute() {
            unresolved.push(requested);
        } else {
            if let Some(directory) = directory {
                unresolved.push(directory.join(&requested));
            }
            // Without a workspace there is no project root to resolve against.
            if !self.is_editor_mode() {
                unresolved.push(self.project_root.join(requested));
            }
        }

        let mut seen = HashSet::new();
        unresolved
            .into_iter()
            .filter_map(|path| path.canonicalize().ok())
            .filter(|path| path.is_file() || path.is_dir())
            .filter(|path| seen.insert(path.clone()))
            .collect()
    }

    fn open_navigation_candidates(
        &mut self,
        requested_text: &str,
        candidates: Vec<PathBuf>,
    ) -> Result<()> {
        match candidates.as_slice() {
            [] => self.action_failed(format!("path not found: {requested_text}")),
            [path] => self.open_document(path.clone())?,
            _ => {
                let items = candidates
                    .iter()
                    .enumerate()
                    .map(|(index, path)| PickerItem::new(path.display().to_string(), "", index))
                    .collect();
                self.list_actions = candidates.into_iter().map(ListAction::OpenPath).collect();
                self.list = Some(ListPicker::new("Go to file", items));
            }
        }
        Ok(())
    }

    pub(super) fn open_explorer(&mut self, requested: Option<PathBuf>) -> Result<()> {
        let root = if let Some(path) = requested {
            self.resolve_working_path(path)
        } else {
            self.working_directory.clone()
        };
        let root = fs::canonicalize(&root)
            .map_err(|error| anyhow::anyhow!("failed to open {}: {error}", root.display()))?;
        anyhow::ensure!(root.is_dir(), "{} is not a directory", root.display());
        self.open_file(root)
    }

    pub(super) fn open_explorer_system(&mut self) {
        if !self.active_buffer().is_directory() {
            self.action_failed("the active pane is not showing a directory buffer");
            return;
        }
        let directory = self
            .active_buffer()
            .path
            .as_ref()
            .expect("directory buffers have paths");
        self.dispatch_external_open(external_opening::Intent::Directory(directory.clone()));
    }

    pub(super) fn open_active_directory_explorer(&mut self) -> Result<()> {
        let source = self
            .active_buffer()
            .markdown_render_source()
            .unwrap_or(self.active().buffer);
        let buffer = &self.buffers[source];
        let file = if matches!(buffer.kind, BufferKind::File) {
            buffer.path.clone()
        } else {
            buffer.media_path.clone()
        };
        let directory = self
            .buffer_directory(source)
            .unwrap_or_else(|| self.working_directory.clone());
        self.open_explorer(Some(directory))?;
        if let Some(file) = file {
            if let Some(confirmation) = &mut self.directory_reload_confirmation {
                confirmation.focus_entry = Some(file);
            } else {
                self.focus_directory_entry(&file);
            }
        }
        Ok(())
    }

    /// Files and media sources contribute their parent, explorers their current
    /// directory, and pathless views fall back to the directory controlled by `:cd`.
    pub(super) fn active_directory(&self) -> PathBuf {
        self.buffer_directory(self.active().buffer)
            .unwrap_or_else(|| self.working_directory.clone())
    }

    pub(super) fn quit_here_directory(&self) -> PathBuf {
        self.buffer_directory(self.active().buffer)
            .or_else(|| self.active().last_explorer_directory.clone())
            .unwrap_or_else(|| self.working_directory.clone())
    }

    pub(super) fn buffer_directory(&self, buffer: usize) -> Option<PathBuf> {
        let buffer = &self.buffers[buffer];
        buffer
            .path
            .as_deref()
            .or(buffer.media_path.as_deref())
            .and_then(|path| {
                if buffer.is_directory() {
                    Some(path)
                } else {
                    path.parent()
                }
            })
            .map(Path::to_path_buf)
    }

    pub(super) fn move_working_directory(&mut self, directory: PathBuf) -> Result<()> {
        self.working_directory = directory.clone();
        if self.active_buffer().is_directory() {
            self.open_file(directory.clone())?;
            // A dirty explorer leaves its own discard question in the status
            // line. The working directory has still changed; confirmation is
            // only about replacing the edited directory listing.
            if self.directory_reload_confirmation.is_some() {
                return Ok(());
            }
        }
        self.status(format!("working directory: {}", directory.display()));
        Ok(())
    }

    pub(super) fn resolve_working_path(&self, path: PathBuf) -> PathBuf {
        let path = expand_home_path(path, self.home_directory.as_deref());
        if path.is_absolute() {
            path
        } else {
            self.working_directory.join(path)
        }
    }

    pub(super) fn selected_directory_entry(&self) -> Result<Option<PathBuf>> {
        let row = self.cursor_position().row;
        self.active_buffer().directory_entry_path(row)
    }

    pub(super) fn open_directory_entry(&mut self) -> Result<()> {
        #[cfg(windows)]
        if self.active_buffer().is_drive_list() {
            return self.open_selected_drive();
        }
        let Some(path) = self.selected_directory_entry()? else {
            self.status("no directory entry on this row");
            return Ok(());
        };
        self.open_document(path)?;
        // An explorer entry is an object to visit, not text to keep
        // extending. This also collapses a selection produced by `/` before
        // the next buffer or directory listing receives input. A dirty
        // explorer has not moved yet; its confirmation completes this step.
        if self.directory_reload_confirmation.is_none()
            && self.prompt_kind != PromptKind::ExternalProgram
        {
            self.enter_normal_mode();
        }
        Ok(())
    }

    pub(super) fn open_parent_directory(&mut self) -> Result<()> {
        let Some((child, parent)) = self
            .active_buffer()
            .path
            .as_deref()
            .and_then(|child| Path::parent(child).map(|parent| (child, parent)))
            .map(|(child, parent)| (child.to_path_buf(), parent.to_path_buf()))
        else {
            // A drive root has no parent directory, but it has siblings: the
            // other drives. The list of them is what lies above it. A share
            // root, and the list itself, have nothing above them.
            #[cfg(windows)]
            if self.active_buffer().is_directory()
                && let Some(drive) = self
                    .active_buffer()
                    .path
                    .as_deref()
                    .and_then(crate::drive_list::root_letter)
            {
                let drives = crate::drive_list::mounted();
                if !drives.is_empty() {
                    self.show_drive_list(&drives, drive);
                    return Ok(());
                }
            }
            self.status("already at the filesystem root");
            return Ok(());
        };
        self.open_file(parent)?;
        if let Some(confirmation) = &mut self.directory_reload_confirmation {
            confirmation.focus_entry = Some(child);
        } else {
            self.focus_directory_entry(&child);
            self.enter_normal_mode();
        }
        Ok(())
    }

    /// Shows the drive list in this pane, on the row of the drive just left.
    ///
    /// The list is regenerated every time it is shown, so a drive mounted or
    /// removed since is right the next time the parent key leads here. The
    /// explorer the pane came from is left as it was, unsaved edits included:
    /// this is a different buffer, and nothing has been retargeted.
    #[cfg(windows)]
    pub(super) fn show_drive_list(&mut self, drives: &[char], left: char) {
        self.remember_active_directory_view();
        let buffer = self.open_virtual_page(
            GeneratedViewIdentity::DriveList,
            crate::buffer::DRIVE_LIST_NAME.to_owned(),
            &crate::drive_list::listing(drives),
            ContentAlignment::default(),
        );
        // Another pane may be showing the list that was just replaced, on a
        // row the new text no longer has.
        self.normalize_buffer(buffer);
        if let Some(row) = drives.iter().position(|drive| *drive == left) {
            let offset = self.buffers[buffer].line_to_offset(row);
            let pane = self.active_mut();
            pane.replace_selection(Selection::point(offset));
            pane.preserve_scroll = false;
        }
        self.status("drives");
    }

    /// Opens the root of the drive on the selected row of the drive list.
    ///
    /// A drive that is not ready, such as an empty card reader or a
    /// disconnected network drive, reports its error here and leaves the list
    /// in place. Asking first matters: a root that cannot be read is not a
    /// directory to the ordinary open, which would offer it as a new file.
    #[cfg(windows)]
    fn open_selected_drive(&mut self) -> Result<()> {
        let row = self.cursor_position().row;
        let Some(drive) = crate::drive_list::row_letter(&self.active_buffer().line_string(row))
        else {
            self.status("no drive on this row");
            return Ok(());
        };
        // An ordinary row is opened beneath its listing's directory and so
        // inherits that directory's spelling. The list has no directory, so a
        // root takes the spelling of the explorer this pane will show it in:
        // verbatim when that one is, as a canonical path is. Going up to the
        // list and back is then the same directory to that explorer, which
        // neither asks about its unsaved edits nor loses its place.
        let verbatim = self
            .reusable_pane_directory_buffer()
            .and_then(|buffer| self.buffers[buffer].path.as_deref())
            .is_some_and(crate::drive_list::is_verbatim);
        let root = crate::drive_list::root(drive, verbatim);
        if let Err(error) = fs::metadata(&root) {
            bail!("cannot open {drive}:\\: {error}");
        }
        self.open_file(root)?;
        if self.directory_reload_confirmation.is_none() {
            self.enter_normal_mode();
        }
        Ok(())
    }

    /// Selects `path` in the active explorer when it is present in the
    /// projection. A hidden child can legitimately be absent when `-` opens a
    /// parent whose dotfiles are filtered, in which case the ordinary saved
    /// view (or the first row) remains intact.
    pub(super) fn focus_directory_entry(&mut self, path: &Path) {
        let buffer = self.active().buffer;
        if !self.buffers[buffer].is_directory() {
            return;
        }
        let row = (0..self.buffers[buffer].len_lines()).find(|row| {
            self.buffers[buffer]
                .directory_entry_path(*row)
                .ok()
                .flatten()
                .as_deref()
                == Some(path)
        });
        let Some(row) = row else {
            return;
        };
        let offset = self.buffers[buffer].line_to_offset(row);
        let pane = self.active_mut();
        pane.replace_selection(Selection::point(offset));
        pane.preserve_scroll = false;
    }

    pub(super) fn refresh_directory(&mut self) -> Result<()> {
        let buffer = self.active().buffer;
        if self.buffers[buffer].dirty {
            let confirmation = DirectoryReloadConfirmation {
                buffer,
                destination: None,
                focus_entry: None,
            };
            self.set_directory_reload_confirmation(confirmation);
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            self.status_confirmation();
            return Ok(());
        }
        self.reload_directory_buffer(buffer)
    }

    /// Shows or hides dotfiles in every explorer.
    ///
    /// A listing is a projection of one preference, so a pane that is not
    /// active must not be left contradicting it: every clean explorer is
    /// re-read, the active one first so the visible pane is right even if a
    /// background listing has since gone missing. A dirty explorer keeps its
    /// text, since re-reading would discard edits that never reached a write
    /// plan, and the active one refuses the toggle outright rather than
    /// silently disagreeing with the preference it just changed.
    /// The view every explorer is currently asked to project.
    pub(super) fn listing_view(&self) -> ListingView {
        ListingView::from_config(&self.config.editor)
    }

    pub(super) fn toggle_hidden_files(&mut self) -> Result<()> {
        let showing = self.config.editor.show_hidden_files;
        self.change_explorer_setting(
            SettingId::EditorShowHiddenFiles,
            SettingValue::Boolean(!showing),
        )
    }

    pub(super) fn toggle_directory_details(&mut self) -> Result<()> {
        let showing = self.config.editor.explorer_details;
        self.change_explorer_setting(
            SettingId::EditorExplorerDetails,
            SettingValue::Boolean(!showing),
        )
    }

    /// Applies one explorer setting, saves it, and brings every listing up to
    /// date.
    ///
    /// The three explorer keys are shortcuts to settings rather than a state
    /// of their own, so each goes through here and each is written to the
    /// configuration file. A save that fails does not withhold the change:
    /// `persist_setting` refuses a document it cannot patch safely and there
    /// may be no configuration path at all, neither of which is a reason to
    /// leave an explorer showing something other than what was asked for. The
    /// setting applies to this session and the status line says it was not
    /// saved.
    pub(super) fn change_explorer_setting(
        &mut self,
        setting: SettingId,
        value: SettingValue,
    ) -> Result<()> {
        let active = self.active().buffer;
        // The bindings are explorer-scoped, but the command palette reaches
        // every command by name from any view.
        anyhow::ensure!(
            self.buffers[active].is_directory(),
            "{} can only be changed in an explorer",
            setting.descriptor().title.to_lowercase()
        );
        // Hidden files and the sort order re-read and re-project the listing,
        // which would discard edited rows. Details are a prefix over the rows
        // already present, so they remain available on a modified explorer.
        if setting != SettingId::EditorExplorerDetails {
            anyhow::ensure!(
                !self.buffers[active].dirty,
                "explorer has unsaved edits; write or refresh them before changing {}",
                setting.descriptor().title.to_lowercase()
            );
        }
        setting.apply(&value, &mut self.config)?;
        let saved = self.save_explorer_setting(setting, &value);
        self.refresh_listings(Some(active))?;
        let unsaved = match saved {
            Ok(()) => String::new(),
            Err(reason) => format!(" · not saved: {reason}"),
        };
        self.status(format!("{}: {value}{unsaved}", setting.descriptor().title));
        Ok(())
    }

    /// Offers the listing orders as a flat list, marking the one in force.
    ///
    /// One row per value rather than a setting to enter and then a value to
    /// choose: the explorer's other two settings are booleans that the
    /// contextual menu toggles outright, so this list has one thing to say and
    /// says all of it at once. The row already in use is marked, which makes
    /// the list readable as the current state rather than only as a menu.
    pub(super) fn choose_explorer_order(&mut self) -> Result<()> {
        let active = self.active().buffer;
        anyhow::ensure!(
            self.buffers[active].is_directory(),
            "the listing order can only be chosen in an explorer"
        );
        let setting = SettingId::EditorExplorerSort;
        let effective = setting.configured_value(&self.config);
        let saved = setting.configured_value(&self.persisted_config);
        let values = self.setting_values(setting);
        let mut selected = 0;
        let items = values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let detail = if *value == effective {
                    selected = index;
                    "selected"
                } else if *value == saved {
                    "saved"
                } else {
                    ""
                };
                PickerItem::new(value.to_string(), detail, index)
            })
            .collect();
        self.list_actions = values
            .into_iter()
            .map(|value| ListAction::ExplorerSetting { setting, value })
            .collect();
        let mut picker = ListPicker::new(setting.descriptor().key, items).as_choice("to save");
        picker.selected = selected;
        self.settings_view = None;
        self.list = Some(picker);
        Ok(())
    }

    /// Writes an explorer setting to the configuration file, reporting why not
    /// rather than failing the change.
    fn save_explorer_setting(
        &mut self,
        setting: SettingId,
        value: &SettingValue,
    ) -> Result<(), String> {
        let Some(path) = self.config_path.clone() else {
            return Err("no configuration file is loaded".to_owned());
        };
        match crate::settings::persist_setting(&path, setting, value) {
            Ok(updated) => {
                self.persisted_config = updated;
                self.refresh_settings_buffers();
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    /// Brings every explorer into line with the configured view.
    ///
    /// `first` is refreshed before the rest so the pane being looked at
    /// settles first. A dirty listing is not re-read: re-projecting it would
    /// throw away edits that have not been applied yet.
    pub(super) fn refresh_listings(&mut self, first: Option<usize>) -> Result<()> {
        let view = self.listing_view();
        let listings = first
            .into_iter()
            .chain((0..self.buffers.len()).filter(|buffer| Some(*buffer) != first))
            .filter(|buffer| self.buffers[*buffer].is_directory())
            .collect::<Vec<_>>();
        for buffer in listings {
            if self.buffers[buffer].dirty {
                // Details do not re-read the listing, so a modified explorer
                // still follows that half of the view.
                self.buffers[buffer].set_directory_details(view.details)?;
            } else {
                self.reload_directory_buffer(buffer)?;
            }
            // Showing or hiding the details changes the width of the row
            // prefix, which the panes on this buffer may be scrolled into.
            for pane in self.panes.values_mut().filter(|pane| pane.buffer == buffer) {
                pane.row_prefix_scroll = 0;
            }
        }
        Ok(())
    }

    pub(super) fn reload_directory_buffer(&mut self, buffer: usize) -> Result<()> {
        ensure!(
            !self.document_mutation_pending(buffer),
            "Filesystem write is pending"
        );
        let view = self.listing_view();
        self.buffers
            .get_mut(buffer)
            .ok_or_else(|| anyhow::anyhow!("directory buffer is gone"))?
            .reload_directory(view)?;
        self.settle_reloaded_directory(buffer);
        Ok(())
    }

    /// The bookkeeping a freshly read listing needs once it is in place. Split
    /// from the read so a listing read before its buffer joins the editor can
    /// still be settled the same way.
    fn settle_reloaded_directory(&mut self, buffer: usize) {
        self.clear_syntax_history(buffer);
        self.retire_syntax(buffer);
        self.forget_directory_view(buffer);
        self.forget_directory_jumps(buffer);
        self.normalize_buffer(buffer);
        self.status("directory refreshed");
    }

    /// Drops the remembered view of whatever directory a buffer is showing,
    /// because a re-read listing may not have the row that was under the
    /// caret.
    pub(super) fn forget_directory_view(&mut self, buffer: usize) {
        if let Some(path) = self.buffers[buffer].path.as_deref() {
            self.directory_views.remove(path);
        }
    }

    fn remember_active_directory_view(&mut self) {
        let buffer = self.active().buffer;
        if self.buffers[buffer].is_directory()
            && let Some(path) = self.buffers[buffer].path.clone()
        {
            let view = DirectoryView::from_pane(self.active());
            self.directory_views.insert(path, view);
        }
    }

    /// Whether some pane other than the active one is showing or reserving a
    /// buffer.
    ///
    /// Showing counts as well as reserving, because a pane can display a
    /// directory buffer it never claimed — the startup explorer, before it has
    /// navigated anywhere — and retargeting that would move its listing out
    /// from under it just the same.
    fn claimed_by_another_pane(&self, buffer: usize) -> bool {
        self.panes.iter().any(|(id, pane)| {
            *id != self.active_pane
                && (pane.buffer == buffer || pane.directory_buffer == Some(buffer))
        })
    }

    /// The explorer this pane would reuse, without reading or adopting one.
    fn reusable_pane_directory_buffer(&self) -> Option<usize> {
        self.active().directory_buffer.or_else(|| {
            (0..self.buffers.len()).find(|index| {
                self.buffers[*index].is_directory() && !self.claimed_by_another_pane(*index)
            })
        })
    }

    /// This pane's explorer, adopting one no live pane is browsing with before
    /// opening another.
    ///
    /// Closing a pane leaves its explorer behind, and buffers are never
    /// removed, so adoption is what keeps the count at one per pane instead of
    /// letting orphans accumulate.
    ///
    /// This only says which buffer would be used, without deciding that it
    /// will be: a listing the pane cannot go on to enter must leave no buffer
    /// behind, so a newly read one is handed back rather than pushed.
    fn pane_directory_buffer(&mut self, path: &Path) -> Result<PaneDirectory> {
        if let Some(reusable) = self.reusable_pane_directory_buffer() {
            return Ok(PaneDirectory::Existing(reusable));
        }
        Ok(PaneDirectory::New(Box::new(Buffer::open_directory(
            path,
            self.listing_view(),
        )?)))
    }

    fn adopt_directory_buffer(&mut self, buffer: Buffer) -> usize {
        self.syntax.push(None);
        self.buffers.push(buffer);
        self.buffers.len() - 1
    }

    fn contains_only_pending_cut(&self, buffer: usize) -> bool {
        let Some(register) = self
            .registers
            .get(&'"')
            .and_then(|register| register.directory.as_ref())
            .filter(|register| register.mode == TransferMode::Move)
        else {
            return false;
        };
        let sources = register
            .entries
            .iter()
            .map(|entry| entry.source.clone())
            .collect::<HashSet<_>>();
        self.contains_only_deletions(buffer, &sources)
    }

    pub(super) fn contains_only_deletions(
        &self,
        buffer: usize,
        sources: &HashSet<PathBuf>,
    ) -> bool {
        let Ok(plan) = self.buffers[buffer].directory_plan() else {
            return false;
        };
        !plan.operations().is_empty()
            && plan.operations().iter().all(|operation| {
                let FsOperation::Delete { path, .. } = operation else {
                    return false;
                };
                sources.contains(&plan.root().join(path))
            })
    }

    /// Points this pane's explorer at `path`, creating one if it has none.
    ///
    /// Returns `None` when the explorer holds unsaved edits to another
    /// directory, having asked whether to discard them; the navigation
    /// resumes from `handle_directory_reload_confirmation` if it is confirmed.
    fn retarget_pane_directory(&mut self, path: &Path) -> Result<Option<usize>> {
        let directory = self.pane_directory_buffer(path)?;
        self.enter_pane_directory(path, directory)
    }

    fn enter_pane_directory(
        &mut self,
        path: &Path,
        directory: PaneDirectory,
    ) -> Result<Option<usize>> {
        // Every listing this reads is read before the pane commits to it, so a
        // directory that cannot be listed leaves the pane pointing where it
        // already was and adds no buffer to the editor.
        let buffer_id = match directory {
            PaneDirectory::Existing(buffer_id) => buffer_id,
            PaneDirectory::New(mut buffer) => {
                // The re-read the entering branch below would have done, taken
                // while the buffer is still a local value with nothing
                // referring to it.
                buffer.reload_directory(self.listing_view())?;
                let buffer_id = self.adopt_directory_buffer(*buffer);
                self.settle_reloaded_directory(buffer_id);
                self.active_mut().directory_buffer = Some(buffer_id);
                return Ok(Some(buffer_id));
            }
        };
        if self.buffers[buffer_id].path.as_deref() == Some(path) {
            let entering = self.active().buffer != buffer_id;
            if entering && !self.buffers[buffer_id].dirty {
                self.reload_directory_buffer(buffer_id)?;
            }
            self.active_mut().directory_buffer = Some(buffer_id);
            return Ok(Some(buffer_id));
        }
        if self.buffers[buffer_id].dirty && !self.contains_only_pending_cut(buffer_id) {
            let confirmation = DirectoryReloadConfirmation {
                buffer: buffer_id,
                destination: Some(path.to_path_buf()),
                focus_entry: None,
            };
            self.set_directory_reload_confirmation(confirmation);
            self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
            self.status_confirmation();
            return Ok(None);
        }
        let view = self.listing_view();
        self.buffers[buffer_id].retarget_directory(path, view)?;
        self.clear_syntax_history(buffer_id);
        self.retire_syntax(buffer_id);
        self.forget_directory_jumps(buffer_id);
        self.active_mut().directory_buffer = Some(buffer_id);
        Ok(Some(buffer_id))
    }

    /// Asks which program should be given a binary file.
    pub(super) fn ask_for_external_program(&mut self, path: PathBuf) {
        if self.prompt_kind == PromptKind::ExternalProgram && self.external_target.is_some() {
            // A language server answering a goto with a binary file must not
            // replace the question already on screen, or a half-typed program
            // name would silently be applied to a file nobody asked about.
            self.action_failed(format!(
                "{} is not a text file; answer the open prompt first",
                path.display()
            ));
            return;
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        self.external_target = Some(path);
        self.open_prompt(PromptKind::ExternalProgram);
        self.status(format!("{name} is not a text file"));
    }

    /// Hands a binary file to the default app or a remembered explicit choice.
    pub(super) fn open_externally(&mut self, path: &Path, program: String) {
        let program = program.trim().to_owned();
        self.dispatch_external_open(external_opening::Intent::Program {
            path: path.to_owned(),
            program,
        });
    }

    /// Retires every jump into a directory buffer whose listing was replaced.
    ///
    /// Retargeting and reloading swap the whole text outside the transaction
    /// system, so nothing maps these offsets the way an edit would. The buffer
    /// index survives but the content behind it does not, and jumping back to
    /// a row of a directory that is no longer on screen means nothing.
    pub(super) fn forget_directory_jumps(&mut self, buffer: usize) {
        for pane in self.panes.values_mut() {
            pane.jumps.forget(buffer);
        }
    }

    /// Open native launch targets with the same first-file and duplicate-position
    /// policy as terminal startup. Media paths still use the ordinary open flow.
    pub fn open_native_targets(&mut self, targets: Vec<crate::launch::LaunchTarget>) -> Result<()> {
        let mut indices = std::collections::HashMap::new();
        let mut unique: Vec<crate::launch::LaunchTarget> = Vec::new();
        for target in targets {
            let path = self.resolve_working_path(target.path.clone());
            let identity = crate::path_safety::path_identity(&path)?;
            if let Some(index) = indices.get(&identity).copied() {
                let prior: &mut crate::launch::LaunchTarget = &mut unique[index];
                if prior.position.is_none() {
                    prior.position = target.position;
                }
            } else {
                indices.insert(identity, unique.len());
                unique.push(target);
            }
        }
        let mut first = None;
        for target in unique {
            self.open_native_target(target)?;
            if first.is_none() {
                first = Some((
                    self.active().buffer,
                    self.active().selection.clone(),
                    self.active_buffer()
                        .is_directory()
                        .then(|| self.active_buffer().path.clone())
                        .flatten(),
                ));
            }
        }
        if let Some((buffer, selection, directory)) = first {
            // Later directories retarget the pane's explorer in place, so its
            // buffer ID alone no longer identifies the first destination.
            if let Some(path) = directory {
                self.open_file(path)?;
            } else {
                self.switch_buffer(buffer);
            }
            self.active_mut().replace_selection(selection);
        }
        Ok(())
    }

    /// Native frontend launch targets use the same path as explorer and :open.
    pub fn open_native_target(&mut self, target: crate::launch::LaunchTarget) -> Result<()> {
        let Some(position) = target.position else {
            return self.open_document(target.path);
        };
        self.open_file(target.path)?;
        let buffer = self.active().buffer;
        self.launch_positions.insert(buffer, position);
        self.apply_pending_launch_position(buffer);
        Ok(())
    }

    /// Opens a document the way a person asks for one by name — `:open`, the
    /// Finder, the directory tree, an explorer entry, or `gf` — and shows it
    /// the way this pane last showed it: a Markdown document last read as its
    /// rendered page opens on that page. A request for a position in the
    /// text, such as a diagnostic or a definition, goes through
    /// [`App::open_file`] and opens the source.
    pub(super) fn open_document(&mut self, path: PathBuf) -> Result<()> {
        let was_showing = self.active().buffer;
        self.open_file(path)?;
        self.resume_markdown_page(was_showing);
        Ok(())
    }

    pub(super) fn open_file(&mut self, path: PathBuf) -> Result<()> {
        ensure!(
            !self.plugins.filesystem_applying,
            "Wait for filesystem changes before opening a path"
        );
        let path = self.resolve_working_path(path);
        let requested_identity = crate::path_safety::path_identity(&path)?;
        self.remember_active_directory_view();
        let was_showing = self.active().buffer;
        let buffer_id = if path.is_dir() {
            match self.retarget_pane_directory(&path)? {
                Some(buffer_id) => buffer_id,
                None => return Ok(()),
            }
        } else if let Some(index) = self.live_buffer_for_path(&path) {
            index
        } else if self.native_media && crate::media::supported(&path) {
            ensure!(
                std::fs::metadata(&path)?.is_file(),
                "media must be a regular file"
            );
            std::fs::File::open(&path)?;
            let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
                (!self.closed_buffers.contains(&index)
                    && buffer.media_path.as_deref() == Some(&requested_identity))
                .then_some(index)
            });
            if let Some(index) = existing {
                index
            } else {
                let kind = if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
                {
                    "pdf"
                } else {
                    "image"
                };
                let mut buffer =
                    Buffer::virtual_text(format!("[{kind}] {}", path.display()), "Page 1");
                buffer.media_path = Some(requested_identity.clone());
                self.buffers.push(buffer);
                self.syntax.push(None);
                self.buffers.len() - 1
            }
        } else if external_open::looks_binary(&path) {
            // Before the buffer exists, so a file Runyte cannot edit never
            // becomes one it is holding open and cannot save.
            self.ask_for_external_program(path);
            return Ok(());
        } else {
            let buffer =
                match open_or_new_at_identity(&path, &requested_identity, self.listing_view()) {
                    Ok(buffer) => buffer,
                    Err(error) if error.is::<crate::buffer::BinaryFileError>() => {
                        // The file changed after the bounded probe, or binary
                        // bytes appeared beyond it. The final read owns the
                        // classification and must still use the external opener.
                        self.ask_for_external_program(path);
                        return Ok(());
                    }
                    Err(error) => return Err(error),
                };
            self.syntax.push(None);
            self.buffers.push(buffer);
            self.reparse_whole(self.buffers.len() - 1);
            // A newly opened file is the one moment its staged text has to be
            // read; every edit after this is diffed against what is held here.
            self.track_in_git(&path);
            self.buffers.len() - 1
        };
        self.note_context_buffer_acceptance(buffer_id);
        self.activate_opened_path(buffer_id, &path, was_showing);
        Ok(())
    }

    /// Presents an already accepted buffer without resolving or reopening its
    /// pathname. Host requests cross their publication boundary before this.
    fn activate_opened_path(&mut self, buffer_id: usize, path: &Path, was_showing: usize) {
        // Only once the buffer is known to exist, so a path that failed to
        // open leaves no jump to nowhere. Retargeting the explorer the pane
        // was already showing leaves nothing to jump back to: the listing the
        // offsets belong to is gone, so no entry is recorded for it.
        if buffer_id != was_showing || !self.buffers[buffer_id].is_directory() {
            self.push_jump();
        }
        self.refresh_background_buffer(buffer_id);
        let directory_view = self.directory_views.get(path).cloned();
        let launch_selection = self.take_pending_launch_selection(buffer_id);
        let is_media = self.buffers[buffer_id].media_path.is_some();
        let media_position = if is_media && launch_selection.is_none() {
            if buffer_id == was_showing {
                Some(super::view_position::ViewPosition::capture(self.active()))
            } else {
                self.active().saved_view_positions.get(&buffer_id).cloned()
            }
        } else {
            None
        };
        let pane = self.active_mut();
        pane.retarget(buffer_id);
        if let Some(view) = directory_view {
            pane.replace_selection(view.selection);
            pane.scroll_row = view.scroll_row;
            pane.scroll_wrap = view.scroll_wrap;
            pane.scroll_col = view.scroll_col;
            pane.row_prefix_scroll = view.row_prefix_scroll;
        } else {
            pane.replace_selection(launch_selection.unwrap_or_else(|| Selection::point(0)));
            pane.scroll_row = 0;
            pane.scroll_wrap = 0;
            pane.scroll_col = 0;
            pane.row_prefix_scroll = 0;
        }
        pane.preserve_scroll = false;
        if let Some(saved) = media_position {
            saved.restore(pane);
        }
        if is_media
            && (pane.saved_view_positions.len() < 128
                || pane.saved_view_positions.contains_key(&buffer_id))
        {
            pane.saved_view_positions
                .insert(buffer_id, super::view_position::ViewPosition::capture(pane));
        }
        self.lsp_touch(buffer_id);
        self.status(format!("opened {}", path.display()));
        self.report_new_registry_errors();
    }

    pub(crate) fn host_open_file(&mut self, path: PathBuf, activate: bool) -> Result<usize> {
        let opened = self.host_open_files(vec![path], activate)?;
        Ok(opened[0])
    }

    /// Publishes a file already read on the application IO worker. A live
    /// buffer wins over that disk snapshot, including its unsaved edits.
    pub(crate) fn install_plugin_document(&mut self, buffer: Buffer, activate: bool) -> usize {
        let path = buffer.path.clone().expect("prepared ordinary file");
        let index = if let Some(index) = self.live_buffer_for_identity(&path) {
            index
        } else {
            let index = self.buffers.len();
            self.buffers.push(buffer);
            self.note_context_buffer_acceptance(index);
            self.syntax.push(None);
            self.reparse_whole(index);
            self.track_in_git(&path);
            self.lsp_touch(index);
            index
        };
        if activate {
            let covered = self.active_terminal();
            self.switch_buffer(index);
            if let Some(terminal) = covered {
                self.active_mut().covered_terminal = Some((index, terminal));
            }
        }
        index
    }

    pub(crate) fn install_provider_document(&mut self, buffer: Buffer, activate: bool) -> usize {
        let identity = &buffer
            .provider()
            .expect("prepared provider document")
            .identity;
        let existing = self
            .buffers
            .iter()
            .enumerate()
            .find_map(|(index, candidate)| {
                (!self.closed_buffers.contains(&index)
                    && candidate
                        .provider()
                        .is_some_and(|document| &document.identity == identity))
                .then_some(index)
            });
        let index = existing.unwrap_or_else(|| {
            let index = self.buffers.len();
            self.buffers.push(buffer);
            self.syntax.push(None);
            self.reparse_whole(index);
            index
        });
        if activate {
            self.show_provider_document(index);
        }
        index
    }

    pub(crate) fn show_provider_document(&mut self, index: usize) {
        let covered = self.active_terminal();
        self.switch_buffer(index);
        if let Some(terminal) = covered {
            self.active_mut().covered_terminal = Some((index, terminal));
        }
    }

    fn live_buffer_for_path(&self, path: &Path) -> Option<usize> {
        let identity = crate::path_safety::path_identity(path).ok()?;
        self.live_buffer_for_identity(&identity)
    }

    fn live_buffer_for_identity(&self, identity: &Path) -> Option<usize> {
        self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index)
                && buffer.path.as_deref().is_some_and(|candidate| {
                    crate::path_safety::path_identity(candidate)
                        .is_ok_and(|candidate| candidate == identity)
                }))
            .then_some(index)
        })
    }

    /// Opens every path or none of them.
    ///
    /// A request naming several paths is one request: a client that is told it
    /// failed has no buffer ids and no wait token, so any buffer left open
    /// behind that answer is state it cannot see, name, or close. Every path is
    /// therefore built into a buffer first, and only once all of them exist is
    /// anything pushed into the editor. The building is the validation — the
    /// same `open_or_new` the interactive editor uses — so there is no second
    /// notion of what makes a path openable that could drift away from the
    /// first.
    ///
    /// File activation is applied last, after the buffers are live. An active
    /// directory is the exception: the pane may reuse an explorer whose id is
    /// not the staged directory's, so it is entered after every path has been
    /// prepared but before staged buffers are committed. The explorer entry is
    /// atomic, and its actual id then replaces the staged slot.
    pub(crate) fn host_open_files(
        &mut self,
        paths: Vec<PathBuf>,
        activate: bool,
    ) -> Result<Vec<usize>> {
        self.host_open_files_with_refresh(paths, activate, None)
    }

    /// Opens files for a new editor-wait request, refreshing reused clean
    /// files unless another pending request still owns their current text.
    /// Activating a wait file is also an input boundary: an external editor
    /// request must not inherit Insert or another modal state from the buffer
    /// that happened to be active in an existing persistent session.
    pub(crate) fn host_open_wait_files(
        &mut self,
        paths: Vec<PathBuf>,
        activate: bool,
        pending_wait_buffers: &HashSet<usize>,
    ) -> Result<Vec<usize>> {
        let previous_buffer = self.active().buffer;
        let previous_selection = self.active().selection.clone();
        let previous_semantics = self.active().selection_semantics();
        let previous_selection_revision = self.active().selection_revision;
        let previous_mode = self.mode;
        let previous_text_input = self.accepts_text_input();
        let normal_selection = self.normal_mode_selection(
            previous_buffer,
            previous_selection.clone(),
            previous_semantics,
            previous_mode,
            self.binding_mode_name().as_deref(),
        );
        let normal_semantics = match self.grammar.kind() {
            crate::command::GrammarKind::Runyte => SelectionSemantics::Runyte,
        };
        let previous_directory = self.buffers[previous_buffer]
            .is_directory()
            .then(|| self.buffers[previous_buffer].path.clone())
            .flatten();
        let previous_directory_view = previous_directory
            .as_ref()
            .and_then(|path| self.directory_views.get(path).cloned());
        if activate {
            // Let a successful open record the position being left exactly as
            // an explicit transition to Normal would. A failed open restores
            // both values and the captured selection revision without
            // committing the Insert undo group.
            let pane = self.active_mut();
            pane.replace_selection(normal_selection);
            pane.mark_selection_semantics(normal_semantics);
        }
        let opened =
            match self.host_open_files_with_refresh(paths, activate, Some(pending_wait_buffers)) {
                Ok(opened) => opened,
                Err(error) => {
                    if activate {
                        let pane = self.active_mut();
                        pane.replace_selection(previous_selection);
                        pane.mark_selection_semantics(previous_semantics);
                        pane.selection_revision = previous_selection_revision;
                        if let Some(path) = previous_directory {
                            if let Some(view) = previous_directory_view {
                                self.directory_views.insert(path, view);
                            } else {
                                self.directory_views.remove(&path);
                            }
                        }
                    }
                    return Err(error);
                }
            };
        if activate {
            if previous_text_input {
                self.commit_edit_checkpoint(previous_buffer);
            }
            // The inherited mode belonged to the source. The activated wait
            // buffer starts from its own caret in Normal mode.
            self.set_editing_role(Mode::Normal);
            self.enter_normal_mode();
        }
        Ok(opened)
    }

    fn host_open_files_with_refresh(
        &mut self,
        paths: Vec<PathBuf>,
        activate: bool,
        pending_wait_buffers: Option<&HashSet<usize>>,
    ) -> Result<Vec<usize>> {
        self.host_open_files_prepared(paths, activate, pending_wait_buffers, || {})
    }

    fn host_open_files_prepared(
        &mut self,
        paths: Vec<PathBuf>,
        activate: bool,
        pending_wait_buffers: Option<&HashSet<usize>>,
        before_publish: impl FnOnce(),
    ) -> Result<Vec<usize>> {
        ensure!(
            !activate || paths.is_empty() || !self.plugins.filesystem_applying,
            "Wait for filesystem changes before opening a path"
        );
        let _privacy_batch = self.context_privacy_batch();
        let covered_terminal = activate.then(|| self.active_terminal()).flatten();
        enum Prepared {
            /// Already open before this request, so nothing is staged for it.
            Live(usize),
            /// Position in `staged`; repeated paths share one entry.
            Staged(usize),
        }

        let paths = paths
            .into_iter()
            .map(|path| self.resolve_working_path(path))
            .collect::<Vec<_>>();
        let identities = paths
            .iter()
            .map(|path| crate::path_safety::path_identity(path))
            .collect::<Result<Vec<_>>>()?;
        let mut staged: Vec<(PathBuf, PathBuf, Buffer)> = Vec::new();
        let mut refreshed = Vec::new();
        let mut prepared = Vec::with_capacity(paths.len());
        for (path, identity) in paths.iter().zip(&identities) {
            ensure!(
                crate::path_safety::path_identity(path)? == *identity,
                "{} changed its resolved identity while the request was being prepared; retry the open",
                path.display()
            );
            if let Some(index) = self.live_buffer_for_path(path) {
                if let Some(pending_wait_buffers) = pending_wait_buffers
                    && !self.buffers[index].dirty
                    && self.buffers[index].kind == BufferKind::File
                    && !pending_wait_buffers.contains(&index)
                    && !self.document_mutation_pending(index)
                    && !refreshed
                        .iter()
                        .any(|(refreshed_index, _)| *refreshed_index == index)
                {
                    // Read every replacement before changing live state. A
                    // later invalid request path must leave this clean buffer
                    // and its revision untouched along with the new buffers.
                    let mut replacement = self.buffers[index].clone();
                    replacement.reload()?;
                    refreshed.push((index, replacement));
                }
                prepared.push(Prepared::Live(index));
                continue;
            }
            ensure!(
                !self.plugins.filesystem_applying,
                "Wait for filesystem changes before opening a new path"
            );
            if let Some(slot) = staged
                .iter()
                .position(|(_, staged_identity, _)| staged_identity == identity)
            {
                prepared.push(Prepared::Staged(slot));
                continue;
            }
            ensure!(
                !external_open::looks_binary(path),
                "binary files cannot be opened through the workspace protocol"
            );
            let buffer = open_or_new_at_identity(path, identity, self.listing_view())?;
            prepared.push(Prepared::Staged(staged.len()));
            staged.push((path.clone(), identity.clone(), buffer));
        }

        let first_is_directory = prepared.first().is_some_and(|prepared| match prepared {
            Prepared::Live(index) => self.buffers[*index].is_directory(),
            Prepared::Staged(slot) => staged[*slot].2.is_directory(),
        });
        // The publication hook may unlink or rename a prepared file. Record
        // private provenance while each accepted identity is still present.
        let staged_private = staged
            .iter()
            .map(|(_, _, buffer)| self.context_buffer_value_is_private(buffer))
            .collect::<Vec<_>>();
        let refreshed_private = refreshed
            .iter()
            .map(|(_, buffer)| self.context_buffer_value_is_private(buffer))
            .collect::<Vec<_>>();
        before_publish();
        let activated_directory = if activate && first_is_directory {
            let path = &paths[0];
            let reusable = self.reusable_pane_directory_buffer();
            if let Some(buffer_id) = reusable {
                ensure!(
                    self.buffers[buffer_id].path.as_deref() == Some(path)
                        || !self.buffers[buffer_id].dirty
                        || self.contains_only_pending_cut(buffer_id),
                    "cannot activate {} while the pane's explorer has unsaved edits",
                    path.display()
                );
            }
            // All request paths are valid by now, while no staged buffer is
            // live yet. Entering here lets the explorer choose its real,
            // pane-owned id; the atomic explorer path leaves no pane or buffer
            // mutation behind if its final listing read loses a filesystem
            // race.
            // Preserve the prepared directory intent. Dispatching through
            // open_file again could instead publish an ordinary file if the
            // directory was replaced after preparation.
            let requested_elsewhere = reusable.is_some_and(|buffer| {
                prepared
                    .iter()
                    .zip(&identities)
                    .any(|(prepared, identity)| {
                        matches!(prepared, Prepared::Live(index) if *index == buffer)
                            && identity != &identities[0]
                    })
            });
            // A request owns every buffer identity it prepared. Reusing an
            // explorer requested for another directory would silently change
            // that later result, so this activation needs another explorer.
            // Prefer its existing unclaimed target to avoid duplicate
            // listings and extra reads when alternating requested directories.
            let directory = if requested_elsewhere {
                let available_target = match prepared.first() {
                    Some(Prepared::Live(index))
                        if !self.claimed_by_another_pane(*index)
                            && (self.buffers[*index].path.as_deref() == Some(path)
                                || !self.buffers[*index].dirty
                                || self.contains_only_pending_cut(*index)) =>
                    {
                        Some(*index)
                    }
                    _ => None,
                };
                match available_target {
                    Some(index) => PaneDirectory::Existing(index),
                    None => PaneDirectory::New(Box::new(Buffer::open_directory(
                        path,
                        self.listing_view(),
                    )?)),
                }
            } else {
                self.pane_directory_buffer(path)?
            };
            let was_showing = self.active().buffer;
            self.remember_active_directory_view();
            let buffer_id = self.enter_pane_directory(path, directory)?.ok_or_else(|| {
                anyhow::anyhow!("directory activation did not enter {}", path.display())
            })?;
            self.activate_opened_path(buffer_id, path, was_showing);
            Some(buffer_id)
        } else {
            None
        };

        // Past this point nothing can fail on the request's own paths.
        let activated_slot = activated_directory.and_then(|_| match prepared.first() {
            Some(Prepared::Staged(slot)) => Some(*slot),
            Some(Prepared::Live(_)) | None => None,
        });
        for ((index, replacement), was_private) in refreshed.into_iter().zip(refreshed_private) {
            self.note_context_buffer_acceptance(index);
            let language = buffer_language(&self.buffers[index], &self.registry);
            self.buffers[index] = replacement;
            if was_private {
                self.mark_context_buffer_private(index);
            }
            self.note_context_buffer_acceptance(index);
            self.resync_replaced_buffer(index, language);
            self.normalize_buffer(index);
        }
        let mut staged_ids = vec![None; staged.len()];
        for (slot, (path, _, buffer)) in staged.into_iter().enumerate() {
            if Some(slot) == activated_slot {
                staged_ids[slot] = activated_directory;
                continue;
            }
            let is_directory = buffer.is_directory();
            self.syntax.push(None);
            self.buffers.push(buffer);
            let buffer_id = self.buffers.len() - 1;
            if staged_private[slot] {
                self.mark_context_buffer_private(buffer_id);
            }
            self.note_context_buffer_acceptance(buffer_id);
            self.reparse_whole(buffer_id);
            if !is_directory {
                // A newly opened file is the one moment its staged text has to
                // be read; every edit after this is diffed against what is
                // held here.
                self.track_in_git(&path);
            }
            self.lsp_touch(buffer_id);
            staged_ids[slot] = Some(buffer_id);
        }
        let mut opened = prepared
            .into_iter()
            .map(|prepared| match prepared {
                Prepared::Live(index) => index,
                Prepared::Staged(slot) => {
                    staged_ids[slot].expect("every staged buffer was committed or activated")
                }
            })
            .collect::<Vec<_>>();
        if let Some(buffer_id) = activated_directory {
            let first = &identities[0];
            for (identity, opened) in identities.iter().zip(&mut opened) {
                if identity == first {
                    *opened = buffer_id;
                }
            }
        } else if activate && let Some(path) = paths.first() {
            // The preparation owns this buffer identity. A renamed, replaced,
            // or newly unreadable path cannot fail after publication or select
            // a different buffer instead of the one returned to the caller.
            self.remember_active_directory_view();
            self.activate_opened_path(opened[0], path, self.active().buffer);
        }
        // Recorded after the activation, because retargeting the pane is what
        // took the terminal off it. Nobody in the editor asked this pane to
        // stop showing its terminal — a program did, usually one running in
        // that very terminal — so the pane owes it a return once the document
        // the request brought is finished with.
        if let Some(id) = covered_terminal
            && self.terminals.get(id).is_some()
            && let Some(pane) = self.panes.get_mut(&self.active_pane)
            && pane.terminal.is_none()
        {
            pane.covered_terminal = Some((pane.buffer, id));
        }
        Ok(opened)
    }

    pub(crate) fn host_save_buffer(&mut self, buffer: usize) -> Result<()> {
        ensure!(
            buffer < self.buffers.len() && !self.closed_buffers.contains(&buffer),
            "unknown or closed buffer"
        );
        ensure!(
            self.buffers[buffer].provider().is_none(),
            "provider documents require an asynchronous save request"
        );
        ensure!(
            !self.buffers[buffer].is_commit_message(),
            "commit messages require an asynchronous Git commit request"
        );
        ensure!(
            !self.buffers[buffer].is_directory(),
            "directory buffers require a confirmed filesystem plan"
        );
        self.commit_edit_checkpoint(buffer);
        match self.save_buffer_with_outcome(buffer, None, false)? {
            SaveDisposition::Written => Ok(()),
            SaveDisposition::NotWritten => bail!("{}", self.status),
        }
    }

    pub(crate) fn host_close_buffer(&mut self, buffer: usize, discard: bool) -> Result<()> {
        ensure!(
            !self.document_mutation_pending(buffer),
            "Document save is pending"
        );
        ensure!(
            buffer < self.buffers.len() && !self.closed_buffers.contains(&buffer),
            "unknown or closed buffer"
        );
        ensure!(
            !self.buffers[buffer].dirty || discard,
            "modified buffers must be saved or explicitly discarded before closing"
        );
        if discard {
            self.buffers[buffer].mark_saved();
        }
        self.close_buffer(buffer);
        Ok(())
    }

    /// Slots and retirement membership only grow; reopening issues a new slot.
    pub(crate) fn plugin_buffer_membership_revision(&self) -> (usize, usize) {
        (self.buffers.len(), self.closed_buffers.len())
    }

    pub(crate) fn host_buffer_is_closed(&self, buffer: usize) -> bool {
        self.closed_buffers.contains(&buffer)
    }

    /// Accept fresh disk contents when a clean, stale document returns from
    /// the background. Pane membership matters even behind a maximized pane;
    /// a terminal covering a document, however, is not displaying it.
    pub(super) fn refresh_background_buffer(&mut self, buffer: usize) -> bool {
        let Some(value) = self.buffers.get(buffer) else {
            return false;
        };
        if self.closed_buffers.contains(&buffer)
            || value.dirty
            || !value.external_file_status().is_stale()
            || self.document_mutation_pending(buffer)
            || self
                .panes
                .values()
                .any(|pane| pane.terminal.is_none() && pane.buffer == buffer)
        {
            return false;
        }
        // Re-read instead of installing a retained observation: the path may
        // have changed again since the monitor marked this buffer stale.
        let Some(event) = value.observe_now(buffer) else {
            return false;
        };
        self.apply_file_observation(event.clone());
        if !self.buffers[buffer].external_file_status().is_stale() {
            return false;
        }
        let result = match (&self.buffers[buffer].kind, &event.observation) {
            (BufferKind::File, FileObservation::Text { .. }) => {
                self.install_file_reload(buffer, &event.observation)
            }
            (BufferKind::Directory, FileObservation::Directory { .. }) => {
                self.reload_directory_buffer(buffer)
            }
            // Deleted, binary, or unreadable paths keep their last usable
            // contents and the monitor's ordinary stale warning.
            _ => return false,
        };
        match result {
            Ok(()) => true,
            Err(error) => {
                self.action_warning("Refresh failed", error.to_string());
                false
            }
        }
    }

    pub(super) fn switch_buffer(&mut self, buffer_id: usize) {
        if buffer_id >= self.buffers.len() || self.closed_buffers.contains(&buffer_id) {
            return;
        }
        if buffer_id == self.active().buffer {
            // The buffer still names the document covered by a terminal. A
            // request to switch to that document is therefore not a no-op:
            // reveal it through the same transition as `terminal-leave`.
            if self.active_terminal().is_some() {
                self.leave_terminal();
            }
            self.refresh_markdown_page(buffer_id);
            return;
        }
        self.line_select = None;
        let refreshed = self.refresh_background_buffer(buffer_id);
        self.dismiss_popups();
        self.push_jump();
        // A pane must not walk away still reserving the explorer it left, or
        // no pane could ever display or adopt that buffer again. Switching to
        // a directory buffer adopts it, unless another pane owns it, in which
        // case this pane simply gives its own up and takes a fresh explorer
        // the next time it navigates — retargeting a buffer someone else is
        // browsing with would move their directory out from under them.
        let explorer = if self.buffers[buffer_id].is_directory() {
            (!self.claimed_by_another_pane(buffer_id)).then_some(buffer_id)
        } else {
            self.active().directory_buffer
        };
        let is_plugin_view = matches!(
            self.buffers[buffer_id].generated_view_identity(),
            Some(crate::buffer::GeneratedViewIdentity::Plugin { .. })
        );
        let launch_selection = self.take_pending_launch_selection(buffer_id);
        let saved_position = launch_selection
            .is_none()
            .then(|| self.active().saved_view_positions.get(&buffer_id).cloned())
            .flatten();
        let selection = launch_selection.unwrap_or_else(|| Selection::point(0));
        let pane = self.active_mut();
        pane.retarget(buffer_id);
        pane.directory_buffer = explorer;
        pane.replace_selection(selection);
        pane.scroll_row = 0;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
        pane.preserve_scroll = false;
        if let Some(saved) = saved_position {
            saved.restore(pane);
        }
        if is_plugin_view
            && (pane.saved_view_positions.len() < 128
                || pane.saved_view_positions.contains_key(&buffer_id))
        {
            pane.saved_view_positions
                .insert(buffer_id, super::view_position::ViewPosition::capture(pane));
        }
        if refreshed {
            self.normalize_buffer(buffer_id);
        }
        self.refresh_markdown_page(buffer_id);
        self.lsp_touch(buffer_id);
        self.status(format!("buffer {}", self.buffers[buffer_id].display_name()));
        self.resume_review_diff();
    }

    pub(super) fn open_scratch_buffer(&mut self) {
        self.buffers.push(Buffer::scratch());
        self.syntax.push(None);
        let buffer = self.buffers.len() - 1;
        self.switch_buffer(buffer);
    }

    /// Opens a generated page whose content the pane places, rather than one
    /// laid out by the columns its text was written in.
    ///
    /// The alignment belongs to the buffer, so reopening the page or resizing
    /// the pane re-centres it without regenerating a character of text.
    pub(super) fn open_virtual_page(
        &mut self,
        identity: GeneratedViewIdentity,
        name: String,
        text: &str,
        alignment: ContentAlignment,
    ) -> usize {
        self.open_virtual_content(identity, name, text, false, alignment)
    }

    /// Opens a read-only buffer whose text is a unified diff, so a frontend
    /// can read the leading character of each line rather than showing a
    /// patch as undifferentiated prose.
    pub(super) fn open_virtual_diff(
        &mut self,
        identity: GeneratedViewIdentity,
        name: String,
        text: &str,
    ) -> usize {
        self.open_virtual_content(identity, name, text, true, ContentAlignment::default())
    }

    fn open_virtual_content(
        &mut self,
        identity: GeneratedViewIdentity,
        name: String,
        text: &str,
        diff: bool,
        alignment: ContentAlignment,
    ) -> usize {
        let existing = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
            (!self.closed_buffers.contains(&index)
                && buffer.generated_view_identity() == Some(&identity))
            .then_some(index)
        });
        let buffer = if let Some(existing) = existing {
            self.buffers[existing].replace_virtual_text(text);
            existing
        } else {
            self.buffers.push(
                if diff {
                    Buffer::virtual_diff_identified(identity, name, text)
                } else {
                    Buffer::virtual_text_identified(identity, name, text)
                }
                .aligned(alignment),
            );
            // Virtual buffers are durable projections, never highlighted.
            self.syntax.push(None);
            self.buffers.len() - 1
        };
        self.push_jump();
        let pane = self.active_mut();
        pane.retarget(buffer);
        pane.replace_selection(Selection::point(0));
        pane.scroll_row = 0;
        pane.scroll_wrap = 0;
        pane.scroll_col = 0;
        self.set_editing_role(Mode::Normal);
        buffer
    }

    /// Reprojects a diff without moving a caret whose hunk and line still
    /// exist. Row fallback is deterministic when the selected line vanished.
    pub(super) fn replace_virtual_preserving_row(&mut self, buffer: usize, text: &str) {
        let old = self.buffers[buffer].to_string();
        self.replace_virtual_preserving_positions(
            buffer,
            text,
            None,
            |buffer, pane| {
                let row = buffer.offset_to_row(pane.head());
                let column = pane.head().saturating_sub(buffer.line_to_offset(row));
                (row, column, diff_row_identity(&old, row))
            },
            |buffer, (old_row, column, identity)| {
                let row = identity
                    .as_ref()
                    .and_then(|identity| diff_row_for_identity(text, identity))
                    .unwrap_or_else(|| old_row.min(buffer.len_lines().saturating_sub(1)));
                Selection::point(buffer.line_to_offset(row) + column.min(buffer.line_len(row)))
            },
        );
    }

    /// Shared replacement/selection ownership for generated documents. Callers
    /// choose identity mapping and explicitly opt into a scroll policy; None
    /// leaves the pane's existing policy unchanged.
    pub(super) fn replace_virtual_preserving_positions<T>(
        &mut self,
        buffer: usize,
        text: &str,
        preserve_scroll: Option<bool>,
        capture: impl Fn(&Buffer, &super::Pane) -> T,
        resolve: impl Fn(&Buffer, T) -> Selection,
    ) {
        let positions = self
            .panes
            .iter()
            .filter(|(_, pane)| pane.buffer == buffer)
            .map(|(id, pane)| (*id, capture(&self.buffers[buffer], pane)))
            .collect::<Vec<_>>();
        self.buffers[buffer].replace_virtual_text(text);
        for (id, position) in positions {
            let selection = resolve(&self.buffers[buffer], position);
            if let Some(pane) = self.panes.get_mut(&id) {
                pane.replace_selection(selection);
                if let Some(preserve) = preserve_scroll {
                    pane.preserve_scroll = preserve;
                }
            }
        }
    }

    pub(super) fn save(&mut self, path: Option<PathBuf>, replace: bool) -> Result<()> {
        let buffer_id = self.active().buffer;
        if self.buffers[buffer_id].provider().is_none() {
            self.commit_edit_checkpoint(buffer_id);
        }
        self.save_buffer(buffer_id, path, replace)
    }

    pub(super) fn save_buffer(
        &mut self,
        buffer_id: usize,
        path: Option<PathBuf>,
        replace: bool,
    ) -> Result<()> {
        self.save_buffer_with_outcome(buffer_id, path, replace)
            .map(|_| ())
    }

    fn save_buffer_with_outcome(
        &mut self,
        buffer_id: usize,
        path: Option<PathBuf>,
        replace: bool,
    ) -> Result<SaveDisposition> {
        if self.buffers[buffer_id].provider().is_some() {
            if path.is_some() || replace {
                self.action_warning(
                    "Save refused",
                    "Provider save-as and forced overwrite are not available",
                );
            } else {
                self.queue_provider_save(buffer_id, None);
            }
            return Ok(SaveDisposition::NotWritten);
        }
        if self.plugins.filesystem_applying || self.document_mutation_pending(buffer_id) {
            self.action_warning(
                "Save pending",
                "A captured document revision is still being written",
            );
            return Ok(SaveDisposition::NotWritten);
        }
        if let Some(reason) = self.buffers[buffer_id].read_only_reason() {
            self.action_warning("Save refused", reason);
            return Ok(SaveDisposition::NotWritten);
        }
        if self.buffers[buffer_id].is_commit_message() {
            if path.is_some() {
                self.action_failed("a commit message cannot be written to a path");
                return Ok(SaveDisposition::NotWritten);
            }
            self.commit_staged(buffer_id);
            return Ok(SaveDisposition::NotWritten);
        }
        if self.buffers[buffer_id].is_directory() {
            if path.is_some() {
                self.action_failed("directory buffers cannot be written to another path");
                return Ok(SaveDisposition::NotWritten);
            }
            match self.buffers[buffer_id].directory_plan() {
                Ok(plan) if plan.is_empty() => {
                    self.reload_directory_buffer(buffer_id)?;
                    self.status("directory has no filesystem changes");
                }
                Ok(plan) if self.plan_invalidates_a_pasted_cut_source(buffer_id, &plan) => {
                    self.action_warning(
                        "Save refused",
                        "a cut from this explorer is pending in another explorer; write the destination first",
                    );
                }
                Ok(plan) => {
                    let count = plan.operations().len();
                    self.set_fs_confirmation(FsConfirmation {
                        origin: super::FsConfirmationOrigin::Explorer { buffer: buffer_id },
                        plan,
                        selected: 0,
                    });
                    self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
                    self.status(format!(
                        "review {count} filesystem operation{} before applying",
                        if count == 1 { "" } else { "s" }
                    ));
                }
                Err(error) => self.action_warning("Save refused", error.to_string()),
            }
            return Ok(SaveDisposition::NotWritten);
        }
        let path = path.map(|path| self.resolve_working_path(path));
        let saving_current_path = path.as_deref().map_or_else(
            || self.buffers[buffer_id].path.is_some(),
            |destination| self.buffers[buffer_id].owns_path_identity(destination),
        );
        if !replace
            && saving_current_path
            && self.buffers[buffer_id].external_file_status().is_stale()
            && self.buffers[buffer_id].external_file_status()
                != crate::buffer::ExternalFileStatus::Deleted
        {
            let message = self.key_text(crate::key_spelling::actionable::STALE_SAVE);
            self.action_warning("Save refused", message);
            return Ok(SaveDisposition::NotWritten);
        }
        let destination = path.as_deref().or(self.buffers[buffer_id].path.as_deref());
        let expected_identity = destination
            .map(crate::path_safety::path_identity)
            .transpose()?;
        if let Some(identity) = expected_identity.as_deref()
            && let Some(owner) = self.buffers.iter().enumerate().find_map(|(index, buffer)| {
                (index != buffer_id
                    && !self.closed_buffers.contains(&index)
                    && buffer.path.as_deref().is_some_and(|candidate| {
                        crate::path_safety::path_identity(candidate)
                            .is_ok_and(|candidate| candidate == identity)
                    }))
                .then_some(index)
            })
        {
            self.action_warning(
                "Save refused",
                format!(
                    "{} is already open in buffer {}; close that buffer before writing this one there",
                    destination
                        .expect("a checked identity came from a destination")
                        .display(),
                    self.buffers[owner].display_name()
                ),
            );
            return Ok(SaveDisposition::NotWritten);
        }
        if self.config.editor.trim_trailing_whitespace
            && (path.is_some() || self.buffers[buffer_id].path.is_some())
        {
            self.trim_trailing_whitespace(buffer_id);
        }
        let syntax_language_before = buffer_language(&self.buffers[buffer_id], &self.registry);
        let previous_git_path = path.as_ref().and_then(|destination| {
            self.buffers[buffer_id]
                .path
                .clone()
                .filter(|previous| previous != destination)
        });
        let result = if let Some(path) = path {
            self.invalidate_partial_guards(buffer_id);
            self.buffers[buffer_id].save_as_checked(
                path,
                replace,
                expected_identity.expect("save-as has a destination identity"),
            )
        } else if let Some(expected_identity) = expected_identity {
            self.buffers[buffer_id].save_checked(replace, expected_identity)
        } else {
            self.buffers[buffer_id].save(replace)
        };
        match result {
            Ok(save_outcome) => {
                if let Some(previous) = previous_git_path {
                    self.git.forget(&previous);
                }
                // `:write <path>` can give a scratch buffer a language for the
                // first time, or change the one it already had.
                if syntax_language_before
                    != buffer_language(&self.buffers[buffer_id], &self.registry)
                {
                    self.reparse_whole(buffer_id);
                }
                self.lsp_save(buffer_id);
                // Writing changes what Git reports without changing any
                // buffer, and `:write <path>` can put a file under Git that
                // was not there a moment ago.
                if let Some(path) = self.buffers[buffer_id].path.clone() {
                    self.reconcile_git_after_file_write(&path);
                }
                let path = self.buffers[buffer_id]
                    .path
                    .as_ref()
                    .map_or("[scratch]".into(), |path| path.display().to_string());
                match save_outcome {
                    crate::buffer::SaveOutcome::Durable => self.status(format!("wrote {path}")),
                    crate::buffer::SaveOutcome::CommittedWithWarning(warning) => {
                        self.action_warning("Save completed with warning", warning);
                    }
                }
                self.report_new_registry_errors();
                Ok(SaveDisposition::Written)
            }
            Err(error) => {
                let save_conflict = crate::buffer::is_save_conflict(&error);
                if saving_current_path
                    && let Some(observation) = self.buffers[buffer_id].observe_now(buffer_id)
                {
                    self.apply_file_observation(observation);
                }
                if save_conflict {
                    let message = error.to_string();
                    if self.buffers[buffer_id].external_file_status().is_stale() {
                        self.action_warning_unretained(message);
                    } else {
                        self.action_warning("Save refused", message);
                    }
                } else {
                    self.error_from("Runyte", "Save failed", format!("{error:#}"));
                }
                Ok(SaveDisposition::NotWritten)
            }
        }
    }

    /// A cut which has reached another explorer is a single move owned by
    /// that destination's plan. Letting another plan delete or relocate its
    /// source, including an ancestor directory, makes the confirmed move
    /// stale and strands the destination buffer.
    fn plan_invalidates_a_pasted_cut_source(&self, buffer: usize, plan: &FsPlan) -> bool {
        let pasted_move_sources = self
            .buffers
            .iter()
            .enumerate()
            .filter(|(candidate, _)| {
                *candidate != buffer && !self.closed_buffers.contains(candidate)
            })
            .flat_map(|(_, buffer)| buffer.pending_directory_move_sources())
            .collect::<HashSet<_>>();
        plan.operations().iter().any(|operation| {
            let invalidated = match operation {
                FsOperation::Delete { path, .. }
                | FsOperation::Rename { from: path, .. }
                | FsOperation::Move { from: path, .. } => {
                    resolved_operation_path(plan.root(), path)
                }
                FsOperation::Create { .. } | FsOperation::Copy { .. } => return false,
            };
            pasted_move_sources
                .iter()
                .any(|source| source.starts_with(&invalidated))
        })
    }

    pub(crate) fn prepare_plugin_document_save(
        &mut self,
        buffer_id: usize,
    ) -> crate::buffer::DocumentSave {
        self.commit_edit_checkpoint(buffer_id);
        if self.config.editor.trim_trailing_whitespace {
            self.trim_trailing_whitespace(buffer_id);
        }
        self.commit_edit_checkpoint(buffer_id);
        self.buffers[buffer_id]
            .prepare_document_save()
            .expect("validated document save")
    }

    /// Captures save hooks without changing text, selections, or undo history.
    pub(crate) fn preview_provider_save(&self, buffer_id: usize) -> Result<ProviderSavePreview> {
        ensure!(
            buffer_id < self.buffers.len() && !self.host_buffer_is_closed(buffer_id),
            "unknown or closed buffer"
        );
        let buffer = &self.buffers[buffer_id];
        let mut snapshot = buffer.prepare_provider_save()?;
        let source_revision = buffer.revision();
        let hooks = if self.config.editor.trim_trailing_whitespace {
            let mut changes = Vec::with_capacity(PROVIDER_SAVE_HOOK_LIMIT);
            for change in
                super::movement::trailing_whitespace_changes_iter(buffer, 0..buffer.len_lines())
            {
                if changes.len() >= PROVIDER_SAVE_HOOK_LIMIT {
                    return Err(ProviderSavePreviewLimit.into());
                }
                changes.push(change);
            }
            Transaction::new(changes)
        } else {
            Transaction::default()
        };
        if !hooks.is_empty() {
            snapshot.text.apply(&hooks);
        }
        Ok(ProviderSavePreview {
            source_revision,
            snapshot,
            hooks,
        })
    }

    /// Applies exactly the approved hooks after validating the captured input.
    /// The caller owns foreground approval and resource admission.
    pub(crate) fn apply_provider_save_preview(
        &mut self,
        buffer_id: usize,
        mut preview: ProviderSavePreview,
    ) -> Result<crate::buffer::ProviderSave> {
        ensure!(
            buffer_id < self.buffers.len() && !self.host_buffer_is_closed(buffer_id),
            "unknown or closed buffer"
        );
        let current = self.buffers[buffer_id].prepare_provider_save()?;
        ensure!(
            self.buffers[buffer_id].revision() == preview.source_revision,
            "Document changed after overwrite review"
        );
        ensure!(
            current.identity == preview.snapshot.identity
                && current.generation == preview.snapshot.generation
                && current.epoch == preview.snapshot.epoch
                && current.version == preview.snapshot.version,
            "Resource save baseline changed after overwrite review"
        );
        self.commit_edit_checkpoint(buffer_id);
        if !preview.hooks.is_empty() {
            let applied = self.apply_to_buffer(buffer_id, &preview.hooks);
            debug_assert!(applied, "validated provider save hooks must apply");
        }
        self.commit_edit_checkpoint(buffer_id);
        debug_assert!(
            self.buffers[buffer_id]
                .text()
                .same_content(&preview.snapshot.text),
            "captured save hooks must reproduce the approved bytes"
        );
        // Text revisions are allocated globally. Applying the same hooks to the
        // preview and live text produces identical bytes at different revisions.
        preview.snapshot.text = self.buffers[buffer_id].text().clone();
        Ok(preview.snapshot)
    }

    pub(crate) fn prepare_provider_save_text(
        &mut self,
        buffer_id: usize,
    ) -> Result<crate::buffer::ProviderSave> {
        ensure!(
            buffer_id < self.buffers.len() && !self.host_buffer_is_closed(buffer_id),
            "unknown or closed buffer"
        );
        // Validate before applying hooks: rejected writes leave text untouched.
        self.buffers[buffer_id].prepare_provider_save()?;
        self.commit_edit_checkpoint(buffer_id);
        if self.config.editor.trim_trailing_whitespace {
            self.trim_trailing_whitespace(buffer_id);
        }
        self.commit_edit_checkpoint(buffer_id);
        self.buffers[buffer_id].prepare_provider_save()
    }

    fn trim_trailing_whitespace(&mut self, buffer_id: usize) {
        let buffer = &self.buffers[buffer_id];
        let changes = trailing_whitespace_changes(buffer, 0..buffer.len_lines());
        if !changes.is_empty() {
            self.apply_to_buffer(buffer_id, &Transaction::new(changes));
        }
    }

    pub(super) fn reload_file(&mut self) -> Result<()> {
        let buffer_id = self.active().buffer;
        ensure!(
            !self.document_mutation_pending(buffer_id),
            "Document save is pending"
        );
        let was_dirty = self.buffers[buffer_id].dirty;
        ensure!(
            self.buffers[buffer_id].kind == BufferKind::File,
            "buffer is not a file"
        );
        let Some(observation) = self.buffers[buffer_id].observe_now(buffer_id) else {
            bail!("buffer is not a file");
        };
        self.apply_file_observation(observation.clone());
        if !was_dirty {
            return match &observation.observation {
                FileObservation::Text { .. } => {
                    self.install_file_reload(buffer_id, &observation.observation)
                }
                _ => self.report_unreloadable_observation(&observation.observation),
            };
        }
        if !self.buffers[buffer_id].dirty {
            match &observation.observation {
                FileObservation::Text { text, .. } => {
                    // Convergence adopted the disk state without clearing history.
                    if self.buffers[buffer_id].to_string() == text.as_ref() {
                        self.status("buffer already agrees with disk");
                        return Ok(());
                    }
                    return self.install_file_reload(buffer_id, &observation.observation);
                }
                _ => return self.report_unreloadable_observation(&observation.observation),
            }
        }
        if !matches!(observation.observation, FileObservation::Text { .. }) {
            return self.report_unreloadable_observation(&observation.observation);
        }
        let confirmation = FileReloadConfirmation {
            buffer: buffer_id,
            path: observation.path,
            generation: observation.generation,
            observation: observation.observation,
        };
        self.set_file_reload_confirmation(confirmation);
        self.status_confirmation();
        self.confirmation_revision = self.confirmation_revision.wrapping_add(1);
        Ok(())
    }

    pub(super) fn install_file_reload(
        &mut self,
        buffer_id: usize,
        observation: &FileObservation,
    ) -> Result<()> {
        ensure!(
            !self.document_mutation_pending(buffer_id),
            "Document save is pending"
        );
        let language_before = buffer_language(&self.buffers[buffer_id], &self.registry);
        self.buffers[buffer_id].reload_from_observation(observation)?;
        self.note_context_buffer_acceptance(buffer_id);
        self.resync_replaced_buffer(buffer_id, language_before);
        self.normalize_buffer(buffer_id);
        let path = self.buffers[buffer_id]
            .path
            .as_ref()
            .expect("a reloaded file buffer has a path");
        self.status(format!("reloaded {}", path.display()));
        self.report_new_registry_errors();
        Ok(())
    }

    fn report_unreloadable_observation(&mut self, observation: &FileObservation) -> Result<()> {
        let message = match observation {
            FileObservation::Deleted => "file was deleted on disk; there is nothing to reload",
            FileObservation::Binary { .. } => {
                "file became binary on disk; the text buffer was preserved"
            }
            FileObservation::Directory { .. } | FileObservation::Unreadable { .. } => {
                "file is unreadable on disk; the text buffer was preserved"
            }
            FileObservation::Text { .. } => return Ok(()),
        };
        self.action_failed(message);
        Ok(())
    }

    pub(super) fn reload_active(&mut self) -> Result<()> {
        match reload_dispatch(&self.active_buffer().kind) {
            ReloadDispatch::Provider => self.queue_provider_reload(),
            ReloadDispatch::Directory => self.refresh_directory(),
            ReloadDispatch::GitStatus => {
                self.refresh_git();
                Ok(())
            }
            ReloadDispatch::GitBranches => {
                self.open_git_branches();
                Ok(())
            }
            ReloadDispatch::GitWorktrees => {
                self.open_git_worktrees();
                Ok(())
            }
            ReloadDispatch::GitNetwork => {
                self.open_git_network(self.network.scope.clone());
                Ok(())
            }
            ReloadDispatch::GitLog => {
                self.open_git_log();
                Ok(())
            }
            ReloadDispatch::GitStash => {
                self.open_git_stashes();
                Ok(())
            }
            ReloadDispatch::File => self.reload_file(),
        }
    }

    /// Splits the active pane and opens `path` in the new one by name, as
    /// [`App::open_document`] does. The new pane inherits the history it
    /// remembers views by from the pane it was split from.
    pub(super) fn split_document(&mut self, axis: Axis, path: PathBuf) -> Result<()> {
        let was_showing = self.active().buffer;
        self.split(axis, Some(path))?;
        self.resume_markdown_page(was_showing);
        Ok(())
    }

    pub(super) fn split(&mut self, axis: Axis, path: Option<PathBuf>) -> Result<()> {
        if let Some(maximized) = self
            .maximized
            .filter(|_| !self.is_floating(self.active_pane))
        {
            return Err(CommandRefusal::routine(format!(
                "leave {} before creating a split",
                maximized.view.label()
            ))
            .into());
        }
        let cancelled_program = self.grammar.awaiting_character().is_some();
        let old = self.active_pane;
        let new = self.duplicate_pane(old);
        if let Some(float) = self.floating.panes.iter().find(|f| f.pane == old) {
            let mut bounds = float.bounds;
            bounds.x = bounds.x.saturating_add(2);
            bounds.y = bounds.y.saturating_add(1);
            self.add_floating_placement(new, super::floating::clamp(bounds, self.floating.editor));
        } else {
            self.layout.split(old, new, axis);
        }
        self.activate_pane(new);
        if let Some(path) = path {
            self.open_file(path)?;
        }
        self.status(split_status(axis));
        if cancelled_program {
            self.report_program_focus_cancellation();
        }
        Ok(())
    }

    /// Adds an unplaced pane showing what `old` shows, as a split makes it.
    /// The caller decides where it goes and whether it takes focus.
    pub(super) fn duplicate_pane(&mut self, old: usize) -> usize {
        self.refresh_background_buffer(self.panes[&old].buffer);
        let new = self.next_pane;
        self.next_pane += 1;
        let mut pane = self.panes[&old].clone();
        pane.program_selection_origin = None;
        pane.program_owner = None;
        // Expansion is an interaction chain owned by the pane where it was
        // started. A split copies the current selection but starts its own
        // empty chain, avoiding coupling through the application-wide mode.
        pane.syntax_history.clear();
        pane.selection_history.clear();
        // The new pane browses with an explorer of its own, so navigating in
        // one split cannot retarget the directory the other is showing. Until
        // it navigates it shares the view it was split from, which is what
        // makes a split of an explorer show the same directory twice.
        pane.directory_buffer = None;
        // A split of a terminal pane shows that pane's buffer, not a second
        // view of the same child. One pty has one size, and two panes sizing
        // it would fight over every resize; the terminal list is how a session
        // is put in front of another pane deliberately.
        pane.terminal = None;
        // A covered terminal is owed a return by the one pane that gave it
        // up, for the same reason. Two panes holding the claim would race to
        // reveal one session.
        pane.covered_terminal = None;
        self.panes.insert(new, pane);
        self.record_pane_opened(new);
        new
    }

    /// The split the `Space w v/s` and `Ctrl-w v/s` commands make.
    ///
    /// The terminal question is answered here rather than in `split` because
    /// `split` is the pane primitive: `:diff-this`, the tutorial, and the Git
    /// comparison all split in order to retarget both panes themselves, and
    /// they need the plain copy. Only a person asking for a window gets an
    /// explorer instead.
    ///
    /// Terminal Insert's explicit review boundary is preserved either way.
    /// The child stays live in its original pane, and the newly active pane
    /// uses Normal mode without asking the terminal session to capture a
    /// review snapshot.
    pub(super) fn split_window(&mut self, axis: Axis) -> Result<()> {
        let cancelled_program = self.grammar.awaiting_character().is_some();
        let insert_mode =
            self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer;
        // What the source pane is showing right now is the question, not
        // which buffer the pane kept behind a terminal.
        let from_terminal = self.active_terminal().is_some();
        let terminal_input = insert_mode && from_terminal;
        self.split(axis, None)?;
        debug_assert!(!terminal_input || self.active_terminal().is_none());
        if from_terminal {
            // The buffer the terminal's pane retained is that pane's history,
            // not a document the person asked for a second view of. Splitting
            // a terminal is a request for somewhere to work, so the new pane
            // starts where `Space E` would put it.
            self.open_explorer(None)?;
            // `open_file` reports what it opened, and the split is what was
            // asked for.
            self.status(split_status(axis));
        }
        self.finish_insert_window_command(insert_mode, terminal_input);
        if cancelled_program {
            self.report_program_focus_cancellation();
        }
        Ok(())
    }

    /// Marks the active buffer for comparison, or compares it with the buffer
    /// marked before it.
    ///
    /// Two calls make a view: the first names one side and the second names
    /// the other. Which panes they are in does not matter, because the second
    /// call arranges them — a buffer that is not on screen gets a split of its
    /// own, and two that already are keep the panes they are in.
    pub(super) fn diff_this(&mut self) {
        let pane_id = self.active_pane;
        let buffer = self.panes[&pane_id].buffer;
        let name = self.buffers[buffer].display_name();

        if self.buffers[buffer].is_directory() {
            self.action_failed("a directory listing cannot be compared");
            return;
        }
        if self.buffers[buffer].len_bytes() > MAX_DIFF_BYTES {
            self.action_failed(format!("{name} is too large to compare"));
            return;
        }

        if self.diffs.iter().any(|session| session.has_buffer(buffer)) {
            self.action_failed(format!(
                "{name} is already being compared; :diff-off closes it"
            ));
            return;
        }

        // A buffer marked and then closed leaves a mark pointing at nothing.
        // Treating that as no mark at all is what makes the second call the
        // one that opens a view rather than one that fails.
        let marked = self
            .pending_diff
            .filter(|marked| !self.closed_buffers.contains(marked));
        let Some(marked) = marked else {
            self.pending_diff = Some(buffer);
            self.status(format!(
                "marked {name}; run :diff-this in the buffer to compare it with"
            ));
            return;
        };
        if marked == buffer {
            self.pending_diff = None;
            self.status(format!("{name} is no longer marked for comparison"));
            return;
        }
        self.refresh_background_buffer(marked);
        // Checked again here rather than only when it was marked, because the
        // buffer may have been edited or refreshed in the meantime.
        if self.buffers[marked].len_bytes() > MAX_DIFF_BYTES {
            let marked = self.buffers[marked].display_name();
            self.pending_diff = None;
            self.action_failed(format!("{marked} is too large to compare"));
            return;
        }

        let Some((left, right)) = self.diff_sides(marked, buffer) else {
            self.action_failed("comparing needs room for two panes");
            return;
        };
        self.pending_diff = None;
        // Collapsed regions hide lines, and a hidden line cannot sit level
        // with anything, so a comparison starts from the whole of both files.
        for side in [left, right] {
            if let Some(pane) = self.panes.get_mut(&side.pane) {
                pane.folds.clear();
                pane.preserve_scroll = false;
            }
        }
        let left_text = self.buffers[left.buffer].to_string();
        let right_text = self.buffers[right.buffer].to_string();
        let session = DiffSession::new(left, right, &left_text, &right_text).with_revisions((
            self.buffers[left.buffer].revision(),
            self.buffers[right.buffer].revision(),
        ));
        let equal = session.alignment().is_equal();
        self.diffs.push(session);
        let left_name = self.buffers[left.buffer].display_name();
        let right_name = self.buffers[right.buffer].display_name();
        if equal {
            self.status(format!("{left_name} and {right_name} are identical"));
        } else {
            self.status(format!("comparing {left_name} with {right_name}"));
        }
    }

    /// Compares one immutable, freshly observed disk revision on the left
    /// with the authoritative editable buffer on the right.
    pub(super) fn diff_disk(&mut self) {
        let source = self.active().buffer;
        if self.buffers[source].kind != BufferKind::File {
            self.action_failed(":diff-disk requires an ordinary file buffer");
            return;
        }
        if self.maximized.is_some() && !self.is_floating(self.active_pane) {
            self.action_failed("leave the maximized view before comparing");
            return;
        }
        let existing_disk_diff = self.diffs.iter().position(|diff| {
            diff.has_buffer(source)
                && [Side::Left, Side::Right].into_iter().any(|side| {
                    let candidate = diff.side(side).buffer;
                    matches!(
                        self.buffers[candidate].generated_view_identity(),
                        Some(GeneratedViewIdentity::DiskSnapshot { source_buffer, .. })
                            if *source_buffer == source
                    )
                })
        });
        if self.diffs.iter().any(|diff| diff.has_buffer(source)) && existing_disk_diff.is_none() {
            self.action_failed("this buffer is already being compared; :diff-off closes it");
            return;
        }
        if self.buffers[source].len_bytes() > MAX_DIFF_BYTES {
            self.action_failed("the Runyte buffer is too large to compare");
            return;
        }
        let Some(event) = self.buffers[source].observe_now(source) else {
            self.action_failed(":diff-disk requires an ordinary file buffer");
            return;
        };
        self.apply_file_observation(event.clone());
        let FileObservation::Text { text, .. } = &event.observation else {
            let message = match &event.observation {
                FileObservation::Deleted => {
                    "the file was deleted; there is no disk text to compare"
                }
                FileObservation::Binary { .. } => {
                    "the disk version is binary and cannot be compared"
                }
                FileObservation::Directory { .. } | FileObservation::Unreadable { .. } => {
                    "the disk version is unreadable and cannot be compared"
                }
                FileObservation::Text { .. } => unreachable!(),
            };
            self.action_failed(message);
            return;
        };
        if text.len() > MAX_DIFF_BYTES {
            self.action_failed("the disk version is too large to compare");
            return;
        }

        let path = event.path.clone();
        let identity = GeneratedViewIdentity::DiskSnapshot {
            source_buffer: source,
            revision: Buffer::observed_revision_key(&event.observation),
        };
        let snapshot =
            Buffer::virtual_text_identified(identity, format!("[disk] {}", path.display()), text);
        let private_source = self.context_buffer_is_private(source);
        if let Some(index) = existing_disk_diff {
            let left = self.diffs[index].side(Side::Left);
            let right = self.diffs[index].side(Side::Right);
            debug_assert_eq!(right.buffer, source);
            self.buffers[left.buffer] = snapshot;
            if private_source {
                self.mark_context_buffer_private(left.buffer);
            }
            self.retire_syntax(left.buffer);
            let source_text = self.buffers[source].to_string();
            let session = DiffSession::new(left, right, text, &source_text).with_revisions((
                self.buffers[left.buffer].revision(),
                self.buffers[right.buffer].revision(),
            ));
            let equal = session.alignment().is_equal();
            self.diffs[index] = session;
            self.status(if equal {
                format!("{} and its disk version are identical", path.display())
            } else {
                format!("comparing disk with {}", path.display())
            });
            return;
        }
        self.buffers.push(snapshot);
        self.syntax.push(None);
        let disk = self.buffers.len() - 1;
        if private_source {
            self.mark_context_buffer_private(disk);
        }
        let Some((left, right)) = self.diff_sides(disk, source) else {
            self.closed_buffers.insert(disk);
            self.action_failed("comparing needs room for two panes");
            return;
        };
        debug_assert_eq!(left.buffer, disk);
        debug_assert_eq!(right.buffer, source);
        for side in [left, right] {
            if let Some(pane) = self.panes.get_mut(&side.pane) {
                pane.folds.clear();
                pane.preserve_scroll = false;
            }
        }
        let right_text = self.buffers[source].to_string();
        let session = DiffSession::new(left, right, text, &right_text).with_revisions((
            self.buffers[left.buffer].revision(),
            self.buffers[right.buffer].revision(),
        ));
        let equal = session.alignment().is_equal();
        self.diffs.push(session);
        self.status(if equal {
            format!("{} and its disk version are identical", path.display())
        } else {
            format!("comparing disk with {}", path.display())
        });
    }

    /// Settles which pane shows which buffer, and which of them is the left.
    ///
    /// Left and right are read off the screen rather than off the order the
    /// two buffers were marked in, so the side that is coloured as added is
    /// always the one the person sees on the right.
    pub(super) fn diff_sides(
        &mut self,
        marked: usize,
        active: usize,
    ) -> Option<(DiffSide, DiffSide)> {
        let active_pane = self.active_pane;
        let visible = self.visible_pane_ids();
        let marked_pane = match self
            .panes
            .iter()
            .find(|(pane_id, pane)| {
                **pane_id != active_pane
                    && visible.contains(pane_id)
                    && pane.terminal.is_none()
                    && pane.buffer == marked
            })
            .map(|(pane_id, _)| *pane_id)
        {
            Some(pane_id) => pane_id,
            None => {
                // Nothing else is showing the marked buffer, so it needs a
                // pane. A split always appends its new pane after the one it
                // came from, so the marked buffer takes over the original and
                // the buffer the person is in moves into the new one. That
                // reads the way the two commands were typed — the buffer
                // marked first is the one on the left — and the split carried
                // the person's selection with it, so they keep their place.
                self.split(Axis::Horizontal, None).ok()?;
                let opened = self.active_pane;
                let pane = self.panes.get_mut(&active_pane)?;
                pane.retarget(marked);
                pane.replace_selection(Selection::point(0));
                pane.scroll_row = 0;
                pane.scroll_wrap = 0;
                pane.scroll_col = 0;
                return Some((
                    DiffSide {
                        pane: active_pane,
                        buffer: marked,
                    },
                    DiffSide {
                        pane: opened,
                        buffer: active,
                    },
                ));
            }
        };

        let marked = DiffSide {
            pane: marked_pane,
            buffer: marked,
        };
        let active = DiffSide {
            pane: active_pane,
            buffer: active,
        };
        // The layout tree is walked first-then-second and laid out the same
        // way, so a pane's position in that walk is where it sits on screen.
        // Reading the order from the tree rather than from `areas` is what
        // makes it right for a pane split into existence a moment ago, which
        // has no geometry until the next frame.
        let mut ordered = Vec::new();
        self.layout.panes(&mut ordered);
        let position = |pane: usize| {
            if self.is_floating(active_pane) || self.is_floating(marked_pane) {
                let area = self.areas.get(&pane).copied().unwrap_or_default();
                (usize::from(area.x), usize::from(area.y), pane)
            } else {
                (
                    ordered
                        .iter()
                        .position(|id| *id == pane)
                        .unwrap_or(usize::MAX),
                    0,
                    pane,
                )
            }
        };
        Some(if position(active.pane) < position(marked.pane) {
            (active, marked)
        } else {
            (marked, active)
        })
    }

    /// Closes the comparison the active pane or buffer belongs to.
    pub(super) fn diff_off(&mut self) {
        let pane_id = self.active_pane;
        let buffer = self.panes[&pane_id].buffer;
        let temporary_pane = self.diffs.iter().find_map(|session| {
            session.pane_close_return()?;
            if session.has_pane(pane_id) {
                return Some(pane_id);
            }
            [Side::Left, Side::Right].into_iter().find_map(|side| {
                let side = session.side(side);
                (side.buffer == buffer).then_some(side.pane)
            })
        });
        if let Some(closing) = temporary_pane {
            if let Some(maximized) = self.maximized {
                self.status(format!(
                    "leave {} before closing the pane",
                    maximized.view.label()
                ));
                return;
            }
            let handled = self.close_temporary_comparison(closing);
            debug_assert!(handled, "the selected comparison must be temporary");
            return;
        }
        let before = self.diffs.len();
        self.diffs
            .retain(|session| !session.has_pane(pane_id) && !session.has_buffer(buffer));
        if self.diffs.len() != before {
            self.status("comparison closed");
            return;
        }
        if self.pending_diff.take().is_some() {
            self.status("no longer marked for comparison");
            return;
        }
        self.status("no comparison is open");
    }

    /// Whether `pane` is all that is left of the docked layout. Floating
    /// panes, shown or hidden, lie over the layout and never make another
    /// docked pane necessary, so they do not keep this one from being last.
    pub(super) fn is_last_docked_pane(&self, pane: usize) -> bool {
        !self.is_floating(pane) && self.layout == Layout::Pane(pane)
    }

    pub(super) fn close_pane(&mut self) {
        if self.is_floating(self.active_pane) {
            self.hide_float(self.active_pane);
            return;
        }
        if let Some(maximized) = self.maximized {
            self.status(format!(
                "leave {} before closing the pane",
                maximized.view.label()
            ));
            return;
        }
        if self.close_review_diff_in(self.active_pane) {
            return;
        }
        if self.arranged_pane_ids().len() == 1 || self.is_last_docked_pane(self.active_pane) {
            self.status("Cannot close the last pane. To quit runyte type :quit");
            return;
        }
        if self.close_temporary_comparison(self.active_pane) {
            return;
        }
        self.remove_pane(self.active_pane);
    }

    /// Collapses a comparison which was opened as one temporary paired view.
    ///
    /// The pane the person closes is removed. Its partner survives in the
    /// restored layout and returns to the exact buffer the pair replaced; if
    /// that buffer has since gone away, the workspace explorer is the stable
    /// fallback rather than either generated comparison side.
    pub(super) fn close_temporary_comparison(&mut self, closing: usize) -> bool {
        self.in_arrangement_of(closing, |app| app.close_arranged_comparison(closing))
    }

    fn close_arranged_comparison(&mut self, closing: usize) -> bool {
        let Some((index, other, return_buffer, compared_buffers)) =
            self.diffs.iter().enumerate().find_map(|(index, session)| {
                let return_buffer = session.pane_close_return()?;
                let [first, second] = session.panes();
                let other = if first == closing {
                    second
                } else if second == closing {
                    first
                } else {
                    return None;
                };
                Some((
                    index,
                    other,
                    return_buffer,
                    [
                        session.side(Side::Left).buffer,
                        session.side(Side::Right).buffer,
                    ],
                ))
            })
        else {
            return false;
        };

        // Focus the known survivor before changing the layout. Removing the
        // active last pane would otherwise wrap through an unrelated pane —
        // possibly a live terminal, which enters Insert mode — before coming
        // back here. The temporary focus would then leak its mode into the
        // restored document.
        if self.panes.contains_key(&other) {
            self.activate_pane(other);
        }
        let removed = self.remove_pane(closing);
        debug_assert!(removed, "a live comparison must own two live panes");
        if !removed {
            return true;
        }
        self.diffs.remove(index);
        if !self.panes.contains_key(&other) {
            return true;
        }
        if return_buffer < self.buffers.len() && !self.closed_buffers.contains(&return_buffer) {
            self.switch_buffer(return_buffer);
        } else if let Err(error) = self.open_explorer(None) {
            self.action_failed(error.to_string());
            return true;
        }
        if let Some(pane) = self.panes.get_mut(&other) {
            pane.buffer_history
                .retain(|buffer| !compared_buffers.contains(buffer));
        }
        self.status("comparison closed");
        true
    }

    /// Removes one pane while preserving a valid focus and layout.
    ///
    /// Unlike the user-facing close command, lifecycle callers may name an
    /// inactive pane and may run while a maximized view is showing the pane
    /// whose process just ended. The last pane remains an invariant of the editor.
    /// The pane leaves the arrangement it belongs to, visible or not.
    pub(super) fn remove_pane(&mut self, closing: usize) -> bool {
        self.in_arrangement_of(closing, |app| app.remove_arranged_pane(closing))
    }

    fn remove_arranged_pane(&mut self, closing: usize) -> bool {
        if self.arranged_pane_ids().len() == 1 || !self.panes.contains_key(&closing) {
            return false;
        }
        if self.layout == Layout::Pane(closing) {
            return false;
        }
        let mut ordered = self.visible_pane_ids();
        ordered.retain(|id| *id != closing);
        if ordered.is_empty() {
            self.layout.panes(&mut ordered);
            ordered.retain(|id| *id != closing);
        }
        if self.maximized.is_some_and(|m| m.pane == closing) {
            self.maximized = None;
        }
        let focus_changed = self.active_pane == closing;
        if focus_changed {
            self.activate_pane(ordered[0]);
        }
        if self.is_floating(closing) {
            self.floating.panes.retain(|f| f.pane != closing);
        } else if let Some(layout) = self.layout.clone().without(closing) {
            self.layout = layout;
        } else {
            return false;
        }
        self.panes.remove(&closing);
        self.document_previews.remove(&closing);
        self.areas.remove(&closing);
        self.pane_opened_at.remove(&closing);
        self.pane_activated_at.remove(&closing);
        if self.previously_focused_pane == Some(closing) {
            self.previously_focused_pane = None;
        }
        if self
            .maximized
            .is_some_and(|maximized| maximized.pane == closing)
        {
            self.maximized = None;
        }
        if focus_changed {
            self.finish_pane_focus(closing, false);
        }
        true
    }

    fn next_window(&mut self) {
        let panes = self.cycling_pane_ids();
        if let Some(index) = panes.iter().position(|pane| *pane == self.active_pane) {
            self.activate_pane(panes[(index + 1) % panes.len()]);
        }
    }

    /// Exchanges the complete contents of the active pane with the most
    /// recently focused surviving pane, then follows the active content to its
    /// new position. The split tree and its pane geometry remain untouched.
    pub(super) fn swap_window(&mut self) {
        if let Some(maximized) = self.maximized {
            self.action_failed(format!(
                "{} keeps the current pane maximized",
                maximized.view.label()
            ));
            return;
        }
        let active = self.active_pane;
        let Some(previous) = self
            .previously_focused_pane
            .filter(|pane| *pane != active && self.panes.contains_key(pane))
        else {
            self.action_failed("no previously focused pane to swap with");
            return;
        };
        self.swap_pane_contents(previous);
    }

    /// Exchanges the complete contents of the active pane with `previous`,
    /// then follows the active content to `previous`'s position. The split tree and
    /// its pane geometry remain untouched.
    pub(super) fn swap_pane_contents(&mut self, previous: usize) {
        let cancelled_program =
            previous != self.active_pane && self.grammar.awaiting_character().is_some();
        self.cancel_program_on_focus_change(previous);
        let active = self.active_pane;
        let active_content = self
            .panes
            .remove(&active)
            .expect("the active pane must exist");
        let previous_content = self
            .panes
            .remove(&previous)
            .expect("pane history must name a live pane");
        self.panes.insert(active, previous_content);
        self.panes.insert(previous, active_content);

        // Floating-terminal membership follows its current placement when
        // complete pane contents are exchanged across the docking boundary.
        for pane in [active, previous] {
            if let Some(id) = self.terminal_of_pane(pane) {
                if self.is_floating(pane) {
                    if !self.floating.terminals.contains(&id) {
                        self.floating.terminals.push(id);
                    }
                    self.floating.terminal_panes.insert(id, pane);
                    self.floating.last_terminal = Some(id);
                } else {
                    self.floating.terminals.retain(|other| *other != id);
                    self.floating.terminal_panes.remove(&id);
                    if self.floating.last_terminal == Some(id) {
                        self.floating.last_terminal = self.floating.terminals.last().copied();
                    }
                }
            }
        }

        let active_preview = self.document_previews.remove(&active);
        let previous_preview = self.document_previews.remove(&previous);
        if let Some(preview) = active_preview {
            self.document_previews.insert(previous, preview);
        }
        if let Some(preview) = previous_preview {
            self.document_previews.insert(active, preview);
        }

        if let Some(presentation) = self.search_selection.as_mut() {
            if presentation.pane == active {
                presentation.pane = previous;
            } else if presentation.pane == previous {
                presentation.pane = active;
            }
        }
        for diff in &mut self.diffs {
            diff.swap_panes(active, previous);
        }
        if let Some(tutorial) = self.tutorial.as_mut() {
            for pane in [&mut tutorial.instruction_pane, &mut tutorial.exercise_pane] {
                if *pane == active {
                    *pane = previous;
                } else if *pane == previous {
                    *pane = active;
                }
            }
        }

        let terminal_input = self.unbound_key_policy()
            == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            && self.terminal_of_pane(previous).is_some();
        self.activate_pane(previous);
        self.finish_pane_focus(active, terminal_input);
        self.status("swapped pane contents");
        if cancelled_program {
            self.report_program_focus_cancellation();
        }
    }

    /// Lays the active pane along one whole side of the layout, spanning
    /// everything else, the way Vim's `Ctrl-w H/J/K/L` do.
    ///
    /// Unlike `pane-swap` this reshapes the split tree, and the pane carries
    /// its identity with it: selections, folds, history and a terminal session
    /// stay with the content, which is what keeps focus where it was.
    pub(super) fn move_pane_to_edge(&mut self, axis: Axis, edge: Edge) {
        if let Some(maximized) = self.maximized {
            self.action_failed(format!(
                "{} keeps the current pane maximized",
                maximized.view.label()
            ));
            return;
        }
        if matches!(self.layout, Layout::Pane(_)) {
            self.status("only one pane");
            return;
        }
        let side = super::pane_drag::edge_name(axis, edge);
        if self.layout.move_to_edge(self.active_pane, axis, edge) {
            self.status(format!("moved pane to the {side} edge"));
        } else {
            self.status(format!("pane already spans the {side} edge"));
        }
    }

    /// Splits `target` in two and moves the active pane into its `edge` half.
    pub(super) fn move_pane_beside(&mut self, target: usize, axis: Axis, edge: Edge) {
        if self
            .layout
            .move_beside(self.active_pane, target, axis, edge)
        {
            let side = super::pane_drag::edge_name(axis, edge);
            self.status(format!("moved pane into the {side} half of another pane"));
        }
    }

    pub(super) fn only_window(&mut self) {
        if self.is_floating(self.active_pane) {
            let active = self.active_pane;
            self.hide_all_floats();
            self.focus_placement(active);
            self.toggle_maximized(MaximizedView::Fullscreen);
            return;
        }
        if let Some(maximized) = self.maximized {
            self.status(format!(
                "pane is already maximized by {}",
                maximized.view.label()
            ));
            return;
        }
        let active = self.active_pane;
        for pane in self.arranged_pane_ids() {
            if pane != active {
                self.panes.remove(&pane);
                self.document_previews.remove(&pane);
                self.areas.remove(&pane);
                self.pane_opened_at.remove(&pane);
                self.pane_activated_at.remove(&pane);
            }
        }
        self.floating.panes.clear();
        self.layout = Layout::Pane(active);
        self.previously_focused_pane = None;
        self.status("only window");
    }

    /// Levels the split tree: every pane the same width, and then every pane
    /// sharing a column the same height.
    ///
    /// The tree itself is untouched, so which pane sits beside or above which
    /// is exactly what it was; only the boundaries between them move. A
    /// maximized pane hides the tree rather than replacing it, so the levelled
    /// layout is what the next toggle reveals.
    pub(super) fn equalize_panes(&mut self) {
        if matches!(self.layout, Layout::Pane(_)) {
            self.status("only one pane");
            return;
        }
        self.layout.equalize();
        self.status("equalized panes");
    }

    /// The maximized presentation the named pane is currently drawn with, if
    /// it is the one being maximized.
    pub(crate) fn maximized_view(&self, pane: usize) -> Option<MaximizedView> {
        if let Some(float) = self.floating.panes.iter().find(|f| f.pane == pane) {
            return float.maximized;
        }
        self.maximized
            .filter(|maximized| maximized.pane == pane)
            .map(|maximized| maximized.view)
    }

    /// The fixed-width viewport a pane's content is placed in while one of the
    /// Zen views maximizes it, or `None` when the pane keeps its own layout.
    ///
    /// Text panes, terminal bodies and the size a terminal child is told all
    /// read this one value, so they agree on the width and on the side.
    pub(super) fn zen_layout(&self, pane: usize) -> Option<ContentLayout> {
        let horizontal = self.maximized_view(pane)?.zen_alignment()?;
        Some(ContentLayout::viewport(
            self.config.editor.zen_width,
            horizontal,
        ))
    }

    /// Toggles one maximized presentation without changing the underlying
    /// split tree. While active, frame preparation exposes only this pane at
    /// the full editor geometry; the next toggle reveals the untouched tree.
    ///
    /// The views are one state rather than several, so asking for another
    /// one switches to it instead of stacking a second maximization on top of
    /// the first. Only the view that is already showing toggles off. Fullscreen
    /// needs a split to maximize; with one pane it leaves the current view alone.
    pub(super) fn toggle_maximized(&mut self, view: MaximizedView) {
        if let Some(float) = self
            .floating
            .panes
            .iter_mut()
            .find(|f| f.pane == self.active_pane)
        {
            float.maximized = if float.maximized == Some(view) {
                None
            } else {
                Some(view)
            };
            return;
        }
        if self
            .maximized
            .is_some_and(|maximized| maximized.view == view)
        {
            self.maximized = None;
            match view {
                MaximizedView::Zen | MaximizedView::ZenLeft | MaximizedView::ZenRight => {
                    self.status("zen mode disabled");
                }
                MaximizedView::Fullscreen => self.status("full-screen view disabled"),
            }
            return;
        }
        if view == MaximizedView::Fullscreen && self.arranged_pane_ids().len() == 1 {
            self.status("only one pane");
            return;
        }
        self.maximized = Some(MaximizedPane {
            pane: self.active_pane,
            view,
        });
        let width = self.config.editor.zen_width;
        match view {
            MaximizedView::Zen => self.status(format!("zen mode enabled at {width} columns")),
            MaximizedView::ZenLeft => {
                self.status(format!("zen mode enabled at {width} columns, aligned left"))
            }
            MaximizedView::ZenRight => self.status(format!(
                "zen mode enabled at {width} columns, aligned right"
            )),
            MaximizedView::Fullscreen => self.status("full-screen view enabled"),
        }
    }

    fn advance_pane_history(&mut self) -> u64 {
        self.pane_history_clock = self.pane_history_clock.wrapping_add(1);
        self.pane_history_clock
    }

    pub(super) fn record_pane_opened(&mut self, pane: usize) {
        let order = self.advance_pane_history();
        self.pane_opened_at.insert(pane, order);
    }

    pub(super) fn activate_pane(&mut self, pane: usize) {
        self.raise_float(pane);
        self.leave_directory_tree();
        let order = self.advance_pane_history();
        self.pane_activated_at.insert(pane, order);
        if pane != self.active_pane {
            self.line_select = None;
            self.cancel_program_on_focus_change(pane);
            self.grammar.reset_prefix();
            self.previously_focused_pane = Some(self.active_pane);
        }
        self.active_pane = pane;
        if let Some(id) = self.terminal_of_pane(pane) {
            self.note_terminal_focused(id);
        }
        self.note_destination_activation();
    }

    /// Gives a pointer press ownership of its pane without carrying document
    /// Insert across a focus boundary. A live terminal destination starts
    /// input, while a reviewed terminal keeps its snapshot and a press in the
    /// current document pane can still reposition its Insert caret. The drag
    /// path remains free to enter Select mode.
    pub(super) fn activate_pane_from_pointer(&mut self, pane: usize) {
        self.leave_directory_tree();
        if pane != self.active_pane && self.accepts_text_input() {
            self.enter_normal_mode();
        }
        self.activate_pane(pane);
        if let Some(id) = self.terminal_of_pane(pane) {
            self.settle_terminal_focus(id);
        }
    }

    pub(super) fn pane_focus_rank(&self, pane: usize) -> (bool, u64, u64, usize) {
        let activated = self.pane_activated_at.get(&pane).copied();
        (
            activated.is_some(),
            activated.unwrap_or_default(),
            self.pane_opened_at.get(&pane).copied().unwrap_or_default(),
            pane,
        )
    }

    fn pane_neighbor(&self, dx: i32, dy: i32) -> Option<usize> {
        let current = self.areas.get(&self.active_pane).copied()?;
        if self.floating.panes.iter().any(|f| f.visible) {
            let center = |r: super::Rect| {
                (
                    i32::from(r.x) * 2 + i32::from(r.width),
                    i32::from(r.y) * 2 + i32::from(r.height),
                )
            };
            let (x, y) = center(current);
            let visible = self.visible_pane_ids();
            let candidate = self
                .areas
                .iter()
                .filter(|(id, _)| **id != self.active_pane && visible.contains(id))
                .filter_map(|(id, rect)| {
                    let (ox, oy) = center(*rect);
                    let (cx, cy) = (ox - x, oy - y);
                    ((dx != 0 && cx * dx > 0) || (dy != 0 && cy * dy > 0))
                        .then_some((*id, cx.abs() + cy.abs()))
                })
                .min_by_key(|(_, distance)| *distance)
                .map(|(id, _)| id);
            return candidate.or_else(|| {
                self.is_floating(self.active_pane)
                    .then(|| {
                        visible
                            .into_iter()
                            .filter(|id| *id != self.active_pane)
                            .max_by_key(|id| self.pane_focus_rank(*id))
                    })
                    .flatten()
            });
        }
        let current_right = current.x.saturating_add(current.width);
        let current_bottom = current.y.saturating_add(current.height);
        self.areas
            .iter()
            .filter(|(id, _)| **id != self.active_pane)
            .filter_map(|(id, rect)| {
                let right = rect.x.saturating_add(rect.width);
                let bottom = rect.y.saturating_add(rect.height);
                let vertical_overlap = current.y.max(rect.y) < current_bottom.min(bottom);
                let horizontal_overlap = current.x.max(rect.x) < current_right.min(right);
                let shares_edge = if dx != 0 {
                    ((dx < 0 && right == current.x) || (dx > 0 && rect.x == current_right))
                        && vertical_overlap
                } else {
                    ((dy < 0 && bottom == current.y) || (dy > 0 && rect.y == current_bottom))
                        && horizontal_overlap
                };
                shares_edge.then_some(*id)
            })
            .max_by_key(|pane| self.pane_focus_rank(*pane))
    }

    pub(super) fn focus(&mut self, dx: i32, dy: i32) {
        // A maximized pane has no neighbours to move to, and saying so is the
        // rule rather than a consequence of the frame's geometry: `self.areas`
        // holds one pane only from the next `prepare_view` onwards, so a
        // replayed macro that maximizes and then moves would otherwise read
        // the previous frame's rectangles and focus a pane nobody can see.
        if let Some(maximized) = self
            .maximized
            .filter(|_| !self.floating.panes.iter().any(|f| f.visible))
        {
            self.status(format!(
                "{} keeps the current pane maximized",
                maximized.view.label()
            ));
            return;
        }
        // `active_pane` is public for frontend ownership and tests, so observe
        // the current value at this semantic boundary even if it was assigned
        // without going through `activate_pane`.
        self.activate_pane(self.active_pane);
        if let Some(id) = self.pane_neighbor(dx, dy) {
            self.activate_pane(id);
            if self.unbound_key_policy() == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
                && self.active_buffer().is_read_only()
            {
                self.set_editing_role(Mode::Normal);
            }
        }
    }

    pub(super) fn focus_from_terminal_insert(&mut self, dx: i32, dy: i32) {
        if self.directory_tree.focused {
            if dx > 0 {
                let previous = self.active_pane;
                let current_row = self.areas.get(&previous).map_or(0, |area| area.y);
                let next = self.directory_tree_geometry.and_then(|(tree, _)| {
                    self.areas
                        .iter()
                        .filter(|(_, area)| area.x == tree.x.saturating_add(tree.width))
                        .max_by_key(|(id, area)| {
                            (
                                area.y <= current_row
                                    && current_row < area.y.saturating_add(area.height),
                                self.pane_focus_rank(**id),
                            )
                        })
                        .map(|(id, _)| *id)
                });
                let terminal_input = self.source_unbound_key_policy(
                    self.directory_tree_previous_mode,
                    self.directory_tree_previous_binding_mode.as_deref(),
                ) == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
                    && self.terminal_of_pane(previous).is_some();
                self.leave_directory_tree();
                if let Some(next) = next {
                    self.activate_pane(next);
                    self.finish_pane_focus(previous, terminal_input);
                    if self.active_terminal().is_none()
                        && self.active_buffer().is_read_only()
                        && self.accepts_text_input()
                    {
                        self.enter_normal_mode();
                    }
                }
            }
            return;
        }
        if dx < 0
            && self.directory_tree.visible
            && self.maximized.is_none()
            && self.pane_neighbor(dx, dy).is_none()
            && self.directory_tree_geometry.is_some_and(|(tree, _)| {
                self.areas
                    .get(&self.active_pane)
                    .is_some_and(|area| area.x == tree.x + tree.width)
            })
        {
            self.enter_directory_tree();
            return;
        }
        let terminal_input = self.unbound_key_policy()
            == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            && self.active_terminal().is_some();
        let replacing = self.overwrites_text_input();
        let source_mode = self.mode;
        let source_name = self.binding_mode_name();
        let previous_pane = self.active_pane;
        let replace_focus_moves = replacing
            && self.maximized.is_none()
            && self
                .pane_neighbor(dx, dy)
                .is_some_and(|pane| pane != previous_pane);
        if replace_focus_moves {
            self.enter_normal_mode();
        }
        self.focus(dx, dy);
        self.finish_pane_focus(previous_pane, terminal_input);
        if replacing && self.active_pane != previous_pane && self.active_terminal().is_none() {
            if self.active_buffer().is_read_only() {
                self.set_editing_role(Mode::Normal);
            } else {
                self.reenter_carried_mode(source_mode, source_name.as_deref());
            }
        }
    }

    pub(super) fn next_window_from_terminal_insert(&mut self) {
        if self.directory_tree.focused {
            self.leave_directory_tree();
            return;
        }
        let terminal_input = self.unbound_key_policy()
            == crate::keymap::mode_graph::UnboundKeys::PassToBuffer
            && self.active_terminal().is_some();
        let replacing = self.overwrites_text_input();
        let source_mode = self.mode;
        let source_name = self.binding_mode_name();
        let previous_pane = self.active_pane;
        let panes = self.cycling_pane_ids();
        let replace_focus_moves = replacing
            && self.maximized.is_none()
            && panes
                .iter()
                .position(|pane| *pane == previous_pane)
                .is_some_and(|index| panes[(index + 1) % panes.len()] != previous_pane);
        if replace_focus_moves {
            self.enter_normal_mode();
        }
        self.next_window();
        self.finish_pane_focus(previous_pane, terminal_input);
        if replacing && self.active_pane != previous_pane && self.active_terminal().is_none() {
            if self.active_buffer().is_read_only() {
                self.set_editing_role(Mode::Normal);
            } else {
                self.reenter_carried_mode(source_mode, source_name.as_deref());
            }
        }
    }

    /// Settles a user-driven pane focus change at the destination's natural
    /// mode. Live terminals resume input, reviewed terminals keep their
    /// snapshot, and documents reached directly from Terminal Insert remain
    /// protected by Normal mode.
    pub(super) fn finish_pane_focus(&mut self, previous_pane: usize, terminal_input: bool) {
        if self.active_pane == previous_pane {
            return;
        }
        if let Some(id) = self.active_terminal() {
            self.settle_terminal_focus(id);
            self.grammar.reset_prefix();
        } else if terminal_input {
            self.enter_normal_mode();
        }
    }

    /// Chooses the mode of a terminal that gained focus without interpreting
    /// focus itself as an input request. Review belongs to the terminal
    /// session, so it survives application-wide mode changes in other panes.
    pub(super) fn settle_terminal_focus(&mut self, id: TerminalId) {
        let insert_available = self.role_available(Mode::Insert);
        let Some(session) = self.terminals.get_mut(id) else {
            return;
        };
        if !session.live() || !insert_available {
            session.begin_review();
            self.set_editing_role(Mode::Normal);
        } else if session.reviewing() {
            self.set_editing_role(Mode::Normal);
        } else {
            session.scroll_to_live();
            self.set_editing_role(Mode::Insert);
        }
    }

    /// Settles the destination of a window command begun from Insert mode.
    ///
    /// Mode is application-wide, while review belongs to one terminal
    /// session. A terminal reached from another terminal can therefore still
    /// own a snapshot captured before the source — terminal or document —
    /// entered Insert. Pane focus preserves that snapshot; a document reached
    /// from Terminal Insert instead uses Normal so the next key cannot edit it
    /// accidentally.
    fn finish_insert_window_command(&mut self, insert_mode: bool, terminal_input: bool) {
        if !insert_mode {
            return;
        }
        if let Some(id) = self.active_terminal() {
            self.settle_terminal_focus(id);
        } else if terminal_input {
            self.enter_normal_mode();
        }
    }
}

impl App {
    /// Refuses a text command over an image or PDF surface. The buffer behind
    /// the surface holds one row per page, so a word motion, a register or a
    /// search there would change something nobody can see. Help leaves out
    /// exactly the keys refused here.
    pub(super) fn refuse_on_media_surface(
        &mut self,
        command: crate::command::EditorCommand,
    ) -> bool {
        use crate::keymap::{BindingScope, admission};
        if self.key_binding_scope() != BindingScope::Media
            || admission::admits_command(BindingScope::Media, command)
        {
            return false;
        }
        self.action_failed(format!(
            "{} does not apply to an image or PDF page",
            command.metadata().description.to_lowercase()
        ));
        true
    }

    pub(super) fn begin_media_selection(&mut self) {
        if self.key_binding_scope() != crate::keymap::BindingScope::Media || !self.native_media {
            return;
        }
        self.request_media_view(crate::media::ViewAction::BeginSelection);
    }

    pub(super) fn handle_media_command(&mut self, command: crate::command::EditorCommand) -> bool {
        use crate::{command::EditorCommand as C, media::ViewAction as A};
        if self.active_terminal().is_some() {
            return false;
        }
        let Some(pdf) = self
            .active_buffer()
            .media_path
            .as_deref()
            .map(crate::media::is_pdf)
        else {
            return false;
        };
        if self.active().shows_pdf_pages() {
            match command {
                C::MediaShowPage => {
                    self.active_mut().pdf_page_list = None;
                    self.set_editing_role(Mode::Normal);
                }
                C::MediaBack => {
                    if self.motion_extends() {
                        self.set_editing_role(Mode::Normal);
                        let head = self.active().selection.primary().head;
                        self.active_mut().replace_selection(Selection::point(head));
                        return true;
                    }
                    self.leave_media();
                }
                C::MediaLeave => self.leave_media(),
                _ => return false,
            }
            return true;
        }
        if self.refuse_on_media_surface(command) {
            return true;
        }
        if pdf
            && matches!(
                command,
                C::PageDown | C::PageUp | C::HalfPageDown | C::HalfPageUp
            )
        {
            let next = matches!(command, C::PageDown | C::HalfPageDown);
            self.motion(if next {
                super::Motion::Down
            } else {
                super::Motion::Up
            });
            return true;
        }
        if pdf
            && !self.native_media
            && matches!(
                command,
                C::MediaMoveUp | C::MoveUp | C::MediaMoveDown | C::MoveDown
            )
        {
            self.motion(if matches!(command, C::MediaMoveDown | C::MoveDown) {
                super::Motion::Down
            } else {
                super::Motion::Up
            });
            return true;
        }
        let action = match command {
            C::MediaZoomIn => A::ZoomIn,
            C::MediaZoomOut => A::ZoomOut,
            C::MediaFit => A::Fit,
            C::MediaActualSize => A::ActualSize,
            // Media selections remain available to copy after leaving Select mode.
            // There is no text caret to collapse on this surface.
            C::CollapseSelection => return true,
            C::MoveLeft if self.motion_extends() => A::ExtendLeft,
            C::MoveRight if self.motion_extends() => A::ExtendRight,
            C::MediaMoveUp | C::MoveUp if self.motion_extends() => A::ExtendUp,
            C::MediaMoveDown | C::MoveDown if self.motion_extends() => A::ExtendDown,
            C::MediaPanLeft | C::MoveLeft => A::PanLeft,
            C::MediaPanRight | C::MoveRight => A::PanRight,
            C::ScrollViewUp => A::PanUp,
            C::ScrollViewDown => A::PanDown,
            // A page that fits has nowhere to pan, so the motion turns it.
            C::MediaMoveUp | C::MoveUp if pdf && self.media_view().at_fit() => {
                self.turn_media_page(-1);
                return true;
            }
            C::MediaMoveDown | C::MoveDown if pdf && self.media_view().at_fit() => {
                self.turn_media_page(1);
                return true;
            }
            C::MediaMoveUp | C::MoveUp => A::PanUp,
            C::MediaMoveDown | C::MoveDown => A::PanDown,
            C::AlignViewCenter | C::AlignViewMiddle => A::Center,
            // `Space c y` copies to the system clipboard everywhere; here the
            // selection is the media's own, not the hidden page rows.
            C::MediaCopySelection | C::ClipboardYank => A::CopySelection,
            C::MediaBack => {
                self.set_editing_role(Mode::Normal);
                match self.media_view().back() {
                    Some(action) => action,
                    None => {
                        self.leave_media();
                        return true;
                    }
                }
            }
            C::MediaSelectAll => A::SelectAll,
            C::MediaSelectionClear => A::ClearSelection,
            C::MediaLeave => {
                self.leave_media();
                return true;
            }
            _ => return false,
        };
        self.request_media_view(action);
        true
    }

    /// Moves the displayed page, stopping at the document's ends.
    fn turn_media_page(&mut self, delta: isize) {
        let rows = self.active_buffer().text().len_lines();
        let row = (self.media_page() - 1)
            .saturating_add_signed(delta)
            .min(rows.saturating_sub(1));
        let offset = self.active_buffer().text().line_to_offset(row);
        self.active_mut()
            .replace_selection(Selection::point(offset));
    }

    /// A PDF page shown in a window returns to the page rows. Those rows and
    /// anything else return to the directory holding the file.
    fn leave_media(&mut self) {
        let pdf = self
            .active_buffer()
            .media_path
            .as_deref()
            .is_some_and(crate::media::is_pdf);
        if pdf && self.native_media && !self.active().shows_pdf_pages() {
            self.active_mut().pdf_page_list = Some(self.active().buffer);
        } else if let Err(error) = self.open_active_directory_explorer() {
            self.action_failed(error.to_string());
        }
    }
}

impl App {
    /// Native media pointer events focus their explicit document without
    /// treating pixel coordinates as rows in the PDF's page projection.
    pub fn navigate_native_media(&mut self, pane: usize, path: &Path, delta: i32) {
        if self.has_input_overlay() || self.mode == Mode::Command {
            return;
        }
        let Some(target) = self.panes.get(&pane) else {
            return;
        };
        if target.shows_pdf_pages()
            || target.terminal.is_some()
            || self.buffers[target.buffer].media_path.as_deref() != Some(path)
        {
            return;
        }
        self.activate_pane_from_pointer(pane);
        if delta != 0 {
            self.turn_media_page(delta as isize);
        }
    }
}

impl App {
    /// Retained page metadata can attach to a reopened PDF without rerendering it.
    pub fn update_native_media_pages(&mut self, path: &Path, pages: usize) {
        if !(1..=10_000).contains(&pages) {
            return;
        }
        let first = format!("Page 1 of {pages}");
        let mut changed = Vec::new();
        for (id, buffer) in self.buffers.iter_mut().enumerate() {
            if self.closed_buffers.contains(&id)
                || buffer.media_path.as_deref() != Some(path)
                || (buffer.text().len_lines() == pages
                    && buffer.text().line_string(0).trim_end() == first)
            {
                continue;
            }
            let text = (1..=pages)
                .map(|page| format!("Page {page} of {pages}"))
                .collect::<Vec<_>>()
                .join("\n");
            let previous = buffer.text().clone();
            buffer.replace_virtual_text(&text);
            // Page numbers are the stable identity. Changing "of 9" to "of 10"
            // shifts every subsequent character offset without moving any page.
            for pane in self.panes.values_mut() {
                let remap = |range: crate::selection::Range| {
                    crate::selection::Range::new(
                        buffer.offset_of(previous.position_of(range.anchor)),
                        buffer.offset_of(previous.position_of(range.head)),
                    )
                };
                if pane.buffer == id {
                    pane.replace_selection(pane.selection.transform_coordinates(remap));
                }
                if let Some(saved) = pane.saved_view_positions.get_mut(&id) {
                    *saved = super::view_position::ViewPosition {
                        selection: saved.selection.transform_coordinates(remap),
                        scroll_row: saved.scroll_row.min(pages - 1),
                        ..saved.clone()
                    };
                }
            }
            changed.push(id);
        }
        for id in changed {
            // Only consume a launch position when a pane can display it. A
            // background PDF keeps it for the next activation instead.
            if self.panes.values().any(|pane| pane.buffer == id)
                && let Some(selection) = self.take_pending_launch_selection(id)
            {
                for pane in self.panes.values_mut() {
                    if pane.buffer == id {
                        pane.replace_selection(selection.clone());
                    }
                    if let Some(saved) = pane.saved_view_positions.get_mut(&id) {
                        *saved = super::view_position::ViewPosition {
                            selection: selection.clone(),
                            ..saved.clone()
                        };
                    }
                }
            }
            self.normalize_buffer(id);
        }
    }
}
