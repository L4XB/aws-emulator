// SPDX-License-Identifier: CC0-1.0

//! What a paginated list of this service answers a `NextToken` it will not resume from.
//!
//! Two rules, each checked over a table that spans what it generalises over:
//!
//! * RULE: a `NextToken` the service's page-token decoder cannot read — a syntactically
//!   legal value the service never issued — is the DECODER's failure, not the operation's,
//!   so it is refused with that layer's own exception: HTTP 400 `ValidationException`,
//!   whose message names the operation the token was presented to and the wrapping schema
//!   the presented payload states (the leading 16 bits of the payload its first base64
//!   group spells, read as a signed value). It is never one of the model's own client
//!   errors, and no part of the token's text is echoed back.
//! * RULE: a value outside a member's modelled `@pattern` keeps the validation layer's
//!   envelope, with the expression quoted as the service PUBLISHES it for the member's
//!   SHAPE: the model's own text, the `^`/`$` pair it writes around the expression to demand
//!   a whole-value match included, except for the shapes this API publishes bare, whose
//!   clause drops that pair. The CHECK is still the model's pattern as written: every value
//!   below is refused.
//!
//! The rows of the first table differ in which paginated list was called and in what the
//! presented payload spells; those of the second in which operation and member carried the
//! value, and in which expression the member declares.
//!
//! Every case goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: FmrsService.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router, so nothing reaches into the state struct.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite signs for.
const SIGNED_REGION: &str = "us-west-2";

/// The code the page-token decoder's exception, and every other refusal decided before a
/// handler runs, travels under — not one of the shapes this service's model declares.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expression the modelled `NextToken` admits, as the model declares it:
/// `^[a-zA-Z0-9=_-]+$` (`smithy_query(query="shape",shape="NextToken")`). This API publishes
/// that character class bare, so a clause about it drops the anchor pair ([`published`]).
const DECLARED_NEXT_TOKEN_PATTERN: &str = "^[a-zA-Z0-9=_-]+$";

/// The expressions this API publishes WITHOUT the `^`/`$` pair the model wraps around them,
/// keyed by the expression since what a service publishes belongs to the SHAPE rather than to
/// one member targeting it. Every other expression is published as the model declares it, and
/// which of the two a shape takes cannot be read off the text — both are spelled `^…$` in the
/// model.
pub(crate) const PUBLISHED_UNANCHORED: &[&str] = &[DECLARED_NEXT_TOKEN_PATTERN];

/// The expression a clause quotes for a member whose model declares `declared`: as this
/// service PUBLISHES it for that member's shape — the model's own text, less the `^`/`$` pair
/// for the shapes of [`PUBLISHED_UNANCHORED`]. Written here as the textual inverse of that
/// wrapping over this suite's own list, independently of the service, so a row pins the
/// rendering rather than reading it back.
///
/// THE one copy for this crate's suites ([`crate::refusal_surface_rules`] reads it from here).
pub(crate) fn published(declared: &str) -> &str {
    if !PUBLISHED_UNANCHORED.contains(&declared) {
        return declared;
    }
    declared
        .strip_prefix('^')
        .and_then(|body| body.strip_suffix('$'))
        .unwrap_or(declared)
}

/// An activation key that satisfies `ActivationKey`'s modelled expression, so a row about
/// ANOTHER member of `CreateAgent` is refused for that member alone.
const WELL_FORMED_ACTIVATION_KEY: &str = "ABCDE-12345-FGHIJ-67890-KLMNO";

