// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    app::{App, HostPorts},
    clipboard::SystemClipboard,
    command::{CommandExecutionContext, CommandInvocation, EditorCommand, parse_colon_command},
    selection::{Range, Selection},
    test_support::TestRuntimeRoot,
};

struct Clipboard;

fn shell(unix: &'static str, windows: &'static str) -> &'static str {
    if cfg!(windows) { windows } else { unix }
}
impl SystemClipboard for Clipboard {
    fn read(&mut self) -> anyhow::Result<String> {
        anyhow::bail!("inert")
    }
    fn write(&mut self, _: &str) -> anyhow::Result<()> {
        Ok(())
    }
}
fn host(
    text: &str,
) -> (
    TestRuntimeRoot,
    WorkspaceHost,
    tokio::sync::mpsc::Receiver<Completion>,
) {
    let root = TestRuntimeRoot::new("pipe").unwrap();
    let app = App::new_in_isolated_project(root.path(), HostPorts::isolated(Box::new(Clipboard)))
        .unwrap();
    let mut host = WorkspaceHost::new(app);
    host.app.apply_to_buffer(0, &Transaction::insert(0, text));
    host.app.buffers[0].commit_undo_group();
    host.app.panes.get_mut(&0).unwrap().selection = Selection::single(Range::new(
        0,
        host.app.buffers[0].row_end_offset(host.app.buffers[0].last_row(), false),
    ));
    let receiver = host.start_pipe_service();
    (root, host, receiver)
}
fn invoke(host: &mut WorkspaceHost, command: &str) {
    host.app
        .execute(parse_colon_command(command).unwrap())
        .unwrap();
    host.sync_pipe();
}
/// How long a test waits for a filter job to complete.
///
/// Longer than the 30 seconds a job is allowed, so a job that runs out of time
/// reports that itself and the test fails on what the job said. A shorter wait
/// gave up on jobs that were still within their time: starting the filter
/// shell takes about 0.3 seconds on an idle Windows machine and over five when
/// every core is busy, as when the whole test suite runs in parallel.
const COMPLETION_WAIT: std::time::Duration = std::time::Duration::from_secs(45);

async fn finish(host: &mut WorkspaceHost, receiver: &mut tokio::sync::mpsc::Receiver<Completion>) {
    let completion = tokio::time::timeout(COMPLETION_WAIT, receiver.recv())
        .await
        .unwrap()
        .unwrap();
    host.handle_pipe_completion(completion);
}
fn undo(host: &mut WorkspaceHost) {
    host.app
        .execute(
            CommandInvocation::editor(EditorCommand::Undo, CommandExecutionContext::default())
                .unwrap(),
        )
        .unwrap();
}

#[tokio::test]
async fn both_spellings_preserve_newlines_and_undo_once_without_a_frame() {
    for prefix in ["pipe", "|"] {
        let command = format!(
            "{prefix} {}",
            shell(
                "sort",
                r#"[Console]::Write((([Console]::In.ReadToEnd().TrimEnd([char]10).Split([char]10) | Sort-Object) -join "`n") + "`n")"#,
            )
        );
        let (_root, mut host, mut receiver) = host("b\na\n");
        invoke(&mut host, &command);
        finish(&mut host, &mut receiver).await;
        assert_eq!(host.app.buffers[0].to_string(), "a\nb\n");
        assert!(host.current_frame_id().is_none());
        undo(&mut host);
        assert_eq!(host.app.buffers[0].to_string(), "b\na\n");
    }
}

#[tokio::test]
async fn unicode_reversed_selections_remain_independent_across_panes_and_attachments() {
    let (root, mut host, mut receiver) = host("éß 😀xy");
    host.app.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::new(1, 0), Range::new(3, 5)], 1);
    invoke(
        &mut host,
        shell(
            "pipe cat; printf '!\\n'",
            r#"pipe [Console]::Write([Console]::In.ReadToEnd() + "!`n")"#,
        ),
    );
    host.note_plugin_frontend(false);
    host.sync_plugin_observers();
    host.app
        .execute(parse_colon_command("vsplit").unwrap())
        .unwrap();
    let path = root.join("other.txt");
    std::fs::write(&path, "other").unwrap();
    let other = host.open_buffer(path, true).unwrap();
    finish(&mut host, &mut receiver).await;
    host.note_plugin_frontend(true);
    host.sync_plugin_observers();
    assert_eq!(host.app.buffers[0].to_string(), "éß!\n 😀xy!\n");
    assert_eq!(BufferId::from_index(host.app.active().buffer), other);
    assert_eq!(host.app.active_buffer().to_string(), "other");
    assert!(receiver.try_recv().is_err());
}

