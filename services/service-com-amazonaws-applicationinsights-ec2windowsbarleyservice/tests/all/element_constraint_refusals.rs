// SPDX-License-Identifier: CC0-1.0

//! How this endpoint reports a constraint its model declares on the ELEMENTS of a
//! collection member.
//!
//! RULE: such a constraint is reported against the collection MEMBER — the member path
//! without an element position and without the `member` step, with no rejected value
//! quoted and with every requirement the element shape declares nested inside
//! `Member must satisfy constraint: [ … ]` — so a caller is told what every element of
//! that member has to satisfy rather than which one element offended.
//!
//! Each table row names itself and carries the whole expected sentence, because the
//! sentence is what a client parses and asserts on. Every other clause the boundary
//! validator produces — one about a scalar member, one about the collection's own
//! `@length` — keeps its own member path, which the last two tests pin so the rewording
//! cannot leak past the elements it is about. NO clause reads the submitted value back,
//! and a clause about a scalar member quotes the expression the endpoint publishes for that
//! member's SHAPE — the model's `@pattern` without the pair of anchors written around it,
//! or the model's text as written for the shapes `src/service.rs` names as published that
//! way — while the nested set a grouped clause states quotes each requirement as the
//! element shape declares it.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// An EC2 instance ARN: a `ResourceList` element that satisfies every constraint
/// `ResourceARN` declares.
const INSTANCE_ARN: &str = "arn:aws:ec2:us-east-1:000000000000:instance/i-0123456789abcdef0";

/// The requirement set `ResourceList`'s elements have to satisfy, as the clause states
/// it: `ResourceARN` declares `@length` 1..1011 and this `@pattern`
/// (`smithy_query(query="shape",shape="ResourceList")`).
const RESOURCE_ARN_SET: &str = "Member must satisfy constraint: [\
     Member must have length less than or equal to 1011, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: \
     ^arn:aws(-\\w+)*:[\\w\\d-]+:([\\w\\d-]*)?:[\\w\\d_-]*([:/].+)*$]";

/// The requirement set `TagKeyList`'s elements have to satisfy: `TagKey` declares
/// `@length` 1..128 and this `@pattern`
/// (`smithy_query(query="shape",shape="TagKeyList")`).
const TAG_KEY_SET: &str = "Member must satisfy constraint: [\
     Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: \
     ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$]";

/// A router serving this service alone over a fresh engine, with request
/// authentication off so a suite signs nothing.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_applicationinsights_ec2windowsbarleyservice::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Call one operation and return its HTTP status plus its parsed JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("EC2WindowsBarleyService.{operation}"),
        )
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIAIOSFODNN7EXAMPLE/20260101/us-east-1/applicationinsights/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=not-verified",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a valid request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or_else(|e| {
            panic!(
                "{operation} answered a body that is not JSON ({e}): {}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The `__type` an awsJson error body names, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The message an error body carries, whichever casing the envelope used — in the same
/// order the suite beside this one reads it, so the two cannot disagree about a body.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Assert one constraint refusal whole: its status, its wire error code and its
/// sentence.
fn assert_refused(case: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got body {body:?}"
    );
    assert_eq!(
        error_message(body),
        expected,
        "case {case:?}: expected the sentence {expected:?}, got {:?}",
        error_message(body)
    );
}

