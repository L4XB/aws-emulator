// SPDX-License-Identifier: CC0-1.0

//! Nothing: this module is empty on purpose.
//!
//! It held a second copy of the Amazon ECR-access walk — the frozen
//! `ecs:ListServices` -> `ecs:DescribeServices` -> `ecs:DescribeTaskDefinition` ->
//! `iam:ListAttachedRolePolicies` -> `iam:ListRolePolicies` -> `ecr:DescribeRepositories`
//! trajectory — differing from its siblings only in what was in force on the execution role and
//! in the repository-name forms its rows named. Both are now columns of the single table-driven
//! suite [`crate::ecr_access_walk_resolves_the_registry_from_the_repository_uri`], which drives
//! the trajectory once over every address the walk reaches this emulator at, every Region, every
//! repository-name form, every way a revision addresses its image, both estates and both forms of
//! the final read, so the rule is asserted in one place instead of three.
