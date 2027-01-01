// SPDX-License-Identifier: CC0-1.0

//! AWS re:Post Private's published default-quota catalog.

use super::*;

/// The requests per second AWS re:Post Private publishes for the TAG write of a space and for
/// the space listing.
///
/// SOURCE: the recorded default-quota listing of `repostspace`, which publishes the steady rate
/// of the tag write and the token refill rate of the tag write and of the space listing at this
/// figure.
const REPOSTSPACE_TAG_RATE: f64 = 10.0;

/// The requests per second AWS re:Post Private publishes for the TOKEN REFILL of an operation
/// whose own figure is not sourced.
///
/// SOURCE: the recorded default-quota listing of `repostspace`, which publishes the token refill
/// rate of the tag write and of the space listing at [`REPOSTSPACE_TAG_RATE`] — the figure the
/// refill rows it states one for carry. A refill row whose own figure that evidence does not
/// state carries it rather than a number chosen per row, and is replaced the moment its own
/// figure can be sourced.
const REPOSTSPACE_REFILL_RATE: f64 = REPOSTSPACE_TAG_RATE;

/// The requests per second AWS re:Post Private publishes for the steady rate of its ADMIN plane.
///
/// SOURCE: the recorded default-quota listing of `repostspace`, which publishes the steady rate
/// of the admin registration at this figure.
const REPOSTSPACE_ADMIN_RATE: f64 = 100.0;

/// One per-API rate quota of AWS re:Post Private: the requests per second it serves calls of one
/// operation at, under the name and the sentence this service publishes that plane with.
///
/// This service publishes TWO rate planes per operation — the steady rate of its requests and the
/// rate the operation's token bucket refills at — and every member of such a row but the plane's
/// own phrase and the rate is the same across both: the window is one second, the unit is the
/// countable `None`, the class is published as NOT adjustable and the sentence names the
/// operation whose throttle the row states, the plane that throttle is counted on and the second
/// it is counted over. So one constructor fills them and two rows of the class cannot drift
/// apart, the way [`super::request_rate`] does for the services whose rate rows word the same
/// fact their own way.
///
/// `throttled_plane` is the plane as the sentence words it — `throttle token refill rate per
/// second` for the bucket's refill, `throttle rate per second` for the steady rate it serves.
///
/// The row publishes no usage series: the `AWS/Usage` series these calls are counted on is not
/// among the data available here, so a row of the class carries the members that are sourced
/// rather than a series another service's class is built with.
fn repostspace_plane(
    code: &str,
    quota_name: &str,
    api_name: &str,
    throttled_plane: &str,
    per_second: f64,
) -> QuotaRow {
    quota(quota_name, per_second)
        .code(code)
        .period(1, "SECOND")
        .fixed()
        .describe(&format!("{api_name} {throttled_plane}."))
}

/// The rate the token bucket of ONE operation refills at.
///
/// SOURCE: the recorded default-quota listing of `repostspace`, whose tag-write refill row is
/// published with exactly this name and this sentence around that operation's own name.
fn repostspace_refill(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    repostspace_plane(
        code,
        &format!("Token refill rate for {api_name} API requests"),
        api_name,
        "throttle token refill rate per second",
        per_second,
    )
}

/// The steady rate this service serves ONE operation's requests at.
///
/// The sentence is the refill row's without the bucket it refills — this service words the two
/// planes of one operation the same way — so the class of the row is what the sentence states,
/// and the two constructors share one wording ([`repostspace_plane`]).
///
/// UNSOURCED MEMBER for every row of this half of the class: the sentence AWS publishes under a
/// steady-rate code is not among the data available here, so such a row carries the sentence of
/// the class its own service words rather than a wording chosen per row, and is replaced the
/// moment its own sentence can be sourced.
fn repostspace_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    repostspace_plane(
        code,
        &format!("Rate of {api_name} API requests"),
        api_name,
        "throttle rate per second",
        per_second,
    )
}

/// AWS re:Post Private's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `repostspace` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code repostspace` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words each plane with, the rate published under it, its one-second
/// window, its `None` unit, that the class is published as NOT adjustable and the sentence the
/// tag-write refill is published with — the form every row below is worded in
/// ([`repostspace_plane`]).
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service's
/// catalog runs past these rows, and the rest of it names no code this catalog can cite for the
/// operation or plane it throttles — that plane is what every member of a row of this class is
/// built from — so those rows are left to the default-quota-set gap rather than published under a
/// guessed binding.
pub(in crate::state) fn repostspace_quotas() -> Vec<QuotaRow> {
    vec![
        // The TOKEN REFILL of the admin DEREGISTRATION.
        // UNSOURCED MEMBER: the recorded listing states this code's operation and plane but no
        // figure of its own for it, so the row carries the rate this service publishes for the
        // refill rows it does state one for ([`REPOSTSPACE_REFILL_RATE`]) rather than a number
        // chosen here.
        repostspace_refill("L-173CE406", "DeregisterAdmin", REPOSTSPACE_REFILL_RATE),
        // The TOKEN REFILL of the space listing and of the tag write, published at the same rate.
        repostspace_refill("L-48DDB811", "ListSpaces", REPOSTSPACE_TAG_RATE),
        // The steady rate of the admin REGISTRATION, the one row of the admin plane whose own
        // figure is sourced.
        repostspace_rate("L-5DA8E4B2", "RegisterAdmin", REPOSTSPACE_ADMIN_RATE),
        repostspace_refill("L-69C945E4", "TagResource", REPOSTSPACE_TAG_RATE),
        // The steady rate of that same TAG write.
        repostspace_rate("L-6E628E2D", "TagResource", REPOSTSPACE_TAG_RATE),
        // The INVITATION write, and the TOKEN REFILL of the space creation: the two planes this
        // service publishes at one request a second.
        repostspace_rate("L-A3894671", "SendInvites", 1.0),
        repostspace_refill("L-E68D3B02", "CreateSpace", 1.0),
    ]
}
