// SPDX-License-Identifier: CC0-1.0

//! What a workgroup summary reports about the workgroup's query-engine UPGRADE AGENT, driven
//! end to end over the same router the emulator boots — this service's own `restJson1` routes
//! and the awsJson front door an SDK client addresses it in — so every assertion is about what
//! a client observes.
//!
//! THE RULE UNDER TEST: a workgroup's upgrade-agent state is reported EXPLICITLY on every
//! summary a listing returns — an `UpgradeAgentConfiguration` structure carrying a `Status` —
//! and a workgroup no upgrade-agent setting was stored for reports the status `OFF` rather than
//! a member left out. The on-disk model declares no upgrade-agent member anywhere, so no
//! request can store such a setting: every workgroup this account holds is in that position,
//! the ones a create registered and the account's default one no create registered. A client
//! inventorying the agent per workgroup therefore reads a status instead of having to tell "the
//! agent is not enabled" from "the service said nothing".
//!
//! The rule is asserted over a TABLE whose rows differ along what it generalises over: whether
//! a create ever registered the workgroup, whether the create carried a description or a
//! configuration, which engine version it selected (both engine families), whether a later
//! update moved the workgroup's state, and the Region the workgroup lives in — and over the
//! PAGES of a listing, since the rule is about every summary a page carries rather than about
//! the first one.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    DEFAULT_EFFECTIVE_ENGINE_VERSION, DEFAULT_WORK_GROUP, PYSPARK_ENGINE_VERSION,
    UPGRADE_AGENT_STATUS_OFF, WORK_GROUP_STATE_DISABLED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, call_in, router, rpc, SIGNING_REGION};

/// The status AWS reports for a workgroup whose upgrade agent nothing enabled, written out
/// here rather than taken from the code under test, so a changed token fails rather than
/// agreeing with itself.
const EXPECTED_STATUS: &str = "OFF";

/// One row of the table: a workgroup, and how it came to be.
struct Row {
    /// What this row varies.
    case: &'static str,
    /// The workgroup's name.
    name: &'static str,
    /// The `Description` the create carried, if any.
    description: Option<&'static str>,
    /// The `SelectedEngineVersion` the create carried, if any.
    selected: Option<&'static str>,
    /// The `State` a later `UpdateWorkGroup` moved the workgroup to, if any.
    updated_state: Option<&'static str>,
    /// The Region the workgroup is created in and listed from.
    region: &'static str,
    /// Whether a `CreateWorkGroup` call registers this row, or it is the workgroup the
    /// account already holds in every Region.
    created: bool,
}

/// The rows of that table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the account's default workgroup, which no create registered",
            name: DEFAULT_WORK_GROUP,
            description: None,
            selected: None,
            updated_state: None,
            region: SIGNING_REGION,
            created: false,
        },
        Row {
            case: "a create carrying nothing but the name",
            name: "upgrade-agent-bare",
            description: None,
            selected: None,
            updated_state: None,
            region: SIGNING_REGION,
            created: true,
        },
        Row {
            case: "a create carrying a description and an Athena SQL engine version",
            name: "upgrade-agent-described",
            description: Some("where the nightly rollups run"),
            selected: Some(DEFAULT_EFFECTIVE_ENGINE_VERSION),
            updated_state: None,
            region: SIGNING_REGION,
            created: true,
        },
        Row {
            case: "a create selecting the Spark engine version",
            name: "upgrade-agent-spark",
            description: Some("notebook sessions live here"),
            selected: Some(PYSPARK_ENGINE_VERSION),
            updated_state: None,
            region: SIGNING_REGION,
            created: true,
        },
        Row {
            case: "a workgroup a later update disabled",
            name: "upgrade-agent-disabled",
            description: None,
            selected: None,
            updated_state: Some(WORK_GROUP_STATE_DISABLED),
            region: SIGNING_REGION,
            created: true,
        },
        Row {
            case: "a workgroup of another Region",
            name: "upgrade-agent-other-region",
            description: Some("the other coast"),
            selected: None,
            updated_state: None,
            region: "eu-west-1",
            created: true,
        },
    ]
}

/// Register every row that a create registers, and apply the update it asks for.
async fn given_rows(router: &MultiServiceRouter, rows: &[Row]) {
    for row in rows.iter().filter(|row| row.created) {
        let mut request = json!({ "Name": row.name });
        if let Some(description) = row.description {
            request["Description"] = json!(description);
        }
        if let Some(selected) = row.selected {
            request["Configuration"] =
                json!({ "EngineVersion": { "SelectedEngineVersion": selected } });
        }
        let (status, created) = call_in(router, row.region, "CreateWorkGroup", &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateWorkGroup({request}) must answer 200, got {status} with {created:?}",
            row.case
        );
        if let Some(state) = row.updated_state {
            let update = json!({ "WorkGroup": row.name, "State": state });
            let (status, updated) = call_in(router, row.region, "UpdateWorkGroup", &update).await;
            assert_eq!(
                status, 200,
                "case {:?}: UpdateWorkGroup({update}) must answer 200, got {status} with \
                 {updated:?}",
                row.case
            );
        }
    }
}

