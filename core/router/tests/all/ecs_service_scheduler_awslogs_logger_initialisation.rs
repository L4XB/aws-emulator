// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate already carries.
//!
//! What it held — the tasks a SERVICE SCHEDULER places being gated on their `awslogs` logger
//! exactly as a task a client runs itself is, so a task whose stream creation the execution
//! role's documents do not admit launches nothing whoever placed it — is driven over the same
//! operations, with the log group created through CloudWatch Logs' own API and the execution
//! role and its documents through IAM's own, by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/\
//! awslogs_logger_initialisation.rs`: its second table spans WHICH call started the task
//! (`RunTask`, `StartTask` on a named container instance, and the scheduler of a service, which
//! places tasks with no further call), each beside the reasons the creation is refused (the
//! group nobody created, no grant in force, a grant scoped to the group it delivers to, a grant
//! scoped to another group) and the row whose logger can be initialised, whose task runs and
//! delivers — the rows this suite held, read back the same way through `DescribeServices`,
//! `ListTasks`, `DescribeTasks` and `DescribeLogStreams`.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! second copy of a rule the owning crate pins buys no coverage and costs that budget.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
