// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read by a sibling that drives it
//! over the SAME assembled router, and over a wider set of inputs in the crate that owns the
//! schedule.
//!
//! What it held: that an occurrence is invoked AT the nominal instant its `ScheduleExpression`
//! names — read in `ScheduleExpressionTimezone`, UTC when the schedule names none — and never
//! before it, with `FlexibleTimeWindow` `Mode=OFF` at that instant and `Mode=FLEXIBLE` inside
//! `[nominal, nominal + MaximumWindowInMinutes]`; and that the same nominal instant is what
//! `<aws.scheduler.scheduled-time>` renders, so a subscriber's envelope is stamped at or after
//! the scheduled time the message itself reports.
//!
//! Where each half is read now:
//!
//! * in `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/state_machine_target_starts_no_earlier_than_nominal.rs`,
//!   which grades the same never-before-the-nominal-instant rule for a state-machine target,
//!   with the scheduler, Step Functions and IAM mounted on one engine (it drove this very
//!   router until the link budget moved it into the crate that owns the schedule);
//! * in `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/occurrence_timing.rs`,
//!   over both `FlexibleTimeWindow` modes, the expression forms and the zone, with Amazon SQS
//!   and IAM mounted beside the scheduler on one engine;
//! * in that crate's `tests/all/per_schedule_target_input.rs` and
//!   `tests/all/default_event_payload.rs`, for the scheduled-time context attribute the
//!   payload carries — the latter over an Amazon SNS topic and its subscribed queue, through
//!   `tests/all/sns_target_harness.rs`, which mounts the same four services this suite needed;
//! * in that crate's `src/state/occurrence.rs` and `src/state/invocation.rs`, for the instants
//!   every form of expression names and the window they are served in, over the whole class
//!   and with no wait at all.
//!
//! Why it is empty rather than split out: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. Splitting that target would be the structural answer, and it is not reachable
//! from here (`core/router/Cargo.toml` and the target's root are not editable), so a second
//! driving of a rule its sibling and the owning crate already span is where the reach is bought
//! most cheaply. It asserts nothing, on purpose.
