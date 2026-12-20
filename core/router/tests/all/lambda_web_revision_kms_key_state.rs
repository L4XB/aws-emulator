// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read the rule that a create taking a customer managed KMS key resolves that key in the
//! key service before it accepts the request, and refuses the request — with the sentence the
//! key service states about the key — while the key is in a state that admits no
//! cryptographic use. Lambda Web, the key service and the object store all have to answer for
//! that rule, and the OWNING crate mounts all three on one engine in its own harness
//! (`Emulator::with_object_store_and_key_service`), so the whole rule is now read there, over
//! the same key states, in
//! `services/service-com-amazonaws-lambdaweb-lambdaweb/tests/all/revision_kms_key_state.rs`.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite the owning crate
//! can drive end to end is compiled code this target does not need. It asserts nothing, on
//! purpose.
