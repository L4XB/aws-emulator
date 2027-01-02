// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the rule, as
//! `services/service-com-amazonaws-omics-omics/tests/all/container_registry_map_published_ecr_destination.rs`.
//!
//! Every call it made reached AWS HealthOmics or the Amazon ECR registry a destination image is
//! composed on, and Amazon ECR is the HealthOmics crate's own dependency — its registry map
//! reads the registries that service publishes — so both halves of the hand-off are mounted in
//! that crate's own test target and it needed no service this crate alone assembles.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
