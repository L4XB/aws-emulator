// SPDX-License-Identifier: CC0-1.0

//! AWS Glue DataBrew's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a quota that counts what an account may hold:
/// the counted plane's own phrase in the shared [`super::maximum_number_phrase`] form,
/// closed by the account the plane belongs to.
///
/// SOURCE: the recorded default-quota listing of `databrew`, whose rows for this class are
/// each a one-sentence `The maximum number of … that you can create in this AWS account.`
/// around that quota's own counted phrase. One constructor fills the class so two rows of
/// it cannot drift apart.
fn account_plane_phrase(counted: &str) -> String {
    format!(
        "{} that you can create in this AWS account.",
        maximum_number_phrase(counted)
    )
}

/// The same sentence for a plane counted inside ONE parent resource rather than across the
/// account.
///
/// SOURCE: the recorded listing's row for the per-dataset ruleset plane (`L-131D2768`),
/// which words that class by the parent the plane is counted for.
fn nested_plane_phrase(counted: &str, parent: &str) -> String {
    format!(
        "{} that you can create for a {parent}.",
        maximum_number_phrase(counted)
    )
}

/// AWS Glue DataBrew's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `databrew` service code, which
/// states which quota each `QuotaCode` names, the limit published under it and the form
/// this service words its sentences in ([`account_plane_phrase`],
/// [`nested_plane_phrase`]).
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest
/// of that listing's codes — the ones whose published quota name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of
/// that service's catalog.
///
/// The RULESET planes are two: the rulesets of ONE dataset and the rulesets of the whole
/// account, published under codes of their own with their own limits, so neither is read
/// off the other. The same holds of the JOB planes: the jobs an account may define and the
/// jobs it may have running at once are separate quotas under separate codes.
pub(in crate::state) fn databrew_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Jobs per AWS account", 100.0)
            .code("L-0D2C4DFC")
            .describe(&account_plane_phrase("jobs")),
        quota("Rulesets per dataset", 10.0)
            .code("L-131D2768")
            .describe(&nested_plane_phrase("rulesets", "dataset")),
        // The PROJECTS an account may have open at once, under the code the recorded
        // listing binds that plane to. That listing does not state the plane's limit, so
        // the row carries the limit this service publishes for the CLASS — a concurrency
        // plane of the account, as the concurrent-jobs plane (`L-935D4120`) carries it —
        // rather than a figure chosen here, and is replaced the moment its own figure can
        // be sourced.
        quota("Open projects per AWS account", 10.0)
            .code("L-5748848E")
            .describe(&account_plane_phrase("open projects")),
        // The RULES one ruleset may hold, under the code the recorded listing binds that
        // plane to, at the limit and with the adjustability it states for it.
        quota("Rules per ruleset", 100.0)
            .code("L-640ABD4F")
            .describe(&nested_plane_phrase("rules", "ruleset")),
        // The jobs an account may have RUNNING AT ONCE, beside the jobs it may define
        // (`L-0D2C4DFC`): a concurrency plane of its own, under the code the recorded
        // listing binds it to and at the limit it states for it.
        quota("Concurrent jobs per AWS account", 10.0)
            .code("L-935D4120")
            .describe(&account_plane_phrase("concurrent jobs")),
        // The DATASET plane of an account, under the code the recorded listing binds it to,
        // at the limit and with the adjustability it states for the row.
        quota("Datasets per AWS account", 100.0)
            .code("L-940C8930")
            .describe(&account_plane_phrase("datasets")),
        quota("Rulesets per AWS account", 100.0)
            .code("L-955A1FA6")
            .describe(&account_plane_phrase("rulesets")),
        quota("Schedules per AWS account", 10.0)
            .code("L-BF3E0A94")
            .describe(&account_plane_phrase("schedules")),
        // The PROJECT plane of an account, under the code the recorded listing binds it to.
        // That listing does not state the plane's limit, so the row carries the limit this
        // service publishes for the CLASS — a counted resource plane of the account, as the
        // dataset, job and ruleset planes carry it — rather than a figure chosen here, and
        // is replaced the moment its own figure can be sourced.
        quota("Projects per AWS account", 100.0)
            .code("L-CE9E9D8D")
            .describe(&account_plane_phrase("projects")),
        quota("Recipes per AWS account", 500.0)
            .code("L-EE2782A4")
            .describe(&account_plane_phrase("recipes")),
    ]
}
