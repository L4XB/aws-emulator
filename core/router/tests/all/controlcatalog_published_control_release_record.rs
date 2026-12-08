// SPDX-License-Identifier: CC0-1.0

//! The release instant and the console description the Control Catalog serves for a
//! published control.
//!
//! The rule under test: **a published control's `CreateTime` and `Description` are the
//! catalog's own published facts about that control ARN — the instant the control was
//! released and the text the console shows — so each is recorded with the control's
//! published record and served verbatim, never derived from the row that serves it.**
//! `ControlSummary$Description` is `@required` and documented as "[a] description of the
//! control, as it may appear in the console", and `ControlSummary$CreateTime` "notes the
//! time when the control was released (start of its life) as a governance capability in
//! Amazon Web Services"
//! (`smithy_query(query="shape", shape="ControlSummary",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! `ListControls` and `GetControl` are both `@readonly` and the `Implementations` filter
//! only "narrows the results", so neither the reader, the filter nor the page size may
//! re-date or re-word a control.
//!
//! Two consequences each have a test below. Controls the catalog released together carry
//! ONE instant while controls it released apart carry different ones, which an instant
//! computed from the row cannot do both of; and the record is the same in every session,
//! because the catalog is an Amazon Web Services-published, account- and
//! Region-independent read-only dataset.
//!
//! The rows span what the rule generalises over: the publishing surface the text comes
//! from (an implementing AWS Config managed rule's own title-and-criterion wording, and
//! Amazon Web Services Control Tower's own control description), the criterion the text
//! states (non-compliance alone, and both the compliant and the non-compliant case),
//! whether the release instant is shared with another control, instants spanning 2018 to
//! 2026, and two controls no divergence report named, so the table is not the set of rows
//! one report listed.
//!
//! This suite lives here, beside the other suites of the assembled emulator, because a NEW
//! suite in the owning crate would have to be declared in that crate's hand-written
//! `tests/all.rs`, which a fix may not edit; the router's `tests/all/` picks a new suite up
//! with nothing to declare. The session, the ARN form, the page sizes, the signed POST and
//! the paginated walk come from the sibling `controlcatalog_published_asset_library` suite
//! rather than a second copy of them.

use std::collections::BTreeMap;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::controlcatalog_published_asset_library::{
    catalog_arn, emulator, listed_by_arn, post_ok, PAGE_SIZES,
};

/// One published control whose catalog record this project holds.
///
/// Source: the Control Catalog's own published control list, which names the control
/// `arn:{PARTITION}:controlcatalog:::control/{identifier}`, publishes the console
/// description for it, and records the instant it was released as a governance capability
/// (`CreateTime`, in seconds since the Unix epoch).
struct PublishedRecord {
    /// The `Implementation.Identifier` the control reports — the AWS Config managed rule
    /// that implements it, which is also what an `Implementations.Identifiers` filter
    /// selects it by.
    rule: &'static str,
    /// The opaque identifier the control's published catalog ARN carries.
    identifier: &'static str,
    /// The instant the catalog publishes as the control's release time.
    release_time: i64,
    /// The console description the catalog publishes for the control.
    description: &'static str,
}

