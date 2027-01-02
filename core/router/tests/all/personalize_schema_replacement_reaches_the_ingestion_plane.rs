// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a dataset's schema REPLACEMENT is the schema the next metadata put is
//! judged against, and that a replacement dropping a column the dataset has is refused and moves
//! neither plane — over TWO services, the control plane (`personalize`) and the ingestion plane
//! (`personalize-events`), while this crate's single integration-test target links every service
//! crate of this workspace, whose compiled code has to stay inside the link budget the x86-64
//! release links under.
//!
//! The control plane's own test target mounts both planes on one engine (it depends on the
//! ingestion crate), so every case of it is read there, unchanged, at
//! `services/service-com-amazonaws-personalize-amazonpersonalize/tests/all/dataset_group_lifecycle/schema_replacement_reaches_ingestion.rs`.
