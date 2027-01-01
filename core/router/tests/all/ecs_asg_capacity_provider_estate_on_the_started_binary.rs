// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of a rule an in-process sibling already
//! drives, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: the ECS-on-EC2 capacity-provider estate a CloudFormation stack declares, on the
//! started binary — an Auto Scaling group behind a capacity provider associated with a cluster
//! being that cluster's capacity for a client that reads nothing but Amazon ECS, so the group's
//! machine reads back as an `ACTIVE`, agent-connected container instance and a `RunTask` settles
//! `RUNNING` with `launchType` `EC2` on it, whether the run names the provider itself or leaves it
//! to the cluster's default strategy, and the stack comes down again.
//!
//! Who holds that rule now: the CloudFormation crate's own table
//! `ecs_capacity_provider_stack_registers_its_container_instance.rs` and
//! [`crate::cfn_deployed_managed_scaling_provider_acquires_its_capacity`], where the same declared
//! estate is read back through Amazon ECS and placed on, with every owning service mounted on one
//! engine.
//!
//! What is knowingly given up, stated plainly: that estate driven over a real socket with the
//! front door's request authentication and TLS in front of it. The emulator is still built, booted
//! and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so it is where that reach is bought most cheaply, which is
//! exactly the trade the sibling husks of this directory already made
//! (`ecs_capacity_provider_estate_on_a_started_emulator`, `ecs_started_fargate_task_settles`). It
//! asserts nothing, on purpose; the next change that can delete a path should remove the file.
