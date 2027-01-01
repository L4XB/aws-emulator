// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: every row it held is driven in the crate that owns the
//! operation, whose own test target links the two services those rows need.
//!
//! What it held — a container instance that still holds a task is deregistered only by a call
//! that forces it, over rows differing in what the call spells for `force` (absent, `false`,
//! `true`), in what the host still holds (a running task, a stopped one, none ever) and in how
//! the host registered (the agent's own `RegisterContainerInstance`, and an Amazon EC2 instance
//! the account launched into the cluster) — is stated in
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/deregister_container_instance_force.rs`,
//! which carries those rows and more of them: how many tasks the host holds, a mixture of held
//! and released tasks, a cluster-mate holding the work, and the same force-less call served once
//! every task has stopped. The LAUNCHED host is a row of that suite too — the Amazon EC2 service
//! is a dependency of that crate, so its test target mounts Amazon ECS and Amazon EC2 on one
//! engine exactly as this file did, and the registration the launch earns is waited for as a
//! condition there as it was here.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every router suite, and its compiled code has to stay
//! inside the link budget the merge gate measures for the x86-64 release: a binary that does not
//! link blocks every release, and a suite whose services are all linked by the crate that owns
//! the rule is where that reach is bought most cheaply.
//!
//! The file is left in place because the fixer tool set that writes it cannot remove a path;
//! `automod` declares it as an empty module, which runs no test and compiles to nothing. The
//! next change able to delete a path should delete it.
