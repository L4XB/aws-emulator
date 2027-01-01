// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of rules the OWNING crate now pins.
//!
//! What it held: what a `PutSubscriptionFilter` refusal SAYS when the test delivery it validates a
//! stream destination with could not be made — the authorization failure of the write (the session
//! the delivery role was acted as, the action the destination's own service authorizes that write
//! under, the destination resource and which of IAM's rules withheld it) for a write a document in
//! force withheld, and this service's own fixed stream-state sentence where no write was attempted
//! at all because the role could not be assumed — with a served row delivering its record. Every
//! row of it is read, over a table at least as wide, by the CloudWatch Logs crate's own target,
//! which assembles the same services on one engine
//! (`tests/all/subscription_fan_out.rs`'s `Emulator::with_iam`: CloudWatch Logs beside Kinesis, IAM
//! and CloudWatch), so the premise this file was written under — that only a multi-service router
//! can ask IAM and the destination — no longer holds:
//!
//! * `tests/all/subscription_filter_delivery_test_sentence.rs` grades which configurations the
//!   write is allowed for and WHICH sentence each refusal carries, over the role's policy set (no
//!   document at all, inline documents, a managed policy attached, an explicit deny) crossed with
//!   what the destination's own policy states, and — in
//!   `each_undeliverable_test_record_earns_the_sentence_of_its_own_condition` — that the
//!   stream-state sentence belongs to the destination's own condition and the authorization failure
//!   to the withheld write;
//! * `tests/all/subscription_filter_refusal_condition.rs` reads both of those classes again across
//!   the log group spellings a put may carry, and grades WHAT a document has to cover for the write
//!   — the write on another equally usable stream, the batch sibling of the write, a managed policy
//!   covering another service, a statement denying the write beside one allowing it, the write
//!   itself, and every action of the destination's service on every resource;
//! * `tests/all/delivery_role_trust_spellings.rs` reads the role this service cannot assume at all,
//!   which is the row that earns the stream-state sentence with no session to name;
//! * `tests/all/subscription_destination_health_check.rs` and
//!   `tests/all/subscription_delivery_authorization.rs` read the served row's record reaching the
//!   destination stream.
//!
//! So the RULE stays asserted. It is retired rather than kept because this crate's one
//! integration-test target links every service crate of the workspace, and its compiled code has to
//! stay inside the link budget the merge gate enforces for the x86-64 release: the binary was over
//! that budget, and a driving of a rule the owning crate already pins is what gives way first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
