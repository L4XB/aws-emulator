// SPDX-License-Identifier: CC0-1.0

//! What a FORCED `DeleteBillingView` leaves of the views that drew from the
//! deleted one, end to end over the awsJson1_0 wire.
//!
//! One rule: a stored billing view always draws from at least the modelled
//! minimum of source views, whichever writer last touched its set — so a delete
//! that would leave a derived view drawing from nothing removes that view
//! instead of persisting it below the bound, and keeps on removing the views
//! that are left without a source behind it. A derived view that keeps at least
//! one other source is kept, holding exactly the sources the delete did not
//! name, in the order it held them.
//!
//! Sources (the model, not a recording): `smithy_query(query="shape",
//! shape="BillingViewSourceViewsList,ListSourceViewsForBillingViewResponse")` —
//! the list is `{"type": "list", "length": {"min": 1, "max": 10}}` and the
//! read's `sourceViews` output is `required`;
//! `smithy_query(query="doc", shape="DeleteBillingViewRequest", member="force")`
//! — "forces deletion of the billing view even if it has derived resources (e.g.
//! other billing views or budgets). Use with caution as this may break dependent
//! resources."
//!
//! The rows span what the rule generalises over: how many sources the derived
//! view holds (one, two, three, the modelled maximum of ten), where in that
//! stored order the deleted view sits (only, first, middle, last), how many
//! views draw from the deleted one at once, and — in the second test — how deep
//! the chain of views drawing from one another runs before a link keeps a source
//! of its own.
//!
//! The harness (`call`, `error_code`, …) is the one `billing_views.rs` owns and
//! the view creation is `source_view_disassociation.rs`'s. The caller-driven end
//! of the same bound is `source_view_minimum.rs`'s.

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::MIN_SOURCE_VIEWS_PER_VIEW;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_views::{call, emulator_with_engine, error_code, PRIMARY_ARN};
use crate::source_view_disassociation::create_view;

/// One derived view of a row: how many sources of its own it holds BESIDE the
/// view the delete names, and which slot of its stored order that view takes.
struct Derived {
    others: usize,
    at: usize,
}

/// One row: the derived views that draw from the view the forced delete names.
struct Row {
    case: &'static str,
    derived: Vec<Derived>,
}

/// The rows the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the only source of the one view drawing from it",
            derived: vec![Derived { others: 0, at: 0 }],
        },
        Row {
            case: "the only source of each of three views drawing from it",
            derived: vec![
                Derived { others: 0, at: 0 },
                Derived { others: 0, at: 0 },
                Derived { others: 0, at: 0 },
            ],
        },
        Row {
            case: "the first of two sources",
            derived: vec![Derived { others: 1, at: 0 }],
        },
        Row {
            case: "the last of two sources",
            derived: vec![Derived { others: 1, at: 1 }],
        },
        Row {
            case: "the middle of three sources",
            derived: vec![Derived { others: 2, at: 1 }],
        },
        Row {
            case: "one of ten, the modelled maximum a view may hold",
            derived: vec![Derived { others: 9, at: 4 }],
        },
        Row {
            case: "the only source of one view and one of ten of another",
            derived: vec![Derived { others: 0, at: 0 }, Derived { others: 9, at: 9 }],
        },
    ]
}

/// `(status, body)` of the source-view read for `arn`.
async fn list_sources(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(router, "ListSourceViewsForBillingView", &json!({ "arn": arn })).await
}

