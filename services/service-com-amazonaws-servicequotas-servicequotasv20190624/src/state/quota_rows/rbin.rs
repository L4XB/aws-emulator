// SPDX-License-Identifier: CC0-1.0

//! Amazon Recycle Bin's published default-quota catalog.

use super::*;

/// Amazon Recycle Bin's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `rbin` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code rbin` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that both planes are
/// published as NOT adjustable and the sentence each is published with — the counted-plane form
/// ([`maximum_number_phrase`]) closed with a full stop, around that row's own plane.
pub(in crate::state) fn rbin_quotas() -> Vec<QuotaRow> {
    vec![
        // The RULE plane of the Region, and the TAG plane of ONE rule.
        quota("Rules per Region", 250.0)
            .code("L-629917A2")
            .fixed()
            .describe(&format!("{}.", maximum_number_phrase("rules per Region"))),
        quota("Tags per rule", 50.0)
            .code("L-BCC6359E")
            .fixed()
            .describe(&format!("{}.", maximum_number_phrase("tags per rule"))),
    ]
}
