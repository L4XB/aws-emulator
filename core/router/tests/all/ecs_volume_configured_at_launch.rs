// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: every row it held is driven in the crate that OWNS the rule,
//! whose own test target links the two services those rows need.
//!
//! What it held — a volume a task definition declares `configuredAtLaunch` is configured by the
//! LAUNCH, matched by name, so a launch that configures nothing for it (or names no such volume) is
//! refused and places nothing, and one that carries it is launched with a real Amazon EBS volume of
//! the account, tagged as the configuration asked, attached to the task Amazon ECS created it for
//! and reported on that task as an `AmazonElasticBlockStorage` attachment — now lives, row for row,
//! in
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/managed_ebs_volume_configured_at_launch.rs`:
//! the same ten refusal rows with their whole sentences, the same five accepted rows, and the same
//! reads of the volume through Amazon EC2's own `DescribeVolumes` (its size, type, zone, tags and
//! the attachment naming the task and the owning service principal). The Amazon EC2 service is a
//! dependency of that crate, so its test target mounts Amazon ECS and Amazon EC2 on one engine
//! exactly as this file did, and every id asserted on is still one of the two minted.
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
