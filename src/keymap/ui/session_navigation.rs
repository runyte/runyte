// SPDX-License-Identifier: MPL-2.0
use super::{Action, Owner};

pub(super) fn actions(owner: Owner) -> &'static [Action] {
    use Action::*;
    if owner == Owner::SessionDirectory {
        &[
            Next,
            Previous,
            PageUp,
            PageDown,
            First,
            Last,
            Accept,
            EnterDirectory,
            Cancel,
            Backspace,
        ]
    } else {
        &[
            Next, Previous, PageUp, PageDown, First, Last, Accept, Cancel, Backspace,
        ]
    }
}
