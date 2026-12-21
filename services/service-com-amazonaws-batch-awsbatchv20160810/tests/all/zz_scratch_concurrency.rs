// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! It drove a twenty-four child array job onto capacity that holds only a QUARTER of them at a
//! time and reported how long the whole array took to settle rather than asserting it. The rule
//! it probed — a child waiting only for capacity is placed at the instant that capacity frees,
//! and a placed job's moves follow its Amazon ECS task rather than this service's own clock, so
//! one wave of such children hands over to the next with no span of the job plane in between —
//! is asserted at that width, over a table of reservations and maxima, by
//! [`crate::wide_array_drains_under_its_capacity_cap`]. It asserts nothing, on purpose.
