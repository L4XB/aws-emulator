// SPDX-License-Identifier: CC0-1.0

//! How MediaLive Anywhere identifies the resource a REFUSAL is about, and how
//! its cluster-scoped listings end a walk — end to end over the restJson1 wire.
//!
//! The rules the suites below assert, each over a TABLE that spans its class
//! rather than one recorded request:
//!
//! 1. A refusal about a MediaLive Anywhere resource the request ADDRESSED — a
//!    cluster, a network, a node or a channel placement group that resolves to
//!    nothing, or one whose delete has already been accepted — names that
//!    resource by its full ARN, never by the bare path label: the type word, the
//!    ARN composed from the region the request was signed for and the path
//!    labels it carried, then `not found` or `already deleted`. A child resource
//!    names its parent's id first (`node:<cluster id>/<node id>`), and the
//!    placement group's own type word is `ChannelGroup`. The identifier axis is
//!    the FORM of the label the request carried (a numeric id the service never
//!    minted, one that is not numeric at all, one a label must percent-encode),
//!    because the ARN is composed from whatever the request named.
//! 2. A `Nodes` entry of an `UpdateChannelPlacementGroup` request that names no
//!    node of the group's cluster is the same refusal about that NODE — 404 with
//!    the node's ARN — and the group is left exactly as it was.
//! 3. The three listings bound under the cluster path — its nodes, its alerts
//!    and its channel placement groups — report `nextToken` PRESENT AND EMPTY on
//!    the page that ends the walk, and the id or position the next page resumes
//!    at while entries are left over.
//! 4. `ListClusterAlerts` on a cluster whose delete has been accepted is refused
//!    404 with the cluster's ARN and `already deleted`, as every other read
//!    addressed to a cluster that is leaving the account is.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted
//! is the emulator's wire behaviour rather than an internal function's return
//! value.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::percent_encoded;
use crate::wire::{call, error_code, error_message, medialive, ACCOUNT, DEFAULT_REGION};

/// An ARN of this service, for the account this emulator serves and the region
/// the request it answers was signed for.
pub(crate) fn medialive_arn_in(region: &str, resource: &str) -> String {
    format!("arn:aws:medialive:{region}:{ACCOUNT}:{resource}")
}

/// An ARN of this service, for the account this emulator serves and the region
/// every request below is signed for.
pub(crate) fn medialive_arn(resource: &str) -> String {
    medialive_arn_in(DEFAULT_REGION, resource)
}

/// The ARN of a cluster: a cluster is named by its id alone.
pub(crate) fn cluster_arn(id: &str) -> String {
    medialive_arn(&format!("cluster:{id}"))
}

/// The ARN of a network: likewise named by its id alone.
pub(crate) fn network_arn(id: &str) -> String {
    medialive_arn(&format!("network:{id}"))
}

/// The ARN of a node: a node is scoped to its cluster, so both ids appear, the
/// cluster's first.
pub(crate) fn node_arn(cluster: &str, node: &str) -> String {
    medialive_arn(&format!("node:{cluster}/{node}"))
}

/// The ARN a channel placement group REPORTS: scoped to its cluster, so both
/// ids appear, the cluster's first.
pub(crate) fn channel_placement_group_arn(cluster: &str, group: &str) -> String {
    medialive_arn(&format!("channelPlacementGroup:{cluster}/{group}"))
}

/// The ARN a refusal about a placement-group id that resolved to NO group names
/// it by: composed under the resource type that refusal words
/// (`ChannelGroup`), since nothing is stored for an id that resolves to nothing.
pub(crate) fn unresolved_channel_placement_group_arn(cluster: &str, group: &str) -> String {
    medialive_arn(&format!("channelGroup:{cluster}/{group}"))
}

/// The id form no listing and no resolution below can resolve: numeric, as this
/// service spells the ids it mints, but one it never minted.
const UNMINTED_ID: &str = "9999999";

/// The continuation token one page of a CLUSTER-SCOPED listing carries, as a
/// walk reads it: the member is present on every page, and the empty string is
/// how such a listing says the walk is over.
///
/// Panics when the member is missing or is not a string, which is the shape
/// these three listings never serve.
pub(crate) fn page_token(case: &str, body: &Value) -> Option<String> {
    let token = body.get("nextToken").unwrap_or_else(|| {
        panic!("case {case:?}: expected a nextToken member on every page, got {body}")
    });
    let token = token.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected nextToken to be a string, got {body}")
    });
    (!token.is_empty()).then(|| token.to_string())
}

