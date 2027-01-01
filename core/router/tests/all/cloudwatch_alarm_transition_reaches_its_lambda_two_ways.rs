// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the COMPOSITION of two rules that are each pinned
//! elsewhere, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! What it held: an alarm state transition reaching a LAMBDA FUNCTION both ways a client wires it
//! — through the alarm's own action list, and through an EventBridge rule matching the
//! `CloudWatch Alarm State Change` event the same transition publishes — from alarms of both
//! kinds, with the target function's own resource-based policy deciding each invocation and the
//! run observed in the function's log group.
//!
//! Who holds each half now:
//!
//! * the ACTION-LIST path — an alarm action naming a function invoking THAT function with the
//!   transition, the target's resource policy deciding it, and the run observed in the function's
//!   own log group, over the WHOLE mounted service set — is
//!   [`crate::cloudwatch_lambda_duration_alarm_invokes_its_function`], which drives it from a
//!   transition the alarm's own evaluation of a metered series made rather than from a forced
//!   state, with a granted row and an ungranted one; and the CloudWatch crate's own
//!   `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/lambda_alarm_actions.rs`
//!   pins the policy decision itself over a table of grant FORMS;
//! * the PUBLISHED-EVENT path — that every change of an alarm's state is published onto the
//!   account's default bus as `aws.cloudwatch` / `CloudWatch Alarm State Change`, naming the alarm
//!   in `resources` and `detail`, so a rule matching it hands the transition to its own target —
//!   is [`crate::alarm_state_change_reaches_its_queue_on_the_assembled_router`] and
//!   [`crate::alarm_transition_rounds_reach_only_the_granted_queues`], and that a rule's LAMBDA
//!   target is invoked as the rule's own principal and decided by the function's policy is
//!   [`crate::events_lambda_target_resource_policy`].
//!
//! So neither path is left without a reader; what this file alone added was the two of them driven
//! in ONE wave, and the composite-alarm kind as the transition's author, which the CloudWatch
//! crate's `composite_rule_over_published_children.rs` and `forced_state_actions.rs` drive for the
//! action lists a composite alarm executes.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A driving of the composition
//! of two rules each pinned over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose; the next change able to delete a path should delete it.
