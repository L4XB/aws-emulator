// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the way the other empty suite files beside it are
//! (`eventbridge_ecs_target_hands_over_every_task_role`,
//! `opensearch_log_publishing_turned_on_by_an_update`): `automod` declares it as a module of this
//! target with nothing in it.
//!
//! The rules it drove — that a rule target naming an Amazon ECS cluster is invoked by RUNNING the
//! task its `EcsParameters` describe, with every member of that block a member of the run, with
//! what the target asked to RECEIVE carried as the run's `overrides` whichever form the target's
//! input takes, `startedBy` the rule that made it; that the launched task is an ordinary task of
//! Amazon ECS whose interface holds a public address exactly when the target asked for one; that
//! its container's output reaches the group its `awslogs` configuration names; and that the run
//! needs both `ecs:RunTask` on the revision and `iam:PassRole` on each role it hands over — are
//! each pinned in the owning service's OWN crate, which mounts Amazon ECS, Amazon EC2, IAM,
//! CloudWatch Logs and Amazon SQS beside EventBridge on one shared engine and reads every value
//! back through the owning service's own API:
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/`
//! `ecs_task_target_delivery.rs` holds the input forms, the overridden command, the task count and
//! the `startedBy` stamp with the launched task's lifecycle;
//! `ecs_target_launched_interface_addressing.rs`, `ecs_target_default_network_addressing.rs` and
//! `ecs_target_task_interface_attachment.rs` hold the networking and the address its interface
//! carries; `ecs_target_pass_role_gate.rs` holds both actions, the resource each is performed on,
//! the condition keys they are scoped by and the dead letter a refused delivery parks;
//! `ecs_target_handed_role_provenance.rs` holds which roles the run hands over and where each
//! comes from; and `ecs_target_pass_role_differential_logs.rs` holds the launched container's own
//! line reaching the configured group, one stream per task, with the grant written afterwards
//! taking effect on the next event.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside the
//! link budget the merge gate may link: a second copy of a rule the owning crate already pins is
//! budget spent twice.
