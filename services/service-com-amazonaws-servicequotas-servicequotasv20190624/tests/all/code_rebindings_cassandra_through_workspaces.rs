// SPDX-License-Identifier: CC0-1.0

//! WHICH quota seven default-quota catalogs publish under a `QuotaCode`, and that the row
//! served under a code carries that quota's own members rather than a neighbouring quota's.
//!
//! THE RULE: `QuotaCode` is the stable identity of a quota — for a `ServiceCode`, the same code
//! always answers the same quota — so every member of the row published under it (`QuotaName`,
//! `Description`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric`) is a
//! member of the quota that code names, never of the quota published beside it. A plane a
//! sourced binding displaces answers the code that binding vacated, or no code at all.
//!
//! No Smithy model carries these rows: `ListAWSDefaultServiceQuotas` returns
//! `ServiceQuotaListDefinition` of `ServiceQuota`, which is the row's SHAPE only
//! (`smithy_query(query="operation", operation="ListAWSDefaultServiceQuotas")`), so which quota
//! a code names and what it publishes is registry data, stated by AWS's published catalog and
//! the recorded listings of it.
//!
//! The table spans what a shifted binding gets wrong rather than repeating one row: seven
//! catalogs; a count, a size in BYTES and a size in GIGABYTES; limits from zero to six figures;
//! the per-API throttle class over its one-second window beside a delivery rate over the same
//! window and a row published over none; counted planes metered by a plane's RESOURCE count
//! over the five-minute window those counts are reported on; and both adjustabilities. Rows the
//! issue that prompted this suite never cited are pinned beside the ones it did, because the
//! rule is about every code of these catalogs. Each row is read through BOTH the default-quota
//! listing and the code-keyed single read, because the code is what a client acts on.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `served_facts`) is the one `quota_workflow.rs` owns.

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Client, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The `AWS/Usage` display names the metered rows below are published under.
const CLOUDTRAIL_USAGE_SERVICE: &str = "CloudTrail";
const WORKSPACES_USAGE_SERVICE: &str = "WorkSpaces";

/// The one sentence AWS CloudTrail publishes on every row of its per-API throttle class.
const CLOUDTRAIL_THROTTLE_SENTENCE: &str =
    "The maximum number of operation requests you can make per second without being throttled.";

/// Every service code this suite reads a catalog of.
const SERVICE_CODES: &[&str] = &[
    "cassandra",
    "cloudtrail",
    "codedeploy",
    "codepipeline",
    "mediaconnect",
    "sns",
    "workspaces",
];

