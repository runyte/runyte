// SPDX-License-Identifier: MPL-2.0
//! What a table can have, shared by the guide and embedded help: its keys
//! under `bind`, and the properties that decide how it behaves as a mode.

pub struct Property {
    pub name: &'static str,
    pub values: &'static str,
    pub default: &'static str,
    pub meaning: &'static str,
}

pub const PROPERTIES: &[Property] = &[
    Property {
        name: "bind",
        values: "Keys, each with what it runs or a menu title; null removes a key or a title",
        default: "none",
        meaning: "The table's own keys. They come before the keys of the tables it borrows from and inherits. `{ menu: TITLE }` on a prefix gives the menu its title, which follows the rules of `display-name`.",
    },
    Property {
        name: "inherits",
        values: "A table name, or null",
        default: "none",
        meaning: "Parent table searched after this table's own keys.",
    },
    Property {
        name: "use-bindings",
        values: "Up to 64 table names; null or [] imports none",
        default: "none",
        meaning: "Tables whose own keys are searched in order after this table's keys and before its parent. Does not import properties, parents or further imports.",
    },
    Property {
        name: "unbound-keys",
        values: "pass-to-buffer, overwrite, report; null resets to the default",
        default: "report",
        meaning: "Behavior after the whole binding chain has no match. This property is not inherited.",
    },
    Property {
        name: "motions",
        values: "move, select, extend; null inherits",
        default: "inherited value, or move",
        meaning: "Move carets, select crossed spans for supported motions, or extend every motion. A step’s extend flag overrides this property.",
    },
    Property {
        name: "selection-extent",
        values: "characterwise, linewise, block; null inherits",
        default: "inherited value, or characterwise",
        meaning: "Linewise modes operate on whole rows while retaining reversible motion endpoints. Block modes select a rectangle of display columns, one range per row; motions move its active corner. Block applies only over text. Independent of motions and per-step extend.",
    },
    Property {
        name: "include-empty-row-break",
        values: "true, false; null inherits",
        default: "inherited value, or false",
        meaning: "Cutting, changing, yanking or replacing a characterwise selection that ends on an empty row takes that row's line break, except the last row's.",
    },
    Property {
        name: "stop-at-final-line-break",
        values: "true, false; null inherits",
        default: "inherited value, or false",
        meaning: "Motions, whole-row deletions, undo, jumps and clicks keep carets on the text's rows, off the empty row shown after a final line break. A caret already there stays.",
    },
    Property {
        name: "leave-on-failure",
        values: "true, false; null inherits",
        default: "inherited value, or false",
        meaning: "Return from a submode after failed, no-op, unbound or cancelled input, without running its hook.",
    },
    Property {
        name: "insert-exit-previous",
        values: "true, false; null inherits",
        default: "inherited value, or false",
        meaning: "When fitting a pass-to-buffer mode's carets for Normal, move back one whole grapheme on the same row.",
    },
    Property {
        name: "collapse-on-prompt-cancel",
        values: "true, false; null inherits",
        default: "inherited value, or false",
        meaning: "Cancelling a prompt opened in this mode leaves one caret at the start of the selection: at the start of its first row in a linewise mode, unless the caret is above the anchor, and at its top-left corner in a block mode. Accepting the prompt keeps the selection.",
    },
    Property {
        name: "escape-runs-after-count",
        values: "true, false; null inherits",
        default: "inherited value, or false",
        meaning: "Escape after a count runs its binding. Otherwise the first Escape only drops the count.",
    },
    Property {
        name: "after-each",
        values: "A program; null disables inheritance",
        default: "inherited value, or none",
        meaning: "Runs once after each successful complete binding started and ended in this mode, sharing its prefixes and undo group. Hook steps never trigger hooks.",
    },
    Property {
        name: "display-name",
        values: "1–64 UTF-8 bytes with a visible character and no control or invisible format characters; null resets to the table name",
        default: "the table name",
        meaning: "Label shown in the status line. This property is not inherited.",
    },
];

pub fn reference() -> String {
    let mut output =
        String::from("| Property | Values | Default | Meaning |\n| --- | --- | --- | --- |\n");
    for property in PROPERTIES {
        output.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            property.name, property.values, property.default, property.meaning
        ));
    }
    output
}

#[cfg(test)]
mod tests {
    #[test]
    fn guide_contains_the_generated_mode_schema() {
        let guide =
            include_str!("../../docs/user-guide/key-binding-reference.md").replace("\r\n", "\n");
        let table = guide
            .split_once("<!-- mode-schema:start -->\n")
            .unwrap()
            .1
            .split_once("<!-- mode-schema:end -->")
            .unwrap()
            .0;
        assert_eq!(table, super::reference());
    }
}