/// The published records read here.
const PUBLISHED_RECORDS: &[PublishedRecord] = &[
    PublishedRecord {
        rule: "OPENSEARCH_LOGS_TO_CLOUDWATCH",
        identifier: "busl8v9ammpova2fu55ho38xr",
        release_time: 1_635_897_600,
        description: "Checks if Amazon OpenSearch Service domains are configured to send \
                      logs to Amazon CloudWatch Logs. The rule is NON_COMPLIANT if \
                      logging is not configured.",
    },
    // Released with the control over the ports a security group may open below, so the two
    // carry one instant.
    PublishedRecord {
        rule: "RDS_ENHANCED_MONITORING_ENABLED",
        identifier: "do409wxz0xclk1rdfnmfnvshi",
        release_time: 1_779_840_000,
        description: "Checks if enhanced monitoring is enabled for Amazon RDS instances. \
                      This rule is NON_COMPLIANT if 'monitoringInterval' is '0' in the \
                      configuration item of the RDS instance, or if 'monitoringInterval' \
                      does not match the rule parameter value.",
    },
    PublishedRecord {
        rule: "VPC_SG_OPEN_ONLY_TO_AUTHORIZED_PORTS",
        identifier: "csnvrw7mgr6rhsxaubf2tjvor",
        release_time: 1_779_840_000,
        description: "Checks if security groups allowing unrestricted incoming traffic \
                      ('0.0.0.0/0' or '::/0') only allow inbound TCP or UDP connections on \
                      authorized ports. The rule is NON_COMPLIANT if such security groups \
                      do not have ports specified in the rule parameters.",
    },
    // The published text of this one states the COMPLIANT case as well as the
    // non-compliant one.
    PublishedRecord {
        rule: "REDSHIFT_CLUSTER_KMS_ENABLED",
        identifier: "7a1sn8cow33mgz8w5pp5hoyqr",
        release_time: 1_597_449_600,
        description: "Checks if Amazon Redshift clusters are encrypted. The rule is \
                      COMPLIANT if encryption is enabled. The rule is NON_COMPLIANT if the \
                      cluster is not encrypted or if the encryption key is different from \
                      the key provided in the rule parameter.",
    },
    PublishedRecord {
        rule: "S3_BUCKET_LEVEL_PUBLIC_ACCESS_PROHIBITED",
        identifier: "2i4ram4ies12xq8qqfu4sj959",
        release_time: 1_594_771_200,
        description: "Checks if S3 buckets are publicly accessible. The rule is \
                      NON_COMPLIANT if an S3 bucket is not listed in the \
                      excludedPublicBuckets parameter and bucket level settings are \
                      public.",
    },
    PublishedRecord {
        rule: "S3_DEFAULT_ENCRYPTION_KMS",
        identifier: "733aqnvt31s52f1avti1exmx2",
        release_time: 1_587_081_600,
        description: "Checks if the S3 buckets are encrypted with AWS Key Management \
                      Service (AWS KMS). The rule is NON_COMPLIANT if the S3 bucket is \
                      not encrypted with an AWS KMS key.",
    },
    PublishedRecord {
        rule: "SAGEMAKER_NOTEBOOK_INSTANCE_KMS_KEY_CONFIGURED",
        identifier: "3b7ib9mi87kcw90atgx2nboax",
        release_time: 1_564_012_800,
        description: "Checks if an AWS Key Management Service (AWS KMS) key is configured \
                      for an Amazon SageMaker notebook instance. The rule is NON_COMPLIANT \
                      if 'KmsKeyId' is not specified for the SageMaker notebook \
                      instance.",
    },
    PublishedRecord {
        rule: "WAFV2_LOGGING_ENABLED",
        identifier: "e2295tj5r7h3b8s220ma33bxd",
        release_time: 1_594_166_400,
        description: "Checks if logging is enabled on AWS WAFv2 regional and global web \
                      access control lists (web ACLs). The rule is NON_COMPLIANT if the \
                      logging is enabled but the logging destination does not match the \
                      value of the parameter.",
    },
    // Two controls no divergence report named: one published over an AWS Config managed
    // rule, and one Control Tower publishes under its own `AWS-GR_…` designator and with
    // Control Tower's own description of the governance it provides rather than the
    // implementing rule's wording.
    PublishedRecord {
        rule: "ACM_PCA_ROOT_CA_DISABLED",
        identifier: "dko768m656poh0kaq5f16xyzs",
        release_time: 1_697_068_800,
        description: "Checks if AWS Private Certificate Authority (AWS Private CA) has a \
                      root CA that is disabled. The rule is NON_COMPLIANT for root CAs \
                      with status that is not DISABLED.",
    },
    PublishedRecord {
        rule: "ROOT_ACCOUNT_MFA_ENABLED",
        identifier: "24izmu4k16gv9tvd7sexnyrfy",
        release_time: 1_542_240_000,
        description: "Reduce vulnerability from weak authentication by using Multi-Factor \
                      Authentication (MFA), which adds an extra authentication code on top \
                      of a user name and password.",
    },
];

/// The `ListControls` body that narrows the listing to one implementation identifier.
fn identifier_filter(rule: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Identifiers":["{rule}"]}}}}}}"#)
}

/// Walk `/list-controls` to its end and return every control it served, keyed by `Arn`.
async fn controls(
    router: &MultiServiceRouter,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    listed_by_arn(router, "/list-controls", "Controls", page_size, body, case).await
}

