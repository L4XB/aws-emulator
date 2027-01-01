// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its
//! in-process siblings already pin, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: a logging trail delivering every management call into its bucket under the
//! documented key layout, and a Cognito identity-pool data event delivered there only while one
//! of that trail's event selectors admits data events of that resource type — driven against the
//! built binary, with the identity data plane called without a credential.
//!
//! Who holds that rule now: [`crate::cloudtrail_identity_pool_trail_delivery_is_prompt`] for the
//! identity-pool data event and its delivery on the started binary, the CloudTrail crate's own
//! `tests/all/trail_delivery_of_identity_pool_calls.rs` for the records each delivered file
//! carries, and [`crate::cloudtrail_dynamodb_api_call_events`] for the selector that decides a
//! data event at all.
//!
//! What is knowingly given up: nothing of the rule itself — the suites named above drive the
//! same identity-pool delivery, so what this file added was a second
//! driving of it beside them. The emulator is also built, booted and served on every submit by
//! the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
