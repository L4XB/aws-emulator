// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of the load balancer's
//! FAIL-OPEN rule, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! The rule it drove — a `forward` sends the request to a target the group HOLDS, so a group
//! whose only target is failing its checks still serves that target's own response and only a
//! group with no target at all earns the load balancer's own `503`, with the health of a
//! registration following the answer the target gives the group's `HealthCheckPath` and the
//! `Matcher` the checks are counted against — is pinned, row for row, by the Amazon ECS crate's
//! own `tests/all/alb_published_address_dialled_by_a_client.rs` (a service's task) and by
//! [`crate::ecs_run_task_serves_as_its_own_alb_target`] (a standalone task), both over the same
//! five-service wiring. `alb_fails_open_to_its_unhealthy_ecs_target` beside it was retired onto
//! those same readers before this one.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a second driving of a rule a sibling already pins is the coverage that costs
//! that binary the most and buys the least, and a suite that STARTS the binary carries the
//! largest body of all. It is to be removed by any change that can delete a path.
