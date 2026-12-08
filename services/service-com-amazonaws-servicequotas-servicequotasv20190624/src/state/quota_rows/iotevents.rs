// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Events's published default-quota catalog.

use super::*;

/// AWS IoT Events's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotevents` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iotevents` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with and its limit.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs far past these two rows, and the rest of it names no code this
/// catalog can cite for the quota it names, so those rows are left to the
/// default-quota-set gap rather than published under another quota's code.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — a counted plane of the account,
/// and a count of what one alarm model's action may name — marked where it is built: a
/// choice of this catalog rather than a published fact, replaced the moment the row's own
/// sentence can be sourced.
pub(in crate::state) fn iotevents_quotas() -> Vec<QuotaRow> {
    vec![
        // The DETECTOR MODEL plane of the account, and the recipients ONE notification
        // action of an alarm model may name.
        quota("Detector models", 50.0)
            .code("L-279A67DA")
            .describe(
                "The maximum number of detector models in this account in the current Region.",
            ),
        quota(
            "Maximum number of recipients per notification action in an alarm model",
            10.0,
        )
        .code("L-DE2C2CBE")
        .describe(
            "The maximum number of recipients per notification action in an alarm model.",
        ),
    ]
}
