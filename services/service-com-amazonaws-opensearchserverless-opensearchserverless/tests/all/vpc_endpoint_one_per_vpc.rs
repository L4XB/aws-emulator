// SPDX-License-Identifier: CC0-1.0

//! One OpenSearch Serverless-managed interface endpoint per VPC, end to end over the wire.
//!
//! Every case drives the real request path through [`crate::collection_lifecycle::call`] —
//! `MultiServiceRouter::dispatch` with `POST /`, `X-Amz-Target:
//! OpenSearchServerless.<Operation>` and an `awsJson1_0` body — so the boundary validator,
//! the protocol codec and the handler all take part, exactly as they do for an SDK client.
//!
//! The rule under test: an account reaches this service from one VPC through ONE managed
//! interface endpoint, so a `CreateVpcEndpoint` naming a VPC the account already holds an
//! endpoint in is refused as a conflict and mints nothing, while a VPC holding none still
//! accepts one. A retry of the create that minted the held endpoint — the same `clientToken`
//! on the same request — is not a second endpoint and is still answered with the first.
//!
//! The table spans what the rule generalises over: the requested name (free as well as
//! already taken elsewhere), the subnet count and both modelled `SubnetId` widths, security
//! groups present as well as absent, a fresh `clientToken` as well as none at all, and the
//! status the held endpoint stands in (the transient one the create leaves, the settled one
//! the clock reaches, and the one an accepted deletion leaves).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::collection_lifecycle::{at, call, emulator, text, CLIENT_ERROR};
use crate::vpc_endpoint::{await_active, create_endpoint, read_one};

/// The account every resource this emulator mints belongs to
/// (`engine::emulator_account_id`), which the refusal names.
const ACCOUNT: &str = "000000000000";

/// How AWS words a create that would put a second endpoint in a VPC that already holds one:
/// fixed text around the requested endpoint name, the caller's account id and the `vpcId`
/// the request carried.
fn vpc_taken_message(name: &str, vpc_id: &str) -> String {
    format!(
        "Failed to create a VpcEndpoint {name} for AccountId {ACCOUNT} :: There is already a \
         VpcEndpoint exist under VpcId {vpc_id}"
    )
}

/// The names `ListVpcEndpoints` reports for the account.
async fn listed_names(router: &MultiServiceRouter) -> Vec<String> {
    let (status, code, answer) = call(router, "ListVpcEndpoints", json!({})).await;
    assert_eq!(
        status, 200,
        "case the listing: expected 200 from ListVpcEndpoints, got {status} {code} with {answer}"
    );
    at(&answer, "vpcEndpointSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| text(summary, "name"))
        .collect()
}

/// One row: the create that is refused because the VPC it names is already taken.
struct Row {
    case: &'static str,
    /// The `VpcEndpointName` the refused create asks for.
    name: &'static str,
    /// Everything the refused create carries besides the name and the VPC.
    rest: Value,
}

// ---------------------------------------------------------------------------
// A second endpoint in a VPC that already holds one.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_second_endpoint_in_a_held_vpc_is_refused_and_nothing_is_stored() {
    let router = emulator();

    // The VPC the rows below all name, and the endpoint that holds it.
    let held_vpc = "vpc-1a2b3c4d";
    let held = create_endpoint(
        &router,
        "the held endpoint",
        json!({
            "name": "held-endpoint",
            "vpcId": held_vpc,
            "subnetIds": ["subnet-1a2b3c4d"],
            "clientToken": "the-held-endpoints-token",
        }),
    )
    .await;
    let held_id = text(&held, "id");

    let rows: Vec<Row> = vec![
        Row {
            case: "a free name, the same subnet, no clientToken",
            name: "second-endpoint",
            rest: json!({ "subnetIds": ["subnet-1a2b3c4d"] }),
        },
        Row {
            case: "a fresh clientToken, so the create is no replay",
            name: "third-endpoint",
            rest: json!({
                "subnetIds": ["subnet-1a2b3c4d"],
                "clientToken": "a-fresh-client-token",
            }),
        },
        Row {
            case: "three long-width subnets and a security group",
            name: "fourth-endpoint",
            rest: json!({
                "subnetIds": [
                    "subnet-0123456789abcdef0",
                    "subnet-abcdef01234567890",
                    "subnet-00000000000000001",
                ],
                "securityGroupIds": ["sg-0123456789abcdef0"],
            }),
        },
        Row {
            case: "the maximum of five security groups",
            name: "fifth-endpoint",
            rest: json!({
                "subnetIds": ["subnet-11111111", "subnet-22222222"],
                "securityGroupIds": ["sg-1", "sg-2", "sg-3", "sg-4", "sg+5"],
            }),
        },
    ];

    for row in &rows {
        let mut request = row.rest.clone();
        request["name"] = json!(row.name);
        request["vpcId"] = json!(held_vpc);
        let (status, code, answer) = call(&router, "CreateVpcEndpoint", request).await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, "ConflictException"),
            "case {}: expected {CLIENT_ERROR} ConflictException, got {status} {code} with {answer}",
            row.case
        );
        assert_eq!(
            text(&answer, "message"),
            vpc_taken_message(row.name, held_vpc),
            "case {}: expected the refusal AWS words for a VPC that already holds an endpoint, got {answer}",
            row.case
        );

        // Nothing was stored: the refused name is reported by no listing, so no reader ever
        // reports two endpoints in one VPC.
        let names = listed_names(&router).await;
        assert_eq!(
            names,
            vec!["held-endpoint".to_string()],
            "case {}: expected only the held endpoint to be listed, got {names:?}",
            row.case
        );
    }

    // The held endpoint is untouched by the refusals, and is still the one its VPC holds.
    let detail = read_one(&router, "after every refusal", &held_id).await;
    assert_eq!(
        (text(&detail, "name"), text(&detail, "vpcId")),
        ("held-endpoint".to_string(), held_vpc.to_string()),
        "case after every refusal: expected the held endpoint unchanged, got {detail}"
    );

    // A retry of the create that minted it is a replay, not a second endpoint: the same
    // token on the same request answers the endpoint it created.
    let replayed = create_endpoint(
        &router,
        "the retry of the held endpoint's create",
        json!({
            "name": "held-endpoint",
            "vpcId": held_vpc,
            "subnetIds": ["subnet-1a2b3c4d"],
            "clientToken": "the-held-endpoints-token",
        }),
    )
    .await;
    assert_eq!(
        text(&replayed, "id"),
        held_id,
        "case the retry of the held endpoint's create: expected the endpoint the first call created, got {replayed}"
    );

    // And a VPC that holds no endpoint still accepts one, so the refusal is about the VPC
    // and not about the account.
    let free = create_endpoint(
        &router,
        "another VPC",
        json!({
            "name": "second-endpoint",
            "vpcId": "vpc-9f8e7d6c",
            "subnetIds": ["subnet-1a2b3c4d"],
        }),
    )
    .await;
    assert_ne!(
        text(&free, "id"),
        held_id,
        "case another VPC: expected an endpoint of its own, got {free}"
    );
}

