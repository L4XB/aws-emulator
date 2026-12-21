// SPDX-License-Identifier: CC0-1.0

//! The quota a `dataexchange` code publishes, plane by plane, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` answers one `ServiceQuota`
//! per `QuotaCode` the service publishes, and the row served under a code carries THAT
//! code's quota — the `QuotaName` AWS words it with, its `Value`, `Unit`, `Adjustable`,
//! `GlobalQuota` and the `Description` AWS publishes under it, whose fixed text is
//! reproduced as AWS words it and whose only variable parts are that plane's own nouns.
//! Never a neighbouring plane's name, limit or sentence, and never a paraphrase of one.
//!
//! The table below spans what the rule generalises over rather than one recorded row: the
//! three CLASSES this service publishes planes in (the assets of one JOB, the counts of one
//! CONTAINER, and the jobs of one KIND that may run at once), both ways round on
//! `Adjustable`, limits from 10 to 10 000, and both directions of the per-job class
//! (import and export) and four sources/destinations of the concurrency class. The class
//! tests then assert the name/sentence correspondence over every member of a class, so a row
//! cannot quietly carry a sibling's noun.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of the
//! `dataexchange` service code — AWS's published default-quota data for it (what
//! `aws service-quotas list-aws-default-service-quotas --service-code dataexchange`
//! reports) — which is where `src/state/quota_rows/dataexchange.rs` takes each row from.
//! `smithy_query(query="shape", shape="ServiceQuota")` for the modelled members and for the
//! `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`) is the one `quota_workflow.rs` owns,
//! so this suite keeps no second copy of it.

use serde_json::json;

use crate::quota_workflow::{
    client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence, published_row,
    served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The service code whose planes this suite reads.
const SERVICE_CODE: &str = "dataexchange";

/// The rows this suite pins: the quota each of these codes publishes, with the sentence
/// published under it.
fn rows() -> Vec<PublishedRow> {
    vec![
        // The per-JOB asset class, published in both directions: the assets ONE import job
        // takes from Amazon S3 and the assets ONE export job puts there. Both are planes of
        // the job rather than of the revision or data set the assets land in, and AWS
        // publishes both as NOT adjustable.
        published_row(
            SERVICE_CODE,
            "L-694A226E",
            "Assets per import job from Amazon S3",
            100.0,
        )
        .fixed()
        .describe("The maximum number of assets you can import from Amazon S3 in a single job."),
        published_row(
            SERVICE_CODE,
            "L-B13AFAD0",
            "Asset per export job from Amazon S3",
            100.0,
        )
        .fixed()
        .describe("The maximum number of assets you can export to Amazon S3 in a single job."),
        // The per-CONTAINER count class: the assets one revision may contain, the AWS Lake
        // Formation data permission assets of that same revision (a different plane under a
        // different code, with a limit three orders of magnitude apart), and the revisions
        // of a data set of any kind and of the Amazon S3 data access kind. All adjustable.
        published_row(SERVICE_CODE, "L-92FCD39C", "Assets per revision", 10_000.0)
            .describe("The maximum number of assets that a single revision can contain."),
        published_row(
            SERVICE_CODE,
            "L-D470FF0C",
            "AWS Lake Formation data permission assets per revision",
            20.0,
        )
        .describe(
            "The maximum number of AWS Lake Formation data permission assets that a single \
             revision can contain.",
        ),
        published_row(SERVICE_CODE, "L-375806A0", "Revisions per data set", 10_000.0)
            .describe("The maximum number of revisions that a single data set can contain."),
        published_row(
            SERVICE_CODE,
            "L-70B0F91E",
            "Revisions per Amazon S3 data access data set",
            5.0,
        )
        .describe(
            "The maximum number of revisions that a single Amazon S3 data access data set can \
             contain.",
        ),
        // The job-CONCURRENCY class, over four of the job kinds this service publishes: the
        // export to a signed URL, and the imports from Amazon API Gateway, from Amazon S3
        // and from an AWS Lake Formation tag policy. Every one is published as NOT
        // adjustable, and the sentence published under each of these codes spells the
        // counted job status out in full.
        published_row(
            SERVICE_CODE,
            "L-52FCAA8A",
            "Concurrent in progress jobs to export assets to a signed URL",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) \
             to export assets to a signed URL.",
        ),
        published_row(
            SERVICE_CODE,
            "L-A1C96D1F",
            "Concurrent in progress jobs to import assets from Amazon API Gateway",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) \
             to import assets from Amazon API Gateway.",
        ),
        published_row(
            SERVICE_CODE,
            "L-307F71B5",
            "Concurrent in progress jobs to import assets from Amazon S3",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) \
             to import assets from Amazon S3.",
        ),
        published_row(
            SERVICE_CODE,
            "L-426BE746",
            "Concurrent in progress jobs to import assets from an AWS Lake Formation tag policy",
            5.0,
        )
        .fixed()
        .describe(
            "The maximum number of concurrently running jobs (i.e. jobs with IN_PROGRESS state) \
             to import assets from an AWS Lake Formation tag policy.",
        ),
    ]
}

