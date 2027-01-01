// SPDX-License-Identifier: CC0-1.0

//! WHICH quota nine default-quota catalogs publish under the codes a recorded listing binds,
//! and the sentence each of those codes publishes.
//!
//! THE RULE: for a `ServiceCode`, the row published under a `QuotaCode` carries the
//! `QuotaName`, `Description`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period` and
//! `UsageMetric` the service publishes FOR THAT CODE, never a neighbouring quota's, and the
//! `Description` is the text the service words rather than a paraphrase of it. `QuotaCode` is
//! the identity a client resolves a limit by — it is the only key `GetAWSDefaultServiceQuota`,
//! `GetServiceQuota`, `RequestServiceQuotaIncrease` and
//! `ListRequestedServiceQuotaChangeHistoryByQuota` take — so a row whose members belong to the
//! quota published beside it is wrong even when both rows are present. A plane a sourced
//! binding displaces answers the code that binding vacated, or no code at all.
//!
//! The table spans what a misbound row gets wrong rather than repeating one row: nine
//! catalogs; measured sizes in BYTES, KILOBYTES, MEGABYTES and GIGABYTES beside bare counts;
//! a throughput plane at tens of thousands beside a limit of one USD, a span counted in days
//! and a count of zero; a per-API call count over its one-second window; a delivery rate
//! published over that window with no usage series at all; counted planes metered by a
//! RESOURCE count over the five-minute window those counts are reported on; and rows published
//! with neither a window nor a series. Each row is read through BOTH listings and the
//! code-keyed single read, because the code is what a client acts on.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `served_facts`) is the one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Client, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` display names the metered rows below are published under.
const SNS_USAGE_SERVICE: &str = "SNS";
const WORKSPACES_USAGE_SERVICE: &str = "WorkSpaces";

/// Every service code this suite reads a catalog of.
const SERVICE_CODES: &[&str] = &[
    "cassandra",
    "codedeploy",
    "codepipeline",
    "lookoutvision",
    "medical-imaging",
    "memorydb",
    "sns",
    "wafv2",
    "workspaces",
];

