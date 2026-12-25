// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    app::App,
    config::Config,
    external_open::ProgramCache,
    protocol::{WaitStatus, WaitToken},
    test_support::TestRuntimeRoot,
};

fn fixture(label: &str) -> (TestRuntimeRoot, WorkspaceHost) {
    let root = TestRuntimeRoot::new(label).unwrap();
    let mut app = App::new_in_project(Config::default(), None, root.path()).unwrap();
    app.note_loaded_config(&root.join("config.yaml"));
    app.programs = ProgramCache::load(Some(root.join("program-cache")));
    (root, WorkspaceHost::new(app))
}

#[test]
fn read_only_wait_responses_do_not_publish_editor_frames() {
    let token: WaitToken = serde_json::from_str("1").unwrap();
    let response = HostResponse::WaitState {
        token,
        status: WaitStatus::Pending {
            buffers: Vec::new(),
            remaining: Vec::new(),
        },
        interactive_attached: true,
    };

    assert!(!workspace_response_publishes_frame(&response));
}

#[test]
fn destination_inventory_is_identity_only_and_visits_require_current_host_and_interactive_role() {
    let (_root, mut host) = fixture("host-destinations");
    let current = host.active().buffer;
    let response = super::handle_workspace_request(
        &mut host,
        crate::protocol::ClientRequest::DestinationInventory,
        None,
        false,
    )
    .unwrap()
    .response;
    let HostResponse::DestinationInventory {
        incarnation,
        entries,
        truncated,
    } = response
    else {
        panic!("expected inventory")
    };
    assert!(!truncated);
    assert!(!entries.is_empty());
    let destination = entries[0].destination;
    let response = super::handle_workspace_request(
        &mut host,
        crate::protocol::ClientRequest::VisitDestination {
            incarnation: incarnation.clone(),
            destination,
        },
        None,
        false,
    )
    .unwrap()
    .response;
    assert!(matches!(response, HostResponse::Error { .. }));
    let response = super::handle_workspace_request(
        &mut host,
        crate::protocol::ClientRequest::VisitDestination {
            incarnation: "0".repeat(64),
            destination,
        },
        Some(ATTACHMENT),
        true,
    )
    .unwrap()
    .response;
    assert!(matches!(
        response,
        HostResponse::DestinationVisitResult { error: Some(_) }
    ));
    assert_eq!(host.active().buffer, current);
    let response = super::handle_workspace_request(
        &mut host,
        crate::protocol::ClientRequest::VisitDestination {
            incarnation: incarnation.clone(),
            destination: crate::protocol::OpenDestination::Buffer(u64::MAX),
        },
        Some(ATTACHMENT),
        true,
    )
    .unwrap()
    .response;
    assert!(matches!(
        response,
        HostResponse::DestinationVisitResult { error: Some(_) }
    ));
    let response = super::handle_workspace_request(
        &mut host,
        crate::protocol::ClientRequest::VisitDestination {
            incarnation,
            destination,
        },
        Some(ATTACHMENT),
        true,
    )
    .unwrap()
    .response;
    assert!(matches!(
        response,
        HostResponse::DestinationVisitResult { error: None }
    ));
}

const ATTACHMENT: crate::protocol::AttachmentHealth = crate::protocol::AttachmentHealth {
    id: 7,
    window: true,
    drawn: Some(false),
};

fn control(host: &mut WorkspaceHost, request: ClientRequest) -> WorkspaceReply {
    assert!(is_workspace_request(&request));
    handle_workspace_request(host, request, None, false).unwrap()
}

#[test]
fn health_is_read_only_and_lifecycle_requests_stay_with_the_host_loop() {
    let (_root, mut host) = fixture("host-health");
    assert!(!is_workspace_request(&ClientRequest::Shutdown));
    assert!(handle_workspace_request(&mut host, ClientRequest::Shutdown, None, false).is_none());
    let reply = control(&mut host, ClientRequest::Health);
    assert!(!reply.publish_frame);
    assert!(matches!(reply.response, HostResponse::Health {
        protocol: crate::protocol::VERSION,
        pid,
        interactive_attached: false,
        attachment: None,
        pending_wait_requests: 0,
        live_terminals: 0,
        ..
    } if pid == std::process::id()));
    let reply = handle_workspace_request(&mut host, ClientRequest::Health, Some(ATTACHMENT), false)
        .unwrap();
    assert!(matches!(
        reply.response,
        HostResponse::Health {
            interactive_attached: true,
            attachment: Some(attachment),
            ..
        } if *attachment == ATTACHMENT
    ));
}

