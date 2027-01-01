// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned by the crate that owns the
//! service it is about.
//!
//! What it held — that an ECS service's `loadBalancers` entry may only name an Elastic Load
//! Balancing v2 target group a load balancer FORWARDS to, so a group no listener reaches is
//! refused `InvalidParameterException` (HTTP 400) with nothing persisted and the SAME request
//! is accepted once a listener forwards to that group, the association being read from ELBv2
//! at request time — is read by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/service_validation.rs`
//! (the orphan group refused with that sentence, no service stored, and the identical request
//! accepted after `attach_load_balancer`) beside
//! `.../tests/all/load_balancer_target_groups.rs` (the group the store holds no record of, the
//! alternate group, and the bound on how many attachments one request may name),
//! `.../tests/all/load_balancer_refusal_order.rs` (the orphan among the other refusals of one
//! request) and `.../tests/all/service_load_balancer_cross_field.rs` (a request MIXING an
//! attached group with one nothing forwards to). All of them mount Amazon ECS and both Elastic
//! Load Balancing models on one router over one shared engine, exactly as
//! `core/router/src/lib.rs` mounts them, and create every group, load balancer and listener
//! through the real ELBv2 operations — so nothing this suite asserted is unasserted now.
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