#[tokio::test]
async fn stale_closed_readonly_and_cancelled_results_never_apply() {
    for scenario in ["edit", "undo", "closed", "readonly", "cancel"] {
        let (_root, mut host, mut receiver) = host("abc");
        invoke(
            &mut host,
            shell("pipe printf changed", "pipe [Console]::Write('changed')"),
        );
        let completion = receiver.recv().await.unwrap();
        match scenario {
            "edit" | "undo" => {
                host.app.apply_to_buffer(0, &Transaction::insert(3, "!"));
                if scenario == "undo" {
                    undo(&mut host);
                }
            }
            "closed" => host.close_buffer(BufferId::from_index(0), true).unwrap(),
            "readonly" => host.app.buffers[0].kind = crate::buffer::BufferKind::Help,
            "cancel" => invoke(&mut host, "pipe-cancel"),
            _ => unreachable!(),
        }
        let before = host.app.buffers[0].to_string();
        host.handle_pipe_completion(completion);
        assert_eq!(host.app.buffers[0].to_string(), before, "{scenario}");
        assert!(host.app.pipe.cancellation.is_none());
    }
}

#[tokio::test]
async fn failed_selection_is_atomic_and_empty_output_deletes() {
    let (_root, mut host, mut receiver) = host("a b");
    host.app.panes.get_mut(&0).unwrap().selection =
        Selection::new(vec![Range::new(0, 0), Range::new(2, 2)], 0);
    invoke(
        &mut host,
        shell(
            "pipe input=$(cat); if [ \"$input\" = b ]; then echo failed >&2; exit 3; fi; printf changed",
            "pipe if ([Console]::In.ReadToEnd() -eq 'b') { [Console]::Error.Write('failed'); exit 3 }; [Console]::Write('changed')",
        ),
    );
    finish(&mut host, &mut receiver).await;
    assert_eq!(host.app.buffers[0].to_string(), "a b");
    invoke(
        &mut host,
        shell("| cat >/dev/null", "| $null = [Console]::In.ReadToEnd()"),
    );
    finish(&mut host, &mut receiver).await;
    assert_eq!(host.app.buffers[0].to_string(), " ");
    undo(&mut host);
    assert_eq!(host.app.buffers[0].to_string(), "a b");
}

#[tokio::test]
async fn admission_and_shutdown_bound_the_workspace_job() {
    let (_root, mut host, mut receiver) = host("abc");
    invoke(
        &mut host,
        shell("pipe sleep 30", "pipe Start-Sleep -Seconds 30"),
    );
    assert!(matches!(
        host.app
            .execute(parse_colon_command("pipe cat").unwrap())
            .unwrap(),
        crate::app::CommandOutcome::UserError(_)
    ));
    host.shutdown_pipe().await;
    assert!(
        receiver
            .recv()
            .await
            .unwrap()
            .0
            .unwrap_err()
            .contains("cancelled")
    );
    assert!(host.pipe_worker.is_none());
}

#[tokio::test]
async fn command_quotes_trailing_escapes_and_captured_directory_reach_the_shell() {
    let (root, mut host, mut receiver) = host("abc");
    let invocation = host
        .app
        .parse_command(shell(
            "pipe printf '%s' escaped\\ ",
            "pipe [Console]::Write('escaped ') ",
        ))
        .unwrap();
    host.app.execute(invocation).unwrap();
    host.sync_pipe();
    finish(&mut host, &mut receiver).await;
    assert_eq!(host.app.buffers[0].to_string(), "escaped ");
    host.app
        .execute(CommandInvocation::editor(EditorCommand::SelectAll, Default::default()).unwrap())
        .unwrap();
    let invocation = host
        .app
        .parse_command(shell(
            "| pwd",
            r#"| [Console]::Write([Environment]::CurrentDirectory + "`n")"#,
        ))
        .unwrap();
    host.app.execute(invocation).unwrap();
    host.app.project_root = root.join("not-the-captured-root");
    host.sync_pipe();
    finish(&mut host, &mut receiver).await;
    let directory = host.app.buffers[0].to_string();
    assert!(directory.ends_with('\n'));
    assert_eq!(
        std::path::Path::new(directory.trim_end_matches('\n'))
            .canonicalize()
            .unwrap(),
        root.path().canonicalize().unwrap()
    );
}

