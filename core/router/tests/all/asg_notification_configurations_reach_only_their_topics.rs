// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the VPC-placed driving of an Auto Scaling group's
//! notification configurations, kept because `automod` declares one module per `.rs` file
//! under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a group at `DesiredCapacity` 0 in a VPC subnet, launching from the image a
//! published `ssm` alias resolves to, whose `PutNotificationConfiguration` published
//! `autoscaling:TEST_NOTIFICATION`, `EC2_INSTANCE_LAUNCH` and `EC2_INSTANCE_TERMINATE` onto
//! the topic it named and onto a second, unconfigured topic of the same group never — beside
//! the read-back of the stored (topic, type) pairs and their one-at-a-time delete.
//!
//! Where the rule stays pinned, as this suite's own header stated before it was retired:
//! [`crate::autoscaling_notification_reaches_its_subscribed_queue`] pins the SAME rule — each
//! event type a configuration names published onto the topic it names, naming the instance
//! that moved and the activity that moved it — for a group placed by Availability Zone and
//! created already at capacity, and owns the wire plumbing this file read rather than holding
//! a second copy. What is NOT retained, stated plainly: the VPC-subnet topology, the
//! unconfigured second topic that made the "and no other topic" half observable, and the
//! read-back and one-pair-at-a-time delete of the configurations themselves.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A second topology driven
//! through a rule a sibling already pins is where that reach is bought most cheaply. The
//! fixer tool set that wrote this can write a file but not remove one; the next change able
//! to delete a path should delete it.