/// The per-JOB asset class, direction by direction: `(QuotaCode, QuotaName, the direction
/// and store its sentence names, limit)`.
///
/// The class is ONE rule with the direction swapped — `The maximum number of assets you can
/// <move> in a single job.` — so it is asserted over both halves rather than over one row.
const PER_JOB_ASSET_DIRECTIONS: &[(&str, &str, &str, f64)] = &[
    (
        "L-694A226E",
        "Assets per import job from Amazon S3",
        "import from Amazon S3",
        100.0,
    ),
    (
        "L-B13AFAD0",
        "Asset per export job from Amazon S3",
        "export to Amazon S3",
        100.0,
    ),
];

/// The per-CONTAINER count class, container by container: `(QuotaCode, what is counted, the
/// container it is counted in, limit)`.
///
/// The class is ONE rule with the counted thing and its container swapped — a quota named
/// `<counted> per <container>` is described as `The maximum number of <counted> that a
/// single <container> can contain.` — so a row that carried a sibling's container or limit
/// would fail here.
const PER_CONTAINER_COUNTS: &[(&str, &str, &str, f64)] = &[
    ("L-92FCD39C", "assets", "revision", 10_000.0),
    (
        "L-D470FF0C",
        "AWS Lake Formation data permission assets",
        "revision",
        20.0,
    ),
    ("L-375806A0", "revisions", "data set", 10_000.0),
    (
        "L-70B0F91E",
        "revisions",
        "Amazon S3 data access data set",
        5.0,
    ),
    (
        "L-A15CB065",
        "revisions",
        "AWS Lake Formation data permission data set",
        20.0,
    ),
];

/// RULE: each of these codes answers the quota published UNDER IT — every modelled member
/// AWS populates, through the listing and through the single default read alike — and the
/// quota is published under that one code of the service.
#[tokio::test]
async fn each_code_answers_the_quota_published_under_it() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        let catalog = default_quotas_by_code(&caller, SERVICE_CODE).await;

        for row in rows() {
            let case = format!("{region} {SERVICE_CODE}/{}", row.quota_code);
            let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                panic!(
                    "case {case}: a code this service publishes resolves to a row, got none \
                     among {:?}",
                    catalog.keys().collect::<Vec<_>>()
                )
            });

            let wanted = row.expected_facts();
            assert_eq!(
                served_facts(listed),
                wanted,
                "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
            );
            assert_eq!(
                listed["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{SERVICE_CODE}/{}",
                    row.quota_code
                )),
                "case {case}: an AWS-default quota's ARN names the Region, the service code and \
                 the quota code, got {listed}"
            );

            let sentence = pinned_sentence(&row)
                .unwrap_or_else(|| panic!("case {case}: every row of this table pins a sentence"));
            assert_eq!(
                listed["Description"],
                json!(sentence),
                "case {case}: expected the text published under this code {sentence:?}, got \
                 {listed}"
            );
            let served = listed["Description"].as_str().unwrap_or_default();
            assert!(
                (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                "case {case}: a published text fits the modelled bound, got {} characters",
                served.chars().count()
            );

            // The quota is published under this one code of its service...
            let carriers = codes_publishing(&catalog, row.quota_name);
            assert_eq!(
                carriers,
                vec![&row.quota_code.to_string()],
                "case {case}: a quota is published under one code only, got {carriers:?}"
            );

            // ...and the single default read answers the record the listing carries.
            let single = caller
                .ok(
                    "GetAWSDefaultServiceQuota",
                    json!({"ServiceCode": SERVICE_CODE, "QuotaCode": row.quota_code}),
                )
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, listed,
                "case {case}: the single default read returns the record the listing carries, \
                 got {single}"
            );
        }
    }
}