/// The summaries one `ListWorkGroups` page of `region` carries, together with the token it
/// handed back.
async fn page(
    router: &MultiServiceRouter,
    region: &str,
    max_results: i32,
    token: Option<&str>,
) -> (Vec<Value>, Option<String>) {
    let mut request = json!({ "MaxResults": max_results });
    if let Some(token) = token {
        request["NextToken"] = json!(token);
    }
    let (status, listed) = call_in(router, region, "ListWorkGroups", &request).await;
    assert_eq!(
        status, 200,
        "ListWorkGroups({request}) in {region} must answer 200, got {status} with {listed:?}"
    );
    let summaries = listed["WorkGroups"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("a listing must carry WorkGroups, got {listed:?}"));
    let next = listed["NextToken"].as_str().map(ToString::to_string);
    (summaries, next)
}

/// Assert ONE summary reports the upgrade-agent structure with the expected status.
fn assert_upgrade_agent_is_reported(case: &str, summary: &Value) {
    let reported = &summary["UpgradeAgentConfiguration"];
    assert!(
        reported.is_object(),
        "case {case:?}: expected an UpgradeAgentConfiguration structure, got {summary:?}"
    );
    assert_eq!(
        reported["Status"].as_str(),
        Some(EXPECTED_STATUS),
        "case {case:?}: expected the status {EXPECTED_STATUS:?}, got {reported:?}"
    );
}

/// Every summary a listing reports carries the upgrade-agent structure with an explicit
/// status, whatever the workgroup's create, its later updates or its Region.
#[tokio::test]
async fn every_work_group_summary_reports_its_upgrade_agent_status() {
    let router = router();
    let rows = rows();
    given_rows(&router, &rows).await;

    for row in &rows {
        let (summaries, _) = page(&router, row.region, 50, None).await;
        let summary = summaries
            .iter()
            .find(|summary| summary["Name"].as_str() == Some(row.name))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: {} must be listed in {}, got {summaries:?}",
                    row.case, row.name, row.region
                )
            });
        assert_upgrade_agent_is_reported(row.case, summary);
    }
}

/// The structure is on EVERY summary of EVERY page of a listing, not only on the first one a
/// page carries: a client walking the pages reads a status for each workgroup it meets.
#[tokio::test]
async fn every_page_of_a_listing_reports_the_structure_on_each_summary() {
    let router = router();
    let rows = rows();
    given_rows(&router, &rows).await;

    // A page of one, so the walk crosses as many pages as this Region holds workgroups.
    let mut token: Option<String> = None;
    let mut seen = 0_usize;
    loop {
        let (summaries, next) = page(&router, SIGNING_REGION, 1, token.as_deref()).await;
        for summary in &summaries {
            let name = summary["Name"].as_str().unwrap_or("<unnamed>").to_string();
            assert_upgrade_agent_is_reported(&format!("the page naming {name}"), summary);
            seen += 1;
        }
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    let expected = rows
        .iter()
        .filter(|row| row.region == SIGNING_REGION)
        .count();
    assert_eq!(
        seen, expected,
        "expected the {expected} workgroups of {SIGNING_REGION} across the pages, saw {seen}"
    );
}

/// The same structure reaches a client that addresses this service in the awsJson RPC form an
/// AWS SDK uses, so the member is part of the response document rather than of one wire form's
/// framing.
#[tokio::test]
async fn the_structure_is_reported_in_the_rpc_wire_form_too() {
    let router = router();
    let (status, created) = call(
        &router,
        "CreateWorkGroup",
        &json!({ "Name": "upgrade-agent-rpc" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateWorkGroup must answer 200, got {status} with {created:?}"
    );

    let (status, _media_type, listed) = rpc(&router, "ListWorkGroups", &json!({})).await;
    assert_eq!(
        status, 200,
        "ListWorkGroups must answer 200, got {status} with {listed:?}"
    );
    let summaries = listed["WorkGroups"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("a listing must carry WorkGroups, got {listed:?}"));
    assert!(
        !summaries.is_empty(),
        "a listing must report the account's workgroups, got {listed:?}"
    );
    for summary in &summaries {
        let name = summary["Name"].as_str().unwrap_or("<unnamed>").to_string();
        assert_upgrade_agent_is_reported(&format!("the RPC form naming {name}"), summary);
    }
}

/// The status this service reports is the token AWS states for a workgroup whose upgrade agent
/// nothing enabled, so a change to the constant fails here rather than agreeing with itself.
#[test]
fn the_reported_status_is_the_token_aws_states() {
    assert_eq!(
        UPGRADE_AGENT_STATUS_OFF, EXPECTED_STATUS,
        "expected the status {EXPECTED_STATUS:?}, got {UPGRADE_AGENT_STATUS_OFF:?}"
    );
}
