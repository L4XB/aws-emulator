// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rule the OWNING crate now drives
//! against the very same pair of services.
//!
//! What it held: every EC2 instance id a Classic Elastic Load Balancing request names resolved
//! against Amazon EC2 — an id EC2 holds no instance for refused with the modelled
//! `InvalidEndPointException` (awsQuery `InvalidInstance`, HTTP 400) with nothing of the
//! request taking effect, and an id EC2 does hold registered, deregistered or reported on as
//! before.
//!
//! `services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/tests/all/network_and_instance_resolution_in_ec2.rs`
//! drives that rule now, with Amazon EC2 mounted beside Classic Elastic Load Balancing on ONE
//! engine exactly as `core/router/src/lib.rs` mounts them — every instance it names is one
//! EC2's own `RunInstances` handed out — over each of the three operations that name an
//! instance, each form of an id EC2 holds nothing for, and an unknown id travelling alone or
//! beside one EC2 does hold, each row also asserting that the registered set the refusal left
//! behind is the one it found. The health an instance of a REGISTERED backend reports, and what
//! moves it, is that crate's own `instance_health_*` suites. So nothing this suite asserted is
//! unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite whose two services one service crate's own harness mounts belongs in that crate's test
//! binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
