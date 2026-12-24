// SPDX-License-Identifier: MPL-2.0

//! The public `--session-list --json` document.
//!
//! The user guide documents every name and value here. Within one version,
//! fields and values may be added but not renamed, removed or given another
//! meaning.

use crate::workspace::WorkspaceRow;
use serde::Serialize;
use std::{borrow::Cow, io::Write};

const VERSION: u32 = 1;

#[derive(Serialize)]
struct Document<'a> {
    version: u32,
    sessions: Vec<Session<'a>>,
}

#[derive(Serialize)]
struct Session<'a> {
    id: &'a str,
    name: Option<&'a str>,
    directory: Cow<'a, str>,
    state: State,
    attachment: Option<Attachment>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Running,
    /// Running, but it did not answer in time.
    Unresponsive,
    /// Running another protocol, so this build can ask it nothing.
    Incompatible,
    Stopped,
}

#[derive(Serialize)]
struct Attachment {
    id: u64,
    window: bool,
    drawn: Option<bool>,
}

impl<'a> From<&'a WorkspaceRow> for Session<'a> {
    fn from(row: &'a WorkspaceRow) -> Self {
        Self {
            id: &row.id,
            name: row.name.as_deref(),
            directory: row.project_root.to_string_lossy(),
            state: match row {
                WorkspaceRow { running: false, .. } => State::Stopped,
                WorkspaceRow {
                    incompatible_protocol: Some(_),
                    ..
                } => State::Incompatible,
                WorkspaceRow {
                    interactive_attached: None,
                    ..
                } => State::Unresponsive,
                _ => State::Running,
            },
            attachment: row.attachment.map(|attachment| Attachment {
                id: attachment.id,
                window: attachment.window,
                drawn: attachment.drawn,
            }),
        }
    }
}

pub(super) fn write<'a>(
    mut output: impl Write,
    rows: impl IntoIterator<Item = &'a WorkspaceRow>,
) -> anyhow::Result<()> {
    let document = Document {
        version: VERSION,
        sessions: rows.into_iter().map(Into::into).collect(),
    };
    serde_json::to_writer(&mut output, &document)?;
    writeln!(output)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::WorkspaceAttachment;
    use std::path::PathBuf;

    fn row() -> WorkspaceRow {
        WorkspaceRow {
            publication_key: None,
            unread_terminals: None,
            terminal_bell: None,
            id: "0123abcd".to_owned(),
            name: None,
            number: None,
            last_active_unix_seconds: None,
            project_root: PathBuf::from("/work/notes"),
            running: true,
            incompatible_protocol: None,
            unsaved_buffers: None,
            open_buffers: None,
            pending_wait_requests: None,
            plugin_jobs: None,
            activity_leases: None,
            activities: Vec::new(),
            live_terminals: None,
            terminal_sessions: None,
            terminal_line_activity_unix_seconds: None,
            interactive_attached: Some(false),
            attachment: None,
            git: None,
            missing_directory: false,
        }
    }

    fn document(rows: &[WorkspaceRow]) -> String {
        let mut output = Vec::new();
        write(&mut output, rows).unwrap();
        String::from_utf8(output).unwrap()
    }

    /// The published field names and their order. Changing this text changes
    /// what programs outside Runyte read.
    #[test]
    fn document_text_is_stable() {
        assert_eq!(document(&[]), "{\"version\":1,\"sessions\":[]}\n");
        let attached = WorkspaceRow {
            name: Some("日本".to_owned()),
            interactive_attached: Some(true),
            attachment: Some(WorkspaceAttachment {
                id: 3,
                window: true,
                drawn: Some(true),
            }),
            ..row()
        };
        assert_eq!(
            document(&[attached, row()]),
            concat!(
                r#"{"version":1,"sessions":["#,
                r#"{"id":"0123abcd","name":"日本","directory":"/work/notes","state":"running","#,
                r#""attachment":{"id":3,"window":true,"drawn":true}},"#,
                r#"{"id":"0123abcd","name":null,"directory":"/work/notes","state":"running","#,
                r#""attachment":null}]}"#,
                "\n"
            )
        );
    }

    #[test]
    fn state_says_whether_a_missing_attachment_is_known() {
        for (state, row) in [
            ("running", row()),
            (
                "unresponsive",
                WorkspaceRow {
                    interactive_attached: None,
                    ..row()
                },
            ),
            (
                "incompatible",
                WorkspaceRow {
                    incompatible_protocol: Some(1),
                    interactive_attached: None,
                    ..row()
                },
            ),
            (
                "stopped",
                WorkspaceRow {
                    running: false,
                    interactive_attached: None,
                    ..row()
                },
            ),
        ] {
            let text = document(&[row]);
            assert!(text.contains(&format!(r#""state":"{state}""#)), "{text}");
        }
    }
}
