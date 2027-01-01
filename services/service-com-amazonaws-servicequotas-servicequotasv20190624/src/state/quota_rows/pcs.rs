// SPDX-License-Identifier: CC0-1.0

//! AWS Parallel Computing Service's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this service's resource counts under, which is the `Service`
/// dimension of its metered row.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `ResourceCount` metric the recorded
/// default-quota listing of `pcs` carries on its cluster plane. It is the service's `AWS/Usage`
/// DISPLAY name (see [`aws_usage_metric`]), which for this service is the short product
/// abbreviation rather than the longer name its inventory entry registers.
const PCS_USAGE_SERVICE: &str = "PCS";

/// AWS Parallel Computing Service's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `pcs` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code pcs` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` the quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that it is published as
/// adjustable, and the `AWS/Usage` resource count and five-minute window its usage is published
/// over.
///
/// The sentence this service publishes under this code is the counted-plane form
/// ([`maximum_number_phrase`]) closed with a full stop, around the plane counted and the REGION
/// it is counted in — shorter than the sentence a metered count of a plane in use usually carries
/// ([`resource_count_plane`], which names the account as well), so the row states its own
/// sentence over the one its class constructor fills in.
///
/// This service's catalog runs past this row, and the rest of it names no code this catalog can
/// cite for the quota it publishes, so those rows are left to the default-quota-set gap rather
/// than published under a guessed binding.
pub(in crate::state) fn pcs_quotas() -> Vec<QuotaRow> {
    vec![
        // The CLUSTER plane of the account: a count of RESOURCES, so it is metered by that
        // plane's own `AWS/Usage` resource count and carries the window those counts are
        // published over rather than a rate window.
        resource_count_plane(
            "L-0ADE95E3",
            "Clusters",
            5.0,
            PCS_USAGE_SERVICE,
            "Cluster",
            "clusters",
        )
        // SOURCE: the recorded default-quota listing of `pcs`, which publishes this row's
        // sentence as the counted plane and the Region it is counted in, and nothing else.
        .describe(&format!("{}.", maximum_number_phrase("clusters per Region"))),
    ]
}
