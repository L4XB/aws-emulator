// SPDX-License-Identifier: CC0-1.0

//! A default-quota row carries the quota AWS publishes under ITS OWN `QuotaCode`, with that
//! quota's own published TEXT, asserted over the seven catalogs this group covers
//! (`apigateway`, `athena`, `codecatalyst`, `ecr`, `elasticfilesystem`,
//! `elasticloadbalancing` and `quicksight`).
//!
//! THE RULE: for a given `ServiceCode`, `ListAWSDefaultServiceQuotas` serves the default
//! quotas that service publishes, one row per published `QuotaCode`, each row carrying the
//! `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and
//! `Description` AWS publishes UNDER THAT CODE — verbatim, never a neighbouring quota's and
//! never a paraphrase of the text — and a code AWS publishes answers a row rather than
//! nothing. So:
//!
//! * BINDING: each pinned code is published exactly once in its service's catalog and reports
//!   its own quota's members, through the listing and through the single
//!   `GetAWSDefaultServiceQuota` read alike.
//! * TEXT: where AWS's own sentence for the code is stated, the row publishes that sentence
//!   character for character — a shortened, re-worded or punctuation-shifted sentence is a
//!   sentence AWS never returns.
//! * IDENTITY: one quota is published under one code, so a plane whose code a sourced binding
//!   took answers that code no longer — it is published under the code AWS publishes it under,
//!   or, where no source names one, under no row at all.
//!
//! SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each of the seven service
//! codes, which states which quota a code publishes and the members it publishes under it, as
//! `src/state/quota_rows/*.rs` carries them row by row. Where that recording states a quota
//! but not one of its members, the row tables name beside the row the class the member was
//! taken from and this suite pins nothing about such a sentence
//! ([`RowSentence::Unpublished`]). No value here is a per-run one: a published catalog row is
//! the same for every caller and every Region.
//!
//! The table spans what the rule generalises over rather than repeating one recorded row:
//! seven services; counted planes beside an API replenishment RATE, sizes in bytes and
//! gigabytes, a timeout and a connection duration in seconds and a length counted in `None`;
//! adjustable rows beside hard limits; limits from 1 to 1 048 576; the one-second window a
//! rate is published over, the five-minute window a resource count is published over and rows
//! published over no window at all; rows metered by an `AWS/Usage` call count, rows metered by
//! a resource count and rows metered by nothing; and sentences this catalog cites beside rows
//! whose own text no source states.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `served_facts`, `call_count`, `resource_count`, `pinned_sentence`) is the
//! one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Client, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The seven catalogs this suite covers.
const SERVICE_CODES: &[&str] = &[
    "apigateway",
    "athena",
    "codecatalyst",
    "ecr",
    "elasticfilesystem",
    "elasticloadbalancing",
    "quicksight",
];

/// The `AWS/Usage` display name Amazon Athena publishes its call counts under.
const ATHENA_USAGE_SERVICE: &str = "Athena";

/// The `AWS/Usage` display name Elastic Load Balancing publishes its resource counts under.
const ELB_USAGE_SERVICE: &str = "Elastic Load Balancing";

/// The sentence Athena publishes for every row of its API replenishment-rate class, around
/// the row's own API name.
macro_rules! replenishment_rate_sentence {
    ($api:literal) => {
        concat!(
            "Maximum call rate per second for ",
            $api,
            " API in this account in the current Region. For this API, the service adds \
             tokens to your account at a fixed rate. One token allows you to make one API \
             call. You accumulate tokens for an API up to a maximum of (Replenishment rate \
             quota of the API * Burst multiplier quota of the API)"
        )
    };
}

