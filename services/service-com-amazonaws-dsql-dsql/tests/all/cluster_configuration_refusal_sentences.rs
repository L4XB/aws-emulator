// SPDX-License-Identifier: CC0-1.0

//! The SENTENCES the two cluster-configuration refusals this service decides itself
//! carry, end to end over the wire.
//!
//! RULE under test: a refusal Aurora DSQL states with its own text carries THAT text
//! — its fixed sentences exactly, with only the values the request carried filled into
//! the slots the class has — rather than a sentence composed from the member name and
//! the requirement it failed. Two classes, each asserted on every operation that
//! applies the check:
//!
//! * a `multiRegionProperties.witnessRegion` naming the cluster's own Region — the
//!   constraint both `CreateCluster` and `UpdateCluster` document ("The witness Region
//!   specified in multiRegionProperties.witnessRegion cannot be the same as the
//!   cluster's Region", `smithy_query(query="operation",
//!   operation="CreateCluster,UpdateCluster")`). The sentence names the member by the
//!   hyphenated path the service spells it with inside the text, quotes the Region the
//!   REQUEST named — the one variable part, which appears twice — and closes with the
//!   remediation; the machine-readable `fieldList` keeps the member path the model
//!   spells.
//! * a `metricGroups` naming one group twice — `MetricGroupRequestList` is
//!   `@uniqueItems` ("Each metric group can appear only once",
//!   `smithy_query(query="shape", shape="MetricGroupRequestList")`), checked by
//!   `CreateCluster` and `UpdateCluster` alike. The condition is about the list as a
//!   whole, so the sentence has NO variable part: it echoes neither the member nor the
//!   repeated group.
//!
//! The tables span what each class generalises over rather than one recorded request:
//! for the witness, several cluster Regions in different Region families and every
//! spelling an equal Region takes (as signed, upper-cased, mixed case, padded); for the
//! metric groups, every published group repeated inside the full published set and a
//! single group repeated 2, 3 and `@length`-max-many times. The group names are read
//! from the model's own value set (`METRIC_GROUP_VALUES`, rendered from
//! `smithy_query(query="shape", shape="MetricGroup")`), so a model that publishes
//! another group tests it too.
//!
//! Neither check needs a settled cluster: both are decided on the request's VALUES,
//! ahead of the status gate (`tests/all/input_verdict_precedes_the_token_ledger.rs`),
//! so every case here runs against a cluster straight out of `CreateCluster` and this
//! suite waits for no clock at all.
//!
//! Every call goes through the `Dsql` harness in `tests/all/harness.rs`, this crate's
//! one test client.

use serde_json::{json, Value};
use service_com_amazonaws_dsql_dsql::ops::types::METRIC_GROUP_VALUES;

use crate::harness::{Answer, Dsql};

/// The `ValidationExceptionReason` a refusal of a member's VALUE carries. Source: the
/// service's own model, `smithy_query(query="shape", shape="ValidationExceptionReason")`
/// — one of `unknownOperation`, `cannotParse`, `fieldValidationFailed`,
/// `deletionProtectionEnabled`, `other`.
const REASON_FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// The member path the witness refusal's `fieldList` entry names, as both operations'
/// documentation spells the member.
const WITNESS_MEMBER: &str = "multiRegionProperties.witnessRegion";

/// The member path the metric-group refusal's `fieldList` entry names.
const METRIC_GROUPS_MEMBER: &str = "metricGroups";

/// The sentence a witness Region equal to the cluster's own Region is refused with,
/// in full, for a request that named `witness`.
fn witness_region_sentence(witness: &str) -> String {
    format!(
        "Invalid input 'multi-region-properties.witness-region: {witness}'. Aurora DSQL can't \
         create the multi-region cluster because the witness Region '{witness}' must be \
         different from the cluster Region. Choose a different AWS Region and try again."
    )
}

/// The sentence a `metricGroups` naming one group twice is refused with, in full.
const DUPLICATE_METRIC_GROUPS: &str = "The metric group list contains duplicate metric groups. \
     Specify each metric group only once and try again.";

/// One cluster Region and the spelling of it a request sends as the witness: the same
/// Region every time, written the ways a caller writes it.
fn equal_witness_spellings() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("exactly as signed", "us-east-1", "us-east-1"),
        ("upper-cased", "eu-west-2", "EU-WEST-2"),
        ("mixed case", "ap-southeast-2", "Ap-SouthEast-2"),
        ("padded with whitespace", "eu-central-1", "  eu-central-1 "),
        ("a GovCloud-style name", "us-gov-west-1", "us-gov-west-1"),
    ]
}

/// Assert that `answer` is the modelled 400 `ValidationException` carrying `sentence`
/// and a `fieldList` entry naming `member`.
fn assert_refused_with(case: &str, answer: &Answer, member: &str, sentence: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: the refusal is HTTP 400, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error.as_deref(),
        Some("ValidationException"),
        "case {case:?}: the wire code must be ValidationException, got {:?}",
        answer.error
    );
    assert_eq!(
        answer.message(),
        sentence,
        "case {case:?}: expected {sentence:?}, got {:?}",
        answer.message()
    );
    assert_eq!(
        answer.str("reason"),
        REASON_FIELD_VALIDATION_FAILED,
        "case {case:?}: a member-value refusal reports {REASON_FIELD_VALIDATION_FAILED}, got {:?}",
        answer.body
    );
    let field_list = answer.get("fieldList");
    let fields = field_list.as_array().map(Vec::as_slice).unwrap_or_default();
    assert!(
        fields.iter().any(|field| {
            field.get("name").and_then(Value::as_str) == Some(member)
                && field
                    .get("message")
                    .and_then(Value::as_str)
                    .is_some_and(|message| !message.is_empty())
        }),
        "case {case:?}: fieldList must name {member} with a message saying why, got {field_list:?}"
    );
}

