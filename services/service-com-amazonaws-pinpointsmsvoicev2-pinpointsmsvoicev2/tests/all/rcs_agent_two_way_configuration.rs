// SPDX-License-Identifier: CC0-1.0

//! `UpdateRcsAgent`'s two-way configuration, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization exactly as a real
//! SDK client would reach them.
//!
//! The rules under test:
//!
//! * a two-way channel is where an INCOMING message is delivered, and what receives one is
//!   an Amazon SNS topic, so a `TwoWayChannelArn` that does not name a topic is refused with
//!   the modelled `ValidationException` naming that member and writes nothing, while a topic
//!   ARN binds and is reported by every later read;
//! * an agent that receives incoming messages — two-way messaging, or self-managed opt-outs,
//!   which make the account answer HELP and STOP itself — must name a channel for them to
//!   reach, and turning two-way messaging off releases the channel and the role that posted
//!   into it;
//! * the inbound-media destination is set and removed as a PAIR, and is somewhere inbound
//!   media is delivered, so it needs the two-way messaging that delivers it;
//! * every other setting the update names is written onto the stored agent and every
//!   setting it omits is left as it was, so the agent a later `DescribeRcsAgents` reports is
//!   the agent the last update left behind;
//! * an update naming a resource the account does not hold is the modelled not-found.
//!
//! The role half of the first rule — a `TwoWayChannelRole` whose trust policy withholds this
//! service — is resolved against the ACCOUNT's IAM records, so it is pinned where both
//! services are mounted: `core/router/tests/all/rcs_agent_two_way_channel_role_trust.rs`.
//! Here no Amazon SNS is mounted either, so a topic ARN establishes nothing about a topic
//! and is bound on its form alone, which is what these rows are about.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::state::{
    validation_error_message, MEMBER_IS_INVALID, UNSET_RCS_MEDIA_CONFIGURATION,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests sign for, which is therefore the region the agent's ARN
/// carries.
const REGION: &str = "us-west-2";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// The members of an RCS agent that both `UpdateRcsAgent` and `DescribeRcsAgents` report,
/// which is what this suite compares an agent by. From the model
/// (`smithy_query(query="operation",operation="UpdateRcsAgent")` and
/// `smithy_query(query="shape",shape="RcsAgentInformation")`).
const AGENT_MEMBERS: &[&str] = &[
    "RcsAgentArn",
    "RcsAgentId",
    "Status",
    "CreatedTimestamp",
    "DeletionProtectionEnabled",
    "OptOutListName",
    "SelfManagedOptOutsEnabled",
    "TwoWayChannelArn",
    "TwoWayChannelRole",
    "TwoWayEnabled",
    "TwoWayMediaS3BucketName",
    "TwoWayMediaS3KeyPrefix",
    "TwoWayMediaS3Role",
    "TwoWayRcsEventsEnabled",
];

/// One emulator: the shared engine plus a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Create one RCS agent and answer its `RcsAgentId`.
    async fn agent(&self) -> String {
        let created = self.ok("CreateRcsAgent", serde_json::json!({})).await;
        member(&created, "RcsAgentId")
    }

    /// One `UpdateRcsAgent` call on `id` carrying `members`.
    async fn update(
        &self,
        id: &str,
        members: serde_json::Value,
    ) -> (u16, serde_json::Value) {
        let mut body = serde_json::json!({"RcsAgentId": id});
        for (name, value) in members.as_object().expect("the members are an object") {
            body[name] = value.clone();
        }
        self.call("UpdateRcsAgent", body).await
    }

    /// The agent `id` as `DescribeRcsAgents` reports it.
    async fn described(&self, id: &str) -> serde_json::Value {
        let read = self
            .ok(
                "DescribeRcsAgents",
                serde_json::json!({"RcsAgentIds": [id]}),
            )
            .await;
        read.get("RcsAgents")
            .and_then(serde_json::Value::as_array)
            .and_then(|agents| agents.first())
            .cloned()
            .unwrap_or_else(|| panic!("expected one reported agent in {read}"))
    }
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// `Fields` as `(Name, Message)` pairs, in the order the body lists them.
fn fields(body: &serde_json::Value) -> Vec<(String, String)> {
    body.get("Fields")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a Fields list in {body}"))
        .iter()
        .map(|field| (member(field, "Name"), member(field, "Message")))
        .collect()
}

