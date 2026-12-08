// SPDX-License-Identifier: CC0-1.0

//! Amazon Managed Grafana's published default-quota catalog.

use super::*;

/// Amazon Managed Grafana's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `grafana` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code grafana` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit, its adjustability and — for the
/// rate row — the window it publishes.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// this service's published catalog names no code this catalog can cite for the quota it
/// names, so those rows are left to the default-quota-set gap rather than published under a
/// code this catalog would be guessing at: a code identifies ONE quota, and a row published
/// under another quota's code resolves a limit AWS never published there.
///
/// This service publishes its API rate quotas as NOT adjustable, which the recorded
/// default-quota listing of this code states for the rate row below.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — the counted plane of an account
/// in a Region, and the per-second rate of one API operation — marked where it is built: a
/// choice of this catalog rather than a published fact, replaced the moment the row's own
/// sentence can be sourced.
pub(in crate::state) fn grafana_quotas() -> Vec<QuotaRow> {
    vec![
        // The WORKSPACE plane of the account, which this service publishes as adjustable.
        quota("Number of workspaces", 5.0)
            .code("L-2C2D5119")
            .describe("The maximum number of workspaces in this account in the current Region."),
        // The request RATE of one of this service's API operations: so many per second,
        // which is the window the recorded listing states for the row, and published as a
        // hard limit as that listing states. The `AWS/Usage` series its usage is read from
        // is not among the data available here, so the row publishes no usage metric rather
        // than one named here.
        quota("Rate of UpdateWorkspaceAuthentication requests", 1.0)
            .code("L-6A33FFDD")
            .fixed()
            .period(1, "SECOND")
            .describe(&request_rate_description("UpdateWorkspaceAuthentication")),
    ]
}
