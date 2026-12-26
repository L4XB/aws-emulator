// SPDX-License-Identifier: CC0-1.0

//! Superseded file, intentionally empty.
//!
//! The rows it held — every operation of Route 53 ARC's cluster (data-plane) API stating the
//! store-unavailable refusal identically, and the same requests served once both planes hold
//! them — are read in this same target by [`crate::store_unavailable_refusal`], which carries
//! every one of them through this target's shared harness (`tests/all/common.rs`) instead of a
//! copy of it. So nothing is unasserted, and the rows are not driven twice.
//!
//! The file is left without items because `automod` declares one module per `.rs` file under
//! `tests/all/`, and the fixer tool set that wrote it can write a file but not remove one; the
//! next change able to delete a file should delete it.
