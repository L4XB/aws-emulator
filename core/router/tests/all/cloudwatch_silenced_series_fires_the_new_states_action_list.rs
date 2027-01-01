// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule that is the COMPOSITION of two rules
//! the OWNING crate each pins over a wider table, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a series that stops publishing still being evaluated, each arm of
//! `TreatMissingData` deciding the alarm over the empty periods, and the move that decision makes
//! firing only the action list of the state it moved into.
//!
//! Who holds the two rules it composed now, on the same services mounted on one engine:
//!
//! * the SILENCE itself — that the evaluation is driven by the passage of the alarm's periods
//!   rather than by the arrival of data, so a series nothing publishes into leaves every window
//!   empty and each `TreatMissingData` arm (`breaching`, `notBreaching`, `missing`, `ignore`)
//!   decides the alarm and words its `StateReason` its own way, as a transition the clock makes —
//!   is
//!   `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/silent_series_missing_data_arm.rs`,
//!   over a wider table than this file's rows (both a single-metric alarm and one whose series a
//!   `Metrics` query array computes, two periods, two storage resolutions, and a datapoint inside
//!   the range beside one past it), beside that crate's
//!   `paused_publishing_keeps_the_latched_state.rs` and
//!   `alarm_state_across_a_pause_of_minutes.rs`;
//! * WHICH action list a move fires, and that the other lists fire nothing — that a transition
//!   executes the list belonging to the state it moved INTO (`OKActions`, `AlarmActions`,
//!   `InsufficientDataActions`), each published to its own topic and so arriving on that topic's
//!   subscribed queue and on no other — is that crate's `forced_state_actions.rs` and
//!   `actions_disabled_evaluation_delivery.rs`, which read the delivery off the queue subscribed
//!   to the action's topic with CloudWatch, SNS and Amazon SQS on one engine.
//!
//! What the router target keeps for this service, and what only a suite here can reach — the same
//! delivery over the WHOLE mounted service set, where the in-process `sns`-scoped call CloudWatch
//! makes could be claimed by a fourth service or by none — is
//! [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`], whose fixtures this suite
//! borrowed, and [`crate::cloudwatch_breaching_alarm_fires_through_the_whole_router`], which
//! drives an alarm over a series nothing ever published into.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! that is the composition of two rules each pinned over a wider table is where that reach is
//! bought most cheaply. It asserts nothing, on purpose; the next change able to delete a path
//! should delete it.
