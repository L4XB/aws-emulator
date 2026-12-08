// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that every paginated listing of this service resolves a client's
//! `NextToken` through the SAME path: `ListGateways`, `ListHypervisors` and
//! `ListVirtualMachines`.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter` —
//! the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.
//!
//! The rule under test is the one token rule of this service, which each listing now states
//! by one call rather than a branch of its own: an ABSENT token starts the listing at the
//! top, a token is RESOLVED against the store that issued it rather than parsed for its
//! shape, and one this store never issued for that listing is REFUSED — 400
//! `ValidationException` (`smithy_query(query="operation",operation="ListGateways")`:
//! `ValidationException` with `@httpError 400`) carrying no `ErrorCode` and the one fixed
//! sentence — never served as page one. Because it is one rule, the answer to the same
//! condition is identical across the three listings, which is what these cases assert in
//! addition to each listing's own behaviour: the three branches crossed with all three
//! listings, plus the filtered listing's filters, which are part of the question the store
//! is asked and so must still reach it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::PAGE_TOKEN_INVALID_MESSAGE;

use crate::gateway_lifecycle::{build_engine, build_router, REGION};
use crate::page_token_provenance::{forged_tokens, list, listed_arns, seed, Listing, LISTINGS};

/// A token no listing of this service issued whose spelling says nothing about any one
/// resource type, so one string can be replayed against all three listings and their
/// refusals compared to each other.
const UNISSUED_TOKEN: &str = "not-a-token-this-service-issued";

/// How one listing answered an unissued token, in the parts the rule fixes: the status, the
/// awsJson error discriminator, the stated sentence and whether an `ErrorCode` was carried
/// at all.
#[derive(Debug, PartialEq, Eq)]
struct Refusal {
    status: u16,
    code: Option<String>,
    message: Option<String>,
    carries_error_code: bool,
}

/// Drive `listing` with `body` plus `token` and read the refusal off the reply, asserting
/// nothing of the listing was served by it.
async fn refusal_of(
    router: &MultiServiceRouter,
    listing: &Listing,
    body: &Value,
    token: &str,
    case: &str,
) -> Refusal {
    let mut request = body.clone();
    request["NextToken"] = json!(token);
    let refused = list(router, REGION, listing, &request).await;
    let served = listed_arns(&refused, listing);
    assert!(
        served.is_empty(),
        "case {case:?}: a refused listing must serve no records, got {served:?}"
    );
    assert_eq!(
        refused.next_token(),
        None,
        "case {case:?}: a refused listing must promise no successor, got {:?}",
        refused.body
    );
    Refusal {
        status: refused.status,
        code: refused.code.clone(),
        message: refused.str_at("/Message").map(str::to_string),
        carries_error_code: refused.body.get("ErrorCode").is_some(),
    }
}

/// The refusal the one rule prescribes, for the assertions below to compare against.
fn prescribed_refusal() -> Refusal {
    Refusal {
        status: 400,
        code: Some("ValidationException".to_string()),
        message: Some(PAGE_TOKEN_INVALID_MESSAGE.to_string()),
        carries_error_code: false,
    }
}

