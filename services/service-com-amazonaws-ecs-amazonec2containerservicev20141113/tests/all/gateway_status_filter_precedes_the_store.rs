// SPDX-License-Identifier: CC0-1.0

//! WHEN a gateway listing judges the `status` filter it was handed — relative to everything in
//! the same request that only the STORE could answer for — driven end to end over the shared
//! wire harness in [`crate::ecs_wire`].
//!
//! The rule under test, for the listings of this surface whose `status` filter is a list of that
//! listing's own status enum (`smithy_query(query="operation",operation="ListGateways,\
//! ListGatewayRoutes,ListGatewayClusterAssociations")`):
//!
//! > **A `status` filter carrying an entry the listing cannot read is refused BEFORE the listing
//! > resolves a reference or assembles a page.** Which statuses the filter names is decided by
//! > the request alone, so a filter naming a status the filtered resource is never in among the
//! > entries its member admits is answered as the client action it is (`ClientException`, HTTP
//! > 400, `Invalid status filter value: <the first such entry>`) whatever else the same request
//! > carries that only the store could have refused — a `gateway` reference this account resolves
//! > no gateway of, or a `nextToken` this listing never minted — and the store those other
//! > refusals would have come from is left exactly as it was. Where that entry sits PAST the
//! > entries the member admits it is not read at all, so the request carries only the fault the
//! > store finds and that is the refusal it earns.
//!
//! Each of those other refusals is driven on its own first, so a row where the status entry wins
//! is a row where the request really carried two faults and the one decided without the store
//! was answered.
//!
//! The sibling suites pin the other halves of the same rule: [`crate::list_status_filter_sets`]
//! that the filter names a SET, [`crate::gateway_status_filter_foreign_enum_tokens`] WHICH
//! tokens each listing's own enum publishes, and
//! [`crate::gateway_status_filter_entry_positions`] that the position of the judged entry does
//! not matter. What this suite adds is WHEN the judgement happens.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal};
use crate::list_status_filter_sets::{
    gateway_environment, ASSOCIATION_STATUSES, GATEWAY_ROUTE_STATUSES, GATEWAY_STATUSES,
};

/// The modelled errors this surface answers with: the client action a request it will not serve
/// at all earns, and the one sentence it publishes for a gateway it will not act on, whose code
/// is `AccessDeniedException` (`smithy_query(query="operation",\
/// operation="ListGatewayClusterAssociations")`).
const CLIENT_EXCEPTION: &str = "ClientException";
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The sentence a `nextToken` the listing never minted earns.
const INVALID_NEXT_TOKEN: &str = "Invalid nextToken";

/// The sentence a `gateway` reference this account resolves no gateway of earns, which
/// deliberately says no more to a caller naming a gateway it may not see than to one naming a
/// gateway that is not there.
const GATEWAY_REFERENCE_DENIED: &str =
    "You are not authorized to perform this operation on the specified gateway, or it does not \
     exist.";

/// A gateway NAME this account holds no gateway under — a name, not an ARN, because an ARN
/// already identifies one gateway of one account and is read as the filter it is.
const ABSENT_GATEWAY: &str = "no-gateway-of-this-account";

/// A `nextToken` no listing of this surface ever minted.
const UNISSUED_TOKEN: &str = "not-a-token";

/// One listing under test: the operation and the statuses its own enum publishes.
struct Listing {
    operation: &'static str,
    published: &'static [&'static str],
}

const LISTINGS: [Listing; 3] = [
    Listing {
        operation: "ListGateways",
        published: &GATEWAY_STATUSES,
    },
    Listing {
        operation: "ListGatewayRoutes",
        published: &GATEWAY_ROUTE_STATUSES,
    },
    Listing {
        operation: "ListGatewayClusterAssociations",
        published: &ASSOCIATION_STATUSES,
    },
];

/// The faults of a request that only the STORE can answer for, for `operation`: each is refused
/// on its own, and each has to lose to a status entry the listing cannot read. The `gateway`
/// filter is one of them for the two listings that take it; `ListGateways` filters by `names`
/// and takes no gateway reference at all.
fn store_faults(operation: &str) -> Vec<(&'static str, Value, &'static str, &'static str)> {
    let mut faults = vec![(
        "a nextToken this listing never minted",
        json!({ "nextToken": UNISSUED_TOKEN }),
        CLIENT_EXCEPTION,
        INVALID_NEXT_TOKEN,
    )];
    if operation != "ListGateways" {
        faults.push((
            "a gateway name this account holds no gateway under",
            json!({ "gateway": ABSENT_GATEWAY }),
            ACCESS_DENIED_EXCEPTION,
            GATEWAY_REFERENCE_DENIED,
        ));
    }
    faults
}