#[test]
fn destination_labels_respect_the_byte_budget_without_splitting_utf8() {
    let limit = crate::protocol::MAX_DESTINATION_LABEL_BYTES;
    let prefix = "a".repeat(limit - 1);
    assert_eq!(bounded_destination_label(&format!("{prefix}😀")), prefix);
    let value = "é".repeat(limit);
    let bounded = bounded_destination_label(&value);
    assert_eq!(bounded.len(), limit);
    assert_eq!(bounded, "é".repeat(limit / 2));
    assert_eq!(bounded_destination_label("small 文"), "small 文");
}

#[test]
fn destination_inventory_bounds_large_working_sets_and_marks_truncation() {
    let (_root, mut host) = fixture("host-inventory-bound");
    for _ in 0..=crate::protocol::MAX_DESTINATIONS {
        let mut buffer = crate::buffer::Buffer::scratch();
        buffer.apply(&crate::text::Transaction::insert(0, "visible"));
        host.app_mut().buffers.push(buffer);
    }
    let reply = control(&mut host, ClientRequest::DestinationInventory);
    assert!(!reply.publish_frame);
    let HostResponse::DestinationInventory {
        entries, truncated, ..
    } = reply.response
    else {
        panic!("expected destination inventory");
    };
    assert!(truncated);
    assert_eq!(entries.len(), crate::protocol::MAX_DESTINATIONS);
    assert!(
        entries
            .iter()
            .all(|entry| entry.label.len() <= crate::protocol::MAX_DESTINATION_LABEL_BYTES)
    );
}

#[test]
fn revision_checked_mutations_publish_frames_but_stale_or_unauthorized_requests_do_not() {
    let (root, mut host) = fixture("host-revisions");
    let path = root.join("document.txt");
    std::fs::write(&path, "before").unwrap();
    let opened = control(
        &mut host,
        ClientRequest::OpenBuffers {
            paths: vec![crate::protocol::encode_path(&path)],
            activate: true,
        },
    );
    assert!(opened.publish_frame);
    let HostResponse::Opened { buffers } = opened.response else {
        panic!("expected opened buffer");
    };
    let buffer = buffers[0];
    let expected = host
        .read_buffer(buffer.into())
        .unwrap()
        .metadata
        .revision
        .into();
    let request = ClientRequest::ApplyTransaction {
        buffer,
        expected,
        changes: vec![TransportChange {
            from: 0,
            to: 6,
            text: "after".into(),
        }],
    };
    let applied = control(&mut host, request.clone());
    assert!(applied.publish_frame);
    assert!(matches!(
        applied.response,
        HostResponse::TransactionApplied { .. }
    ));
    let stale = control(&mut host, request);
    assert!(!stale.publish_frame);
    assert!(matches!(stale.response, HostResponse::StaleRevision { .. }));
    let refused = control(
        &mut host,
        ClientRequest::Invoke {
            command: crate::protocol::CommandRequest::at(
                "select-all",
                serde_json::from_str("1").unwrap(),
                buffer,
                expected,
            ),
        },
    );
    assert!(!refused.publish_frame);
    assert!(
        matches!(refused.response, HostResponse::Error { message } if message == "semantic commands require the attached interactive client")
    );
    assert_eq!(host.read_buffer(buffer.into()).unwrap().text, "after");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "before");
}

