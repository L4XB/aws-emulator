// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what an infrastructure configuration's `snsTopicArn` is resolved
//! against, and the words a request naming a topic that does not exist is refused with.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, this service's front door and the handlers — with the emulator's own Amazon
//! SNS mounted beside imagebuilder on one engine, the way the assembled emulator runs them, so
//! a topic a client created with `CreateTopic` is the topic Image Builder resolves and an ARN
//! nothing created is absent to Amazon SNS itself.
//!
//! The rule under test: a member documented as naming a resource ANOTHER service owns is
//! resolved against that service before anything is written, and a value it answers holds no
//! such resource is refused as that parameter's value with the store untouched. `snsTopicArn`
//! is such a member — "Image Builder validates the topic when you create or update the
//! configuration"
//! (`smithy_query(query="doc",shape="UpdateInfrastructureConfigurationRequest",\
//! member="snsTopicArn")`) — so a well-formed ARN no topic exists under is refused HTTP 400
//! `InvalidParameterValueException`
//! (`smithy_query(query="shape",shape="InvalidParameterValueException")`: a client error,
//! `@httpError` 400) stating `The value supplied for parameter 'snsTopicArn' is not valid.
//! Topic does not exist`, and the refused request is a NO-OP: a create mints nothing and an
//! update leaves the stored configuration reporting the topic it already had.
//!
//! The rows span what the rule generalises over: which operation carried the value (the create
//! that mints a configuration and the update that replaces one), and the form of the ARN (one
//! nothing ever created, the held topic's name in another case, a name of the punctuation the
//! member's `@pattern` admits, a name at that pattern's length maximum, and a topic that was
//! created and then deleted). The accepted controls are in the same table — the topic this
//! account holds, and a topic of ANOTHER Region, which is resolved at that Region's own
//! endpoint — so the refusal is not what every row would answer.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every imagebuilder call here is signed for.
const REGION: &str = "us-west-2";

/// Another Region, whose own Amazon SNS endpoint serves the topics of that Region.
const OTHER_REGION: &str = "eu-central-1";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The error a value this service cannot accept for a parameter is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The member the refused value arrives in, as the API addresses it: the input member both
/// `CreateInfrastructureConfiguration` and `UpdateInfrastructureConfiguration` declare
/// (`smithy_query(query="operation",operation="CreateInfrastructureConfiguration,\
/// UpdateInfrastructureConfiguration")`).
const MEMBER: &str = "snsTopicArn";

/// The requirement the refusal states for an ARN no topic exists under.
const REQUIREMENT: &str = "Topic does not exist";

/// The instance profile every request here names. No IAM is mounted beside these two
/// services, so nothing answers whether it exists and nothing about it is refused — which is
/// what leaves each row's outcome decided by the topic it named.
const PROFILE: &str = "EC2InstanceProfileForImageBuilder";

/// The configuration the update rows replace.
const UPDATED_CONFIGURATION: &str = "absent-topic-update-target";

/// The words the refusal of `member` has to state: the parameter the lookup refused, named as
/// the API addresses it, then the requirement that value had to satisfy.
fn expected_message(member: &str) -> String {
    format!("The value supplied for parameter '{member}' is not valid. {REQUIREMENT}")
}

/// One emulator: imagebuilder and Amazon SNS on a single shared engine behind the production
/// router — what `build_router` assembles, narrowed to the two services under test.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(engine),
    );
    router
}

/// Status, parsed body and the error shape the header names, for one imagebuilder call.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value, String) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    let request = builder.body(payload).expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(shape_name)
        .unwrap_or_default();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed, error_type)
}

