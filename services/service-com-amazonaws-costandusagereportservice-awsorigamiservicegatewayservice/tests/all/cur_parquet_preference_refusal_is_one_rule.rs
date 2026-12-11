// SPDX-License-Identifier: CC0-1.0

//! Moved out of this target.
//!
//! The suite that stood here needed the Cost and Usage Report Service alone, so it now
//! lives in that service's own crate, at
//! `services/service-com-amazonaws-costandusagereportservice-\
//! awsorigamiservicegatewayservice/tests/all/parquet_preference_refusal_is_one_rule.rs`,
//! where it runs unchanged. This target links every service crate, so a single-service
//! suite belongs in the crate it exercises: what it asserted is pinned there, and nothing
//! of it is pinned here.
//!
//! The file stays because it is a file under `tests/all/`, which this target declares one
//! module per; it holds no item, exactly as the other emptied files beside it do.
