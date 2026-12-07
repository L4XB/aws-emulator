// SPDX-License-Identifier: CC0-1.0

//! AWS Data Exchange's published default-quota catalog.

use super::*;

/// AWS Data Exchange's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `dataexchange` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, the
/// sentence AWS publishes for it where that listing states one, its limit and its
/// adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, with the members that
/// listing states for it: a row whose own published sentence is stated carries it, and one
/// whose sentence is not stated carries none rather than a sentence worded here (the call
/// [`super::maximum_number_phrase`] documents for the whole catalog) — this service words
/// each of its sentences around the plane it counts, so no template derived from one row
/// states another's. The other quotas that listing carries — the ones under a code whose
/// published name and limit no source available here states — are left to the
/// default-quota-set gap rather than published under a guessed fact, the way
/// [`super::access_analyzer_quotas`] leaves the rest of that service's catalog: a code
/// identifies ONE quota, so a row whose own published facts this catalog cannot cite is
/// not published at all.
pub(in crate::state) fn dataexchange_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY plane of the data-grant job kind: how many jobs of that kind may
        // be in progress at once. AWS publishes it as NOT adjustable, and words its
        // sentence with the job status that counts towards the plane.
        quota("Concurrent in progress jobs to create data grants", 5.0)
            .code("L-F1756D86")
            .fixed()
            .describe(
                "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) \
                 to create data grants.",
            ),
        // The REVISION plane of one data set, on the S3 data-access data-set kind, which
        // AWS publishes as adjustable.
        quota("Revisions per Amazon S3 data access data set", 5.0)
            .code("L-70B0F91E")
            .describe(
                "The maximum number of revisions that a single Amazon S3 data access data \
                 set can contain.",
            ),
        // The REVISION plane of ONE Marketplace Catalog change set: how many revisions one
        // `addRevisions` change set may publish to a product. AWS publishes it as NOT
        // adjustable, and words its sentence around the change-set type.
        quota("Revisions per addRevisions change set", 5.0)
            .code("L-916D9CEE")
            .fixed()
            .describe(
                "The maximum number of revisions that can be published to a product in a \
                 single AWS Marketplace Catalog API ChangeSet of type addRevisions.",
            ),
        // The CONCURRENCY planes of the two IMPORT job kinds whose published facts this
        // catalog can cite — the assets a job imports from an AWS Lake Formation tag policy
        // and the assets it imports from Amazon S3 — each published as NOT adjustable, the
        // way this service publishes its job-concurrency class, and each with the sentence
        // the recorded listing states under its own code: this service words the class
        // around the job status that counts towards the plane and the source the assets come
        // from.
        quota(
            "Concurrent in progress jobs to import assets from an AWS Lake Formation tag policy",
            5.0,
        )
        .code("L-426BE746")
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to import assets from an AWS Lake Formation tag policy.",
        ),
        quota(
            "Concurrent in progress jobs to import assets from Amazon S3",
            10.0,
        )
        .code("L-307F71B5")
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to import assets from Amazon S3.",
        ),
        // The REVISION plane of ONE data set of any kind, which AWS publishes as adjustable:
        // a different plane from the revisions of an Amazon S3 data access data set above,
        // so it is published under its own code with its own limit and its own sentence, as
        // the recorded listing states them.
        quota("Revisions per data set", 10_000.0)
            .code("L-375806A0")
            .describe("The maximum number of revisions that a single data set can contain."),
        // The PRODUCT plane of one data set, and the Lake Formation data-permission ASSET
        // plane of one revision: plain counts, both published as adjustable, each with the
        // sentence AWS publishes under its own code — worded around the plane the quota is
        // counted on (the products one data set may appear in, the assets one revision may
        // contain).
        quota("Products per data set", 100.0)
            .code("L-D05CF9CD")
            .describe("The maximum number of products that can contain a given data set."),
        quota("AWS Lake Formation data permission assets per revision", 20.0)
            .code("L-D470FF0C")
            .describe(
                "The maximum number of AWS Lake Formation data permission assets that a \
                 single revision can contain.",
            ),
    ]
}
