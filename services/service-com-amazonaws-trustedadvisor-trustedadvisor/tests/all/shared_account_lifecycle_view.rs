// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ONE projection of a stored recommendation's
//! lifecycle, driven over HTTP through the same `MultiServiceRouter` the
//! emulator serves with, through an operation at EACH level that reports it:
//!
//! * **the per-account view of a member recommendation's lifecycle reports the
//!   same six members, with the same values, as the account-level read of that
//!   same recommendation** — `lifecycleStage`, `updateReason`,
//!   `updateReasonCode`, `lastUpdatedAt` and the two
//!   `updatedOnBehalfOf…` attribution members — so
//!   `ListOrganizationRecommendationAccounts` and `GetRecommendation` cannot
//!   disagree about one stored recommendation;
//! * the three members the model sources from AWS Trusted Advisor Priority
//!   (`lifecycleStage` — "The lifecycle stage from AWS Trusted Advisor
//!   Priority" — and the reason and reason code "for the lifecycle stage
//!   change" that moved it) are reported only for a member recommendation whose
//!   `type` is the prioritized one, while `lastUpdatedAt` ("When the
//!   Recommendation was last updated", modelled with no such condition) and the
//!   account id are reported for either type.
//!
//! The shapes are the model's
//! (`smithy_query(query="shape",shape="AccountRecommendationLifecycleSummary,Recommendation",
//! model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`):
//! `AccountRecommendationLifecycleSummary` declares eight members, of which only
//! `accountId` and `accountRecommendationArn` are its own — the other six are
//! declared identically on `Recommendation`, which is why one projection serves
//! both.
//!
//! The table below spans the class the rule generalises over: both values
//! `RecommendationType` declares, every value `RecommendationLifecycleStage`
//! declares, each stage stored both with the two reason members and with
//! neither, a row carrying no lifecycle at all, and `lastUpdatedAt` instants
//! that differ in size and sign (their source is `RECOMMENDATION_TYPE_VALUES`,
//! `RECOMMENDATION_LIFECYCLE_STAGE_VALUES` and
//! `UPDATE_RECOMMENDATION_LIFECYCLE_STAGE_REASON_CODE_VALUES` in `ops::types`).
//!
//! Every call is made as an account whose support plan includes the Trusted
//! Advisor API; the gate ahead of every handler is pinned in
//! `tests/all/support_level_gate.rs`.

