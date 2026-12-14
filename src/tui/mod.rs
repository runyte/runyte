// SPDX-License-Identifier: MPL-2.0

//! Terminal-frontend adapters.

pub(crate) mod frame_backend;
pub mod input;

#[cfg(windows)]
pub mod windows_input;
