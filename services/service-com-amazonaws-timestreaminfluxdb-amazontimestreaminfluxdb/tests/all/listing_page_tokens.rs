// SPDX-License-Identifier: CC0-1.0

//! The continuation tokens this service's paginated listings hand back, end to end over the
//! wire.
//!
//! RULE: a `nextToken` carries a position in ONE listing's walk, and a listing honours it
//! only because this store MINTED it — a value nothing minted, one minted by another
//! listing, and one altered on the way back name no position at all and are refused
//! `400 ValidationException` with the one fixed sentence, rather than restarting the client
//! somewhere else; a token the listing itself minted resumes it strictly after the record it
//! was handed back on, so every stored record is yielded exactly once.
//!
//! The rows span what the rule generalises over: WHICH paginated listing is being paged
//! (every one of them this service implements) and HOW the token fails to be that listing's
//! own (unminted, foreign, truncated, altered) — and, for the accepted half, the number of
//! stored records and the page size.
//!
//! The suite drives real `awsJson1_0` requests through the same [`MultiServiceRouter`] the
//! production router dispatches with, reusing the harness in
//! [`crate::db_instance_lifecycle`] (`router_and_engine`, `call`, `ok`).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_timestreaminfluxdb_amazontimestreaminfluxdb as influxdb;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_lifecycle::{call, ok, router_and_engine};

/// What a listing answers a `nextToken` it did not mint with: wholly fixed text, naming the
/// member and asking for a value the service itself minted, with nothing of the refused
/// value interpolated.
const INVALID_NEXT_TOKEN_MESSAGE: &str =
    "Invalid input for nextToken. Provide a valid nextToken value.";

/// Every paginated listing this service implements — the operations whose input carries a
/// `nextToken` (`smithy_query(query="operation",
/// operation="ListDbBackups,ListDbClusters,ListDbInstances,ListDbParameterGroups")`), less
/// `ListDbInstancesForCluster`, which is still scaffolded and answers 501 for every request.
const PAGINATED_LISTINGS: &[&str] = &[
    "ListDbBackups",
    "ListDbClusters",
    "ListDbInstances",
    "ListDbParameterGroups",
];

/// A router whose store already holds at least two records of every collection the listings
/// above walk, so each of them has a further page to hand a token back for.
///
/// The account is subscribed to the AWS Marketplace offering a multi-node DB cluster is
/// gated behind, which a buyer does out of band of every operation here.
async fn seeded_router() -> MultiServiceRouter {
    let (router, engine) = router_and_engine();
    influxdb::state::subscribe_account_to_marketplace_offering(
        &*engine,
        influxdb::state::READ_REPLICAS_OFFERING,
    )
    .expect("the shared engine holds this service's store");

    for ordinal in 0..2 {
        let instance = ok(
            "a stored DB instance",
            call(
                &router,
                "CreateDbInstance",
                json!({
                    "name": format!("paging-instance-{ordinal}"),
                    "password": "supersecret1",
                    "dbInstanceType": "db.influx.medium",
                    "allocatedStorage": 20,
                    "vpcSubnetIds": ["subnet-aaa"],
                    "vpcSecurityGroupIds": ["sg-aaa"],
                }),
            )
            .await,
        );
        let db_resource_id = instance["id"]
            .as_str()
            .expect("the create reports the minted id")
            .to_string();
        ok(
            "a stored DB backup",
            call(
                &router,
                "CreateDbBackup",
                json!({
                    "name": format!("paging-backup-{ordinal}"),
                    "dbResourceId": db_resource_id,
                }),
            )
            .await,
        );
        ok(
            "a stored DB cluster",
            call(
                &router,
                "CreateDbCluster",
                json!({
                    "name": format!("paging-cluster-{ordinal}"),
                    "dbInstanceType": "db.influx.large",
                    "vpcSubnetIds": ["subnet-aaa", "subnet-bbb"],
                    "vpcSecurityGroupIds": ["sg-aaa"],
                }),
            )
            .await,
        );
        ok(
            "a stored DB parameter group",
            call(
                &router,
                "CreateDbParameterGroup",
                json!({ "name": format!("PagingGroup{ordinal}") }),
            )
            .await,
        );
    }
    router
}

/// One page of `operation`, of at most one item.
async fn first_page(router: &MultiServiceRouter, operation: &str) -> Value {
    ok(
        operation,
        call(router, operation, json!({ "maxResults": 1 })).await,
    )
}

/// The `nextToken` each listing hands back on its own first page.
async fn minted_tokens(router: &MultiServiceRouter) -> BTreeMap<&'static str, String> {
    let mut minted = BTreeMap::new();
    for operation in PAGINATED_LISTINGS {
        let page = first_page(router, operation).await;
        let token = page["nextToken"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {operation:?}: a further page must hand back a token, got {page}")
            })
            .to_string();
        minted.insert(*operation, token);
    }
    minted
}