/// The shape name a discriminator value names, without its namespace or locator.
fn shape_name(raw: &str) -> String {
    raw.rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One `awsQuery` Amazon SNS action in `region`: `POST /` with the parameters in the form
/// body. Every value here is free of `&`, `=`, `+` and `%`, so it needs no escaping.
async fn sns(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (key, value) in parameters {
        body.push_str(&format!("&{key}={value}"));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("https://sns.amazonaws.com/")
        .header("host", format!("sns.{region}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/sns/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed Amazon SNS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// The text of the first `<tag>…</tag>` element of an awsQuery response. `pub(crate)` because
/// the sibling suite that reads the same wire reads it through this one copy.
pub(crate) fn element(body: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// A topic `name` created in `region`, with the ARN Amazon SNS answered for it.
async fn create_topic(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let (status, body) = sns(router, region, "CreateTopic", &[("Name", name)]).await;
    assert_eq!(
        status, 200,
        "setup: CreateTopic {name:?} in {region} must answer 200, got {status} with {body}"
    );
    element(&body, "TopicArn")
        .unwrap_or_else(|| panic!("setup: CreateTopic {name:?} answered no TopicArn: {body}"))
}

/// Forget the topic `arn`, so Amazon SNS answers that nothing exists under it.
async fn delete_topic(router: &MultiServiceRouter, region: &str, arn: &str) {
    let (status, body) = sns(router, region, "DeleteTopic", &[("TopicArn", arn)]).await;
    assert_eq!(
        status, 200,
        "setup: DeleteTopic {arn:?} must answer 200, got {status} with {body}"
    );
}

/// The ARN a configuration named `name` carries in [`REGION`].
fn configuration_arn(name: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:infrastructure-configuration/{name}")
}

/// An ARN in `region` for a topic `name` that nothing created, in the form the member's
/// `@pattern ^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$` admits.
fn topic_arn(region: &str, name: &str) -> String {
    format!("arn:aws:sns:{region}:{ACCOUNT}:{name}")
}

/// A topic name of `length` characters that nothing ever created, built from the characters
/// the member's `@pattern` admits. 256 is that pattern's own maximum for the resource field,
/// so a name that long is one Amazon SNS still answers about.
fn absent_name_of_length(length: usize) -> String {
    "image-builder-events-nothing-holds"
        .chars()
        .cycle()
        .take(length)
        .collect()
}

/// Which operation a row carries its `snsTopicArn` in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carrier {
    /// `PUT /CreateInfrastructureConfiguration`, which mints a configuration.
    Create,
    /// `PUT /UpdateInfrastructureConfiguration`, which replaces a stored one.
    Update,
}

/// One row: the operation the value rode in, and the topic ARN it carried.
struct Row {
    case: &'static str,
    carrier: Carrier,
    /// The `snsTopicArn` the request names.
    topic: String,
    /// Whether Amazon SNS holds a topic under that ARN.
    exists: bool,
}

/// `GetInfrastructureConfiguration` for `arn`.
async fn read(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    let (status, body, _) = call(
        router,
        "GET",
        &format!("/GetInfrastructureConfiguration?infrastructureConfigurationArn={arn}"),
        None,
    )
    .await;
    (status, body)
}

#[tokio::test]
async fn an_sns_topic_that_does_not_exist_is_refused_in_aws_s_own_words() {
    let router = emulator();

    // The topics Amazon SNS really holds, and the one it held until it was deleted.
    let held = create_topic(&router, REGION, "image-builder-events").await;
    let cased = create_topic(&router, REGION, "ImageBuilderEvents").await;
    let other_region = create_topic(&router, OTHER_REGION, "image-builder-events").await;
    let deleted = create_topic(&router, REGION, "image-builder-events-deleted").await;
    delete_topic(&router, REGION, &deleted).await;
    assert_ne!(
        cased, held,
        "setup: the two topics must be distinct, got {cased} twice"
    );

    // The configuration the update rows replace: created with the topic Amazon SNS DOES hold,
    // so each refusal below is about the value that request carried.
    let target = configuration_arn(UPDATED_CONFIGURATION);
    let (status, created, _) = call(
        &router,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": UPDATED_CONFIGURATION,
            "instanceProfileName": PROFILE,
            "snsTopicArn": held,
            "clientToken": "astok-setup",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the create must succeed, got {status} with {created}"
    );

    let mut rows: Vec<Row> = Vec::new();
    for carrier in [Carrier::Create, Carrier::Update] {
        for (case, topic, exists) in [
            (
                "an ARN nothing ever created",
                topic_arn(REGION, "image-builder-events-never"),
                false,
            ),
            (
                "the held topic's name in another case, which Amazon SNS distinguishes",
                topic_arn(REGION, "imagebuilderevents"),
                false,
            ),
            (
                "a name made of the punctuation the member's pattern admits",
                topic_arn(REGION, "image_builder-events_2"),
                false,
            ),
            (
                "a name at the member's pattern length maximum",
                topic_arn(REGION, &absent_name_of_length(256)),
                false,
            ),
            (
                "a topic that was created and then deleted",
                deleted.clone(),
                false,
            ),
            ("the topic this account holds", held.clone(), true),
            (
                "the same topic's name in the case Amazon SNS does hold",
                cased.clone(),
                true,
            ),
            (
                "a topic of another Region, served by that Region's endpoint",
                other_region.clone(),
                true,
            ),
        ] {
            rows.push(Row {
                case,
                carrier,
                topic,
                exists,
            });
        }
    }

    let expected = expected_message(MEMBER);
    // What the update target reports: the topic the last ACCEPTED write stored, which a
    // refused row must leave exactly as it is.
    let mut stored_topic = held.clone();
    for (index, row) in rows.into_iter().enumerate() {
        let token = format!("astok-{index}");
        // Each create row mints its own configuration, so no row's outcome answers another's.
        let name = format!("absent-topic-row-{index}");
        let (status, answered, error_type) = match row.carrier {
            Carrier::Create => {
                call(
                    &router,
                    "PUT",
                    "/CreateInfrastructureConfiguration",
                    Some(&json!({
                        "name": name,
                        "instanceProfileName": PROFILE,
                        "snsTopicArn": row.topic,
                        "clientToken": token,
                    })),
                )
                .await
            }
            Carrier::Update => {
                call(
                    &router,
                    "PUT",
                    "/UpdateInfrastructureConfiguration",
                    Some(&json!({
                        "infrastructureConfigurationArn": target,
                        "instanceProfileName": PROFILE,
                        "snsTopicArn": row.topic,
                        "clientToken": token,
                    })),
                )
                .await
            }
        };

        if row.exists {
            assert_eq!(
                status, 200,
                "case {:?} on {:?}: a topic Amazon SNS holds must be accepted, got {status} \
                 with {answered}",
                row.case, row.carrier
            );
            // An accepted write is what the next row's "unchanged" assertion compares against.
            let read_back_arn = match row.carrier {
                Carrier::Create => configuration_arn(&name),
                Carrier::Update => {
                    stored_topic = row.topic.clone();
                    target.clone()
                }
            };
            let (status, read_back) = read(&router, &read_back_arn).await;
            assert_eq!(
                status, 200,
                "case {:?} on {:?}: the configuration must read back, got {status} with \
                 {read_back}",
                row.case, row.carrier
            );
            let reported = read_back["infrastructureConfiguration"]["snsTopicArn"]
                .as_str()
                .unwrap_or_default();
            assert_eq!(
                reported, row.topic,
                "case {:?} on {:?}: expected the accepted topic {:?}, got {reported:?}",
                row.case, row.carrier, row.topic
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {:?} on {:?}: expected HTTP 400, got {status} with {answered}",
            row.case, row.carrier
        );
        let code = answered
            .get("__type")
            .and_then(Value::as_str)
            .map(shape_name)
            .unwrap_or_default();
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {:?} on {:?}: expected $.__type {INVALID_PARAMETER_VALUE:?}, got {code:?}",
            row.case, row.carrier
        );
        assert_eq!(
            error_type, INVALID_PARAMETER_VALUE,
            "case {:?} on {:?}: expected x-amzn-errortype {INVALID_PARAMETER_VALUE:?}, got \
             {error_type:?}",
            row.case, row.carrier
        );
        let message = answered
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {:?} on {:?}: expected the message {expected:?}, got {message:?}",
            row.case, row.carrier
        );
        // The ARN the caller submitted is WITHHELD: the requirement is that a topic exists
        // under it, not the one ARN that missed it.
        assert!(
            !message.contains(row.topic.as_str()),
            "case {:?} on {:?}: expected the submitted ARN {:?} to be withheld, got {message:?}",
            row.case,
            row.carrier,
            row.topic
        );

        // Nothing of the store changed: a refused create minted no configuration, and a
        // refused update left the stored one reporting the topic the last accepted write set.
        match row.carrier {
            Carrier::Create => {
                let arn = configuration_arn(&name);
                let (status, missing) = read(&router, &arn).await;
                assert_eq!(
                    status, 404,
                    "case {:?} on {:?}: a refused create must store nothing, got {status} with \
                     {missing}",
                    row.case, row.carrier
                );
            }
            Carrier::Update => {
                let (status, read_back) = read(&router, &target).await;
                assert_eq!(
                    status, 200,
                    "case {:?} on {:?}: the configuration must read back, got {status} with \
                     {read_back}",
                    row.case, row.carrier
                );
                let reported = read_back["infrastructureConfiguration"]["snsTopicArn"]
                    .as_str()
                    .unwrap_or_default();
                assert_eq!(
                    reported, stored_topic,
                    "case {:?} on {:?}: expected the stored topic {stored_topic:?}, got \
                     {reported:?}",
                    row.case, row.carrier
                );
            }
        }
    }
}

/// RULE: a configuration carrying NO `snsTopicArn` is nothing to resolve, so neither operation
/// asks Amazon SNS about anything and both are accepted — the refusal above is about the value
/// a request carried, not about the member being absent.
#[tokio::test]
async fn a_configuration_naming_no_topic_resolves_nothing() {
    let router = emulator();
    let name = "no-topic-at-all";
    let arn = configuration_arn(name);

    let (status, created, _) = call(
        &router,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": name,
            "instanceProfileName": PROFILE,
            "clientToken": "astok-none-create",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "a create naming no topic must be accepted, got {status} with {created}"
    );

    let (status, updated, _) = call(
        &router,
        "PUT",
        "/UpdateInfrastructureConfiguration",
        Some(&json!({
            "infrastructureConfigurationArn": arn,
            "instanceProfileName": PROFILE,
            "clientToken": "astok-none-update",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "an update naming no topic must be accepted, got {status} with {updated}"
    );

    let (status, read_back) = read(&router, &arn).await;
    assert_eq!(
        status, 200,
        "the configuration must read back, got {status} with {read_back}"
    );
    let reported = read_back["infrastructureConfiguration"].get("snsTopicArn");
    assert!(
        reported.is_none_or(Value::is_null),
        "expected no topic reported, got {reported:?}"
    );
}
