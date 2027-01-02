// SPDX-License-Identifier: CC0-1.0

//! `PreviewPrivacyImpact`: the impact a pair of differential-privacy parameters WOULD have
//! in the collaboration a membership belongs to.
//!
//! The rules under test:
//!
//! * the preview reports one estimate per aggregation function the model declares, each
//!   carrying the count a budget configured with the requested parameters would admit;
//! * that count is computed from the requested parameters alone and rises with either of
//!   them, so more epsilon or more noise never previews fewer aggregation functions and
//!   more of both previews strictly more;
//! * it is the SAME utility the privacy budget of a template configured with those
//!   parameters reports, so a preview of a template's own parameters agrees with that
//!   template's budget;
//! * it is a pure estimate — "this does not change the privacy budget" — so previewing
//!   opens no budget, moves no budget a template opened, and leaves the membership as it
//!   was;
//! * a membership the store does not hold is refused with the modelled
//!   `ResourceNotFoundException`, a caller holding no authorization to the collaboration
//!   its membership belongs to with the modelled `AccessDeniedException`, and parameters
//!   outside their published ranges with the modelled `ValidationException`.
//!
//! The tables vary what those rules generalise over: both published bounds of `epsilon`
//! (1..20) and of `usersNoisePerQuery` (10..100) plus values inside them and one past each
//! bound, collaborations holding a privacy budget template and holding none, and both ways
//! a caller comes to hold no authorization to its collaboration. Every request goes over
//! the wire through the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};
use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use super::cleanrooms_collaboration_lifecycle::{
    account_id, error_code, error_message, minimal_collaboration, Emulator, ALL_LOG_STATUSES,
};
// The template create call, the budget-type catalog and the never-minted identifier are the
// ones `cleanrooms_privacy_budget_template` already defines; this suite imports them rather
// than keeping a second copy.
use super::cleanrooms_privacy_budget_template::{
    create_template, ABSENT_UUID, ALL_PRIVACY_BUDGET_TYPES,
};

/// Every `DifferentialPrivacyAggregationType` the model declares (shape
/// `DifferentialPrivacyAggregationType`: AVG | COUNT | COUNT_DISTINCT | SUM | STDDEV), so
/// the preview is checked against the catalog rather than against one function.
const ALL_AGGREGATION_TYPES: [&str; 5] = ["AVG", "COUNT", "COUNT_DISTINCT", "STDDEV", "SUM"];

/// The published bounds of `DifferentialPrivacyPreviewParametersInput$epsilon` (model shape
/// `Epsilon`, range 1..20).
const EPSILON_MIN: i64 = 1;
const EPSILON_MAX: i64 = 20;

/// The published bounds of
/// `DifferentialPrivacyPreviewParametersInput$usersNoisePerQuery` (model shape
/// `UsersNoisePerQuery`, range 10..100).
const USERS_NOISE_MIN: i64 = 10;
const USERS_NOISE_MAX: i64 = 100;

/// A collaboration and the caller's membership in it.
struct Party {
    collaboration_id: String,
    membership_id: String,
}

async fn party(emulator: &Emulator, name: &str) -> Party {
    let (status, created) = emulator
        .create_collaboration(minimal_collaboration(name))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateCollaboration 200, got {status} with {created}"
    );
    let collaboration_id = created["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no collaboration.id in {created}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": ALL_LOG_STATUSES[0],
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateMembership 200, got {status} with {joined}"
    );
    let membership_id = joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no membership.id in {joined}"))
        .to_string();

    Party {
        collaboration_id,
        membership_id,
    }
}

/// Differential-privacy preview parameters.
fn differential_privacy(epsilon: i64, users_noise_per_query: i64) -> Value {
    json!({
        "differentialPrivacy": {
            "epsilon": epsilon,
            "usersNoisePerQuery": users_noise_per_query,
        }
    })
}

/// One `PreviewPrivacyImpact` call.
async fn preview(emulator: &Emulator, membership_id: &str, parameters: Value) -> (u16, Value) {
    emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/previewprivacyimpact"),
            Some(json!({ "parameters": parameters })),
        )
        .await
}

/// `ListPrivacyBudgets` for one membership, of the differential-privacy type.
async fn list_budgets(emulator: &Emulator, membership_id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!(
                "/memberships/{membership_id}/privacybudgets?privacyBudgetType={}",
                ALL_PRIVACY_BUDGET_TYPES[0]
            ),
            None,
        )
        .await
}

