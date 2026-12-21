// SPDX-License-Identifier: CC0-1.0

//! The ONE page bound every paginated listing of this service answers under.
//!
//! `state::page_bound` is the crate's statement of that bound — "`MaxResults`, or this
//! listing's own documented default" — and all four listings take their page with it:
//! `ListStreams`, `ListSignalingChannels`, `ListEdgeAgentConfigurations` and the
//! mapped-resource listing `DescribeMappedResourceConfiguration`, whose modeled page
//! length caps it at one item on top.
//!
//! This suite drives each of those listings over the same table of bounds, so a listing
//! answering from a second copy of the bound would disagree with the others here.
//!
//! Its router, call and record-creation helpers are its own, as every suite of this test
//! target keeps its own: the nearest variants are `pub`-less locals of
//! `tests/all/media_storage_mapping_seam.rs`, and widening their visibility would edit an
//! existing suite, which this change deliberately does not do.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

/// The emulator endpoint every case addresses.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// The `Content-Type` `restJson1` answers with, success or failure.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The terminal `Status`/`ChannelStatus` a record reaches, from
/// `smithy_query(query="shape", shape="Status")` / `ChannelStatus`.
const ACTIVE: &str = "ACTIVE";

/// How often [`poll_until_active`] looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long [`poll_until_active`] keeps looking before it gives up. Generous on purpose:
/// it is not a span under test, only a bound a hung store trips.
const ACTIVATION_DEADLINE: Duration = Duration::from_secs(60);

/// The device the edge-agent listing is addressed by, as `HubDeviceArn`'s modeled pattern
/// spells an IoT thing.
const HUB_DEVICE_ARN: &str = "arn:aws:iot:us-east-1:000000000000:thing/page-bound-hub";

/// A router carrying only this service, over a store of its own, so the records one
/// section creates are the whole of what the listing under test reports.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(engine));
    router
}

/// One answer from the router: HTTP status and the parsed JSON body.
struct Answer {
    status: u16,
    body: serde_json::Value,
}

/// POST one restJson1 call to `path`.
async fn call(router: &MultiServiceRouter, path: &str, body: serde_json::Value) -> Answer {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", JSON_CONTENT_TYPE)
        // The SigV4 credential scope is what routes the request to this service and names
        // its region; the signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    Answer { status, body }
}

/// Create a stream that retains data (which an edge-configuration submission requires).
async fn create_stream(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/createStream",
        serde_json::json!({ "StreamName": name, "DataRetentionInHours": 24 }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: CreateStream failed with {:?}",
        answer.body
    );
    answer
        .body
        .get("StreamARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateStream returned no StreamARN"))
        .to_string()
}

/// Create a signaling channel named `name` and return its `ChannelARN`.
async fn create_channel(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "/createSignalingChannel",
        serde_json::json!({ "ChannelName": name }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: CreateSignalingChannel failed with {:?}",
        answer.body
    );
    answer
        .body
        .get("ChannelARN")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("case {name:?}: CreateSignalingChannel returned no ChannelARN"))
        .to_string()
}