/// The rows this suite pins, one block per service code.
const ROWS: &[PublishedRow] = &[
    // apigateway — the WebSocket planes the recording states the text and the limit of: the
    // IDLE timeout of a connection and the DURATION one connection may last, both counted in
    // seconds and published as hard limits, each with a sentence of the quota's own rather
    // than a counted-plane phrase.
    published_row(
        "apigateway",
        "L-60AC41CD",
        "WebSocket Idle Connection Timeout",
        600.0,
    )
    .unit("Seconds")
    .fixed()
    .describe("WebSocket API idle connection timeout."),
    published_row(
        "apigateway",
        "L-A6CCE716",
        "Connection duration for WebSocket API",
        7200.0,
    )
    .unit("Seconds")
    .fixed()
    .describe("Maximum duration for WebSocket API connection."),
    // Two SIZE planes of the same service, published in bytes at limits three orders of
    // magnitude apart: the cached response AWS publishes a mebibyte for, and the
    // documentation one page may carry.
    published_row(
        "apigateway",
        "L-CC2525B6",
        "Maximum Cached Response Size",
        1_048_576.0,
    )
    .unit("Bytes")
    .fixed()
    .describe("Maximum size of cached response in bytes"),
    published_row(
        "apigateway",
        "L-45CC0E8B",
        "Maximum Documentation Size per ProductRestEndpointPage",
        32_768.0,
    )
    .unit("Bytes")
    .fixed()
    .describe("The maximum documentation size per ProductRestEndpointPage"),
    // A LENGTH counted in the `None` this service publishes a length in, whose sentence
    // counts the URL's CHARACTERS, and a counted plane of one HTTP API, whose sentence counts
    // what an API may INCLUDE.
    published_row("apigateway", "L-A7033131", "Regional API URL Length", 10_240.0)
        .fixed()
        .describe("Length, in characters, of the URL for a regional API"),
    published_row("apigateway", "L-65B5C802", "Routes per HTTP API", 300.0)
        .describe("The maximum number of routes that you can include in an HTTP API"),
    // athena — the replenishment rate of one API's token bucket: a rate over the class's
    // one-second window, metered by that API's own call count and carrying the class's
    // token-bucket sentence with the API named in it.
    published_row(
        "athena",
        "L-52EFA794",
        "Replenishment rate of BatchGetQueryExecution API calls",
        10.0,
    )
    .period(1, "SECOND")
    .metered(call_count(ATHENA_USAGE_SERVICE, "BatchGetQueryExecution"))
    .describe(replenishment_rate_sentence!("BatchGetQueryExecution")),
    // A concurrency plane of the same service, published as a hard limit with the sentence
    // stated under its code, and the service's QUEUED-TASK plane, a code the recording states
    // a name and a limit for and no sentence at all.
    published_row("athena", "L-5A8D5237", "Apache Spark DPU concurrency", 160.0)
        .fixed()
        .describe(
            "The maximum number of DPUs you can consume concurrently for Apache Spark \
             calculations.",
        ),
    published_row("athena", "L-D66AE652", "Athena Queued Tasks", 3000.0),
    // codecatalyst — four planes the recording states a code, a name and a limit for and no
    // sentence under any of them, published both ways round on adjustability: the space's
    // MEMBERS as adjustable, the issue's labels and comments and the test report's cases as
    // hard limits.
    published_row("codecatalyst", "L-C2FE829E", "Space members", 10_000.0),
    published_row("codecatalyst", "L-C026D5A5", "Labels per issue", 50.0).fixed(),
    published_row("codecatalyst", "L-E32C40D7", "Comments per issue", 1000.0).fixed(),
    published_row(
        "codecatalyst",
        "L-28BEA8AE",
        "Test cases per test report",
        20_000.0,
    )
    .fixed(),
    // ecr — the two rows whose published text the recording states in full: a sentence with no
    // closing stop, and one whose SECOND sentence states what the limit applies to. A row
    // served with either shortened publishes text AWS never returns.
    published_row("ecr", "L-8BE1781E", "Rules per lifecycle policy", 50.0)
        .fixed()
        .describe("The maximum number of rules in a lifecycle policy"),
    published_row("ecr", "L-EF8F6F4E", "Layer parts", 4200.0)
        .fixed()
        .describe(
            "The maximum number of layer parts. This is only applicable if you are using \
             Amazon ECR API actions directly to initiate multipart uploads for image push \
             operations.",
        ),
    // elasticfilesystem — every row of this service whose sentence the recording states, each
    // naming the plane the limit is counted ON: the locks held per FILE across connected
    // instances and users, against the locks held for each unique MOUNT across unique
    // file/process pairs, which are two different quotas.
    published_row("elasticfilesystem", "L-509A1582", "EFS file locks", 512.0)
        .fixed()
        .describe(
            "The maximum number of locks per file across all instances connected and users \
             accessing the file",
        ),
    published_row(
        "elasticfilesystem",
        "L-C8C0D2A0",
        "Locks across unique file/process pairs",
        65_536.0,
    )
    .fixed()
    .describe(
        "The maximum number of locks that can occur at the same time for each unique mount \
         on an NFS client, across all unique file/process pairs",
    ),
    published_row(
        "elasticfilesystem",
        "L-3D348029",
        "Security groups per mount target",
        5.0,
    )
    .fixed()
    .describe(
        "The maximum number of security groups that you can apply to a single EFS mount \
         target",
    ),
    published_row("elasticfilesystem", "L-F3C5D9EF", "Directory depth", 1000.0)
        .fixed()
        .describe(
            "The maximum number of levels, or depth, that you can have within a single \
             directory",
        ),
    published_row(
        "elasticfilesystem",
        "L-6D380DD0",
        "Mount targets per Availability Zone",
        1.0,
    )
    .fixed()
    .describe(
        "The maximum number of EFS mount targets that you can have in an Availability Zone",
    ),
    published_row("elasticfilesystem", "L-A139E5A7", "File hard links", 177.0)
        .fixed()
        .describe("The maximum number of hard links that you can have for each file"),
    // elasticloadbalancing — the PROXY plane of the Region: a count over the five-minute
    // window those counts are published on, metered by the `Proxy` series the recording
    // states for it. The `Resource` dimension is the key a client reads the plane's usage
    // with, so a row carrying another dimension matches no metric at all.
    published_row("elasticloadbalancing", "L-643C34F9", "Proxies per Region", 25.0)
        .period(5, "MINUTE")
        .metered(resource_count(ELB_USAGE_SERVICE, "Proxy"))
        .describe("The maximum number of Proxies per Region"),
    // A plane counted inside ONE balancer, metered by its own resource count and over no
    // window, and a reserved-capacity plane published with no series at all.
    published_row(
        "elasticloadbalancing",
        "L-CE3125E5",
        "Registered Instances per Classic Load Balancer",
        1000.0,
    )
    .metered(resource_count(
        ELB_USAGE_SERVICE,
        "RegisteredInstancesPerClassicLoadBalancer",
    ))
    .describe("The maximum number of instances that can be registered per Classic Load Balancer"),
    published_row(
        "elasticloadbalancing",
        "L-0BB7B635",
        "Reserved Application Load Balancer Capacity Units (LCU) per Application Load Balancer",
        15_000.0,
    )
    .describe(
        "The maximum number of Reserved Application Load Balancer Capacity Units (LCU) per \
         Load Balancer",
    ),
    // quicksight — the three rows whose published sentence the recording states, each a
    // paraphrase away from the text AWS returns, and the SIZE plane of a space, a code the
    // recording states a name, a limit, a unit and an adjustability for and no sentence.
    published_row(
        "quicksight",
        "L-CD5C557E",
        "In-folder conversation history retention in days",
        750.0,
    )
    .fixed()
    .describe("The number of days conversation history in a folder is retained before deletion."),
    published_row(
        "quicksight",
        "L-BFCA054D",
        "Amazon Quick Automate Maximum Triggers per Automation",
        30.0,
    )
    .fixed()
    .describe("Maximum number of triggers allowed per automation in Amazon Quick Automate"),
    published_row(
        "quicksight",
        "L-FF353768",
        "Maximum active sessions per user",
        3.0,
    )
    .fixed()
    .describe("The maximum number of concurrent active sessions a user can have."),
    published_row(
        "quicksight",
        "L-4A8A5E70",
        "Maximum total size of uploaded files per space",
        1.0,
    )
    .unit("Gigabytes")
    .fixed(),
];

