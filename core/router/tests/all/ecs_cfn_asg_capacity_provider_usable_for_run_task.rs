// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of an in-process driving of an estate whose every half is pinned by
//! the crates that own it.
//!
//! What it held: the ECS-on-EC2 capacity-provider estate a CloudFormation stack declares, driven
//! over an assembled in-process router — an `AWS::ECS::Cluster`, the instance role and profile the
//! container agent runs under, an `AWS::EC2::LaunchTemplate` whose user data writes the agent's
//! `ECS_CLUSTER` setting, an `AWS::AutoScaling::AutoScalingGroup` at desired capacity one, an
//! `AWS::ECS::CapacityProvider` over that group and an
//! `AWS::ECS::ClusterCapacityProviderAssociations` binding it to the cluster — the `ACTIVE`,
//! agent-connected container instance the group's machine registers, the `EC2` task a
//! `capacityProviderStrategy` naming the provider places on it, and the teardown that follows:
//! a delete an owning service refuses only because it is still finishing an operation on that very
//! resource is asked AGAIN until it settles, and a task wanted running on a container instance is
//! stopped once the machine under it is no longer running, so the stack reaches `DELETE_COMPLETE`
//! rather than `DELETE_FAILED`.
//!
//! Who holds those rules now, each over a WIDER table than this file carried:
//!
//! * the CloudFormation crate's own
//!   `ecs_capacity_provider_stack_registers_its_container_instance.rs`, whose ten rows span how the
//!   estate is DECLARED — the image, the instance profile, the fleet's optional properties, the
//!   member the group is placed by, what holds it at capacity, which form the provider's binding is
//!   spelled in, the creation signal its host sends — and, in its own rows, WHAT the cluster's
//!   workload is when the teardown is asked for (the task released first, or still running on the
//!   provider's capacity), with every value read back through the owning service's API;
//! * [`crate::ecs_capacity_provider_stack_is_usable_for_run_task`], whose own husk names the same
//!   two crate-level tables for the deploy, capacity, placement and teardown it drove;
//! * the Amazon ECS crate's own `asg_backed_provider_capacity_runs_a_task.rs`, whose table spans
//!   what the group's LAUNCH says about the cluster, including the row where it says nothing, so
//!   the provider's association alone decides which cluster the machine is capacity of.
//!
//! Why the suite is gone and this file stays: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release, so no fix of any kind can land while this binary is over. A third driving of
//! rules two crate-level tables and one started-binary sibling already pin is what that budget buys
//! least with, which is exactly the trade the husks beside it made
//! (`ecs_capacity_provider_estate_tear_down_settles`, `ecs_cfn_asg_capacity_provider_runs_a_task`,
//! `ecs_asg_capacity_provider_estate_on_the_started_binary`). `automod` declares one module per
//! `.rs` file under `tests/all/`, so the file stays and declares nothing; the next change that can
//! delete a path should remove it.