/// The members of [`AGENT_MEMBERS`] a body carries, so an update's answer and a later read
/// can be compared member for member.
fn snapshot(body: &serde_json::Value) -> Vec<(&'static str, serde_json::Value)> {
    AGENT_MEMBERS
        .iter()
        .map(|name| {
            (
                *name,
                body.get(*name).cloned().unwrap_or(serde_json::Value::Null),
            )
        })
        .collect()
}

/// Require that `body` is this service's field-level refusal for `reason` naming `named`, in
/// that order.
fn assert_refused(
    case: &str,
    status: u16,
    body: &serde_json::Value,
    reason: &str,
    named: &[&str],
) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled refusal, got {status} with {body}"
    );
    assert_eq!(
        member(body, "Reason"),
        reason,
        "case {case:?}: expected the reason {reason}, got {body}"
    );
    let expected: Vec<(String, String)> = named
        .iter()
        .map(|name| ((*name).to_string(), MEMBER_IS_INVALID.to_string()))
        .collect();
    assert_eq!(
        fields(body),
        expected,
        "case {case:?}: expected each rejected member to carry {MEMBER_IS_INVALID}, got {body}"
    );
    assert_eq!(
        member(body, "Message"),
        validation_error_message(reason, &named.join(", ")),
        "case {case:?}: expected the exception to state its own reason and members, got {body}"
    );
}

/// One channel row: the value `TwoWayChannelArn` carries, and whether it binds.
struct Channel {
    case: &'static str,
    value: String,
    bound: bool,
}

/// RULE: the two-way channel an RCS agent receives incoming messages into is an Amazon SNS
/// TOPIC, so a `TwoWayChannelArn` naming anything else is refused with the modelled
/// `ValidationException` and the agent keeps the channel it already had.
///
/// The rows differ along what the value names rather than along its spelling: topics of this
/// Region, of another Region and of another partition; other services' resources; something
/// addressed WITHIN a topic; a value that is no ARN at all; and an ARN whose Region field is
/// no Region label.
#[tokio::test]
async fn only_an_amazon_sns_topic_binds_as_a_two_way_channel() {
    let emulator = Emulator::new();
    let agent = emulator.agent().await;

    let rows = [
        Channel {
            case: "a topic of the Region the request names",
            value: format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:rcs-inbound"),
            bound: true,
        },
        Channel {
            case: "a topic of another Region, served by that Region's endpoint",
            value: format!("arn:aws:sns:eu-central-1:{ACCOUNT_ID}:rcs-inbound-elsewhere"),
            bound: true,
        },
        Channel {
            case: "a topic of another partition",
            value: format!("arn:aws-us-gov:sns:us-gov-west-1:{ACCOUNT_ID}:rcs-inbound-gov"),
            bound: true,
        },
        Channel {
            case: "a topic name carrying the hyphen, the underscore and digits",
            value: format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:rcs_inbound-2"),
            bound: true,
        },
        Channel {
            case: "an Amazon SQS queue",
            value: format!("arn:aws:sqs:{REGION}:{ACCOUNT_ID}:rcs-inbound"),
            bound: false,
        },
        Channel {
            case: "an Amazon Kinesis stream",
            value: format!("arn:aws:kinesis:{REGION}:{ACCOUNT_ID}:stream/rcs-inbound"),
            bound: false,
        },
        Channel {
            case: "an Amazon S3 bucket, which carries no Region or account",
            value: "arn:aws:s3:::rcs-inbound-bucket".to_string(),
            bound: false,
        },
        Channel {
            case: "a subscription addressed within a topic rather than the topic",
            value: format!(
                "arn:aws:sns:{REGION}:{ACCOUNT_ID}:rcs-inbound:0b1c2d3e-4f56-7890-abcd-ef1234567890"
            ),
            bound: false,
        },
        Channel {
            case: "a value that is no ARN at all",
            value: "rcs-inbound-two-way-channel".to_string(),
            bound: false,
        },
        Channel {
            case: "an ARN whose Region field is no Region label",
            value: format!("arn:aws:sns:{REGION}/elsewhere:{ACCOUNT_ID}:rcs-inbound"),
            bound: false,
        },
    ];

    // What the agent's channel is at each step: a refused row must not change it.
    let mut held = serde_json::Value::Null;
    for row in &rows {
        let case = row.case;
        let (status, answered) = emulator
            .update(&agent, serde_json::json!({"TwoWayChannelArn": row.value}))
            .await;

        if row.bound {
            assert_eq!(
                status, 200,
                "case {case:?}: a topic must bind, got {status} with {answered}"
            );
            held = serde_json::Value::String(row.value.clone());
            assert_eq!(
                answered.get("TwoWayChannelArn"),
                Some(&held),
                "case {case:?}: the update answers the channel it wrote, got {answered}"
            );
        } else {
            assert_refused(
                case,
                status,
                &answered,
                "INVALID_PARAMETER",
                &["twoWayChannelArn"],
            );
        }

        let described = emulator.described(&agent).await;
        assert_eq!(
            described.get("TwoWayChannelArn").unwrap_or(&serde_json::Value::Null),
            &held,
            "case {case:?}: the later read reports {held}, got {described}"
        );
    }
}