use serde_json::Value;
use service_com_amazonaws_trustedadvisor_trustedadvisor::ops::types::{
    RECOMMENDATION_LIFECYCLE_STAGE_VALUES, RECOMMENDATION_TYPE_VALUES,
    UPDATE_RECOMMENDATION_LIFECYCLE_STAGE_REASON_CODE_VALUES,
};
use service_com_amazonaws_trustedadvisor_trustedadvisor::state::{
    service_state, LocalizedText, RecommendationEntry, SupportPlan, TextCatalog,
    RECOMMENDATION_TYPE_PRIORITY,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_recommendation_lifecycle::organization_recommendation_arn;
use crate::recommendation_loop::{
    call, check_arn, emulator_on_plan, label, timestamp_secs, PRIORITIZED_CHECK_IDS,
};

/// The five members `AccountRecommendationLifecycleSummary` and
/// `Recommendation` both declare over the same targets and report as a string or
/// not at all — part of what the one projection of a stored recommendation's
/// lifecycle reports, and so what the two views must agree on member for member.
/// The sixth shared member, `lastUpdatedAt`, is compared as an INSTANT below,
/// so that assertion is about the time and not about the wire encoding.
const SHARED_MEMBERS: &[&str] = &[
    "lifecycleStage",
    "updateReason",
    "updateReasonCode",
    "updatedOnBehalfOf",
    "updatedOnBehalfOfJobTitle",
];

/// The three members the model sources from Trusted Advisor Priority, which a
/// recommendation the service produced automatically reports none of.
const PRIORITY_SOURCED: &[&str] = &["lifecycleStage", "updateReason", "updateReasonCode"];

/// `lastUpdatedAt` instants spanning what the stamp can carry: the Unix epoch
/// itself, an instant before it, one with a non-zero millisecond part, and one
/// far in the future.
const STAMPS: &[i64] = &[0, -86_400_000, 1_735_689_600_123, 4_102_444_800_000];

/// One member account recommendation this suite attaches to a seeded
/// organization recommendation: the id it is keyed by, the `RecommendationType`
/// it carries, the lifecycle the store holds for it and when it was last
/// updated.
///
/// Trusted Advisor models no operation that creates a recommendation, so a
/// recommendation other than a seeded one can only arrive from outside the API —
/// written straight into the store the way the seed is.
struct Member {
    id: String,
    kind: &'static str,
    lifecycle_stage: Option<String>,
    update_reason: Option<String>,
    update_reason_code: Option<String>,
    last_updated_at_millis: i64,
}

/// `arn:aws:trustedadvisor::<account>:recommendation/<id>` — the ARN pattern
/// `AccountRecommendationArn` declares.
fn member_arn(recommendation_id: &str) -> String {
    format!(
        "arn:aws:trustedadvisor::{}:recommendation/{recommendation_id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The member recommendations this suite writes, one row per combination the
/// rule generalises over.
fn members() -> Vec<Member> {
    let codes = UPDATE_RECOMMENDATION_LIFECYCLE_STAGE_REASON_CODE_VALUES;
    let mut rows: Vec<Member> = Vec::new();
    for (index, stage) in RECOMMENDATION_LIFECYCLE_STAGE_VALUES.iter().enumerate() {
        for with_reasons in [true, false] {
            for kind in RECOMMENDATION_TYPE_VALUES.iter().copied() {
                let shape = if with_reasons { "reasoned" } else { "bare" };
                rows.push(Member {
                    id: format!("shared-view-{kind}-{stage}-{shape}"),
                    kind,
                    lifecycle_stage: Some((*stage).to_string()),
                    // `updateReason` is modelled `length 10..4096`, so a stored
                    // reason is at least ten characters.
                    update_reason: with_reasons.then(|| format!("moved to {stage} out of band")),
                    update_reason_code: with_reasons
                        .then(|| codes[index % codes.len()].to_string()),
                    last_updated_at_millis: STAMPS[rows.len() % STAMPS.len()],
                });
            }
        }
    }
    for kind in RECOMMENDATION_TYPE_VALUES.iter().copied() {
        rows.push(Member {
            id: format!("shared-view-{kind}-no-lifecycle"),
            kind,
            lifecycle_stage: None,
            update_reason: None,
            update_reason_code: None,
            last_updated_at_millis: STAMPS[rows.len() % STAMPS.len()],
        });
    }
    rows
}

/// A mounted emulator on an entitled plan whose store holds every [`members`]
/// row as a member account recommendation of ONE seeded organization
/// recommendation, with that organization recommendation's identifier.
fn emulator_with_members() -> (MultiServiceRouter, String, Vec<Member>) {
    let (router, engine) = emulator_on_plan(SupportPlan::Business);
    let rows = members();
    let organization_arn = organization_recommendation_arn(PRIORITIZED_CHECK_IDS[0]);
    {
        let state = service_state(&*engine).expect("the engine carries this service's state");
        let mut state = state.lock();
        for row in &rows {
            let arn = member_arn(&row.id);
            state.recommendations.insert(
                arn.clone(),
                RecommendationEntry {
                    id: row.id.clone(),
                    arn: arn.clone(),
                    text: TextCatalog::new(
                        LocalizedText {
                            name: format!("Finding {}", row.id),
                            description: format!("A {} recommendation of this account.", row.kind),
                        },
                        std::iter::empty(),
                    ),
                    check_arn: Some(check_arn(&row.id)),
                    r#type: row.kind.to_string(),
                    status: "ok".to_string(),
                    lifecycle_stage: row.lifecycle_stage.clone(),
                    pillars: vec!["cost_optimizing".to_string()],
                    source: "ta_check".to_string(),
                    aws_services: vec!["ec2".to_string()],
                    created_at_millis: 1_704_067_200_000,
                    last_updated_at_millis: row.last_updated_at_millis,
                    resolved_at_millis: None,
                    update_reason: row.update_reason.clone(),
                    update_reason_code: row.update_reason_code.clone(),
                },
            );
            state
                .organization_recommendations
                .get_mut(&organization_arn)
                .unwrap_or_else(|| {
                    panic!("the store holds the organization recommendation {organization_arn}")
                })
                .member_recommendation_arns
                .push(arn);
        }
    }
    (router, organization_arn, rows)
}

/// Every `AccountRecommendationLifecycleSummary` one
/// `ListOrganizationRecommendationAccounts` read reports, keyed by the member
/// recommendation ARN it is reported for.
async fn listed_summaries(
    router: &MultiServiceRouter,
    organization_arn: &str,
) -> std::collections::BTreeMap<String, Value> {
    let (status, body) = call(
        router,
        "GET",
        &format!(
            "/v1/organization-recommendations/{}/accounts?maxResults=200",
            label(organization_arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from ListOrganizationRecommendationAccounts, got {status} with {body}"
    );
    let mut listed = std::collections::BTreeMap::new();
    for summary in body["accountRecommendationLifecycleSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("response has no summaries: {body}"))
    {
        let arn = summary["accountRecommendationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("a summary carries no accountRecommendationArn: {summary}"))
            .to_string();
        assert!(
            listed.insert(arn.clone(), summary.clone()).is_none(),
            "case {arn}: expected one summary per member recommendation, got a second: {body}"
        );
    }
    listed
}

/// `GET /v1/recommendations/{identifier}`, asserting 200 and reporting the
/// `Recommendation` it answered with.
async fn get_recommendation(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, body) = call(
        router,
        "GET",
        &format!("/v1/recommendations/{}", label(arn)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200 from GetRecommendation, got {status} with {body}"
    );
    body["recommendation"].clone()
}

#[tokio::test]
async fn the_accounts_list_reports_the_lifecycle_the_account_level_read_reports() {
    let (router, organization_arn, rows) = emulator_with_members();
    let listed = listed_summaries(&router, &organization_arn).await;

    for row in &rows {
        let arn = member_arn(&row.id);
        let case = row.id.clone();
        let summary = listed
            .get(&arn)
            .unwrap_or_else(|| panic!("case {case}: the accounts list reports no {arn}"));
        let read = get_recommendation(&router, &case, &arn).await;

        // The six members both shapes declare: one projection, so the two views
        // report them identically for the same stored recommendation.
        for member in SHARED_MEMBERS {
            assert_eq!(
                summary[*member], read[*member],
                "case {case}: expected the accounts list's {member} {:?} to equal the \
                 account-level read's {:?}",
                summary[*member], read[*member]
            );
        }
        assert_eq!(
            timestamp_secs(&summary["lastUpdatedAt"]),
            timestamp_secs(&read["lastUpdatedAt"]),
            "case {case}: expected the accounts list's lastUpdatedAt {:?} to be the instant the \
             account-level read reports, {:?}",
            summary["lastUpdatedAt"],
            read["lastUpdatedAt"]
        );

        // The two members this shape states for itself, which the account-level
        // read does not model: the member recommendation's ARN and the account
        // that ARN names.
        assert_eq!(
            summary["accountRecommendationArn"].as_str(),
            Some(arn.as_str()),
            "case {case}: expected the member recommendation's own ARN, got {summary}"
        );
        assert_eq!(
            summary["accountId"].as_str(),
            Some(engine::EMULATOR_ACCOUNT_ID),
            "case {case}: expected the account in {arn}, got {summary}"
        );
    }
}

#[tokio::test]
async fn the_accounts_list_withholds_the_priority_sourced_members_of_an_automatic_member() {
    let (router, organization_arn, rows) = emulator_with_members();
    let listed = listed_summaries(&router, &organization_arn).await;

    for row in &rows {
        let arn = member_arn(&row.id);
        let case = row.id.clone();
        let summary = listed
            .get(&arn)
            .unwrap_or_else(|| panic!("case {case}: the accounts list reports no {arn}"));

        if row.kind == RECOMMENDATION_TYPE_PRIORITY {
            assert_eq!(
                (
                    summary["lifecycleStage"].as_str(),
                    summary["updateReason"].as_str(),
                    summary["updateReasonCode"].as_str(),
                ),
                (
                    row.lifecycle_stage.as_deref(),
                    row.update_reason.as_deref(),
                    row.update_reason_code.as_deref(),
                ),
                "case {case}: expected the stored lifecycle members of a {} \
                 recommendation, got {summary}",
                row.kind
            );
        } else {
            for member in PRIORITY_SOURCED {
                assert_eq!(
                    summary[*member],
                    Value::Null,
                    "case {case}: expected no {member} on a {} recommendation, got {:?}",
                    row.kind,
                    summary[*member]
                );
            }
        }

        // Neither of these is sourced from Priority, so both are reported
        // whatever the member recommendation's type is.
        let expected = row.last_updated_at_millis as f64 / 1_000.0;
        let got = timestamp_secs(&summary["lastUpdatedAt"]);
        assert!(
            (got - expected).abs() < 0.001,
            "case {case}: expected lastUpdatedAt {expected} seconds on a {} recommendation, \
             got {got}",
            row.kind
        );
        assert_eq!(
            summary["accountId"].as_str(),
            Some(engine::EMULATOR_ACCOUNT_ID),
            "case {case}: expected the account in {arn} on a {} recommendation, got {summary}",
            row.kind
        );
        // The TAM attribution: this API models no TAM action, so nothing in the
        // store attributes an update to one, at either type.
        for member in ["updatedOnBehalfOf", "updatedOnBehalfOfJobTitle"] {
            assert_eq!(
                summary[member],
                Value::Null,
                "case {case}: expected no {member}, got {:?}",
                summary[member]
            );
        }
    }
}
