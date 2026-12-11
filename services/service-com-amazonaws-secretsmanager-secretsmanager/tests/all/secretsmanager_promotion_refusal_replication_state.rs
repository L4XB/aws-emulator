// SPDX-License-Identifier: CC0-1.0

//! Moved: this suite now lives in the crate that owns the service it drives, at
//! `services/service-com-amazonaws-secretsmanager-secretsmanager/tests/all/promotion_refusal_replication_state.rs`.
//!
//! It mounted ONE service, so it never needed the target that links every service crate.
//! Its only reason for living here was that the owning crate rooted its integration tests
//! at a hand-declared `tests/all.rs`; that crate is now rooted at
//! `tests/all/main.rs`, whose `automod` picks a new suite up with nothing to declare, so
//! the suite moved there unchanged and this target no longer compiles a second copy of it.
