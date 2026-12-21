// SPDX-License-Identifier: CC0-1.0

//! An RCS agent's two-way channel, across the three services it spans.
//!
//! RULE: the two-way configuration an RCS agent is updated with is resolved against the
//! services that OWN the resources it names before anything is written — the channel against
//! Amazon SNS, which owns topics, and the role bound beside it against the account's IAM
//! records, since this service can act as that role only where its trust policy admits
//! `sms-voice.amazonaws.com` — and a value neither of them answers for is refused with the
//! modelled `ValidationException` naming that member, leaving the stored agent as it was.
//!
//! This suite lives here because that resolution spans services: the topic is created
//! through Amazon SNS's own `CreateTopic` and the role through IAM's own `CreateRole`, on the
//! same engine that serves AWS End User Messaging SMS and Voice, so what the check reads is
//! the topic and the trust document those services persisted rather than a copy. The FORM
//! half of the channel rule — which ARNs name a topic at all — needs no second service and is
//! pinned in the owning crate's own
//! `tests/all/rcs_agent_two_way_configuration.rs`.
//!
//! The rows differ along what the trust policy says (which service principal it names,
//! whether it names several, whether the grant is an `Allow`, whether an explicit `Deny`
//! stands beside it, and which action it names), along which bound role carries it (the
//! channel's own role and the role that writes inbound media), and along whether Amazon SNS
//! holds the topic the channel names.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The percent-encoder that builds the form body of an awsQuery call and the reader that
// pulls one element's text out of the XML answer are the test crate's own, written once in
// `all/query_wire.rs`: a suite that writes its own drifts from the others.
use crate::query_wire::{element, form_encode};

/// The region every request below is signed for, and so the region the agent and the topic
/// belong to.
const REGION: &str = "us-west-2";

/// The service principal a role bound to an agent's two-way channel has to trust, as the
/// service itself states it.
const SERVICE_PRINCIPAL: &str =
    service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2::state::TWO_WAY_SERVICE_PRINCIPAL;

/// One emulator carrying the three services over ONE shared engine, exactly as the production
/// router builds them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One awsQuery call, answered with the HTTP status and the XML body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    host: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One IAM call (`awsQuery`, API version 2010-05-08).
async fn iam(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> (u16, String) {
    query(
        router,
        "iam",
        "iam.amazonaws.com",
        "2010-05-08",
        action,
        params,
    )
    .await
}

/// One Amazon SNS call (`awsQuery`, API version 2010-03-31).
async fn sns(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> (u16, String) {
    query(
        router,
        "sns",
        &format!("sns.{REGION}.amazonaws.com"),
        "2010-03-31",
        action,
        params,
    )
    .await
}

/// One call to AWS End User Messaging SMS and Voice over the `awsJson1_0` wire its model
/// declares (`POST /` with `X-Amz-Target: PinpointSMSVoiceV2.<Op>`), signed for `sms-voice` —
/// that model's own `sigv4Name`.
async fn sms_voice(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sms-voice.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
        .header("authorization", authorization("sms-voice"))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// A trust policy naming `principals` in one `Allow` statement.
fn trust_allowing(principals: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principals },
            "Action": "sts:AssumeRole"
        }]
    })
    .to_string()
}

/// Create a role in IAM carrying `document` and hand back its ARN.
async fn role_with_trust(router: &MultiServiceRouter, name: &str, document: &str) -> String {
    let (status, created) = iam(
        router,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", document)],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateRole {name:?}: expected the role to be persisted, got {status}: {created}"
    );
    element(&created, "Arn")
}

/// Create a topic in Amazon SNS and hand back its ARN.
async fn topic(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = sns(router, "CreateTopic", &[("Name", name)]).await;
    assert_eq!(
        status, 200,
        "CreateTopic {name:?}: expected the topic to be persisted, got {status}: {created}"
    );
    element(&created, "TopicArn")
}

/// Create an RCS agent and hand back its `RcsAgentId`.
async fn rcs_agent(router: &MultiServiceRouter) -> String {
    let (status, created) = sms_voice(router, "CreateRcsAgent", json!({})).await;
    assert_eq!(
        status, 200,
        "CreateRcsAgent: expected the agent to be persisted, got {status}: {created}"
    );
    created["RcsAgentId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateRcsAgent must answer an RcsAgentId, got {created}"))
        .to_string()
}

/// The agent `id` as `DescribeRcsAgents` reports it.
async fn described(router: &MultiServiceRouter, id: &str) -> Value {
    let (status, read) = sms_voice(router, "DescribeRcsAgents", json!({"RcsAgentIds": [id]})).await;
    assert_eq!(
        status, 200,
        "DescribeRcsAgents: expected HTTP 200, got {status}: {read}"
    );
    read["RcsAgents"]
        .as_array()
        .and_then(|agents| agents.first())
        .cloned()
        .unwrap_or_else(|| panic!("expected one reported agent in {read}"))
}

