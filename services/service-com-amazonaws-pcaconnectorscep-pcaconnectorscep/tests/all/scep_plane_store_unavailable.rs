// SPDX-License-Identifier: CC0-1.0

//! Which CLASS the SCEP data plane reports a store it cannot reach in.
//!
//! The RULE these cases assert, over a table rather than the one request that was recorded:
//! a failure of THIS SERVICE'S OWN store, detected before anything the plane depends on is
//! called, is a fault on the server's side and is answered with the server-fault status this
//! service reports an unreachable store with everywhere else (HTTP 500) — never with the
//! upstream class, which states that a dependency was reached and did not answer, so it may
//! only be answered on a path that did reach one.
//!
//! Sources for the values written by hand here:
//!
//! * `smithy_query(query="shape",shape="InternalServerException",model_path="services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/smithy-model/com-amazonaws-pcaconnectorscep-pcaconnectorscep.json")`
//!   — `errorKind: server`, `httpError: 500`: the class and the status every modelled
//!   operation of this service answers that same condition with, and the status asserted
//!   below for the one wire of this service that is not a modelled operation.
//! * The addresses are not written out: each row is built by the very functions that PUBLISH
//!   a connector's `Endpoint` (`state::local_connector_endpoint`, `state::connector_endpoint`),
//!   so a row dials an address this service really hands out.
//!
//! Rows differ along what the rule generalises over: which of the two published addressings
//! is dialled (the reserved path on the emulator's own endpoint, and the published SCEP
//! host), the access path the address names (the public one, and a specific VPC endpoint),
//! the Region, the connector id, and which SCEP operation the request names (the one this
//! plane implements, ones it does not, and none at all) — the condition is decided before any
//! of that is read, so every row must be answered the same way. The whole table is driven
//! against two UNRELATED engine types, so the answer is keyed to "this service's store cannot
//! be reached" and not to one engine type.
//!
//! The upstream class itself stays where it belongs, and is pinned where the dependency is
//! really called: `connector_scep_endpoint` drives a connector whose private CA was taken
//! away through that service's own front door.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

/// The status and the sentence an unreachable store is answered with on this wire: the status
/// the modelled server-side shape renders as, and the one sentence this plane states it in.
const STORE_UNAVAILABLE: (u16, &str) =
    (500, "The Connector for SCEP connector store is unavailable.");

/// The media type a refusal on this wire carries: a refusal here is a sentence for whoever
/// reads the response, not a SCEP message.
const TEXT_MEDIA_TYPE: &str = "text/plain";

/// Two connector ids, so no row's answer can be keyed to one id. Either is the shape this
/// service mints a connector id in; the store is unreachable before any id is resolved.
const CONNECTOR_IDS: [&str; 2] = [
    "11111111-2222-3333-4444-555555555555",
    "aaaabbbb-cccc-dddd-eeee-ffff00001111",
];

/// An engine this service's store does not live in — the condition under test, which is
/// reachable no other way: the store is unreachable exactly when the service is mounted on an
/// engine that is not the emulator's in-memory one.
#[derive(Debug)]
struct ForeignEngine;

/// A second, unrelated engine type, so the table is driven against more than one shape of
/// foreign engine and the answer cannot be keyed to a single unit type. Its own state is the
/// name a row reports it under, so the engine carries something and nothing here is dead.
#[derive(Debug)]
struct ForeignEngineWithState {
    label: &'static str,
}

/// What one fetch answered: the HTTP status, the media type and the body as text.
#[derive(Debug)]
struct Fetched {
    status: u16,
    content_type: String,
    body: String,
}

/// This service mounted on `engine`, behind the same router the assembled emulator mounts it
/// on.
fn mounted_on<Eng: Send + Sync + 'static>(engine: Eng) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; a SCEP
    // device presents no AWS credential at all.
    router.set_request_authentication(false);
    router.register_service(scep::EmulatedService::new(Arc::new(engine)));
    router
}

/// One UNSIGNED fetch of a published URL, as a SCEP-enabled device sends it: the URL is
/// dialled exactly as it was published, with the `Host` its own authority names and no AWS
/// credential.
async fn fetch(router: &MultiServiceRouter, url: &str) -> Fetched {
    let authority = url
        .split_once("://")
        .map(|(_scheme, rest)| rest.split(['/', '?']).next().unwrap_or(rest))
        .expect("a published URL carries a scheme");
    let request = http::Request::builder()
        .method("GET")
        .uri(url)
        .header("host", authority)
        .body(bytes::Bytes::new())
        .expect("build request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    Fetched {
        status,
        content_type,
        body,
    }
}