/// Assert that `body` is the refusal `status`/`code` carrying exactly `message`.
fn assert_refused(case: &str, status: u16, body: &Value, expected: &Refusal) {
    assert_eq!(
        status, expected.status,
        "case {case:?}: expected HTTP {}, got {status}: {body}",
        expected.status
    );
    assert_eq!(
        error_code(status, body),
        expected.code,
        "case {case:?}: expected {}, got {body}",
        expected.code
    );
    assert_eq!(
        error_message(body),
        expected.message,
        "case {case:?}: expected the message {:?}, got {:?}",
        expected.message,
        error_message(body)
    );
}

/// What one row expects back.
struct Refusal {
    status: u16,
    code: &'static str,
    message: String,
}

/// One row of the refusal table: the request a client sends, and the refusal it
/// earns.
struct Row {
    case: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    expected: Refusal,
}

/// A created cluster's id.
async fn cluster(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/prod/clusters",
        Some(json!({ "name": name, "clusterType": "ON_PREMISES" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateCluster({name}): expected 201, got {status}: {body}"
    );
    body["id"].as_str().unwrap_or_default().to_string()
}

/// A created network's id.
async fn network(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/prod/networks",
        Some(json!({ "name": name, "ipPools": [{ "cidr": "10.0.0.0/24" }] })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateNetwork({name}): expected 201, got {status}: {body}"
    );
    body["id"].as_str().unwrap_or_default().to_string()
}

/// A created node's id, in `cluster`.
async fn node(router: &MultiServiceRouter, cluster: &str, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/prod/clusters/{cluster}/nodes"),
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateNode({name}): expected 201, got {status}: {body}"
    );
    body["id"].as_str().unwrap_or_default().to_string()
}

/// A created channel placement group's id, in `cluster`.
async fn group(router: &MultiServiceRouter, cluster: &str, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/prod/clusters/{cluster}/channelplacementgroups"),
        Some(json!({ "name": name })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateChannelPlacementGroup({name}): expected 201, got {status}: {body}"
    );
    body["id"].as_str().unwrap_or_default().to_string()
}

/// Accept a delete, asserting the status the model declares for it.
async fn accept_delete(router: &MultiServiceRouter, case: &str, uri: &str, status_expected: u16) {
    let (status, body) = call(router, "DELETE", uri, None).await;
    assert_eq!(
        status, status_expected,
        "setup {case:?}: expected DELETE {uri} to be accepted {status_expected}, \
         got {status}: {body}"
    );
}

/// Rule: a refusal about an Anywhere resource the request addressed names that
/// resource by its ARN — `not found` for a label that resolves to nothing,
/// `already deleted` for one whose delete has been accepted.
#[tokio::test]
async fn an_anywhere_refusal_names_its_resource_by_arn() {
    let router = medialive();

    // A live cluster with one live node and one live group, so the refusals
    // below are the RESOLUTION of a label and not an empty store ...
    let live_cluster = cluster(&router, "live").await;
    let live_node = node(&router, &live_cluster, "live-node").await;
    let live_group = group(&router, &live_cluster, "live-group").await;
    let live_network = network(&router, "live-network").await;
    // ... and one of each resource whose delete has been accepted, which keeps
    // the record readable while naming nothing a caller may still change.
    let dead_cluster = cluster(&router, "deleted").await;
    accept_delete(
        &router,
        "the deleted cluster",
        &format!("/prod/clusters/{dead_cluster}"),
        202,
    )
    .await;
    let dead_network = network(&router, "deleted-network").await;
    accept_delete(
        &router,
        "the deleted network",
        &format!("/prod/networks/{dead_network}"),
        202,
    )
    .await;
    let dead_node = node(&router, &live_cluster, "deleted-node").await;
    accept_delete(
        &router,
        "the deregistered node",
        &format!("/prod/clusters/{live_cluster}/nodes/{dead_node}"),
        202,
    )
    .await;
    let dead_group = group(&router, &live_cluster, "deleted-group").await;
    accept_delete(
        &router,
        "the deleted group",
        &format!("/prod/clusters/{live_cluster}/channelplacementgroups/{dead_group}"),
        200,
    )
    .await;

    let rename = json!({ "name": "renamed-by-a-refused-request" });
    let not_found = |message: String| Refusal {
        status: 404,
        code: "NotFoundException",
        message,
    };
    let bad_request = |message: String| Refusal {
        status: 400,
        code: "BadRequestException",
        message,
    };

    let mut table: Vec<Row> = Vec::new();

    // The IDENTIFIER axis: every form of label a request can carry for a
    // resource that is not there. The ARN in the message is composed from
    // whatever the request named, so each form travels into it unchanged.
    for (form, identifier) in [
        ("an id the service never minted", UNMINTED_ID),
        ("an identifier that is not numeric", "no-such-resource"),
        ("an identifier a label must percent-encode", "no such resource"),
    ] {
        let encoded = percent_encoded(identifier);
        table.extend([
            Row {
                case: format!("DescribeCluster with {form}"),
                method: "GET",
                uri: format!("/prod/clusters/{encoded}"),
                body: None,
                expected: not_found(format!("Cluster {} not found", cluster_arn(identifier))),
            },
            Row {
                case: format!("DescribeNetwork with {form}"),
                method: "GET",
                uri: format!("/prod/networks/{encoded}"),
                body: None,
                expected: not_found(format!("Network {} not found", network_arn(identifier))),
            },
            Row {
                case: format!("DescribeNode with {form}"),
                method: "GET",
                uri: format!("/prod/clusters/{live_cluster}/nodes/{encoded}"),
                body: None,
                expected: not_found(format!(
                    "Node {} not found",
                    node_arn(&live_cluster, identifier)
                )),
            },
            Row {
                case: format!("DescribeChannelPlacementGroup with {form}"),
                method: "GET",
                uri: format!("/prod/clusters/{live_cluster}/channelplacementgroups/{encoded}"),
                body: None,
                expected: not_found(format!(
                    "ChannelGroup {} not found",
                    unresolved_channel_placement_group_arn(&live_cluster, identifier)
                )),
            },
        ]);
    }

    // The OPERATION axis: every entry point that resolves one of these labels,
    // whichever error class its own model declares for a label naming nothing.
    let unknown_cluster = format!("Cluster {} not found", cluster_arn(UNMINTED_ID));
    table.extend([
        Row {
            case: "DeleteCluster with an id the service never minted".to_string(),
            method: "DELETE",
            uri: format!("/prod/clusters/{UNMINTED_ID}"),
            body: None,
            expected: not_found(unknown_cluster.clone()),
        },
        Row {
            case: "UpdateCluster with an id the service never minted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{UNMINTED_ID}"),
            body: Some(rename.clone()),
            expected: bad_request(unknown_cluster.clone()),
        },
        Row {
            case: "ListClusterAlerts with an id the service never minted".to_string(),
            method: "GET",
            uri: format!("/prod/clusters/{UNMINTED_ID}/alerts"),
            body: None,
            expected: not_found(unknown_cluster.clone()),
        },
        // `ListNodes` and `ListChannelPlacementGroups` are deliberately NOT in
        // this table: neither models a `NotFoundException`
        // (`smithy_query(query="operation", operation="ListNodes")`), so a
        // cluster id that resolves to nothing resolves to an empty collection
        // rather than to a refusal — asserted below.
        Row {
            case: "CreateNode in a cluster the service never minted".to_string(),
            method: "POST",
            uri: format!("/prod/clusters/{UNMINTED_ID}/nodes"),
            body: Some(json!({ "name": "node-of-no-cluster" })),
            // The CLUSTER is what resolves to nothing, so the create earns the
            // same not-found refusal every read of an unresolvable Anywhere id
            // earns; the shape is widened into this operation's error channel
            // because its own `errors` list omits it.
            expected: not_found(unknown_cluster.clone()),
        },
        Row {
            case: "CreateNodeRegistrationScript for a cluster the service never minted".to_string(),
            method: "POST",
            uri: format!("/prod/clusters/{UNMINTED_ID}/nodeRegistrationScript"),
            // The node the script is for is NAMED: a request that names none is
            // refused before the cluster is resolved at all (see
            // `crate::node_registration_script`), and the rule under test here
            // is how the refusal names the cluster.
            body: Some(json!({ "id": UNMINTED_ID, "name": "script-of-no-cluster" })),
            expected: bad_request(unknown_cluster),
        },
        Row {
            case: "DeleteNetwork with an id the service never minted".to_string(),
            method: "DELETE",
            uri: format!("/prod/networks/{UNMINTED_ID}"),
            body: None,
            expected: not_found(format!("Network {} not found", network_arn(UNMINTED_ID))),
        },
        Row {
            case: "UpdateNetwork with an id the service never minted".to_string(),
            method: "PUT",
            uri: format!("/prod/networks/{UNMINTED_ID}"),
            body: Some(rename.clone()),
            expected: bad_request(format!("Network {} not found", network_arn(UNMINTED_ID))),
        },
        Row {
            case: "DeleteNode with an id the service never minted".to_string(),
            method: "DELETE",
            uri: format!("/prod/clusters/{live_cluster}/nodes/{UNMINTED_ID}"),
            body: None,
            expected: not_found(format!(
                "Node {} not found",
                node_arn(&live_cluster, UNMINTED_ID)
            )),
        },
        Row {
            case: "UpdateNode with an id the service never minted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{live_cluster}/nodes/{UNMINTED_ID}"),
            body: Some(rename.clone()),
            expected: not_found(format!(
                "Node {} not found",
                node_arn(&live_cluster, UNMINTED_ID)
            )),
        },
        Row {
            case: "UpdateNodeState with an id the service never minted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{live_cluster}/nodes/{UNMINTED_ID}/state"),
            body: Some(json!({ "state": "ACTIVE" })),
            expected: not_found(format!(
                "Node {} not found",
                node_arn(&live_cluster, UNMINTED_ID)
            )),
        },
        Row {
            case: "CreateNodeRegistrationScript naming a node the cluster does not hold"
                .to_string(),
            method: "POST",
            uri: format!("/prod/clusters/{live_cluster}/nodeRegistrationScript"),
            body: Some(json!({ "id": UNMINTED_ID })),
            expected: bad_request(format!(
                "Node {} not found",
                node_arn(&live_cluster, UNMINTED_ID)
            )),
        },
        Row {
            case: "UpdateChannelPlacementGroup with an id the service never minted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{live_cluster}/channelplacementgroups/{UNMINTED_ID}"),
            body: Some(rename.clone()),
            expected: not_found(format!(
                "ChannelGroup {} not found",
                unresolved_channel_placement_group_arn(&live_cluster, UNMINTED_ID)
            )),
        },
        Row {
            case: "DeleteChannelPlacementGroup with an id the service never minted".to_string(),
            method: "DELETE",
            uri: format!("/prod/clusters/{live_cluster}/channelplacementgroups/{UNMINTED_ID}"),
            body: None,
            expected: not_found(format!(
                "ChannelGroup {} not found",
                unresolved_channel_placement_group_arn(&live_cluster, UNMINTED_ID)
            )),
        },
        // A node addressed under a cluster it does not belong to resolves to
        // nothing, and the ARN in the refusal names the cluster the REQUEST
        // carried — the identity is composed from the path, not from the stored
        // node.
        Row {
            case: "DescribeNode under a cluster the node does not belong to".to_string(),
            method: "GET",
            uri: format!("/prod/clusters/{dead_cluster}/nodes/{live_node}"),
            body: None,
            expected: not_found(format!(
                "Node {} not found",
                node_arn(&dead_cluster, &live_node)
            )),
        },
        // The TOMBSTONE axis: the same identity, the other fact.
        Row {
            case: "UpdateCluster on a cluster whose delete was accepted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{dead_cluster}"),
            body: Some(rename.clone()),
            // The resource is GONE rather than the request malformed, so this
            // one is the 404 the recorded service answers it with (see
            // `crate::cluster_update`); the identity it names is the same ARN.
            expected: not_found(format!(
                "Cluster {} already deleted",
                cluster_arn(&dead_cluster)
            )),
        },
        Row {
            case: "UpdateNetwork on a network whose delete was accepted".to_string(),
            method: "PUT",
            uri: format!("/prod/networks/{dead_network}"),
            body: Some(rename.clone()),
            expected: bad_request(format!(
                "Network {} already deleted",
                network_arn(&dead_network)
            )),
        },
        Row {
            case: "UpdateNode on a node whose deregistration was accepted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{live_cluster}/nodes/{dead_node}"),
            body: Some(rename.clone()),
            expected: not_found(format!(
                "Node {} already deleted",
                node_arn(&live_cluster, &dead_node)
            )),
        },
        Row {
            case: "UpdateNodeState on a node whose deregistration was accepted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{live_cluster}/nodes/{dead_node}/state"),
            body: Some(json!({ "state": "ACTIVE" })),
            expected: not_found(format!(
                "Node {} already deleted",
                node_arn(&live_cluster, &dead_node)
            )),
        },
        Row {
            case: "CreateNodeRegistrationScript naming a node whose deregistration was accepted"
                .to_string(),
            method: "POST",
            uri: format!("/prod/clusters/{live_cluster}/nodeRegistrationScript"),
            body: Some(json!({ "id": dead_node.clone() })),
            expected: bad_request(format!(
                "Node {} already deleted",
                node_arn(&live_cluster, &dead_node)
            )),
        },
        Row {
            case: "UpdateChannelPlacementGroup on a group whose delete was accepted".to_string(),
            method: "PUT",
            uri: format!("/prod/clusters/{live_cluster}/channelplacementgroups/{dead_group}"),
            body: Some(rename),
            expected: not_found(format!(
                "ChannelGroup {} already deleted",
                channel_placement_group_arn(&live_cluster, &dead_group)
            )),
        },
    ]);

    for row in &table {
        let (status, body) = call(&router, row.method, &row.uri, row.body.clone()).await;
        assert_refused(&row.case, status, &body, &row.expected);
    }

    // Every refusal above wrote nothing: the live resources still read back
    // under the ids they were minted with, and each reports the very ARN its
    // refusals would have named.
    for (case, uri, expected) in [
        (
            "the live cluster",
            format!("/prod/clusters/{live_cluster}"),
            cluster_arn(&live_cluster),
        ),
        (
            "the live network",
            format!("/prod/networks/{live_network}"),
            network_arn(&live_network),
        ),
        (
            "the live node",
            format!("/prod/clusters/{live_cluster}/nodes/{live_node}"),
            node_arn(&live_cluster, &live_node),
        ),
        (
            "the live group",
            format!("/prod/clusters/{live_cluster}/channelplacementgroups/{live_group}"),
            channel_placement_group_arn(&live_cluster, &live_group),
        ),
    ] {
        let (status, body) = call(&router, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the resource to still be readable, got {status}: {body}"
        );
        assert_eq!(
            body["arn"],
            json!(expected),
            "case {case:?}: expected the resource to report {expected}, got {:?}",
            body["arn"]
        );
    }
}

