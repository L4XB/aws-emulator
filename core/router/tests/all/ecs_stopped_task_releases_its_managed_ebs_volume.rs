// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: every row it held is driven in the crate that OWNS the rule,
//! whose own test target links the two services those rows need.
//!
//! What it held — the Amazon EBS volume an Amazon ECS launch configured at launch is managed for the
//! life of the task it was created for: `in-use` and attached to that task while it runs, deleted
//! from the account once the task is `STOPPED` unless the launch asked for it to be kept, in which
//! case it is left in the account attached to nothing — now lives, row for row, in
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/stopped_task_releases_its_managed_ebs_volume.rs`:
//! the same four rows (no termination policy, an explicit `true`, an explicit `false`, and a task
//! whose own essential container ends), the same reads of the volume through Amazon EC2's own
//! `DescribeVolumes` — its state, its attachment to the task, and the `InvalidVolume.NotFound`
//! refusal with the sentence naming the volume once the account no longer holds it — and the same
//! internet-gateway route that lets the task's image be fetched. The Amazon EC2 service is a
//! dependency of that crate, so its test target mounts Amazon ECS and Amazon EC2 on one engine
//! exactly as this file did.
//!
//! It is moved rather than kept because this crate's one integration-test target links every service
//! crate of the workspace and every router suite, and its compiled code has to stay inside the link
//! budget the merge gate measures for the x86-64 release: a binary that does not link blocks every
//! release, and a suite whose services are all linked by the crate that owns the rule is where that
//! reach is bought most cheaply.
//!
//! The file is left in place because the fixer tool set that writes it cannot remove a path;
//! `automod` declares it as an empty module, which runs no test and compiles to nothing. The next
//! change able to delete a path should delete it.