#[tokio::test]
async fn empty_buffer_empty_output_is_success_and_admission_limits_do_not_queue_work() {
    let (_root, mut host, mut receiver) = host("");
    invoke(
        &mut host,
        shell(
            "pipe cat",
            "pipe [Console]::Write([Console]::In.ReadToEnd())",
        ),
    );
    finish(&mut host, &mut receiver).await;
    assert_eq!(host.app.status, "Pipe completed");
    for command in ["pipe".to_owned(), format!("pipe {}", "x".repeat(16385))] {
        if let Ok(invocation) = host.app.parse_command(&command) {
            assert!(matches!(
                host.app.execute(invocation).unwrap(),
                crate::app::CommandOutcome::UserError(_)
            ));
        }
        assert!(host.app.pipe.request.is_none());
    }
    host.app.buffers[0].kind = crate::buffer::BufferKind::Help;
    assert!(matches!(
        host.app
            .execute(parse_colon_command("pipe cat").unwrap())
            .unwrap(),
        crate::app::CommandOutcome::UserError(_)
    ));
    assert!(host.app.pipe.request.is_none());
}

#[test]
fn selection_count_limit_admits_256_and_refuses_257_without_mutation() {
    let text = "a ".repeat(257);
    for count in [256, 257] {
        let (_root, mut host, mut receiver) = host(&text);
        host.app.panes.get_mut(&0).unwrap().selection =
            Selection::new((0..count).map(|i| Range::point(i * 2)).collect(), 0);
        let revision = host.app.buffers[0].revision();
        let outcome = host
            .app
            .execute(parse_colon_command("pipe cat").unwrap())
            .unwrap();
        if count == 256 {
            assert!(matches!(
                outcome,
                crate::app::CommandOutcome::AsynchronousRequest(_)
            ));
            let request = host.app.pipe.request.as_ref().unwrap();
            assert_eq!(request.inputs, vec!["a"; 256]);
            assert_eq!(request.spans.len(), 256);
        } else {
            assert!(
                matches!(outcome, crate::app::CommandOutcome::UserError(message) if message.contains("256 selections"))
            );
            assert!(host.app.pipe.request.is_none());
            assert!(host.app.pipe.cancellation.is_none());
            host.sync_pipe();
        }
        assert!(host.pipe_worker.is_none());
        assert!(receiver.try_recv().is_err());
        assert_eq!(host.app.buffers[0].revision(), revision);
        assert_eq!(host.app.buffers[0].to_string(), text);
    }
}

#[test]
fn input_byte_limit_admits_exactly_eight_mib_and_refuses_ascii_and_multibyte_overflow() {
    for (character, count, admitted) in [
        ("😀", crate::pipe::MAX_BYTES / 4, true),
        ("😀", crate::pipe::MAX_BYTES / 4 + 1, false),
        ("a", crate::pipe::MAX_BYTES + 1, false),
    ] {
        let text = character.repeat(count);
        let (_root, mut host, mut receiver) = host(&text);
        let revision = host.app.buffers[0].revision();
        let outcome = host
            .app
            .execute(parse_colon_command("pipe cat").unwrap())
            .unwrap();
        if admitted {
            assert!(matches!(
                outcome,
                crate::app::CommandOutcome::AsynchronousRequest(_)
            ));
            assert_eq!(
                host.app.pipe.request.as_ref().unwrap().inputs.as_slice(),
                std::slice::from_ref(&text)
            );
        } else {
            assert!(
                matches!(outcome, crate::app::CommandOutcome::UserError(message) if message.contains("8 MiB"))
            );
            assert!(host.app.pipe.request.is_none());
            assert!(host.app.pipe.cancellation.is_none());
            host.sync_pipe();
        }
        assert!(host.pipe_worker.is_none());
        assert!(receiver.try_recv().is_err());
        assert_eq!(host.app.buffers[0].revision(), revision);
        assert_eq!(host.app.buffers[0].to_string(), text);
    }
}
