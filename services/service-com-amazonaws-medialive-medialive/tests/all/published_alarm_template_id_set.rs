// SPDX-License-Identifier: CC0-1.0

//! WHICH cloudwatch alarm templates the AWS-provided catalog serves, end to end
//! over the restJson1 wire.
//!
//! The rule under test: the AWS-provided alarm template catalog is published
//! reference data, so a listing of it reports exactly the templates the service
//! publishes — every published id is there and no id outside the published set
//! is, in every region, in every process and however the listing is asked for.
//! An id that is not one the service publishes is indistinguishable from one
//! that is (`CloudWatchAlarmTemplateSummary$Id`: "A cloudwatch alarm template's
//! id. AWS provided templates have ids that start with `aws-`", target
//! `__stringMin7Max11PatternAws097`), so a client that pins a published
//! template by id, or that treats the catalog as the set of alarms MediaLive
//! publishes, can only rely on the set being the published one.
//!
//! The rows are EVERY published template id, read through two regional
//! endpoints of two emulators and through each listing form a request can ask
//! for; the ids quoted in prose by the reports of this catalog are two of them.
//! `crate::published_catalog_identity` is the suite about what ONE published id
//! carries; this one is about the SET.

use std::collections::BTreeSet;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{is_aws_provided, list_entries, percent_encoded, reported, TEMPLATES};
use crate::wire::{call_in_region, medialive, DEFAULT_REGION};

/// A second region, so the set is read through two regional endpoints: the
/// catalog belongs to the service, not to a region's account.
const OTHER_REGION: &str = "eu-central-1";

/// The ids the service publishes this region's AWS-provided alarm templates
/// under.
///
/// WRITTEN OUT, because a published id is opaque data the service assigns to one
/// catalog entry and nothing in the model derives it: the form is the `Id`
/// member's ("AWS provided templates have ids that start with `aws-`", inside
/// `__stringMin7Max11PatternAws097`) and the SET is the one the recordings of
/// this catalog report for it. It is the same in every account and every region,
/// which is what makes it safe to spell out here.
const PUBLISHED_TEMPLATE_IDS: [&str; 56] = [
    "aws-0253256",
    "aws-0563153",
    "aws-0799931",
    "aws-0977191",
    "aws-1006000",
    "aws-1122228",
    "aws-1407899",
    "aws-1498844",
    "aws-1535630",
    "aws-1914959",
    "aws-2065749",
    "aws-2548612",
    "aws-2603472",
    "aws-2623530",
    "aws-2852626",
    "aws-3173427",
    "aws-3578102",
    "aws-4123215",
    "aws-4376304",
    "aws-4522757",
    "aws-4586609",
    "aws-4643724",
    "aws-4769925",
    "aws-5164293",
    "aws-5351038",
    "aws-5358904",
    "aws-5828488",
    "aws-5842505",
    "aws-5871361",
    "aws-6210853",
    "aws-6316420",
    "aws-6394869",
    "aws-6438270",
    "aws-6655792",
    "aws-6720654",
    "aws-6726660",
    "aws-7115036",
    "aws-7179797",
    "aws-7398438",
    "aws-7458327",
    "aws-7475089",
    "aws-7592420",
    "aws-8052261",
    "aws-8216560",
    "aws-8435748",
    "aws-8530236",
    "aws-8557488",
    "aws-8618074",
    "aws-8755167",
    "aws-8905682",
    "aws-9195932",
    "aws-9344639",
    "aws-9554463",
    "aws-9694253",
    "aws-9829119",
    "aws-9936566",
];

/// The published set, as a set.
fn published() -> BTreeSet<String> {
    PUBLISHED_TEMPLATE_IDS
        .iter()
        .map(|id| (*id).to_string())
        .collect()
}

/// The `Id` of every template the SERVICE publishes, read off one listing of
/// `uri` signed for `region`, walking every page the listing is cut into.
async fn published_ids(
    router: &MultiServiceRouter,
    region: &str,
    uri: &str,
) -> BTreeSet<String> {
    list_entries(router, region, uri, "cloudWatchAlarmTemplates")
        .await
        .into_iter()
        .filter(is_aws_provided)
        .map(|template| reported(&template, "id"))
        .collect()
}

/// Rule: a listing of the catalog reports exactly the published template ids.
///
/// The rows differ along WHERE the catalog is read — two regions and two
/// processes — because a published set is the service's and not a region's or a
/// run's.
#[tokio::test]
async fn the_catalog_serves_exactly_the_published_template_ids() {
    let here = medialive();
    let elsewhere = medialive();
    let expected = published();
    assert_eq!(
        expected.len(),
        PUBLISHED_TEMPLATE_IDS.len(),
        "the published set must name each id once, got {} of {}",
        expected.len(),
        PUBLISHED_TEMPLATE_IDS.len()
    );

    for (case, router, region) in [
        ("the default region", &here, DEFAULT_REGION),
        ("another region", &here, OTHER_REGION),
        ("another emulator", &elsewhere, DEFAULT_REGION),
    ] {
        let served = published_ids(router, region, TEMPLATES).await;
        let missing: Vec<&String> = expected.difference(&served).collect();
        let unexpected: Vec<&String> = served.difference(&expected).collect();
        assert!(
            missing.is_empty(),
            "case {case:?}: expected every published template to be served, missing {missing:?}"
        );
        assert!(
            unexpected.is_empty(),
            "case {case:?}: expected no id the service does not publish, got {unexpected:?}"
        );
    }
}

