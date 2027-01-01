// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crate now pins.
//!
//! What it held: WHEN `PutSubscriptionFilter` sends a client to the STREAM rather than to the
//! grant — the destination's own status being read first, so a destination whose owning service
//! reports it in any status other than the one it takes records in is refused with this service's
//! fixed stream-state sentence whatever the delivery role is allowed, while a destination that CAN
//! take the record under a role a document in force withheld the write from carries the
//! authorization failure of that write, and a destination the owning service holds nothing under
//! carries that service's own sentence for the resource. Every row of it is read by the CloudWatch
//! Logs crate's own target, which assembles the same services on one engine
//! (`tests/all/subscription_fan_out.rs`'s `Emulator::with_iam`: CloudWatch Logs beside Kinesis, IAM
//! and CloudWatch), so the premise this file was written under — that only a multi-service router
//! can ask IAM and the destination — no longer holds:
//!
//! * `tests/all/subscription_filter_refusal_condition.rs` reads the status dimension in
//!   `the_destination_s_own_status_decides_whatever_the_role_is_allowed` (a destination still being
//!   created and one whose shard count is still being changed, each under a role allowed the write,
//!   against the ready destination that is configured), and the split between the two sentences
//!   across the log group spellings a put may carry;
//! * `tests/all/subscription_filter_delivery_test_sentence.rs` reads that same split in
//!   `each_undeliverable_test_record_earns_the_sentence_of_its_own_condition`, and grades which
//!   documents withhold the write;
//! * `tests/all/subscription_filter_missing_stream_refusal.rs` reads the destination the owning
//!   service holds nothing under — never created, and created and then deleted — with that
//!   service's own sentence named in the refusal.
//!
//! So the RULE stays asserted. It is retired rather than kept because this crate's one
//! integration-test target links every service crate of the workspace, and its compiled code has to
//! stay inside the link budget the merge gate enforces for the x86-64 release: the binary was over
//! that budget, and a driving of a rule the owning crate already pins is what gives way first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