/// Look at `path` until the record `request` names reports [`ACTIVE`] under `envelope`.
///
/// The CONDITION is what a case waits on, not a stretch of the clock, so a loaded host
/// only takes longer rather than failing; the deadline is a hung-store bound, not a timing
/// assertion.
async fn poll_until_active(
    router: &MultiServiceRouter,
    path: &str,
    envelope: &str,
    status_member: &str,
    request: serde_json::Value,
) {
    let deadline = std::time::Instant::now() + ACTIVATION_DEADLINE;
    loop {
        let answer = call(router, path, request.clone()).await;
        let status = answer
            .body
            .get(envelope)
            .and_then(|info| info.get(status_member))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == ACTIVE {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {request:?}: never reached {ACTIVE}: last status {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One paginated listing, as a case drives it.
struct Listing {
    /// How the case names this listing.
    case: &'static str,
    /// The operation's HTTP path.
    path: &'static str,
    /// The output member carrying the page.
    items: &'static str,
    /// Every other member the request has to carry (the hub device, the stream).
    required: serde_json::Value,
    /// How many records the store holds for this listing.
    stored: usize,
    /// The default documented on THIS listing's own `MaxResults` member.
    documented_default: usize,
    /// The most items one page may carry whatever `MaxResults` names, where the listing's
    /// modeled page length caps it.
    modeled_cap: usize,
    /// The bounds a request names, `None` for a request that names none. Each is inside
    /// this member's modeled `@range`, so every row reaches the handler.
    bounds: &'static [Option<i64>],
}

/// Drive `listing` over its table of bounds: each page carries as many items as the bound
/// allows and the store holds, and a resume token is issued exactly while records are
/// left over.
async fn assert_page_bound(router: &MultiServiceRouter, listing: &Listing) {
    for bound in listing.bounds {
        let mut request = listing.required.clone();
        if let (Some(object), Some(bound)) = (request.as_object_mut(), *bound) {
            object.insert("MaxResults".to_string(), serde_json::json!(bound));
        }
        let answer = call(router, listing.path, request.clone()).await;
        let case = listing.case;
        assert_eq!(
            answer.status, 200,
            "case {case:?} with MaxResults {bound:?}: expected HTTP 200, got {} {:?}",
            answer.status, answer.body
        );

        let page = answer
            .body
            .get(listing.items)
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?} with MaxResults {bound:?}: expected a {} list, got {:?}",
                    listing.items, answer.body
                )
            })
            .len();
        let named = bound.map_or(listing.documented_default, |bound| {
            usize::try_from(bound).expect("a named bound is positive")
        });
        let expected = named.min(listing.modeled_cap).min(listing.stored);
        assert_eq!(
            page, expected,
            "case {case:?} with MaxResults {bound:?}: expected a page of {expected} items, \
             got {page} ({:?})",
            answer.body
        );

        // The token states only whether a record is left over, so the bound and the stored
        // set together decide whether there is one at all.
        let token = answer
            .body
            .get("NextToken")
            .and_then(serde_json::Value::as_str);
        assert_eq!(
            token.is_some(),
            page < listing.stored,
            "case {case:?} with MaxResults {bound:?}: with {page} of {} records reported, \
             expected a resume token present: {}, got {token:?}",
            listing.stored,
            page < listing.stored
        );
    }
}

