// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Core Device Advisor's published default-quota catalog.

use super::*;

/// AWS IoT Core Device Advisor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotdeviceadvisor` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// iotdeviceadvisor` reports), and the recorded default-quota listing of that code for
/// which `QuotaCode` each quota is published under, the name AWS words it with, its limit
/// and the unit it is measured in.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs past these two rows, and the rest of it names no code this
/// catalog can cite for the quota it names, so those rows are left to the
/// default-quota-set gap rather than published under a code guessed at here.
///
/// The sentence AWS publishes under each of these codes is not among the data available
/// here, so each row carries the wording of its own CLASS — an execution time measured in
/// seconds, and the connection plane of one client id — marked where it is built: a choice
/// of this catalog rather than a published fact, replaced the moment the row's own sentence
/// can be sourced.
pub(in crate::state) fn iotdeviceadvisor_quotas() -> Vec<QuotaRow> {
    vec![
        // How long ONE test case may run for, which this service publishes MEASURED in
        // seconds rather than counted — the unit the recorded listing carries for it.
        quota("Test case execution time", 10_800.0)
            .code("L-3F694CF6")
            .unit("Seconds")
            .describe("The maximum execution time of a test case, in seconds."),
        // The MQTT connection plane of one client id: the CONNECT requests it may make.
        quota("MQTT CONNECT requests per client ID", 1.0)
            .code("L-A93693EE")
            .describe("The maximum number of MQTT CONNECT requests per client ID."),
    ]
}
