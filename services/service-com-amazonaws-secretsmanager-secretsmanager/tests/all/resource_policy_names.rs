// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays under
//! `tests/all/` only because this fixer's tool set can write a file but not remove one,
//! and an empty module compiles to nothing.
//!
//! The suite it carried — the name of the resource-based policy a secret carries, which
//! name every policy call addresses, and what `ListResourcePolicies` reports — reached
//! this crate twice: once under this name and once, from mainline, under
//! `secret_resource_policy_names.rs` beside it. That sibling is the one copy kept, so the
//! rule is pinned once; the next change to touch this directory should delete this file.