/// The rows these catalogs publish under the codes a recorded listing states the quota of.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each of the seven service
/// codes above, which states WHICH quota each code below names and the members it publishes for
/// it. A member no source states is left out of the pinned row (`Description` through
/// `RowSentence::Unpublished`), so nothing here asserts a text this emulator worded itself.
fn bound_rows() -> Vec<PublishedRow> {
    vec![
        // cassandra — the KEYSPACES of one Region: a bare count, published as raisable, whose
        // sentence words the plane as the keyspaces that may be created per region.
        published_row("cassandra", "L-677FFD22", "Keyspaces per region", 256.0).describe(
            "The maximum number of keyspaces that can be created per region.",
        ),
        // cassandra — the size of ONE Amazon S3 object an import may read: a size measured in
        // GIGABYTES at a three-figure limit, published as a ceiling that cannot be lifted.
        published_row(
            "cassandra",
            "L-D5E49767",
            "Max S3 object size for import from Amazon S3",
            100.0,
        )
        .unit("Gigabytes")
        .fixed()
        .describe("The maximum size of a single Amazon S3 object in an import operation."),
        // cassandra — the SCHEMA size: the same class in BYTES at a six-figure limit, whose
        // sentence states the size FOR a table schema and closes with the quotas-page
        // reference.
        published_row("cassandra", "L-E08A04C1", "Max Schema size", 358_400.0)
            .unit("Bytes")
            .fixed()
            .describe(
                "The maximum size for a table schema. For more information, see \
                 https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
            ),
        // cassandra — the TABLES one UDT may be referenced by, whose sentence words the plane
        // as the tables that may REFER TO A PARTICULAR UDT and capitalises the count in it.
        published_row(
            "cassandra",
            "L-089904FB",
            "Max number of tables per UDT",
            100.0,
        )
        .describe("The Maximum number of tables that can refer to a particular UDT."),
        // cassandra — the DIRECT PARENT UDTs of one UDT: the other side of the nesting
        // relationship whose child plane is published under `L-F90953AC`, at the same ten. Its
        // own sentence no source available here states, so nothing about its text is pinned.
        published_row(
            "cassandra",
            "L-C63C913D",
            "Max amount of direct parent UDTs per UDT",
            10.0,
        ),
        // cassandra — a row THIS SUITE'S ISSUE NEVER CITED: the clustering-key size, a measured
        // size the same catalog publishes as fixed, which a shifted binding beside it must
        // leave alone.
        published_row("cassandra", "L-0659E12E", "Max clustering key size", 850.0)
            .unit("Bytes")
            .fixed()
            .describe(
                "The maximum combined size of all clustering columns. Up to 4 bytes of \
                 additional storage are added to the raw size of each clustering column for \
                 metadata. For more information, see \
                 https://docs.aws.amazon.com/keyspaces/latest/devguide/quotas.html",
            ),
        // cloudtrail — the DASHBOARD-UPDATE throttle: the per-API class over its one-second
        // window, metered by that API's own call count, at the ONE transaction a second this
        // service publishes its plane writes at.
        published_row(
            "cloudtrail",
            "L-531B4597",
            "Transactions per second (TPS) for the UpdateDashboard API",
            1.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "UpdateDashboard"))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        // cloudtrail — the QUERY-START throttle, the one row of this class published at THREE
        // transactions a second.
        published_row(
            "cloudtrail",
            "L-EBC99F5D",
            "Transactions per second (TPS) for the StartQuery API",
            3.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "StartQuery"))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        published_row(
            "cloudtrail",
            "L-8191F390",
            "Transactions per second (TPS) for the StartDashboardRefresh API",
            1.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(
            CLOUDTRAIL_USAGE_SERVICE,
            "StartDashboardRefresh",
        ))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        published_row(
            "cloudtrail",
            "L-08F66A51",
            "Transactions per second (TPS) for the SearchSampleQueries API",
            10.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "SearchSampleQueries"))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        published_row(
            "cloudtrail",
            "L-82338BB4",
            "Transactions per second (TPS) for the UpdateEventDataStore API",
            1.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "UpdateEventDataStore"))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        // cloudtrail — a row THIS SUITE'S ISSUE NEVER CITED: the tag-write throttle, published
        // at one transaction a second under the code the recorded listing binds it to.
        published_row(
            "cloudtrail",
            "L-0DE8FCE1",
            "Transactions per second (TPS) for the AddTags API",
            1.0,
        )
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(CLOUDTRAIL_USAGE_SERVICE, "AddTags"))
        .describe(CLOUDTRAIL_THROTTLE_SENTENCE),
        // codedeploy — the AWS LAMBDA TRAFFIC-SHIFT window: a span published as a plain count
        // at a four-figure limit, in this service's bare count voice.
        published_row(
            "codedeploy",
            "L-86A1A2E1",
            "Minutes between the first and last traffic shift during an AWS Lambda canary or \
             linear deployment",
            2880.0,
        )
        .fixed()
        .describe(
            "Maximum number of minutes between the first and last traffic shift during an AWS \
             Lambda canary or linear deployment",
        ),
        // codedeploy — the ALARMS of one deployment group, one of the two rows this service
        // publishes in its ARTICLE voice rather than its bare count one.
        published_row(
            "codedeploy",
            "L-9F835576",
            "Associated alarms per deployment group",
            50.0,
        )
        .describe("The maximum number of alarms associated with a deployment group"),
        // codepipeline — the ACTION TIMEOUT, a span published as a plain count at ONE of the
        // hours its own sentence counts in.
        published_row("codepipeline", "L-5AA45A27", "Action timeout", 1.0)
            .describe("The length of time in hours before any other action times out"),
        // codepipeline — the CodeDeploy ECS (Blue/Green) action timeout, whose sentence counts
        // the days before that ACTION times out rather than a deployment of it.
        published_row(
            "codepipeline",
            "L-87C878A5",
            "AWS CodeDeploy ECS (Blue/Green) action timeout",
            5.0,
        )
        .describe(
            "The length of time, in days, before an AWS CodeDeploy ECS (Blue/Green) action times \
             out",
        ),
        // mediaconnect — the bridges ONE GATEWAY may have: a count on one gateway rather than
        // on the account's Region, published as fixed.
        published_row("mediaconnect", "L-075679EF", "Bridges", 40.0)
            .fixed()
            .describe("The maximum number of bridges that a gateway can have."),
        // sns — the TRANSACTIONAL SMS delivery rate: a count of the messages of one class
        // delivered per second, published over NO window at all.
        published_row(
            "sns",
            "L-CC5551AD",
            "Transactional SMS Message Delivery Rate per Second",
            20.0,
        )
        .fixed()
        .describe("The maximum number of transactional SMS messages delivered per second."),
        // sns — the PROMOTIONAL SMS delivery rate: the same class over the one-second window
        // that listing states for it.
        published_row(
            "sns",
            "L-6635B4C9",
            "Promotional SMS Message Delivery Rate per Second",
            20.0,
        )
        .fixed()
        .period(1, "SECOND")
        .describe("The maximum number of promotional SMS messages delivered per second."),
        // sns — a row THIS SUITE'S ISSUE NEVER CITED: the EMAIL delivery rate, which the same
        // service words as the messages delivered TO a channel's endpoints, so the SMS wording
        // above cannot be spread over it.
        published_row("sns", "L-7E62C088", "Email Delivery Rate per Second", 10.0)
            .fixed()
            .period(1, "SECOND")
            .describe("The maximum number of messages delivered to email endpoints per second."),
        // workspaces — the IP ACCESS CONTROL GROUPS of the account's Region: a counted plane,
        // metered by that plane's RESOURCE count over the five-minute window those counts are
        // reported on, at a three-figure limit.
        published_row("workspaces", "L-0E312A12", "IP access control groups", 100.0)
            .fixed()
            .period(5, "MINUTE")
            .metered(resource_count(
                WORKSPACES_USAGE_SERVICE,
                "IPAccessControlGroup",
            ))
            .describe(
                "The maximum number of IP access control groups in this account in the current \
                 Region.",
            ),
        // workspaces — a hardware-bundle plane of the same class at the ZERO a new account
        // starts at: a resource count, never the per-second call count of an API.
        published_row(
            "workspaces",
            "L-C76331EA",
            "Graphics.gr6f.4xlarge WorkSpaces",
            0.0,
        )
        .period(5, "MINUTE")
        .metered(resource_count(
            WORKSPACES_USAGE_SERVICE,
            "GraphicsGr6f4xlargeWorkSpace",
        ))
        .describe(
            "The maximum number of Graphics.gr6f.4xlarge WorkSpaces in this account in the \
             current Region.",
        ),
        // workspaces — the General Purpose STANDARD streaming instances of the account's
        // WorkSpaces Pools, whose sentence counts the INSTANCES that can be used for those
        // pools where the row's own name calls them streaming instances.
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
        ))
        .describe(
            "The maximum number of General Purpose Standard instances that can be used for \
             WorkSpaces Pools in this account in the current Region.",
        ),
    ]
}

