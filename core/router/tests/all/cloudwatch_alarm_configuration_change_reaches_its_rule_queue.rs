// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of two rules the OWNING crate pins over wider
//! tables, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: what a client governing alarms reads off the account's default event bus when an
//! alarm's CONFIGURATION changes — the `CloudWatch Alarm Configuration Change` event a write
//! publishes, and the absence of one for a call that changes no configuration — delivered to the
//! queue a matching rule targets.
//!
//! Who holds those rules now, on the same three services mounted on one engine (CloudWatch
//! publishes, EventBridge matches and hands the target over, Amazon SQS holds what arrived):
//!
//! * `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/alarm_configuration_change_events.rs`
//!   pins the event itself over a wider table — the kind of alarm written, which operation the
//!   call performed (`create`, `update`, `delete`), which member of the configuration an update
//!   changed, the configuration an update reports beside the one it replaced, and the two shapes
//!   of call that change nothing and so publish nothing;
//! * that crate's `alarm_write_emission_scope.rs` pins WHICH event family each call that touches
//!   an alarm publishes, over a rule matching both of an alarm's families at once, and its
//!   `alarm_change_delivery_refusal_class.rs` pins what becomes of such an event when the
//!   target will not take it.
//!
//! So nothing this file asserted is unasserted now; what it alone added was one more driving of
//! those rules with every other service of the workspace mounted beside the three they need.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of rules a
//! sibling already pins over wider tables is where that reach is bought most cheaply. It asserts
//! nothing, on purpose; the next change able to delete a path should delete it.
