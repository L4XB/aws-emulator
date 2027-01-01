// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate pins over a WIDER
//! table, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: a composite alarm's rule deciding whether its SNS action fires at all — the
//! alarm settling `OK` under a rule its children's states do not satisfy and delivering that
//! state's list once, staying out of `ALARM` and publishing nothing more while the rule stays
//! unsatisfied, and moving to `ALARM` and executing the `ALARM` list once the same children
//! satisfy a rewritten rule.
//!
//! Who holds that rule now, over a wider table and on the same three services mounted on one
//! engine (CloudWatch evaluates the rule and publishes, SNS fans out, Amazon SQS holds what
//! arrived):
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/composite_rule_over_published_children.rs`
//! drives the same four rule shapes this file drove (a conjunction, a disjunction, a negation, a
//! negation inside a conjunction), each referenced by name and by ARN, and asserts the parent's
//! state, the explanation it reports, and that the move executes the action list of the state it
//! moved to EXACTLY ONCE, reading the notification off the subscribed queue — over children the
//! evaluation of published datapoints moves rather than children left to their missing-data
//! treatment. Beside it, that crate's `composite_alarm_over_service_series.rs` drives the same
//! wiring over children watching two other services' own series, and its
//! `composite_action_suppressor_phases.rs` and `forced_state_actions.rs` pin which list a move
//! fires. So nothing this file asserted is unasserted now.
//!
//! What the router target keeps for this service, and what only a suite here can reach — the same
//! alarm-action delivery over the WHOLE mounted service set, where the in-process `sns`-scoped
//! call CloudWatch makes could be claimed by a fourth service or by none — is
//! [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`], whose fixtures this suite
//! borrowed, and [`crate::cloudwatch_breaching_alarm_fires_through_the_whole_router`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule a
//! sibling already pins over a wider table is where that reach is bought most cheaply. It asserts
//! nothing, on purpose; the next change able to delete a path should delete it.
