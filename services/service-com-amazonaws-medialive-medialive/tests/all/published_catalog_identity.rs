// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY data of the AWS-provided cloudwatch alarm template catalog, end
//! to end over the restJson1 wire: the id each published template is published
//! under, and the instant each published group is published at.
//!
//! The rule both suites assert: a resource the service publishes region-wide is
//! reference data, so every member that identifies one published ENTRY — its
//! `Id` ("AWS provided templates have ids that start with `aws-`", target
//! `__stringMin7Max11PatternAws097`) and its `CreatedAt`/`ModifiedAt`
//! (`__timestampIso8601`, `@timestampFormat("date-time")`, `@required` on
//! `CloudWatchAlarmTemplateSummary` and
//! `CloudWatchAlarmTemplateGroupSummary`) — is carried WITH that entry: it is
//! the same on every call, in every region and in every process, it is not
//! computed from where the entry happens to sit in a response, and no two
//! entries of a kind share one. That is what lets a client pin a published
//! template by id, and cache the catalog and notice when AWS revises an entry.
//!
//! The rows differ along what the rule generalises over: every published
//! template and every published group (differing in the workflow family, the
//! target resource type, the metric and the settings), the listings a request
//! can ask for (the whole catalog, one group of it, the AWS-provided scope, and
//! the catalog beside templates the account created itself), two regions and two
//! processes. The entries the recordings of this catalog identify are single
//! rows of those tables, never the whole of one.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloud_watch_alarm_template_listing::required_members;
use crate::support::{
    create_in, is_aws_provided, list_entries, percent_encoded, reported, timestamp, GROUPS,
    TEMPLATES,
};
use crate::wire::{call_in_region, medialive, DEFAULT_REGION};

/// A second region, so the suites read the catalog through two regional
/// endpoints: a published entry belongs to the service, not to a region's
/// account, so its id and its publication instant are the same in both.
const OTHER_REGION: &str = "eu-central-1";

/// The publication instants the recordings of this catalog report, by the `Name`
/// of the group they report them for. Published data rather than a per-run
/// value: a group of the AWS-provided catalog exists in every account without
/// anybody creating it, so its `createdAt` is the same on every call, which is
/// what makes it safe to spell out here — and the rows span different years,
/// because the catalog was published incrementally rather than all at once.
const DISCLOSED_PUBLICATION_INSTANTS: [(&str, &str); 3] = [
    ("AWS-CloudFrontGeneralWorkflows", "2024-04-09T16:15:25.342Z"),
    (
        "AWS-MediaLiveUdpAndRtmpWorkflows",
        "2024-04-09T16:13:16.138Z",
    ),
    (
        "AWS-MediaTailorAdInsertionWorkflows",
        "2025-02-18T18:31:29.397Z",
    ),
];

/// The published templates the recordings of this catalog identify: the id the
/// service publishes each under, the id of the group that publishes it, the
/// metric it watches, the period it is evaluated over and the statistic it is
/// evaluated on. Catalog content, the same in every account, so a client pins a
/// template by the id in this table.
const DISCLOSED_TEMPLATES: [(&str, &str, &str, i64, &str); 2] = [
    (
        "aws-0253256",
        "AWS-MediaLiveUdpAndRtmpWorkflows",
        "ChannelInputErrorSeconds",
        60,
        "Maximum",
    ),
    (
        "aws-0563153",
        "AWS-MediaLiveToMediaPackageWorkflows",
        "InputLossSeconds",
        60,
        "Maximum",
    ),
];

/// The prefix a published id carries and the length one has, as
/// `__stringMin7Max11PatternAws097` admits for an AWS-provided resource: the
/// prefix plus seven digits.
const PUBLISHED_ID_PREFIX: &str = "aws-";
const PUBLISHED_ID_LEN: usize = 11;

/// Every template the SERVICE publishes in `region`, keyed by its `Id`.
async fn published_templates_by_id(
    router: &MultiServiceRouter,
    region: &str,
) -> BTreeMap<String, Value> {
    list_entries(router, region, TEMPLATES, "cloudWatchAlarmTemplates")
        .await
        .into_iter()
        .filter(is_aws_provided)
        .map(|template| (reported(&template, "id"), template))
        .collect()
}

/// Every group the SERVICE publishes in `region`, keyed by its `Name`.
async fn published_groups_by_name(
    router: &MultiServiceRouter,
    region: &str,
) -> BTreeMap<String, Value> {
    list_entries(router, region, GROUPS, "cloudWatchAlarmTemplateGroups")
        .await
        .into_iter()
        .filter(is_aws_provided)
        .map(|group| (reported(&group, "name"), group))
        .collect()
}