/// The rows these catalogs publish under the codes a recorded listing binds.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` responses of the nine service codes
/// above, which state WHICH quota each code below names and the members published for it. A
/// member no source states is left out of the pinned row (`Description` through
/// [`crate::quota_workflow::RowSentence::Unpublished`]), so nothing here asserts a text this
/// emulator worded itself.
fn bound_rows() -> Vec<PublishedRow> {
    vec![
        // cassandra — the TABLE-level WRITE throughput: a throughput plane published in both
        // the capacity and the request units a table is measured in, worded for the plane it
        // is allocated to and closing with the service's quotas-page reference.
        published_row(
            "cassandra",
            "L-3D8ED127",
            "Table-level write throughput quota",
            40_000.0,
        )
        .describe(
            "The maximum write throughput (WCUs & WRUs per second) that can be allocated to a \
             table per region. For more information, see \
             https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
        ),
        // cassandra — the SCHEMA size, the one plane of this catalog measured in BYTES at a
        // six-figure limit, published as a ceiling that cannot be lifted.
        published_row("cassandra", "L-E08A04C1", "Max Schema size", 358_400.0)
            .unit("Bytes")
            .fixed(),
        // cassandra — the TABLES one UDT may be referenced by: the mirror of the per-table UDT
        // plane, a bare count published as raisable.
        published_row(
            "cassandra",
            "L-089904FB",
            "Max number of tables per UDT",
            100.0,
        ),
        // codedeploy — the account's CUSTOM DEPLOYMENT CONFIGURATIONS, with the sentence that
        // counts them as ASSOCIATED WITH an AWS account.
        published_row(
            "codedeploy",
            "L-5AD34096",
            "Custom deployment configurations per account",
            50.0,
        )
        .fixed()
        .describe(
            "Maximum number of custom deployment configurations associated with an AWS account",
        ),
        // codedeploy — a SPAN published as a plain count, whose sentence sets the figure out as
        // the two 48-hour spans beside it plus an hour for each of thirteen lifecycle events.
        published_row(
            "codedeploy",
            "L-DC0E5D95",
            "EC2/On-Premises blue/green deployment run in hours",
            109.0,
        )
        .fixed()
        .describe(
            "Maximum number of hours an EC2/On-Premises blue/green deployment can run (48 \
             hours for each of the above two limits plus one hour for each of 13 possible \
             lifecycle events)",
        ),
        // codedeploy — the ALARMS one deployment group may have associated with it.
        published_row(
            "codedeploy",
            "L-9F835576",
            "Associated alarms per deployment group",
            50.0,
        ),
        // codepipeline — an action timeout counted in DAYS, published as a plain count.
        published_row("codepipeline", "L-A95CB60D", "Approval action timeout", 7.0)
            .fixed()
            .describe("The length of time, in days, before an approval action times out"),
        // codepipeline — a measured artifact size in GIGABYTES: the dimension a timeout row
        // under the same code would lose.
        published_row(
            "codepipeline",
            "L-9D72EF0D",
            "Total Amazon S3 source artifact size",
            7.0,
        )
        .unit("Gigabytes")
        .fixed()
        .describe(
            "The maximum size (in GB) of artifacts in a source stage that uses Amazon S3 \
             artifact buckets",
        ),
        // codepipeline — the input artifacts of AWS CloudFormation DEPLOYMENTS, in MEGABYTES,
        // with the sentence that names the Lambda functions those actions deploy.
        published_row(
            "codepipeline",
            "L-3ECA8567",
            "Total input artifact size for AWS CloudFormation deployments",
            256.0,
        )
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum size (in MB) of input artifacts for AWS CloudFormation actions when \
             deploying Lambda functions",
        ),
        // codepipeline — the CodeDeploy ECS (Blue/Green) action timeout, at the limit recorded
        // under its code.
        published_row(
            "codepipeline",
            "L-87C878A5",
            "AWS CodeDeploy ECS (Blue/Green) action timeout",
            5.0,
        ),
        // lookoutvision — the account's CONCURRENT TRAINING JOBS and the two IMAGE DIMENSION
        // bounds a training or test image is accepted against, the upper bound beside the
        // lower one.
        published_row(
            "lookoutvision",
            "L-2489F742",
            "Maximum number of concurrent training jobs",
            2.0,
        ),
        published_row(
            "lookoutvision",
            "L-65CC6428",
            "Maximum image dimension for a training or test image (in pixels)",
            4096.0,
        )
        .fixed(),
        published_row(
            "lookoutvision",
            "L-DAB2DC95",
            "Minimum image dimension (in pixels) for a training or test image",
            64.0,
        )
        .fixed(),
        // medical-imaging — the payload of one `UpdateImageSetMetadata` request in KILOBYTES
        // and the total file size of one DICOM import job in GIGABYTES, beside the FILES that
        // job may hold.
        published_row(
            "medical-imaging",
            "L-A880A4C2",
            "Maximum payload size limit (in KB) accepted by UpdateImageSetMetadata",
            30.0,
        )
        .unit("Kilobytes")
        .fixed(),
        published_row(
            "medical-imaging",
            "L-09BF036A",
            "Maximum size (in GB) of all files in a DICOM import job",
            10.0,
        )
        .unit("Gigabytes")
        .fixed(),
        published_row(
            "medical-imaging",
            "L-685AAB3A",
            "Maximum number of files in a DICOM import job",
            5000.0,
        )
        .describe("The maximum number of files in a DICOM import job in the current AWS Region"),
        // memorydb — the USER plane of the Region, published as raisable at four figures.
        published_row("memorydb", "L-95D39780", "Users per Region (MemoryDB)", 2000.0)
            .describe("The maximum number of users you can create in a Region for MemoryDB."),
        // sns — a per-API rate: the one-second window and that action's own call count, named
        // by the `Resource` dimension of the series as well as by the row's name.
        published_row(
            "sns",
            "L-9D5EC8F7",
            "DeletePlatformApplication Transactions per Second",
            900.0,
        )
        .period(1, "SECOND")
        .metered(call_count(SNS_USAGE_SERVICE, "DeletePlatformApplication"))
        .describe(
            "The maximum number of times the DeletePlatformApplication action can be called \
             per second.",
        ),
        // sns — a DELIVERY rate: published over the same one-second window but counting the
        // messages delivered to a channel's endpoints rather than one action's calls, so it
        // carries no call count.
        published_row("sns", "L-7E62C088", "Email Delivery Rate per Second", 10.0)
            .fixed()
            .period(1, "SECOND")
            .describe(
                "The maximum number of messages delivered to email endpoints per second.",
            ),
        // sns — the account's SMS MESSAGE SPEND: an amount in USD, at the lowest limit of
        // these catalogs, with neither a window nor a series.
        published_row("sns", "L-BCD4AAF3", "SMS Message Spending in USD", 1.0).describe(
            "The maximum amount, in USD, that an AWS account can spend on sending SMS messages.",
        ),
        // wafv2 — the UNIQUE IP addresses one rate-based rule may block: the plane counts the
        // DISTINCT addresses the rule tracks, which is what its name and sentence state.
        published_row(
            "wafv2",
            "L-74EBD1DD",
            "Maximum number of unique IP addresses that can be blocked per rate-based rule for \
             regional",
            10_000.0,
        )
        .fixed()
        .describe(
            "The maximum number of unique IP addresses that can be blocked per rate-based rule \
             for regional.",
        ),
        // workspaces — a bundle plane an account has no allowance for until it asks for one:
        // metered by that plane's RESOURCE count over the five-minute window those counts are
        // reported on, never by an API's call count over a second.
        published_row(
            "workspaces",
            "L-BE9A8466",
            "GraphicsPro.g4dn WorkSpaces",
            0.0,
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            WORKSPACES_USAGE_SERVICE,
            "GraphicsProG4dnWorkSpace",
        ))
        .describe(
            "The maximum number of GraphicsPro.g4dn WorkSpaces in this account in the current \
             Region.",
        ),
        // workspaces — the General Purpose STANDARD streaming instances of the account's
        // WorkSpaces Pools, the same class at a two-figure allowance.
        published_row(
            "workspaces",
            "L-011B3C20",
            "General Purpose Standard streaming instances for WorkSpaces Pools",
            50.0,
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            WORKSPACES_USAGE_SERVICE,
            "GeneralPurposeStandardStreamingInstancesForWorkSpacesPool",
        )),
    ]
}

