// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a metadata record's `properties` are judged against the COLUMNS of the
//! schema the control plane holds for the dataset the put names — the missing-attribute and
//! type-mismatch refusals, the documented string form of a typed column, and the batch refused
//! whole — and mounted TWO services, the control plane (`personalize`) and the ingestion plane
//! (`personalize-events`), while this crate's single integration-test target links every service
//! crate of this workspace, whose compiled code has to stay inside the link budget the x86-64
//! release links under.
//!
//! The control plane's own test target mounts both planes on one engine (it depends on the
//! ingestion crate), so every row of it is read there, unchanged, at
//! `services/service-com-amazonaws-personalize-amazonpersonalize/tests/all/dataset_group_lifecycle/metadata_properties.rs`.
