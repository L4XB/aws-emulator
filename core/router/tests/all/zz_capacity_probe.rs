// SPDX-License-Identifier: CC0-1.0

//! An intentionally EMPTY suite: it declares no items.
//!
//! The rule it would otherwise drive — an Auto Scaling group-backed capacity provider a
//! CloudFormation stack declares is the cluster's capacity, and a placement routed through it
//! lands a `RUNNING`, `EC2` task on the instance that provider registered — is stated and spanned
//! by the CloudFormation crate's
//! `ecs_capacity_provider_stack_registers_its_container_instance.rs`, whose ten rows deploy the
//! estate through CloudFormation's own calls and read every value back through the owning
//! service's API, teardown included; what the group's LAUNCH says about the cluster by the ECS
//! crate's `asg_backed_provider_capacity_runs_a_task.rs`, and a run that names neither a strategy
//! nor a launch type — placed through the cluster's own default strategy — by that crate's
//! `default_capacity_provider_strategy_placement.rs`.
//!
//! Nothing is asserted here on purpose: this crate's one integration-test target links every
//! service crate, and a second driving of a rule a sibling already pins over a wider table buys
//! nothing for the compiled code it would add.
