// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove what Amazon Personalize judges before it creates a filter or a solution — the
//! dataset group's RECORDS precondition, and the order `CreateFilter` answers its input, state
//! and grammar questions in — over the control plane (`personalize`), Amazon S3 and the
//! ingestion plane (`personalize-events`), while this crate's single integration-test target
//! links every service crate of this workspace, whose compiled code has to stay inside the link
//! budget the x86-64 release links under.
//!
//! All three of those services are a dependency or a dev-dependency of the crate that OWNS the
//! dataset group, so its own test target mounts them on one engine and every row of this suite
//! is read there, unchanged, at
//! `services/service-com-amazonaws-personalize-amazonpersonalize/tests/all/dataset_group_lifecycle/records_precondition.rs`.
