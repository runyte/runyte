// SPDX-License-Identifier: MPL-2.0
//! Print the descriptor-generated block of `docs/user-guide/actions-reference.md`.
fn main() {
    print!("{}", runyte::command::discovery::guide_reference());
}
