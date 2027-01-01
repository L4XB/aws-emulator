// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, row for row, by the crate
//! that owns the service it is about.
//!
//! What it held — that a load balancer health-checks an ECS service's task on the target
//! group's EFFECTIVE health-check port (`HealthCheckPort` when it names one, the traffic port
//! when it names `traffic-port` or nothing), so a task whose container listens on that port
//! converges to `healthy` with no reason code and one whose container does not settles on
//! `unhealthy` with a reason and a description, a declared `portMappings` entry being no
//! server — is read over the SAME rows, including the same health-check-port and
//! container-port pairs, by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/load_balanced_task_health_check_port.rs`,
//! which mounts Amazon ECS, Elastic Load Balancing v2 and the account's Amazon EC2 records on
//! one router over one shared engine exactly as `core/router/src/lib.rs` mounts them, and
//! which spans the bound on the declared port set beside it. So nothing this suite asserted is
//! unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures:
//! a second copy of a rule the owning crate already reads is code this binary pays for and
//! nothing in it needs.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test and
//! compiles to nothing; the next change able to delete a path should delete it.
