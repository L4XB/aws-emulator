// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! It read WHEN the transition of an already-breaching series becomes observable — that a metric
//! alarm's transition, and the SNS action that transition fires, are owed a SPAN after the write
//! that configured the alarm, so a client that finishes writing its estate, clears the action's
//! target and only then begins watching it still receives the notification — over the three
//! services that chain needs: CloudWatch evaluates and publishes, SNS fans out, Amazon SQS holds
//! what arrived. The CloudWatch crate's own test target mounts exactly those three on one engine,
//! so the suite now lives there, with its rows and its assertions intact, as
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/alarm_action_is_owed_a_span_after_the_write.rs`,
//! built on the topic, queue and grant fixtures that crate's harness already keeps rather than on
//! a second copy of them.
//!
//! What stays HERE, and is what only a suite of this target can reach: the same alarm-action
//! delivery over the WHOLE mounted service set, where the in-process `sns`-scoped call CloudWatch
//! makes could be claimed by a fourth service or by none —
//! [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`], whose fixtures this suite
//! borrowed, and [`crate::cloudwatch_breaching_alarm_fires_through_the_whole_router`].
//!
//! Why it is empty rather than deleted: `automod` declares one module per `.rs` file under
//! `tests/all/`, and this target refuses a file it cannot declare.
//!
//! Why it moved at all: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that drives only
//! services another crate's target already mounts buys that reach for nothing.
