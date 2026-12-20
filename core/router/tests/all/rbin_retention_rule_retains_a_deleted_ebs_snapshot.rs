// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the SAME rule as the EC2 crate's own Recycle Bin suites — that a delete of an EBS
//! snapshot is decided by the retention rules the account holds in the Region the delete was
//! signed for, so a covered delete retains the snapshot in the bin for that rule's period and
//! can be restored while it is resident, and a delete no rule covers is permanent — over a
//! second table of that rule. Its eight rows (a tag-level rule the snapshot's pair matches, one
//! it does not, a Region-level rule at the longest published period, a Region-level rule whose
//! exclusion tag the snapshot carries, one whose exclusion tag it does not, a rule for another
//! resource type, a rule another Region holds, and an account holding no rule at all) are row
//! for row the table of
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/snapshots_in_recycle_bin.rs`
//! (`a_delete_a_retention_rule_covers_retains_the_snapshot_in_the_recycle_bin`), with the
//! pair-matching half in that crate's `snapshot_retention_rule_tag_matching.rs` and the
//! same two services mounted on ONE engine by its shared `rbin_retention_rules` harness —
//! exactly as `core/router/src/lib.rs` mounts them — so nothing of the pairing is read here
//! that is not read there. The one row that table does not carry, an account holding no
//! retention rule at all, is read in full by that crate's `copy_snapshot_notification_rule.rs`:
//! it deletes a snapshot under an account holding no rule and holds that delete to being
//! permanent on every leg this suite did — `DescribeSnapshots` refuses the snapshot,
//! `ListSnapshotsInRecycleBin` reports nothing, and `RestoreSnapshotFromRecycleBin` is refused
//! for it.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second suite of
//! one rule is that budget spent twice.