/// The aggregations of a successful preview, each as `(type, maxCount)` in the order the
/// response lists them.
fn previewed_aggregations(case: &str, body: &Value) -> Vec<(String, i64)> {
    body.pointer("/privacyImpact/differentialPrivacy/aggregations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no previewed aggregations in {body}"))
        .iter()
        .map(|aggregation| {
            let aggregation_type = aggregation["type"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no type in {aggregation}"))
                .to_string();
            let max_count = aggregation["maxCount"]
                .as_i64()
                .unwrap_or_else(|| panic!("case {case:?}: no maxCount in {aggregation}"));
            (aggregation_type, max_count)
        })
        .collect()
}

/// The one count a preview reports for every aggregation function: the rows of the table
/// differ only in the parameters, so a row whose functions disagree is a failure of the
/// first rule and is caught here.
fn previewed_count(case: &str, body: &Value) -> i64 {
    let aggregations = previewed_aggregations(case, body);
    let mut reported: Vec<&str> = aggregations
        .iter()
        .map(|(aggregation_type, _)| aggregation_type.as_str())
        .collect();
    reported.sort_unstable();
    let mut catalog: Vec<&str> = ALL_AGGREGATION_TYPES.to_vec();
    catalog.sort_unstable();
    assert_eq!(
        reported, catalog,
        "case {case:?}: expected one estimate per aggregation function, got {body}"
    );
    let counts: Vec<i64> = aggregations.iter().map(|(_, count)| *count).collect();
    assert!(
        counts.iter().all(|count| *count == counts[0]),
        "case {case:?}: expected the same count for every aggregation function, got {body}"
    );
    assert!(
        counts[0] > 0,
        "case {case:?}: expected a positive maxCount, got {body}"
    );
    counts[0]
}

/// The parameter pairs the tables span: both published bounds of each parameter and a pair
/// inside them.
const PARAMETER_ROWS: [(i64, i64); 5] = [
    (EPSILON_MIN, USERS_NOISE_MIN),
    (EPSILON_MIN, USERS_NOISE_MAX),
    (7, 42),
    (EPSILON_MAX, USERS_NOISE_MIN),
    (EPSILON_MAX, USERS_NOISE_MAX),
];

#[tokio::test]
async fn the_preview_reports_one_estimate_per_aggregation_function() {
    let emulator = Emulator::new();
    let party = party(&emulator, "preview-catalog").await;

    for (epsilon, noise) in PARAMETER_ROWS {
        let case = format!("epsilon {epsilon}, users noise {noise}");
        let (status, body) = preview(
            &emulator,
            &party.membership_id,
            differential_privacy(epsilon, noise),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PreviewPrivacyImpact 200, got {status} with {body}"
        );
        // Checks the catalog, that every function carries the same count, and that the
        // count is positive.
        previewed_count(&case, &body);
        // The preview shape carries a `maxCount` and no remaining count: nothing has been
        // charged, because a preview charges nothing.
        for aggregation in body
            .pointer("/privacyImpact/differentialPrivacy/aggregations")
            .and_then(Value::as_array)
            .unwrap_or(&Vec::new())
        {
            assert!(
                aggregation.get("remainingCount").is_none(),
                "case {case:?}: a previewed aggregation declares no remainingCount, got \
                 {aggregation}"
            );
        }
    }
}

