// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove ONE transformer job on the assembled emulator and read the announcement its
//! outcome made off the Amazon SQS target of an EventBridge rule. The rule it pinned — every
//! outcome a transformer job reaches is published once onto the account's default event bus
//! under the `source` that service owns, and the rule matching it delivers the announcement to
//! its target — is asserted over its whole class (one document; one per transaction set for a
//! transformer that splits by transaction set; a failure instead of a completion; each
//! acknowledgment option) by the owning service crate, which mounts the same four services on
//! one engine:
//! `services/service-com-amazonaws-b2bi-b2bi/src/ops/start_transformer_job/job_events.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