/// A constraint broken by a collection's elements is reported at the collection member,
/// with the element shape's whole declared constraint set and no rejected value.
///
/// The rows span what the rule generalises over: which constraint the element broke
/// (`@pattern`, the `@length` minimum, the `@length` maximum), where the offending
/// element sits in the list, how many elements offend, how long the list is, and which
/// operation and which collection member it belongs to — `ResourceList` on two
/// operations, and `TagKeys`, whose element shape declares a different set.
#[tokio::test]
async fn an_element_constraint_is_reported_at_its_collection_member() {
    let router = router();

    // 1012 characters: one past `ResourceARN`'s declared maximum, and otherwise an ARN
    // the `@pattern` accepts, so what this row breaks is the length bound.
    let too_long = format!("{INSTANCE_ARN}{}", "a".repeat(1012 - INSTANCE_ARN.len()));
    assert_eq!(too_long.len(), 1012, "the over-long ARN is one past the bound");

    // (case, operation, the request to send, the member the clause is stated at, the
    // element shape's requirement set)
    let cases: &[(&str, &str, Value, &str, &str)] = &[
        (
            "one element that is not an ARN",
            "CreateComponent",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "ResourceList": ["not-an-arn"],
            }),
            "resourceList",
            RESOURCE_ARN_SET,
        ),
        (
            "a valid ARN first, a bad element second",
            "CreateComponent",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "ResourceList": [INSTANCE_ARN, "not-an-arn"],
            }),
            "resourceList",
            RESOURCE_ARN_SET,
        ),
        (
            "three elements, two of them bad",
            "CreateComponent",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "ResourceList": ["not-an-arn", INSTANCE_ARN, "nor-this-one"],
            }),
            "resourceList",
            RESOURCE_ARN_SET,
        ),
        (
            "an empty element: the length minimum",
            "CreateComponent",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "ResourceList": [""],
            }),
            "resourceList",
            RESOURCE_ARN_SET,
        ),
        (
            "an element one character past the length maximum",
            "CreateComponent",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "ResourceList": [too_long.as_str()],
            }),
            "resourceList",
            RESOURCE_ARN_SET,
        ),
        (
            "the same collection on another operation",
            "UpdateComponent",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "ResourceList": ["not-an-arn"],
            }),
            "resourceList",
            RESOURCE_ARN_SET,
        ),
        (
            "a collection whose element shape declares another set",
            "UntagResource",
            json!({ "ResourceARN": INSTANCE_ARN, "TagKeys": [""] }),
            "tagKeys",
            TAG_KEY_SET,
        ),
        (
            "that collection with a bad key after a good one",
            "UntagResource",
            json!({
                "ResourceARN": INSTANCE_ARN,
                "TagKeys": ["owner", "x".repeat(129)],
            }),
            "tagKeys",
            TAG_KEY_SET,
        ),
    ];

    for (case, operation, request, member, set) in cases {
        let (status, body) = call(&router, operation, request.clone()).await;
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: {set}"
        );
        assert_refused(case, status, &body, &expected);
    }
}

/// A clause about a SCALAR member names that member's own path and only the constraint
/// the value broke — and, like every other clause this endpoint states, none of the value
/// the request sent.
///
/// The rows are the scalar members of the operation the elements rule is reported
/// on, so one request cannot be rewritten by the other rule by accident.
#[tokio::test]
async fn a_scalar_members_clause_keeps_its_own_path_and_states_no_value() {
    let router = router();

    // (case, the request, the clause the refusal states)
    let cases: &[(&str, Value, &str)] = &[
        (
            "a component name the pattern rejects",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web tier!",
                "ResourceList": [INSTANCE_ARN],
            }),
            "Value at 'componentName' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: ^[\\d\\w\\-_\\.+]*$",
        ),
        (
            "a resource group name the pattern rejects",
            json!({
                "ResourceGroupName": "rg/slash",
                "ComponentName": "web-tier",
                "ResourceList": [INSTANCE_ARN],
            }),
            "Value at 'resourceGroupName' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: [a-zA-Z0-9\\.\\-_]*",
        ),
        (
            "a component name below the length minimum",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "",
                "ResourceList": [INSTANCE_ARN],
            }),
            "Value at 'componentName' failed to satisfy constraint: \
             Member must have length greater than or equal to 1",
        ),
    ];

    for (case, request, clause) in cases {
        let (status, body) = call(&router, "CreateComponent", request.clone()).await;
        let expected = format!("1 validation error detected: {clause}");
        assert_refused(case, status, &body, &expected);
    }
}

/// One request breaking a scalar member's constraint AND a collection element's earns
/// both clauses in one envelope: the elements clause once however many elements
/// offended, the scalar clause at its own member, and the count the envelope states is
/// the number of clauses.
#[tokio::test]
async fn a_scalar_clause_and_an_element_clause_share_one_envelope() {
    let router = router();
    let (status, body) = call(
        &router,
        "CreateComponent",
        json!({
            "ResourceGroupName": "rg",
            "ComponentName": "web tier!",
            "ResourceList": ["not-an-arn", "nor-this-one"],
        }),
    )
    .await;

    assert_eq!(
        status, 400,
        "a request breaking two constraints is refused, got {body:?}"
    );
    let message = error_message(&body);
    let (count, clauses) = message
        .split_once(" validation errors detected: ")
        .unwrap_or_else(|| panic!("expected the plural envelope, got {message:?}"));
    assert_eq!(count, "2", "expected two clauses, got {message:?}");

    let element_clause =
        format!("Value at 'resourceList' failed to satisfy constraint: {RESOURCE_ARN_SET}");
    let mut stated: Vec<&str> = clauses.split("; ").collect();
    stated.sort_unstable();
    let mut expected = vec![
        "Value at 'componentName' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: ^[\\d\\w\\-_\\.+]*$",
        element_clause.as_str(),
    ];
    expected.sort_unstable();
    assert_eq!(
        stated, expected,
        "expected both clauses once each, got {message:?}"
    );
}

