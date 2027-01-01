// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the extra axes its sibling's harness was borrowed for, kept
//! because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: an alarm's Systems Manager OPSITEM action executed from every action list an
//! alarm carries and by every kind of alarm that carries one — the work item opened in OpsCenter,
//! the alarm's own `Action` history item accounting for it, and `ActionsEnabled` as the gate in
//! front of all of it.
//!
//! Who holds that rule now: [`crate::cloudwatch_alarm_ssm_ops_item_action`], the sibling that OWNS
//! the wire walk and the OpsCenter and history reads this file reused, drives the same rule over
//! the WHOLE mounted service set — an OpsItem action opening the titled work item in OpsCenter
//! with the origin, severity and category its ARN names, the alarm's history accounting for the
//! execution, a severity Systems Manager refuses recorded as that service's own refusal, and
//! `ActionsEnabled` withholding the create until it is switched back on — over the severities,
//! categories, Regions and both of the action lists a metric alarm's transitions fire. What this
//! file alone added was the remaining axes of the same rule: the `InsufficientDataActions` list,
//! the composite-alarm kind, and a transition a rule computed beside one a caller forced — each of
//! which is driven, for the action lists themselves, by the CloudWatch crate's own
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/forced_state_actions.rs`
//! (which list a move into each of the three states executes) and
//! `composite_rule_over_published_children.rs` (a composite alarm's own rule executing the list of
//! the state it moved to).
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The extra axes of a rule a
//! sibling already drives, over the same two services and the same reads, are where that reach is
//! bought most cheaply. It asserts nothing, on purpose; the next change able to delete a path
//! should delete it.