/// `(ServiceCode, QuotaCode, the sentence published under it)`: the codes whose published
/// SENTENCE a recorded listing states while naming no other member of the row.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` responses of those service codes. The
/// text is pinned as the service words it, because a sentence that reads as another rule —
/// bytes ALLOWED IN a string rather than bytes you CAN CREATE in one, a rate per second rather
/// than per API per second — is a different statement of the limit.
const PUBLISHED_SENTENCES: &[(&str, &str, &str)] = &[
    (
        "cassandra",
        "L-D5E49767",
        "The maximum size of a single Amazon S3 object in an import operation.",
    ),
    (
        "codedeploy",
        "L-AB125F0B",
        "Maximum number of concurrent deployments associated with an AWS account. Each \
         deployment to a scaled-up Amazon EC2 instance in an Amazon EC2 Auto Scaling group \
         counts as a single concurrent deployment for each application that the EC2 instance \
         is associated with.",
    ),
    (
        "codepipeline",
        "L-5AA45A27",
        "The length of time in hours before any other action times out",
    ),
    (
        "lookoutvision",
        "L-6C6DBBAE",
        "The maximum number of API requests (excluding DetectAnomalies) that you can make, per \
         API, per second, in this AWS account, in the current AWS Region.",
    ),
    (
        "medical-imaging",
        "L-50CE6E80",
        "The maximum uncompressed size (in MB) of the ImageSetMetadata of the source and \
         destination image sets in a CopyImageSet request, for image sets stored in the older \
         (non-instance-store) format. The request fails if either is larger.",
    ),
    (
        "medical-imaging",
        "L-2020885D",
        "The maximum concurrent DeleteImageSet requests per data store in the current AWS Region",
    ),
    (
        "memorydb",
        "L-7BC2A09E",
        "The maximum number of nodes across all MemoryDB clusters in a Region. This quota \
         applies to both your reserved and non-reserved nodes within the given Region. You can \
         have up to 300 reserved nodes and 300 non-reserved nodes in the same Region.",
    ),
    (
        "memorydb",
        "L-A1C3C09E",
        "The maximum number of nodes in an individual MemoryDB cluster.",
    ),
    (
        "wafv2",
        "L-5E8DF1EF",
        "The maximum number of bytes you can create in a string match (byte match) string for \
         regional.",
    ),
];