/// The members that make a published template summary the entry it is, read out
/// of one response so two readings of the same entry can be compared whole.
fn identity(template: &Value) -> Value {
    json!({
        "arn": template["arn"],
        "groupId": template["groupId"],
        "name": template["name"],
        "targetResourceType": template["targetResourceType"],
        "comparisonOperator": template["comparisonOperator"],
        "statistic": template["statistic"],
        "metricName": template["metricName"],
        "period": template["period"],
        "evaluationPeriods": template["evaluationPeriods"],
        "datapointsToAlarm": template["datapointsToAlarm"],
        "threshold": template["threshold"],
        "treatMissingData": template["treatMissingData"],
        "createdAt": template["createdAt"],
    })
}

/// Rule: a published template's `Id` is carried with that entry — the published
/// prefix and seven digits, unique in the region, resolving that very template
/// through `GetCloudWatchAlarmTemplate`, and the same id for the same entry in
/// another region and in another process.
///
/// The rows are EVERY published template, read through two regional endpoints of
/// two emulators; the ids the recordings identify are two of them.
#[tokio::test]
async fn every_published_template_carries_the_id_the_catalog_assigns_it() {
    let here = medialive();
    let elsewhere = medialive();
    let catalog = published_templates_by_id(&here, DEFAULT_REGION).await;
    let other_region = published_templates_by_id(&here, OTHER_REGION).await;
    let other_process = published_templates_by_id(&elsewhere, DEFAULT_REGION).await;

    assert!(
        catalog.len() > 1,
        "expected the published catalog to hold templates, got {}",
        catalog.len()
    );

    let mut arns: BTreeSet<String> = BTreeSet::new();
    for (id, template) in &catalog {
        let case = format!("published template {id}");
        assert!(
            id.starts_with(PUBLISHED_ID_PREFIX)
                && id.len() == PUBLISHED_ID_LEN
                && id[PUBLISHED_ID_PREFIX.len()..]
                    .chars()
                    .all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected the published id form, {PUBLISHED_ID_PREFIX} and seven \
             digits, got {id:?}"
        );
        assert!(
            arns.insert(reported(template, "arn")),
            "case {case:?}: expected each published template its own ARN, got {:?} twice",
            reported(template, "arn")
        );

        // The id resolves that entry, which is what a client holding a published
        // id does with it.
        let (status, read) = call_in_region(
            &here,
            DEFAULT_REGION,
            "GET",
            &format!("{TEMPLATES}/{}", percent_encoded(id)),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the published id to resolve, got {status}: {read}"
        );
        assert_eq!(
            identity(&read),
            identity(template),
            "case {case:?}: expected the id to resolve the entry the listing reported, got {read}"
        );

        // The same id names the same entry elsewhere: the catalog belongs to the
        // service, so neither the region nor the process it is read through
        // changes which template an id names.
        for (other_case, other) in [
            (OTHER_REGION, &other_region),
            ("another emulator", &other_process),
        ] {
            let twin = other.get(id).unwrap_or_else(|| {
                panic!("case {case:?}/{other_case}: expected the same published id to be listed")
            });
            assert_eq!(
                reported(twin, "name"),
                reported(template, "name"),
                "case {case:?}/{other_case}: expected the id to name one published template, \
                 got {:?} against {:?}",
                reported(twin, "name"),
                reported(template, "name")
            );
            assert_eq!(
                reported(twin, "metricName"),
                reported(template, "metricName"),
                "case {case:?}/{other_case}: expected one alarm definition under the id, got \
                 {:?} against {:?}",
                reported(twin, "metricName"),
                reported(template, "metricName")
            );
        }
    }

    // The ids the recordings of this catalog identify name the alarms they
    // report under them.
    let groups = published_groups_by_name(&here, DEFAULT_REGION).await;
    for (id, group_name, metric, period, statistic) in DISCLOSED_TEMPLATES {
        let case = id;
        let template = catalog
            .get(id)
            .unwrap_or_else(|| panic!("case {case:?}: expected the published template to be listed"));
        let group = groups
            .get(group_name)
            .unwrap_or_else(|| panic!("case {case:?}: expected {group_name} to be published"));
        assert_eq!(
            reported(template, "groupId"),
            reported(group, "id"),
            "case {case:?}: expected the template to be published in {group_name}, got group \
             {:?}",
            reported(template, "groupId")
        );
        assert_eq!(
            reported(template, "metricName"),
            metric,
            "case {case:?}: expected the alarm on {metric:?}, got {:?}",
            template["metricName"]
        );
        assert_eq!(
            template["period"].as_i64(),
            Some(period),
            "case {case:?}: expected a period of {period} seconds, got {:?}",
            template["period"]
        );
        assert_eq!(
            reported(template, "statistic"),
            statistic,
            "case {case:?}: expected the {statistic:?} statistic, got {:?}",
            template["statistic"]
        );
    }
}

