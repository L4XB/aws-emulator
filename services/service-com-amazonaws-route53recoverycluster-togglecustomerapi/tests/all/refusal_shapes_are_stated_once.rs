// SPDX-License-Identifier: CC0-1.0

//! Superseded file, intentionally empty.
//!
//! The rows it held — Route 53 ARC's cluster (data-plane) API stating each refusal reachable
//! from more than one of its operations ONCE, the safety-rule refusal both state updates
//! answer and the routing-control not-found refusal the read and both updates answer — are
//! read in this same target by [`crate::one_refusal_per_class`], which carries every one of
//! them and reads the fleet, the deployed rule and the refusal through this target's shared
//! harness (`tests/all/common.rs`) instead of a copy of it. So nothing is unasserted, and the
//! rows are not driven twice.
//!
//! The file is left without items because `automod` declares one module per `.rs` file under
//! `tests/all/`, and the fixer tool set that wrote it can write a file but not remove one; the
//! next change able to delete a file should delete it.