/// A cluster of `dsql`, straight out of `CreateCluster` — the checks under test are
/// decided ahead of the status gate, so the clock's pending transition is irrelevant
/// here.
async fn a_cluster(dsql: &Dsql) -> String {
    let created = dsql.create(json!({"deletionProtectionEnabled": false})).await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must succeed, got {} {:?}",
        created.status, created.body
    );
    created.str("identifier")
}

/// RULE: both operations that accept `multiRegionProperties` refuse a witness Region
/// equal to the cluster's own with Aurora DSQL's sentence for that class, quoting the
/// Region the request named — however that request spelled it.
#[tokio::test]
async fn the_witness_region_refusal_quotes_the_region_the_request_named() {
    for (spelling, region, witness) in equal_witness_spellings() {
        let dsql = Dsql::in_region(region);
        let expected = witness_region_sentence(witness);
        let properties = json!({"witnessRegion": witness});

        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "multiRegionProperties": properties.clone(),
            }))
            .await;
        assert_refused_with(
            &format!("CreateCluster in {region} with the witness {spelling}"),
            &created,
            WITNESS_MEMBER,
            &expected,
        );

        let identifier = a_cluster(&dsql).await;
        let updated = dsql
            .update(&identifier, json!({"multiRegionProperties": properties}))
            .await;
        assert_refused_with(
            &format!("UpdateCluster in {region} with the witness {spelling}"),
            &updated,
            WITNESS_MEMBER,
            &expected,
        );
    }

    // Control: a witness naming ANOTHER Region is served, so the sentence above
    // belongs to the equal-Region class and not to the member.
    let dsql = Dsql::in_region("us-east-1");
    let accepted = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "multiRegionProperties": {"witnessRegion": "us-east-2"},
        }))
        .await;
    assert_eq!(
        accepted.status, 200,
        "case a witness naming another Region: expected 200, got {} {:?}",
        accepted.status, accepted.body
    );
}

/// A `metricGroups` naming `groups`, as `MetricGroupRequestList` carries it: one
/// `MetricGroupRequest` object per entry.
fn requested(groups: &[&str]) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|group| json!({"metricGroup": group}))
            .collect(),
    )
}

/// `MetricGroupRequestList`'s modelled maximum entry count
/// (`smithy_query(query="shape", shape="MetricGroupRequestList")`: `@length(max: 20)`)
/// — the longest list the boundary admits, so a list of that many copies reaches the
/// check under test rather than the length walk.
const METRIC_GROUP_LIST_MAX: usize = 20;

/// Lists that name one group twice, spanning how the repetition arises: every
/// published group repeated inside the full published set, and one group repeated
/// twice, three times and as many times as the member's `@length` admits.
fn duplicate_lists() -> Vec<(String, Vec<&'static str>)> {
    let mut lists = Vec::new();
    for group in METRIC_GROUP_VALUES {
        let mut named = METRIC_GROUP_VALUES.to_vec();
        named.push(group);
        lists.push((format!("every published group with {group} repeated"), named));
    }
    let first = METRIC_GROUP_VALUES.first().copied().unwrap_or_default();
    for copies in [2, 3, METRIC_GROUP_LIST_MAX] {
        lists.push((format!("{first} named {copies} times"), vec![first; copies]));
    }
    lists
}

/// RULE: both operations that accept `metricGroups` refuse a list naming one group
/// twice with Aurora DSQL's two fixed sentences for that class, echoing nothing of the
/// list — and the member is still reported in `fieldList`.
#[tokio::test]
async fn the_duplicate_metric_group_refusal_carries_its_fixed_sentences() {
    let dsql = Dsql::new();

    for (name, groups) in duplicate_lists() {
        let list = requested(&groups);

        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "metricGroups": list.clone(),
            }))
            .await;
        let identifier = a_cluster(&dsql).await;
        let updated = dsql
            .update(&identifier, json!({"metricGroups": list}))
            .await;

        for (operation, answer) in [("CreateCluster", &created), ("UpdateCluster", &updated)] {
            let case = format!("{operation} with {name}");
            assert_refused_with(
                &case,
                answer,
                METRIC_GROUPS_MEMBER,
                DUPLICATE_METRIC_GROUPS,
            );
            for group in &groups {
                assert!(
                    !answer.message().contains(group),
                    "case {case:?}: the sentence must echo no group name ({group:?}), got {:?}",
                    answer.message()
                );
            }
        }
    }

    // Control: the same groups named ONCE each are served, so the sentence above
    // belongs to the repetition and not to the member.
    let accepted = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "metricGroups": requested(METRIC_GROUP_VALUES),
        }))
        .await;
    assert_eq!(
        accepted.status, 200,
        "case each published group named once: expected 200, got {} {:?}",
        accepted.status, accepted.body
    );
}
