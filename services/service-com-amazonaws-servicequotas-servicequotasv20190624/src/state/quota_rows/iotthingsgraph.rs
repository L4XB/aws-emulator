// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Things Graph's published default-quota catalog.

use super::*;

/// AWS IoT Things Graph's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotthingsgraph` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iotthingsgraph`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit and — for the
/// transactions-per-second row — the window it publishes.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service
/// publishes one TPS row per API operation beside its namespace planes, and the code is the
/// only thing that says which operation a row is for, so the rows whose code no source
/// available here names are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — the entity plane of one
/// namespace, and the transactions per second one operation serves — marked where it is
/// built: a choice of this catalog rather than a published fact, replaced the moment the
/// row's own sentence can be sourced.
pub(in crate::state) fn iotthingsgraph_quotas() -> Vec<QuotaRow> {
    vec![
        // The ENTITY plane of one namespace: a count of what the namespace holds.
        quota("Total entities in a namespace", 500.0)
            .code("L-1241A2A2")
            .describe("The maximum number of entities in a namespace."),
        // The transactions per second one API operation serves, published over the
        // one-second window the recorded listing states for the row.
        quota("TPS limit for SearchSystemInstance", 10.0)
            .code("L-A7E96D49")
            .period(1, "SECOND")
            .describe(
                "The maximum number of transactions per second for SearchSystemInstance.",
            ),
    ]
}
