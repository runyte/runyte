// SPDX-License-Identifier: MPL-2.0
use super::*;
use runyte::{
    media::{ViewAction, ViewState},
    protocol::FrameId,
};

fn pending(pane: usize, revision: u64) -> Pending {
    Pending {
        attachment: 1,
        frame: FrameId::from_raw(1).into(),
        request: ViewRequest {
            pane,
            path: "pages.pdf".into(),
            page: 1,
            action: ViewAction::ZoomIn,
            revision,
        },
    }
}

fn report(pane: usize, revision: u64, zoom: f32) -> ViewReport {
    ViewReport {
        pane,
        path: "pages.pdf".into(),
        page: 1,
        revision,
        state: ViewState {
            zoom,
            ..Default::default()
        },
    }
}

#[test]
fn a_view_is_current_only_once_its_own_requests_are_applied() {
    let path = Path::new("pages.pdf");
    let mut requests = Requests::default();
    assert_eq!(requests.applied(1, path), 0);
    requests.push(pending(1, 5));
    requests.push(pending(2, 6));
    assert_eq!(requests.applied(1, path), 4);
    assert_eq!(requests.applied(2, path), 5);
    assert_eq!(
        requests.applied(3, path),
        6,
        "nothing pending for this pane"
    );
    assert_eq!(requests.applied(1, Path::new("other.pdf")), 6);
    requests.pending.clear();
    assert_eq!(requests.applied(1, path), 6);
    requests.push(pending(1, 0));
    assert_eq!(requests.applied(1, path), 0, "no revision precedes zero");
    requests.clear();
    assert_eq!(requests.applied(1, path), 0, "a new attachment starts over");
}

#[test]
fn requests_waiting_for_a_page_stay_ahead_of_newer_ones() {
    let mut requests = Requests::default();
    requests.push(pending(1, 3));
    requests.defer(vec![pending(1, 1), pending(1, 2)]);
    assert_eq!(
        requests
            .pending
            .iter()
            .map(|pending| pending.request.revision)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
}

/// A request the queue had no room for will never be applied, so waiting for
/// it would reject every later report.
#[test]
fn a_refused_request_does_not_hold_back_reports() {
    let mut requests = Requests::default();
    for revision in 1..=MAX_QUEUED as u64 + 1 {
        requests.push(pending(1, revision));
    }
    assert_eq!(requests.pending.len(), MAX_QUEUED);
    requests.pending.clear();
    assert_eq!(
        requests.applied(1, Path::new("pages.pdf")),
        MAX_QUEUED as u64 + 1
    );
}

#[test]
fn views_are_reported_when_they_change_return_or_attach_again() {
    let mut reported = Reported::default();
    let first = vec![report(1, 0, 1.), report(2, 0, 1.)];
    assert_eq!(reported.update(1, first.clone()), first);
    assert!(reported.update(1, first.clone()).is_empty());
    // A request that changed nothing still has to be acknowledged.
    for changed in [report(2, 0, 2.), report(2, 1, 2.)] {
        assert_eq!(
            reported.update(1, vec![report(1, 0, 1.), changed.clone()]),
            [changed]
        );
    }
    assert!(reported.update(1, vec![report(1, 0, 1.)]).is_empty());
    assert_eq!(
        reported.update(1, vec![report(1, 0, 1.), report(2, 1, 2.)]),
        [report(2, 1, 2.)],
        "the editor may have forgotten a pane that left the screen"
    );
    assert_eq!(reported.update(2, first.clone()), first);
}

#[test]
fn an_uncollected_report_is_replaced_by_a_newer_one() {
    let mut queue = Vec::new();
    for report in [report(1, 0, 1.), report(2, 0, 1.), report(1, 0, 2.)] {
        queue_report(&mut queue, 1, report);
    }
    assert_eq!(queue, [(1, report(2, 0, 1.)), (1, report(1, 0, 2.))]);
}
