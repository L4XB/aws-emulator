// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate already carries, the way its
//! two siblings in this directory already are
//! ([`crate::ecs_awslogs_created_log_group_authorization`],
//! [`crate::ecs_service_scheduler_awslogs_logger_initialisation`]), kept because `automod`
//! declares one module per `.rs` file under `tests/all/` and this target refuses a file it cannot
//! declare.
//!
//! What it held: starting a container INITIALISES its `awslogs` log driver — the group the
//! configuration names holding one stream per started container, named as the driver's own
//! `awslogs-stream-prefix` documentation states (prefix, container name, task id) and named after
//! the container where the configuration states no prefix, with the events in a stream being the
//! container's own output — beside the registration a task behind a bound target group earns at
//! the address of the interface it was allocated.
//!
//! Who holds the logging half: the owning crate, over the same operations, with the group created
//! through CloudWatch Logs' own API and the execution role and its documents through IAM's own —
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/awslogs_logger_initialisation.rs`,
//! whose tables span which call started the task (`RunTask`, `StartTask`, a service's scheduler),
//! the reasons a stream creation is refused, and the row whose logger is initialised, whose task
//! runs and whose lines are delivered — read back the same way through `DescribeTasks` and
//! `DescribeLogStreams`. The registration half — a task behind a bound target group registered at
//! its interface's address, and the load balancer then answering as that target — is driven by the
//! `alb_*` and `ecs_*` suites of this directory that own it, over the same five services.
//!
//! What is knowingly given up: the two halves being read in ONE run, which is a second driving of
//! each.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, and the gate
//! refuses every fix until it is smaller. A second copy of a rule the owning crate pins buys no
//! coverage and costs that budget. It asserts nothing, on purpose, and is to be removed by any
//! change that can delete a path.
