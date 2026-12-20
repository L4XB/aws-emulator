// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of the lifecycle-hook
//! round trip, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! What it held: the two-launching-hook `CompleteLifecycleAction` round trip — how many hooks hold
//! one launch and in which order their actions are resolved — driven against the binary a client
//! starts.
//!
//! The rule — an instance taking a transition its group carries hooks for is parked in that
//! transition's wait state until EVERY outstanding action of that instance is resolved, one
//! `CompleteLifecycleAction` resolves only the action of the hook it names, a call addressing an
//! already-resolved action is refused with `ValidationError` and releases nothing, and the last
//! resolution admits the instance to `InService` — is spanned, row for row, by the Amazon EC2 Auto
//! Scaling crate's own suites in process, and the STARTED-binary channel for this family is pinned
//! beside this file by [`crate::asg_lifecycle_events_on_a_started_emulator`] and
//! [`crate::asg_suspended_launch_cycle_on_a_started_emulator`].
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a second driving of a rule its siblings already pin is the coverage that costs
//! that binary the most and buys the least, and a suite that STARTS the binary carries the
//! largest body of all. It is to be removed by any change that can delete a path. Its sibling
//! husks in this family (`asg_launch_events_filtered_by_group_name`,
//! `asg_launch_into_a_discovered_default_subnet`,
//! `asg_launch_rule_correction_over_a_zero_capacity_cycle` and the notification legs beside them)
//! were retired onto the same readers before it.