/// RULE: every setting an update names is written onto the stored agent and every setting it
/// omits is left as it was — so the agent a later read reports is the agent the last update
/// naming each setting left behind — and turning two-way messaging OFF releases the channel
/// the agent was receiving into and the role that posted into it.
#[tokio::test]
async fn every_setting_the_update_names_is_persisted_and_disabling_releases_the_channel() {
    let emulator = Emulator::new();
    let agent = emulator.agent().await;
    emulator
        .ok(
            "CreateOptOutList",
            serde_json::json!({"OptOutListName": "RcsPromotions"}),
        )
        .await;

    // One row per member of `UpdateRcsAgentRequest` that configures the agent
    // (`smithy_query(query="operation",operation="UpdateRcsAgent")`), each setting ONE of
    // them. The channel comes first, since two-way messaging and self-managed opt-outs both
    // need one.
    let channel = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:rcs-inbound");
    let channel_role = format!("arn:aws:iam::{ACCOUNT_ID}:role/rcs-inbound");
    let rows: Vec<(&str, serde_json::Value)> = vec![
        ("TwoWayChannelArn", serde_json::json!(channel)),
        ("TwoWayChannelRole", serde_json::json!(channel_role)),
        ("TwoWayEnabled", serde_json::json!(true)),
        ("SelfManagedOptOutsEnabled", serde_json::json!(true)),
        ("DeletionProtectionEnabled", serde_json::json!(true)),
        ("OptOutListName", serde_json::json!("RcsPromotions")),
        // The catch-all event type, which enables every current and future one.
        ("TwoWayRcsEventsEnabled", serde_json::json!(["ALL"])),
        // "Pass an empty list to disable all event types", which is an agent carrying none,
        // so the member is reported no more.
        ("TwoWayRcsEventsEnabled", serde_json::json!([])),
        // A boolean set back to false is written just the same.
        ("SelfManagedOptOutsEnabled", serde_json::json!(false)),
        ("DeletionProtectionEnabled", serde_json::json!(false)),
    ];

    let mut expected = snapshot(&emulator.described(&agent).await);
    for (name, value) in rows {
        let (status, answered) = emulator
            .update(&agent, serde_json::json!({name: value.clone()}))
            .await;
        assert_eq!(
            status, 200,
            "setting {name}={value}: the update is served, got {status} with {answered}"
        );
        // An empty event list leaves the agent with no event type at all, which AWS reports
        // by omitting the member rather than by an empty list.
        let reported = if value == serde_json::json!([]) {
            serde_json::Value::Null
        } else {
            value.clone()
        };
        for member in expected.iter_mut() {
            if member.0 == name {
                member.1 = reported.clone();
            }
        }
        assert_eq!(
            snapshot(&answered),
            expected,
            "setting {name}={value}: the update answers the record it wrote, got {answered}"
        );
        let described = emulator.described(&agent).await;
        assert_eq!(
            snapshot(&described),
            expected,
            "setting {name}={value}: the later read reports the record the update wrote, got \
             {described}"
        );
    }

    // Turning two-way messaging off releases the channel and the role with it: an agent that
    // receives no incoming message has nothing left to deliver one to.
    let (status, answered) = emulator
        .update(&agent, serde_json::json!({"TwoWayEnabled": false}))
        .await;
    assert_eq!(
        status, 200,
        "disabling two-way messaging is served, got {status} with {answered}"
    );
    for released in ["TwoWayChannelArn", "TwoWayChannelRole"] {
        assert_eq!(
            answered.get(released),
            None,
            "disabling two-way messaging releases {released}, got {answered}"
        );
    }
    let described = emulator.described(&agent).await;
    for released in ["TwoWayChannelArn", "TwoWayChannelRole"] {
        assert_eq!(
            described.get(released),
            None,
            "the later read reports no {released}, got {described}"
        );
    }
    assert_eq!(
        described.get("TwoWayEnabled"),
        Some(&serde_json::json!(false)),
        "the later read reports two-way messaging off, got {described}"
    );
}

