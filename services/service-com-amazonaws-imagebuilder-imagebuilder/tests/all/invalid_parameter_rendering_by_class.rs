// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH of the two renderings an invalid-parameter-value refusal of
//! this service carries, decided by the refusal CLASS rather than by the service, the member or
//! the operation.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, this service's front door, the modelled-constraint walk and the handlers —
//! with the emulator's own IAM and Amazon SNS mounted beside imagebuilder on one engine, the
//! way the assembled emulator runs them. So an instance profile a client created with
//! `CreateInstanceProfile` and a topic it created with `CreateTopic` are the resources Image
//! Builder resolves, and what is asserted is what a signed AWS SDK request observes.
//!
//! The rule under test: a value this service cannot accept for a parameter is refused HTTP 400
//! `InvalidParameterValueException`
//! (`smithy_query(query="shape",shape="InvalidParameterValueException")`: a client error,
//! `@httpError` 400) naming the parameter as the API addresses it and the requirement its value
//! had to satisfy, with the value itself withheld — and that refusal takes one of TWO
//! renderings, chosen by the CLASS that established it:
//!
//! * `Invalid parameter value for <member>: <requirement>` for the class reporting the instance
//!   profile the ACCOUNT has to already hold;
//! * `The value supplied for parameter '<member>' is not valid. <requirement>` for the classes
//!   recorded in that sentence — a modelled constraint, a document the request carried, an
//!   opaque page token, and the Amazon SNS topic a configuration names.
//!
//! Both hold at once, which is why the rendering cannot be one sentence shared by every refused
//! parameter value of the service: the SAME member, `instanceProfileName`, takes the colon
//! rendering when the lookup places it and the sentence rendering when its own modelled
//! `@pattern` does, so the rendering follows neither the member nor the operation.
//!
//! The rows span what the rule generalises over: which class established the refusal (an IAM
//! lookup, an Amazon SNS lookup, a modelled `@pattern`, an opaque page token), which operation
//! carried the value (a create that mints a configuration, an update that replaces one, a
//! listing), and which member it rode in. The accepted control is in the same table, so the
//! refusal is not what every row would answer.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery element reader is the sibling suite's: one copy of that wire reading serves both.
use super::absent_sns_topic_refusal::element;

/// The Region every imagebuilder call here is signed for.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The error a value this service cannot accept for a parameter is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The member an instance profile name arrives in, as the API addresses it
/// (`smithy_query(query="operation",operation="CreateInfrastructureConfiguration,\
/// UpdateInfrastructureConfiguration")`).
const PROFILE_MEMBER: &str = "instanceProfileName";

/// The member an Amazon SNS topic ARN arrives in, as the API addresses it, from the same two
/// operations.
const TOPIC_MEMBER: &str = "snsTopicArn";

/// The requirement the class reporting a profile this account holds none of states.
const ABSENT_PROFILE_REQUIREMENT: &str = "The provided instance profile does not exist. Please \
                                          specify a different instance profile and try again.";

/// The requirement the class reporting a topic that does not exist states.
const ABSENT_TOPIC_REQUIREMENT: &str = "Topic does not exist";

/// The requirement the class reporting a page token this service never issued states.
const ABSENT_TOKEN_REQUIREMENT: &str = "The provided token does not meet the required format.";

/// The expression `InstanceProfileNameType` admits, as the model writes it
/// (`smithy_query(query="shape",shape="InstanceProfileNameType")`: `@length` 1..256,
/// `@pattern ^[\w+=,.@-]+$`).
const PROFILE_NAME_PATTERN: &str = r"^[\w+=,.@-]+$";

/// The instance profile this account holds, so a row that is not about the profile reaches the
/// class it IS about.
const HELD_PROFILE: &str = "EC2InstanceProfileForImageBuilder";

/// A name nothing ever created an instance profile under: well-formed for the member's
/// `@pattern`, so the model admits it and the IAM lookup is what places it.
const ABSENT_PROFILE: &str = "ImageBuilderProfileThatWasNeverCreated";

/// A trust policy admitting Amazon EC2, so the staged role is one an instance profile may carry.
/// Free of `&`, `=`, `+` and `%`, so it travels in an `awsQuery` form body as written.
const EC2_TRUST_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"ec2.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";

