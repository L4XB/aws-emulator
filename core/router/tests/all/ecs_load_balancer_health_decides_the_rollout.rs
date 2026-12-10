// SPDX-License-Identifier: CC0-1.0

//! The rule this file held — what the LOAD BALANCER's own health checks decide about an Amazon
//! ECS rollout, and what a client in front of that load balancer is served while the rollout
//! they reject is in progress — is measured in the Amazon ECS crate's own suite
//! `tests/all/load_balancer_health_decides_the_rollout.rs`.
//!
//! It belongs there because the crate whose scheduler the rule is about already depends on the
//! two services it spans — Elastic Load Balancing v2, which makes the checks and reports the
//! verdict, and Amazon EC2, which owns the network a check crosses — so that suite mounts all
//! three on ONE shared engine exactly as this target would have, and the binary THIS target
//! links stays within the size an x86-64 release can link.
