// SPDX-License-Identifier: CC0-1.0

//! A SHARDED array job on capacity far below what its children ask for together: the widest rows
//! of [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s table, driven beside
//! the narrow ones rather than after them.
//!
//! The RULE under test is that suite's: **`ComputeResource$maxvCpus` bounds the SUM of the vCPUs
//! the jobs placed on a compute environment reserve, and `ResourceRequirement$value` for `VCPU`
//! is that reservation exactly as written — a fraction of a vCPU wherever Fargate admits one — so
//! an array whose children each reserve a fraction drains in waves of as many children as fit the
//! maximum, and every child runs and the parent settles on what they add up to.**
//!
//! What this row adds is the WIDTH: a fan-out workload shards its work across tens of children
//! and polls the parent for a terminal status, so the waves that width divides into are what such
//! a client waits through — four published vCPUs hold sixteen quarter-vCPU children at once, so
//! twenty-four of them are two waves rather than six, while twenty-four whole-vCPU children
//! against the same maximum really are six waves and so five HANDOVERS: a wave runs only once the
//! one before it has ended and given its vCPUs back, and whatever this service spends between
//! those two is wall clock the polling client pays once per wave.
//!
//! Sources, the harness and the assertions are
//! [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s; nothing here sleeps
//! outside a poll loop and nothing asserts on elapsed time.

use crate::fractional_vcpu_reservations_fill_the_published_maximum::{
    the_maximum_holds_every_reservation_that_fits, Row,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "widearray";

const ROWS: &[Row] = &[
    Row {
        case: "a 24-shard array of quarter-vCPU children against four published vCPUs",
        max_vcpus: 4,
        vcpus: "0.25",
        memory: "512",
        size: 24,
        concurrent: 16,
    },
    Row {
        // The same width against the same published maximum, with each child reserving a WHOLE
        // vCPU: four at a time, so the array is six waves rather than two. What that adds is the
        // HANDOVER — five times over — because a wave only runs once the wave before it has
        // ended and given its vCPUs back, and every span this service spends between those two
        // is wall clock a client polling the parent waits through once per wave.
        case: "a 24-shard array of whole-vCPU children against four published vCPUs",
        max_vcpus: 4,
        vcpus: "1",
        memory: "2048",
        size: 24,
        concurrent: 4,
    },
];

/// RULE: a sharded array of fractional-vCPU children drains in waves of as many children as the
/// published maximum holds, and every child runs.
#[tokio::test]
async fn a_sharded_array_drains_in_waves_of_what_the_maximum_holds() {
    the_maximum_holds_every_reservation_that_fits(ROWS, PREFIX).await;
}