/// `(ServiceCode, the code a binding vacated, the plane published under it now)`: a plane a
/// sourced binding took to its own code answers the code that binding left, so that code goes
/// on answering a row — a code AWS publishes a quota under that resolved nothing would make a
/// quota that exists in AWS look nonexistent.
const MOVED_ONTO: &[(&str, &str, &str)] = &[
    ("cassandra", "L-29E90199", "Max number of tags per resource"),
    ("workspaces", "L-BCACAEBC", "WorkSpaces Images"),
];

/// The quota NAMES these catalogs publish under NO code: each is a plane a binding above
/// displaced for which no code was vacated and no source available here states one. Minting a
/// code would publish a quota under an identity AWS never assigned it, and leaving it under
/// the code it moved off would answer two quotas with one code.
const UNPUBLISHED: &[(&str, &str)] = &[
    ("cassandra", "Account-level read throughput quota"),
    ("cassandra", "Max number of CQL statements per batch"),
    ("cassandra", "Max size of a single column value"),
    ("codedeploy", "Tags in an on-premises instance"),
    ("codedeploy", "Deployments in progress to a single instance"),
    (
        "codedeploy",
        "Target groups for a traffic route during an Amazon ECS deployment",
    ),
    ("codepipeline", "Maximum timeout for test actions"),
    ("codepipeline", "Maximum timeout for Lambda invoke actions"),
    ("codepipeline", "Maximum revision size"),
    ("codepipeline", "Total rules per condition"),
    ("sns", "PublishBatch Transactions per Second"),
    ("sns", "FIFO Topics per Account"),
    ("sns", "PutDataProtectionPolicy Transactions per Second"),
    ("workspaces", "Rate of DescribeIpGroups requests"),
];

/// The table has to span the classes a misbound row gets wrong, or the rows prove nothing
/// about a row of another shape.
#[test]
fn the_pinned_table_spans_the_classes_a_binding_can_get_wrong() {
    let rows = bound_rows();
    let services: BTreeSet<&str> = rows.iter().map(|row| row.service_code).collect();
    let units: BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    let windows: BTreeSet<Option<&str>> = rows
        .iter()
        .map(|row| row.period.map(|(_, unit)| unit))
        .collect();
    let metrics: BTreeSet<Option<&str>> = rows
        .iter()
        .map(|row| row.metric.as_ref().map(|metric| metric.metric_name))
        .collect();
    let limits: BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert_eq!(
        (
            services.len(),
            units.len(),
            windows.len(),
            metrics.len(),
            limits.len() >= 12,
            rows.iter().any(|row| row.adjustable),
            rows.iter().any(|row| !row.adjustable),
        ),
        (9, 5, 3, 3, true, true, true),
        "case table: expected all nine catalogs {services:?}, five units {units:?}, three \
         windows {windows:?}, three measurement classes {metrics:?} and both adjustabilities, \
         over at least twelve distinct limits {limits:?}"
    );
    for (service_code, quota_code, sentence) in PUBLISHED_SENTENCES {
        assert!(
            sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
            "case {service_code}/{quota_code}: the modelled bound is \
             {DESCRIPTION_MAX_LENGTH} characters, got {}",
            sentence.chars().count()
        );
    }
}

