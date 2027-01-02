// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the ONE activation instant a filter has — the inference plane applies it exactly
//! when the control plane reports it `ACTIVE`, and answers a reference it cannot resolve to an
//! ACTIVE filter with `<arn> does not exist or is not active yet.` — over the control plane, the
//! inference plane and the ingestion plane, while this crate's single integration-test target
//! links every service crate of this workspace, whose compiled code has to stay inside the link
//! budget the x86-64 release links under.
//!
//! All three of those services are dependencies of the crate that MINTS the filter, so its own
//! test target mounts them on one engine and every row of this suite is read there, unchanged,
//! at
//! `services/service-com-amazonaws-personalize-amazonpersonalize/tests/all/dataset_group_lifecycle/filter_activation.rs`.
