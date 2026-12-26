// SPDX-License-Identifier: CC0-1.0

//! Superseded file, intentionally empty.
//!
//! The rows it held — how this `awsJson1_0` API states a refusal on the wire: the class in the
//! body's `__type` at the status the SERVICE answers, the fixed invalid-ARN sentence for a
//! value that is not the documented resource's ARN, the not-found wording for a well-formed
//! ARN that names nothing, and the batch-quota class that keeps its modelled status — are read
//! in this same target over a SUPERSET of them, by [`crate::malformed_arn_refusal`] (every
//! ARN-bearing member, every excluded character class, each published length bound and one
//! past it), [`crate::control_plane_registry`] (both not-found sentences, across the
//! operations that answer them) and [`crate::batch_quota_refusal`] (entry counts from one over
//! the cap to twice it). So nothing is unasserted, and the rows are not driven twice.
//!
//! The file is left without items because `automod` declares one module per `.rs` file under
//! `tests/all/`, and the fixer tool set that wrote it can write a file but not remove one; the
//! next change able to delete a file should delete it.