/// RULE: every member of the row published under a code belongs to the quota that code names,
/// read through both listings and the code-keyed single read.
#[tokio::test]
async fn a_code_publishes_every_member_of_its_own_quota() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        // One walk of each catalog per Region: the rows below are read out of these maps
        // rather than relisting a service's whole catalog once per pinned row.
        let mut catalogs: BTreeMap<&str, _> = BTreeMap::new();
        for service_code in SERVICE_CODES {
            catalogs.insert(
                *service_code,
                default_quotas_by_code(&caller, service_code).await,
            );
        }

        for row in bound_rows() {
            let case = format!("{region} {}/{}", row.service_code, row.quota_code);
            let defaults = &catalogs[row.service_code];
            let served = defaults
                .get(row.quota_code)
                .unwrap_or_else(|| panic!("case {case}: the catalog must publish this code"));
            assert_eq!(
                served_facts(served),
                row.expected_facts(),
                "case {case}: expected the members of the quota this code names, got {served}"
            );
            if let Some(sentence) = pinned_sentence(&row) {
                assert_eq!(
                    served["Description"].as_str(),
                    Some(sentence),
                    "case {case}: expected the sentence published under this code, got {served}"
                );
                assert!(
                    sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                    "case {case}: the modelled bound is {DESCRIPTION_MAX_LENGTH} characters, \
                     got {}",
                    sentence.chars().count()
                );
            }

            let single = single_default(&caller, row.service_code, row.quota_code).await;
            assert_eq!(
                served_facts(&single),
                row.expected_facts(),
                "case {case} in GetAWSDefaultServiceQuota: expected the same quota, got {single}"
            );
            assert_eq!(
                single["Description"], served["Description"],
                "case {case}: the single read and the listing publish one sentence, got {single}"
            );

            let claimants = codes_publishing(defaults, row.quota_name);
            assert_eq!(
                claimants,
                vec![row.quota_code],
                "case {case}: exactly one code publishes {:?}, got {claimants:?}",
                row.quota_name
            );
        }

        for (service_code, quota_code, sentence) in PUBLISHED_SENTENCES {
            let case = format!("{region} {service_code}/{quota_code}");
            let served = catalogs[service_code]
                .get(*quota_code)
                .unwrap_or_else(|| panic!("case {case}: the catalog must publish this code"));
            assert_eq!(
                served["Description"].as_str(),
                Some(*sentence),
                "case {case}: expected the sentence published under this code, got {served}"
            );
            let single = single_default(&caller, service_code, quota_code).await;
            assert_eq!(
                single["Description"].as_str(),
                Some(*sentence),
                "case {case}: the single read publishes that same sentence, got {single}"
            );
        }
    }
}

/// RULE: a plane whose code a sourced binding took answers the code that binding vacated, or
/// no code at all where it vacated none — it never goes on answering the code it moved off,
/// and within a catalog one quota answers exactly one code.
#[tokio::test]
async fn a_displaced_plane_answers_the_vacated_code_or_none() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for (service_code, vacated, quota_name) in MOVED_ONTO {
        let case = format!("{service_code}/{vacated}");
        let defaults = default_quotas_by_code(&caller, service_code).await;
        let served = defaults
            .get(*vacated)
            .unwrap_or_else(|| panic!("case {case}: a published code answers a row, got none"));
        assert_eq!(
            served["QuotaName"],
            json!(quota_name),
            "case {case}: expected the displaced plane under the vacated code, got {served}"
        );
        let carriers = codes_publishing(&defaults, quota_name);
        assert_eq!(
            carriers,
            vec![*vacated],
            "case {case}: the displaced plane is published under one code only, got {carriers:?}"
        );
    }

    for service_code in SERVICE_CODES {
        let defaults = default_quotas_by_code(&caller, service_code).await;

        for (_, quota_name) in UNPUBLISHED
            .iter()
            .filter(|(service, _)| service == service_code)
        {
            let carriers = codes_publishing(&defaults, quota_name);
            assert!(
                carriers.is_empty(),
                "case {service_code} {quota_name:?}: a plane with no code of its own is \
                 published under no row, got it under {carriers:?}"
            );
        }

        // The invariant over the WHOLE catalog rather than the pinned rows: one quota name
        // answers one code, so no row can be a second copy of a quota published beside it.
        let mut by_name: BTreeMap<&str, &str> = BTreeMap::new();
        for (code, quota) in &defaults {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            if let Some(held) = by_name.insert(name, code) {
                panic!(
                    "case {service_code} {name:?}: one quota answers one code, got both {held} \
                     and {code}"
                );
            }
        }
    }
}

/// `GetAWSDefaultServiceQuota` for one code, as a served record.
async fn single_default(caller: &Client, service_code: &str, quota_code: &str) -> Value {
    caller
        .ok(
            "GetAWSDefaultServiceQuota",
            json!({"ServiceCode": service_code, "QuotaCode": quota_code}),
        )
        .await["Quota"]
        .clone()
}
