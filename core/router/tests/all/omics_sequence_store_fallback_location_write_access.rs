// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the rule, as
//! `services/service-com-amazonaws-omics-omics/tests/all/sequence_store_fallback_location_write_access.rs`.
//!
//! Every call it made reached AWS HealthOmics or the Amazon S3 that holds the destination bucket
//! and its policy — and that object store is already mounted by the HealthOmics crate's own
//! suites, the ones that read what a run leaves at its output location — so both halves of the
//! hand-off are driven in that crate's own test target and the suite needed no service this
//! crate alone assembles.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