/// `(ServiceCode, the code a binding vacated, the plane published under it now)`: a plane a
/// sourced binding took to its own code answers the code that binding left, so that code goes
/// on answering a row — a code AWS publishes a quota under that resolved to nothing would make
/// a quota that exists in AWS look nonexistent.
const MOVED_ONTO: &[(&str, &str, &str)] = &[
    (
        "cassandra",
        "L-2FC1B9A1",
        "Max number of multi-Region replicas per table",
    ),
    (
        "cloudtrail",
        "L-EF071748",
        "Transactions per second (TPS) for the DisableFederation API",
    ),
    (
        "cloudtrail",
        "L-B643CFE7",
        "Transactions per second (TPS) for the CancelQuery API",
    ),
    (
        "cloudtrail",
        "L-88C956C4",
        "Transactions per second (TPS) for the GetResourcePolicy API",
    ),
    (
        "cloudtrail",
        "L-9387CED7",
        "Transactions per second (TPS) for the GetTrailStatus API",
    ),
    ("workspaces", "L-BCACAEBC", "WorkSpaces Images"),
];

/// The quota NAMES these catalogs publish under NO code: each is a plane a binding above
/// displaced for which no code was vacated and no source available here states one. Minting a
/// code would publish a quota under an identity AWS never assigned it, and leaving the plane
/// under the code it moved off would answer two quotas with one code.
const UNPUBLISHED: &[(&str, &str)] = &[
    ("cassandra", "Max TTL"),
    ("codedeploy", "Minutes a deployment lifecycle event can run"),
    ("codepipeline", "Other action timeout"),
    ("sns", "Message Attributes per Message"),
    ("workspaces", "Rate of DescribeWorkspaceBundles requests"),
];

