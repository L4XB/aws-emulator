// SPDX-License-Identifier: CC0-1.0

//! AWS IoT TwinMaker's published default-quota catalog.

use super::*;

/// AWS IoT TwinMaker's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iottwinmaker` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iottwinmaker`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with and its limit.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// this service's published catalog names no code this catalog can cite for the quota it
/// names, so those rows are left to the default-quota-set gap rather than published under
/// another quota's code.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — the counted planes of the
/// account in a Region and of one workspace — marked where it is built: a choice of this
/// catalog rather than a published fact, replaced the moment the row's own sentence can be
/// sourced.
pub(in crate::state) fn iottwinmaker_quotas() -> Vec<QuotaRow> {
    vec![
        // The WORKSPACE plane of the account in a Region, and the entities ONE workspace
        // may hold.
        quota("Workspaces in this account in the current Region", 15.0)
            .code("L-3BCB51AD")
            .describe(
                "The maximum number of workspaces in this account in the current Region.",
            ),
        quota("Entities per workspace", 50_000.0)
            .code("L-ADB4D9B9")
            .describe("The maximum number of entities per workspace."),
    ]
}