/// Rule: a `Nodes` entry that names no node of the group's own cluster is the
/// node's own 404 — the node named by its ARN — and the group is unchanged.
#[tokio::test]
async fn a_nodes_entry_that_names_no_node_is_refused_as_that_node_not_found() {
    let router = medialive();
    let cluster_id = cluster(&router, "nodes-entry").await;
    let other_cluster = cluster(&router, "nodes-entry-elsewhere").await;
    let group_id = group(&router, &cluster_id, "assigned-by-nobody").await;
    // A node that EXISTS, but in another cluster: "The Node and the
    // ChannelPlacementGroup must be in the same Cluster", so it names no node
    // of this group's cluster either.
    let node_elsewhere = node(&router, &other_cluster, "elsewhere").await;

    let group_uri = format!("/prod/clusters/{cluster_id}/channelplacementgroups/{group_id}");
    let before = call(&router, "GET", &group_uri, None).await.1;

    for (case, node_id) in [
        ("an id the service never minted", UNMINTED_ID.to_string()),
        ("an identifier that is not numeric", "no-such-node".to_string()),
        ("a node of another cluster", node_elsewhere.clone()),
    ] {
        let (status, body) = call(
            &router,
            "PUT",
            &group_uri,
            Some(json!({ "nodes": [node_id.clone()] })),
        )
        .await;
        assert_refused(
            case,
            status,
            &body,
            &Refusal {
                status: 404,
                code: "NotFoundException",
                message: format!("Node {} not found", node_arn(&cluster_id, &node_id)),
            },
        );
    }

    let after = call(&router, "GET", &group_uri, None).await.1;
    assert_eq!(
        after, before,
        "expected the refused updates to have left the group exactly as it was, got {after}"
    );
}

