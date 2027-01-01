// SPDX-License-Identifier: CC0-1.0

//! Amazon Personalize's published default-quota catalog.

use super::*;

/// The requests per second Amazon Personalize publishes its per-API rates at.
///
/// SOURCE: the recorded default-quota listing of `personalize`, which publishes every rate row
/// it states a figure for at this rate. It is held once here so a row of the class whose own
/// figure that evidence does not state carries the class's rate rather than a number chosen per
/// row, and such a row is replaced the moment its own figure can be sourced.
const PERSONALIZE_REQUEST_RATE: f64 = 1.0;

// The sentence Amazon Personalize publishes for a per-API REQUEST-RATE quota, with the
// operation it throttles named in it, is [`super::client_request_rate_description`]: the class
// wording this service shares with the other catalog that words a rate as the calls a client may
// make.
//
// SOURCE: the recorded default-quota listing of `personalize`, whose algorithm-read row is
// published with exactly that sentence around that operation's own name. It is the wording of
// the whole class, so that one constructor fills it and two rows of the class cannot drift apart.

/// One per-API REQUEST-RATE quota of Amazon Personalize: the requests per second it serves calls
/// of one operation at.
///
/// Every member of such a row but the operation's own name is the same across the class — the
/// name is `Rate of <Api> requests`, the rate is [`PERSONALIZE_REQUEST_RATE`], the window is one
/// second, the unit is the countable `None`, this service publishes the class as NOT adjustable
/// and describes it in the one sentence above — so one constructor fills them and two rows of
/// the class cannot drift apart, the way [`super::request_rate`] does for the services whose
/// rate rows word the same fact their own way.
///
/// The row publishes no usage series: the `AWS/Usage` series these calls are counted on is not
/// among the data available here, so a row of the class carries the members that are sourced
/// rather than a series another service's class is built with.
fn personalize_request_rate(code: &str, api_name: &str) -> QuotaRow {
    quota(
        format!("Rate of {api_name} requests"),
        PERSONALIZE_REQUEST_RATE,
    )
    .code(code)
    .period(1, "SECOND")
    .fixed()
    .describe(&client_request_rate_description(api_name))
}

/// Amazon Personalize's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `personalize` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code personalize` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` throttles which
/// operation, the rate published under it, its one-second window, its `None` unit, that the
/// class is published as NOT adjustable, the sentence the algorithm read is published with — the
/// form every rate row below is worded in ([`client_request_rate_description`]) — and the name and
/// limit of the TRAINING plane this service publishes beside those rates.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service's
/// catalog runs far past these rows, and the rest of it names no code this catalog can cite for
/// the operation it throttles — the throttled operation is what every member of a row of this
/// class is built from — so those rows are left to the default-quota-set gap rather than
/// published under a guessed operation.
pub(in crate::state) fn personalize_quotas() -> Vec<QuotaRow> {
    vec![
        // The SOLUTION VERSION this service trains, which is the one rate row whose own figure
        // the evidence does not state: it carries the rate the class is published at
        // ([`PERSONALIZE_REQUEST_RATE`]) rather than a number chosen here.
        personalize_request_rate("L-1B982452", "CreateSolutionVersion"),
        // The RECIPE and CAMPAIGN listings, the DATASET update, the ALGORITHM read and the EVENT
        // TRACKER write.
        personalize_request_rate("L-3A79BA38", "ListRecipes"),
        personalize_request_rate("L-76C4D7A9", "UpdateDataset"),
        personalize_request_rate("L-AE7FD4E5", "ListCampaigns"),
        personalize_request_rate("L-D1699476", "CreateEventTracker"),
        personalize_request_rate("L-D551DB19", "DescribeAlgorithm"),
        // The ACTION INTERACTIONS this service will train a model on: a COUNT of the records of
        // one dataset rather than a rate, so it publishes no window at all.
        // UNSOURCED MEMBERS: the recorded listing states this row's name and limit but neither
        // its adjustability nor a sentence for it, so it carries the adjustability this catalog
        // is published with throughout and no sentence at all — this service words no sentence
        // for a counted plane among the data available here, and the rate class's wording is
        // another shape's.
        quota("Number of action interactions for model training", 500_000_000.0)
            .code("L-E30A1A43")
            .fixed(),
    ]
}
