// SPDX-License-Identifier: CC0-1.0

//! Which requests of the SHARED AWS Query wire form this endpoint serves.
//!
//! RULE: a request whose routing signals name no service — no SigV4 credential scope, no
//! `X-Amz-Target`, and a loopback ADDRESS in the `Host` header, which names nothing — is claimed
//! by the wire form alone, and that form is shared by every AWS Query API. Such a request states
//! the API it is for in its own parameters: the `Version` every request of this API carries, and,
//! for an action more than one emulated query API publishes with no version stated, the shared
//! catalog of those names. This endpoint serves the requests that state THIS API and leaves the
//! others to the API they state.
//!
//! Why it matters: this API publishes four action names Amazon EC2 publishes too
//! (`CopySnapshot`, `CreateSnapshot`, `DeleteSnapshot`, `DescribeSnapshots`), so for an
//! unattributed request naming one of them the `Action` alone does not say whose request it is.
//! With both services claiming it and both naming an operation for it, the router serves neither
//! and answers an ambiguity no client of either API can parse; with this reading, exactly one of
//! them keeps it.
//!
//! The rows span what the rule generalises over: which version is stated (this API's, the peer's,
//! none at all), whether the action is one both APIs publish or only this one, and whether the
//! request names this endpoint by its credential scope — in which case it is this endpoint's
//! however it spells its action.
//!
//! Request authentication is OFF here, as in every suite of this crate: what is read is WHICH
//! service serves a request, and a request this endpoint keeps is answered its action's own
//! response.

use std::sync::Arc;

use service_com_amazonaws_elasticache_amazonelasticachev9::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{API_VERSION, REGION};

/// Amazon EC2's query API version — the peer that publishes the four snapshot action names this
/// API publishes too.
const PEER_API_VERSION: &str = "2016-11-15";

/// The address a client pointed at this emulator dials, which names no service at all.
const EMULATOR_ADDRESS: &str = "127.0.0.1:9297";

/// This emulator with this service mounted on its own engine, as the suites of this crate drive
/// it.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// One form `POST "/"` of `parameters`, addressed to `host`, with the credential scope `scope`
/// when a row carries one — the shape a request of this wire form arrives in.
async fn posted(
    router: &MultiServiceRouter,
    host: &str,
    scope: Option<&str>,
    parameters: &[(&str, &str)],
) -> (u16, String) {
    let body = parameters
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<String>>()
        .join("&");
    let mut builder = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded");
    if let Some(scope) = scope {
        builder = builder.header("authorization", scope);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// This endpoint serves the requests of the shared wire form that state THIS API, and leaves the
/// rest to the API they state.
#[tokio::test]
async fn the_shared_wire_form_is_served_for_the_requests_that_state_this_api() {
    let router = emulator();
    let scope = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/elasticache/aws4_request, \
         SignedHeaders=host, Signature=deadbeef"
    );

    /// One row: the request, and whether this endpoint serves it.
    struct Row<'r> {
        case: &'static str,
        host: &'r str,
        scope: Option<&'r str>,
        parameters: Vec<(&'r str, &'r str)>,
        /// The response element this endpoint answers the row's action with.
        envelope: &'static str,
        served: bool,
    }
    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "an action both APIs publish, under THIS API's own version",
            host: EMULATOR_ADDRESS,
            scope: None,
            parameters: vec![("Action", "DescribeSnapshots"), ("Version", API_VERSION)],
            envelope: "DescribeSnapshotsResponse",
            served: true,
        },
        Row {
            case: "an action only THIS API publishes, with no version at all",
            host: EMULATOR_ADDRESS,
            scope: None,
            parameters: vec![("Action", "DescribeCacheClusters")],
            envelope: "DescribeCacheClustersResponse",
            served: true,
        },
        Row {
            case: "an action only THIS API publishes, under its own version",
            host: EMULATOR_ADDRESS,
            scope: None,
            parameters: vec![("Action", "DescribeCacheClusters"), ("Version", API_VERSION)],
            envelope: "DescribeCacheClustersResponse",
            served: true,
        },
        Row {
            case: "an action both APIs publish, under the PEER's version",
            host: EMULATOR_ADDRESS,
            scope: None,
            parameters: vec![("Action", "DescribeSnapshots"), ("Version", PEER_API_VERSION)],
            envelope: "DescribeSnapshotsResponse",
            served: false,
        },
        Row {
            case: "an action both APIs publish, with NO version, which the shared catalog reads \
                   as the peer's",
            host: EMULATOR_ADDRESS,
            scope: None,
            parameters: vec![("Action", "DescribeSnapshots")],
            envelope: "DescribeSnapshotsResponse",
            served: false,
        },
        Row {
            case: "an action only THIS API publishes, under the peer's version, which states \
                   another API",
            host: EMULATOR_ADDRESS,
            scope: None,
            parameters: vec![
                ("Action", "DescribeCacheClusters"),
                ("Version", PEER_API_VERSION),
            ],
            envelope: "DescribeCacheClustersResponse",
            served: false,
        },
        Row {
            case: "a request NAMING this endpoint in its credential scope, whatever version it \
                   states",
            host: EMULATOR_ADDRESS,
            scope: Some(&scope),
            parameters: vec![("Action", "DescribeSnapshots"), ("Version", PEER_API_VERSION)],
            envelope: "DescribeSnapshotsResponse",
            served: true,
        },
        Row {
            case: "a request reaching THIS endpoint's own host, whatever version it states",
            host: "elasticache.us-east-1.amazonaws.com",
            scope: None,
            parameters: vec![("Action", "DescribeSnapshots"), ("Version", PEER_API_VERSION)],
            envelope: "DescribeSnapshotsResponse",
            served: true,
        },
    ];

    for row in &rows {
        let case = row.case;
        let (status, body) = posted(&router, row.host, row.scope, &row.parameters).await;
        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected this endpoint to serve it with HTTP 200, got {status} \
                 with {body}"
            );
            assert!(
                body.contains(&format!("<{}", row.envelope)),
                "case {case:?}: expected the <{}> envelope, got {body}",
                row.envelope
            );
        } else {
            assert_ne!(
                status, 200,
                "case {case:?}: the request states another API, so this endpoint must not serve \
                 it, got {body}"
            );
            assert!(
                !body.contains(&format!("<{}", row.envelope)),
                "case {case:?}: this endpoint must answer no result of its own for a request of \
                 another API, got {body}"
            );
            assert!(
                body.contains("<Code>InvalidAction</Code>"),
                "case {case:?}: with no peer mounted beside it, nothing routes the request, so \
                 this endpoint answers the unroutable request rather than a result of its own \
                 — on the assembled emulator the API it states serves it (pinned in \
                 core/router/tests/all/ec2_unattributed_query_request.rs), got {body}"
            );
        }
    }
}
