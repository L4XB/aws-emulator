// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is read by the sibling that drives it
//! over the SAME assembled router, and over its own class of inputs in the crate that owns the
//! schedule.
//!
//! What it held: that an occurrence's call is made AS `Target.RoleArn` and is refused by the
//! TARGET's own service when that role's policies withhold it, and that the `ERROR_CODE` of
//! the dead-letter event `Target.DeadLetterConfig` names is the code the REFUSING SERVICE
//! answers that call with — never one generic code minted for every service — beside the
//! `SCHEDULE_ARN` and `TARGET_ARN` the event names.
//!
//! Where each half is read now:
//!
//! * in `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/dead_letter_delivery.rs`
//!   and that crate's `tests/all/function_target_dead_letter.rs`, which grade the same
//!   dead-letter event — its body, its `ERROR_CODE` and its `ERROR_MESSAGE` as the refusing
//!   service's own — over five target services (the sibling that drove this very router did so
//!   until the link budget moved those rows into the crate that owns the schedule);
//! * in `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/target_resource_policy_denial.rs`,
//!   for a call withheld by the destination's own resource-based policy, over an Amazon SNS
//!   topic and an Amazon SQS queue, asserting the code that destination's service answers an
//!   unauthorized call with and the sentence it carries;
//! * in that crate's `tests/all/universal_target_dead_letter.rs` and
//!   `tests/all/universal_sns_target_authorization.rs`, for the universal target's own kind —
//!   an ARN naming the operation rather than the resource — and in
//!   `tests/all/queue_target_dead_letter.rs` and `tests/all/dead_letter_delivery.rs` for the
//!   templated kind.
//!
//! Why it is empty rather than split out: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. Splitting that target would be the structural answer, and it is not reachable
//! from here (`core/router/Cargo.toml` and the target's root are not editable), so a second
//! driving of a rule its sibling and the owning crate already span is where the reach is bought
//! most cheaply. It asserts nothing, on purpose.