/// Rule: a published id is not a function of where the entry sits in a response
/// — the catalog is read through listings whose content and order differ (the
/// whole catalog, the AWS-provided scope, one group of it, and the catalog
/// beside templates the account created itself) and every published id still
/// names the same entry, with the same definition and the same publication
/// instant.
///
/// The rows are those four listings, each compared entry by entry against the
/// first reading of the catalog.
#[tokio::test]
async fn a_published_id_names_one_entry_however_the_listing_is_asked_for() {
    let router = medialive();
    let catalog = published_templates_by_id(&router, DEFAULT_REGION).await;
    let groups = published_groups_by_name(&router, DEFAULT_REGION).await;
    let host = reported(&groups["AWS-MediaLiveUdpAndRtmpWorkflows"], "id");

    // The account creates templates of its OWN, one in a published group and one
    // in a group of its own, so the listings below report a different set of
    // entries in a different order than the first reading did.
    let (status, own_group) = create_in(&router, DEFAULT_REGION, json!({ "name": "own-group" })).await;
    assert_eq!(
        status, 201,
        "setup: expected the account's own group to be created, got {status}: {own_group}"
    );
    for (name, group) in [
        ("own-in-published", host.as_str()),
        ("own-in-own", own_group["id"].as_str().unwrap_or_default()),
    ] {
        let mut body = required_members(name);
        body["groupIdentifier"] = json!(group);
        let (status, created) =
            call_in_region(&router, DEFAULT_REGION, "POST", TEMPLATES, Some(body)).await;
        assert_eq!(
            status, 201,
            "setup: expected the account's template {name:?} to be created, got {status}: \
             {created}"
        );
    }

    for (case, query) in [
        ("the whole listing", String::new()),
        ("the AWS-provided scope", "?scope=AWS".to_string()),
        (
            "one published group",
            format!("?groupIdentifier={}", percent_encoded(&host)),
        ),
        ("a page of one", "?maxResults=1".to_string()),
    ] {
        let uri = format!("{TEMPLATES}{query}");
        let (status, body) = call_in_region(&router, DEFAULT_REGION, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GET {uri} to be served, got {status}: {body}"
        );
        let listed: Vec<Value> = body["cloudWatchAlarmTemplates"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(is_aws_provided)
            .collect();
        assert!(
            !listed.is_empty(),
            "case {case:?}: expected the listing to report published templates, got {body}"
        );
        for template in listed {
            let id = reported(&template, "id");
            let known = catalog.get(&id).unwrap_or_else(|| {
                panic!("case {case:?}: expected the published id {id:?} to be one the catalog holds")
            });
            assert_eq!(
                identity(&template),
                identity(known),
                "case {case:?}: expected {id:?} to name the same published entry, got {template}"
            );
        }
    }
}

/// Rule: each published group reports the instant the catalog publishes THAT
/// group at, as its `CreatedAt` and its `ModifiedAt` — reference data, so the
/// instants the recordings of this catalog report are reported to the sub-second
/// precision a `date-time` carries, in the region the catalog is read through
/// and in a second process alike.
///
/// The rows are the published groups whose publication instants the recordings
/// identify, which differ in the year, the month and the sub-second part they
/// name, read through two regions and two emulators.
#[tokio::test]
async fn a_published_group_reports_the_publication_instant_the_catalog_records() {
    let here = medialive();
    let elsewhere = medialive();
    let readings = [
        (DEFAULT_REGION, published_groups_by_name(&here, DEFAULT_REGION).await),
        (OTHER_REGION, published_groups_by_name(&here, OTHER_REGION).await),
        (
            "another emulator",
            published_groups_by_name(&elsewhere, DEFAULT_REGION).await,
        ),
    ];

    let mut instants: BTreeSet<String> = BTreeSet::new();
    for (name, published_at) in DISCLOSED_PUBLICATION_INSTANTS {
        for (where_read, groups) in &readings {
            let case = format!("{name} read through {where_read}");
            let group = groups
                .get(name)
                .unwrap_or_else(|| panic!("case {case:?}: expected the group to be published"));
            assert_eq!(
                reported(group, "createdAt"),
                published_at,
                "case {case:?}: expected the instant the catalog publishes it at, got {:?}",
                group["createdAt"]
            );
            assert_eq!(
                reported(group, "modifiedAt"),
                published_at,
                "case {case:?}: expected a published group's modifiedAt to be its publication \
                 instant, got {:?}",
                group["modifiedAt"]
            );
            // The wire form is the modelled one: an ISO-8601 date-time string,
            // not the protocol's default epoch number.
            timestamp(&case, "createdAt", group);
        }
        assert!(
            instants.insert(published_at.to_string()),
            "case {name:?}: expected each published group its own publication instant, \
             got {published_at:?} twice"
        );
    }

    // A published template is published with its group, so it reports that
    // group's publication instant rather than one of its own.
    let groups = &readings[0].1;
    let templates = published_templates_by_id(&here, DEFAULT_REGION).await;
    for (id, group_name, ..) in DISCLOSED_TEMPLATES {
        let case = id;
        let template = templates
            .get(id)
            .unwrap_or_else(|| panic!("case {case:?}: expected the published template to be listed"));
        let group = &groups[group_name];
        assert_eq!(
            reported(template, "createdAt"),
            reported(group, "createdAt"),
            "case {case:?}: expected the publication instant of {group_name}, got {:?}",
            template["createdAt"]
        );
    }
}