/// The planes a sourced binding above DISPLACED and for which no source available here names
/// a code: published under NO row, rather than under a neighbouring quota's code or under a
/// code minted for them here.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each service code states the
/// quota published under every code this catalog had served these planes from, while naming no
/// code for the planes themselves.
const UNCITED: &[(&str, &str)] = &[
    ("apigateway", "Usage plans per account per Region"),
    ("apigateway", "Total combined size of all header values"),
];

/// Every catalog this suite walks, each keyed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// Every pinned code publishes the quota its OWN code carries — name, limit, unit,
/// adjustability, window, series and sentence — through the listing and through the single
/// default read alike.
#[tokio::test]
async fn a_row_carries_the_text_published_under_its_own_code() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the code to be published, got the codes {:?}",
                    catalogs[row.service_code].keys().collect::<Vec<_>>()
                )
            });
        let read = caller.ok("GetAWSDefaultServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            &read, listed,
            "case {case}: the listing carries the record the single read returns, got {read} \
             and {listed}"
        );
        assert_eq!(
            served_facts(&read),
            row.expected_facts(),
            "case {case}: expected the members published under this code, got {read}"
        );
        match pinned_sentence(row) {
            Some(sentence) => assert_eq!(
                read["Description"],
                json!(sentence),
                "case {case}: expected the sentence published under this code, got {read}"
            ),
            None => assert!(
                read["Description"].as_str().is_none_or(|served| {
                    !served.is_empty() && served.chars().count() <= DESCRIPTION_MAX_LENGTH
                }),
                "case {case}: a row publishes one sentence inside the modelled bound or none \
                 at all, got {read}"
            ),
        }
    }
}