#[tokio::test]
async fn previewed_counts_rise_with_epsilon_and_noise() {
    let emulator = Emulator::new();
    let party = party(&emulator, "preview-monotonic").await;

    let mut counts: Vec<((i64, i64), i64)> = Vec::new();
    for (epsilon, noise) in PARAMETER_ROWS {
        let case = format!("epsilon {epsilon}, users noise {noise}");
        let (status, body) = preview(
            &emulator,
            &party.membership_id,
            differential_privacy(epsilon, noise),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PreviewPrivacyImpact 200, got {status} with {body}"
        );
        counts.push(((epsilon, noise), previewed_count(&case, &body)));
    }

    // Every ordered pair of rows: where one row asks for at least as much of both
    // parameters and strictly more of one, it must preview strictly more aggregation
    // functions.
    for (lower, fewer) in &counts {
        for (higher, more) in &counts {
            let at_least = higher.0 >= lower.0 && higher.1 >= lower.1;
            let strictly_more = higher.0 > lower.0 || higher.1 > lower.1;
            if at_least && strictly_more {
                assert!(
                    more > fewer,
                    "case {higher:?} against {lower:?}: expected more than {fewer} previewed \
                     aggregations, got {more}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_preview_agrees_with_the_budget_the_same_parameters_configure() {
    for (epsilon, noise) in [
        (EPSILON_MIN, USERS_NOISE_MIN),
        (7, 42),
        (EPSILON_MAX, USERS_NOISE_MAX),
    ] {
        let case = format!("epsilon {epsilon}, users noise {noise}");
        let emulator = Emulator::new();
        let party = party(&emulator, "preview-vs-budget").await;

        let (status, created) = create_template(
            &emulator,
            &party.membership_id,
            json!({
                "privacyBudgetType": ALL_PRIVACY_BUDGET_TYPES[0],
                "parameters": differential_privacy(epsilon, noise),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreatePrivacyBudgetTemplate 200, got {status} with {created}"
        );

        let (status, listed) = list_budgets(&emulator, &party.membership_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListPrivacyBudgets 200, got {status} with {listed}"
        );
        let budgeted = listed
            .pointer("/privacyBudgetSummaries/0/budget/differentialPrivacy/aggregations/0/maxCount")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: no budgeted maxCount in {listed}"));

        let (status, previewed) = preview(
            &emulator,
            &party.membership_id,
            differential_privacy(epsilon, noise),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PreviewPrivacyImpact 200, got {status} with {previewed}"
        );
        assert_eq!(
            previewed_count(&case, &previewed),
            budgeted,
            "case {case:?}: expected the preview to agree with the budget's {budgeted}, got \
             {previewed}"
        );
    }
}

#[tokio::test]
async fn previewing_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    let party = party(&emulator, "preview-is-a-read").await;

    // A collaboration holding no template at all: previewing opens no budget.
    let (status, before) = list_budgets(&emulator, &party.membership_id).await;
    assert_eq!(
        status, 200,
        "expected ListPrivacyBudgets 200 before the preview, got {status} with {before}"
    );
    let (_, membership_before) = emulator.get_membership(&party.membership_id).await;

    let (status, first) = preview(
        &emulator,
        &party.membership_id,
        differential_privacy(EPSILON_MAX, USERS_NOISE_MAX),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected PreviewPrivacyImpact 200, got {status} with {first}"
    );
    let (status, again) = preview(
        &emulator,
        &party.membership_id,
        differential_privacy(EPSILON_MAX, USERS_NOISE_MAX),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected a repeated PreviewPrivacyImpact 200, got {status} with {again}"
    );
    assert_eq!(
        first, again,
        "expected a repeated preview of the same parameters to report the same estimate, got \
         {again} after {first}"
    );

    let (status, after) = list_budgets(&emulator, &party.membership_id).await;
    assert_eq!(
        status, 200,
        "expected ListPrivacyBudgets 200 after the preview, got {status} with {after}"
    );
    assert_eq!(
        after, before,
        "expected the preview to open no privacy budget, got {after} after {before}"
    );
    let (_, membership_after) = emulator.get_membership(&party.membership_id).await;
    assert_eq!(
        membership_after, membership_before,
        "expected the preview to leave the membership as it was, got {membership_after} after \
         {membership_before}"
    );

    // A collaboration holding a template: previewing OTHER parameters leaves the budget
    // that template configures exactly as it was.
    let (status, created) = create_template(
        &emulator,
        &party.membership_id,
        json!({
            "privacyBudgetType": ALL_PRIVACY_BUDGET_TYPES[0],
            "parameters": differential_privacy(EPSILON_MIN, USERS_NOISE_MIN),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected CreatePrivacyBudgetTemplate 200, got {status} with {created}"
    );
    let (_, budget_before) = list_budgets(&emulator, &party.membership_id).await;
    let (status, previewed) = preview(
        &emulator,
        &party.membership_id,
        differential_privacy(EPSILON_MAX, USERS_NOISE_MAX),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected PreviewPrivacyImpact 200 beside a stored template, got {status} with {previewed}"
    );
    let (_, budget_after) = list_budgets(&emulator, &party.membership_id).await;
    assert_eq!(
        budget_after, budget_before,
        "expected the preview to leave the stored budget as it was, got {budget_after} after \
         {budget_before}"
    );
}

#[tokio::test]
async fn a_preview_the_state_or_the_model_cannot_satisfy_is_refused() {
    let emulator = Emulator::new();
    let joined = party(&emulator, "preview-refusals").await;

    // Rows: parameters one step past each published bound, in both directions.
    let out_of_range = [
        ("epsilon below its published minimum", EPSILON_MIN - 1, USERS_NOISE_MIN),
        ("epsilon above its published maximum", EPSILON_MAX + 1, USERS_NOISE_MIN),
        ("users noise below its published minimum", EPSILON_MIN, USERS_NOISE_MIN - 1),
        ("users noise above its published maximum", EPSILON_MIN, USERS_NOISE_MAX + 1),
    ];
    for (label, epsilon, noise) in out_of_range {
        let (status, body) = preview(
            &emulator,
            &joined.membership_id,
            differential_privacy(epsilon, noise),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {label:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {label:?}: expected ValidationException, got {body}"
        );
    }

    // A membership the store does not hold addresses nothing to preview for.
    let (status, body) = preview(
        &emulator,
        ABSENT_UUID,
        differential_privacy(EPSILON_MIN, USERS_NOISE_MIN),
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"a membership the store does not hold\": expected HTTP 404, got {status} with \
         {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case \"a membership the store does not hold\": expected ResourceNotFoundException, got \
         {body}"
    );
    assert!(
        error_message(&body).contains(ABSENT_UUID),
        "case \"a membership the store does not hold\": expected the refusal to name the \
         membership, got {body}"
    );

    // The membership survives its collaboration's deletion, and the authorization the
    // caller held in that collaboration does not: the preview is refused as unauthorized.
    // The rows span the ways a caller comes to hold no authorization to the collaboration
    // its membership belongs to.
    for (label, leave) in [
        ("the collaboration was deleted", Leave::CollaborationDeleted),
        ("the caller was removed from the collaboration", Leave::CallerRemoved),
    ] {
        let emulator = Emulator::new();
        let denied = party(&emulator, "preview-denials").await;

        match leave {
            Leave::CollaborationDeleted => {
                let (status, deleted) =
                    emulator.delete_collaboration(&denied.collaboration_id).await;
                assert_eq!(
                    status, 204,
                    "case {label:?}: expected DeleteCollaboration 204, got {status} with {deleted}"
                );
            }
            Leave::CallerRemoved => {
                // Only the collaboration's creator may remove a party and every emulated
                // caller presents one account, so the creator's `DeleteMember` is applied
                // through the store call that operation makes.
                let store = emulator.store();
                let removed = store.lock().remove_member(
                    &denied.collaboration_id,
                    account_id(),
                    cleanrooms_state::now(),
                );
                assert!(
                    removed,
                    "case {label:?}: the caller must be a party the collaboration can remove"
                );
            }
        }

        let (status, body) = preview(
            &emulator,
            &denied.membership_id,
            differential_privacy(EPSILON_MIN, USERS_NOISE_MIN),
        )
        .await;
        assert_eq!(
            status, 403,
            "case {label:?}: expected HTTP 403, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "AccessDeniedException",
            "case {label:?}: expected AccessDeniedException, got {body}"
        );
        // The denial names the account whose membership is no longer active and the
        // collaboration it was joined with.
        assert_eq!(
            error_message(&body),
            format!(
                "Account {} does not have an active membership in collaboration {}.",
                account_id(),
                denied.collaboration_id
            ),
            "case {label:?}: unexpected denial wording in {body}"
        );
        // The membership itself still resolves: what it lost is the authorization it
        // carried, not its existence.
        let (status, membership) = emulator.get_membership(&denied.membership_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetMembership 200 after the denial, got {status} with \
             {membership}"
        );
        assert_ne!(
            membership["membership"]["status"].as_str(),
            Some("ACTIVE"),
            "case {label:?}: expected the membership to have left ACTIVE, got {membership}"
        );
    }
}

/// How the caller comes to hold no authorization to the collaboration its membership
/// belongs to.
enum Leave {
    /// The collaboration itself is deleted; the membership survives it.
    CollaborationDeleted,
    /// The collaboration's creator removes the caller from it.
    CallerRemoved,
}