// ---------------------------------------------------------------------------
// The status the held endpoint stands in does not free its VPC.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_vpc_is_held_in_every_status_its_endpoint_stands_in() {
    // (case, whether the held endpoint is settled before the second create, whether its
    // deletion is accepted first) — the three statuses a stored endpoint stands in.
    let rows: Vec<(&str, bool, bool)> = vec![
        ("while the held endpoint is still PENDING", false, false),
        ("once the held endpoint is ACTIVE", true, false),
        ("while the held endpoint is DELETING", true, true),
    ];

    for (case, settle, delete) in rows {
        // One emulator per row, so a row is answered only out of what it stored itself.
        let router = emulator();
        let vpc_id = "vpc-0123456789abcdef0";
        let held = create_endpoint(
            &router,
            case,
            json!({
                "name": "status-held-endpoint",
                "vpcId": vpc_id,
                "subnetIds": ["subnet-0123456789abcdef0"],
            }),
        )
        .await;
        let id = text(&held, "id");
        if settle {
            await_active(&router, case, &id).await;
        }
        if delete {
            let (status, code, answer) =
                call(&router, "DeleteVpcEndpoint", json!({ "id": &id })).await;
            assert_eq!(
                status, 200,
                "case {case}: expected the delete accepted, got {status} {code} with {answer}"
            );
            assert_eq!(
                text(at(&answer, "deleteVpcEndpointDetail"), "status"),
                "DELETING",
                "case {case}: expected the accepted delete to report DELETING, got {answer}"
            );
        }

        let (status, code, answer) = call(
            &router,
            "CreateVpcEndpoint",
            json!({
                "name": "status-second-endpoint",
                "vpcId": vpc_id,
                "subnetIds": ["subnet-0123456789abcdef0"],
            }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, "ConflictException"),
            "case {case}: expected {CLIENT_ERROR} ConflictException, got {status} {code} with {answer}"
        );
        assert_eq!(
            text(&answer, "message"),
            vpc_taken_message("status-second-endpoint", vpc_id),
            "case {case}: expected the refusal AWS words for a held VPC, got {answer}"
        );
        let names = listed_names(&router).await;
        assert!(
            !names.contains(&"status-second-endpoint".to_string()),
            "case {case}: expected the refused name to be listed by nobody, got {names:?}"
        );
    }
}
