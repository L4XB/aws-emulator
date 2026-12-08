// SPDX-License-Identifier: CC0-1.0

//! What the account's `preferredCommitment` preference does to the
//! commitment-purchase recommendations it reads, driven end-to-end over the wire
//! (`awsJson1_0`) through the same multi-service router the emulator boots.
//!
//! The rule under test: a recommendation whose action is BUYING a commitment is
//! the commitment-based opportunity the account's `preferredCommitment` asks
//! for, so every reader presents it on the preferred term and payment option —
//! the default the model documents for a member the account never set — and
//! prices it as a commitment on those terms, the longest term and the fully
//! prepaid option being the highest-savings choices. A recommendation that buys
//! no commitment is not what the preference is about, so it is untouched by it.
//!
//! Each test is a table over every term × payment option the model's enums
//! allow, plus the state where the account expressed no preference at all.

use serde_json::{json, Value};
use service_com_amazonaws_costoptimizationhub_costoptimizationhubservice::ops::types::shared_types::{
    PAYMENT_OPTION_VALUES, TERM_VALUES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cost_optimization_hub::{
    commitment_purchase_actions, enrolled_router, money, ok, HOURS_PER_MONTH,
};

/// How far two money figures may differ and still be the same figure: every
/// reader rounds to cents.
const CENT: f64 = 0.005;

/// Every state of the `preferredCommitment` preference a case can put the
/// account into: no preference at all first — read under the defaults the
/// service applies — then every term × payment option the model's enums allow,
/// and last a request that states the term alone, which leaves the payment
/// option it merges onto in place.
fn commitment_cases() -> Vec<Option<Value>> {
    let mut cases: Vec<Option<Value>> = vec![None];
    for term in TERM_VALUES {
        for payment_option in PAYMENT_OPTION_VALUES {
            cases.push(Some(json!({"term": term, "paymentOption": payment_option})));
        }
    }
    cases.push(Some(json!({"term": TERM_VALUES[0]})));
    cases
}

/// Put the account into `preference`, leaving it under the service's defaults
/// where the case states none, and answer the EFFECTIVE commitment the service
/// reports for it — the one the recommendations it then reads must be on.
async fn store_commitment(
    router: &MultiServiceRouter,
    preference: Option<&Value>,
) -> (String, String) {
    if let Some(preference) = preference {
        ok(
            router,
            "UpdatePreferences",
            &json!({"preferredCommitment": preference}),
        )
        .await;
    }
    let record = ok(router, "GetPreferences", &json!({})).await;
    let commitment = &record["preferredCommitment"];
    (
        commitment["term"]
            .as_str()
            .unwrap_or_else(|| panic!("expected an effective term, got {record}"))
            .to_string(),
        commitment["paymentOption"]
            .as_str()
            .unwrap_or_else(|| panic!("expected an effective payment option, got {record}"))
            .to_string(),
    )
}

/// Every recommendation the caller may read, as whole list entries.
async fn listed(router: &MultiServiceRouter) -> Vec<Value> {
    let payload = ok(
        router,
        "ListRecommendations",
        &json!({"includeAllRecommendations": true}),
    )
    .await;
    payload["items"].as_array().cloned().unwrap_or_default()
}

/// The detail answer for one recommendation id.
async fn detail(router: &MultiServiceRouter, recommendation_id: &str) -> Value {
    ok(
        router,
        "GetRecommendation",
        &json!({"recommendationId": recommendation_id}),
    )
    .await
}

/// Whether this list entry's action is buying a commitment.
fn buys_a_commitment(item: &Value, purchase_actions: &[&str]) -> bool {
    purchase_actions.contains(&item["actionType"].as_str().unwrap_or_default())
}

/// The Savings Plans configuration of one half of a detail answer.
fn plan_configuration(detail: &Value, half: &str) -> Value {
    detail[half]["computeSavingsPlans"]["configuration"].clone()
}

/// A commitment-purchase recommendation names the preferred term and payment
/// option in every configuration it describes and in the summary it reports, and
/// the commitment it quotes an hour is the monthly commitment the same answer
/// prices it at.
///
/// The table is every state of the preference crossed with every
/// commitment-purchase row the catalog offers and both halves of its answer.
#[tokio::test]
async fn a_commitment_purchase_is_presented_on_the_preferred_commitment() {
    let router = enrolled_router().await;
    let purchase_actions = commitment_purchase_actions();

    for preference in commitment_cases() {
        let (term, payment_option) = store_commitment(&router, preference.as_ref()).await;
        let items = listed(&router).await;
        let purchases: Vec<&Value> = items
            .iter()
            .filter(|item| buys_a_commitment(item, &purchase_actions))
            .collect();
        assert!(
            !purchases.is_empty(),
            "case {preference:?}: expected the catalog to offer a commitment-purchase \
             recommendation among {items:?}"
        );

        for item in purchases {
            let recommendation_id = item["recommendationId"].as_str().unwrap_or_default();
            let case = format!("{recommendation_id} on {term}/{payment_option}");
            let answer = detail(&router, recommendation_id).await;

            // Both halves of the answer describe the commitment under
            // consideration, so neither names a term or a payment option the
            // account did not ask for.
            for half in ["currentResourceDetails", "recommendedResourceDetails"] {
                let configuration = plan_configuration(&answer, half);
                assert_eq!(
                    configuration["term"].as_str(),
                    Some(term.as_str()),
                    "case {case:?}: expected {half} to be on the preferred term, got {configuration}"
                );
                assert_eq!(
                    configuration["paymentOption"].as_str(),
                    Some(payment_option.as_str()),
                    "case {case:?}: expected {half} to be on the preferred payment option, got \
                     {configuration}"
                );
            }

            let recommended = plan_configuration(&answer, "recommendedResourceDetails");
            let hourly_text = recommended["hourlyCommitment"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected an hourly commitment, got {recommended}"))
                .to_string();
            let hourly: f64 = hourly_text
                .parse()
                .unwrap_or_else(|_| panic!("case {case:?}: expected an amount, got {hourly_text:?}"));
            assert!(
                hourly > 0.0,
                "case {case:?}: expected the recommended plan to commit something an hour, got \
                 {hourly}"
            );

            // The hourly rate is quoted to the cent, so it pins the monthly
            // commitment the same answer prices to within one cent an hour.
            let monthly = money(
                &answer["recommendedResourceDetails"]["computeSavingsPlans"]["costCalculation"]
                    ["pricing"],
                "estimatedMonthlyCommitment",
            );
            let expected_monthly = hourly * HOURS_PER_MONTH;
            assert!(
                (expected_monthly - monthly).abs() <= CENT * HOURS_PER_MONTH + CENT,
                "case {case:?}: expected the {hourly} an hour commitment to be the {monthly} this \
                 answer prices a month ({expected_monthly}), got a gap of {}",
                (expected_monthly - monthly).abs()
            );

            // The row's own summary is the commitment it recommends, so a list
            // reader presents the same plan the detail reader prices.
            let summary = item["recommendedResourceSummary"].as_str().unwrap_or_default();
            assert_eq!(
                summary,
                format!("{term}, {payment_option}, {hourly_text} USD/hour"),
                "case {case:?}: expected the summary to report the commitment the answer \
                 describes, got {summary:?}"
            );
        }
    }
}

/// What the preference does to the MONEY: a longer term saves more than a
/// shorter one on the same payment option, and the fully prepaid option saves
/// more than any other on the same term, so the defaults the service applies —
/// the model's documented highest-savings choices — save the most of all, and
/// the account that expressed no preference is served exactly those.
///
/// The table is every term × payment option the model's enums allow.
#[tokio::test]
async fn a_longer_or_more_prepaid_commitment_saves_more() {
    let router = enrolled_router().await;
    let purchase_actions = commitment_purchase_actions();

    /// What one state of the preference saves across the commitment-purchase
    /// rows of the catalog.
    async fn savings_on(
        router: &MultiServiceRouter,
        purchase_actions: &[&str],
        term: &str,
        payment_option: &str,
    ) -> f64 {
        store_commitment(
            router,
            Some(&json!({"term": term, "paymentOption": payment_option})),
        )
        .await;
        let items = listed(router).await;
        let total: f64 = items
            .iter()
            .filter(|item| buys_a_commitment(item, purchase_actions))
            .map(|item| money(item, "estimatedMonthlySavings"))
            .sum();
        assert!(
            total > 0.0,
            "case {term}/{payment_option}: expected the commitment-purchase rows to save \
             something, got {total}"
        );
        total
    }

    // The model documents `ThreeYears` as the highest-savings term and
    // `AllUpfront` as the highest-savings payment option
    // (`PreferredCommitment$term`, `PreferredCommitment$paymentOption`), which
    // is why they are the defaults the service applies.
    let best_term = "ThreeYears";
    let best_payment_option = "AllUpfront";
    assert!(
        TERM_VALUES.contains(&best_term) && PAYMENT_OPTION_VALUES.contains(&best_payment_option),
        "case setup: expected {best_term}/{best_payment_option} to be values of the model's \
         enums, among {TERM_VALUES:?} and {PAYMENT_OPTION_VALUES:?}"
    );

    for payment_option in PAYMENT_OPTION_VALUES {
        let best = savings_on(&router, &purchase_actions, best_term, payment_option).await;
        for term in TERM_VALUES.iter().filter(|term| **term != best_term) {
            let other = savings_on(&router, &purchase_actions, term, payment_option).await;
            assert!(
                best > other + CENT,
                "case {payment_option}: expected the {best_term} commitment to save more than \
                 the {term} one ({other}), got {best}"
            );
        }
    }

    for term in TERM_VALUES {
        let best = savings_on(&router, &purchase_actions, term, best_payment_option).await;
        for payment_option in PAYMENT_OPTION_VALUES
            .iter()
            .filter(|option| **option != best_payment_option)
        {
            let other = savings_on(&router, &purchase_actions, term, payment_option).await;
            assert!(
                best > other + CENT,
                "case {term}: expected the {best_payment_option} commitment to save more than \
                 the {payment_option} one ({other}), got {best}"
            );
        }
    }

    // An account that expressed no preference at all is served the defaults, so
    // it is served the highest-savings commitment.
    let fresh = enrolled_router().await;
    let (term, payment_option) = store_commitment(&fresh, None).await;
    assert_eq!(
        (term.as_str(), payment_option.as_str()),
        (best_term, best_payment_option),
        "case no preference: expected the defaults the model documents, got \
         {term}/{payment_option}"
    );
    let default_savings: f64 = listed(&fresh)
        .await
        .iter()
        .filter(|item| buys_a_commitment(item, &purchase_actions))
        .map(|item| money(item, "estimatedMonthlySavings"))
        .sum();
    let best = savings_on(&router, &purchase_actions, best_term, best_payment_option).await;
    assert!(
        (default_savings - best).abs() <= CENT,
        "case no preference: expected the same {best} the defaults earn when stated, got \
         {default_savings}"
    );
}

/// A recommendation that buys NO commitment is not what the commitment
/// preference is about, so no state of the preference changes what it reports.
///
/// The table is every state of the preference crossed with every row of the
/// catalog whose action changes a resource rather than buying a commitment.
#[tokio::test]
async fn a_recommendation_that_buys_no_commitment_is_untouched() {
    let router = enrolled_router().await;
    let purchase_actions = commitment_purchase_actions();
    let mut baseline: Option<Vec<(String, String, f64, f64)>> = None;

    for preference in commitment_cases() {
        let (term, payment_option) = store_commitment(&router, preference.as_ref()).await;
        let case = format!("{term}/{payment_option}");
        let rows: Vec<(String, String, f64, f64)> = listed(&router)
            .await
            .iter()
            .filter(|item| !buys_a_commitment(item, &purchase_actions))
            .map(|item| {
                (
                    item["recommendationId"].as_str().unwrap_or_default().to_string(),
                    item["recommendedResourceSummary"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    money(item, "estimatedMonthlyCost"),
                    money(item, "estimatedMonthlySavings"),
                )
            })
            .collect();
        assert!(
            !rows.is_empty(),
            "case {case:?}: expected the catalog to offer rows that buy no commitment"
        );

        match &baseline {
            None => baseline = Some(rows),
            Some(expected) => assert_eq!(
                &rows, expected,
                "case {case:?}: expected the rows that buy no commitment to be unchanged by the \
                 commitment preference, got {rows:?}"
            ),
        }
    }
}