/// RULE over a CLASS rather than a row: the per-job asset planes are one rule with the
/// direction swapped — each named for the direction the assets move and described as the
/// assets one job may move that way — so neither direction's row can carry the other's noun
/// or limit.
#[tokio::test]
async fn the_per_job_asset_class_is_published_once_per_direction() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalog = default_quotas_by_code(&caller, SERVICE_CODE).await;

    for (quota_code, quota_name, moved, assets) in PER_JOB_ASSET_DIRECTIONS {
        let case = format!("{SERVICE_CODE}/{quota_code} {moved}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        assert_eq!(
            (
                quota["QuotaName"].clone(),
                quota["Description"].clone(),
                quota["Value"].clone(),
                quota["Adjustable"].clone(),
            ),
            (
                json!(quota_name),
                json!(format!(
                    "The maximum number of assets you can {moved} in a single job."
                )),
                json!(assets),
                json!(false),
            ),
            "case {case}: expected the class published for this direction, got {quota}"
        );
    }
}

/// RULE over a CLASS rather than a row: a count of one container is named `<counted> per
/// <container>` and described as the counted things a single container of that kind may
/// contain, so a row cannot carry a neighbouring container's name, sentence or limit.
#[tokio::test]
async fn the_per_container_count_class_is_published_once_per_container() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let catalog = default_quotas_by_code(&caller, SERVICE_CODE).await;

    for (quota_code, counted, container, limit) in PER_CONTAINER_COUNTS {
        let case = format!("{SERVICE_CODE}/{quota_code} {counted} per {container}");
        let quota = catalog
            .get(*quota_code)
            .unwrap_or_else(|| panic!("case {case}: the catalog publishes a row for this plane"));
        // The name states the counted thing with its first letter in the case the name
        // starts in; the sentence states it in the case it has mid-sentence.
        let mut name_words = counted.chars();
        let named = match name_words.next() {
            Some(first) => first.to_uppercase().collect::<String>() + name_words.as_str(),
            None => String::new(),
        };
        assert_eq!(
            (
                quota["QuotaName"].clone(),
                quota["Description"].clone(),
                quota["Value"].clone(),
                quota["Adjustable"].clone(),
                quota["Unit"].clone(),
            ),
            (
                json!(format!("{named} per {container}")),
                json!(format!(
                    "The maximum number of {counted} that a single {container} can contain."
                )),
                json!(limit),
                json!(true),
                json!("None"),
            ),
            "case {case}: expected the class published for this container, got {quota}"
        );
    }
}

/// RULE over the job-CONCURRENCY class: every row of it is published as NOT adjustable and
/// counts the jobs of ONE kind that may run at once, so no row of the class is served as an
/// adjustable plane or under another kind's name.
#[tokio::test]
async fn the_job_concurrency_class_is_published_as_a_fixed_plane_per_job_kind() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalog = default_quotas_by_code(&caller, SERVICE_CODE).await;

    let concurrency: Vec<_> = catalog
        .iter()
        .filter(|(_, quota)| {
            quota["QuotaName"]
                .as_str()
                .is_some_and(|name| name.starts_with("Concurrent in progress jobs to "))
        })
        .collect();
    assert!(
        concurrency.len() >= 6,
        "expected the job kinds this service publishes a concurrency plane for, got {}",
        concurrency.len()
    );

    for (quota_code, quota) in concurrency {
        let case = format!("{SERVICE_CODE}/{quota_code}");
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        let work = name
            .strip_prefix("Concurrent in progress jobs to ")
            .unwrap_or_default();
        assert_eq!(
            quota["Adjustable"],
            json!(false),
            "case {case}: this service publishes its job-concurrency planes as fixed, got {quota}"
        );
        let served = quota["Description"].as_str().unwrap_or_default();
        assert!(
            served.starts_with("The maximum number of concurrently running jobs (i.e")
                && served.ends_with(&format!(" to {work}.")),
            "case {case}: a concurrency plane is described as the jobs of ITS OWN kind that may \
             run at once, got {quota}"
        );
    }
}

/// The pinned table spans the class it asserts rather than one recorded row: all three
/// classes, both adjustabilities, both directions of the per-job class and limits across
/// three orders of magnitude.
#[test]
fn the_pinned_table_spans_the_class() {
    let rows = rows();

    assert!(
        rows.iter().any(|row| row.adjustable) && rows.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        rows.iter().all(|row| pinned_sentence(row).is_some()),
        "every row of this table pins the sentence published under its own code"
    );

    let limits: std::collections::BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert!(
        limits.len() >= 4 && limits.contains(&10) && limits.contains(&10_000),
        "expected the table to span the limits this catalog publishes, got {limits:?}"
    );

    assert_eq!(
        PER_JOB_ASSET_DIRECTIONS.len(),
        2,
        "the per-job asset class is asserted on both of its directions"
    );
    assert!(
        PER_CONTAINER_COUNTS.len() >= 5,
        "the per-container class is asserted on every container this catalog publishes a count \
         for, got {}",
        PER_CONTAINER_COUNTS.len()
    );
}