/// Rule: the set does not depend on how the listing is asked for — the whole
/// listing, the AWS-provided scope and a page too small to hold the catalog all
/// report the same published ids, and each of them resolves that very template
/// through `GetCloudWatchAlarmTemplate` in a group the catalog publishes.
///
/// The rows are the listing forms a request can ask for, and then every
/// published id.
#[tokio::test]
async fn every_published_id_is_listed_and_resolves_whatever_is_asked_for() {
    let router = medialive();
    let expected = published();

    for (case, uri) in [
        ("the whole listing", TEMPLATES.to_string()),
        ("the AWS-provided scope", format!("{TEMPLATES}?scope=AWS")),
        ("a page of one", format!("{TEMPLATES}?maxResults=1")),
    ] {
        let served = published_ids(&router, DEFAULT_REGION, &uri).await;
        assert_eq!(
            served, expected,
            "case {case:?}: expected the published set, missing {:?}, unexpected {:?}",
            expected.difference(&served).collect::<Vec<&String>>(),
            served.difference(&expected).collect::<Vec<&String>>()
        );
    }

    // The groups the catalog publishes, which is what a published template's
    // `GroupId` has to name: a template is published IN a published group.
    let groups: BTreeSet<String> = list_entries(
        &router,
        DEFAULT_REGION,
        crate::support::GROUPS,
        "cloudWatchAlarmTemplateGroups",
    )
    .await
    .into_iter()
    .filter(is_aws_provided)
    .map(|group| reported(&group, "id"))
    .collect();

    for id in PUBLISHED_TEMPLATE_IDS {
        let case = format!("published template {id}");
        let uri = format!("{TEMPLATES}/{}", percent_encoded(id));
        let (status, template) = call_in_region(&router, DEFAULT_REGION, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the published id to resolve, got {status}: {template}"
        );
        assert_eq!(
            reported(&template, "id"),
            id,
            "case {case:?}: expected the id to resolve itself, got {template}"
        );
        assert_eq!(
            reported(&template, "arn"),
            format!("arn:aws:medialive:{DEFAULT_REGION}::cloudwatch-alarm-template:{id}"),
            "case {case:?}: expected the service-owned ARN built from the published id, got {:?}",
            template["arn"]
        );
        let group = reported(&template, "groupId");
        assert!(
            groups.contains(&group),
            "case {case:?}: expected the template to be published in a group the catalog \
             publishes, got {group:?} against {groups:?}"
        );
    }
}

/// Rule: a published template is READ-ONLY — it belongs to the service, so a
/// write to one changes nothing and the catalog still serves the same set
/// afterwards.
///
/// The rows differ along the write attempted (an update and a delete) and along
/// which published template it names, because the rule is about the catalog and
/// not about one entry.
#[tokio::test]
async fn a_write_to_a_published_template_leaves_the_set_as_published() {
    let router = medialive();
    let before = published_ids(&router, DEFAULT_REGION, TEMPLATES).await;

    for id in [
        PUBLISHED_TEMPLATE_IDS[0],
        PUBLISHED_TEMPLATE_IDS[PUBLISHED_TEMPLATE_IDS.len() / 2],
        PUBLISHED_TEMPLATE_IDS[PUBLISHED_TEMPLATE_IDS.len() - 1],
    ] {
        let uri = format!("{TEMPLATES}/{}", percent_encoded(id));
        for (case, method, body) in [
            (
                format!("PATCH {id}"),
                "PATCH",
                Some(serde_json::json!({ "description": "mine now" })),
            ),
            (format!("DELETE {id}"), "DELETE", None::<Value>),
        ] {
            let (status, answered) =
                call_in_region(&router, DEFAULT_REGION, method, &uri, body).await;
            assert!(
                status >= 400,
                "case {case:?}: expected a write to an AWS-provided template to be refused, got \
                 {status}: {answered}"
            );
        }
    }

    let after = published_ids(&router, DEFAULT_REGION, TEMPLATES).await;
    assert_eq!(
        after, before,
        "expected the refused writes to leave the published set alone, missing {:?}, \
         unexpected {:?}",
        before.difference(&after).collect::<Vec<&String>>(),
        after.difference(&before).collect::<Vec<&String>>()
    );
}
