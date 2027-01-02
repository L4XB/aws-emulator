// SPDX-License-Identifier: CC0-1.0

//! Amazon Elastic Container Registry's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon ECR publishes its API call counts under.
const ECR_USAGE_SERVICE: &str = "ECR";

/// One Amazon ECR per-API REQUEST-RATE quota: `Rate of <Api> requests`, with the window,
/// the call-count metric and the sentence ECR publishes the whole class with.
///
/// SOURCE: the recorded default-quota listing of `ecr`, whose rate rows read
/// `The maximum number of <Api> requests that you can make per second in the current
/// Region.` — the account is NOT named in it, which is what distinguishes this service's
/// wording from [`super::request_rate`]'s. Every other published member of the class is the
/// one the shared rate constructor fills: the one-second window and the `AWS/Usage`
/// `CallCount` of the throttled operation under this service's display name.
fn ecr_request_rate(code: &str, api: &str, per_second: f64) -> QuotaRow {
    request_rate(code, ECR_USAGE_SERVICE, api, per_second).describe(&ecr_rate_sentence(api))
}

/// The sentence Amazon ECR publishes for one of its per-API request rates.
fn ecr_rate_sentence(api: &str) -> String {
    format!(
        "The maximum number of {api} requests that you can make per second in the current \
         Region."
    )
}

/// One Amazon ECR per-API request-rate quota of an operation a client calls ON THE PUSH OR
/// THE PULL PATH: the class sentence, followed by the clause that states when the operation
/// is invoked during that push or pull.
///
/// SOURCE: the recorded default-quota listing of `ecr`, whose layer-upload row reads the
/// class sentence followed by `When an image is pushed, the InitiateLayerUpload API is
/// called once per image layer that has not already been uploaded. Whether or not an image
/// layer has been uploaded is determined by the BatchCheckLayerAvailability API action.`,
/// whose manifest-read row reads it followed by the clause naming when that API is called
/// during a PULL, and the "Amazon ECR service quotas" page of the Amazon ECR User Guide for
/// the same clause of each other push-path operation. The clause names WHEN the operation is
/// called and is published per operation rather than per class, so it is passed in while
/// every other member of the row still comes from the one rate constructor.
fn request_rate_with_invocation_clause(
    code: &str,
    api: &str,
    per_second: f64,
    when_called: &str,
) -> QuotaRow {
    ecr_request_rate(code, api, per_second)
        .describe(&format!("{} {when_called}", ecr_rate_sentence(api)))
}