#[test]
fn wait_creation_and_completion_preserve_frame_and_attachment_contracts() {
    let (root, mut host) = fixture("host-wait");
    let path = root.join("wait.txt");
    std::fs::write(&path, "clean").unwrap();
    let created = control(
        &mut host,
        ClientRequest::CreateWait {
            paths: vec![crate::protocol::encode_path(&path)],
        },
    );
    assert!(created.publish_frame);
    let HostResponse::WaitCreated {
        token,
        buffers,
        interactive_attached,
    } = created.response
    else {
        panic!("expected wait token");
    };
    assert!(!interactive_attached);
    assert_eq!(buffers.len(), 1);
    let pending = control(&mut host, ClientRequest::WaitStatus { token });
    assert!(!pending.publish_frame);
    assert!(matches!(
        pending.response,
        HostResponse::WaitState {
            status: WaitStatus::Pending { .. },
            ..
        }
    ));
    let completed = control(
        &mut host,
        ClientRequest::CompleteWaitBuffer {
            token,
            buffer: buffers[0],
        },
    );
    assert!(!completed.publish_frame);
    assert!(matches!(
        completed.response,
        HostResponse::WaitState {
            status: WaitStatus::Completed,
            ..
        }
    ));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "clean");
}

#[cfg(windows)]
#[test]
fn malformed_native_paths_return_request_errors_without_partial_buffer_or_wait_changes() {
    let (root, mut host) = fixture("host-bad-path");
    let path = root.join("valid.txt");
    std::fs::write(&path, "valid").unwrap();
    let paths = vec![crate::protocol::encode_path(&path), vec![0x41]];
    let before = host.open_buffer_count();
    for request in [
        ClientRequest::OpenBuffers {
            paths: paths.clone(),
            activate: true,
        },
        ClientRequest::CreateWait { paths },
    ] {
        let reply = control(&mut host, request);
        assert!(matches!(reply.response, HostResponse::Error { .. }));
        assert!(!reply.publish_frame);
        assert_eq!(host.open_buffer_count(), before);
        assert_eq!(host.protected_state().pending_wait_requests, 0);
    }
    assert!(matches!(
        control(&mut host, ClientRequest::Health).response,
        HostResponse::Health { .. }
    ));
}

fn open(host: &mut WorkspaceHost, path: &std::path::Path) {
    let command = crate::command::parse_colon_command(&format!("open {}", path.display())).unwrap();
    host.app_mut().execute(command).unwrap();
}

/// A window's reports of its media panes are applied for an attachment that
/// shows media and are dropped, without an error, for one that does not.
#[test]
fn media_requests_are_heard_only_from_an_attachment_that_shows_media() {
    let (root, mut host) = fixture("host-media-requests");
    let paper = root.join("paper.pdf");
    std::fs::write(&paper, b"%PDF fixture").unwrap();
    let path = || encode_path(&paper);
    let pages = |host: &WorkspaceHost| host.app().active_buffer().text().len_lines();

    host.app_mut().set_native_media(true);
    open(&mut host, &paper);
    let pane = host.app().active_pane;
    let counted = ClientRequest::MediaPages {
        path: path(),
        pages: 4,
    };
    let turned = ClientRequest::MediaNavigate {
        pane,
        path: path(),
        delta: 2,
    };
    assert!(handle_media_request(&mut host, counted).unwrap());
    assert_eq!(pages(&host), 4);
    assert!(handle_media_request(&mut host, turned.clone()).unwrap());
    assert_eq!(host.app().cursor_position().row, 2);
    // A viewport report changes what a key will do, not what is drawn.
    let viewed = ClientRequest::MediaView {
        pane,
        path: path(),
        page: 3,
        revision: 0,
        zoom: 2.,
        actual_zoom: None,
        selected: false,
    };
    assert!(!handle_media_request(&mut host, viewed.clone()).unwrap());
    // Requests of any other kind are not this function's to answer.
    assert!(!handle_media_request(&mut host, ClientRequest::Health).unwrap());

    host.app_mut().set_native_media(false);
    for request in [
        ClientRequest::MediaPages {
            path: path(),
            pages: 9,
        },
        turned,
        viewed,
    ] {
        assert!(!handle_media_request(&mut host, request).unwrap());
    }
    assert_eq!(pages(&host), 4);
    assert_eq!(host.app().cursor_position().row, 2);
}

