// SPDX-License-Identifier: MPL-2.0
use super::{Action, Owner};

pub(super) fn actions(owner: Owner) -> &'static [Action] {
    use Action::*;
    if owner == Owner::Finder {
        &[
            Accept,
            Cancel,
            Next,
            Previous,
            PageUp,
            PageDown,
            First,
            Last,
            MoveLeft,
            MoveRight,
            MoveStart,
            MoveEnd,
            Backspace,
            DeleteBackward,
            Delete,
            DeleteWordBackward,
            DeleteToEnd,
            SplitVertical,
            SplitHorizontal,
            TogglePreview,
            ToggleMode,
        ]
    } else {
        &[
            Accept,
            Cancel,
            Next,
            Previous,
            PageUp,
            PageDown,
            First,
            Last,
            MoveLeft,
            MoveRight,
            MoveStart,
            MoveEnd,
            Backspace,
            DeleteBackward,
            Delete,
            DeleteWordBackward,
            DeleteToEnd,
            SplitVertical,
            SplitHorizontal,
            TogglePreview,
        ]
    }
}
