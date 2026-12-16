// SPDX-License-Identifier: MPL-2.0
use super::{Action, Owner};

pub(super) fn actions(owner: Owner) -> &'static [Action] {
    use Action::*;
    if owner == Owner::FilesystemConfirmation {
        &[
            Accept,
            AcceptPermanent,
            Cancel,
            Next,
            Previous,
            PageUp,
            PageDown,
            First,
            Last,
        ]
    } else if owner == Owner::TreeDestination {
        &[Accept, Cancel, Backspace]
    } else if owner == Owner::TreeDelete {
        &[Yes, No, Cancel]
    } else if owner == Owner::TextConfirmation {
        &[
            Accept, Cancel, Backspace, Delete, MoveLeft, MoveRight, MoveStart, MoveEnd,
        ]
    } else {
        &[Accept, Cancel]
    }
}
