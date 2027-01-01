// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crate now pins.
//!
//! What it held: that what moves a refused `PutSubscriptionFilter` to a served one is the GRANT and
//! nothing else about the documents in force — one unchanged configuration, against a destination
//! that takes records throughout, earning the same refusal (the delivery it could not make, closed
//! by the authorization failure of that write) while its delivery role holds no document at all,
//! while a customer-managed document granting another action of the destination's own service is
//! attached to it, and after that document is detached again, and served by the one change that
//! covers the write. That rule is read, step for step, by the CloudWatch Logs crate's own
//! `tests/all/subscription_filter_refusal_condition.rs`
//! (`attaching_and_detaching_a_document_that_grants_nothing_leaves_the_refusal_where_it_was`),
//! whose target assembles the same services on one engine
//! (`tests/all/subscription_fan_out.rs`'s `Emulator::with_iam`: CloudWatch Logs beside Kinesis, IAM
//! and CloudWatch), so the premise this file was written under — that only a multi-service router
//! can ask IAM and the destination — no longer holds. WHICH document earns which refusal is graded
//! by that same suite's grant table and by
//! `tests/all/subscription_filter_delivery_test_sentence.rs`.
//!
//! So the RULE stays asserted. It is retired rather than kept because this crate's one
//! integration-test target links every service crate of the workspace, and its compiled code has to
//! stay inside the link budget the merge gate enforces for the x86-64 release: the binary was over
//! that budget, and a driving of a rule the owning crate already pins is what gives way first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
