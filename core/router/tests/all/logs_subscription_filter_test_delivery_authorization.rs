// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of rules the OWNING crate now pins.
//!
//! What it held: that `PutSubscriptionFilter` performs the test delivery it validates a stream
//! destination with UNDER the role the configuration names, so the filter is stored only where that
//! write is authorized — by the permissions in force on the governing role and by the policy the
//! destination resource carries — and that the refusal of a configuration nothing allows that write
//! to names the delivery it could not make to that kind of stream and the authorization failure of
//! the write; plus the second half, that the identical put is served once the role is granted the
//! write. Every dimension of it is read by the CloudWatch Logs crate's own target, which assembles
//! the same services on one engine (`tests/all/subscription_fan_out.rs`'s `Emulator::with_iam`:
//! CloudWatch Logs beside Kinesis, IAM and CloudWatch), so the premise this file was written under
//! — that only a multi-service router can ask IAM and the destination — no longer holds:
//!
//! * the VENDOR the destination names, which decides both the action its own service authorizes the
//!   record write under and the kind the refusal names, by
//!   `tests/all/subscription_filter_refusal_condition.rs`'s
//!   `the_refusal_names_the_write_action_and_the_kind_the_vendor_owns` (a Kinesis data stream and a
//!   Firehose delivery stream, each refused ungranted and served granted), beside that crate's own
//!   unit test of the composed sentence in `src/state/subscription_delivery.rs`;
//! * WHICH document carries the grant and what its `Action` and `Resource` cover — an inline
//!   document, a managed policy attached to the role, the destination stream's own resource policy,
//!   the exact action, every action of that service on every resource, the batch sibling of the
//!   write, an action of another service, another stream's ARN, and an explicit deny standing
//!   beside a grant — by that same suite's grant table and by
//!   `tests/all/subscription_filter_delivery_test_sentence.rs`'s own table;
//! * WHOSE role governs the write by
//!   `a_logical_destination_s_own_role_is_the_one_the_probe_writes_under`, which creates the
//!   logical destination under a configuring grant, withdraws it, and reads the refusal naming that
//!   destination's own role and the physical target;
//! * the role nothing can be learned about by `tests/all/subscription_delivery_authorization.rs`
//!   (no IAM to ask, so nothing is withheld) and `tests/all/delivery_role_trust_spellings.rs` (a
//!   role IAM holds nothing under, which has no trust document to read);
//! * the move from refused to served by
//!   `attaching_and_detaching_a_document_that_grants_nothing_leaves_the_refusal_where_it_was` and
//!   `one_role_s_permissions_decide_whether_the_same_put_is_refused_at_all`.
//!
//! So the RULE stays asserted. It is retired rather than kept because this crate's one
//! integration-test target links every service crate of the workspace, and its compiled code has to
//! stay inside the link budget the merge gate enforces for the x86-64 release: the binary was over
//! that budget, and a driving of a rule the owning crate already pins is what gives way first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