/// The configuration every update row replaces.
const UPDATED_CONFIGURATION: &str = "rendering-probe-config";

/// The colon rendering: the member named bare, then the requirement, introduced by a colon.
/// Spelled out here rather than taken from the crate, so a reworded refusal fails.
fn colon_rendering(member: &str, requirement: &str) -> String {
    format!("Invalid parameter value for {member}: {requirement}")
}

/// The sentence rendering: the member quoted inside the opening sentence, then the requirement.
fn sentence_rendering(member: &str, requirement: &str) -> String {
    format!("The value supplied for parameter '{member}' is not valid. {requirement}")
}

/// One emulator: imagebuilder, IAM and Amazon SNS on a single shared engine behind the
/// production router — what `build_router` assembles, narrowed to the three services under test.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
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

/// One `awsQuery` action of `service` in [`REGION`]: `POST /` with the parameters in the form
/// body. Every value here is free of `&`, `=`, `+` and `%`, so it needs no escaping.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in parameters {
        body.push_str(&format!("&{key}={value}"));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{service}.{REGION}.amazonaws.com/"))
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed query-protocol request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    (status, text)
}

/// Create the one instance profile the rows that are not about the profile resolve against, the
/// way AWS builds one.
async fn stage_iam(router: &MultiServiceRouter) {
    for (action, parameters) in [
        (
            "CreateRole",
            vec![
                ("RoleName", HELD_PROFILE),
                ("AssumeRolePolicyDocument", EC2_TRUST_POLICY),
            ],
        ),
        (
            "CreateInstanceProfile",
            vec![("InstanceProfileName", HELD_PROFILE), ("Path", "/")],
        ),
        (
            "AddRoleToInstanceProfile",
            vec![
                ("InstanceProfileName", HELD_PROFILE),
                ("RoleName", HELD_PROFILE),
            ],
        ),
    ] {
        let (status, body) = query(router, "iam", "2010-05-08", action, &parameters).await;
        assert_eq!(
            status, 200,
            "setup: IAM {action} must answer 200, got {status} with {body}"
        );
    }
}

/// The topic Amazon SNS really holds, so a row that is not about the topic reaches the class it
/// IS about.
async fn stage_topic(router: &MultiServiceRouter) -> String {
    let (status, body) = query(
        router,
        "sns",
        "2010-03-31",
        "CreateTopic",
        &[("Name", "image-builder-events")],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateTopic must answer 200, got {status} with {body}"
    );
    element(&body, "TopicArn")
        .unwrap_or_else(|| panic!("setup: CreateTopic answered no TopicArn: {body}"))
}

/// The ARN a configuration named `name` carries in [`REGION`].
fn configuration_arn(name: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:infrastructure-configuration/{name}")
}

/// An ARN in [`REGION`] for a topic `name` that nothing created, in the form the member's
/// `@pattern ^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$` admits.
fn absent_topic_arn(name: &str) -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:{name}")
}

/// One row: a request, the whole message its refusal must state, and the value the refusal may
/// not echo. `message` is `None` for the accepted control.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: &'static str,
    body: Value,
    message: Option<String>,
    /// The value the row is about, which no refusal may echo. Empty when the row carries none.
    submitted: String,
}

/// The body a create naming `profile` and `topic` carries, minting the configuration `name`.
fn create_body(name: &str, profile: &str, topic: Option<&str>, token: &str) -> Value {
    let mut body = json!({
        "name": name,
        "instanceProfileName": profile,
        "clientToken": token,
    });
    if let (Value::Object(map), Some(topic)) = (&mut body, topic) {
        map.insert("snsTopicArn".to_string(), json!(topic));
    }
    body
}

/// The body an update naming `profile` and `topic` carries, replacing [`UPDATED_CONFIGURATION`].
fn update_body(profile: &str, topic: Option<&str>, token: &str) -> Value {
    let mut body = json!({
        "infrastructureConfigurationArn": configuration_arn(UPDATED_CONFIGURATION),
        "instanceProfileName": profile,
        "clientToken": token,
    });
    if let (Value::Object(map), Some(topic)) = (&mut body, topic) {
        map.insert("snsTopicArn".to_string(), json!(topic));
    }
    body
}

