// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the started-binary driving of an estate whose every rule the
//! CloudFormation crate's own table pins over wider rows.
//!
//! What it held: the Amazon ECS on Amazon EC2 capacity-provider estate a CloudFormation stack
//! declares, driven against the emulator a client STARTS — its own TLS front door, the request
//! signature it verifies and the credentials the process published. An Auto Scaling group-backed
//! capacity provider a stack declares and associates IS the cluster's capacity: the group's machine
//! registers as an `ACTIVE`, agent-connected container instance of the associated cluster reporting
//! that provider, a `RunTask` naming the provider in its `capacityProviderStrategy` is answered with
//! no `failures` and one task that settles at `RUNNING` with `launchType` `EC2` on exactly that
//! container instance, and the stack then comes down to `DELETE_COMPLETE` with the task still on
//! that capacity. Its rows spanned how the declaration NAMES the cluster and the provider and the
//! SHAPE of the strategy the client runs its task with.
//!
//! Who holds those rules now, each over wider rows:
//!
//! * the CloudFormation crate's own
//!   `tests/all/ecs_capacity_provider_stack_registers_its_container_instance.rs`, whose ten rows
//!   deploy the estate through CloudFormation's own calls with every owning service mounted on one
//!   engine and read each value back through that service's API — spanning how the estate is
//!   DECLARED, which form the provider's binding is spelled in, the creation signal its host sends,
//!   and what the cluster's workload is when the teardown is asked for (the task released first, or
//!   still running on the provider's capacity), each row reaching `DELETE_COMPLETE`;
//! * the Amazon ECS crate's own `tests/all/asg_backed_provider_capacity_runs_a_task.rs`, whose table
//!   spans what the group's LAUNCH says about the cluster — including the row where it says nothing,
//!   so the provider's association alone decides which cluster the machine is capacity of — and
//!   `tests/all/default_capacity_provider_strategy_placement.rs` for the placement a run naming no
//!   strategy takes through the cluster's own default.
//!
//! What is knowingly given up, stated plainly, as the husk
//! `ecs_asg_capacity_provider_estate_on_the_started_binary` stated it for the same estate: THIS
//! estate driven over a real socket with the front door's request authentication and TLS in front
//! of it. The emulator is still built, booted and served on every submit by the merge gate's own
//! boot-and-serve check, and the front door itself is driven by the started-binary suites that
//! remain in this directory.
//!
//! Why the suite is gone and this file stays: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release, so no fix of any kind can land while this binary is over. A started-binary suite
//! is the most expensive shape of suite in this directory, so it is where that reach is bought most
//! cheaply. `automod` declares one module per `.rs` file under `tests/all/`, so the file stays and
//! declares nothing; the next change that can delete a path should remove it.
