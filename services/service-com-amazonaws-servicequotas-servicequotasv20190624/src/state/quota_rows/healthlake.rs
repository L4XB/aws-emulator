// SPDX-License-Identifier: CC0-1.0

//! AWS HealthLake's published default-quota catalog.

use super::*;

/// AWS HealthLake's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `healthlake` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code healthlake` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with and its limit.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs far past these two rows, and the rest of it names no code this
/// catalog can cite for the quota it names — the code is the only thing that says which
/// request rate or which plane a row is for — so those rows are left to the
/// default-quota-set gap rather than published under a code guessed at here.
///
/// The WINDOW AWS publishes these rates over is not among the data available here either,
/// so the rows publish none rather than one named in this file.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — the per-second rate of one
/// request plane — marked where it is built: a choice of this catalog rather than a
/// published fact, replaced the moment the row's own sentence can be sourced.
pub(in crate::state) fn healthlake_quotas() -> Vec<QuotaRow> {
    vec![
        // The ACCOUNT-wide rate of the synchronous conversion path, and the per-DATA-STORE
        // rate of the resource-validation path: two rates of this service's request planes,
        // each published under its own code.
        quota("Rate of ValidateResource requests per data store", 1000.0)
            .code("L-A7AC6F3E")
            .describe(
                "The maximum number of ValidateResource requests you can make per second per \
                 data store.",
            ),
        quota(
            "Rate of sync (real-time) conversion requests (TransformData) per account",
            1.0,
        )
        .code("L-E5116CDE")
        .describe(
            "The maximum number of sync (real-time) conversion requests (TransformData) you \
             can make per second in this account.",
        ),
    ]
}