#[tokio::test]
async fn a_next_token_a_listing_did_not_mint_is_refused() {
    let router = seeded_router().await;
    let minted = minted_tokens(&router).await;

    for operation in PAGINATED_LISTINGS {
        let own = minted
            .get(operation)
            .expect("every listing minted a token")
            .clone();
        // A token of ANOTHER listing: the next one in the table, so each row is refused by
        // a listing that is not the one that minted it.
        let foreign = PAGINATED_LISTINGS
            .iter()
            .find(|other| *other != operation)
            .and_then(|other| minted.get(other))
            .expect("another listing minted a token")
            .clone();
        let altered = {
            let mut altered = own.clone();
            // The authenticator leads the token, so the first character covers it: an
            // altered one is a value this store did not mint.
            let head = if own.starts_with('A') { 'B' } else { 'A' };
            altered.replace_range(0..1, &head.to_string());
            altered
        };
        let rows: Vec<(&str, String)> = vec![
            ("a value nothing minted", "zzzzzzzzzz".to_string()),
            (
                "an id-shaped value nothing minted",
                "a1b2c3d4e5".to_string(),
            ),
            ("a token another listing minted", foreign),
            (
                "this listing's own token with its last character dropped",
                own[..own.len() - 1].to_string(),
            ),
            ("this listing's own token, altered", altered),
        ];
        for (row, token) in rows {
            let case = format!("{operation} with {row}");
            let (status, body) = call(&router, operation, json!({ "nextToken": token })).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body}"
            );
            let class = body["__type"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a `__type`, got {body}"))
                .rsplit('#')
                .next()
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                class, "ValidationException",
                "case {case:?}: expected the modelled client-input class, got {class:?}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(INVALID_NEXT_TOKEN_MESSAGE),
                "case {case:?}: unexpected message in {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_minted_next_token_resumes_the_listing_that_minted_it() {
    let router = seeded_router().await;

    for operation in PAGINATED_LISTINGS {
        // Every record the listing reports, read in one page: the yardstick the paged walk
        // is held to.
        let whole = first_page_ids(&router, operation, None).await;
        assert!(
            whole.len() >= 2,
            "case {operation:?}: the store must hold a further page, got {whole:?}"
        );
        for page_size in [1, 2] {
            let case = format!("{operation} at maxResults {page_size}");
            let mut seen: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0usize;
            loop {
                pages += 1;
                assert!(
                    pages <= whole.len() + 1,
                    "case {case:?}: paging did not terminate after {pages} pages, saw {seen:?}"
                );
                let mut request = json!({ "maxResults": page_size });
                if let Some(token) = &token {
                    request["nextToken"] = json!(token);
                }
                let page = ok(&case, call(&router, operation, request).await);
                let items = page["items"]
                    .as_array()
                    .unwrap_or_else(|| panic!("case {case:?}: expected an `items` list, got {page}"))
                    .clone();
                assert!(
                    items.len() <= page_size,
                    "case {case:?}: a page of {} items exceeds maxResults {page_size}",
                    items.len()
                );
                for item in &items {
                    seen.push(id_of(&case, item));
                }
                match page["nextToken"].as_str() {
                    Some(next) => {
                        // The token is OPAQUE in both senses: it is not the id of the record
                        // the page ended on, and it does not carry that id at all, so a
                        // client can read no position out of it.
                        let last = seen.last().cloned().unwrap_or_default();
                        assert_ne!(
                            next, last,
                            "case {case:?}: the token must not be the record's own id"
                        );
                        assert!(
                            last.is_empty() || !next.contains(&last),
                            "case {case:?}: the token must not carry the record's id, got \
                             {next:?}"
                        );
                        token = Some(next.to_string());
                    }
                    None => break,
                }
            }
            assert_eq!(
                seen, whole,
                "case {case:?}: paging must yield the same records in the same order as one \
                 page, got {seen:?}"
            );
        }
    }
}

/// The ids of one page of `operation`, at `max_results` or at the modelled default.
async fn first_page_ids(
    router: &MultiServiceRouter,
    operation: &str,
    max_results: Option<i64>,
) -> Vec<String> {
    let mut request = json!({});
    if let Some(limit) = max_results {
        request["maxResults"] = json!(limit);
    }
    let page = ok(operation, call(router, operation, request).await);
    page["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {operation:?}: expected an `items` list, got {page}"))
        .iter()
        .map(|item| id_of(operation, item))
        .collect()
}

/// The `id` of one listed record.
fn id_of(case: &str, item: &Value) -> String {
    item["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string `id`, got {item}"))
        .to_string()
}
