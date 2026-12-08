// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Internet Monitor's published default-quota catalog.

use super::*;

/// Amazon CloudWatch Internet Monitor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `internetmonitor` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// internetmonitor` reports), and the recorded default-quota listing of that code for which
/// `QuotaCode` each quota is published under, the name AWS words it with and its limit.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. A row of
/// this service's catalog whose code no source available here names is left to the
/// default-quota-set gap rather than published under another quota's code.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — a retention counted in days,
/// and the counted planes of the account and of one monitor — marked where it is built: a
/// choice of this catalog rather than a published fact, replaced the moment the row's own
/// sentence can be sourced.
pub(in crate::state) fn internetmonitor_quotas() -> Vec<QuotaRow> {
    vec![
        // The DAYS a health event is retained for, which is a retention rather than a
        // count — this service publishes it counted in days, so the row is published with
        // the countable `None` unit the recorded listing carries for it.
        quota("Days that health events are retained", 400.0)
            .code("L-4C7E946E")
            .describe("The maximum number of days that health events are retained."),
        // The MONITOR plane of the account in a Region, and the resources ONE monitor may
        // watch.
        quota("Monitors per account per AWS Region", 50.0)
            .code("L-99A570F6")
            .describe("The maximum number of monitors per account per AWS Region."),
        quota("Resources per monitor", 50.0)
            .code("L-D43DFC35")
            .describe("The maximum number of resources per monitor."),
    ]
}