/// All three listings answer the three branches of the token rule — absent, issued,
/// unissued — the same way, and their refusals of the same condition are identical.
#[tokio::test]
async fn every_listing_resolves_a_page_token_by_the_one_rule() {
    let engine = build_engine();
    let router = build_router(&engine);
    let seeded = seed(&engine, &router, REGION, 2).await;

    let mut refusals: Vec<(&'static str, Refusal)> = Vec::new();

    for listing in LISTINGS {
        let mut records = seeded.of(&listing).to_vec();
        records.sort();
        assert!(
            records.len() >= 2,
            "case {}: the seed must store at least two records for a token to mean \
             anything, got {records:?}",
            listing.operation
        );

        // Branch one: no token at all starts the listing at the top.
        let page_one = list(&router, REGION, &listing, &json!({ "MaxResults": 1 })).await;
        assert_eq!(
            (page_one.status, listed_arns(&page_one, &listing)),
            (200, vec![records[0].clone()]),
            "case {} / no token: the listing must start at the top, got {} {:?}",
            listing.operation,
            page_one.status,
            page_one.body
        );
        let issued = page_one.next_token().unwrap_or_else(|| {
            panic!(
                "case {} / no token: a truncated page must carry a NextToken, got {:?}",
                listing.operation, page_one.body
            )
        });

        // Branch two: the token this listing issued resolves against the store and resumes
        // after the boundary it encodes.
        let resumed = list(
            &router,
            REGION,
            &listing,
            &json!({ "MaxResults": 1, "NextToken": issued }),
        )
        .await;
        assert_eq!(
            (resumed.status, listed_arns(&resumed, &listing)),
            (200, vec![records[1].clone()]),
            "case {} / an issued token: the listing must resume after the boundary, got \
             {} {:?}",
            listing.operation,
            resumed.status,
            resumed.body
        );

        // Branch three: a token this store never issued for this listing is refused, and
        // never answered with page one. The rows span the class the rule generalises over —
        // a boundary of this listing's own resource type that was never minted, each
        // segment and id spelling altered — beside the one string every listing is asked.
        let mut rows = vec![("a string no listing issued".to_string(), UNISSUED_TOKEN.to_string())];
        rows.extend(forged_tokens(&listing));
        for (row, token) in rows {
            let case = format!("{} / {row}", listing.operation);
            let refusal = refusal_of(
                &router,
                &listing,
                &json!({ "MaxResults": 1 }),
                &token,
                &case,
            )
            .await;
            assert_eq!(
                refusal,
                prescribed_refusal(),
                "case {case:?}: an unissued token must be refused by the one rule, got \
                 {refusal:?}"
            );
        }

        refusals.push((
            listing.operation,
            refusal_of(
                &router,
                &listing,
                &json!({ "MaxResults": 1 }),
                UNISSUED_TOKEN,
                listing.operation,
            )
            .await,
        ));
    }

    // One condition, one answer: the three listings refused the very same token alike.
    for (operation, refusal) in &refusals {
        assert_eq!(
            refusal,
            &refusals[0].1,
            "case {operation:?}: every listing must answer an unissued token exactly as \
             {:?} does, got {refusal:?}",
            refusals[0].0
        );
    }
}

/// The listing that takes a FILTER resolves its token under that filter: the filters are
/// part of the question the store is asked, so a token the unfiltered listing issued is
/// refused by the filtered one and the other way round, while each resumes its own.
#[tokio::test]
async fn the_filtered_listing_resolves_its_token_under_its_own_filter() {
    let engine = build_engine();
    let router = build_router(&engine);
    let seeded = seed(&engine, &router, REGION, 2).await;
    let listing = LISTINGS[2];
    let hypervisor = seeded
        .hypervisors
        .first()
        .expect("the seed imported a hypervisor")
        .clone();
    let mut machines = seeded.machines.clone();
    machines.sort();

    // (case, the body beside the token) — the unfiltered listing and the filtered one,
    // which are two different listings of the same resource type.
    let queries = [
        ("unfiltered", json!({ "MaxResults": 1 })),
        (
            "filtered by hypervisor",
            json!({ "MaxResults": 1, "HypervisorArn": hypervisor }),
        ),
    ];

    let mut issued: Vec<(&str, Value, String)> = Vec::new();
    for (case, body) in &queries {
        let page_one = list(&router, REGION, &listing, body).await;
        assert_eq!(
            (page_one.status, listed_arns(&page_one, &listing)),
            (200, vec![machines[0].clone()]),
            "case {case:?}: page one must hold the first machine in ARN order, got {} {:?}",
            page_one.status,
            page_one.body
        );
        let token = page_one.next_token().unwrap_or_else(|| {
            panic!("case {case:?}: a truncated page must carry a NextToken, got {:?}", page_one.body)
        });
        issued.push((*case, body.clone(), token));
    }

    for (case, body, token) in &issued {
        // Its own query resumes after the boundary the token encodes.
        let mut request = body.clone();
        request["NextToken"] = json!(token);
        let resumed = list(&router, REGION, &listing, &request).await;
        assert_eq!(
            (resumed.status, listed_arns(&resumed, &listing)),
            (200, vec![machines[1].clone()]),
            "case {case:?}: a listing must resume the token it issued itself, got {} {:?}",
            resumed.status,
            resumed.body
        );

        // Every OTHER query of the same records refuses it: it is not a token a previous
        // response of that listing returned.
        for (other_case, other_body) in &queries {
            if other_case == case {
                continue;
            }
            let row = format!("{other_case} replaying the token {case} issued");
            let refusal = refusal_of(&router, &listing, other_body, token, &row).await;
            assert_eq!(
                refusal,
                prescribed_refusal(),
                "case {row:?}: a token another query of this listing issued must be refused \
                 by the one rule, got {refusal:?}"
            );
        }
    }
}
