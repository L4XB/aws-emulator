// SPDX-License-Identifier: CC0-1.0

//! WHETHER an accepted voice message's events reach the log group a destination names when the
//! destination's own ARN names no Region, so the Region the publication addresses its client in
//! comes from the send itself.
//!
//! RULE: the Region a publication's client is built from reaches the AUTHORITY of that client's
//! endpoint URL, so whichever value it comes from — the destination ARN's Region field or the
//! Region the send was signed for — is read as a `[a-z0-9-]` Region LABEL first; a value
//! outside that grammar names no Region any endpoint has, so the publication is addressed in
//! the service's own default Region instead of at a host assembled out of the request's text,
//! where nothing could take the records.
//!
//! Only a cross-service suite can pin this: the configuration set, its event destination and
//! the send are Amazon Pinpoint SMS and Voice's, while whether a log event EXISTS at all is
//! CloudWatch Logs' — over ONE engine, exactly as `core/router/src/lib.rs` mounts them. Every
//! assertion reads the records back out of CloudWatch Logs with `FilterLogEvents`, so a
//! publication addressed at a host nothing serves is an empty group rather than a passing test.
//!
//! The rows span what the rule generalises over: the FORM of the Region the send is signed for
//! — a well-formed label, the service's own default, each character class an authority is
//! delimited by (`:`, `/`, `@`), a character the label grammar does not admit (a space, a dot,
//! upper case) and a value past the published length bound — and whether the destination's ARN
//! names a Region of its own at all.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::DEFAULT_REGION;

/// How long a reader waits for the records a send published, and how often it looks again.
/// Generous: the suite waits for the CONDITION, never for a fixed time, so a loaded machine
/// cannot turn a publication into a timing assertion.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);
/// See [`DELIVERY_DEADLINE`].
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The log group every destination of this suite is pointed at, which CloudWatch Logs holds.
const LOG_GROUP: &str = "/aws/sms-voice/voice-events";

/// The numbers every send below carries.
const DESTINATION_NUMBER: &str = "+14255550182";
/// See [`DESTINATION_NUMBER`].
const ORIGINATION_NUMBER: &str = "+12065550100";

/// The four events a call this emulator accepts reports, which is what a destination naming
/// every one of them takes, in the order the call reaches them.
const CALL_EVENTS: &[&str] = &["INITIATED_CALL", "RINGING", "ANSWERED", "COMPLETED_CALL"];

/// The emulator this suite drives: the service that publishes a voice event and the service
/// that holds the log group it is published into, on ONE engine, with the account holding the
/// entitlement this legacy API's resource-scoped actions need.
fn emulator() -> MultiServiceRouter {
    let engine: std::sync::Arc<engine::InMemoryEngine> =
        std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The emulator verifies signatures itself; a service never checks them.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(
            std::sync::Arc::clone(&engine),
        ),
    );
    engine
        .state::<service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
        .lock()
        .legacy_surface_entitled = true;
    router
}

/// One request to the service `signing_name`, signed for `region` — the Region a service reads
/// off the credential scope — as `(status, body bytes)`.
///
/// The Region travels in that scope rather than in a constant, because WHICH Region a request is
/// signed for is the input this suite varies. The host is a label of the default Region
/// whatever the scope says: a value outside the Region grammar is no host component at all.
async fn send_in(
    router: &MultiServiceRouter,
    signing_name: &str,
    region: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{DEFAULT_REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (response.status().as_u16(), response.body().to_vec())
}

/// One Amazon Pinpoint SMS and Voice call (`restJson1`, `POST /v1/sms-voice/…`) signed for
/// `region`, which must be served, as its parsed body.
async fn sms_voice(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    path: &str,
    body: &Value,
) -> Value {
    let (status, answered) = send_in(
        router,
        "sms-voice",
        region,
        "POST",
        path,
        &[("content-type", "application/json")],
        body.to_string().into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&answered).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from POST {path} signed for {region:?}, got {status} \
         {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One CloudWatch Logs call that must be served, as its parsed body.
async fn logs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = send_in(
        router,
        "logs",
        DEFAULT_REGION,
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("Logs_20140328.{operation}")),
        ],
        body.to_string().into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&answered).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudWatch Logs {operation}, got {status} {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The records of the log group that name `message_id`, as a client correlating a call with its
/// events reads them: `FilterLogEvents` under the JSON pattern selecting on the record's own
/// `messageId`, each as `(log stream, the record)`.
async fn log_records_for(
    router: &MultiServiceRouter,
    case: &str,
    message_id: &str,
) -> Vec<(String, Value)> {
    let answered = logs(
        router,
        case,
        "FilterLogEvents",
        &json!({
            "logGroupName": LOG_GROUP,
            "filterPattern": format!("{{ $.messageId = \"{message_id}\" }}"),
        }),
    )
    .await;
    answered["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| {
            let message = event["message"].as_str()?;
            Some((
                event["logStreamName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                serde_json::from_str(message).unwrap_or_else(|error| {
                    panic!("case {case:?}: every published record is JSON, got {error} in {message}")
                }),
            ))
        })
        .collect()
}

