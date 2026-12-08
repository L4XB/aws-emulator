// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Greengrass's published default-quota catalog.

use super::*;

/// AWS IoT Greengrass's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `greengrass` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code greengrass` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit and the unit it is measured in.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// this service's published catalog names no code this catalog can cite for the quota it
/// names, so those rows are left to the default-quota-set gap rather than published under
/// another quota's code.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — a counted plane of the account,
/// a length counted in characters and a document size measured in megabytes — marked where
/// it is built: a choice of this catalog rather than a published fact, replaced the moment
/// the row's own sentence can be sourced.
pub(in crate::state) fn greengrass_quotas() -> Vec<QuotaRow> {
    vec![
        // The COMPONENT plane of the account: a count of the components the service holds,
        // which the recorded listing of this code publishes as a hard limit.
        quota("Components", 5000.0)
            .code("L-4676BC3D")
            .fixed()
            .describe("The maximum number of components in this account in the current Region."),
        // The LENGTH a core device's thing name may run to, and the SIZE a deployment
        // document may reach with large configuration support. Both are limits of the
        // service's own formats rather than allowances of the account, which is what
        // `Unit` `Megabytes` on the second one reports: the recorded listing publishes it
        // measured in megabytes rather than counted.
        quota("Core device thing name length", 124.0)
            .code("L-AB912DF1")
            .describe("The maximum number of characters in a core device thing name."),
        quota(
            "Deployment document size (with large configuration support)",
            6.0,
        )
        .code("L-B4267AEE")
        .unit("Megabytes")
        .describe(
            "The maximum size of a deployment document when large configuration support is \
             enabled.",
        ),
    ]
}
