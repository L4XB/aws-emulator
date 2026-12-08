// SPDX-License-Identifier: CC0-1.0

//! Amazon Inspector Classic's published default-quota catalog.

use super::*;

/// Amazon Inspector Classic's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `inspector` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code inspector` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with and its limit.
///
/// Every row is published under the `L-` code AWS mints for it, in the order that listing
/// publishes them: the assessment RUNS of the account, the instances of the runs that are
/// in progress, and the assessment TEMPLATES and TARGETS the account holds. All four are
/// counts of a plane of the account in a Region, which is the shape this service publishes
/// its whole catalog in.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — a counted plane of the account
/// in a Region — marked where it is built: a choice of this catalog rather than a published
/// fact, replaced the moment the row's own sentence can be sourced.
pub(in crate::state) fn inspector_quotas() -> Vec<QuotaRow> {
    // Every row of this catalog counts one plane of the account in a Region, so the
    // sentence of the class is built once here with the counted phrase of the row.
    let counted_plane = |code: &str, name: &str, counted: &str, value: f64| {
        quota(name, value).code(code).describe(&format!(
            "The maximum number of {counted} in this account in the current Region."
        ))
    };
    vec![
        counted_plane("L-12943E2F", "Assessment runs", "assessment runs", 50_000.0),
        counted_plane(
            "L-6750F872",
            "Instances in running assessments",
            "instances in running assessments",
            500.0,
        ),
        counted_plane(
            "L-7A3AEC10",
            "Assessment Templates",
            "assessment templates",
            500.0,
        ),
        counted_plane(
            "L-E1AFB5F4",
            "Assessment Targets",
            "assessment targets",
            50.0,
        ),
    ]
}
