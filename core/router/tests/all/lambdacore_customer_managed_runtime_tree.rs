// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the management-event rule, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a
//! file it cannot declare.
//!
//! It read a Lambda Core customer-managed RUNTIME call back out of CloudTrail event history:
//! that every control-plane call an account's APIs serve is a management event of that
//! account, captured whether or not a trail exists, under the `eventSource` the model
//! declares and the `eventName` the serving service publishes, with `readOnly` taken from the
//! operation's own `@readonly` semantics.
//!
//! That is ONE rule, and it is read without this target. The cross-service half — Lambda Core's
//! records made in the one shared management-event log and read back through
//! `cloudtrail:LookupEvents` over the assembled router, under the same `lambda.amazonaws.com`
//! event source, with every page of each lookup read to exhaustion — is
//! [`crate::cloudtrail_lambda_management_events`], which drives that source over three of the
//! API versions Lambda binds (the sibling that drove it for Lambda Core itself is a husk beside
//! this one, for the same link-budget reason). The one axis this file added — that the RUNTIME
//! family's operations carry the recorded class their own semantics give them — is read by
//! the owning crate's own target, where it costs that crate's test binary instead of this
//! one: `services/service-com-amazonaws-lambdacore-lambdacoreapiservice/src/service/management_events.rs`
//! settles the class of every modelled operation of both resource families (its
//! `a_readonly_operation_is_recorded_as_a_read_and_every_other_as_a_write` table names each
//! runtime, version and alias operation), and that crate's `src/service.rs` fails when a
//! modelled operation carries no class at all, so an operation added later cannot be served
//! unrecorded. The runtime tree's own behaviour is that crate's suites'
//! (`tests/all/state_roundtrip/runtime_tree.rs`, `tests/all/runtime_refusal_wording.rs`).
//!
//! Why it is empty: this crate's one integration-test target links every service crate and
//! every router suite, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose rule is already spanned, in this target and in the owning crate's,
//! is where that reach is bought most cheaply. It asserts nothing, on purpose; the next
//! change that can delete a path should remove the file.
