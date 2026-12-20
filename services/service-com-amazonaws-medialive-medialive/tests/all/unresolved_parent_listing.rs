// SPDX-License-Identifier: CC0-1.0

//! What a listing bound under a parent resource answers when the parent id
//! resolves to NOTHING — end to end over the restJson1 wire.
//!
//! The rule the suite below asserts, over a TABLE that spans its class rather
//! than one recorded request: a collection listing whose operation models no
//! `NotFoundException` does not refuse a parent id that resolves to no resource.
//! The id resolves to an EMPTY collection, so the listing answers its modelled
//! 200 with no entries and the continuation token that ends a walk — a client
//! enumerating ids it may no longer hold reads "no entries" rather than a
//! failure. An operation that ACTS on that same id — reading the cluster itself,
//! or creating a resource in it — has a resource that is not there, and is
//! refused as that cluster not found: 404 `NotFoundException` naming it by its
//! ARN, whether or not the operation's own `errors` list declares the shape.
//! Both halves are asserted here, so the boundary between them is drawn by what
//! the id names — a collection or a resource — and not by the path.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted is
//! the emulator's wire behaviour rather than an internal function's return value.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::anywhere_resource_identity::{cluster_arn, page_token};
use crate::channel_placement_groups::created as created_group;
use crate::node_lifecycle::{cluster, created as created_node};
use crate::support::percent_encoded;
use crate::wire::{call, error_code, error_message, medialive};

/// The two listings bound under the cluster path whose model declares NO
/// `NotFoundException` (`smithy_query(query="operation",
/// operation="ListNodes,ListChannelPlacementGroups")`), each with the member its
/// page carries its entries in.
const LISTINGS_WITH_NO_NOT_FOUND: [(&str, &str, &str); 2] = [
    ("ListNodes", "nodes", "nodes"),
    (
        "ListChannelPlacementGroups",
        "channelplacementgroups",
        "channelPlacementGroups",
    ),
];

/// The reads of the SAME cluster id that ACT on the cluster rather than on a
/// collection inside it, and so have a resource that is not there to refuse
/// about: `DescribeCluster` and `ListClusterAlerts`, which declare
/// `NotFoundException` (`smithy_query(query="operation",
/// operation="DescribeCluster,ListClusterAlerts")`).
const READS_THAT_REFUSE: [(&str, &str); 2] = [("DescribeCluster", ""), ("ListClusterAlerts", "/alerts")];

/// Every query a client pages or resumes one of these listings with: none, a page
/// size, a resume token spelled the way this service mints an id, and both.
const QUERIES: [(&str, &str); 4] = [
    ("no query", ""),
    ("a page size", "?maxResults=1"),
    ("a resume token", "?nextToken=9000001"),
    ("both", "?maxResults=1&nextToken=9000001"),
];

/// One listing of one cluster, with `query` appended verbatim.
async fn list(
    router: &MultiServiceRouter,
    cluster_id: &str,
    collection: &str,
    query: &str,
) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/prod/clusters/{cluster_id}/{collection}{query}"),
        None,
    )
    .await
}

/// Rule: a cluster-scoped listing answers an empty page for a `ClusterId` that
/// resolves to nothing, while the operations that act on that same id — reading
/// the cluster, or creating a node in it — are refused 404 `NotFoundException`
/// naming the cluster by its ARN.
///
/// The rows differ along WHICH listing answers, along the FORM of the id that
/// resolves to nothing (one this service never minted, one that is not numeric at
/// all, one a path label must percent-encode, one that names another resource
/// type) and along how the request is paged or resumed ([`QUERIES`]), because that
/// is what the rule generalises over.
#[tokio::test]
async fn a_listing_that_models_no_not_found_answers_an_empty_page_for_an_unknown_cluster() {
    let router = medialive();
    // A cluster that DOES exist, holding one entry in each collection, so an
    // empty page below is the resolution of the path's id and not an empty store.
    let live = cluster(&router, "live-cluster").await;
    let node = created_node(&router, "the bystander node", &live, json!({ "name": "held" })).await;
    created_group(&router, "the bystander group", &live, json!({ "name": "held-group" })).await;
    let node_id = node["id"].as_str().unwrap_or_default().to_string();

    for (form, identifier) in [
        ("an id the service never minted", "9999999".to_string()),
        ("an identifier that is not numeric", "no-such-cluster".to_string()),
        ("an identifier a label must percent-encode", "no such cluster".to_string()),
        ("another resource type's id", node_id.clone()),
    ] {
        let encoded = percent_encoded(&identifier);
        for (operation, collection, items) in LISTINGS_WITH_NO_NOT_FOUND {
            for (paging, query) in QUERIES {
                let case = format!("{operation} with {form}, {paging}");
                let (status, body) = list(&router, &encoded, collection, query).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the modelled 200, got {status}: {body}"
                );
                assert_eq!(
                    body[items],
                    json!([]),
                    "case {case:?}: expected no entries under a cluster id that resolves to \
                     nothing, got {body}"
                );
                assert_eq!(
                    page_token(&case, &body),
                    None,
                    "case {case:?}: expected the empty page to end the walk, got {body}"
                );
            }
        }

        // The same id on the operations that ACT on the cluster is refused 404,
        // naming the cluster by the ARN composed from the region the request was
        // signed for and the label it carried — the read of the cluster itself,
        // and the create of a node in it, whose own `errors` list declares no
        // not-found shape and does not get to pick the class for a resource that
        // is not there.
        for (operation, method, suffix, body) in READS_THAT_REFUSE
            .map(|(operation, suffix)| (operation, "GET", suffix, None))
            .into_iter()
            .chain([(
                "CreateNode",
                "POST",
                "/nodes",
                Some(json!({ "name": "node-of-no-cluster" })),
            )])
        {
            let case = format!("{operation} with {form}");
            let (status, body) = call(
                &router,
                method,
                &format!("/prod/clusters/{encoded}{suffix}"),
                body,
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the modelled 404, got {status}: {body}"
            );
            assert_eq!(
                error_code(status, &body),
                "NotFoundException",
                "case {case:?}: expected NotFoundException, got {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("Cluster {} not found", cluster_arn(&identifier)),
                "case {case:?}: expected the refusal to name the cluster it was given, got {body}"
            );
        }
    }

    // None of those reads changed anything: the cluster that does exist still
    // reports the entries it holds.
    for (operation, collection, items) in LISTINGS_WITH_NO_NOT_FOUND {
        let case = format!("{operation} of the live cluster");
        let (status, body) = list(&router, &live, collection, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {body}"
        );
        assert_eq!(
            body[items].as_array().map_or(0, Vec::len),
            1,
            "case {case:?}: expected the one entry the cluster holds, got {body}"
        );
    }
}
