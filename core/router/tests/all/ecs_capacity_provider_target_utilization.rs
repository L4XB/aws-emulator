// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the managed-scaling target the OWNING crate pins
//! over a wider table, on the same three services over one engine.
//!
//! What it held: the utilization a capacity provider's managed scaling may be asked to hold its
//! Auto Scaling group at — `ManagedScaling$targetCapacity` is a percentage, "the specified value
//! must be greater than `0` and less than or equal to `100`", so a `CreateCapacityProvider` or
//! `UpdateCapacityProvider` naming a value outside that range is refused with HTTP 400, the error
//! code `ClientException` and the fixed sentence that states the bounds, and nothing is written,
//! while a value inside it is stored and reported back and a request naming none leaves the
//! provider at the documented default.
//!
//! Who holds that rule now: the Amazon ECS crate's own
//! `tests/all/managed_scaling_wiring_tracks_its_target.rs`, whose rows span each published bound,
//! the member left out so its default stands, values one step and far past each side of the range,
//! and BOTH operations that carry one — and which reads the refusal's aftermath through the same
//! three services over one engine (Amazon EC2 Auto Scaling for the group and its policy,
//! CloudWatch for the scale-out alarm), so the cross-service agreement this suite existed for is
//! read there too. `tests/all/managed_scaling_wiring_on_a_group_that_launches_nothing.rs` and
//! `tests/all/managed_scaling_alarm_read_through_cloudwatch.rs` beside it read the same sentence
//! over their own estates.
//!
//! Why the suite is gone and this file stays: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release, so no fix of any kind can land while this binary is over. A second driving of a
//! rule the owning crate already pins over a wider table, on the same service set, is what that
//! budget buys least with. `automod` declares one module per `.rs` file under `tests/all/`, so the
//! file stays and declares nothing; the next change that can delete a path should remove it.