/// The table has to span the classes a shifted binding gets wrong, or the pinned rows prove
/// nothing about a row of another shape.
#[test]
fn the_pinned_table_spans_the_classes_a_binding_can_get_wrong() {
    let rows = bound_rows();
    let services: std::collections::BTreeSet<&str> =
        rows.iter().map(|row| row.service_code).collect();
    let units: std::collections::BTreeSet<&str> = rows.iter().map(|row| row.unit).collect();
    let windows: std::collections::BTreeSet<Option<&str>> = rows
        .iter()
        .map(|row| row.period.map(|(_, unit)| unit))
        .collect();
    let metrics: std::collections::BTreeSet<Option<&str>> = rows
        .iter()
        .map(|row| row.metric.as_ref().map(|metric| metric.metric_name))
        .collect();
    let limits: std::collections::BTreeSet<u64> = rows.iter().map(|row| row.value as u64).collect();
    assert_eq!(
        (
            services.len(),
            units.len(),
            windows.len(),
            metrics.len(),
            limits.len() >= 10,
            rows.iter().any(|row| row.adjustable),
            rows.iter().any(|row| !row.adjustable),
        ),
        (7, 3, 3, 3, true, true, true),
        "case table: expected all seven catalogs {services:?}, three units {units:?}, three \
         windows {windows:?}, three measurement classes {metrics:?} and both adjustabilities, \
         over at least ten distinct limits {limits:?}"
    );
}

/// RULE: every member of the row published under a code belongs to the quota that code names,
/// read through the default-quota listing and through the code-keyed single read alike.
#[tokio::test]
async fn a_code_publishes_every_member_of_its_own_quota() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here are
    // the quota's own.
    for region in ["us-east-1", "eu-west-2"] {
        let caller = client(&engine, region);
        // One walk of each catalog per Region: the rows below are read out of these maps rather
        // than relisting a service's whole catalog once per pinned row.
        let mut catalogs: std::collections::BTreeMap<&str, _> = std::collections::BTreeMap::new();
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
                    "case {case}: the modelled bound is {DESCRIPTION_MAX_LENGTH} characters, got \
                     {}",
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
    }
}

/// RULE: a plane whose code a sourced binding took answers the code that binding vacated, or no
/// code at all where it vacated none, and within a catalog one quota answers exactly one code.
#[tokio::test]
async fn a_displaced_plane_answers_the_vacated_code_or_none() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for service_code in SERVICE_CODES {
        let defaults = default_quotas_by_code(&caller, service_code).await;

        for (_, code, moved) in MOVED_ONTO
            .iter()
            .filter(|(service, _, _)| service == service_code)
        {
            let case = format!("{service_code}/{code}");
            let row = defaults
                .get(*code)
                .unwrap_or_else(|| panic!("case {case}: the published catalog carries this code"));
            assert_eq!(
                row["QuotaName"].as_str(),
                Some(*moved),
                "case {case}: expected the plane the binding displaced onto this code, got {row}"
            );
        }

        for (_, quota_name) in UNPUBLISHED
            .iter()
            .filter(|(service, _)| service == service_code)
        {
            let carrying = codes_publishing(&defaults, quota_name);
            assert!(
                carrying.is_empty(),
                "case {service_code} {quota_name:?}: a plane with no code of its own is published \
                 under no row, got it under {carrying:?}"
            );
        }

        let mut by_name: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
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