/// A router with just this service mounted on a fresh engine.
fn service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_datasync_fmrsservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the parsed response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("FmrsService.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDDATASYNCTEST/20260101/{SIGNED_REGION}\
                 /datasync/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A call that must succeed, returning its body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A required string member of a response body.
fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// The shape name a refusal body names itself by, with any namespace dropped.
fn shape_of(parsed: &Value) -> String {
    parsed["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// An Amazon S3 transfer location, created and returned by ARN.
async fn create_location(router: &MultiServiceRouter, bucket: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateLocationS3",
        json!({
            "S3BucketArn": format!("arn:aws:s3:::{bucket}"),
            "S3Config": { "BucketAccessRoleArn": "arn:aws:iam::000000000000:role/datasync" },
        }),
        case,
    )
    .await;
    string(&created, "LocationArn", case)
}

/// A task between two fresh locations, created and returned by ARN.
async fn create_task(router: &MultiServiceRouter, name: &str) -> String {
    let source = create_location(router, &format!("{name}-source"), name).await;
    let destination = create_location(router, &format!("{name}-destination"), name).await;
    let created = ok(
        router,
        "CreateTask",
        json!({
            "SourceLocationArn": source,
            "DestinationLocationArn": destination,
            "Name": name,
        }),
        name,
    )
    .await;
    string(&created, "TaskArn", name)
}

/// RULE: a `NextToken` the page-token decoder cannot read is refused as HTTP 400
/// `ValidationException` whose message names the operation it was presented to and the
/// wrapping schema the presented payload states.
///
/// The rows span every paginated list this service serves — the executions of a task, the
/// tasks, the locations and a resource's tag set — against tokens whose leading base64
/// group spells a positive schema, zero, a negative one and the all-ones one, and whose
/// lengths run from a single character to more than one group. Each token is inside the
/// member's modelled expression, so none of them is refused by the validation layer
/// instead.
#[tokio::test]
async fn an_unreadable_page_token_is_refused_as_the_decoders_own_exception() {
    let router = service();
    let tagged = create_location(&router, "token-refusals-tagged", "a resource's tag set").await;
    let task_arn = create_task(&router, "token-refusals").await;

    // (case, operation, what the request carries beside `NextToken`)
    let listings: [(&str, &str, Value); 4] = [
        (
            "the executions of one task",
            "ListTaskExecutions",
            json!({ "TaskArn": task_arn }),
        ),
        ("the account's tasks", "ListTasks", json!({})),
        ("the account's locations", "ListLocations", json!({})),
        (
            "a resource's tag set",
            "ListTagsForResource",
            json!({ "ResourceArn": tagged }),
        ),
    ];

    // (the token presented, the wrapping schema its payload states). Each value is the
    // leading 16 bits of the octets the token's first base64 group spells, read big-endian
    // and signed.
    let tokens: [(&str, i16); 6] = [
        ("c2Vx", 29541),
        ("c2VxdWVuY2U", 29541),
        ("AAAA", 0),
        ("zzzz", -12484),
        ("____", -1),
        ("0", -12288),
    ];

    for (listing, operation, request) in listings {
        for (token, schema) in tokens {
            let case = format!("{listing} resumed from {token:?}");
            let mut body = request.clone();
            body["NextToken"] = json!(token);
            let (status, parsed) = call(&router, operation, body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to answer 400, got {status} with {parsed}"
            );
            assert_eq!(
                shape_of(&parsed),
                VALIDATION_EXCEPTION,
                "case {case:?}: expected the page-token decoder's own exception from \
                 {operation}, got {parsed}"
            );
            assert_eq!(
                parsed["message"].as_str(),
                Some(
                    format!(
                        "Pagination token exception in operation '{operation}': invalid payload \
                         wrapping schema {schema}"
                    )
                    .as_str()
                ),
                "case {case:?}: wrong refusal wording from {operation}, got {parsed}"
            );
        }
    }
}

/// RULE, the other half of the one above: a token the service DID issue is still resumed
/// from, so the refusal is about a payload the decoder cannot read and not about every
/// token.
#[tokio::test]
async fn a_token_this_service_issued_is_still_resumed_from() {
    let case = "a token the service issued";
    let router = service();
    let first = create_location(&router, "issued-token-one", case).await;
    let second = create_location(&router, "issued-token-two", case).await;

    let page = ok(&router, "ListLocations", json!({ "MaxResults": 1 }), case).await;
    let token = string(&page, "NextToken", case);
    let next = ok(
        &router,
        "ListLocations",
        json!({ "MaxResults": 1, "NextToken": token }),
        case,
    )
    .await;
    let listed: Vec<String> = next["Locations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Locations array, got {next}"))
        .iter()
        .filter_map(|entry| entry["LocationArn"].as_str().map(ToString::to_string))
        .collect();
    assert_eq!(
        listed,
        vec![second],
        "case {case:?}: expected the page after {first} to hold the next location, got {next}"
    );
}

/// RULE: a value outside a member's modelled `@pattern` is refused with the validation
/// layer's envelope, quoting the expression as the service PUBLISHES it for the member's
/// SHAPE — the model's own text, the whole-value anchors included, less that pair for the
/// shapes this API publishes bare ([`PUBLISHED_UNANCHORED`]).
///
/// The rows differ along what the rule generalises over: which operation and member carried
/// the value (a pagination token of each paginated list, a key, an endpoint id, a name, a
/// subdirectory and a subnet ARN nested in a configuration structure), which expression that
/// member declares — a character class, a grouped repetition, a literal prefix and an ARN
/// grammar — and which of the two publication classes that expression falls in. Every
/// expression is the one the model declares for that member, cited beside it.
#[tokio::test]
async fn a_pattern_requirement_is_quoted_as_the_service_publishes_it() {
    let router = service();
    let tagged = create_location(&router, "pattern-refusals-tagged", "a resource's tag set").await;
    let account = engine::emulator_account_id();

    // (case, operation, body, the member path the clause names, the value it quotes, the
    // expression the clause states)
    let rows: [(&str, &str, Value, &str, &str, &str); 9] = [
        (
            "a pagination token of a task's executions",
            "ListTaskExecutions",
            json!({ "NextToken": "not/a+valid*token" }),
            "nextToken",
            "not/a+valid*token",
            DECLARED_NEXT_TOKEN_PATTERN,
        ),
        (
            "a pagination token holding a space",
            "ListTasks",
            json!({ "NextToken": "no spaces here" }),
            "nextToken",
            "no spaces here",
            DECLARED_NEXT_TOKEN_PATTERN,
        ),
        (
            "a pagination token holding a hash",
            "ListLocations",
            json!({ "NextToken": "token#1" }),
            "nextToken",
            "token#1",
            DECLARED_NEXT_TOKEN_PATTERN,
        ),
        (
            "a pagination token of a resource's tag set",
            "ListTagsForResource",
            json!({ "ResourceArn": &tagged, "NextToken": "token?2" }),
            "nextToken",
            "token?2",
            DECLARED_NEXT_TOKEN_PATTERN,
        ),
        (
            // `ActivationKey` is modelled `^[A-Z0-9]{5}(-[A-Z0-9]{5}){4}$`
            // (`smithy_query(query="shape",shape="ActivationKey")`).
            "an activation key of the wrong shape",
            "CreateAgent",
            json!({ "ActivationKey": "not-an-activation-key" }),
            "activationKey",
            "not-an-activation-key",
            "^[A-Z0-9]{5}(-[A-Z0-9]{5}){4}$",
        ),
        (
            // `VpcEndpointId` is modelled `^vpce-[0-9a-f]{17}$`
            // (`smithy_query(query="shape",shape="VpcEndpointId")`).
            "a VPC endpoint id of the wrong shape",
            "CreateAgent",
            json!({
                "ActivationKey": WELL_FORMED_ACTIVATION_KEY,
                "VpcEndpointId": "vpce-oops",
            }),
            "vpcEndpointId",
            "vpce-oops",
            "^vpce-[0-9a-f]{17}$",
        ),
        (
            // `AgentName` targets `TagValue`, modelled `^[a-zA-Z0-9\s+=._:@/-]+$`
            // (`smithy_query(query="shape",shape="TagValue")`).
            "an agent name holding a character the type does not admit",
            "CreateAgent",
            json!({
                "ActivationKey": WELL_FORMED_ACTIVATION_KEY,
                "AgentName": "bad!name",
            }),
            "agentName",
            "bad!name",
            "^[a-zA-Z0-9\\s+=._:@/-]+$",
        ),
        (
            // `NfsSubdirectory` is modelled `^[a-zA-Z0-9_\-\+\./\(\)\p{Zs}]+$`
            // (`smithy_query(query="shape",shape="NfsSubdirectory")`), which no empty value
            // matches; the other two required members carry values their own shapes admit.
            "the subdirectory of an NFS file server",
            "CreateLocationNfs",
            json!({
                "Subdirectory": "",
                "ServerHostname": "nfs.example.com",
                "OnPremConfig": {
                    "AgentArns": [format!(
                        "arn:aws:datasync:{SIGNED_REGION}:{account}:agent/agent-0123456789abcdef0"
                    )],
                },
            }),
            "subdirectory",
            "",
            "^[a-zA-Z0-9_\\-\\+\\./\\(\\)\\p{Zs}]+$",
        ),
        (
            // `Ec2SubnetArn`, nested in the required `Ec2Config`, is modelled
            // `^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):ec2:[a-z\-0-9]*:
            // [0-9]{12}:subnet/subnet-[a-f0-9]+$`
            // (`smithy_query(query="shape",shape="Ec2SubnetArn")`) — another vendor's ARN, so
            // it keeps this clause rather than earning this service's own DataSync-ARN
            // sentence.
            "the subnet of an EFS file system's mount target",
            "CreateLocationEfs",
            json!({
                "EfsFilesystemArn": format!(
                    "arn:aws:elasticfilesystem:{SIGNED_REGION}:{account}:file-system/fs-0123456789abcdef0"
                ),
                "Ec2Config": {
                    "SubnetArn": "not-an-arn",
                    "SecurityGroupArns": [format!(
                        "arn:aws:ec2:{SIGNED_REGION}:{account}:security-group/sg-0123456789abcdef0"
                    )],
                },
            }),
            "ec2Config.subnetArn",
            "not-an-arn",
            "^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):ec2:[a-z\\-0-9]*:[0-9]{12}:subnet/subnet-[a-f0-9]+$",
        ),
    ];

    for (case, operation, body, member_path, submitted, declared) in rows {
        let (status, parsed) = call(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} to answer 400, got {status} with {parsed}"
        );
        assert_eq!(
            shape_of(&parsed),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the validation layer's own refusal from {operation}, got \
             {parsed}"
        );
        let expected = format!(
            "1 validation error detected: Value '{submitted}' at '{member_path}' failed to \
             satisfy constraint: Member must satisfy regular expression pattern: {}",
            published(declared)
        );
        assert_eq!(
            parsed["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: wrong refusal wording from {operation}, got {parsed}"
        );
        let message = parsed["message"].as_str().unwrap_or_default();
        assert!(
            message.ends_with(published(declared))
                && declared.starts_with('^')
                && declared.ends_with('$')
                && message.ends_with(declared) != PUBLISHED_UNANCHORED.contains(&declared),
            "case {case:?}: the expression must be quoted as this service publishes it for the \
             member's shape — the model's {declared:?} less its anchor pair only for a shape \
             published bare — got {message:?}"
        );
    }
}
