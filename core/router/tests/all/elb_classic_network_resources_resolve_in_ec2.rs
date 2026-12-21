// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rule the OWNING crate now drives
//! against the very same pair of services.
//!
//! What it held: every subnet and security group id a Classic Elastic Load Balancing request
//! names resolved against Amazon EC2 — a resolved placement reported with what EC2 says about
//! it, an id EC2 holds no resource for refused with the modelled `SubnetNotFound` /
//! `InvalidSecurityGroup` (HTTP 400) and nothing of that request taking effect, and the
//! relayed EC2 fault's wording.
//!
//! Both halves are carried now, each over a table of its own:
//!
//! * the REFUSALS and the resolved placement, end to end against a live EC2 store, by
//!   `services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/tests/all/network_and_instance_resolution_in_ec2.rs`,
//!   which mounts Amazon EC2 beside Classic Elastic Load Balancing on ONE engine exactly as
//!   `core/router/src/lib.rs` mounts them (that crate's own harness grew an EC2-mounting
//!   emulator for its health checks, which is what this suite predated), over each kind of
//!   resource, each form of an id EC2 holds nothing for, each operation that names one, and an
//!   unknown id travelling alone or beside one EC2 does hold;
//! * the MESSAGE the relayed EC2 fault is stated with, over a SUPERSET of the faults an EC2
//!   read can come back with, by that crate's `relayed_network_fault_messages.rs`.
//!
//! So nothing it asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite whose two services one service crate's own harness mounts belongs in that crate's test
//! binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