/// A constraint on the COLLECTION ITSELF is not an element's: it keeps its own clause,
/// and a request whose elements all satisfy their shape earns no constraint refusal at
/// all.
#[tokio::test]
async fn a_collections_own_constraint_and_a_valid_list_are_left_alone() {
    let router = router();

    // The elements are all valid, so nothing about the list is refused: the request
    // reaches the handler, which refuses it for the application it names instead.
    let (status, body) = call(
        &router,
        "CreateComponent",
        json!({
            "ResourceGroupName": "rg",
            "ComponentName": "web-tier",
            "ResourceList": [INSTANCE_ARN],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a valid list reaches the handler, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "a valid list is not a constraint refusal, got {body:?}"
    );

    // `TagKeyList` carries its own `@length` 0..200
    // (`smithy_query(query="shape",shape="TagKeyList")`), so 201 valid keys break the
    // COLLECTION's bound and none of the elements' — one clause, at the same member,
    // stating the collection's own requirement.
    let keys: Vec<String> = (0..201).map(|index| format!("key-{index}")).collect();
    let (status, body) = call(
        &router,
        "UntagResource",
        json!({ "ResourceARN": INSTANCE_ARN, "TagKeys": keys }),
    )
    .await;
    assert_refused(
        "201 valid tag keys",
        status,
        &body,
        "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: \
         Member must have length less than or equal to 200",
    );
}

/// The values `Tier` admits, in the order the model declares them
/// (`smithy_query(query="shape",shape="Tier")`) — the set a refusal of an
/// unlisted tier states, and what every row below is checked against.
const TIER_VALUES: &[&str] = &[
    "CUSTOM",
    "DEFAULT",
    "DOT_NET_CORE",
    "DOT_NET_WORKER",
    "DOT_NET_WEB_TIER",
    "DOT_NET_WEB",
    "SQL_SERVER",
    "SQL_SERVER_ALWAYSON_AVAILABILITY_GROUP",
    "MYSQL",
    "POSTGRESQL",
    "JAVA_JMX",
    "ORACLE",
    "SAP_HANA_MULTI_NODE",
    "SAP_HANA_SINGLE_NODE",
    "SAP_HANA_HIGH_AVAILABILITY",
    "SAP_ASE_SINGLE_NODE",
    "SAP_ASE_HIGH_AVAILABILITY",
    "SQL_SERVER_FAILOVER_CLUSTER_INSTANCE",
    "SHAREPOINT",
    "ACTIVE_DIRECTORY",
    "SAP_NETWEAVER_STANDARD",
    "SAP_NETWEAVER_DISTRIBUTED",
    "SAP_NETWEAVER_HIGH_AVAILABILITY",
];

/// RULE: an ENUM constraint is reported like every other constraint of this
/// endpoint — at the member that broke it, with the whole value set the model
/// declares for that member nested in `Member must satisfy enum value set: [ … ]`
/// and NONE of the rejected value.
///
/// The rows span what the rule generalises over: a value that names nothing in
/// the set, a listed value in the wrong case, and a value that is a prefix of a
/// listed one — the member is `Tier`, whose set is the one above.
#[tokio::test]
async fn an_enum_constraint_is_reported_without_the_rejected_value() {
    let router = router();
    let opening = "1 validation error detected: Value at 'tier' failed to satisfy constraint: \
                   Member must satisfy enum value set: [";

    for tier in ["WEB_TIER_UNLISTED", "default", "SQL"] {
        let (status, body) = call(
            &router,
            "UpdateComponentConfiguration",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "Monitor": true,
                "Tier": tier,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {tier:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {tier:?}: expected ValidationException, got body {body:?}"
        );
        let message = error_message(&body);
        let listed = message
            .strip_prefix(opening)
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or_else(|| {
                panic!("case {tier:?}: expected the sentence {opening:?}…], got {message:?}")
            });
        let mut stated: Vec<&str> = listed.split(", ").collect();
        let mut declared: Vec<&str> = TIER_VALUES.to_vec();
        stated.sort_unstable();
        declared.sort_unstable();
        assert_eq!(
            stated, declared,
            "case {tier:?}: expected the model's whole value set, got {message:?}"
        );
        assert!(
            !message.contains(&format!("'{tier}'")),
            "case {tier:?}: the clause reads the rejected value back: {message:?}"
        );
    }
}

/// RULE: a constraint the model declares on a TAG is reported like every other
/// constraint of this endpoint — at the member that broke it, with the
/// requirement it broke and NONE of the submitted value — whichever operation
/// carried the tag.
///
/// The rows span what the rule generalises over: which member of a tag broke a
/// bound (`Tag$Key` `@length` 1..128, `Tag$Value` `@length` 0..256,
/// `smithy_query(query="shape",shape="Tag")`), which bound it broke (the
/// maximum, the minimum), where the offending tag sits in the list, and which
/// operation carried it.
#[tokio::test]
async fn a_tags_constraint_is_reported_without_the_rejected_value() {
    let router = router();
    let long_key = "k".repeat(129);
    let long_value = "v".repeat(257);

    // (case, operation, the request, the clause the refusal states)
    let cases: Vec<(&str, &str, Value, String)> = vec![
        (
            "a create whose tag key is one character past the maximum",
            "CreateApplication",
            json!({
                "ResourceGroupName": "rg",
                "Tags": [{ "Key": long_key, "Value": "owner" }],
            }),
            "Value at 'tags.1.member.key' failed to satisfy constraint: \
             Member must have length less than or equal to 128"
                .to_string(),
        ),
        (
            "a create whose tag value is one character past the maximum",
            "CreateApplication",
            json!({
                "ResourceGroupName": "rg",
                "Tags": [{ "Key": "owner", "Value": long_value }],
            }),
            "Value at 'tags.1.member.value' failed to satisfy constraint: \
             Member must have length less than or equal to 256"
                .to_string(),
        ),
        (
            "a tag write whose value is one character past the maximum",
            "TagResource",
            json!({
                "ResourceARN": INSTANCE_ARN,
                "Tags": [{ "Key": "owner", "Value": long_value }],
            }),
            "Value at 'tags.1.member.value' failed to satisfy constraint: \
             Member must have length less than or equal to 256"
                .to_string(),
        ),
        (
            "a tag write whose SECOND tag key is past the maximum",
            "TagResource",
            json!({
                "ResourceARN": INSTANCE_ARN,
                "Tags": [
                    { "Key": "owner", "Value": "team" },
                    { "Key": long_key, "Value": "team" },
                ],
            }),
            "Value at 'tags.2.member.key' failed to satisfy constraint: \
             Member must have length less than or equal to 128"
                .to_string(),
        ),
        (
            "a tag write whose key carries no text at all",
            "TagResource",
            json!({
                "ResourceARN": INSTANCE_ARN,
                "Tags": [{ "Key": "", "Value": "team" }],
            }),
            "Value at 'tags.1.member.key' failed to satisfy constraint: \
             Member must have length greater than or equal to 1"
                .to_string(),
        ),
    ];

    for (case, operation, request, clause) in cases {
        let (status, body) = call(&router, operation, request).await;
        let expected = format!("1 validation error detected: {clause}");
        assert_refused(case, status, &body, &expected);
        // The rejected value itself is nowhere in the sentence, and neither is
        // the byte-count marker the framework's own walk writes for a long one.
        for withheld in ["kkkkkkkk", "vvvvvvvv", " bytes]"] {
            assert!(
                !error_message(&body).contains(withheld),
                "case {case:?}: no clause reads {withheld:?} back, got {:?}",
                error_message(&body)
            );
        }
    }
}

/// The ARN expression `OpsItemSNSTopicArn`, `SNSNotificationArn`, `ResourceARN` and
/// `AmazonResourceName` all declare, as this endpoint publishes it — the model's text,
/// anchors included (`smithy_query(query="shape",shape="ResourceARN")`).
const ARN_EXPRESSION: &str = "^arn:aws(-\\w+)*:[\\w\\d-]+:([\\w\\d-]*)?:[\\w\\d_-]*([:/].+)*$";

/// The expression `TagKey` and `TagValue` both declare, as this endpoint publishes it — the
/// model's text, anchors included (`smithy_query(query="shape",shape="TagKey")`).
const TAG_EXPRESSION: &str = "^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$";

/// The expression `ComponentName` declares, as this endpoint publishes it: that model text
/// is an expression whose own branches are anchored with a whole-value pair written AROUND
/// it (`smithy_query(query="shape",shape="ComponentName")`), so what is published is the
/// expression inside that pair.
const COMPONENT_NAME_EXPRESSION: &str = "(?:^[\\d\\w\\-_\\.+]*$)|\
     (?:^arn:aws(-\\w+)*:[\\w\\d-]+:([\\w\\d-]*)?:[\\w\\d_-]*([:/].+)*$)";

/// RULE: a `@pattern` clause quotes the expression this endpoint PUBLISHES for the member's
/// shape — the model's text as written for the shapes `src/service.rs` lists as published
/// that way, and for every other shape the expression inside the whole-value `^`…`$` pair
/// the model wrote around it — whichever member, operation and binding carried the value,
/// and never a copy of the value itself.
///
/// The rows span what the rule generalises over: both renderings; several shapes of each
/// rendering (a character class, an ARN grammar, a tag grammar, an any-character class, a
/// dotted-id grammar, an alternation whose own branches are anchored); the same expression
/// reached through different members and operations (the ARN one through
/// `UpdateApplication$OpsItemSNSTopicArn` and `CreateApplication$SNSNotificationArn`, the tag
/// one through a tag's value and a tag's key on two operations); a member nested in a
/// structure and one nested in a list of structures; and how many clauses one request
/// earns.
#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_the_endpoint_publishes() {
    let router = router();

    // 38 characters, `ObservationId`'s declared length, with non-hexadecimal digits where the
    // expression demands them — so what this breaks is the `@pattern` alone.
    let malformed_observation = "o-zzzzzzzz-0000-0000-0000-000000000000";
    assert_eq!(
        malformed_observation.len(),
        38,
        "the malformed observation id is the declared length"
    );

    // (case, operation, the request, the clauses the refusal states, in order)
    let cases: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a renamed component whose name the pattern rejects",
            "UpdateComponent",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "NewComponentName": "web tier",
            }),
            vec![clause("newComponentName", "^[\\d\\w\\-_\\.+]*$")],
        ),
        (
            "an OpsItem topic that is not ARN-shaped",
            "UpdateApplication",
            json!({
                "ResourceGroupName": "rg",
                "OpsItemSNSTopicArn": "sns-topic-without-an-arn-form",
            }),
            vec![clause("opsItemSNSTopicArn", ARN_EXPRESSION)],
        ),
        (
            "a notification topic that is not ARN-shaped, on another operation",
            "CreateApplication",
            json!({
                "ResourceGroupName": "rg",
                "SNSNotificationArn": "notification-topic-no-arn",
            }),
            vec![clause("sNSNotificationArn", ARN_EXPRESSION)],
        ),
        (
            "a tag value carrying a character the tag grammar excludes",
            "CreateApplication",
            json!({
                "ResourceGroupName": "rg",
                "Tags": [{ "Key": "owner", "Value": "team%platform" }],
            }),
            vec![clause("tags.1.member.value", TAG_EXPRESSION)],
        ),
        (
            "a tag key carrying that character, on a tag write",
            "TagResource",
            json!({
                "ResourceARN": INSTANCE_ARN,
                "Tags": [{ "Key": "owner%team", "Value": "platform" }],
            }),
            vec![clause("tags.1.member.key", TAG_EXPRESSION)],
        ),
        (
            "a pagination token the any-character expression rejects",
            "ListComponents",
            json!({ "ResourceGroupName": "rg", "NextToken": "\n" }),
            vec![clause("nextToken", ".+")],
        ),
        (
            "a component configuration with no text at all",
            "UpdateComponentConfiguration",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "ComponentConfiguration": "",
            }),
            vec![
                "Value at 'componentConfiguration' failed to satisfy constraint: \
                 Member must have length greater than or equal to 1"
                    .to_string(),
                clause("componentConfiguration", "[\\S\\s]+"),
            ],
        ),
        (
            "an observation id of the right length the expression rejects",
            "DescribeObservation",
            json!({ "ObservationId": malformed_observation }),
            vec![clause(
                "observationId",
                "o-[0-9a-fA-F]{8}\\-[0-9a-fA-F]{4}\\-[0-9a-fA-F]{4}\\-\
                 [0-9a-fA-F]{4}\\-[0-9a-fA-F]{12}",
            )],
        ),
        (
            "a resource group name the pattern rejects",
            "ListComponents",
            json!({ "ResourceGroupName": "rg/slash" }),
            vec![clause("resourceGroupName", "[a-zA-Z0-9\\.\\-_]*")],
        ),
        (
            "a workload name the pattern rejects",
            "DescribeComponentConfigurationRecommendation",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web-tier",
                "Tier": "DEFAULT",
                "WorkloadName": "bad name",
            }),
            vec![clause("workloadName", "[a-zA-Z0-9\\.\\-_]*")],
        ),
        (
            "a component name whose shape anchors its own branches",
            "AddWorkload",
            json!({
                "ResourceGroupName": "rg",
                "ComponentName": "web tier",
                "WorkloadConfiguration": {
                    "WorkloadName": "payments",
                    "Tier": "DEFAULT",
                    "Configuration": "{}",
                },
            }),
            vec![clause("componentName", COMPONENT_NAME_EXPRESSION)],
        ),
    ];

    for (case, operation, request, clauses) in cases {
        let (status, body) = call(&router, operation, request).await;
        let count = clauses.len();
        let plural = if count == 1 { "error" } else { "errors" };
        let expected = format!(
            "{count} validation {plural} detected: {}",
            clauses.join("; ")
        );
        assert_refused(case, status, &body, &expected);
    }
}