/// Read one control back through `GetControl`.
async fn get_control(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    post_ok(
        router,
        "/get-control",
        &format!(r#"{{"ControlArn":"{arn}"}}"#),
        case,
    )
    .await
}

/// The `CreateTime` a served control reports, as whole seconds since the epoch.
///
/// The wire form of a modeled `Timestamp` over this JSON protocol is epoch seconds, so a
/// record whose instant was dropped or re-typed fails here rather than silently comparing
/// equal.
fn create_time(case: &str, control: &Value) -> i64 {
    let seconds = control["CreateTime"].as_f64().unwrap_or_else(|| {
        panic!(
            "case {case}: a published control carries its release instant as epoch \
             seconds, got {:?}",
            control["CreateTime"]
        )
    });
    assert!(
        seconds > 0.0 && seconds.fract() == 0.0,
        "case {case}: expected a whole-second instant after the epoch, got {seconds}"
    );
    seconds as i64
}

/// Every published control is served with the catalog's own release instant and console
/// description — through the unfiltered listing, through the filter that names the rule
/// implementing it, and through `GetControl` — at every page size.
#[tokio::test]
async fn every_published_control_carries_its_published_release_record() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        let listing_case = format!("catalog maxResults={page_size:?}");
        let whole = controls(&router, page_size, "{}", &listing_case).await;
        assert!(
            !whole.is_empty(),
            "case {listing_case}: ListControls must publish the catalog's controls"
        );

        for row in PUBLISHED_RECORDS {
            let arn = catalog_arn("control", row.identifier);
            let case = format!("{} maxResults={page_size:?}", row.rule);
            let selected = controls(&router, page_size, &identifier_filter(row.rule), &case).await;
            let fetched = get_control(&router, &arn, &case).await;

            for (reader, served) in [
                ("unfiltered listing", whole.get(&arn)),
                ("identifier filter", selected.get(&arn)),
                ("GetControl", Some(&fetched)),
            ] {
                let case = format!("{case} {reader}");
                let control = served.unwrap_or_else(|| {
                    panic!("case {case}: expected the published control {arn}")
                });

                assert_eq!(
                    control["Description"].as_str(),
                    Some(row.description),
                    "case {case}: expected the published Description {:?}, got {:?}",
                    row.description,
                    control["Description"]
                );
                assert_eq!(
                    create_time(&case, control),
                    row.release_time,
                    "case {case}: expected the published release instant {}, got {:?}",
                    row.release_time,
                    control["CreateTime"]
                );
            }
        }
    }
}

/// The served instants say exactly what the catalog says about release: two controls it
/// released together carry one instant, and two it released apart carry different ones.
///
/// A date computed from the row serving it cannot satisfy both halves, so this is the
/// assertion that tells a recorded release instant from a minted one.
#[tokio::test]
async fn controls_released_together_share_one_instant_and_others_do_not() {
    let router = emulator();
    let whole = controls(&router, None, "{}", "catalog").await;

    let mut served: Vec<(&PublishedRecord, i64)> = Vec::new();
    for row in PUBLISHED_RECORDS {
        let arn = catalog_arn("control", row.identifier);
        let case = format!("{} unfiltered listing", row.rule);
        let control = whole
            .get(&arn)
            .unwrap_or_else(|| panic!("case {case}: expected the published control {arn}"));
        served.push((row, create_time(&case, control)));
    }

    let mut shared = 0usize;
    let mut apart = 0usize;
    for (index, (left, left_instant)) in served.iter().enumerate() {
        for (right, right_instant) in served.iter().skip(index + 1) {
            let released_together = left.release_time == right.release_time;
            if released_together {
                shared += 1;
            } else {
                apart += 1;
            }
            assert_eq!(
                left_instant == right_instant,
                released_together,
                "case {} vs {}: the catalog released them {}, so their CreateTimes must \
                 {}, got {left_instant} and {right_instant}",
                left.rule,
                right.rule,
                if released_together {
                    "together"
                } else {
                    "apart"
                },
                if released_together {
                    "be equal"
                } else {
                    "differ"
                },
            );
        }
    }

    // Both halves of the rule have to be exercised for the pairwise check above to mean
    // anything.
    assert!(
        shared > 0 && apart > 0,
        "case catalog: the table must record both a shared and a distinct release instant, \
         got {shared} shared and {apart} distinct pairs"
    );
}

/// A published record belongs to the catalog, not to the process serving it: a second
/// session, and a second read in the same session, serve each control the same release
/// instant and the same description — so neither may be minted per run or per read.
#[tokio::test]
async fn a_published_release_record_is_the_same_in_every_session() {
    let first = emulator();
    let other_run = emulator();

    let baseline = controls(&first, None, "{}", "first session").await;
    let again = controls(&first, None, "{}", "first session re-read").await;
    let elsewhere = controls(&other_run, None, "{}", "other run").await;

    for row in PUBLISHED_RECORDS {
        let arn = catalog_arn("control", row.identifier);
        for (session, served) in [
            ("first session", &baseline),
            ("first session re-read", &again),
            ("other run", &elsewhere),
        ] {
            let case = format!("{} {session}", row.rule);
            let control = served
                .get(&arn)
                .unwrap_or_else(|| panic!("case {case}: expected the published control {arn}"));
            assert_eq!(
                (
                    control["Description"].as_str(),
                    create_time(&case, control)
                ),
                (Some(row.description), row.release_time),
                "case {case}: one ARN carries one published description and one release \
                 instant in every session, got {control:?}"
            );
        }
    }
}