/// Look in the log group until every event of the call `message_id` names has arrived, or fail
/// once [`DELIVERY_DEADLINE`] has passed.
async fn records_until_the_call_is_reported(
    router: &MultiServiceRouter,
    case: &str,
    message_id: &str,
) -> Vec<(String, Value)> {
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        let found = log_records_for(router, case, message_id).await;
        if found.len() >= CALL_EVENTS.len() {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the call's {} events in {LOG_GROUP}, got {found:?}",
            CALL_EVENTS.len()
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One row: the Region a send is signed for, and whether the destination's own ARN names a
/// Region of its own.
struct Row {
    case: &'static str,
    /// The credential-scope Region the configuration set, its destination and the send are
    /// signed for. The forms outside the Region grammar step along the one grammar
    /// `service_common::arn::region_label` reads: non-empty, at most 20 characters, only
    /// `[a-z0-9-]`.
    signed_for: &'static str,
    /// The Region field of the `LogGroupArn` the destination carries; empty for the
    /// partition-global form, which names no Region and so takes the Region off the send.
    arn_region: &'static str,
}

/// Every row this suite sends: whatever the Region the send is signed for, and whether the
/// destination's ARN names one, the records reach the group.
const ROWS: &[Row] = &[
    Row {
        case: "a partition-global ARN, signed for the default Region",
        signed_for: DEFAULT_REGION,
        arn_region: "",
    },
    Row {
        case: "a partition-global ARN, signed for another Region label",
        signed_for: "eu-west-1",
        arn_region: "",
    },
    Row {
        case: "a partition-global ARN, signed for a scope Region that truncates an authority",
        signed_for: "a:b",
        arn_region: "",
    },
    Row {
        case: "a partition-global ARN, signed for a scope Region that re-points a path",
        signed_for: "us-east-1/../sms",
        arn_region: "",
    },
    Row {
        case: "a partition-global ARN, signed for a scope Region naming another authority",
        signed_for: "host@elsewhere",
        arn_region: "",
    },
    Row {
        case: "a partition-global ARN, signed for a scope Region carrying a space and a dot",
        signed_for: "us east.1",
        arn_region: "",
    },
    Row {
        case: "a partition-global ARN, signed for a scope Region in upper case",
        signed_for: "US-EAST-1",
        arn_region: "",
    },
    Row {
        case: "a partition-global ARN, signed for a scope Region past the label length bound",
        signed_for: "aaaaaaaaaaaaaaaaaaaaa",
        arn_region: "",
    },
    Row {
        case: "an ARN naming a Region of its own, signed for a scope Region that is no label",
        signed_for: "a:b",
        arn_region: DEFAULT_REGION,
    },
];

/// RULE (above), end to end: whatever the Region a send is signed for, the events of the call it
/// accepted reach the log group its event destination names — the publication is addressed in a
/// Region LABEL, so it is never aimed at a host assembled out of the request's own text, where
/// the records would be lost.
#[tokio::test]
async fn the_events_of_a_send_reach_the_log_group_whatever_region_the_send_was_signed_for() {
    let router = emulator();
    let account = engine::emulator_account_id();
    logs(
        &router,
        "the group every destination names",
        "CreateLogGroup",
        &json!({ "logGroupName": LOG_GROUP }),
    )
    .await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One set per row, so a row's own destination is the only one reporting its send.
        let set = format!("voice-events-{index}");
        let destination = "to-logs";
        sms_voice(
            &router,
            case,
            row.signed_for,
            "/v1/sms-voice/configuration-sets",
            &json!({ "ConfigurationSetName": &set }),
        )
        .await;
        sms_voice(
            &router,
            case,
            row.signed_for,
            &format!("/v1/sms-voice/configuration-sets/{set}/event-destinations"),
            &json!({
                "EventDestinationName": destination,
                "EventDestination": {
                    "Enabled": true,
                    "MatchingEventTypes": CALL_EVENTS,
                    "CloudWatchLogsDestination": {
                        "IamRoleArn": format!("arn:aws:iam::{account}:role/voice-events"),
                        "LogGroupArn": format!(
                            "arn:aws:logs:{}:{account}:log-group:{LOG_GROUP}",
                            row.arn_region
                        ),
                    },
                },
            }),
        )
        .await;

        let answered = sms_voice(
            &router,
            case,
            row.signed_for,
            "/v1/sms-voice/voice/message",
            &json!({
                "ConfigurationSetName": &set,
                "DestinationPhoneNumber": DESTINATION_NUMBER,
                "OriginationPhoneNumber": ORIGINATION_NUMBER,
                "Content": { "PlainTextMessage": { "Text": "a call a client wants the events of" } },
            }),
        )
        .await;
        let message_id = answered["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the send answers a MessageId, got {answered}"))
            .to_string();

        let delivered = records_until_the_call_is_reported(&router, case, &message_id).await;
        let reported: Vec<String> = delivered
            .iter()
            .map(|(_, record)| record["eventType"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            reported,
            CALL_EVENTS
                .iter()
                .map(|event| (*event).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the call's events in {LOG_GROUP}, got {reported:?}"
        );
        for (stream, record) in &delivered {
            assert_eq!(
                record["messageId"].as_str(),
                Some(message_id.as_str()),
                "case {case:?}: every delivered record names the send it reports, got {record}"
            );
            assert_eq!(
                stream,
                &format!("{set}/{destination}"),
                "case {case:?}: the stream names the destination that wrote it, got {stream:?}"
            );
        }
    }
}
