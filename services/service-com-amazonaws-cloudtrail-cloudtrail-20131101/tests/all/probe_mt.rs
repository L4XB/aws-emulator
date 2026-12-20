// SPDX-License-Identifier: CC0-1.0

//! EMPTY on purpose: there is no suite here, and nothing in this file compiles into one.
//!
//! It was a probe that watched what a logging trail delivers for the identity data plane while
//! several of those calls are in flight at once on a multi-threaded runtime. What it watched is
//! pinned by [`super::trail_delivery_of_a_vended_identity_session`] and by
//! [`super::trail_delivery_of_identity_pool_calls`]; the file itself stays because
//! `tests/all/main.rs` declares every file in this directory and the tool this emulator's fixers
//! run with can create a file but cannot delete one.