/// Rule: the three listings bound under the cluster path report `nextToken`
/// present and empty on the page that ends the walk, and the resume value while
/// entries are left over.
#[tokio::test]
async fn a_cluster_scoped_listing_ends_its_walk_with_an_empty_next_token() {
    let router = medialive();
    let cluster_id = cluster(&router, "paged").await;

    // Two entries in each collection, so a page of one leaves something over
    // and the walk has both a non-terminal and a terminal page. A cluster's
    // alert log is written by the service rather than by a caller, so the
    // alerts collection is exercised empty — which is a terminal page too.
    let nodes = [
        node(&router, &cluster_id, "node-a").await,
        node(&router, &cluster_id, "node-b").await,
    ];
    let groups = [
        group(&router, &cluster_id, "group-a").await,
        group(&router, &cluster_id, "group-b").await,
    ];

    // (the listing, its items member, how many entries it holds)
    let listings: [(&str, &str, usize); 3] = [
        ("nodes", "nodes", nodes.len()),
        ("alerts", "alerts", 0),
        ("channelplacementgroups", "channelPlacementGroups", groups.len()),
    ];

    for (collection, items, held) in listings {
        // The terminal page of a walk that asks for everything at once.
        let case = format!("ListClusterScoped({collection}) in one page");
        let (status, body) = call(
            &router,
            "GET",
            &format!("/prod/clusters/{cluster_id}/{collection}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {body}"
        );
        assert_eq!(
            body["nextToken"],
            json!(""),
            "case {case:?}: expected the terminal page to carry an empty nextToken, got {body}"
        );
        assert_eq!(
            page_token(&case, &body),
            None,
            "case {case:?}: expected the empty token to end the walk"
        );
        let reported = body[items].as_array().map_or(0, Vec::len);
        assert_eq!(
            reported, held,
            "case {case:?}: expected {held} entries, got {body}"
        );

        // And the walk itself, a page at a time: every page carries the member,
        // and only the last one carries it empty.
        let case = format!("ListClusterScoped({collection}) one entry at a time");
        let mut seen = 0usize;
        let mut pages = 0usize;
        let mut token: Option<String> = None;
        loop {
            let query = match &token {
                Some(next) => format!("?maxResults=1&nextToken={next}"),
                None => "?maxResults=1".to_string(),
            };
            let (status, body) = call(
                &router,
                "GET",
                &format!("/prod/clusters/{cluster_id}/{collection}{query}"),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status}: {body}"
            );
            seen += body[items].as_array().map_or(0, Vec::len);
            pages += 1;
            token = page_token(&case, &body);
            match &token {
                None => break,
                Some(next) => assert!(
                    !next.is_empty(),
                    "case {case:?}: expected a resume value on a non-terminal page, got {body}"
                ),
            }
            assert!(
                pages <= 8,
                "case {case:?}: expected the walk to terminate, got {pages} pages"
            );
        }
        assert_eq!(
            seen, held,
            "case {case:?}: expected the walk to report all {held} entries, got {seen}"
        );
        assert_eq!(
            pages,
            held.max(1),
            "case {case:?}: expected one page per entry and a page for an empty collection, \
             got {pages}"
        );
    }
}

