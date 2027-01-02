// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the Personalize ingestion hand-off — the control plane (`personalize`) mints a
//! target, the data plane (`personalize-events`) ingests into it, a delete un-records it and a
//! target no create minted is refused as an input fault — and mounted those TWO services and
//! nothing else, while this crate's single integration-test target links every service crate of
//! this workspace, whose compiled code has to stay inside the link budget the x86-64 release
//! links under.
//!
//! The control plane's own test target mounts both planes on one engine (it depends on the
//! ingestion crate), so every row of it is read there, unchanged, at
//! `services/service-com-amazonaws-personalize-amazonpersonalize/tests/all/dataset_group_lifecycle/ingestion_targets.rs`.