/// One quota is published under ONE code: a pinned row is the only holder of its quota, and a
/// plane a sourced binding displaced, for which no source names a code, is published under no
/// row at all.
#[tokio::test]
async fn a_displaced_plane_answers_the_code_it_left_no_longer() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");
    let catalogs = catalogs(&caller).await;

    for (service_code, displaced) in UNCITED {
        let holders = codes_publishing(&catalogs[*service_code], displaced);
        assert!(
            holders.is_empty(),
            "case {service_code} {displaced:?}: a plane with no code of its own is published \
             under no row, got {holders:?}"
        );
    }

    for row in ROWS {
        let holders = codes_publishing(&catalogs[row.service_code], row.quota_name);
        assert_eq!(
            holders,
            vec![row.quota_code],
            "case {} {:?}: expected the quota under exactly its own code, got {holders:?}",
            row.service_code,
            row.quota_name
        );
    }

    // Over the WHOLE catalog of each covered service, not only the rows pinned above: a
    // `QuotaName` names one quota and a published sentence describes one quota, so no row
    // borrows a neighbour's identity or a neighbour's text.
    for service_code in SERVICE_CODES {
        let mut by_name: BTreeMap<&str, &str> = BTreeMap::new();
        let mut by_sentence: BTreeMap<&str, &str> = BTreeMap::new();
        for (code, quota) in &catalogs[service_code] {
            let name = quota["QuotaName"].as_str().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "case {service_code}/{code}: expected the quota's own name, got {quota}"
            );
            if let Some(held) = by_name.insert(name, code) {
                panic!(
                    "case {service_code} {name:?}: one quota is published under one code, got \
                     both {held} and {code}"
                );
            }
            if let Some(sentence) = quota["Description"].as_str() {
                if let Some(held) = by_sentence.insert(sentence, code) {
                    panic!(
                        "case {service_code} {sentence:?}: a sentence describes ONE quota, got \
                         both {held} and {code}"
                    );
                }
            }
        }
    }
}

/// A guard on the TABLE above rather than on the emulator: the rows must span the class the
/// rule generalises over, or the assertions are one recorded row shape repeated.
#[test]
fn the_pinned_table_spans_the_class() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a row from each covered catalog, got {services:?}"
    );

    let units: BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    assert!(
        units.len() >= 4,
        "expected the table to span the units a row is published in, got {units:?}"
    );

    let windows: BTreeSet<Option<(i64, &str)>> = ROWS.iter().map(|row| row.period).collect();
    assert!(
        windows.len() >= 3,
        "expected the table to span the windows a row is published over, got {windows:?}"
    );

    assert!(
        ROWS.iter().any(|row| row.adjustable) && ROWS.iter().any(|row| !row.adjustable),
        "expected the table to span both adjustabilities"
    );
    assert!(
        ROWS.iter().any(|row| row
            .metric
            .as_ref()
            .is_some_and(|metric| metric.metric_name == "CallCount"))
            && ROWS.iter().any(|row| row
                .metric
                .as_ref()
                .is_some_and(|metric| metric.metric_name == "ResourceCount"))
            && ROWS.iter().any(|row| row.metric.is_none()),
        "expected the table to span the metric shapes a row publishes"
    );
    assert!(
        ROWS.iter().any(|row| pinned_sentence(row).is_some())
            && ROWS.iter().any(|row| pinned_sentence(row).is_none()),
        "expected the table to span both sentence provenances"
    );

    let values: BTreeSet<String> = ROWS.iter().map(|row| row.value.to_string()).collect();
    assert!(
        values.len() >= 10,
        "expected the table to span the limits a row is published at, got {values:?}"
    );
}