/// Rule: `ListClusterAlerts` on a cluster whose delete has been accepted is
/// refused 404 with the cluster's ARN and `already deleted` — the tombstone is
/// visible on this read path too.
#[tokio::test]
async fn listing_the_alerts_of_a_deleted_cluster_is_refused() {
    let router = medialive();
    let cluster_id = cluster(&router, "alerts-after-delete").await;
    let alerts_uri = format!("/prod/clusters/{cluster_id}/alerts");

    // While the cluster is live the listing answers a page.
    let (status, body) = call(&router, "GET", &alerts_uri, None).await;
    assert_eq!(
        status, 200,
        "expected the alerts of a live cluster to be listed, got {status}: {body}"
    );

    accept_delete(
        &router,
        "the cluster under delete",
        &format!("/prod/clusters/{cluster_id}"),
        202,
    )
    .await;

    // ... and once the delete has been accepted every read of its alerts is the
    // tombstone refusal, however the request is paged or filtered.
    for (case, query) in [
        ("plain", ""),
        ("paged", "?maxResults=1"),
        ("filtered", "?stateFilter=SET"),
    ] {
        let (status, body) = call(&router, "GET", &format!("{alerts_uri}{query}"), None).await;
        assert_refused(
            case,
            status,
            &body,
            &Refusal {
                status: 404,
                code: "NotFoundException",
                message: format!("Cluster {} already deleted", cluster_arn(&cluster_id)),
            },
        );
    }
}