/// Require that `answered` is the modelled field-level refusal naming `member`.
fn assert_refused(case: &str, status: u16, answered: &Value, member: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected the modelled refusal, got {status}: {answered}"
    );
    let code = answered["__type"].as_str().unwrap_or("<no __type>");
    assert!(
        code.ends_with("ValidationException"),
        "case {case:?}: expected a ValidationException, got {answered}"
    );
    assert_eq!(
        answered["Fields"][0]["Name"].as_str(),
        Some(member),
        "case {case:?}: expected the refusal to name {member}, got {answered}"
    );
}

/// One trust-policy row: the document a bound role carries, and whether it may be bound.
struct Row {
    case: &'static str,
    document: String,
    bound: bool,
}

/// RULE: a role bound to an agent's two-way configuration is one this service can ACT AS, so
/// the account's IAM records decide it: a role IAM holds whose trust policy does not admit
/// this service's principal is refused and nothing is written, while a role it does admit is
/// bound and reported by every later read.
///
/// Both bound roles are resolved the same way, so each row is put to the channel's own
/// `TwoWayChannelRole` and to the `TwoWayMediaS3Role` that writes inbound media.
#[tokio::test]
async fn a_bound_role_is_accepted_only_where_its_trust_policy_admits_this_service() {
    let router = emulator();
    let agent = rcs_agent(&router).await;
    let channel = topic(&router, "rcs-inbound-role-trust").await;
    let (status, bound) = sms_voice(
        &router,
        "UpdateRcsAgent",
        json!({
            "RcsAgentId": &agent,
            "TwoWayEnabled": true,
            "TwoWayChannelArn": &channel,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "binding the channel the roles are bound beside: got {status}: {bound}"
    );

    let rows = [
        Row {
            case: "this service alone",
            document: trust_allowing(&[SERVICE_PRINCIPAL]),
            bound: true,
        },
        Row {
            case: "this service among several",
            document: trust_allowing(&["ec2.amazonaws.com", SERVICE_PRINCIPAL]),
            bound: true,
        },
        Row {
            case: "this service named as a single string rather than a list",
            document: json!({
                "Version": "2012-10-17",
                "Statement": {
                    "Effect": "Allow",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:AssumeRole"
                }
            })
            .to_string(),
            bound: true,
        },
        Row {
            case: "this service allowed through an sts wildcard",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:*"
                }]
            })
            .to_string(),
            bound: true,
        },
        Row {
            case: "another service only",
            document: trust_allowing(&["ec2.amazonaws.com"]),
            bound: false,
        },
        Row {
            case: "this service denied",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:AssumeRole"
                }]
            })
            .to_string(),
            bound: false,
        },
        Row {
            // IAM's deny precedence: an explicit `Deny` wins over any `Allow`.
            case: "this service both allowed and denied",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Effect": "Allow",
                        "Principal": { "Service": SERVICE_PRINCIPAL },
                        "Action": "sts:AssumeRole"
                    },
                    {
                        "Effect": "Deny",
                        "Principal": { "Service": SERVICE_PRINCIPAL },
                        "Action": "sts:AssumeRole"
                    }
                ]
            })
            .to_string(),
            bound: false,
        },
        Row {
            // The statement names this service, but for an action that is not assuming the
            // role, so it grants nothing: a trust policy governs `sts:AssumeRole`.
            case: "this service allowed an action that is not assuming the role",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": SERVICE_PRINCIPAL },
                    "Action": "sts:TagSession"
                }]
            })
            .to_string(),
            bound: false,
        },
        Row {
            case: "an account principal rather than a service one",
            document: json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "AWS": format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID) },
                    "Action": "sts:AssumeRole"
                }]
            })
            .to_string(),
            bound: false,
        },
    ];

    // (the member the role arrives in, the member a read reports it under)
    let members = [
        ("TwoWayChannelRole", "TwoWayChannelRole"),
        ("TwoWayMediaS3Role", "TwoWayMediaS3Role"),
    ];
    for (index, row) in rows.iter().enumerate() {
        for (member, reported) in members {
            let case = format!("{} in {member}", row.case);
            let role = role_with_trust(
                &router,
                &format!("rcs-two-way-{member}-{index}"),
                &row.document,
            )
            .await;
            let held_before = described(&router, &agent).await[reported].clone();
            // The media role travels with the bucket it writes into, since the pair is set
            // together.
            let mut body = json!({"RcsAgentId": &agent, member: &role});
            if member == "TwoWayMediaS3Role" {
                body["TwoWayMediaS3BucketName"] = json!("rcs-inbound-media");
            }
            let (status, answered) = sms_voice(&router, "UpdateRcsAgent", body).await;

            if row.bound {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a role that admits this service must be bound, \
                     got {status}: {answered}"
                );
                assert_eq!(
                    answered[reported].as_str(),
                    Some(role.as_str()),
                    "case {case:?}: the update answers the role it bound, got {answered}"
                );
                let read = described(&router, &agent).await;
                assert_eq!(
                    read[reported].as_str(),
                    Some(role.as_str()),
                    "case {case:?}: the later read reports the bound role, got {read}"
                );
            } else {
                assert_refused(
                    &case,
                    status,
                    &answered,
                    &format!("{}{}", member[..1].to_lowercase(), &member[1..]),
                );
                let read = described(&router, &agent).await;
                assert_eq!(
                    read[reported], held_before,
                    "case {case:?}: a refused update writes nothing, got {read}"
                );
            }
        }
    }
}

