// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of the three router drivings of ONE rule: a call on the
//! CONTENTS of a resource is a CloudTrail DATA event of that resource, recorded in no event
//! history and delivered as a log file into the bucket of each trail whose event selectors
//! admit it and of no other.
//!
//! Where the rule it drove is pinned instead, for the AWS Lambda face of it:
//!
//! * what a delivered FILE and the record in it carry — the `Data` category, the invocation as
//!   the event name, its write class and the function as the record's one resource — by the
//!   CloudTrail crate's own `tests/all/trail_log_file_delivery_of_data_events.rs` and
//!   `tests/all/trail_log_file_delivery_of_activity_data_events.rs`, where the gzip reader
//!   lives; this suite could only ever assert the framing and the key, as its own header said;
//! * which selectors admit such a call — an advanced selector against a basic `DataResource`,
//!   an ARN-scoped selector against a sibling resource, a near miss on any pinned field — by
//!   that crate's `tests/all/data_event_resource_types_across_selector_kinds.rs`,
//!   `tests/all/data_event_selectors_read_per_call.rs` and
//!   `tests/all/selectors_that_log_nothing.rs`;
//! * that an invocation is recorded in no event history, by
//!   `tests/all/one_trail_delivering_both_event_categories.rs` beside them.
//!
//! Why the suite is a husk rather than gone: this crate's one integration-test target links
//! every service crate of the workspace, and the merge gate refuses every fix while that
//! binary's code reaches further than the x86-64 link limit — which it did. The husks of this
//! directory are where that reach is bought most cheaply. The file itself stays only because
//! the fixer tool set cannot delete one; `automod` declares it as an empty module, which
//! compiles to nothing. It asserts nothing, on purpose.
