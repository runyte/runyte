// SPDX-License-Identifier: MPL-2.0
//! Print the mode property schema used by the guide and embedded help.
fn main() {
    print!("{}", runyte::keymap::mode_schema::reference());
}
