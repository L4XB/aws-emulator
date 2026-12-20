// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the health-check cadence differential, whose legs are each
//! pinned by the crate that owns them.
//!
//! The suite that stood here stood an Application Load Balancer up in front of an Amazon ECS
//! service and drove three target groups through the verdicts their checks reach, over the
//! cadence each create asked for. Every one of its legs is now asserted, with MORE rows than it
//! carried:
//!
//! * the CADENCE — that the checks of a registration are made one `HealthCheckIntervalSeconds`
//!   apart where the request asked for that cadence, and one span of this emulator's own
//!   clock-owed transitions apart where it asked for none — by
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/health_check_cadence_is_the_configured_one.rs`
//!   (a five-second group against groups checked every minute, two minutes and the longest the
//!   member admits) and by that crate's own
//!   `tests/all/first_health_verdict_within_one_transient_span.rs` (a group asking for no
//!   cadence at all) and `tests/all/registration_health_check_schedule.rs`;
//! * the VERDICTS those checks reach and the way they are worded — `unhealthy` with
//!   `Target.ResponseCodeMismatch` described by the status the checks got back, `healthy` with
//!   no reason at all once the checked path is repaired, and the load balancer's own `503` once
//!   the group has no target to send the request to — over a REAL connection to the address the
//!   load balancer published, by
//!   `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/alb_published_address_dialled_by_a_client.rs`,
//!   whose crate already links the three services this topology needs (Amazon ECS, Amazon EC2
//!   and Elastic Load Balancing v2);
//! * what a READ reports for the three members — the values the create asked for, else the
//!   documented defaults — by that same crate's
//!   `tests/all/target_group_protocol_version_and_health_check_defaults.rs`.
//!
//! Why it is empty rather than gone: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A suite
//! whose every leg is pinned in a crate that links the services that leg needs is where that
//! reach is bought without losing coverage. It asserts nothing, on purpose.