/// The rows: one per class, in each operation that carries the member it rides in.
fn rows() -> Vec<Row> {
    let absent_topic = absent_topic_arn("image-builder-events-never");
    vec![
        Row {
            case: "an instance profile this account holds none of, on a create",
            method: "PUT",
            uri: "/CreateInfrastructureConfiguration",
            body: create_body("rendering-probe-row-0", ABSENT_PROFILE, None, "rtok-0"),
            message: Some(colon_rendering(PROFILE_MEMBER, ABSENT_PROFILE_REQUIREMENT)),
            submitted: ABSENT_PROFILE.to_string(),
        },
        Row {
            case: "an instance profile this account holds none of, on an update",
            method: "PUT",
            uri: "/UpdateInfrastructureConfiguration",
            body: update_body(ABSENT_PROFILE, None, "rtok-1"),
            message: Some(colon_rendering(PROFILE_MEMBER, ABSENT_PROFILE_REQUIREMENT)),
            submitted: ABSENT_PROFILE.to_string(),
        },
        Row {
            case: "a topic that does not exist, on a create",
            method: "PUT",
            uri: "/CreateInfrastructureConfiguration",
            body: create_body(
                "rendering-probe-row-2",
                HELD_PROFILE,
                Some(&absent_topic),
                "rtok-2",
            ),
            message: Some(sentence_rendering(TOPIC_MEMBER, ABSENT_TOPIC_REQUIREMENT)),
            submitted: absent_topic.clone(),
        },
        Row {
            case: "a topic that does not exist, on an update",
            method: "PUT",
            uri: "/UpdateInfrastructureConfiguration",
            body: update_body(HELD_PROFILE, Some(&absent_topic), "rtok-3"),
            message: Some(sentence_rendering(TOPIC_MEMBER, ABSENT_TOPIC_REQUIREMENT)),
            submitted: absent_topic,
        },
        Row {
            // The SAME member as the first two rows, refused by its own modelled `@pattern`
            // instead of by the lookup: another class, so the other rendering.
            case: "a profile name the member's own pattern does not admit, on a create",
            method: "PUT",
            uri: "/CreateInfrastructureConfiguration",
            body: create_body(
                "rendering-probe-row-4",
                "not a profile name",
                None,
                "rtok-4",
            ),
            message: Some(sentence_rendering(
                PROFILE_MEMBER,
                &format!("{PROFILE_MEMBER} must match pattern {PROFILE_NAME_PATTERN}"),
            )),
            submitted: "not a profile name".to_string(),
        },
        Row {
            case: "a profile name the member's own pattern does not admit, on an update",
            method: "PUT",
            uri: "/UpdateInfrastructureConfiguration",
            body: update_body("not a profile name", None, "rtok-5"),
            message: Some(sentence_rendering(
                PROFILE_MEMBER,
                &format!("{PROFILE_MEMBER} must match pattern {PROFILE_NAME_PATTERN}"),
            )),
            submitted: "not a profile name".to_string(),
        },
        Row {
            // A third operation and a third member: the only value the member admits is one a
            // previous page of that same listing handed back.
            case: "a page token this service did not issue, on a listing",
            method: "POST",
            uri: "/ListInfrastructureConfigurations",
            body: json!({ "nextToken": "not-a-token-this-service-issued" }),
            message: Some(sentence_rendering("nextToken", ABSENT_TOKEN_REQUIREMENT)),
            submitted: String::new(),
        },
        Row {
            // The control: the profile this account DOES hold is accepted, so the refusals
            // above are not what every row answers.
            case: "the instance profile this account does hold",
            method: "PUT",
            uri: "/CreateInfrastructureConfiguration",
            body: create_body("rendering-probe-row-7", HELD_PROFILE, None, "rtok-7"),
            message: None,
            submitted: HELD_PROFILE.to_string(),
        },
    ]
}

