// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate already carries.
//!
//! What it held — whether a task whose `awslogs` driver was asked to CREATE the log group it
//! delivers into can be launched, and the stop (`TaskFailedToStart`, a `stoppedReason` of the
//! agent's `ResourceInitializationError` class carrying the refusal CloudWatch Logs gave for
//! `logs:CreateLogGroup`) one whose execution role may not create that group earns — is driven
//! over the same operations, with the log group created through CloudWatch Logs' own API and the
//! execution role and its documents through IAM's own, by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/\
//! awslogs_logger_initialisation.rs`, whose third table is exactly that rule ("the GROUP the
//! driver creates where it was asked to (`awslogs-create-group`): that creation is a call of the
//! driver's too, made as the same role, so a launch whose execution role may not make it is
//! refused and the group is never created — while one whose role may runs and the group
//! appears") and whose first two tables carry the rest of its rows: a role that may, a role
//! nothing in force on allows, a statement that explicitly denies, a grant scoped to another
//! group, a group that is already there, a configuration that never asked for one, and a
//! revision naming no execution role at all.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! second copy of a rule the owning crate pins buys no coverage and costs that budget.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