/// Status entries `published` does not carry, each a different way of naming a status the
/// filtered resource is never in: a published status spelled in the wrong case, a status of a
/// SIBLING listing of this same surface, and a status of another resource of this API
/// altogether.
fn unreadable_statuses(published: &[&str]) -> Vec<(&'static str, String)> {
    let siblings: Vec<&str> = GATEWAY_STATUSES
        .iter()
        .chain(GATEWAY_ROUTE_STATUSES.iter())
        .chain(ASSOCIATION_STATUSES.iter())
        .copied()
        .filter(|status| !published.contains(status))
        .collect();
    vec![
        (
            "a published status spelled in lower case",
            published[0].to_lowercase(),
        ),
        (
            "a status of a sibling listing of this surface",
            siblings
                .first()
                .expect("every gateway listing's enum leaves a sibling status out")
                .to_string(),
        ),
        // `PENDING` is a status of other resources of this API (a task's desired status, a
        // service deployment's) and of none of the gateway surface's.
        (
            "a status of another resource of this API",
            "PENDING".to_string(),
        ),
    ]
}

/// What the account's gateway surface reports under NO filter at all: the gateways, the
/// associations and the routes it holds. The reading a refusal must leave untouched.
async fn reported(router: &MultiServiceRouter, case: &str) -> Value {
    let gateways = ok(router, "ListGateways", json!({}), case).await;
    let associations = ok(router, "ListGatewayClusterAssociations", json!({}), case).await;
    let routes = ok(router, "ListGatewayRoutes", json!({}), case).await;
    json!({
        "gateways": list(&gateways, "gateways", case),
        "gatewayClusterAssociations": list(
            &associations,
            "gatewayClusterAssociations",
            case,
        ),
        "gatewayRoutes": list(&routes, "gatewayRoutes", case),
    })
}

#[tokio::test]
async fn a_status_entry_outside_the_enum_is_refused_before_the_store_is_read() {
    let case = "a status filter beside a fault only the store could find";
    let router = gateway_environment(case).await;

    // What the surface holds before any of the refusals below: one gateway of the account and
    // one association of it with a cluster, so the reading the refusals must leave untouched is
    // a reading of something.
    let before = reported(&router, case).await;
    assert_eq!(
        (
            before["gateways"].as_array().map(Vec::len),
            before["gatewayClusterAssociations"].as_array().map(Vec::len),
        ),
        (Some(1), Some(1)),
        "case {case:?}: expected the environment to hold one gateway and one association, got \
         {before}"
    );

    for listing in &LISTINGS {
        let operation = listing.operation;
        for (fault, request, fault_code, fault_message) in store_faults(operation) {
            // The fault ON ITS OWN is refused for what only the store could tell: this is what
            // makes each paired row below a request with two faults in it.
            let row = format!("{operation}: {fault}");
            let (code, message) = refusal(&router, operation, request.clone(), &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (fault_code, fault_message),
                "case {row:?}: expected the refusal only the store could answer for, got {code} \
                 with {message:?}"
            );

            for (shape, token) in unreadable_statuses(listing.published) {
                // The same fault, now beside a status entry this listing cannot read: the request
                // carries two faults and the one decided without the store is answered.
                let row = format!("{operation}: {fault}, with {shape} alone in the filter");
                let mut body = request.clone();
                body["status"] = json!([token.clone()]);
                let (code, message) = refusal(&router, operation, body, &row).await;
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (
                        CLIENT_EXCEPTION,
                        format!("Invalid status filter value: {token}").as_str()
                    ),
                    "case {row:?}: expected the status entry {token:?} to be refused before the \
                     store was read, got {code} with {message:?}"
                );

                // PAST the entries the member admits — one per status the resource can be in —
                // the entry is not read at all, so the filter is readable: the request's only
                // fault is the one the store finds, and that is the refusal it earns.
                let row = format!(
                    "{operation}: {fault}, with {shape} past the entries the member admits"
                );
                let mut body = request.clone();
                let mut statuses: Vec<String> = listing
                    .published
                    .iter()
                    .map(|status| (*status).to_string())
                    .collect();
                statuses.push(token.clone());
                body["status"] = json!(statuses);
                let (code, message) = refusal(&router, operation, body, &row).await;
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    (fault_code, fault_message),
                    "case {row:?}: expected the readable filter to leave the store's own refusal, \
                     got {code} with {message:?}"
                );
            }

            // A filter whose every entry IS a status the resource can be in names a status to
            // report, so the request's only fault is the one the store finds and that is the
            // refusal it earns.
            let row = format!("{operation}: {fault}, with every entry published");
            let mut body = request.clone();
            body["status"] = json!(listing.published);
            let (code, message) = refusal(&router, operation, body, &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (fault_code, fault_message),
                "case {row:?}: expected the readable filter to leave the store's own refusal, \
                 got {code} with {message:?}"
            );
        }
    }

    // And every one of those refusals left the surface as it found it: the gateway, the
    // association and the routes are reported exactly as before.
    let after = reported(&router, case).await;
    assert_eq!(
        after, before,
        "case {case:?}: expected the refused listings to change nothing, got {after} where the \
         surface held {before}"
    );
}
