// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read the LOAD BALANCER a deployment group that routes its traffic behind one has to be
//! wired with — the create, the update judged on the configuration the group would end up
//! with, and the order that refusal is served in relative to the `ecsServices` gate. Every one
//! of those rows is now read, over a wider table (each compute platform, both members of the
//! style, and each form a load balancer is named in), by
//! `services/service-com-amazonaws-codedeploy-codedeploy-20141006/tests/all/traffic_control_and_restart_modes.rs`,
//! which mounts Amazon ECS beside CodeDeploy on one engine for the ordering rows exactly as
//! this suite did and creates every Amazon ECS resource through that service's own front door.
//!
//! The reason it lived here — that the CodeDeploy crate rooted its integration tests at a
//! hand-declared `tests/all.rs` a fix may not edit — no longer holds: that crate is rooted at
//! `tests/all/main.rs` and `automod` picks a new suite up with nothing to declare.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