/// A path that cannot be decoded is the request's own error. It changes
/// nothing, and a console that sends one is not even examined.
#[cfg(windows)]
#[test]
fn a_malformed_media_path_is_an_error_only_where_media_is_shown() {
    let (root, mut host) = fixture("host-media-bad-path");
    let paper = root.join("paper.pdf");
    std::fs::write(&paper, b"%PDF fixture").unwrap();
    host.app_mut().set_native_media(true);
    open(&mut host, &paper);
    let before = host.app().active_buffer().text().len_lines();
    let malformed = || ClientRequest::MediaPages {
        path: vec![0x41],
        pages: 9,
    };
    assert!(handle_media_request(&mut host, malformed()).is_err());
    assert_eq!(host.app().active_buffer().text().len_lines(), before);
    host.app_mut().set_native_media(false);
    assert!(!handle_media_request(&mut host, malformed()).unwrap());
}

#[test]
fn a_dismissed_preview_redraws_only_when_it_is_the_one_shown() {
    let (root, mut host) = fixture("host-preview-dismissal");
    let notes = root.join("notes.md");
    std::fs::write(&notes, "# Notes\n").unwrap();
    host.app_mut().set_native_media(true);
    open(&mut host, &notes);
    let command = crate::command::parse_colon_command("preview").unwrap();
    host.app_mut().execute(command).unwrap();
    let pane = host.app().active_pane;
    let generation = host.app().document_previews[&pane].generation;
    let dismiss = |generation| ClientRequest::DismissDocumentPreview { pane, generation };
    assert!(!handle_media_request(&mut host, dismiss(generation + 1)).unwrap());
    assert!(host.app().document_previews.contains_key(&pane));
    assert!(handle_media_request(&mut host, dismiss(generation)).unwrap());
    assert!(host.app().document_previews.is_empty());
}

/// What a key asks of the window leaves with the frame that follows it, once.
#[test]
fn media_actions_drain_the_editor_requests_for_the_frame_that_follows() {
    let (root, mut host) = fixture("host-media-actions");
    let photo = root.join("photo.png");
    std::fs::write(&photo, b"\x89PNG fixture").unwrap();
    host.app_mut().set_native_media(true);
    open(&mut host, &photo);
    let pane = host.app().active_pane;
    host.execute_frontend_input(
        crate::input::InputEvent::Key(crate::input::KeyStroke::char('+')),
        false,
    )
    .unwrap();
    let frame = FrameId::from_raw(41);
    let actions = media_actions(&mut host, frame);
    let [
        HostResponse::MediaAction {
            frame: named,
            pane: asked,
            path,
            action,
            ..
        },
    ] = actions.as_slice()
    else {
        panic!("expected one view request, got {actions:?}")
    };
    assert_eq!((*named, *asked), (frame, pane));
    assert_eq!(decode_path(path.clone()).unwrap(), photo);
    assert_eq!(
        crate::media::ViewAction::from(*action),
        crate::media::ViewAction::ZoomIn
    );
    assert!(media_actions(&mut host, frame).is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_native_path_bytes_still_open_non_utf8_filenames() {
    use std::os::unix::ffi::OsStringExt;
    assert_native_path_opens(&std::ffi::OsString::from_vec(b"native-\xff.txt".to_vec()));
}

#[test]
fn native_path_bytes_open_unicode_filenames() {
    assert_native_path_opens(std::ffi::OsStr::new("native-\u{00e9}-\u{1f600}.txt"));
}

fn assert_native_path_opens(name: &std::ffi::OsStr) {
    let (root, mut host) = fixture("host-unix-path");
    let path = root.join(name);
    std::fs::write(&path, "raw path").unwrap();
    let reply = control(
        &mut host,
        ClientRequest::OpenBuffers {
            paths: vec![crate::protocol::encode_path(&path)],
            activate: true,
        },
    );
    assert!(reply.publish_frame);
    let HostResponse::Opened { buffers } = reply.response else {
        panic!("expected opened native path");
    };
    assert_eq!(
        host.read_buffer(buffers[0].into()).unwrap().text,
        "raw path"
    );
}
