// SPDX-License-Identifier: CC0-1.0

//! WHICH API a request that a front door RELAYED to a stage is for: the host it STATES.
//!
//! RULE: **a REST API stage is located by the host of the request, so a request whose own
//! `Host` names neither that api's default `execute-api` endpoint nor a custom domain name
//! whose statements name that api matches no API at all, and the endpoint answers it `403`
//! with `{"message":"Forbidden"}`.**
//!
//! An api is published at "the default `https://{api_id}.execute-api.{region}.amazonaws.com`
//! endpoint" (`smithy_query(query="shape",shape="RestApi")`, `disableExecuteApiEndpoint`) and
//! at each custom domain name a caller maps to it ("the custom domain name as an API host
//! name", `DomainName$domainName`), whose own base path mappings and routing rules say which
//! api and stage a path reaches. A client on the wire states the host it dialled, so the two
//! readings of one request agree; they come apart only where a FRONT DOOR relays the request
//! — it addresses the origin it dialled in its own request target and may pass its own
//! client's `Host` along with it, which is what an origin request policy that forwards the
//! viewer's `Host` to a CloudFront origin does. The stage reads the host it was sent, so such
//! a request reaches no api of the account however the relay addressed it.
//!
//! An ADDRESS of this emulator's own front door is not such a host: nothing on the machine
//! this emulator runs on resolves an `execute-api` endpoint, so a client reaches the stage at
//! an address and names the api in the path, and stating that address states nothing against
//! the api it reached.
//!
//! The rows differ along what the rule generalises over: WHAT the stated host names — the
//! api's own endpoint (as the request was delivered, and in another case), a custom domain
//! name of the account mapped to this api (by its name and by the address it published), an
//! address of this emulator's front door, another api's own endpoint, a custom domain name
//! mapped to another api, an address this emulator published for another service's resource,
//! and a name whose own label names a service — and nothing else about the request changes
//! between them.

use bytes::Bytes;
use serde_json::Value;

use crate::custom_domain_arrival::{deployed_api, fronted_by, RESOURCE, STAGE, STAGE_BODY};
use crate::rest_api_lifecycle::Gateway;

/// The Region the endpoint hosts below are spelled in; any Region is served.
const REGION: &str = "us-east-1";

/// The status and the body API Gateway answers a request that matches no API with: the
/// `ACCESS_DENIED` gateway response's own default rendering, which every request this endpoint
/// serves nothing for earns.
const FORBIDDEN_STATUS: u16 = 403;
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The `execute-api` endpoint host of an api, which is the address its deployed stage is
/// published at.
fn api_host(api: &str) -> String {
    format!("{api}.execute-api.{REGION}.amazonaws.com")
}

/// One row: what the relayed request STATES as its host, and whether the stage serves it.
struct Row {
    case: &'static str,
    /// The host the relayed request carries, built from the setup below.
    stated: String,
    /// Whether the stage answers with its integration's body, as against the refusal.
    served: bool,
}

/// One request DELIVERED to `api`'s own endpoint — an absolute-form target naming it, as a
/// front door relaying a request to the origin it dialled writes — while STATING `stated` as
/// the host its own client addressed.
async fn relayed(gateway: &Gateway, api: &str, stated: &str) -> (u16, String) {
    let request = ::http::Request::builder()
        .method("GET")
        .uri(format!(
            "https://{}/{STAGE}/{RESOURCE}",
            api_host(api)
        ))
        .header("host", stated)
        .body(Bytes::new())
        .expect("the relayed request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).into_owned();
    (status, body)
}

/// The `message` member of a gateway response body, or the body itself when it carries none.
fn message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|document| {
            document
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.to_string())
}

/// RULE: the stage serves a relayed request exactly where the host it states names the api the
/// request reached, and answers every other one the `403` `{"message":"Forbidden"}` of a
/// request that matches no API.
#[tokio::test]
async fn a_relayed_request_reaches_the_api_only_under_a_host_that_names_it() {
    let gateway = Gateway::new();
    let api = deployed_api(&gateway, "stated-host-target", false).await;
    let other = deployed_api(&gateway, "stated-host-other", false).await;
    // A custom domain name in front of each api: one mapped to the api the request reaches,
    // one mapped to the other.
    let mapped_name = "front.stated-host.example.com";
    let mapped_address = fronted_by(&gateway, mapped_name, &api, &["(none)"]).await;
    let elsewhere_name = "other.stated-host.example.com";
    fronted_by(&gateway, elsewhere_name, &other, &["(none)"]).await;
    // An address this emulator PUBLISHED for another service's resource — what a distribution
    // of this emulator reports as its own domain name, and so what a behaviour forwarding the
    // viewer's `Host` sends an origin.
    let published_edge = "127.0.0.1:41887";
    ::service_common::published_data_planes::PublishedPlanes::of(gateway.engine())
        .expect("the engine vends the published-address records")
        .publish(published_edge, "cloudfront");

    let rows = vec![
        Row {
            case: "the api's own endpoint, which is where the request was delivered",
            stated: api_host(&api),
            served: true,
        },
        Row {
            case: "the api's own endpoint in another case, as a DNS name compares",
            stated: api_host(&api).to_ascii_uppercase(),
            served: true,
        },
        Row {
            case: "a custom domain name of the account mapped to this api",
            stated: mapped_name.to_string(),
            served: true,
        },
        Row {
            case: "the address that custom domain name published",
            stated: mapped_address.clone(),
            served: true,
        },
        Row {
            case: "an address of this emulator's own front door",
            stated: "127.0.0.1:9297".to_string(),
            served: true,
        },
        Row {
            case: "another api's own endpoint",
            stated: api_host(&other),
            served: false,
        },
        Row {
            case: "a custom domain name of the account mapped to another api",
            stated: elsewhere_name.to_string(),
            served: false,
        },
        Row {
            case: "an address this emulator published for another service's resource",
            stated: published_edge.to_string(),
            served: false,
        },
        Row {
            case: "a name whose own label names a service",
            stated: "d111111abcdef8.cloudfront.net".to_string(),
            served: false,
        },
    ];

    for row in &rows {
        let (status, body) = relayed(&gateway, &api, &row.stated).await;
        if row.served {
            assert_eq!(
                status,
                200,
                "case {:?}: expected the stage to serve a request stating {:?}, got {status} \
                 with {body:?}",
                row.case,
                row.stated
            );
            assert_eq!(
                body.trim(),
                STAGE_BODY,
                "case {:?}: expected the integration's body, got {body:?}",
                row.case
            );
        } else {
            assert_eq!(
                status,
                FORBIDDEN_STATUS,
                "case {:?}: expected a request stating {:?} to match no API, got {status} with \
                 {body:?}",
                row.case,
                row.stated
            );
            let reported = message(&body);
            assert_eq!(
                reported,
                FORBIDDEN_MESSAGE,
                "case {:?}: expected the {FORBIDDEN_MESSAGE:?} body of a request that matches \
                 no API, got {body:?}",
                row.case
            );
        }
    }
}
