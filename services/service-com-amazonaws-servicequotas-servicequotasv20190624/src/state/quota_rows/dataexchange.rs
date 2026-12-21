// SPDX-License-Identifier: CC0-1.0

//! AWS Data Exchange's published default-quota catalog.

use super::*;

/// AWS Data Exchange's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `dataexchange` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, the
/// sentence AWS publishes for it where that listing states one, its limit and its
/// adjustability; and, for the NAME of a quota, AWS Data Exchange's own `LimitName` enum,
/// which names every quota that service publishes a limit for.
///
/// Every row is published under the `L-` code AWS mints for it, with the members that
/// listing states UNDER THAT CODE — this service does not word one sentence for a whole
/// class, so the job-concurrency rows below are published in the two forms the listing
/// states, each row in the form stated under its own code, and none of them in a wording
/// chosen here (the call [`super::maximum_number_phrase`] documents for the whole catalog
/// is the catalog's form, not this service's). Where only part of a row's published facts
/// is stated, the rest comes from the row's own CLASS as this service publishes that class
/// and is marked where the row is built. The other quotas that listing carries — the ones
/// under a code whose published name and limit no source available here states — are left
/// to the default-quota-set gap rather than published under a guessed fact, the way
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
        // The PENDING-GRANT plane of one consumer: how many data grants ONE data owner may
        // have pending to ONE consumer account. AWS publishes it as adjustable, with the
        // sentence the recorded listing states under its code — worded around the two
        // accounts the plane is counted between rather than around the grants themselves.
        quota("Pending data grants per consumer", 20.0)
            .code("L-1FA7039C")
            .describe(
                "The maximum number of pending data grants from a single data owner to a \
                 single consumer account.",
            ),
        // Two further CONCURRENCY planes of the job kinds this service publishes: the jobs
        // that create Amazon S3 data access assets from S3 buckets, and the jobs that export
        // assets to a signed URL. Both are published as NOT adjustable, the way this service
        // publishes its whole job-concurrency class.
        quota(
            "Concurrent in progress jobs to create Amazon S3 data access assets from S3 buckets",
            5.0,
        )
        .code("L-7878C4C3")
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to \
             create Amazon S3 data access assets from S3 buckets.",
        ),
        // The CONCURRENCY plane of the job kind that exports assets to a signed URL, with
        // the sentence the recorded listing states under its own code: this service words
        // part of its job-concurrency class with the job status spelled out in full, which
        // is the form published under this code.
        quota("Concurrent in progress jobs to export assets to a signed URL", 10.0)
            .code("L-52FCAA8A")
            .fixed()
            .describe(
                "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
                 state) to export assets to a signed URL.",
            ),
        // The two ASSET planes of ONE JOB — planes of the job rather than of a revision or a
        // data set — which AWS publishes as NOT adjustable. This service words that class
        // around the direction the assets move and the store they move to or from, and the
        // recorded listing states the sentence published under each of the two codes.
        quota("Assets per import job from Amazon S3", 100.0)
            .code("L-694A226E")
            .fixed()
            .describe(
                "The maximum number of assets you can import from Amazon S3 in a single job.",
            ),
        quota("Asset per export job from Amazon S3", 100.0)
            .code("L-B13AFAD0")
            .fixed()
            .describe(
                "The maximum number of assets you can export to Amazon S3 in a single job.",
            ),
        // The ASSET plane of ONE REVISION of any kind, which AWS publishes as adjustable: a
        // different plane from the AWS Lake Formation data permission assets of a revision
        // above, so it is published under its own code with its own limit and the sentence
        // the recorded listing states for it.
        quota("Assets per revision", 10_000.0)
            .code("L-92FCD39C")
            .describe("The maximum number of assets that a single revision can contain."),
        // One more CONCURRENCY plane of this service's job kinds: the jobs that import
        // assets from Amazon API Gateway, published as NOT adjustable with the sentence the
        // recorded listing states under its code.
        quota(
            "Concurrent in progress jobs to import assets from Amazon API Gateway",
            10.0,
        )
        .code("L-A1C96D1F")
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
             state) to import assets from Amazon API Gateway.",
        ),
        // The REVISION plane of the AWS Lake Formation data permission data-set kind, which
        // AWS publishes as adjustable. The QUOTA this code publishes is sourced: AWS Data
        // Exchange's own `LimitName` enum
        // (`services/service-com-amazonaws-dataexchange-dataexchange/src/ops/types/shared_types.rs`,
        // `LIMIT_NAME_VALUES`) names this quota exactly, and it is the one revisions-per-
        // container plane of that list whose container opens the way the recorded sentence
        // for this code does; the recorded listing states this code's limit as 20, which is
        // the figure published here rather than the one its sibling plane carries.
        quota("Revisions per AWS Lake Formation data permission data set", 20.0)
            .code("L-A15CB065")
            .describe(
                "The maximum number of revisions that a single AWS Lake Formation data \
                 permission data set can contain.",
            ),
        // The CONCURRENCY planes of the two further job kinds whose published facts the
        // recorded listing states under their own codes — the jobs that export assets to
        // Amazon S3 and the jobs that delete data grants — each published as NOT adjustable
        // and each with the sentence stated under its own code: this service words part of
        // its job-concurrency class with the job status spelled out in full and part with it
        // abbreviated, so neither row takes the other's form.
        quota("Concurrent in progress jobs to export assets to Amazon S3", 10.0)
            .code("L-37C425C6")
            .fixed()
            .describe(
                "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS \
                 state) to export assets to Amazon S3.",
            ),
        quota("Concurrent in progress jobs to delete data grants", 5.0)
            .code("L-340ED0B2")
            .fixed()
            .describe(
                "The maximum number of concurrently running jobs (i.e jobs IN_PROGRESS) to \
                 delete data grants.",
            ),
        // The SIZE plane of one asset — the one row of this catalog published in a unit
        // other than a plain count, measured in gigabytes as its own name states — and the
        // GRANT plane of one data owner, which counts the grants it has active and pending
        // at once. Both are published as NOT adjustable, with the sentence the recorded
        // listing states under each code.
        quota("Asset size in GB", 100.0)
            .code("L-514CB613")
            .unit("Gigabytes")
            .fixed()
            .describe("The maximum size in GB of a single asset."),
        quota("Active and pending data grants", 25_000.0)
            .code("L-4F23AFE3")
            .fixed()
            .describe(
                "The maximum number of active and pending data grants from a single data \
                 owner.",
            ),
    ]
}