/// RULE: an agent that would be left receiving incoming messages — two-way messaging on, or
/// self-managed opt-outs, which make the account answer HELP and STOP itself — must name a
/// two-way channel for them to reach, and a request that would leave it receiving into
/// nowhere is refused and writes nothing.
#[tokio::test]
async fn receiving_incoming_messages_needs_a_channel_to_receive_them_into() {
    let emulator = Emulator::new();

    // (case, the members the request carries)
    let rows: [(&str, serde_json::Value); 3] = [
        (
            "two-way messaging with no channel",
            serde_json::json!({"TwoWayEnabled": true}),
        ),
        (
            "self-managed opt-outs with no channel",
            serde_json::json!({"SelfManagedOptOutsEnabled": true}),
        ),
        (
            "both with no channel",
            serde_json::json!({"TwoWayEnabled": true, "SelfManagedOptOutsEnabled": true}),
        ),
    ];

    for (case, members) in &rows {
        let agent = emulator.agent().await;
        let before = snapshot(&emulator.described(&agent).await);
        let (status, answered) = emulator.update(&agent, members.clone()).await;
        assert_refused(
            case,
            status,
            &answered,
            "TWO_WAY_NOT_ENABLED",
            &["twoWayChannelArn"],
        );
        assert_eq!(
            snapshot(&emulator.described(&agent).await),
            before,
            "case {case:?}: a refused update writes nothing, got {answered}"
        );
    }

    // The same request with a channel is served: the refusals above are about the channel
    // the agent would be left without, not about the flags.
    let agent = emulator.agent().await;
    let channel = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:rcs-inbound");
    let answered = emulator
        .ok(
            "UpdateRcsAgent",
            serde_json::json!({
                "RcsAgentId": &agent,
                "TwoWayEnabled": true,
                "SelfManagedOptOutsEnabled": true,
                "TwoWayChannelArn": &channel,
            }),
        )
        .await;
    assert_eq!(
        (
            answered.get("TwoWayEnabled"),
            answered.get("SelfManagedOptOutsEnabled"),
            answered.get("TwoWayChannelArn"),
        ),
        (
            Some(&serde_json::json!(true)),
            Some(&serde_json::json!(true)),
            Some(&serde_json::json!(channel)),
        ),
        "a request naming the channel both settings need is served, got {answered}"
    );
}

