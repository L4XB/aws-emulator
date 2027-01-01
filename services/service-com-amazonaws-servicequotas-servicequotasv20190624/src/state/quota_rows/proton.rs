// SPDX-License-Identifier: CC0-1.0

//! AWS Proton's published default-quota catalog.

use super::*;

/// The allowance AWS Proton publishes for a plane counted for the ACCOUNT.
///
/// SOURCE: the recorded default-quota listing of `proton`, which publishes the service,
/// template, component, template-version and environment planes at this figure. It is held once
/// here so a row of that class whose own figure that evidence does not state carries the
/// allowance this service publishes for the class rather than a number chosen per row, and such
/// a row is replaced the moment its own figure can be sourced.
const PROTON_ACCOUNT_PLANE: f64 = 1000.0;

/// One plane of AWS Proton's catalog: the resources of one kind an account, a service or a
/// template may hold.
///
/// Every member of such a row but the plane's own name and its allowance is the same across this
/// catalog — the unit is the countable `None`, the class is published as adjustable and counted
/// per Region over no window at all, and the sentence is [`maximum_number_of`], `Maximum number
/// of <the plane the row counts>` with no closing stop — so one constructor fills them and two
/// rows of the class cannot drift apart. The plane the sentence states is the row's OWN name in
/// the case a sentence states it in ([`lower_cased`]), so the name and the sentence cannot name
/// two different planes.
///
/// SOURCE: the recorded default-quota listing of `proton`, which publishes the per-service
/// instance plane with exactly that sentence around that row's own counted phrase — the form it
/// shares with the other catalog that opens its sentences with the maximum itself.
fn proton_plane(code: &str, quota_name: &str, limit: f64) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .describe(&maximum_number_of(&lower_cased(quota_name)))
}

/// AWS Proton's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `proton` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code proton` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that every plane of this
/// catalog is published as adjustable and counted per Region, and the sentence the per-service
/// instance plane is published with — the form every row below is worded in
/// ([`proton_plane`]).
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service's
/// catalog runs past these rows, and the rest of it names no code this catalog can cite for the
/// quota it publishes, so those rows are left to the default-quota-set gap rather than published
/// under a guessed binding: a code identifies ONE quota, and a row bound to a code AWS publishes
/// another quota under would misstate that quota's limit.
pub(in crate::state) fn proton_quotas() -> Vec<QuotaRow> {
    vec![
        // The SERVICE plane of the account, and the TEMPLATE planes beside it: the templates of
        // the account and the versions of ONE template, all counted at the same allowance.
        proton_plane("L-1C8983C3", "Services per account", PROTON_ACCOUNT_PLANE),
        // The ENVIRONMENT plane of the account, counted at that same allowance.
        proton_plane("L-37A692EA", "Environments per account", PROTON_ACCOUNT_PLANE),
        proton_plane("L-405DC02B", "Templates per account", PROTON_ACCOUNT_PLANE),
        // The CONNECTION plane of one environment account.
        // UNSOURCED MEMBER: the recorded listing states this code's quota but no figure of its
        // own for it, so the row carries the allowance this service publishes for its counted
        // planes ([`PROTON_ACCOUNT_PLANE`]) rather than a number chosen here.
        proton_plane(
            "L-6CC8209C",
            "Environment account connections per environment account",
            PROTON_ACCOUNT_PLANE,
        ),
        // The COMPONENT plane of the account, counted at that same allowance.
        proton_plane("L-8FBB60E3", "Components per account", PROTON_ACCOUNT_PLANE),
        proton_plane(
            "L-A1B6A95A",
            "Template versions per template",
            PROTON_ACCOUNT_PLANE,
        ),
        // The INSTANCE plane of ONE service, which this service publishes far below the planes
        // counted for the whole account, and the one row of this catalog whose own sentence is
        // sourced.
        proton_plane("L-E8182F7E", "Service instances per service", 20.0),
    ]
}
