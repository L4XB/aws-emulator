// SPDX-License-Identifier: CC0-1.0

//! Nothing: this module is empty on purpose.
//!
//! It held a third copy of the Amazon ECR-access walk — the frozen
//! `ecs:ListServices` -> `ecs:DescribeServices` -> `ecs:DescribeTaskDefinition` ->
//! `iam:ListAttachedRolePolicies` -> `iam:ListRolePolicies` -> `ecr:DescribeRepositories`
//! trajectory — differing from its two siblings only in the ADDRESS the walk reached this
//! emulator at. That dimension is now one column of the single table-driven suite
//! [`crate::ecr_access_walk_resolves_the_registry_from_the_repository_uri`], which drives the
//! trajectory once over every address, every Region, every repository-name form, every way a
//! revision addresses its image and both estates (policies in force on the execution role and
//! nothing at all), so the rule is asserted in one place instead of three.