/// RULE: a refusal has to be grounded in what the other service ANSWERED. IAM holds a role
/// record only for a role created in this emulator, while a role bound to an agent is
/// routinely provisioned out of band — so "this account's IAM holds no such role" is evidence
/// about the store and not about the role, and the bind goes ahead.
#[tokio::test]
async fn a_role_iam_holds_no_record_of_is_not_refused() {
    let router = emulator();
    let agent = rcs_agent(&router).await;
    let channel = topic(&router, "rcs-inbound-unknown-role").await;

    // (case, the role ARN the request binds)
    let rows: [(&str, String); 2] = [
        (
            "a role this account's IAM holds nothing under",
            format!(
                "arn:aws:iam::{}:role/rcs-two-way-never-created",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "a role under a path that was never created",
            format!(
                "arn:aws:iam::{}:role/service-role/rcs-two-way-never-created",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
    ];

    for (case, role) in &rows {
        let (status, answered) = sms_voice(
            &router,
            "UpdateRcsAgent",
            json!({
                "RcsAgentId": &agent,
                "TwoWayEnabled": true,
                "TwoWayChannelArn": &channel,
                "TwoWayChannelRole": role,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a role IAM answered nothing about must be bound, \
             got {status}: {answered}"
        );
        let read = described(&router, &agent).await;
        assert_eq!(
            read["TwoWayChannelRole"].as_str(),
            Some(role.as_str()),
            "case {case:?}: the later read reports the bound role, got {read}"
        );
    }
}

/// RULE: the two-way channel an agent receives into is a topic the service that OWNS topics
/// holds, so a well-formed topic ARN Amazon SNS answers nothing for is refused and the agent
/// keeps the channel it had — and a topic deleted after it was bound stops resolving at once,
/// since nothing about the answer is cached.
#[tokio::test]
async fn the_two_way_channel_is_a_topic_amazon_sns_holds() {
    let router = emulator();
    let agent = rcs_agent(&router).await;
    let held = topic(&router, "rcs-inbound-held").await;
    let removed = topic(&router, "rcs-inbound-removed").await;

    // The topic Amazon SNS holds binds.
    let (status, answered) = sms_voice(
        &router,
        "UpdateRcsAgent",
        json!({
            "RcsAgentId": &agent,
            "TwoWayEnabled": true,
            "TwoWayChannelArn": &held,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a topic Amazon SNS holds must bind, got {status}: {answered}"
    );
    assert_eq!(
        answered["TwoWayChannelArn"].as_str(),
        Some(held.as_str()),
        "the update answers the channel it bound, got {answered}"
    );

    // (case, the channel the request names)
    let rows: [(&str, String); 2] = [
        (
            "a topic ARN Amazon SNS holds nothing under",
            format!(
                "arn:aws:sns:{REGION}:{}:rcs-inbound-never-created",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "a topic that was deleted after it was created",
            removed.clone(),
        ),
    ];
    let (status, deleted) = sns(&router, "DeleteTopic", &[("TopicArn", &removed)]).await;
    assert_eq!(
        status, 200,
        "DeleteTopic: expected the topic to be removed, got {status}: {deleted}"
    );

    for (case, channel) in &rows {
        let (status, answered) = sms_voice(
            &router,
            "UpdateRcsAgent",
            json!({"RcsAgentId": &agent, "TwoWayChannelArn": channel}),
        )
        .await;
        assert_refused(case, status, &answered, "twoWayChannelArn");
        let read = described(&router, &agent).await;
        assert_eq!(
            read["TwoWayChannelArn"].as_str(),
            Some(held.as_str()),
            "case {case:?}: the agent keeps the channel it had, got {read}"
        );
    }
}