/// Amazon Elastic Container Registry's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `ecr` service code (the "Amazon
/// ECR service quotas" page of the Amazon ECR User Guide) for the registry, repository
/// and image planes it publishes, and the recorded default-quota listing of that code
/// for which `QuotaCode` names which quota and for the per-API request rates it
/// publishes beside them. A size plane carries the unit AWS publishes it in rather
/// than being a count, and a request-rate row carries the one-second window and the
/// `AWS/Usage` `CallCount` of the operation it throttles ([`ecr_request_rate`]).
///
/// The recorded listing publishes the `CompleteLayerUpload` rate under `L-44194860`, the
/// `PutImage` rate under `L-AD52DFB2` and the `InitiateLayerUpload` rate under
/// `L-95B28F8D`, so those are the codes they are published under here; the registry
/// replication plane, the pull-path `GetDownloadUrlForLayer` rate and the `BatchGetImage`
/// rate this catalog had published under them take the codes those bindings vacated,
/// because the listing reports every one of those codes in this service's catalog.
///
/// A row of an operation called on the push or the pull path closes on the clause stating
/// when that operation is invoked ([`request_rate_with_invocation_clause`]) rather than on
/// the class sentence alone.
///
/// The listing also states the quota published under four further codes this catalog had
/// bound to other planes: the `BatchGetImage` rate under `L-16E70933`, at the limit it
/// states for it and with the pull-path clause it publishes for that API, the
/// `GetDownloadUrlForLayer` rate under `L-A60A366D`, with the pull-path clause it publishes
/// for THAT API, the BASIC image scans of a rolling day under `L-0A556EFC` and the
/// `UploadLayerPart` rate under `L-A1670B10`, at the limit and under the call count it
/// states for it. The lifecycle-policy FILTER plane and the `DescribeImages` rate two of
/// those bindings displaced name no code any source here states, so both are left to the
/// default-quota-set gap rather than published under a code whose own quota this catalog
/// cannot cite; the `DeleteRepository` rate the layer-part binding displaced is carried by
/// `L-EF8F6F4E`, a code the listing states in this catalog whose own quota no source
/// available here names (see the module header).
///
/// It states the quota published under two more such codes: the LAYER-PART size plane under
/// `L-343F3D94` (at the limit, in the unit and with the WHOLE of the sentence it states for
/// it, which closes on the clause stating when the quota applies) and the
/// LIFECYCLE-POLICY length plane under `L-C0B33BA1` (at the limit and with the sentence it
/// states), and the sentence published under two codes whose quota this
/// catalog already serves (`L-0A556EFC` and `L-CB63E564`). The image plane of a repository
/// the second binding displaced names no code any source available here states, so it is
/// left to the default-quota-set gap.
///
/// It states four further bindings this catalog had bound to a per-API rate or to another
/// plane, and each is published below under the code it names: the TAG plane of one IMAGE
/// (`L-9C9D5A08`, at the limit and with the sentence it states for it), the image-LAYER size
/// plane (`L-A71EAF5A`, under the name and with the sentence it states for it), the RULE
/// plane of a replication configuration (`L-9B60BFFB`, under the name and with the sentence
/// it states for it, with the limit and adjustability that code has carried) and the WHOLE of
/// the `UploadLayerPart` sentence (`L-A1670B10`). The `CreateRepository` and
/// `DescribeRepositories` rates and the registry-DESTINATION plane those bindings displaced
/// name no code any source available here states, so all three are left to the
/// default-quota-set gap.
///
/// Adjustability is published PER CODE rather than per class: the recorded listing reports
/// part of this service's rate planes and part of its counted planes as not adjustable, so
/// each row carries the adjustability the listing reports for its own code rather than the
/// one its constructor defaults to.
///
/// It states five further bindings this catalog had bound to a per-API rate or to another of
/// this service's codes, and each is published below under the code it names: the REPOSITORY
/// plane of the account (`L-CFEB8E8D`, with the usage metric, the limit and the sentence it
/// states for
/// it), the IMAGE plane of ONE repository (`L-03A36CE1`, at the limit and with the
/// adjustability it states for it), the layer-PART plane (`L-EF8F6F4E`, under the name and at
/// the limit it states for it), the unique DESTINATIONS all rules of a replication
/// configuration replicate to
/// (`L-24725E9A`, at the limit it states), the MINIMUM layer-part size (`L-1165B4AE`, at the
/// limit it states) and the RULE plane of one lifecycle policy (`L-8BE1781E`, at the limit it
/// states). The lifecycle-policy rule plane the lifecycle binding displaced is published
/// under its own
/// code by the fourth; and the repository-policy length plane and the `BatchDeleteImage` and
/// `DeleteRepository` rates
/// the others displaced name no code any source available here states, so all of them are
/// left to
/// the default-quota-set gap.
pub(in crate::state) fn ecr_quotas() -> Vec<QuotaRow> {
    let rate = ecr_request_rate;
    vec![
        // The IMAGE plane of one repository, published under the code, under the name, at the
        // limit and with the adjustability the recorded listing states for it: the images a
        // single repository may hold. Its sentence is not among the data available here, so it
        // is worded in the voice this service words a counted plane with rather than cited.
        // The layer-PART plane this code had carried is published under `L-EF8F6F4E` below,
        // the code that listing states for it.
        quota("Images per repository", 100_000.0)
            .code("L-03A36CE1")
            .describe("The maximum number of images per repository."),
        // The BASIC image scans of the account in a rolling day, published under the code,
        // at the limit and with the SENTENCE the recorded listing states for it, with that
        // code's published adjustability. The image plane of a repository this catalog had
        // served here names no code any source available here states, so it is left to the
        // default-quota-set gap.
        quota("Basic image scans per 24 hours", 100_000.0)
            .code("L-0A556EFC")
            .fixed()
            .describe(
                "The maximum number of images that can be scanned within a 24 hour period in \
                 the current account and region using basic scanning. This limit includes \
                 both scan on push and manual scans.",
            ),
        // The MINIMUM layer-part size plane, published under the code and at the limit the
        // recorded listing states for it, with that code's published adjustability: the
        // smaller half of the pair whose MAXIMUM half is published under `L-343F3D94` below,
        // so the MiB a part is measured in is named in the sentence rather than in a `Unit` of
        // its own. That listing states no sentence for the row, so it carries the one its
        // sourced sibling is published with, with the bound it states named in it, and is
        // replaced the moment its own can be sourced. The lifecycle-policy RULE plane this
        // catalog had served here is published under `L-8BE1781E` below, the code that
        // listing states for it.
        quota("Minimum layer part size", 5.0)
            .code("L-1165B4AE")
            .fixed()
            .describe(
                "The minimum size (MiB) of a layer part. This is only applicable if you are \
                 using Amazon ECR API actions directly to initiate multipart uploads for \
                 image push operations.",
            ),
        // The image-MANIFEST read rate of the pull path, published under the code the
        // recorded listing states for it, at the limit it states and with the clause that
        // listing publishes for the API: a pull reads the manifest once, and the layer
        // downloads it leads to are throttled by their own quota.
        request_rate_with_invocation_clause(
            "L-16E70933",
            "BatchGetImage",
            2000.0,
            "When an image is pulled, the BatchGetImage API is called once to retrieve the \
             image manifest. If you request a quota increase for this API, review your \
             GetDownloadUrlForLayer usage as well.",
        ),
        // The FILTER plane of one rule of a registry's replication configuration, published
        // under the code, at the limit and in the unit the recorded listing states for it,
        // with that code's published adjustability. Its sentence is not among the data
        // available here, so it is worded in the voice this service words a counted plane
        // with rather than cited. The repository-policy LENGTH plane this catalog had served
        // here names no code any source available here states, so it is left to the
        // default-quota-set gap.
        quota("Filters per rule in a replication configuration", 100.0)
            .code("L-241DEEBA")
            .fixed()
            .describe(
                "The maximum number of filters per rule in a replication configuration.",
            ),
        // The unique DESTINATIONS all rules of a registry's replication configuration
        // replicate to together, published under the code, under the name and at the limit
        // the recorded listing states for it, with that code's published adjustability: a
        // different quota from the rules themselves (`L-9B60BFFB` below). Its sentence is the
        // form this service words a counted plane of a replication configuration in, with
        // this plane named in it. The layer-PART plane this catalog had served here is
        // published under `L-EF8F6F4E` below, the code the recorded listing states for it.
        quota(
            "Unique destinations across all rules in a replication configuration",
            25.0,
        )
        .code("L-24725E9A")
        .fixed()
        .describe(
            "The maximum number of unique destinations across all rules in a replication \
             configuration.",
        ),
        // The LAYER-PART size plane, published under the code, at the limit, in the unit
        // and with the adjustability the recorded listing states for it: the MiB a part is
        // measured in is named in the sentence that listing publishes for the quota rather
        // than in a `Unit` of its own, so the row counts in `None` as that listing reports.
        // Its sentence is the whole of the one that listing states under the code, which
        // closes on the clause stating WHEN the quota applies. The image-LAYER size plane
        // this catalog had served here is published under `L-A71EAF5A` below, the code that
        // listing states for it.
        quota("Maximum layer part size", 10.0)
            .code("L-343F3D94")
            .fixed()
            .describe(
                "The maximum size (MiB) of a layer part. This is only applicable if you are \
                 using Amazon ECR API actions directly to initiate multipart uploads for \
                 image push operations.",
            ),
        request_rate_with_invocation_clause(
            "L-44194860",
            "CompleteLayerUpload",
            100.0,
            "When an image is pushed, the CompleteLayerUpload API is called once per each \
             new image layer to verify that the upload has completed.",
        ),
        rate("L-55A41110", "GetAuthorizationToken", 500.0),
        // The pull-through cache plane of a registry, which the service describes without
        // naming the registry: the limit is on the rules themselves.
        quota("Pull through cache rules per registry", 50.0)
            .code("L-6EF7FC96")
            .fixed()
            .describe("The maximum number of pull-through cache rules."),
        // The RULE plane of one lifecycle policy, published under the code, under the name
        // and at the limit the recorded listing states for it, with that code's published
        // adjustability: the rules one policy may hold, worded the way this service words the
        // rule plane of a replication configuration (`L-9B60BFFB` below). The
        // `BatchDeleteImage` rate this catalog had served here names no code any source
        // available here states, so it is left to the default-quota-set gap.
        quota("Rules per lifecycle policy", 50.0)
            .code("L-8BE1781E")
            .fixed()
            .describe("The maximum number of rules in a lifecycle policy"),
        // The layer-upload rate of the push path, published under the code the recorded
        // listing states for it, with the adjustability that code is published with; the
        // `BatchGetImage` rate this catalog had served here takes the code this binding
        // vacated.
        request_rate_with_invocation_clause(
            "L-95B28F8D",
            "InitiateLayerUpload",
            100.0,
            "When an image is pushed, the InitiateLayerUpload API is called once per image \
             layer that has not already been uploaded. Whether or not an image layer has \
             been uploaded is determined by the BatchCheckLayerAvailability API action.",
        ),
        // The RULE plane of a registry's replication configuration, published under the
        // code, with the name and the sentence the recorded listing states for it: the rules
        // one configuration may hold, which is a different quota from the destinations those
        // rules replicate to. That listing reports no divergence in the row's limit or
        // adjustability, so both stay as this code has carried them. The
        // registry-DESTINATION plane this catalog had served here names no code any source
        // available here states, so it is left to the default-quota-set gap.
        quota("Rules per replication configuration", 25.0)
            .code("L-9B60BFFB")
            .fixed()
            .describe("The maximum number of rules in a replication configuration."),
        // The TAG plane of one image, published under the code, at the limit and with the
        // sentence the recorded listing states for it: a count of what an image may carry
        // rather than a per-second rate, so it carries neither a window nor an API's call
        // count. The `CreateRepository` rate this catalog had served here names no code any
        // source available here states, so it is left to the default-quota-set gap.
        quota("Tags per image", 1000.0)
            .code("L-9C9D5A08")
            .fixed()
            .describe("The maximum number of tags per image."),
        // The layer-PART upload rate of the push path, published under the code, at the
        // limit, with the call count and with the SENTENCE the recorded listing states for
        // it — the class sentence closing on the clause that states when a push calls the
        // API, which names that each new layer is uploaded IN PARTS. The `DeleteRepository`
        // rate this catalog had served here takes the code this binding vacated.
        request_rate_with_invocation_clause(
            "L-A1670B10",
            "UploadLayerPart",
            500.0,
            "When an image is pushed, each new image layer is uploaded in parts and the \
             UploadLayerPart API is called once per each new image layer part.",
        ),
        // The layer-download rate of the pull path, published under the code the recorded
        // listing states for it, closing on the clause that listing publishes for the API:
        // a pull downloads each layer that is not already cached, and the manifest read it
        // follows is throttled by its own quota. The `DescribeImages` rate this catalog had
        // served here names no other code that listing states, so it is left to the
        // default-quota-set gap.
        request_rate_with_invocation_clause(
            "L-A60A366D",
            "GetDownloadUrlForLayer",
            3000.0,
            "When an image is pulled, the GetDownloadUrlForLayer API is called once per \
             image layer that is not already cached. If you request a quota increase for \
             this API, review your BatchGetImage usage as well.",
        ),
        // The image-LAYER size plane, published under the code and with the name and the
        // sentence the recorded listing states for it: the MiB a layer is measured in is
        // named in that sentence rather than in a `Unit` of its own, exactly as the
        // layer-PART size plane above (`L-343F3D94`) publishes it, so the row counts in
        // `None`. That listing does not state the limit, so the row carries the figure the
        // "Amazon ECR service quotas" page of the Amazon ECR User Guide publishes for the
        // plane, in the MiB its sentence names. The `DescribeRepositories` rate this catalog
        // had served here names no code any source available here states, so it is left to
        // the default-quota-set gap.
        quota("Maximum layer size", 52_000.0)
            .code("L-A71EAF5A")
            .fixed()
            .describe("The maximum size (MiB) of a layer."),
        // The push-path image rate, published under the code the recorded listing states
        // for it; the pull-path layer-download rate this catalog had served here takes the
        // code that binding vacated.
        request_rate_with_invocation_clause(
            "L-AD52DFB2",
            "PutImage",
            10.0,
            "When an image is pushed and all new image layers have been uploaded, the \
             PutImage API is called once to create or update the image manifest and the \
             tags associated with the image.",
        ),
        request_rate_with_invocation_clause(
            "L-B9173138",
            "BatchCheckLayerAvailability",
            1000.0,
            "When an image is pushed to a repository, each image layer is checked to verify \
             if it has been uploaded before. If it has been uploaded, then the image layer \
             is skipped.",
        ),
        // The IMAGE-SCAN rate of the registry, published under the code, at the limit and
        // with the sentence the recorded listing states for it: a rate of the scans
        // themselves rather than of an API, so the row carries the one-second window its
        // name states but no operation's call count. The `ListImages` rate this catalog had
        // served here names no other code that listing states, so it is left to the
        // default-quota-set gap.
        quota("Rate of image scans", 1.0)
            .code("L-CB63E564")
            .fixed()
            .period(1, "SECOND")
            .describe("The maximum number of image scans per image, per 24 hours."),
        // The REPOSITORY plane of the account, published under the code, with the name, the
        // adjustability, the limit, the usage metric and the sentence the recorded listing
        // states for
        // it: a count of RESOURCES, so CloudWatch publishes it as that plane's `AWS/Usage`
        // resource count — under the series that listing states for the row — and the row
        // carries the window those counts are
        // published over. The repository-policy LENGTH plane this code had carried names no
        // code any source available here states, so it is left to the default-quota-set gap.
        quota("Registered repositories", 100_000.0)
            .code("L-CFEB8E8D")
            .metric(usage_metric(
                ECR_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "RepositoryCount"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(
                "The maximum number of repositories that you can create in this account in \
                 the current Region.",
            ),
        // The LIFECYCLE-POLICY length plane, published under the code, at the limit and
        // with the sentence the recorded listing states for it: the characters a policy
        // document may run to, which that listing counts in `None` rather than in a unit of
        // its own, at the adjustability it reports for this code. The image plane of a
        // repository this catalog had served here names no code any source available here
        // states, so it is left to the default-quota-set gap.
        quota("Lifecycle policy length", 30_720.0)
            .code("L-C0B33BA1")
            .fixed()
            .describe("The maximum number of characters in a lifecycle policy."),
        // The layer-PART plane, published under the code, under the name and at the limit the
        // recorded listing states for it, with that code's published adjustability: the parts
        // one image layer may be uploaded in. The `DeleteRepository` rate this code had
        // carried names no code any source available here states, so it is left to the
        // default-quota-set gap.
        quota("Layer parts", 4200.0)
            .code("L-EF8F6F4E")
            .fixed()
            .describe(
                "The maximum number of layer parts. This is only applicable if you are using \
                 Amazon ECR API actions directly to initiate multipart uploads for image push \
                 operations.",
            ),
    ]
}
