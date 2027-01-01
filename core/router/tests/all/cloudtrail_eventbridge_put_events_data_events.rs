// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one of the three router drivings of ONE rule: a call on the
//! CONTENTS of a resource is a CloudTrail DATA event of that resource, delivered as a log file
//! into the bucket of each trail whose event selectors admit it and of no other.
//!
//! Where the rule it drove is pinned instead, for the EventBridge face of it:
//!
//! * that an advanced event selector naming the event-bus resource type is STORED and read back
//!   rather than refused, and which publications such a selector admits, by the CloudTrail
//!   crate's own `tests/all/event_bus_selector_arn_conditions.rs`,
//!   `tests/all/data_event_resource_types_across_selector_kinds.rs` and
//!   `tests/all/selectors_that_log_nothing.rs`;
//! * what the delivered FILE and the record in it carry — the `Data` category, the event name,
//!   the write class and the bus as the record's one resource — by that same crate's
//!   `tests/all/trail_log_file_delivery_of_event_bus_data_events.rs`, where the gzip reader
//!   lives; this suite could only ever assert the framing and the key, as its own header said;
//! * that a widened selector starts admitting publications it did not, by
//!   `tests/all/widened_bus_selector_after_unlogged_publications.rs` beside it.
//!
//! Why the suite is a husk rather than gone: this crate's one integration-test target links
//! every service crate of the workspace, and the merge gate refuses every fix while that
//! binary's code reaches further than the x86-64 link limit — which it did. The husks of this
//! directory are where that reach is bought most cheaply. The file itself stays only because
//! the fixer tool set cannot delete one; `automod` declares it as an empty module, which
//! compiles to nothing. It asserts nothing, on purpose.
