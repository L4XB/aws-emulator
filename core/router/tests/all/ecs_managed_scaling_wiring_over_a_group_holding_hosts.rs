// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of two rules its siblings already pin, each
//! over a wider table, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a capacity provider over a caller's Auto Scaling group whose DESIRED CAPACITY
//! is non-zero — so the hosts are launched, their agents register them as the cluster's
//! container instances — with the Amazon ECS-owned `TargetTrackingScaling` policy, the
//! CloudWatch alarm that drives it and the provider itself read back after an in-range
//! `targetCapacity` update and after one outside the published range, over a six-crate harness
//! (AWS IAM for the instance profile, AWS Systems Manager for the ECS-optimized AMI, Amazon EC2
//! for the launch template and the instances, Amazon EC2 Auto Scaling for the group and its
//! policies, CloudWatch for the alarms, Amazon ECS for the provider and the registrations).
//!
//! Who holds those rules now, each over a table of its own:
//!
//! * the policy and its alarm — exactly one Amazon ECS-owned `TargetTrackingScaling` policy on
//!   the provider's group, tracking the `AWS/ECS/ManagedScaling`
//!   `CapacityProviderReservation` series of that `(provider, cluster)` pair at the provider's
//!   own `targetCapacity`, following a re-target and withdrawn when managed scaling is turned
//!   off, the association removed or the provider deleted, with a `targetCapacity` outside the
//!   member's published `@range` refused `ClientException` changing nothing —
//!   [`crate::ecs_managed_scaling_target_tracking_policy`], whose rows span EACH published
//!   bound of the range, a mid-range value, the member left out so its documented default
//!   stands, and each way a value can fall outside the range, on the create and on the update
//!   alike, where this file drove one in-range move and one refusal;
//! * the group that really HOLDS capacity, and the series the policy tracks being published for
//!   such a pair — [`crate::ecs_managed_scaling_reservation_series`], whose rows span the
//!   capacity the group holds (none, one instance, and a group that cannot hold any) against
//!   the work that needs it, so the ratio's two terms are read where they are decided;
//! * the hosts' registration as the cluster's own capacity, and what a cluster attaches for the
//!   plan Amazon ECS provisioned — [`crate::ecs_capacity_provider_marks_its_auto_scaling_group`]
//!   and [`crate::ecs_cluster_attaches_its_managed_scaling_plan`].
//!
//! What is knowingly given up: the JOIN of those tables in one run — an in-range and an
//! out-of-range update made against a group whose hosts are up and registered, rather than
//! against a group holding none. Every rule the join rested on is still asserted by the suites
//! above, each over more rows than this file drove.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures —
//! a binary that does not link blocks every release, so the gate refuses every fix until that
//! reach comes down. A second driving of rules siblings already pin over wider tables, through
//! one of the heaviest harnesses in this target, is where that reach is bought most cheaply,
//! which is why so many files beside this one are husks too. The fixer tool set can write a
//! file but not remove one; `automod` declares it as an empty module, which runs no test and
//! compiles to nothing, and the next change able to delete a path should delete it.