/// RULE: one page of a paginated listing carries as many items as the request's
/// `MaxResults` names, or as the default documented on that listing's own `MaxResults`
/// member when the request names none, and never more than the listing's modeled page
/// length allows — the same bound for every listing of this service, so none of them
/// reports a page another one would not.
///
/// The rows differ along which listing is driven (the stream, signaling-channel,
/// edge-agent-configuration and mapped-resource listings, whose documented defaults are
/// 10,000, 500, 5 and one), and, per listing, along the bound the request names: absent,
/// the modeled minimum, an intermediate one, and one at or past the stored set.
#[tokio::test]
async fn every_listing_bounds_its_page_by_max_results_or_its_own_documented_default() {
    // The bound a request names, for a listing holding three records: absent (the
    // documented default, which exceeds the stored set), the modeled minimum, an
    // intermediate one, and exactly the stored set.
    const BOUNDS_OF_THREE: &[Option<i64>] = &[None, Some(1), Some(2), Some(3)];

    // The stream listing.
    let router = harness();
    let stream_names = ["page-bound-a", "page-bound-b", "page-bound-c"];
    for name in stream_names {
        create_stream(&router, name).await;
    }
    assert_page_bound(
        &router,
        &Listing {
            case: "the stream listing",
            path: "/listStreams",
            items: "StreamInfoList",
            required: serde_json::json!({}),
            stored: stream_names.len(),
            // "The maximum number of streams to return in the response. The default is
            // 10,000" (`ListStreamsInput$MaxResults` docs).
            documented_default: 10_000,
            modeled_cap: usize::MAX,
            bounds: BOUNDS_OF_THREE,
        },
    )
    .await;

    // The signaling-channel listing.
    let router = harness();
    let channel_names = ["page-bound-one", "page-bound-two", "page-bound-three"];
    for name in channel_names {
        create_channel(&router, name).await;
    }
    assert_page_bound(
        &router,
        &Listing {
            case: "the signaling channel listing",
            path: "/listSignalingChannels",
            items: "ChannelInfoList",
            required: serde_json::json!({}),
            stored: channel_names.len(),
            // "The maximum number of channels to return in the response. The default is
            // 500" (`ListSignalingChannelsInput$MaxResults` docs).
            documented_default: 500,
            modeled_cap: usize::MAX,
            bounds: BOUNDS_OF_THREE,
        },
    )
    .await;

    // The edge-agent-configuration listing: three streams of one hub device, each
    // carrying a stored configuration.
    let router = harness();
    let edge_names = ["page-bound-edge-a", "page-bound-edge-b", "page-bound-edge-c"];
    for name in edge_names {
        create_stream(&router, name).await;
    }
    for name in edge_names {
        poll_until_active(
            &router,
            "/describeStream",
            "StreamInfo",
            "Status",
            serde_json::json!({ "StreamName": name }),
        )
        .await;
        let answer = call(
            &router,
            "/startEdgeConfigurationUpdate",
            serde_json::json!({
                "StreamName": name,
                "EdgeConfig": {
                    "HubDeviceArn": HUB_DEVICE_ARN,
                    "RecorderConfig": {
                        "MediaSourceConfig": {
                            "MediaUriSecretArn":
                                "arn:aws:secretsmanager:us-east-1:000000000000:secret:page-bound",
                            "MediaUriType": "RTSP_URI"
                        }
                    }
                }
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {name:?}: StartEdgeConfigurationUpdate failed with {:?}",
            answer.body
        );
    }
    assert_page_bound(
        &router,
        &Listing {
            case: "the edge agent configuration listing",
            path: "/listEdgeAgentConfigurations",
            items: "EdgeConfigs",
            required: serde_json::json!({ "HubDeviceArn": HUB_DEVICE_ARN }),
            stored: edge_names.len(),
            // "The maximum number of edge configurations to return in the response. The
            // default is 5" (`ListEdgeAgentConfigurationsInput$MaxResults` docs).
            documented_default: 5,
            modeled_cap: usize::MAX,
            bounds: BOUNDS_OF_THREE,
        },
    )
    .await;

    // The mapped-resource listing: one channel recording into one stream.
    let router = harness();
    let stream_arn = create_stream(&router, "page-bound-mapped").await;
    let channel_arn = create_channel(&router, "page-bound-mapped-channel").await;
    poll_until_active(
        &router,
        "/describeStream",
        "StreamInfo",
        "Status",
        serde_json::json!({ "StreamName": "page-bound-mapped" }),
    )
    .await;
    poll_until_active(
        &router,
        "/describeSignalingChannel",
        "ChannelInfo",
        "ChannelStatus",
        serde_json::json!({ "ChannelName": "page-bound-mapped-channel" }),
    )
    .await;
    let answer = call(
        &router,
        "/updateMediaStorageConfiguration",
        serde_json::json!({
            "ChannelARN": channel_arn,
            "MediaStorageConfiguration": { "Status": "ENABLED", "StreamARN": stream_arn },
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"map the channel onto the stream\": expected HTTP 200, got {} {:?}",
        answer.status, answer.body
    );
    assert_page_bound(
        &router,
        &Listing {
            case: "the mapped resource listing",
            path: "/describeMappedResourceConfiguration",
            items: "MappedResourceConfigurationList",
            required: serde_json::json!({ "StreamARN": stream_arn }),
            stored: 1,
            // `MappedResourceConfigurationListLimit` is modeled `@range(min: 1, max: 1)`,
            // so the one value the member may carry is also the bound a request omitting
            // it is answered under.
            documented_default: 1,
            // `MappedResourceConfigurationList` is modeled `@length(min: 0, max: 1)`.
            modeled_cap: 1,
            // The only bounds this member's modeled range admits.
            bounds: &[None, Some(1)],
        },
    )
    .await;
}