/// RULE: the inbound-media destination is set and REMOVED as a pair — the sentinel on both
/// the bucket and the role removes it, the sentinel on one of them names no destination at
/// all — and media is delivered by two-way messaging, so an agent with two-way messaging off
/// has nowhere for it to arrive from.
#[tokio::test]
async fn the_inbound_media_destination_is_set_and_removed_as_a_pair() {
    let emulator = Emulator::new();
    let agent = emulator.agent().await;
    let channel = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:rcs-inbound");
    let media_role = format!("arn:aws:iam::{ACCOUNT_ID}:role/rcs-media");

    // A bucket is somewhere INBOUND media is delivered, so it needs the two-way messaging
    // that delivers it.
    let (status, refused) = emulator
        .update(
            &agent,
            serde_json::json!({"TwoWayMediaS3BucketName": "rcs-inbound-media"}),
        )
        .await;
    assert_refused(
        "a media bucket on an agent with two-way messaging off",
        status,
        &refused,
        "TWO_WAY_NOT_ENABLED",
        &["twoWayMediaS3BucketName"],
    );

    emulator
        .ok(
            "UpdateRcsAgent",
            serde_json::json!({
                "RcsAgentId": &agent,
                "TwoWayEnabled": true,
                "TwoWayChannelArn": &channel,
            }),
        )
        .await;

    // Each of the two members alone names half a destination, whichever half it is.
    for (case, members) in [
        (
            "the sentinel on the bucket beside a role",
            serde_json::json!({
                "TwoWayMediaS3BucketName": UNSET_RCS_MEDIA_CONFIGURATION,
                "TwoWayMediaS3Role": &media_role,
            }),
        ),
        (
            "the sentinel on the role beside a bucket",
            serde_json::json!({
                "TwoWayMediaS3BucketName": "rcs-inbound-media",
                "TwoWayMediaS3Role": UNSET_RCS_MEDIA_CONFIGURATION,
            }),
        ),
        (
            "the sentinel on the bucket alone",
            serde_json::json!({"TwoWayMediaS3BucketName": UNSET_RCS_MEDIA_CONFIGURATION}),
        ),
        (
            "the sentinel on the role alone",
            serde_json::json!({"TwoWayMediaS3Role": UNSET_RCS_MEDIA_CONFIGURATION}),
        ),
    ] {
        let (status, refused) = emulator.update(&agent, members).await;
        assert_refused(
            case,
            status,
            &refused,
            "PARAMETERS_CANNOT_BE_USED_TOGETHER",
            &["twoWayMediaS3BucketName", "twoWayMediaS3Role"],
        );
    }

    // The whole destination, written and read back.
    let answered = emulator
        .ok(
            "UpdateRcsAgent",
            serde_json::json!({
                "RcsAgentId": &agent,
                "TwoWayMediaS3BucketName": "rcs-inbound-media",
                "TwoWayMediaS3KeyPrefix": "inbound/rcs",
                "TwoWayMediaS3Role": &media_role,
            }),
        )
        .await;
    let destination = |body: &serde_json::Value| {
        (
            body.get("TwoWayMediaS3BucketName").cloned(),
            body.get("TwoWayMediaS3KeyPrefix").cloned(),
            body.get("TwoWayMediaS3Role").cloned(),
        )
    };
    let expected = (
        Some(serde_json::json!("rcs-inbound-media")),
        Some(serde_json::json!("inbound/rcs")),
        Some(serde_json::json!(media_role)),
    );
    assert_eq!(
        destination(&answered),
        expected,
        "the update answers the destination it wrote, got {answered}"
    );
    let described = emulator.described(&agent).await;
    assert_eq!(
        destination(&described),
        expected,
        "the later read reports the destination the update wrote, got {described}"
    );

    // The sentinel on BOTH members removes it, the key prefix with it: a prefix under no
    // bucket is nowhere.
    let answered = emulator
        .ok(
            "UpdateRcsAgent",
            serde_json::json!({
                "RcsAgentId": &agent,
                "TwoWayMediaS3BucketName": UNSET_RCS_MEDIA_CONFIGURATION,
                "TwoWayMediaS3Role": UNSET_RCS_MEDIA_CONFIGURATION,
            }),
        )
        .await;
    assert_eq!(
        destination(&answered),
        (None, None, None),
        "the sentinel on both members removes the destination, got {answered}"
    );
    let described = emulator.described(&agent).await;
    assert_eq!(
        destination(&described),
        (None, None, None),
        "the later read reports no destination, got {described}"
    );
}

