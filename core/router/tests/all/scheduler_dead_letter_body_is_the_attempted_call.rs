// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns the
//! schedules it drove, over wider input sets and with the same services mounted on one engine.
//!
//! What it held: that `Target$DeadLetterConfig` names the queue EventBridge Scheduler
//! "delivers failed events that could not be successfully delivered to a target" to, and that
//! what it delivers is the CALL the attempt made — the target's own API request, with
//! `Target$Input` verbatim under the member that request carries the payload in and the members
//! the target's KIND decides beside it — with the failure reported in `ERROR_CODE` and
//! `ERROR_MESSAGE` as the refusing service's own code and sentence for that very call.
//!
//! Where each half is read now, in
//! `services/service-com-amazonaws-scheduler-awschronosservice/tests/all/`:
//!
//! * `dead_letter_delivery.rs` — the request document per target KIND, over the same five
//!   kinds this suite drove (a queue, a FIFO queue, a topic, a state machine, a function) and
//!   a universal target besides, each with the member that addresses the target, the member
//!   the payload rides in, the parameters the kind states, and the code the refusing service
//!   answers;
//! * `function_target_dead_letter.rs` — the function kind end to end: the `Invoke` request's
//!   own members including the asynchronous `InvocationType`, the payload FORMS (a nested
//!   document, a flat object, a top-level array, a JSON string, no `Input` at all), both
//!   readings of an absent function (deleted before the occurrence, never held by the account)
//!   and a withheld one, and Lambda's own `Function not found: <function>` sentence around the
//!   UNQUALIFIED ARN the request addressed;
//! * `queue_target_dead_letter.rs` — the queue kind's request and the payload forms, including
//!   an `Input` naming the schedule's context attributes;
//! * `universal_target_dead_letter.rs` and `universal_target_refusal_report.rs` — the report of
//!   a universal target's own call and the sentence it carries;
//! * `permanent_target_refusal.rs` — that such a refusal is the invocation's last attempt and
//!   is reported exactly once.
//!
//! Why it is empty rather than kept: this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and the x86-64 release refuses to
//! link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release. The six services this suite mounted (EventBridge
//! Scheduler, AWS Lambda, Amazon SNS, AWS Step Functions, IAM and Amazon SQS) are mounted by
//! the owning crate's own test target already, so a second driving of rules that crate's
//! suites span is where the reach is bought most cheaply. It asserts nothing, on purpose; the
//! next change to touch this directory should delete the file.