/// RULE: each refusal class states its own rendering, and both renderings hold at once in one
/// store — for the same member as well as for different members and operations.
#[tokio::test]
async fn each_invalid_parameter_class_states_the_rendering_it_is_recorded_in() {
    let router = emulator();
    stage_iam(&router).await;
    let held_topic = stage_topic(&router).await;

    // The configuration every update row replaces: created with the profile this account holds
    // and the topic Amazon SNS holds, so each refusal below is about the value its own request
    // carried.
    let (status, created, _) = call(
        &router,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&create_body(
            UPDATED_CONFIGURATION,
            HELD_PROFILE,
            Some(&held_topic),
            "rtok-setup",
        )),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the create must succeed, got {status} with {created}"
    );

    for row in rows() {
        let (status, answered, error_type) =
            call(&router, row.method, row.uri, Some(&row.body)).await;

        let Some(expected) = row.message.as_deref() else {
            assert_eq!(
                status, 200,
                "case {:?}: a value this service admits must be accepted, got {status} with \
                 {answered}",
                row.case
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {:?} on {}: expected HTTP 400, got {status} with {answered}",
            row.case, row.uri
        );
        let code = answered
            .get("__type")
            .and_then(Value::as_str)
            .map(shape_name)
            .unwrap_or_default();
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {:?} on {}: expected $.__type {INVALID_PARAMETER_VALUE:?}, got {code:?}",
            row.case, row.uri
        );
        assert_eq!(
            error_type, INVALID_PARAMETER_VALUE,
            "case {:?} on {}: expected x-amzn-errortype {INVALID_PARAMETER_VALUE:?}, got \
             {error_type:?}",
            row.case, row.uri
        );
        let message = answered
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {:?} on {}: expected the message {expected:?}, got {message:?}",
            row.case, row.uri
        );
        // The value the caller submitted is WITHHELD: the requirement is what the value had to
        // satisfy, not the one value that missed it.
        if !row.submitted.is_empty() {
            assert!(
                !message.contains(row.submitted.as_str()),
                "case {:?} on {}: expected the submitted value {:?} to be withheld, got \
                 {message:?}",
                row.case,
                row.uri,
                row.submitted
            );
        }
    }

    // And the store is as the setup left it: every refused row wrote nothing, so the
    // configuration the update rows targeted still reports the profile and the topic it was
    // created with.
    let (status, read_back, _) = call(
        &router,
        "GET",
        &format!(
            "/GetInfrastructureConfiguration?infrastructureConfigurationArn={}",
            configuration_arn(UPDATED_CONFIGURATION)
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the configuration must read back, got {status} with {read_back}"
    );
    let reported = read_back["infrastructureConfiguration"]["instanceProfileName"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        reported, HELD_PROFILE,
        "expected the stored profile {HELD_PROFILE:?}, got {reported:?}"
    );
    let reported_topic = read_back["infrastructureConfiguration"]["snsTopicArn"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        reported_topic, held_topic,
        "expected the stored topic {held_topic:?}, got {reported_topic:?}"
    );
}

/// RULE, read the way a CLIENT reads it: whichever rendering a refusal carries, the parameter it
/// names is recoverable from it by that rendering's own reading, so automation recovers WHICH
/// input was rejected without having seen the refusal before.
#[tokio::test]
async fn a_client_recovers_the_refused_member_from_either_rendering() {
    let router = emulator();
    stage_iam(&router).await;

    // (case, the request, the member its refusal names, the opening and separator a client
    // splits that rendering on)
    let rows: Vec<(&str, Value, &str, &str, &str)> = vec![
        (
            "the instance profile the account has to already hold",
            create_body("reading-row-0", ABSENT_PROFILE, None, "rdtok-0"),
            PROFILE_MEMBER,
            "Invalid parameter value for ",
            ": ",
        ),
        (
            "a value the member's own pattern does not admit",
            create_body("reading-row-1", "not a profile name", None, "rdtok-1"),
            PROFILE_MEMBER,
            "The value supplied for parameter '",
            "' is not valid. ",
        ),
    ];

    for (case, body, member, opening, separator) in rows {
        let (status, refused, _) = call(
            &router,
            "PUT",
            "/CreateInfrastructureConfiguration",
            Some(&body),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused}"
        );
        let message = refused
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let split = message
            .strip_prefix(opening)
            .and_then(|rest| rest.split_once(separator));
        let named = split.map(|(member, _)| member);
        assert_eq!(
            named,
            Some(member),
            "case {case:?}: expected the refusal to name {member:?} after {opening:?}, got \
             {named:?} from {message:?}"
        );
        let requirement = split.map(|(_, requirement)| requirement).unwrap_or_default();
        assert!(
            !requirement.is_empty() && !requirement.contains(opening),
            "case {case:?}: expected the requirement to follow the member, got {requirement:?} \
             in {message:?}"
        );
    }
}