/// One row: what it is, and the URL it dials — each built by the function that publishes that
/// addressing, with a SCEP query string appended where the row names an operation.
fn plane_requests() -> Vec<(&'static str, String)> {
    let [first, second] = CONNECTOR_IDS;
    let vpc_endpoint_id = "vpce-0123abcd456789abc";
    let local = |region, connector_id, vpc_endpoint_id| {
        scep::state::local_connector_endpoint("127.0.0.1:9297", region, connector_id, vpc_endpoint_id)
    };
    vec![
        (
            "the emulator's own endpoint, public access path, GetCACert",
            format!("{}?operation=GetCACert", local("us-east-1", first, None)),
        ),
        (
            "the emulator's own endpoint, another connector and Region, GetCACert",
            format!("{}?operation=GetCACert", local("eu-west-1", second, None)),
        ),
        (
            "the emulator's own endpoint, qualified by a VPC endpoint, GetCACert",
            format!(
                "{}?operation=GetCACert",
                local("ap-southeast-2", first, Some(vpc_endpoint_id))
            ),
        ),
        (
            "the emulator's own endpoint, no operation parameter at all",
            local("us-west-2", first, None),
        ),
        (
            "the emulator's own endpoint, an operation this plane does not implement",
            format!("{}?operation=GetCACaps", local("eu-central-1", second, None)),
        ),
        (
            "the emulator's own endpoint, an enrolment this plane never performs",
            format!("{}?operation=PKIOperation", local("sa-east-1", first, None)),
        ),
        (
            "the published SCEP host, public access path, GetCACert",
            format!(
                "{}?operation=GetCACert",
                scep::state::connector_endpoint("us-east-2", second, None)
            ),
        ),
        (
            "the published PrivateLink SCEP host, GetCACert",
            format!(
                "{}?operation=GetCACert",
                scep::state::connector_endpoint("eu-west-3", first, Some(vpc_endpoint_id))
            ),
        ),
        (
            "the published SCEP host, an operation this plane does not implement",
            format!(
                "{}?operation=GetCACaps",
                scep::state::connector_endpoint("ca-central-1", second, None)
            ),
        ),
    ]
}

/// Every request to a published SCEP address is answered with the server-fault status when
/// this service's own store cannot be reached — whatever addressing, access path, Region,
/// connector or SCEP operation it names, and whatever engine the service was mounted on.
#[tokio::test]
async fn the_scep_plane_reports_an_unreachable_store_as_a_server_fault() {
    let with_state = ForeignEngineWithState {
        label: "an engine holding state of its own",
    };
    let engines: Vec<(&str, MultiServiceRouter)> = vec![
        ("a unit engine", mounted_on(ForeignEngine)),
        (with_state.label, mounted_on(with_state)),
    ];

    for (engine_case, router) in &engines {
        for (row, url) in plane_requests() {
            let case = format!("{engine_case}: {row} ({url})");
            let answered = fetch(router, &url).await;
            assert_eq!(
                answered.status, STORE_UNAVAILABLE.0,
                "case {case:?}: expected the server-fault status {}, got {} with {:?}",
                STORE_UNAVAILABLE.0, answered.status, answered.body
            );
            assert_eq!(
                answered.body.trim_end(),
                STORE_UNAVAILABLE.1,
                "case {case:?}: expected {:?}, got {:?}",
                STORE_UNAVAILABLE.1,
                answered.body
            );
            assert!(
                answered.content_type.starts_with(TEXT_MEDIA_TYPE),
                "case {case:?}: expected a {TEXT_MEDIA_TYPE} refusal, got {:?} with {:?}",
                answered.content_type,
                answered.body
            );
        }
    }
}

/// The upstream class is never the answer to that condition: no request above is answered
/// with a status of the gateway class, which would send whoever reads it to Amazon Web
/// Services Private CA for a fault this service's own store caused and that never reached it.
#[tokio::test]
async fn an_unreachable_store_is_never_reported_as_an_upstream_fault() {
    let router = mounted_on(ForeignEngine);
    for (row, url) in plane_requests() {
        let case = format!("{row} ({url})");
        let answered = fetch(&router, &url).await;
        assert!(
            !(502..=504).contains(&answered.status),
            "case {case:?}: an unreachable store is this service's own fault and must not be \
             reported in the gateway class, got {} with {:?}",
            answered.status,
            answered.body
        );
    }
}

/// The server fault is keyed to the CONDITION, not to the request: the very same requests,
/// against a service whose store IS reachable, are never answered with it.
///
/// What each is answered with instead belongs to the suites of the two addressings
/// (`connector_scep_endpoint`, `connector_endpoint_host_routing`): these addresses name no
/// connector of a fresh store, so they are not found there.
#[tokio::test]
async fn a_reachable_store_is_never_reported_as_a_server_fault() {
    let (router, _engine) = crate::harness::new_router();
    for (row, url) in plane_requests() {
        let case = format!("{row} ({url})");
        let answered = fetch(&router, &url).await;
        assert_ne!(
            answered.status, STORE_UNAVAILABLE.0,
            "case {case:?}: a reachable store must not be reported as a server fault, got {} \
             with {:?}",
            answered.status, answered.body
        );
        assert!(
            !answered.body.contains(STORE_UNAVAILABLE.1),
            "case {case:?}: a reachable store must not be reported as unavailable, got {} with \
             {:?}",
            answered.status,
            answered.body
        );
    }
}