/// The source views `arn` is reported as drawing from, in the reported order.
fn reported_sources(body: &Value) -> Vec<String> {
    body["sourceViews"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Every billing view `ListBillingViews` reports for the caller, one page: a
/// page of 100 is the largest the modelled `maxResults` admits and no case below
/// creates that many views.
async fn every_view(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, "ListBillingViews", &json!({ "maxResults": 100 })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListBillingViews to answer 200, got {status} {body:?}"
    );
    assert!(
        body["nextToken"].is_null(),
        "case {case:?}: the suite's views must fit one page, got {body:?}"
    );
    body["billingViews"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry["arn"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Assert the bound over the WHOLE store: every view a read of this service
/// resolves draws from at least the modelled minimum, so no record is left
/// outside the `@required` 1..10 output of the source-view read.
async fn every_stored_view_draws_from_the_minimum(router: &MultiServiceRouter, case: &str) {
    for arn in every_view(router, case).await {
        let (status, body) = list_sources(router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a listed view must resolve, got {status} {body:?} for {arn}"
        );
        let sources = reported_sources(&body);
        assert!(
            sources.len() >= MIN_SOURCE_VIEWS_PER_VIEW,
            "case {case:?}: {arn} must draw from at least {MIN_SOURCE_VIEWS_PER_VIEW} source \
             view, got {sources:?}"
        );
    }
}

#[tokio::test]
async fn a_forced_delete_removes_the_derived_views_it_would_leave_without_a_source() {
    let (router, engine) = emulator_with_engine();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        // The view the delete names, and the derived views drawing from it. Every
        // source any of them holds is a view this store really holds.
        let target = create_view(
            &router,
            &engine,
            case,
            &format!("fdel-{index}-target"),
            &[PRIMARY_ARN.to_string()],
        )
        .await;

        let mut derived = Vec::new();
        for (nth, spec) in row.derived.iter().enumerate() {
            let mut others = Vec::new();
            for slot in 0..spec.others {
                others.push(
                    create_view(
                        &router,
                        &engine,
                        case,
                        &format!("fdel-{index}-{nth}-other-{slot}"),
                        &[PRIMARY_ARN.to_string()],
                    )
                    .await,
                );
            }
            let mut held = others.clone();
            held.insert(spec.at.min(others.len()), target.clone());
            let arn = create_view(
                &router,
                &engine,
                case,
                &format!("fdel-{index}-{nth}-drawing"),
                &held,
            )
            .await;
            let (status, body) = list_sources(&router, &arn).await;
            assert_eq!(
                (status, reported_sources(&body)),
                (200, held.clone()),
                "case {case:?}: the view must be created holding every source, got {body:?}"
            );
            derived.push((arn, others));
        }

        let (status, forced) = call(
            &router,
            "DeleteBillingView",
            &json!({ "arn": target, "force": true }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the forced delete to answer 200, got {status} {forced:?}"
        );

        for (arn, others) in &derived {
            let (status, body) = list_sources(&router, arn).await;
            if others.is_empty() {
                // The delete took its last source, so the record cannot stay.
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: a view left without a source goes with the delete, got \
                     {status} {body:?}"
                );
                let (status, got) = call(&router, "GetBillingView", &json!({ "arn": arn })).await;
                assert_eq!(
                    (status, error_code(&got).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: no read resolves the removed view, got {status} {got:?}"
                );
                assert!(
                    !every_view(&router, case).await.contains(arn),
                    "case {case:?}: the removed view {arn} must not be listed"
                );
                continue;
            }
            // It keeps another source, so it stays — holding exactly what the
            // delete did not name, in the order it held them.
            assert_eq!(
                (status, reported_sources(&body)),
                (200, others.clone()),
                "case {case:?}: expected the sources it held minus the deleted one, got {body:?}"
            );
            let (status, got) = call(&router, "GetBillingView", &json!({ "arn": arn })).await;
            assert_eq!(
                (status, got["billingView"]["sourceViewCount"].as_u64()),
                (200, Some(others.len() as u64)),
                "case {case:?}: sourceViewCount counts the sources that remain, got {got:?}"
            );
        }

        // Whatever each row did, the store holds no view below the bound.
        every_stored_view_draws_from_the_minimum(&router, case).await;
    }
}

#[tokio::test]
async fn the_cascade_follows_the_chain_until_a_link_keeps_a_source() {
    // Chains of four links, each drawing only from the link below it, except the
    // link at `keeps_primary` (when a row names one), which also draws from the
    // account's PRIMARY view. Deleting the bottom link with `force` removes
    // every link above it up to the one that keeps a source of its own.
    let rows: Vec<(&str, Option<usize>)> = vec![
        ("no link keeps a source of its own", None),
        ("the link just above the deleted one keeps one", Some(0)),
        ("the middle link keeps one", Some(1)),
        ("only the top link keeps one", Some(2)),
    ];

    for (index, (case, keeps_primary)) in rows.iter().enumerate() {
        let (router, engine) = emulator_with_engine();
        let bottom = create_view(
            &router,
            &engine,
            case,
            &format!("chain-{index}-bottom"),
            &[PRIMARY_ARN.to_string()],
        )
        .await;

        // The links above the bottom one, lowest first.
        let mut links = Vec::new();
        for level in 0..3usize {
            let below = links.last().cloned().unwrap_or_else(|| bottom.clone());
            let mut held = vec![below];
            if *keeps_primary == Some(level) {
                held.push(PRIMARY_ARN.to_string());
            }
            links.push(
                create_view(
                    &router,
                    &engine,
                    case,
                    &format!("chain-{index}-link-{level}"),
                    &held,
                )
                .await,
            );
        }

        let (status, forced) = call(
            &router,
            "DeleteBillingView",
            &json!({ "arn": bottom, "force": true }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the forced delete to answer 200, got {status} {forced:?}"
        );

        // Every link below the one that keeps a source is gone; that link and
        // everything above it stays, because each of them still draws from a view
        // the store holds.
        let survives_from = keeps_primary.unwrap_or(links.len());
        for (level, arn) in links.iter().enumerate() {
            let (status, body) = call(&router, "GetBillingView", &json!({ "arn": arn })).await;
            if level < survives_from {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: link {level} was left without a source, got {status} {body:?}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: link {level} keeps a source and stays, got {status} {body:?}"
                );
            }
        }
        every_stored_view_draws_from_the_minimum(&router, case).await;
    }
}