/// The clause this endpoint states for a value its member's `@pattern` rejected:
/// `expression` is the expression the endpoint publishes for that member's shape.
fn clause(member: &str, expression: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {expression}"
    )
}

/// RULE: a clause names the member and the requirement it broke and reads NONE of the
/// submitted value back, and it quotes a `@pattern` as the endpoint publishes it — the
/// model's expression without the pair of anchors written around a whole-value pattern.
///
/// The rows span what the rule generalises over: the kind of the member (a string, an
/// integer), which constraint it broke (a `@range` ceiling, a `@length` floor, a
/// `@length` ceiling, a `@pattern`), the shape of what it submitted (empty, long,
/// numeric) and how many clauses one request earns — the paginated listings' own two
/// members, which every `List*` operation of this service takes.
#[tokio::test]
async fn a_clause_names_the_member_and_reads_no_value_back() {
    let router = router();

    // One past `PaginationToken`'s declared maximum of 1024
    // (`smithy_query(query="shape",shape="PaginationToken")`), and otherwise a value its
    // `@pattern` accepts, so what this row breaks is the length bound.
    let too_long = "q".repeat(1025);

    // (case, operation, the request, the clauses the refusal states, in order)
    let cases: &[(&str, &str, Value, &[&str])] = &[
        (
            "a page size above the modelled range",
            "ListComponents",
            json!({ "ResourceGroupName": "rg", "MaxResults": 41 }),
            &["Value at 'maxResults' failed to satisfy constraint: \
               Member must have value less than or equal to 40"],
        ),
        (
            "a page size below the modelled range",
            "ListApplications",
            json!({ "MaxResults": 0 }),
            &["Value at 'maxResults' failed to satisfy constraint: \
               Member must have value greater than or equal to 1"],
        ),
        (
            "a pagination token with no text at all",
            "ListComponents",
            json!({ "ResourceGroupName": "rg", "NextToken": "" }),
            &[
                "Value at 'nextToken' failed to satisfy constraint: \
                 Member must have length greater than or equal to 1",
                "Value at 'nextToken' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: .+",
            ],
        ),
        (
            "a pagination token one character past the length maximum",
            "ListComponents",
            json!({ "ResourceGroupName": "rg", "NextToken": too_long }),
            &["Value at 'nextToken' failed to satisfy constraint: \
               Member must have length less than or equal to 1024"],
        ),
    ];

    for (case, operation, request, clauses) in cases {
        let (status, body) = call(&router, operation, request.clone()).await;
        let count = clauses.len();
        let plural = if count == 1 { "error" } else { "errors" };
        let expected = format!(
            "{count} validation {plural} detected: {}",
            clauses.join("; ")
        );
        assert_refused(case, status, &body, &expected);
        assert!(
            !error_message(&body).contains(&format!("'{}'", "q".repeat(8))),
            "case {case:?}: no clause reads the submitted value back, got {:?}",
            error_message(&body)
        );
    }
}