/// RULE: "The special value ALL enables all current and future event types and must be the
/// sole element if used", so a list carrying it beside another event type is refused.
#[tokio::test]
async fn the_catch_all_event_type_must_be_the_sole_element() {
    let emulator = Emulator::new();
    let agent = emulator.agent().await;

    // (case, the list the request carries, whether it is written)
    let rows: [(&str, serde_json::Value, bool); 5] = [
        ("the catch-all alone", serde_json::json!(["ALL"]), true),
        (
            "one event type of its own",
            serde_json::json!(["MESSAGE_DELIVERED"]),
            true,
        ),
        (
            "several event types of their own",
            serde_json::json!(["MESSAGE_DELIVERED", "MESSAGE_READ"]),
            true,
        ),
        (
            "the catch-all beside another event type",
            serde_json::json!(["ALL", "MESSAGE_DELIVERED"]),
            false,
        ),
        (
            "the catch-all after another event type",
            serde_json::json!(["MESSAGE_DELIVERED", "ALL"]),
            false,
        ),
    ];

    let mut held = serde_json::Value::Null;
    for (case, events, written) in &rows {
        let (status, answered) = emulator
            .update(
                &agent,
                serde_json::json!({"TwoWayRcsEventsEnabled": events}),
            )
            .await;
        if *written {
            assert_eq!(
                status, 200,
                "case {case:?}: the list is written, got {status} with {answered}"
            );
            held = events.clone();
        } else {
            assert_refused(
                case,
                status,
                &answered,
                "INVALID_PARAMETER",
                &["twoWayRcsEventsEnabled"],
            );
        }
        let described = emulator.described(&agent).await;
        assert_eq!(
            described
                .get("TwoWayRcsEventsEnabled")
                .unwrap_or(&serde_json::Value::Null),
            &held,
            "case {case:?}: the later read reports {held}, got {described}"
        );
    }
}

/// RULE: an update that names a resource this account does not hold is the modelled
/// not-found, and the agent it would have changed is left exactly as it was.
#[tokio::test]
async fn an_update_naming_no_stored_resource_is_the_modelled_not_found() {
    let emulator = Emulator::new();
    let agent = emulator.agent().await;
    let before = snapshot(&emulator.described(&agent).await);

    // (case, the members the request carries, the resource type and id the refusal names)
    let rows: [(&str, serde_json::Value, &str, String); 4] = [
        (
            "an agent id this account holds nothing under",
            serde_json::json!({
                "RcsAgentId": "rcsagent-00000000000000000000000000000000",
                "DeletionProtectionEnabled": true,
            }),
            "rcs-agent",
            "rcsagent-00000000000000000000000000000000".to_string(),
        ),
        (
            "an agent ARN this account holds nothing under",
            serde_json::json!({
                "RcsAgentId": format!(
                    "arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:rcs-agent/rcsagent-ffffffffffffffffffffffffffffffff"
                ),
                "DeletionProtectionEnabled": true,
            }),
            "rcs-agent",
            "rcsagent-ffffffffffffffffffffffffffffffff".to_string(),
        ),
        (
            "an opt-out list nobody created",
            serde_json::json!({"RcsAgentId": &agent, "OptOutListName": "NeverCreated"}),
            "opt-out-list",
            "NeverCreated".to_string(),
        ),
        (
            "an opt-out list ARN nobody created",
            serde_json::json!({
                "RcsAgentId": &agent,
                "OptOutListName": format!(
                    "arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:opt-out-list/NeverCreatedEither"
                ),
            }),
            "opt-out-list",
            "NeverCreatedEither".to_string(),
        ),
    ];

    for (case, body, resource_type, resource_id) in &rows {
        let (status, refused) = emulator.call("UpdateRcsAgent", body.clone()).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled not-found, got {status} with {refused}"
        );
        assert_eq!(
            (
                member(&refused, "ResourceType"),
                member(&refused, "ResourceId")
            ),
            ((*resource_type).to_string(), resource_id.clone()),
            "case {case:?}: expected the refusal to name the resource, got {refused}"
        );
        assert_eq!(
            snapshot(&emulator.described(&agent).await),
            before,
            "case {case:?}: a refused update writes nothing, got {refused}"
        );
    }
}
