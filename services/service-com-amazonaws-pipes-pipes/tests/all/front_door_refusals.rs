// SPDX-License-Identifier: CC0-1.0

//! What this service's FRONT DOOR says about a request it refused, end to end over the
//! wire.
//!
//! A value outside a modelled constraint is refused before any handler runs, and the
//! sentence depends on WHERE the value travelled and WHICH class of constraint it broke —
//! never on which operation carried it:
//!
//! * a member in the JSON request BODY is reported by the clause the body-schema validator
//!   states for that class, in brackets: the regular expression and the string that did not
//!   match it for a `@pattern`, the value and both lengths for a `@length` maximum on a
//!   string, the property counts for one on a map, the bound and the submitted number for a
//!   `@range`, the submitted value and the whole modelled value set for a member outside the
//!   set its shape enumerates — wherever in the body that member sits, at the top level or
//!   nested inside a structure;
//! * a member carried OUTSIDE the body has no body-schema clause: a `@httpQuery` value that
//!   is EMPTY where the model requires at least one character never arrives as a parameter
//!   at all, and the refusal names the member alone;
//! * the pipe NAME a request MINTS is the one member the control plane validates itself, and
//!   it is reported as this service's own `ValidationErrorFields` document — in the
//!   exception's `message` AND in the modelled `fieldList` — naming the member as the control
//!   plane spells it; a name a request RESOLVES, and a filter argument that narrows a
//!   listing, are not graded at all and are answered by the lookup and the listing.
//!
//! Each table's rows span what the rule generalises over (which member, which operation,
//! the form and the length of the value — including values far past the 256 bytes the
//! framework's own violation echo stops at), and the status and error code are pinned with
//! every row. The harness is the one `pipe_lifecycle`, `pipe_tagging` and `pipe_update`
//! already own.
//!
//! One expression of this model is built out of LOOK-AROUND, which the engine the framework's
//! constraint walk compiles a `@pattern` with cannot read at all. The requirement is the
//! member's all the same, and the last two tables are that: a value the expression is not found
//! in is refused by the same clause as every other, and one it is found in is stored.

use serde_json::{json, Value};

use crate::pipe_bring_up::settled;
use crate::pipe_lifecycle::{
    call, call_raw_text, create, describe, minimal_body, reply_of, router, Reply, REGION,
};
use crate::pipe_tagging::{encode, pipe_arn, tag};
use crate::pipe_update::create_body;

const ROLE: &str = "arn:aws:iam::000000000000:role/pipes-role";
const SOURCE_SQS: &str = "arn:aws:sqs:us-west-2:000000000000:orders";
const SOURCE_KINESIS: &str = "arn:aws:kinesis:us-west-2:000000000000:stream/events";
const SOURCE_DDB: &str =
    "arn:aws:dynamodb:us-west-2:000000000000:table/orders/stream/2026-01-01T00:00:00.000";
const TARGET_LAMBDA: &str = "arn:aws:lambda:us-west-2:000000000000:function:handler";

/// The modelled `@pattern` of each member a row below gets wrong. Source:
/// `smithy_query(query="operation",operation="CreatePipe")` over
/// `services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json`
/// — `ArnOrUrl` (`Source`), `Arn` (`Target`), `RoleArn`, `KmsKeyIdentifier` and `PipeName`.
const ARN_OR_URL_PATTERN: &str = r"^smk://(([a-zA-Z0-9]|[a-zA-Z0-9][a-zA-Z0-9\-]*[a-zA-Z0-9])\.)*([A-Za-z0-9]|[A-Za-z0-9][A-Za-z0-9\-]*[A-Za-z0-9]):[0-9]{1,5}|arn:(aws[a-zA-Z0-9-]*):([a-zA-Z0-9\-]+):([a-z]{2,4}((-gov)|(-de)|(-iso([a-z]?)))?-[a-z]+(-\d{1})?)?:(\d{12})?:(.+)$";
const ARN_PATTERN: &str = r"^arn:(aws[a-zA-Z0-9-]*):([a-zA-Z0-9\-]+):([a-z]{2,4}((-gov)|(-de)|(-iso([a-z]?)))?-[a-z]+(-\d{1})?)?:(\d{12})?:(.+)$";
const ROLE_ARN_PATTERN: &str = r"^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z0-9+=,.@\-_/]+$";
const KMS_KEY_PATTERN: &str = r"^[a-zA-Z0-9_\-/:]*$";
const PIPE_NAME_PATTERN: &str = r"^[\.\-_A-Za-z0-9]+$";

/// The published maxima the length rows sit past. Source: the same model — `PipeDescription`
/// `@length(0, 512)`, `KmsKeyIdentifier` `@length(0, 2048)`, `TagMap` `@length(1, 50)`,
/// `InputTemplate` `@length(0, 8192)` (the member of both `PipeTargetParameters` and
/// `PipeEnrichmentParameters`).
const MAX_DESCRIPTION: usize = 512;
const MAX_KMS_KEY: usize = 2048;
const MAX_TAGS: usize = 50;
const MAX_INPUT_TEMPLATE: usize = 8192;

/// Assert that `reply` is a 400 `ValidationException` carrying exactly `message`.
fn assert_refused(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        (reply.status, reply.error_code.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {reply:?}"
    );
    assert_eq!(
        reply.message(),
        message,
        "case {case:?}: expected the message {message:?}, got {reply:?}"
    );
}

/// `n` distinct tags, `key0..key{n-1}` -> `value0..value{n-1}`.
fn generated_tags(n: usize) -> Value {
    let mut map = serde_json::Map::new();
    for index in 0..n {
        map.insert(format!("key{index}"), json!(format!("value{index}")));
    }
    Value::Object(map)
}

/// RULE: a BODY member whose value is outside its modelled `@pattern` is refused with the
/// bracketed clause naming the expression the model declares and the string the caller
/// submitted.
///
/// The rows differ along which member and so which expression (a source that may be an ARN
/// or a Kafka URL, a target ARN, a role ARN, a key identifier), and along the form of the
/// rejected value (a URL where an ARN was wanted, plain text, another service's identifier,
/// a value carrying characters the expression excludes).
#[tokio::test]
async fn a_body_member_outside_its_pattern_names_the_expression_and_the_value() {
    // (the case and pipe name, the member, the value sent, the modelled expression).
    let rows: Vec<(&str, &str, String, &str)> = vec![
        (
            "sourceasqueueurl",
            "Source",
            "https://127.0.0.1:36667/000000000000/orders".to_string(),
            ARN_OR_URL_PATTERN,
        ),
        (
            "sourceasplaintext",
            "Source",
            "orders".to_string(),
            ARN_OR_URL_PATTERN,
        ),
        (
            "targetnotanarn",
            "Target",
            "results".to_string(),
            ARN_PATTERN,
        ),
        (
            "rolenotarolearn",
            "RoleArn",
            "arn:aws:iam::000000000000:user/not-a-role".to_string(),
            ROLE_ARN_PATTERN,
        ),
        (
            "kmskeywithaspace",
            "KmsKeyIdentifier",
            "alias/pipes key".to_string(),
            KMS_KEY_PATTERN,
        ),
    ];

    for (case, member, value, pattern) in rows {
        let router = router();
        let mut body = minimal_body(SOURCE_SQS, TARGET_LAMBDA);
        body[member] = json!(value);
        let refused = create(&router, case, body).await;
        assert_refused(
            case,
            &refused,
            &format!(
                "[ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"]"
            ),
        );
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// RULE: a BODY member longer than its modelled `@length` maximum is refused with the
/// bracketed clause quoting the value the caller submitted, its length and that maximum —
/// whatever its length, including far past the 256 bytes the framework's own violation echo
/// stops at.
///
/// The rows differ along the member and so the maximum, and along how far past it the value
/// is (one character, hundreds of characters) and whether its characters are single-byte.
#[tokio::test]
async fn a_body_member_past_its_length_maximum_quotes_the_value_and_both_lengths() {
    // (the case and pipe name, the member, the value, the member's maximum).
    let rows: Vec<(&str, &str, String, usize)> = vec![
        (
            "descriptiononepast",
            "Description",
            "x".repeat(MAX_DESCRIPTION + 1),
            MAX_DESCRIPTION,
        ),
        (
            "descriptionfarpast",
            "Description",
            "d".repeat(MAX_DESCRIPTION + 88),
            MAX_DESCRIPTION,
        ),
        (
            // Unicode: `@length` counts CHARACTERS, so the length the clause states is the
            // character count and not the byte count.
            "descriptionunicode",
            "Description",
            "é".repeat(MAX_DESCRIPTION + 1),
            MAX_DESCRIPTION,
        ),
        (
            "kmskeyonepast",
            "KmsKeyIdentifier",
            "k".repeat(MAX_KMS_KEY + 1),
            MAX_KMS_KEY,
        ),
    ];

    for (case, member, value, maximum) in rows {
        let router = router();
        let mut body = minimal_body(SOURCE_SQS, TARGET_LAMBDA);
        body[member] = json!(value);
        let refused = create(&router, case, body).await;
        assert_refused(
            case,
            &refused,
            &format!(
                "[string \"{value}\" is too long (length: {}, maximum allowed: {maximum})]",
                value.chars().count()
            ),
        );
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// RULE: a BODY member that is a MAP carrying more entries than its modelled `@length`
/// maximum is refused with the bracketed clause stating the property counts — the same
/// clause whichever operation carried the map.
///
/// The rows differ along the operation (the create's `Tags` and the tagging layer's `tags`)
/// and along how many entries past the maximum the request carries.
#[tokio::test]
async fn a_body_map_past_its_entry_maximum_states_the_property_counts() {
    let live = "tagcountlive";
    for entries in [MAX_TAGS + 1, MAX_TAGS + 10] {
        let router = router();
        let created = create(&router, live, minimal_body(SOURCE_SQS, TARGET_LAMBDA)).await;
        assert_eq!(
            created.status, 200,
            "the fixture pipe must be created, got {created:?}"
        );

        let expected = format!(
            "[object has too many properties (found {entries} but schema requires at most \
             {MAX_TAGS})]"
        );
        let case = format!("createpipe-{entries}-tags");
        let refused = create(
            &router,
            "tagcountcreate",
            create_body(
                SOURCE_SQS,
                TARGET_LAMBDA,
                json!({"Tags": generated_tags(entries)}),
            ),
        )
        .await;
        assert_refused(&case, &refused, &expected);
        let described = describe(&router, "tagcountcreate").await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );

        let case = format!("tagresource-{entries}-tags");
        let refused = tag(&router, &pipe_arn(live), &generated_tags(entries)).await;
        assert_refused(&case, &refused, &expected);
        let described = describe(&router, live).await;
        assert_eq!(
            described.member("Tags"),
            &json!({}),
            "case {case:?}: a refused TagResource must have stored no tag, got {described:?}"
        );
    }
}

/// RULE: a body member longer than its modelled `@length` maximum is reported by that same
/// bracketed clause wherever it sits in the request body — a member nested inside a
/// structure breaks its own modelled constraint and is quoted the same way a top-level one
/// is, because the clause states the value and the class and not the path to it.
///
/// The rows differ along which nested member carries the value and so which maximum it
/// broke, which structure it sits in (the target's parameters, the enrichment's, a target's
/// own queue parameters), how far past the maximum the value is, and which operation
/// carried it: the clause is the same for `CreatePipe` and `UpdatePipe`.
#[tokio::test]
async fn a_nested_body_member_past_its_length_maximum_quotes_the_value_and_both_lengths() {
    // (the case, the body members leading to the member, the member, its maximum).
    let rows: Vec<(&str, &str, &str, usize)> = vec![
        (
            "targetinputtemplate",
            "TargetParameters",
            "InputTemplate",
            MAX_INPUT_TEMPLATE,
        ),
        (
            "enrichmentinputtemplate",
            "EnrichmentParameters",
            "InputTemplate",
            MAX_INPUT_TEMPLATE,
        ),
    ];

    for (case, structure, member, maximum) in rows {
        for past in [1usize, 97] {
            let router = router();
            // A template over its bound is still a template a caller WROTE, so the value
            // carries the text one does: the clause has to quote the whole of it.
            let value = format!("{{\"v\": \"{}\"}}", "a".repeat(maximum + past));
            let expected = format!(
                "[string \"{value}\" is too long (length: {}, maximum allowed: {maximum})]",
                value.chars().count()
            );

            let mut body = minimal_body(SOURCE_SQS, TARGET_LAMBDA);
            body[structure] = json!({ member: value });
            let refused = create(&router, case, body).await;
            assert_refused(&format!("CreatePipe {case} +{past}"), &refused, &expected);
            let described = describe(&router, case).await;
            assert_eq!(
                described.status, 404,
                "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
            );

            // The same clause from the OTHER operation that carries the member — and the
            // refusal changes nothing about the pipe it addressed.
            let live = format!("{case}live");
            let created = create(&router, &live, minimal_body(SOURCE_SQS, TARGET_LAMBDA)).await;
            assert_eq!(
                created.status, 200,
                "the fixture pipe must be created, got {created:?}"
            );
            let refused = call(
                &router,
                "PUT",
                &format!("/v1/pipes/{live}"),
                Some(json!({ "RoleArn": ROLE, structure: { member: value } })),
                REGION,
            )
            .await;
            assert_refused(&format!("UpdatePipe {case} +{past}"), &refused, &expected);
            let described = describe(&router, &live).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: a refused UpdatePipe must leave the pipe where it was, got \
                 {described:?}"
            );
            assert_eq!(
                described.body[structure].get(member),
                None,
                "case {case:?}: a refused UpdatePipe must store nothing it carried, got \
                 {described:?}"
            );
        }
    }

    // At the bound the request is accepted, so the rule is about the value being PAST the
    // maximum and not about the member being nested.
    let router = router();
    let mut body = minimal_body(SOURCE_SQS, TARGET_LAMBDA);
    body["TargetParameters"] = json!({ "InputTemplate": "t".repeat(MAX_INPUT_TEMPLATE) });
    let created = create(&router, "templateatthebound", body).await;
    assert_eq!(
        created.status, 200,
        "a template of {MAX_INPUT_TEMPLATE} characters is inside its bound, got {created:?}"
    );
}

/// The modelled `@pattern` of each member a row of the table below gets wrong, beside the
/// `@length` bounds the same values break. Source:
/// `smithy_query(query="shape",shape="CloudwatchLogGroupArn,EventBridgeEndpointId,PipeTargetEventBridgeEventBusParameters,ArnOrUrl")`
/// over
/// `services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json`
/// — `CloudwatchLogGroupArn` `@length(1, 1600)`, `EventBridgeEndpointId` `@length(1, 50)`,
/// `EventBridgeDetailType` `@length(1, 128)`, `ArnOrUrl` `@length(1, 1600)`.
const LOG_GROUP_ARN_PATTERN: &str = r"^(^arn:aws([a-z]|\-)*:logs:([a-z]{2,4}((-gov)|(-de)|(-iso([a-z]?)))?-[a-z]+(-\d{1})?):(\d{12}):log-group:[\.\-_/#A-Za-z0-9]{1,512}(:\*)?)$";
const ENDPOINT_ID_PATTERN: &str = r"^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$";
const MAX_LOG_GROUP_ARN: usize = 1600;
const MAX_ENDPOINT_ID: usize = 50;
const MIN_ENDPOINT_ID: usize = 1;
const MAX_DETAIL_TYPE: usize = 128;

/// `EventBridgeEventBusParameters$DetailType`'s own `@length` minimum
/// (`smithy_query(query="operation",operation="CreatePipe")` -> len 1..128): the member
/// declares no expression, so a value under this bound breaks that bound alone.
const MIN_DETAIL_TYPE: usize = 1;
const MAX_SOURCE: usize = 1600;

/// The modelled `@pattern` of `JsonPath`, the shape of the `Time` member of the same
/// target-parameters structure, and the `@length` maxima of the members a row below pairs
/// it with. Source:
/// `smithy_query(query="shape",shape="JsonPath,ArnOrJsonPath")` and the `CreatePipe` input
/// over
/// `services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json`
/// — `JsonPath` `@length(1, 256)`, `ArnOrJsonPath` `@length(1, 1600)` (the element shape of
/// `EventBridgeEventResourceList`).
const JSON_PATH_PATTERN: &str = r"^\$(\.[\w/_-]+(\[(\d+|\*)\])*)*$";
const RESOURCE_PATTERN: &str = r"^arn:(aws[a-zA-Z0-9-]*):([a-zA-Z0-9\-]+):([a-z]{2,4}((-gov)|(-de)|(-iso([a-z]?)))?-[a-z]+(-\d{1})?)?:(\d{12})?:(.+)|(\$(\.[\w/_-]+(\[(\d+|\*)\])*)*)$";
const MAX_RESOURCE: usize = 1600;
const MIN_RESOURCE: usize = 1;

/// The modelled `@pattern` of `OptionalArn`, the shape of the top-level `Enrichment` member:
/// the ARN of the resource that enriches an event, or nothing at all. Source:
/// `smithy_query(query="shape",shape="OptionalArn")` — `@length(0, 1600)` and this expression,
/// which is why an enrichment that is neither is reported by its expression alone.
const ENRICHMENT_PATTERN: &str = r"^$|arn:(aws[a-zA-Z0-9-]*):([a-zA-Z0-9\-]+):([a-z]{2,4}((-gov)|(-de)|(-iso([a-z]?)))?-[a-z]+(-\d{1})?)?:(\d{12})?:(.+)$";

/// A value the expression above does not admit: a path that does not open on the event's root.
const BAD_PATH: &str = "x";

/// The published minimum of every `BatchSize` member, from the `LimitMax10000` shape they
/// target (`@range(min: 1, max: 10000)`).
const MIN_BATCH_SIZE: i64 = 1;

/// The finding the body-schema validator states for a number under the minimum of the `@range`
/// its member's shape declares: the bound as the model writes it and the number as it was sent.
fn below_minimum(found: &str, min: i64) -> String {
    format!("numeric instance is lower than the required minimum (minimum: {min}, found: {found})")
}

/// The finding the body-schema validator states for a string past its `@length` maximum.
fn too_long(value: &str, max: usize) -> String {
    format!(
        "string \"{value}\" is too long (length: {}, maximum allowed: {max})",
        value.chars().count()
    )
}

/// The finding it states for a string under its `@length` minimum — the mirror of
/// [`too_long`], naming the minimum the value had to reach.
fn too_short(value: &str, min: usize) -> String {
    format!(
        "string \"{value}\" is too short (length: {}, required minimum: {min})",
        value.chars().count()
    )
}

/// The finding it states for a string outside its `@pattern`.
fn no_match(pattern: &str, value: &str) -> String {
    format!("ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"")
}

/// One row of the table below: a request whose values break SEVERAL modelled constraints,
/// and the findings the refusal has to list, in order.
struct ManyBroken {
    /// Also the pipe's name, so every row is independent.
    case: &'static str,
    source: String,
    /// The members merged into the request body, carrying the values that break the rules.
    body: Value,
    /// The findings the refusal states, in the order it states them.
    findings: Vec<String>,
}

/// RULE: a request that breaks SEVERAL modelled constraints is refused with one finding per
/// constraint inside the one pair of brackets, stated VALUE BY VALUE — every finding about one
/// value together — with the values in the order of the strictest bound each of them broke: a
/// value past a `@length` maximum, then one outside its `@pattern`, then one only under a
/// `@length` minimum. Within ONE value, which can break several of those at once, the findings
/// are the minimum it is under, then the expression it is outside, then the maximum it is
/// past.
///
/// The rows differ along which member carries the value and so which expression and which
/// bound (an ARN member bounded at 1600 characters, an endpoint id bounded at 50, a detail
/// type bounded at 128, the source member bounded at 1600, a list's elements bounded at 1600),
/// along where in the body the member sits (two structures down in the log configuration, two
/// down in the target parameters, an element of a list two down, at the top level), along which
/// classes one value breaks (a minimum and an expression, an expression and a maximum), along
/// how far past the bound the value is, and along whether the broken classes belong to one
/// member or to two — and, where they belong to two, along which bound each of the two broke,
/// so the same pair of members is stated in one order where the entry is over its maximum and
/// in the other where it is under its minimum. That two values of EQUAL rank are stated in the
/// order the walk takes them rather than in the order the body does is pinned by
/// [`the_findings_of_one_refusal_do_not_follow_the_order_the_body_states_the_values`].
#[tokio::test]
async fn the_findings_of_one_refusal_follow_the_order_the_walk_reaches_the_values() {
    let log_group_arn = format!(
        "arn:aws:logs:::log-group:{}",
        "g".repeat(MAX_LOG_GROUP_ARN + 1 - "arn:aws:logs:::log-group:".len())
    );
    let endpoint_id = "e".repeat(MAX_ENDPOINT_ID + 1);
    let far_past_endpoint_id = "endpoint".repeat(MAX_ENDPOINT_ID);
    let long_source = "orders".repeat(MAX_SOURCE);
    let long_detail_type = "d".repeat(MAX_DETAIL_TYPE + 1);
    // One character past the endpoint id's maximum and INSIDE the expression its member
    // declares, so that value's only finding is the maximum it is past.
    let long_well_formed_endpoint_id = format!(
        "{}.{}",
        "a".repeat(MAX_ENDPOINT_ID / 2),
        "b".repeat(MAX_ENDPOINT_ID - MAX_ENDPOINT_ID / 2)
    );
    let long_resource = format!(
        "arn:aws:sqs:us-west-2:000000000000:{}",
        "q".repeat(MAX_RESOURCE + 1 - "arn:aws:sqs:us-west-2:000000000000:".len())
    );
    // One character past its own maximum and INSIDE the expression its member declares, so
    // that value's only finding is the maximum it is past.
    let long_kms_key = "k".repeat(MAX_KMS_KEY + 1);

    let rows = vec![
        ManyBroken {
            // One value, past its maximum and outside its expression: the expression first.
            case: "loggrouparnpastitsmaximum",
            source: SOURCE_SQS.to_string(),
            body: json!({"LogConfiguration": {
                "Level": "INFO",
                "CloudwatchLogsLogDestination": {"LogGroupArn": log_group_arn},
            }}),
            findings: vec![
                no_match(LOG_GROUP_ARN_PATTERN, &log_group_arn),
                too_long(&log_group_arn, MAX_LOG_GROUP_ARN),
            ],
        },
        ManyBroken {
            case: "endpointidonepastitsmaximum",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {
                "EventBridgeEventBusParameters": {"EndpointId": endpoint_id},
            }}),
            findings: vec![
                no_match(ENDPOINT_ID_PATTERN, &endpoint_id),
                too_long(&endpoint_id, MAX_ENDPOINT_ID),
            ],
        },
        ManyBroken {
            case: "endpointidfarpastitsmaximum",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {
                "EventBridgeEventBusParameters": {"EndpointId": far_past_endpoint_id},
            }}),
            findings: vec![
                no_match(ENDPOINT_ID_PATTERN, &far_past_endpoint_id),
                too_long(&far_past_endpoint_id, MAX_ENDPOINT_ID),
            ],
        },
        ManyBroken {
            // A value UNDER its minimum is outside its expression too, and the minimum comes
            // first — the other side of the order the two rows above pin.
            case: "endpointidunderitsminimum",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {
                "EventBridgeEventBusParameters": {"EndpointId": ""},
            }}),
            findings: vec![
                too_short("", MIN_ENDPOINT_ID),
                no_match(ENDPOINT_ID_PATTERN, ""),
            ],
        },
        ManyBroken {
            // TWO members of one structure, each breaking a different class: the maximum the
            // detail type is over outranks the minimum the endpoint id is under, so it is
            // stated first and the endpoint id's own two findings follow together.
            case: "endpointidunderitsminimumbesidealongdetailtype",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {"EventBridgeEventBusParameters": {
                "DetailType": long_detail_type,
                "EndpointId": "",
            }}}),
            findings: vec![
                too_long(&long_detail_type, MAX_DETAIL_TYPE),
                too_short("", MIN_ENDPOINT_ID),
                no_match(ENDPOINT_ID_PATTERN, ""),
            ],
        },
        ManyBroken {
            // The other side of that pair: the detail type is EMPTY and its member declares no
            // expression to be outside of, so being under its minimum is the only thing wrong
            // with it — and it is stated BEFORE the endpoint id past its own maximum, which is
            // the order the walk reaches the two members in. (Where the empty value is also
            // outside its member's expression it is stated last instead, which
            // `emptyresourceentrybesideabadtimepath` pins.)
            case: "emptydetailtypebesidealongendpointid",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {"EventBridgeEventBusParameters": {
                "DetailType": "",
                "EndpointId": long_well_formed_endpoint_id,
            }}}),
            findings: vec![
                too_short("", MIN_DETAIL_TYPE),
                too_long(&long_well_formed_endpoint_id, MAX_ENDPOINT_ID),
            ],
        },
        ManyBroken {
            case: "sourcepastitsmaximum",
            source: long_source.clone(),
            body: json!({}),
            findings: vec![
                no_match(ARN_OR_URL_PATTERN, &long_source),
                too_long(&long_source, MAX_SOURCE),
            ],
        },
        ManyBroken {
            // TWO members of one structure, the one past its maximum and the other outside
            // its expression: the maximum outranks the expression.
            case: "longdetailtypebesideabadtimepath",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {"EventBridgeEventBusParameters": {
                "DetailType": long_detail_type,
                "Time": BAD_PATH,
            }}}),
            findings: vec![
                too_long(&long_detail_type, MAX_DETAIL_TYPE),
                no_match(JSON_PATH_PATTERN, BAD_PATH),
            ],
        },
        ManyBroken {
            // The same, with the value past its maximum an ELEMENT of a list two structures
            // down: where in the body a value sits decides nothing about where its finding is
            // stated.
            case: "longresourceentrybesideabadtimepath",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {"EventBridgeEventBusParameters": {
                "Resources": [long_resource],
                "Time": BAD_PATH,
            }}}),
            findings: vec![
                too_long(&long_resource, MAX_RESOURCE),
                no_match(JSON_PATH_PATTERN, BAD_PATH),
            ],
        },
        ManyBroken {
            // Across two TOP-LEVEL members: the key identifier past its maximum and the
            // enrichment outside its expression, the maximum first — though the walk reaches
            // the enrichment first, its member's name sorting ahead. (A top-level member and a
            // value inside the parameter structures is NOT this table's case: the top-level
            // finding hides the nested one, which
            // [`a_top_level_finding_hides_the_findings_about_nested_values`] pins.)
            case: "longkmskeybesideabadenrichment",
            source: SOURCE_SQS.to_string(),
            body: json!({
                "Enrichment": BAD_PATH,
                "KmsKeyIdentifier": long_kms_key,
            }),
            findings: vec![
                too_long(&long_kms_key, MAX_KMS_KEY),
                no_match(ENRICHMENT_PATTERN, BAD_PATH),
            ],
        },
        ManyBroken {
            // Across TWO target-parameter structures: the entry past its maximum is stated
            // before the path outside its expression, wherever in the body each of them sits.
            case: "badtimestamppathbesidealongresourceentry",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {
                "CloudWatchLogsParameters": {"Timestamp": BAD_PATH},
                "EventBridgeEventBusParameters": {"Resources": [long_resource.clone()]},
            }}),
            findings: vec![
                too_long(&long_resource, MAX_RESOURCE),
                no_match(JSON_PATH_PATTERN, BAD_PATH),
            ],
        },
        ManyBroken {
            // An EMPTY entry of that same list — under its minimum and outside its expression
            // both — is stated AFTER the path outside its expression, where the over-long
            // entry of the rows above is stated before it: the strictest bound each value
            // broke is what ranks the two values.
            case: "emptyresourceentrybesideabadtimepath",
            source: SOURCE_SQS.to_string(),
            body: json!({"TargetParameters": {"EventBridgeEventBusParameters": {
                "Resources": [""],
                "Time": BAD_PATH,
            }}}),
            findings: vec![
                no_match(JSON_PATH_PATTERN, BAD_PATH),
                too_short("", MIN_RESOURCE),
                no_match(RESOURCE_PATTERN, ""),
            ],
        },
        ManyBroken {
            // A NUMBER outside its `@range` beside a value outside its expression: the number
            // is stated first, as a value past a length maximum is — a bound broken by a
            // number ranks with a maximum and not with an expression.
            case: "batchsizeunderitsminimumbesideabadtimepath",
            source: SOURCE_SQS.to_string(),
            body: json!({
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": 0}},
                "TargetParameters": {"EventBridgeEventBusParameters": {"Time": BAD_PATH}},
            }),
            findings: vec![
                below_minimum("0", MIN_BATCH_SIZE),
                no_match(JSON_PATH_PATTERN, BAD_PATH),
            ],
        },
    ];

    for row in rows {
        let router = router();
        let refused = create(
            &router,
            row.case,
            create_body(&row.source, TARGET_LAMBDA, row.body.clone()),
        )
        .await;
        assert_refused(
            row.case,
            &refused,
            &format!("[{}]", row.findings.join(", ")),
        );
        let described = describe(&router, row.case).await;
        assert_eq!(
            described.status, 404,
            "case {:?}: a refused CreatePipe must have stored no pipe, got {described:?}",
            row.case
        );
    }

    // ONE member, two values, so the findings are told apart by the value alone: a key
    // identifier whose characters its expression admits but whose length is past the maximum
    // is reported by the length finding only, while the same length carrying a character the
    // expression excludes is reported by both findings, the expression first.
    let inside_the_expression = "k".repeat(MAX_KMS_KEY + 1);
    let outside_the_expression = format!("{} ", "k".repeat(MAX_KMS_KEY));
    for (case, value, findings) in [
        (
            "kmskeypastitsmaximum",
            inside_the_expression.clone(),
            vec![too_long(&inside_the_expression, MAX_KMS_KEY)],
        ),
        (
            "kmskeypastitsmaximumandoutsideitspattern",
            outside_the_expression.clone(),
            vec![
                no_match(KMS_KEY_PATTERN, &outside_the_expression),
                too_long(&outside_the_expression, MAX_KMS_KEY),
            ],
        ),
    ] {
        let router = router();
        let mut body = minimal_body(SOURCE_SQS, TARGET_LAMBDA);
        body["KmsKeyIdentifier"] = json!(value);
        let refused = create(&router, case, body).await;
        assert_refused(case, &refused, &format!("[{}]", findings.join(", ")));
    }
}

/// RULE: two values the class of their findings ranks ALIKE are stated in the order the walk
/// takes them — the members of one object by NAME — and not in the order the body happens to
/// state them: the same two values are reported in the same order whichever of them the
/// document declares first.
///
/// The two bodies carry exactly the same members, the same values and the same broken rule —
/// a detail type and an event-resource entry, each past its own `@length` maximum, so neither
/// outranks the other — and differ ONLY in which of the two the document declares first. The
/// body is sent as TEXT, because the order a JSON value is written back in is the build's
/// rather than this suite's (see `pipe_lifecycle::call_raw_text`).
#[tokio::test]
async fn the_findings_of_one_refusal_do_not_follow_the_order_the_body_states_the_values() {
    let long_detail_type = "d".repeat(MAX_DETAIL_TYPE + 1);
    let long_resource = format!(
        "arn:aws:sqs:us-west-2:000000000000:{}",
        "q".repeat(MAX_RESOURCE + 1 - "arn:aws:sqs:us-west-2:000000000000:".len())
    );
    // `detailType` before `resources`, whichever order the body states them in.
    let findings = [
        too_long(&long_detail_type, MAX_DETAIL_TYPE),
        too_long(&long_resource, MAX_RESOURCE),
    ];
    let body = |first: &str, second: &str| {
        format!(
            r#"{{"Source":"{SOURCE_SQS}","Target":"{TARGET_LAMBDA}",
                "RoleArn":"{ROLE}","TargetParameters":{{
                "EventBridgeEventBusParameters":{{{first},{second}}}}}}}"#
        )
    };
    let detail_type = format!(r#""DetailType":"{long_detail_type}""#);
    let resources = format!(r#""Resources":["{long_resource}"]"#);

    for (case, sent) in [
        ("detailtypestatedfirst", body(&detail_type, &resources)),
        ("resourcesstatedfirst", body(&resources, &detail_type)),
    ] {
        let router = router();
        let refused = reply_of(
            call_raw_text(
                &router,
                "POST",
                &format!("/v1/pipes/{case}"),
                Some(&sent),
                REGION,
            )
            .await,
        );
        assert_refused(case, &refused, &format!("[{}]", findings.join(", ")));
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// RULE: a `@httpQuery` value that is EMPTY where the model requires at least one
/// character never arrives as a parameter, so the refusal names that member alone — with
/// the modelled `ValidationException`, not the code the tagging layer answers a broken tag
/// rule with.
///
/// The rows differ along how many keys the call names and where the empty one sits among
/// them, so what is reported is the member rather than the position.
#[tokio::test]
async fn an_empty_query_value_names_the_member_alone() {
    let router = router();
    let name = "emptytagkey";
    let created = create(
        &router,
        name,
        create_body(
            SOURCE_SQS,
            TARGET_LAMBDA,
            json!({"Tags": {"env": "prod", "team": "core"}}),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );
    let arn = pipe_arn(name);

    // (the case, the keys the call names).
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("the-only-key", vec![""]),
        ("the-first-of-two", vec!["", "env"]),
        ("the-last-of-two", vec!["env", ""]),
        ("between-two-stored-keys", vec!["env", "", "team"]),
    ];

    for (case, keys) in rows {
        let query = keys
            .iter()
            .map(|key| format!("tagKeys={}", encode(key)))
            .collect::<Vec<_>>()
            .join("&");
        let refused = call(
            &router,
            "DELETE",
            &format!("/tags/{}?{query}", encode(&arn)),
            None,
            REGION,
        )
        .await;
        assert_refused(case, &refused, "[tagKeys]");

        // The refused call removed nothing: both tags are still there.
        let described = describe(&router, name).await;
        assert_eq!(
            described.member("Tags"),
            &json!({"env": "prod", "team": "core"}),
            "case {case:?}: a refused UntagResource must remove nothing, got {described:?}"
        );
    }

    // The same rule over the OTHER operation that carries query members with a minimum
    // length — so what decides the wording is where the value travelled and not which
    // operation carried it. Source: the `ListPipes` input in `OPERATIONS.md`
    // (`NamePrefix`, `SourcePrefix`, `TargetPrefix` and `NextToken` are each
    // `@length(min: 1)` and `@httpQuery`).
    for (parameter, member) in [
        ("NamePrefix", "namePrefix"),
        ("SourcePrefix", "sourcePrefix"),
        ("TargetPrefix", "targetPrefix"),
        ("NextToken", "nextToken"),
    ] {
        let refused = call(
            &router,
            "GET",
            &format!("/v1/pipes?{parameter}="),
            None,
            REGION,
        )
        .await;
        assert_refused(parameter, &refused, &format!("[{member}]"));
    }

    // A query value that IS there is not refused, so the rule is about the empty value.
    let listed = call(&router, "GET", "/v1/pipes?NamePrefix=empty", None, REGION).await;
    assert_eq!(
        listed.status, 200,
        "a non-empty query value must be accepted, got {listed:?}"
    );
}

/// RULE: the pipe NAME a request MINTS is graded against `PipeName`'s own rules, and a name
/// outside one of them is the control plane's OWN refusal: the `ValidationErrorFields`
/// document naming the member as the control plane spells it and stating the rule the name
/// broke, carried both in the exception's `message` and in the modelled `fieldList` —
/// whatever else the request got wrong.
///
/// A name a request RESOLVES is a different rule and has its own table in
/// `a_resolved_pipe_name_is_looked_up_rather_than_graded` below: the name of a pipe that
/// cannot exist is reported ABSENT.
///
/// The rows differ along which of the shape's rules the name breaks (the pattern, the length
/// maximum), along which character the pattern excludes and how far past the maximum the name
/// is, and along what else the request carries.
#[tokio::test]
async fn a_minted_pipe_name_outside_its_shape_is_reported_as_the_services_own_document() {
    // (the name sent, the sentence the control plane states for the rule it broke).
    let names: Vec<(String, String)> = ["bad@name", "bad~name", "bad!name", "bad$name", "bad,name"]
        .iter()
        .map(|name| {
            (
                (*name).to_string(),
                format!(
                    "Invalid pattern for pipe name. Pipe name should match pattern \
                     {PIPE_NAME_PATTERN}."
                ),
            )
        })
        .chain([MAX_PIPE_NAME + 1, MAX_PIPE_NAME + 73].map(|length| {
            (
                "n".repeat(length),
                format!(
                    "Invalid length for pipe name. Pipe name should be up to \
                     {MAX_PIPE_NAME} characters."
                ),
            )
        }))
        .collect();

    for (name, stated) in names {
        let router = router();
        let expected_message = format!(
            r#"{{"ValidationErrorFields":[{{"Name":"PipeName","Message":"{}"}}]}}"#,
            stated.replace('\\', r"\\")
        );
        // (the case, method, uri, body) of the one operation that MINTS the name it is given.
        let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
            (
                "CreatePipe",
                "POST",
                format!("/v1/pipes/{name}"),
                Some(minimal_body(SOURCE_SQS, TARGET_LAMBDA)),
            ),
            (
                // The name is read from the URI before the body is validated at all, so it
                // is what the refusal is about even when the body is wrong too.
                "CreatePipe with a bad body as well",
                "POST",
                format!("/v1/pipes/{name}"),
                Some(create_body(
                    "not-an-arn",
                    TARGET_LAMBDA,
                    json!({"Description": "x".repeat(MAX_DESCRIPTION + 1)}),
                )),
            ),
        ];

        for (operation, method, uri, body) in rows {
            let case = format!("{operation} {name:?}");
            let refused = call(&router, method, &uri, body, REGION).await;
            assert_refused(&case, &refused, &expected_message);
            assert_eq!(
                refused.member("fieldList"),
                &json!([{ "name": "PipeName", "message": stated }]),
                "case {case:?}: the fieldList must carry the same entry as the message, \
                 got {refused:?}"
            );
        }
    }
}

/// The published bound of `PipeName`. Source:
/// `smithy_query(query="shape",shape="PipeName")` over
/// `services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json`
/// — `@length(min: 1, max: 64)`.
const MAX_PIPE_NAME: usize = 64;

/// Every operation that ADDRESSES one pipe by the `Name` the URI carries and resolves it
/// against the store, as (the operation, its method, the path template around the name, the
/// body it carries). Source: `smithy_query(query="digest")` over the same model — the `@http`
/// binding of `DescribePipe`, `UpdatePipe`, `StartPipe`, `StopPipe` and `DeletePipe`.
/// `CreatePipe` carries the same label and is deliberately NOT here: it mints the name.
///
/// The last row is the write whose BODY would itself be refused, and belongs only to a name
/// the shape would never have admitted: such a name can name no stored pipe, so it is
/// reported absent whatever the body carries, while a name the shape DOES admit leaves the
/// body's own rules — which this service applies — to be reported first.
fn name_addressed_lookups(
    name: &str,
    outside_the_shape: bool,
) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let mut rows: Vec<(&'static str, &'static str, String, Option<Value>)> = vec![
        ("DescribePipe", "GET", format!("/v1/pipes/{name}"), None),
        (
            "UpdatePipe",
            "PUT",
            format!("/v1/pipes/{name}"),
            Some(json!({"RoleArn": ROLE})),
        ),
        (
            "StartPipe",
            "POST",
            format!("/v1/pipes/{name}/start"),
            None,
        ),
        ("StopPipe", "POST", format!("/v1/pipes/{name}/stop"), None),
        ("DeletePipe", "DELETE", format!("/v1/pipes/{name}"), None),
    ];
    if outside_the_shape {
        rows.push((
            "UpdatePipe with a bad body as well",
            "PUT",
            format!("/v1/pipes/{name}"),
            Some(json!({
                "RoleArn": ROLE,
                "Description": "x".repeat(MAX_DESCRIPTION + 1),
            })),
        ));
    }
    rows
}

/// RULE: an operation that RESOLVES a pipe by the name in its URI hands that name to the
/// lookup as it arrived instead of grading it against `PipeName`'s form, so a name no stored
/// pipe carries — including one the shape would never have admitted — is reported ABSENT:
/// HTTP 404 `NotFoundException` whose message is `Pipe <name> does not exist.` with the name
/// echoed as the request URI spelled it, percent escapes and all.
///
/// The rows differ along what puts the name outside the shape (past the published maximum by
/// one and by far more, each character the pattern excludes, a character carried as the
/// percent escape a client sends it as, both rules at once) and along which operation
/// resolved it — including, for a name the shape would never have admitted, the write whose
/// body is wrong too. A name INSIDE the shape that no pipe carries is a row as well, so what
/// the rule turns on is the pipe being absent and not the name's form.
#[tokio::test]
async fn a_resolved_pipe_name_is_looked_up_rather_than_graded() {
    // (the case, the name as the URI carries it, whether it is outside `PipeName`'s form).
    let names: Vec<(&str, String, bool)> = vec![
        ("one past the maximum", "p".repeat(MAX_PIPE_NAME + 1), true),
        ("far past the maximum", "q".repeat(MAX_PIPE_NAME + 97), true),
        (
            "a character outside the pattern",
            "gone@pipe".to_string(),
            true,
        ),
        ("another such character", "gone~pipe".to_string(), true),
        ("a third such character", "gone$pipe".to_string(), true),
        (
            // `!` is outside the unreserved set an SDK leaves alone in a path label, so a
            // client sends it escaped and the sentence echoes the escape.
            "a percent-escaped character outside the pattern",
            "gone%21pipe".to_string(),
            true,
        ),
        (
            "outside the pattern AND past the maximum",
            format!("{}@{}", "r".repeat(MAX_PIPE_NAME), "s".repeat(8)),
            true,
        ),
        (
            "inside the shape but absent",
            "absent.pipe_1-x".to_string(),
            false,
        ),
    ];

    let router = router();
    // A stored pipe, so the rows are answered by a store that holds something and not by an
    // empty one.
    let created = create(&router, "stored.pipe", minimal_body(SOURCE_SQS, TARGET_LAMBDA)).await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );

    for (why, name, outside_the_shape) in names {
        for (operation, method, uri, body) in name_addressed_lookups(&name, outside_the_shape) {
            let case = format!("{operation}: {why}");
            let answered = call(&router, method, &uri, body, REGION).await;
            assert_eq!(
                (answered.status, answered.error_code.as_str()),
                (404, "NotFoundException"),
                "case {case:?}: expected 404 NotFoundException for {name:?}, got {answered:?}"
            );
            assert_eq!(
                answered.message(),
                format!("Pipe {name} does not exist."),
                "case {case:?}: the message must echo the name the request carried, \
                 got {answered:?}"
            );
        }
    }

    // The pipe that IS there is still reachable by its own name, so the rows above report an
    // absent pipe rather than refusing every lookup.
    let described = describe(&router, "stored.pipe").await;
    assert_eq!(
        described.status, 200,
        "the stored pipe must still be readable, got {described:?}"
    );
}

/// RULE: a `ListPipes` filter argument is MATCHED against the stored pipes rather than graded
/// against the shape it targets, so a value no pipe can match — a prefix past `PipeName`'s
/// maximum, a prefix carrying characters a pipe name cannot, a state outside the modelled
/// enum — answers HTTP 200 carrying `Pipes: []` instead of a refusal.
///
/// The rows differ along which argument narrows the listing (the name prefix, the two state
/// filters, the source and target prefixes), along what puts the value outside its shape
/// (length past the maximum, a character the pattern excludes, a value the enum does not
/// name) and along whether the argument stands alone or beside others.
#[tokio::test]
async fn a_listing_filter_outside_its_shape_answers_an_empty_page() {
    let router = router();
    for name in ["listed.one", "listed-two"] {
        let created = create(&router, name, minimal_body(SOURCE_SQS, TARGET_LAMBDA)).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: the fixture pipe must be created, got {created:?}"
        );
    }

    // (the case, the query string). `SourcePrefix`/`TargetPrefix` target `ResourceArn`,
    // `@length(1, 1600)`; `DesiredState` targets `RequestedPipeState` (RUNNING | STOPPED) and
    // `CurrentState` targets `PipeState`. Source:
    // `smithy_query(query="operation",operation="ListPipes")`.
    let rows: Vec<(&str, String)> = vec![
        (
            "NamePrefix one past the maximum",
            format!("?NamePrefix={}", "l".repeat(MAX_PIPE_NAME + 1)),
        ),
        (
            "NamePrefix far past the maximum",
            format!("?NamePrefix={}", "listed".repeat(MAX_PIPE_NAME)),
        ),
        (
            "NamePrefix outside the pattern",
            "?NamePrefix=listed@one".to_string(),
        ),
        (
            "NamePrefix outside the pattern, matched literally",
            "?NamePrefix=listed.one~".to_string(),
        ),
        (
            "DesiredState outside the enum",
            "?DesiredState=PAUSED".to_string(),
        ),
        (
            "CurrentState outside the enum",
            "?CurrentState=ARCHIVED".to_string(),
        ),
        (
            "SourcePrefix past the maximum",
            format!("?SourcePrefix={}", "a".repeat(1601)),
        ),
        (
            "TargetPrefix past the maximum",
            format!("?TargetPrefix={}", "b".repeat(1601)),
        ),
        (
            "a filter outside its shape beside one inside it",
            "?NamePrefix=listed&DesiredState=HIBERNATED".to_string(),
        ),
        (
            "two filters outside their shapes",
            format!(
                "?NamePrefix={}&CurrentState=ARCHIVED",
                "l".repeat(MAX_PIPE_NAME + 2)
            ),
        ),
    ];

    for (case, query) in rows {
        let listed = call(&router, "GET", &format!("/v1/pipes{query}"), None, REGION).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected 200, got {listed:?}"
        );
        assert_eq!(
            listed.member("Pipes"),
            &json!([]),
            "case {case:?}: the answer must carry an empty Pipes, got {listed:?}"
        );
    }

    // A filter INSIDE its shape that matches still matches, so the rows above answer an empty
    // page because nothing matched and not because every filter is ignored.
    let listed = call(&router, "GET", "/v1/pipes?NamePrefix=listed.", None, REGION).await;
    assert_eq!(
        listed.member("Pipes").as_array().map(Vec::len),
        Some(1),
        "a prefix inside the shape must still select the pipe it names, got {listed:?}"
    );
}

/// One row of the numeric-range table: the source parameter a value is sent for, and the
/// `@range` its own shape declares.
struct Ranged {
    case: &'static str,
    /// The `Source` the parameters belong to, so the row at the BOUND is a configuration the
    /// pipe could be created with.
    source: &'static str,
    /// The `SourceParameters` member the parameters travel in.
    container: &'static str,
    /// The numeric member itself.
    member: &'static str,
    /// Its published bounds.
    min: i64,
    max: i64,
}

/// The `CreatePipe` body a numeric-range row sends: the three required members and one
/// source parameter carrying `value`.
///
/// A STREAM source cannot be configured without the position it reads from, so the row's
/// parameters carry it; a stream source batching past its default needs the batching window
/// the service requires beside it, so a row sending a `BatchSize` carries one too. The value
/// under test is the only thing outside its bound.
fn ranged_body(source: &str, container: &str, member: &str, value: i64) -> Value {
    let mut parameters = json!({ member: value });
    if container.ends_with("StreamParameters") && member != "StartingPosition" {
        parameters["StartingPosition"] = json!("LATEST");
        if member == "BatchSize" {
            parameters["MaximumBatchingWindowInSeconds"] = json!(1);
        }
    }
    let mut body = minimal_body(source, TARGET_LAMBDA);
    body["SourceParameters"] = json!({ container: parameters });
    body
}

/// RULE: a NUMBER in the request body outside the `@range` its member's shape declares is
/// refused with the bracketed clause the body-schema validator states for that class —
/// naming the bound the value broke and the number the caller submitted — whichever member
/// carried it, whichever structure the member sits in and whichever operation sent it; a
/// number AT either bound is inside the range and is not refused.
///
/// The rows differ along what the rule generalises over: which member and so which range
/// (`BatchSize`, `ParallelizationFactor`, a batching window, a record age, a retry count),
/// which structure it sits in (each source's own parameters), which bound the value broke
/// (below the minimum and above the maximum), and whether the range's minimum is one, zero
/// or negative — so the clause states the model's bound and not a sign.
///
/// The ranges are the model's own. Source:
/// `smithy_query(query="shape",shape="PipeSourceKinesisStreamParameters,PipeSourceDynamoDBStreamParameters,PipeSourceSqsQueueParameters")`
/// — `BatchSize` -> `LimitMax10000` `@range(1, 10000)`, `ParallelizationFactor` ->
/// `LimitMax10` `@range(1, 10)`, `MaximumBatchingWindowInSeconds` `@range(0, 300)`,
/// `MaximumRecordAgeInSeconds` `@range(-1, 604800)`, `MaximumRetryAttempts` ->
/// `MaximumRetryAttemptsESM` `@range(-1, 10000)`.
#[tokio::test]
async fn a_body_number_outside_its_range_states_the_bound_and_the_value() {
    let rows = [
        Ranged {
            case: "kinesisparallelizationfactor",
            source: SOURCE_KINESIS,
            container: "KinesisStreamParameters",
            member: "ParallelizationFactor",
            min: 1,
            max: 10,
        },
        Ranged {
            case: "kinesisbatchsize",
            source: SOURCE_KINESIS,
            container: "KinesisStreamParameters",
            member: "BatchSize",
            min: 1,
            max: 10_000,
        },
        Ranged {
            case: "kinesisrecordage",
            source: SOURCE_KINESIS,
            container: "KinesisStreamParameters",
            member: "MaximumRecordAgeInSeconds",
            min: -1,
            max: 604_800,
        },
        Ranged {
            case: "kinesisretryattempts",
            source: SOURCE_KINESIS,
            container: "KinesisStreamParameters",
            member: "MaximumRetryAttempts",
            min: -1,
            max: 10_000,
        },
        Ranged {
            case: "dynamodbparallelizationfactor",
            source: SOURCE_DDB,
            container: "DynamoDBStreamParameters",
            member: "ParallelizationFactor",
            min: 1,
            max: 10,
        },
        Ranged {
            case: "sqsbatchingwindow",
            source: SOURCE_SQS,
            container: "SqsQueueParameters",
            member: "MaximumBatchingWindowInSeconds",
            min: 0,
            max: 300,
        },
        Ranged {
            case: "sqsbatchsize",
            source: SOURCE_SQS,
            container: "SqsQueueParameters",
            member: "BatchSize",
            min: 1,
            max: 10_000,
        },
    ];

    for row in rows {
        let router = router();
        // One past each published bound: the clause states the bound the value broke.
        let below = row.min - 1;
        let case = format!("{}-below-the-minimum", row.case);
        let refused = create(
            &router,
            row.case,
            ranged_body(row.source, row.container, row.member, below),
        )
        .await;
        assert_refused(
            &case,
            &refused,
            &format!(
                "[numeric instance is lower than the required minimum (minimum: {}, found: \
                 {below})]",
                row.min
            ),
        );
        let described = describe(&router, row.case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );

        let above = row.max + 1;
        let case = format!("{}-above-the-maximum", row.case);
        let refused = create(
            &router,
            row.case,
            ranged_body(row.source, row.container, row.member, above),
        )
        .await;
        assert_refused(
            &case,
            &refused,
            &format!(
                "[numeric instance is greater than the required maximum (maximum: {}, found: \
                 {above})]",
                row.max
            ),
        );

        // AT each bound the value is inside the range, so the create is accepted: the rule
        // is about a number outside the range and not about the member carrying one.
        for (edge, value) in [("minimum", row.min), ("maximum", row.max)] {
            let name = format!("{}at{edge}", row.case);
            let accepted = create(
                &router,
                &name,
                ranged_body(row.source, row.container, row.member, value),
            )
            .await;
            assert_eq!(
                accepted.status,
                200,
                "case {name:?}: {value} is inside the range of {}, so the create must be \
                 accepted, got {accepted:?}",
                row.member
            );
        }
    }

    // The SAME clause from the other operation that carries these members, so what decides
    // the wording is the class of constraint and not the operation.
    let router = router();
    let live = "rangedlive";
    let mut body = minimal_body(SOURCE_KINESIS, TARGET_LAMBDA);
    body["SourceParameters"] = json!({
        "KinesisStreamParameters": {"StartingPosition": "LATEST", "ParallelizationFactor": 2},
    });
    let created = create(&router, live, body).await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );
    let refused = call(
        &router,
        "PUT",
        &format!("/v1/pipes/{live}"),
        Some(json!({
            "RoleArn": ROLE,
            "SourceParameters": {"KinesisStreamParameters": {"ParallelizationFactor": 0}},
        })),
        REGION,
    )
    .await;
    assert_refused(
        "UpdatePipe parallelizationfactor-below-the-minimum",
        &refused,
        "[numeric instance is lower than the required minimum (minimum: 1, found: 0)]",
    );
    let described = describe(&router, live).await;
    assert_eq!(
        described.member("SourceParameters")["KinesisStreamParameters"]["ParallelizationFactor"],
        json!(2),
        "a refused UpdatePipe must leave the stored configuration where it was, got \
         {described:?}"
    );
}

/// One row of the list-length table: the member that carries a list, how many elements the
/// request sends, the maximum its `@length` declares, and the body it travels in.
struct Listed {
    case: &'static str,
    /// The maximum the member's own list shape declares.
    max: usize,
    /// How many elements the request carries.
    sent: usize,
    /// The `Target` the body names, so the list's own container is the pipe's own target.
    target: &'static str,
    /// The create members the list travels in, built from `sent`.
    body: fn(usize) -> Value,
}

/// `n` Batch job dependencies, the element `BatchDependsOn` holds.
fn batch_dependencies(n: usize) -> Value {
    let elements: Vec<Value> = (0..n).map(|_| json!({"Type": "SEQUENTIAL"})).collect();
    json!({
        "TargetParameters": {
            "BatchJobParameters": {
                "JobDefinition": "orders:1",
                "JobName": "orders",
                "DependsOn": elements,
            },
        },
    })
}

/// `n` Amazon ECS placement strategies, the element `PlacementStrategies` holds.
fn placement_strategies(n: usize) -> Value {
    let elements: Vec<Value> = (0..n)
        .map(|_| json!({"Type": "spread", "Field": "attribute:ecs.availability-zone"}))
        .collect();
    json!({
        "TargetParameters": {
            "EcsTaskParameters": {
                "TaskDefinitionArn": "arn:aws:ecs:us-west-2:000000000000:task-definition/orders:1",
                "PlacementStrategy": elements,
            },
        },
    })
}

/// `n` Amazon ECS placement constraints, the element `PlacementConstraints` holds.
fn placement_constraints(n: usize) -> Value {
    let elements: Vec<Value> = (0..n)
        .map(|_| json!({"Type": "memberOf", "Expression": "attribute:ecs.os-type == linux"}))
        .collect();
    json!({
        "TargetParameters": {
            "EcsTaskParameters": {
                "TaskDefinitionArn": "arn:aws:ecs:us-west-2:000000000000:task-definition/orders:1",
                "PlacementConstraints": elements,
            },
        },
    })
}

/// `n` capacity provider strategy items, the element `CapacityProviderStrategy` holds.
fn capacity_providers(n: usize) -> Value {
    let elements: Vec<Value> = (0..n)
        .map(|_| json!({"capacityProvider": "orders-provider", "weight": 1}))
        .collect();
    json!({
        "TargetParameters": {
            "EcsTaskParameters": {
                "TaskDefinitionArn": "arn:aws:ecs:us-west-2:000000000000:task-definition/orders:1",
                "CapacityProviderStrategy": elements,
            },
        },
    })
}

/// `n` source filters, the element `FilterList` holds — the one list of this table that
/// travels in the SOURCE's parameters rather than the target's.
fn filters(n: usize) -> Value {
    let elements: Vec<Value> = (0..n)
        .map(|index| json!({"Pattern": format!("{{\"body\":{{\"kind\":[\"k{index}\"]}}}}")}))
        .collect();
    json!({"SourceParameters": {"FilterCriteria": {"Filters": elements}}})
}

/// RULE: a BODY member that is a LIST carrying more elements than its modelled `@length`
/// maximum is refused with the bracketed clause stating the two ELEMENT COUNTS — the
/// maximum the schema admits and the number the instance carried — and never as a string's
/// own length, however the walk renders the elements it held; a list AT its maximum is
/// inside the bound and is not refused.
///
/// The rows differ along what the rule generalises over: which member and so which maximum
/// (5, 6, 10, 20), whether the list sits in the source's parameters or the target's, the
/// kind of element it holds (a structure of one member, of two, of a required member), and
/// how far past the maximum the request goes (one element, several).
///
/// SOURCE of the maxima: `smithy_query(query="shape",shape="BatchDependsOn,PlacementStrategies,FilterList,PipeTargetEcsTaskParameters")`
/// over `smithy-model/com-amazonaws-pipes-pipes.json` — `BatchDependsOn` `@length(0, 20)`,
/// `PlacementStrategies` and `FilterList` `@length(0, 5)`, `PlacementConstraints`
/// `@length(0, 10)`, `CapacityProviderStrategy` `@length(0, 6)`.
#[tokio::test]
async fn a_body_list_past_its_element_maximum_states_the_element_counts() {
    const TARGET_BATCH: &str = "arn:aws:batch:us-west-2:000000000000:job-queue/orders";
    const TARGET_ECS: &str = "arn:aws:ecs:us-west-2:000000000000:cluster/orders";

    let rows = [
        Listed {
            case: "dependson",
            max: 20,
            sent: 21,
            target: TARGET_BATCH,
            body: batch_dependencies,
        },
        Listed {
            case: "dependsonfarpast",
            max: 20,
            sent: 25,
            target: TARGET_BATCH,
            body: batch_dependencies,
        },
        Listed {
            case: "placementstrategy",
            max: 5,
            sent: 6,
            target: TARGET_ECS,
            body: placement_strategies,
        },
        Listed {
            case: "placementconstraints",
            max: 10,
            sent: 11,
            target: TARGET_ECS,
            body: placement_constraints,
        },
        Listed {
            case: "capacityproviders",
            max: 6,
            sent: 8,
            target: TARGET_ECS,
            body: capacity_providers,
        },
        Listed {
            case: "filters",
            max: 5,
            sent: 6,
            target: TARGET_LAMBDA,
            body: filters,
        },
    ];

    for row in rows {
        let router = router();
        let refused = create(
            &router,
            row.case,
            create_body(SOURCE_SQS, row.target, (row.body)(row.sent)),
        )
        .await;
        assert_refused(
            row.case,
            &refused,
            &format!(
                "[array is too long: must have at most {} elements but instance has {} \
                 elements]",
                row.max, row.sent
            ),
        );
        let described = describe(&router, row.case).await;
        assert_eq!(
            described.status, 404,
            "case {:?}: a refused CreatePipe must have stored no pipe, got {described:?}",
            row.case
        );

        // AT the maximum the list is inside the bound, so the same request is accepted: the
        // rule is about a list past its maximum and not about the member carrying one.
        let name = format!("{}atmax", row.case);
        let accepted = create(
            &router,
            &name,
            create_body(SOURCE_SQS, row.target, (row.body)(row.max)),
        )
        .await;
        assert_eq!(
            accepted.status,
            200,
            "case {name:?}: {} elements is inside the maximum, so the create must be \
             accepted, got {accepted:?}",
            row.max
        );
    }
}

/// RULE: a request that satisfies every modelled constraint is NOT refused — the front door
/// above is what refuses one that does not, and it refuses nothing else. Asserted over the
/// members the rows above get wrong, each at the edge of what the model allows.
#[tokio::test]
async fn a_request_at_the_edge_of_every_constraint_is_accepted() {
    let router = router();
    let name = format!("edge.{}_-0", "n".repeat(10));
    let body = create_body(
        // The `smk://` branch of `ArnOrUrl`, which is the one an ARN-shaped pattern check
        // would wrongly refuse.
        "smk://b-1.broker.kafka.us-west-2.amazonaws.com:9092",
        TARGET_LAMBDA,
        json!({
            "Description": "d".repeat(MAX_DESCRIPTION),
            "KmsKeyIdentifier": "k".repeat(MAX_KMS_KEY),
            "Tags": generated_tags(MAX_TAGS),
            // A self-managed Kafka source reads one topic, which is the member its
            // parameters shape requires, so the request that must be accepted carries it.
            "SourceParameters": {"SelfManagedKafkaParameters": {"TopicName": "orders"}},
        }),
    );
    let created = create(&router, &name, body).await;
    assert_eq!(
        created.status, 200,
        "every value is inside its modelled bound, so the request must be accepted, \
         got {created:?}"
    );
    let described = describe(&router, &name).await;
    assert_eq!(
        described.string("Description"),
        "d".repeat(MAX_DESCRIPTION),
        "the accepted pipe must read back, got {described:?}"
    );
}

/// The whole value set of each enumerated type a row of the two enum tables below gets
/// wrong, in the order the type declares its members. Source:
/// `smithy_query(query="shape",shape="RequestedPipeState,LogLevel,S3OutputFormat,KinesisStreamStartPosition,OnPartialBatchItemFailureStreams,IncludeExecutionDataOption,PipeTargetInvocationType")`
/// over
/// `services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json`.
const REQUESTED_PIPE_STATE: &[&str] = &["RUNNING", "STOPPED"];
const LOG_LEVEL: &[&str] = &["OFF", "ERROR", "INFO", "TRACE"];
const S3_OUTPUT_FORMAT: &[&str] = &["json", "plain", "w3c"];
const KINESIS_START_POSITION: &[&str] = &["TRIM_HORIZON", "LATEST", "AT_TIMESTAMP"];
const ON_PARTIAL_BATCH_ITEM_FAILURE: &[&str] = &["AUTOMATIC_BISECT"];
const INCLUDE_EXECUTION_DATA_OPTION: &[&str] = &["ALL"];
const TARGET_INVOCATION_TYPE: &[&str] = &["REQUEST_RESPONSE", "FIRE_AND_FORGET"];

/// The message the front door states for a value outside the set its member's shape
/// enumerates: the value the caller submitted, then every value the model declares, each
/// double-quoted and joined by a bare comma, inside the brackets every body-schema finding
/// is carried in.
fn outside_the_enum(value: &str, permitted: &[&str]) -> String {
    let quoted: Vec<String> = permitted
        .iter()
        .map(|admitted| format!("\"{admitted}\""))
        .collect();
    format!(
        "[instance value (\"{value}\") not found in enum (possible values: [{}])]",
        quoted.join(",")
    )
}

/// One row of the enumerated-member tables: the body a request carries and the value the
/// finding has to state beside the member's modelled set.
struct Enumerated {
    /// Also the pipe's name, so every row is independent.
    case: &'static str,
    source: &'static str,
    /// The members merged into the request body, carrying the out-of-set value.
    body: fn() -> Value,
    value: &'static str,
    permitted: &'static [&'static str],
}

/// RULE: a BODY member whose value is outside the set its shape enumerates is refused with
/// the bracketed finding stating the value the caller submitted and the member's modelled
/// value set — every value double-quoted, comma-joined and in model order — and not with the
/// framework's own `validation error detected` sentence.
///
/// The rows differ along which enumerated type the member targets and so which set is
/// stated (two values, three, four, one), along where in the body the member sits (the top
/// level, one structure down, two down, an element of an enumerated list), along how the
/// submitted value misses the set (a word the type does not have, a member of the set in the
/// other case) and along which member of this model carries it.
#[tokio::test]
async fn a_body_member_outside_its_enum_states_the_value_and_the_modelled_set() {
    let rows: Vec<Enumerated> = vec![
        Enumerated {
            case: "desiredstate",
            source: SOURCE_SQS,
            body: || json!({"DesiredState": "PAUSED"}),
            value: "PAUSED",
            permitted: REQUESTED_PIPE_STATE,
        },
        Enumerated {
            // A value the set DOES hold, spelled in the other case: an enumerated type's
            // membership is exact, so this misses the set too.
            case: "desiredstatelowercase",
            source: SOURCE_SQS,
            body: || json!({"DesiredState": "running"}),
            value: "running",
            permitted: REQUESTED_PIPE_STATE,
        },
        Enumerated {
            case: "loglevel",
            source: SOURCE_SQS,
            body: || json!({"LogConfiguration": {"Level": "DEBUG"}}),
            value: "DEBUG",
            permitted: LOG_LEVEL,
        },
        Enumerated {
            // Two structures down, and a type whose own values are lower case.
            case: "s3outputformat",
            source: SOURCE_SQS,
            body: || {
                json!({"LogConfiguration": {
                    "Level": "INFO",
                    "S3LogDestination": {
                        "BucketName": "pipe-log-records",
                        "BucketOwner": "000000000000",
                        "OutputFormat": "JSON",
                    },
                }})
            },
            value: "JSON",
            permitted: S3_OUTPUT_FORMAT,
        },
        Enumerated {
            case: "startingposition",
            source: SOURCE_KINESIS,
            body: || {
                json!({"SourceParameters": {
                    "KinesisStreamParameters": {"StartingPosition": "AT_SEQUENCE_NUMBER"},
                }})
            },
            value: "AT_SEQUENCE_NUMBER",
            permitted: KINESIS_START_POSITION,
        },
        Enumerated {
            // A type with ONE value, so the set is stated as the single-entry list it is.
            case: "partialbatchfailure",
            source: SOURCE_KINESIS,
            body: || {
                json!({"SourceParameters": {"KinesisStreamParameters": {
                    "StartingPosition": "LATEST",
                    "OnPartialBatchItemFailure": "BISECT",
                }}})
            },
            value: "BISECT",
            permitted: ON_PARTIAL_BATCH_ITEM_FAILURE,
        },
        Enumerated {
            // An ELEMENT of an enumerated list: the element breaks the set its own shape
            // enumerates, and is stated the same way a member's whole value is.
            case: "includeexecutiondata",
            source: SOURCE_SQS,
            body: || {
                json!({"LogConfiguration": {"Level": "INFO", "IncludeExecutionData": ["PAYLOAD"]}})
            },
            value: "PAYLOAD",
            permitted: INCLUDE_EXECUTION_DATA_OPTION,
        },
        Enumerated {
            case: "invocationtype",
            source: SOURCE_SQS,
            body: || json!({"TargetParameters": {"LambdaFunctionParameters": {
                "InvocationType": "Event",
            }}}),
            value: "Event",
            permitted: TARGET_INVOCATION_TYPE,
        },
    ];

    for row in rows {
        let router = router();
        let refused = create(
            &router,
            row.case,
            create_body(row.source, TARGET_LAMBDA, (row.body)()),
        )
        .await;
        assert_refused(
            row.case,
            &refused,
            &outside_the_enum(row.value, row.permitted),
        );
        let described = describe(&router, row.case).await;
        assert_eq!(
            described.status, 404,
            "case {:?}: a refused CreatePipe must have stored no pipe, got {described:?}",
            row.case
        );
    }
}

/// RULE: the same finding is stated whichever operation carried the enumerated member, and a
/// refused request writes nothing — while a value the set DOES hold is accepted and read
/// back, so the rule is about membership and not about the member being sent.
///
/// The rows differ along which member `UpdatePipe` gets wrong and where it sits, and along
/// how the submitted value misses the set; the accepted half walks every value
/// `RequestedPipeState` declares.
#[tokio::test]
async fn an_enum_finding_is_the_same_whichever_operation_carried_the_member() {
    let rows: Vec<Enumerated> = vec![
        Enumerated {
            case: "updatedesiredstate",
            source: SOURCE_KINESIS,
            body: || json!({"DesiredState": "PAUSED"}),
            value: "PAUSED",
            permitted: REQUESTED_PIPE_STATE,
        },
        Enumerated {
            case: "updatedesiredstatestopping",
            source: SOURCE_KINESIS,
            body: || json!({"DesiredState": "STOPPING"}),
            value: "STOPPING",
            permitted: REQUESTED_PIPE_STATE,
        },
        Enumerated {
            case: "updatepartialbatchfailure",
            source: SOURCE_KINESIS,
            body: || {
                json!({"SourceParameters": {"KinesisStreamParameters": {
                    "OnPartialBatchItemFailure": "MANUAL_BISECT",
                }}})
            },
            value: "MANUAL_BISECT",
            permitted: ON_PARTIAL_BATCH_ITEM_FAILURE,
        },
    ];

    for row in rows {
        let router = router();
        let created = create(
            &router,
            row.case,
            create_body(
                row.source,
                TARGET_LAMBDA,
                json!({"SourceParameters": {
                    "KinesisStreamParameters": {"StartingPosition": "LATEST"},
                }}),
            ),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {:?}: the fixture pipe must be created, got {created:?}",
            row.case
        );

        let mut body = (row.body)();
        body["RoleArn"] = json!(ROLE);
        let refused = call(
            &router,
            "PUT",
            &format!("/v1/pipes/{}", row.case),
            Some(body),
            REGION,
        )
        .await;
        assert_refused(
            row.case,
            &refused,
            &outside_the_enum(row.value, row.permitted),
        );
        let described = describe(&router, row.case).await;
        assert_eq!(
            (described.status, described.string("DesiredState")),
            (200, "RUNNING".to_string()),
            "case {:?}: a refused UpdatePipe must leave the pipe where it was, got \
             {described:?}",
            row.case
        );
    }

    // Every value the set holds is accepted on the same member, over both operations.
    for state in REQUESTED_PIPE_STATE {
        let router = router();
        let name = format!("accepted{}", state.to_lowercase());
        let created = create(
            &router,
            &name,
            create_body(SOURCE_SQS, TARGET_LAMBDA, json!({"DesiredState": state})),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: {state:?} is a member of the set, so the create must be accepted, \
             got {created:?}"
        );
        // The pipe has to be at rest before another lifecycle call is made of it, and the
        // move the create owes is the clock's: wait for the pipe to come to rest rather
        // than for a span to pass.
        settled(&router, &name, &name).await;
        let updated = call(
            &router,
            "PUT",
            &format!("/v1/pipes/{name}"),
            Some(json!({"RoleArn": ROLE, "DesiredState": state})),
            REGION,
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {name:?}: {state:?} is a member of the set, so the update must be accepted, \
             got {updated:?}"
        );
        let described = describe(&router, &name).await;
        assert_eq!(
            (described.status, described.string("DesiredState")),
            (200, (*state).to_string()),
            "case {name:?}: the accepted state must read back, got {described:?}"
        );
    }
}

/// A secret ARN every alternative of every union this model declares admits: `SecretManagerArn`
/// asks for the ARN of a Secrets Manager secret
/// (`smithy_query(query="shape",shape="SecretManagerArn")`, `@pattern` and
/// `@length(min: 1, max: 1600)`), which is what each alternative carries.
const SECRET: &str = "arn:aws:secretsmanager:us-west-2:000000000000:secret:broker";

/// One row of the credentials table: a source whose parameters carry credentials, the member
/// its kind of source is configured by, the members that source type's own shape requires
/// beside them, how many alternatives the union at that position declares and the alternatives
/// it declares.
struct Credentials {
    case: &'static str,
    source: &'static str,
    member: &'static str,
    required: Value,
    alternatives: &'static [&'static str],
}

/// Every source whose parameters carry credentials, with the union each of them carries.
///
/// Source: the members of `PipeSourceParameters` in
/// `smithy-model/com-amazonaws-pipes-pipes.json` — an Amazon MQ broker's credentials are the
/// one-alternative `MQBrokerAccessCredentials`, an Amazon MSK cluster's the two-alternative
/// `MSKAccessCredentials` and a self-managed Kafka cluster's the four-alternative
/// `SelfManagedKafkaAccessConfigurationCredentials` — each beside the `@required` members of
/// its own source-parameters shape.
fn credentials_rows() -> Vec<Credentials> {
    vec![
        Credentials {
            case: "activemqbroker",
            source: "arn:aws:mq:us-west-2:000000000000:broker:orders:b-1",
            member: "ActiveMQBrokerParameters",
            required: json!({"QueueName": "orders"}),
            alternatives: &["BasicAuth"],
        },
        Credentials {
            case: "rabbitmqbroker",
            source: "arn:aws:mq:us-west-2:000000000000:broker:orders:b-2",
            member: "RabbitMQBrokerParameters",
            required: json!({"QueueName": "orders"}),
            alternatives: &["BasicAuth"],
        },
        Credentials {
            case: "managedstreamingkafka",
            source: "arn:aws:kafka:us-west-2:000000000000:cluster/orders/1",
            member: "ManagedStreamingKafkaParameters",
            required: json!({"TopicName": "orders"}),
            alternatives: &["SaslScram512Auth", "ClientCertificateTlsAuth"],
        },
        Credentials {
            case: "selfmanagedkafka",
            source: "smk://broker.example:9092",
            member: "SelfManagedKafkaParameters",
            required: json!({"TopicName": "orders"}),
            alternatives: &[
                "BasicAuth",
                "SaslScram512Auth",
                "SaslScram256Auth",
                "ClientCertificateTlsAuth",
            ],
        },
    ]
}

/// The clause the body-schema validator states for a value that is none of the alternatives a
/// union declares, as a whole refusal carrying nothing else.
fn no_alternative_matched(alternatives: usize) -> String {
    format!("[{}]", choice_finding(alternatives))
}

/// That same clause WITHOUT the brackets a whole refusal carries, written out here rather than
/// read off the crate: the fixed sentence of the class with the count of alternatives the value
/// was matched against. Bare, so a row can state it beside another finding.
fn choice_finding(alternatives: usize) -> String {
    format!("instance failed to match exactly one schema (matched 0 out of {alternatives})")
}

/// The `CreatePipe` body of one credentials row, carrying `credentials` under the source's own
/// parameters.
fn credentials_body(row: &Credentials, credentials: Value) -> Value {
    let mut parameters = row.required.clone();
    parameters["Credentials"] = credentials;
    json!({
        "Source": row.source,
        "Target": TARGET_LAMBDA,
        "RoleArn": ROLE,
        "DesiredState": "STOPPED",
        "SourceParameters": {row.member: parameters},
    })
}

/// RULE: a value at a member the model types as a UNION has to be exactly one of the
/// alternatives that union declares — an object naming ONE of them and carrying a value that
/// alternative's own shape admits — and a value that is none of them is refused 400
/// `ValidationException` with the clause the body-schema validator states for a choice, naming
/// how many alternatives the value was matched against, storing no pipe.
///
/// The rows span every union-valued position of a pipe's configuration (`credentials_rows`, so
/// every kind of source whose parameters carry credentials and all three of the unions they
/// carry, with one, two and four alternatives) crossed with every way a value can be none of
/// them: an alternative carrying text that is no secret ARN, one carrying an empty value, one
/// carrying a value past the published maximum, an object naming no alternative at all, one
/// naming two at once, and one naming a member the union does not declare.
#[tokio::test]
async fn credentials_that_are_no_alternative_of_their_union_are_refused() {
    let past_the_maximum = format!("{SECRET}{}", "s".repeat(1601 - SECRET.len()));
    for row in credentials_rows() {
        let names = row.alternatives[0];
        // (what the case reads by, the credentials the request carries)
        let mut refused: Vec<(String, Value)> = vec![
            (
                format!("{}textthatisnoarn", row.case),
                json!({ names: "not-an-arn" }),
            ),
            (format!("{}anemptyvalue", row.case), json!({ names: "" })),
            (
                format!("{}pastthepublishedmaximum", row.case),
                json!({ names: past_the_maximum }),
            ),
            (format!("{}noalternativeatall", row.case), json!({})),
            (
                format!("{}anundeclaredalternative", row.case),
                json!({"NoSuchAuth": SECRET}),
            ),
        ];
        // A union declaring ONE alternative has no second one to name beside it.
        if let [first, second, ..] = row.alternatives {
            refused.push((
                format!("{}twoalternativesatonce", row.case),
                json!({ *first: SECRET, *second: SECRET }),
            ));
        }

        for (case, credentials) in refused {
            let router = router();
            let answered = create(&router, &case, credentials_body(&row, credentials)).await;
            assert_refused(
                &case,
                &answered,
                &no_alternative_matched(row.alternatives.len()),
            );
            let described = describe(&router, &case).await;
            assert_eq!(
                described.status, 404,
                "case {case:?}: a refused CreatePipe must have stored no pipe, got \
                 {described:?}"
            );
        }
    }
}

/// RULE: the converse — credentials that ARE one alternative are accepted and read back as they
/// were written, for every union-valued position and every alternative each union declares.
#[tokio::test]
async fn credentials_that_are_one_alternative_are_accepted_and_read_back() {
    for row in credentials_rows() {
        for alternative in row.alternatives {
            let case = format!("{}{alternative}", row.case);
            let router = router();
            let accepted = create(
                &router,
                &case,
                credentials_body(&row, json!({ *alternative: SECRET })),
            )
            .await;
            assert_eq!(
                accepted.status, 200,
                "case {case:?}: credentials naming one alternative must be accepted, got \
                 {accepted:?}"
            );
            let described = settled(&router, &case, &case).await;
            assert_eq!(
                described.member("SourceParameters")[row.member]["Credentials"],
                json!({ *alternative: SECRET }),
                "case {case:?}: a read must report the credentials as they were written, got \
                 {:?}",
                described.member("SourceParameters")
            );
        }
    }
}

/// An MSK source ARN, for the ordering row whose two findings are about members of one
/// parameters object.
const SOURCE_MSK: &str = "arn:aws:kafka:us-west-2:000000000000:cluster/ledger/0a1b2c3d-4e5f";

/// The modelled `@pattern` of `ConsumerGroupID`, which targets `URI`. Source:
/// `smithy_query(query="shape",shape="PipeSourceManagedStreamingKafkaParameters")`.
const CONSUMER_GROUP_PATTERN: &str = r"^[a-zA-Z0-9-\/*:_+=.@-]*$";

/// The whole value set of the enumerated type the first ordering row gets wrong, in the order
/// the type declares its members. Source:
/// `smithy_query(query="shape",shape="MSKStartPosition")`.
const MSK_START_POSITION: &[&str] = &["TRIM_HORIZON", "LATEST"];

/// The finding the body-schema validator states for a value outside the set its member's shape
/// enumerates, WITHOUT the brackets a whole refusal carries, so a row can state it beside
/// another finding.
fn enum_finding(value: &str, permitted: &[&str]) -> String {
    let quoted: Vec<String> = permitted
        .iter()
        .map(|admitted| format!("\"{admitted}\""))
        .collect();
    format!(
        "instance value (\"{value}\") not found in enum (possible values: [{}])",
        quoted.join(",")
    )
}

/// The finding it states for a value outside its member's expression, likewise bare.
fn pattern_finding(pattern: &str, value: &str) -> String {
    format!("ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"")
}

/// One refused `CreatePipe` whose values broke two different constraint classes: the body it
/// carries and the two findings the refusal states, the enumerated one first.
struct FindingOrderRow {
    /// Also the pipe's name, so every row is independent.
    case: &'static str,
    source: &'static str,
    /// The members merged into the request body beside the required three.
    body: fn() -> Value,
    out_of_enum: String,
    out_of_pattern: String,
}

/// RULE: a value outside the set its type ENUMERATES is stated BEFORE a value stated only as
/// outside its `@pattern`, whichever of the two members the validating walk takes first.
///
/// The rows span three enumerated types and three patterned members, members one and two
/// structures down in the source, the log and the target halves of the request, and in every row
/// the PATTERNED member is the one the walk takes first — its path sorts ahead of the enumerated
/// member's — so what is asserted is the class order and not the walk's.
#[tokio::test]
async fn an_enumerated_value_is_stated_before_a_value_outside_its_expression() {
    let rows: Vec<FindingOrderRow> = vec![
        FindingOrderRow {
            // Two structures down, both findings about members of ONE parameters object:
            // `consumerGroupID` is the member the walk takes first.
            case: "mskconsumergroupandstartingposition",
            source: SOURCE_MSK,
            body: || {
                json!({"SourceParameters": {"ManagedStreamingKafkaParameters": {
                    "TopicName": "ledger",
                    "ConsumerGroupID": "ledger readers",
                    "StartingPosition": "NEWEST",
                }}})
            },
            out_of_enum: enum_finding("NEWEST", MSK_START_POSITION),
            out_of_pattern: pattern_finding(CONSUMER_GROUP_PATTERN, "ledger readers"),
        },
        FindingOrderRow {
            // A patterned member and an enumerated member of the SAME log configuration, one
            // structure down: `cloudwatchLogsLogDestination` is the member the walk takes
            // first. (A TOP-LEVEL patterned member beside a nested enumerated one is not this
            // table's case: the top-level finding hides the nested one, which
            // [`a_top_level_finding_hides_the_findings_about_nested_values`] pins.)
            case: "loggrouparnandloglevel",
            source: SOURCE_SQS,
            body: || {
                json!({
                    "LogConfiguration": {
                        "Level": "DEBUG",
                        "CloudwatchLogsLogDestination": {"LogGroupArn": BAD_PATH},
                    },
                })
            },
            out_of_enum: enum_finding("DEBUG", LOG_LEVEL),
            out_of_pattern: pattern_finding(LOG_GROUP_ARN_PATTERN, BAD_PATH),
        },
        FindingOrderRow {
            // Two structures down in the TARGET half of the request, the two findings about
            // members of two different parameters objects.
            case: "timepathandinvocationtype",
            source: SOURCE_SQS,
            body: || {
                json!({
                    "TargetParameters": {
                        "EventBridgeEventBusParameters": {"Time": BAD_PATH},
                        "LambdaFunctionParameters": {"InvocationType": "ASYNC"},
                    },
                })
            },
            out_of_enum: enum_finding("ASYNC", TARGET_INVOCATION_TYPE),
            out_of_pattern: pattern_finding(JSON_PATH_PATTERN, BAD_PATH),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let mut body = minimal_body(row.source, TARGET_LAMBDA);
        for (member, value) in (row.body)()
            .as_object()
            .expect("the extra members are an object")
        {
            body[member.clone()] = value.clone();
        }
        let refused = create(&router, case, body).await;
        assert_refused(
            case,
            &refused,
            &format!("[{}, {}]", row.out_of_enum, row.out_of_pattern),
        );
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// A self-managed Apache Kafka source, whose credentials carry the four-alternative union, so a
/// row below can state the choice with another count.
const SOURCE_SELF_MANAGED_KAFKA: &str = "smk://broker.example:9092";

/// The published maximum of every `BatchSize` member, from the `LimitMax10000` shape they target
/// (`smithy_query(query="shape",shape="PipeSourceManagedStreamingKafkaParameters")`,
/// `@range(min: 1, max: 10000)`). [`MIN_BATCH_SIZE`] is the other half.
const MAX_BATCH_SIZE: i64 = 10_000;

/// The finding the body-schema validator states for a number past the maximum of the `@range`
/// its member's shape declares — the mirror of [`below_minimum`].
fn above_maximum(found: &str, max: i64) -> String {
    format!(
        "numeric instance is greater than the required maximum (maximum: {max}, found: {found})"
    )
}

/// One refused `CreatePipe` that breaks the CHOICE a union-valued member is and a constraint on
/// one or more values besides: the body it carries, the count of alternatives the broken union
/// declares, and the findings stated after the choice.
struct ChoiceAndValues {
    /// Also the pipe's name, so every row is independent.
    case: &'static str,
    source: &'static str,
    /// The members merged into the request body beside the required three — the source
    /// parameters whose credentials are none of their union's alternatives among them.
    body: Value,
    /// How many alternatives the union at that position declares.
    alternatives: usize,
    /// The findings the refusal states AFTER the choice, in the order it states them.
    then: Vec<String>,
}

/// RULE: the verdict about a UNION-valued member — which of the alternatives the instance is —
/// is stated BEFORE every finding about a value judged against a constraint of its own,
/// whichever class that constraint belongs to and whichever of the two the validating walk
/// reaches first; the findings about the values keep their own order behind it.
///
/// The rows differ along the class the value beside the choice broke (a number under its
/// `@range` minimum, a number past that range's maximum, a value outside its `@pattern`, a value
/// outside the set its type enumerates, a value under its `@length` minimum that is outside its
/// expression too), along how many alternatives the broken union declares (two for an MSK
/// cluster's credentials, four for a self-managed cluster's), along where the other value sits
/// relative to the union — a member of the same parameters object whose name the walk takes
/// FIRST (`batchSize`, `consumerGroupID`) and one it takes after (`startingPosition`), and a
/// member in the target half of the request altogether — and along how many values break a rule
/// beside the choice.
#[tokio::test]
async fn a_failed_choice_is_stated_before_every_finding_about_a_value() {
    // The credentials every row sends: an alternative carrying text that is no secret ARN, so
    // the union matches none of its alternatives.
    let msk = json!({"ClientCertificateTlsAuth": "not-an-arn"});
    let self_managed = json!({"SaslScram256Auth": "not-an-arn"});
    let rows: Vec<ChoiceAndValues> = vec![
        ChoiceAndValues {
            // The recorded class: the number sits at `batchSize`, which the walk reaches before
            // `credentials`, and the choice is stated first all the same.
            case: "mskchoicebesideabatchsizeundertheminimum",
            source: SOURCE_MSK,
            body: json!({"SourceParameters": {"ManagedStreamingKafkaParameters": {
                "TopicName": "ledger",
                "BatchSize": 0,
                "Credentials": msk.clone(),
            }}}),
            alternatives: 2,
            then: vec![below_minimum("0", MIN_BATCH_SIZE)],
        },
        ChoiceAndValues {
            // The other bound of the same range.
            case: "mskchoicebesideabatchsizepastthemaximum",
            source: SOURCE_MSK,
            body: json!({"SourceParameters": {"ManagedStreamingKafkaParameters": {
                "TopicName": "ledger",
                "BatchSize": MAX_BATCH_SIZE + 1,
                "Credentials": msk.clone(),
            }}}),
            alternatives: 2,
            then: vec![above_maximum(&(MAX_BATCH_SIZE + 1).to_string(), MAX_BATCH_SIZE)],
        },
        ChoiceAndValues {
            // A value outside its expression, at a member the walk also reaches before
            // `credentials`.
            case: "mskchoicebesideaconsumergroupoutsideitspattern",
            source: SOURCE_MSK,
            body: json!({"SourceParameters": {"ManagedStreamingKafkaParameters": {
                "TopicName": "ledger",
                "ConsumerGroupID": "ledger readers",
                "Credentials": msk.clone(),
            }}}),
            alternatives: 2,
            then: vec![pattern_finding(CONSUMER_GROUP_PATTERN, "ledger readers")],
        },
        ChoiceAndValues {
            // A value outside the set its type enumerates, at a member the walk reaches AFTER
            // `credentials`: the choice is stated first in that direction too.
            case: "mskchoicebesideastartingpositionoutsideitsenum",
            source: SOURCE_MSK,
            body: json!({"SourceParameters": {"ManagedStreamingKafkaParameters": {
                "TopicName": "ledger",
                "StartingPosition": "NEWEST",
                "Credentials": msk.clone(),
            }}}),
            alternatives: 2,
            then: vec![enum_finding("NEWEST", MSK_START_POSITION)],
        },
        ChoiceAndValues {
            // TWO values beside the choice, of two different classes: the choice goes ahead of
            // both and the two keep the order they have without it.
            case: "mskchoicebesideabatchsizeandaconsumergroup",
            source: SOURCE_MSK,
            body: json!({"SourceParameters": {"ManagedStreamingKafkaParameters": {
                "TopicName": "ledger",
                "BatchSize": 0,
                "ConsumerGroupID": "ledger readers",
                "Credentials": msk.clone(),
            }}}),
            alternatives: 2,
            then: vec![
                below_minimum("0", MIN_BATCH_SIZE),
                pattern_finding(CONSUMER_GROUP_PATTERN, "ledger readers"),
            ],
        },
        ChoiceAndValues {
            // A value in the TARGET half of the request, under its `@length` minimum and
            // outside its expression both — the classes stated last of all — beside the choice.
            case: "mskchoicebesideanemptyendpointid",
            source: SOURCE_MSK,
            body: json!({
                "SourceParameters": {"ManagedStreamingKafkaParameters": {
                    "TopicName": "ledger",
                    "Credentials": msk.clone(),
                }},
                "TargetParameters": {"EventBridgeEventBusParameters": {"EndpointId": ""}},
            }),
            alternatives: 2,
            then: vec![
                too_short("", MIN_ENDPOINT_ID),
                pattern_finding(ENDPOINT_ID_PATTERN, ""),
            ],
        },
        ChoiceAndValues {
            // Another union at another position, declaring FOUR alternatives: the count is the
            // union's own and the order is the same.
            case: "selfmanagedkafkachoicebesideabatchsize",
            source: SOURCE_SELF_MANAGED_KAFKA,
            body: json!({"SourceParameters": {"SelfManagedKafkaParameters": {
                "TopicName": "ledger",
                "BatchSize": 0,
                "Credentials": self_managed.clone(),
            }}}),
            alternatives: 4,
            then: vec![below_minimum("0", MIN_BATCH_SIZE)],
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let refused = create(
            &router,
            case,
            create_body(row.source, TARGET_LAMBDA, row.body.clone()),
        )
        .await;
        let mut findings = vec![choice_finding(row.alternatives)];
        findings.extend(row.then.clone());
        assert_refused(case, &refused, &format!("[{}]", findings.join(", ")));
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// The credentials a row below carries at a union-valued member: an alternative carrying text
/// that is no secret ARN, so the union matches none of its alternatives.
fn no_alternative() -> Value {
    json!({"ClientCertificateTlsAuth": "not-an-arn"})
}

/// RULE: a value the body states at one of its TOP-LEVEL members that the request got wrong
/// HIDES every finding about a value nested inside one of the body's structures: the refusal
/// states the findings about the top-level values alone. A request whose values are all nested
/// is reported by every one of their findings.
///
/// The rows differ along the class the top-level value broke (its expression, a `@length`
/// maximum, a `@length` minimum), along the class of the nested finding that is hidden (an
/// expression, an enumerated set, a numeric range, the choice a union-valued member is), along
/// which half of the request the hidden finding sits in (the source, the target), and the last
/// row is the converse: nothing wrong at the top level, so both nested findings are stated.
#[tokio::test]
async fn a_top_level_finding_hides_the_findings_about_nested_values() {
    let long_kms_key = "k".repeat(MAX_KMS_KEY + 1);
    // (the case and pipe name, the source the body names, the members merged into it, the
    // findings the refusal states)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            // The recorded class: a top-level member outside its expression beside a path in
            // the target parameters outside its own.
            "badenrichmentbesideabadtimepath",
            SOURCE_SQS,
            json!({
                "Enrichment": BAD_PATH,
                "TargetParameters": {"EventBridgeEventBusParameters": {"Time": BAD_PATH}},
            }),
            vec![no_match(ENRICHMENT_PATTERN, BAD_PATH)],
        ),
        (
            // The hidden finding is about a value outside the set its type enumerates, in the
            // SOURCE half of the request.
            "badkmskeybesideabadstartingposition",
            SOURCE_MSK,
            json!({
                "KmsKeyIdentifier": "alias/pipes key",
                "SourceParameters": {"ManagedStreamingKafkaParameters": {
                    "TopicName": "ledger",
                    "StartingPosition": "NEWEST",
                }},
            }),
            vec![no_match(KMS_KEY_PATTERN, "alias/pipes key")],
        ),
        (
            // A top-level value past a `@length` maximum hides a number outside its `@range`.
            "longkmskeybesideabadbatchsize",
            SOURCE_SQS,
            json!({
                "KmsKeyIdentifier": long_kms_key,
                "SourceParameters": {"SqsQueueParameters": {"BatchSize": 0}},
            }),
            vec![too_long(&long_kms_key, MAX_KMS_KEY)],
        ),
        (
            // A top-level value UNDER its minimum hides the nested finding too — and the
            // minimum it is under is still stated after its expression (see
            // [`the_minimum_a_top_level_value_is_under_is_stated_last`]).
            "emptyrolearnbesideabadtimepath",
            SOURCE_SQS,
            json!({
                "RoleArn": "",
                "TargetParameters": {"EventBridgeEventBusParameters": {"Time": BAD_PATH}},
            }),
            vec![no_match(ROLE_ARN_PATTERN, ""), too_short("", MIN_ROLE_ARN)],
        ),
        (
            // The hidden finding is the CHOICE a union-valued member is: every union of this
            // model sits inside a parameters structure.
            "badenrichmentbesidecredentialsthatarenoalternative",
            SOURCE_MSK,
            json!({
                "Enrichment": BAD_PATH,
                "SourceParameters": {"ManagedStreamingKafkaParameters": {
                    "TopicName": "ledger",
                    "Credentials": no_alternative(),
                }},
            }),
            vec![no_match(ENRICHMENT_PATTERN, BAD_PATH)],
        ),
        (
            // The CONVERSE: nothing wrong at the top level, so both nested findings are
            // stated — the number outside its range first, as its class ranks.
            "badbatchsizebesideabadtimepath",
            SOURCE_MSK,
            json!({
                "SourceParameters": {"ManagedStreamingKafkaParameters": {
                    "TopicName": "ledger",
                    "BatchSize": 0,
                }},
                "TargetParameters": {"EventBridgeEventBusParameters": {"Time": BAD_PATH}},
            }),
            vec![
                below_minimum("0", MIN_BATCH_SIZE),
                no_match(JSON_PATH_PATTERN, BAD_PATH),
            ],
        ),
    ];

    for (case, source, body, findings) in rows {
        let router = router();
        let refused = create(&router, case, create_body(source, TARGET_LAMBDA, body)).await;
        assert_refused(case, &refused, &format!("[{}]", findings.join(", ")));
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// `RoleArn`'s, `Source`'s and `Target`'s own `@length` minimum, which every top-level member of
/// this input that declares one declares as the same bound. Source:
/// `smithy_query(query="operation",operation="CreatePipe")` — `RoleArn`, `ArnOrUrl` and `Arn`
/// are each `@length(1, 1600)`.
const MIN_ROLE_ARN: usize = 1;

/// `CloudwatchLogGroupArn`'s own `@length` minimum, for the nested contrast row. Source: the
/// same model (`@length(1, 1600)`).
const MIN_LOG_GROUP_ARN: usize = 1;

/// RULE: a value at a TOP-LEVEL member of the body that is EMPTY where its `@length` requires at
/// least one character is reported by two findings the refusal does NOT state together: the
/// expression the empty value is outside is stated where the values that broke a bound are
/// stated — so before a value whose only fault is its own expression — and the minimum the value
/// is under is stated after every other finding of the refusal. A value nested inside a
/// structure or a collection keeps both of its findings together, the minimum first.
///
/// The rows differ along which top-level member carries the empty value and so which expression
/// it is outside (the role ARN, the source, the target), along whether anything else about the
/// request is wrong, and the last two rows are the nested contrast — a value one and three
/// structures down, whose two findings stay together.
#[tokio::test]
async fn the_minimum_a_top_level_value_is_under_is_stated_last() {
    // (the case and pipe name, the members merged into the body, the findings in order)
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            // The recorded class: an empty top-level member beside another top-level member
            // outside its own expression — the empty value's expression first, the other's
            // second, the minimum last of the three.
            "emptyrolearnbesideabadenrichment",
            json!({"RoleArn": "", "Enrichment": BAD_PATH}),
            vec![
                no_match(ROLE_ARN_PATTERN, ""),
                no_match(ENRICHMENT_PATTERN, BAD_PATH),
                too_short("", MIN_ROLE_ARN),
            ],
        ),
        (
            "emptysourcebesideabadenrichment",
            json!({"Source": "", "Enrichment": BAD_PATH}),
            vec![
                no_match(ARN_OR_URL_PATTERN, ""),
                no_match(ENRICHMENT_PATTERN, BAD_PATH),
                too_short("", MIN_ROLE_ARN),
            ],
        ),
        (
            "emptytargetbesideabadenrichment",
            json!({"Target": "", "Enrichment": BAD_PATH}),
            vec![
                no_match(ARN_PATTERN, ""),
                no_match(ENRICHMENT_PATTERN, BAD_PATH),
                too_short("", MIN_ROLE_ARN),
            ],
        ),
        (
            // The empty value ALONE: its expression is still stated before the minimum.
            "emptyrolearn",
            json!({"RoleArn": ""}),
            vec![no_match(ROLE_ARN_PATTERN, ""), too_short("", MIN_ROLE_ARN)],
        ),
        (
            // The CONTRAST, two structures down: the minimum comes first and the two findings
            // about the value stay together.
            "emptydestinationloggrouparn",
            json!({"LogConfiguration": {
                "Level": "INFO",
                "CloudwatchLogsLogDestination": {"LogGroupArn": ""},
            }}),
            vec![
                too_short("", MIN_LOG_GROUP_ARN),
                no_match(LOG_GROUP_ARN_PATTERN, ""),
            ],
        ),
        (
            // The same at an ELEMENT of a list three structures down.
            "emptyeventresourceentry",
            json!({"TargetParameters": {"EventBridgeEventBusParameters": {
                "Resources": [""],
            }}}),
            vec![too_short("", MIN_RESOURCE), no_match(RESOURCE_PATTERN, "")],
        ),
    ];

    for (case, body, findings) in rows {
        let router = router();
        let refused = create(&router, case, create_body(SOURCE_SQS, TARGET_LAMBDA, body)).await;
        assert_refused(case, &refused, &format!("[{}]", findings.join(", ")));
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// The modelled `@pattern` of `EventBridgeEventSource` — the shape of the `Source` an event bus
/// target's parameters carry — written out here rather than read off the crate. Source:
/// `smithy_query(query="shape",shape="EventBridgeEventSource")`.
///
/// It is the one expression of this model built out of LOOK-AROUND (a look-ahead over the
/// characters its own class admits, and a negative look-ahead), which is why it is the class
/// this table is about.
const EVENT_SOURCE_PATTERN: &str =
    r"(?=[/\.\-_A-Za-z0-9]+)((?!aws\.).*)|(\$(\.[\w/_-]+(\[(\d+|\*)\])*)*)";

/// An event bus, so a pipe carrying an event bus target's parameters names the kind of target
/// those parameters configure and the accepted rows below are stored.
const TARGET_EVENT_BUS: &str = "arn:aws:events:us-west-2:000000000000:event-bus/default";

/// The `CreatePipe` body of one row: an event bus target configured with `source` and nothing
/// else, and a pipe the caller asks to rest so nothing it creates polls anything.
fn event_source_body(source: &str) -> Value {
    create_body(
        SOURCE_SQS,
        TARGET_EVENT_BUS,
        json!({
            "DesiredState": "STOPPED",
            "TargetParameters": {"EventBridgeEventBusParameters": {"Source": source}},
        }),
    )
}

/// RULE: a member's modelled `@pattern` is a requirement about the REQUEST wherever that member
/// sits, and whether the framework's own constraint engine can compile the expression is no part
/// of it — so a value the expression is NOT found in is refused 400 `ValidationException` with
/// the same clause every other expression of this model earns, quoting the expression and the
/// submitted value, and no pipe is stored.
///
/// The rows span what the rule generalises over for this expression: a value whose characters
/// are all outside the class the expression admits — a control character, a space, ASCII
/// punctuation, letters outside ASCII, a mix — and how long it is.
#[tokio::test]
async fn a_value_outside_an_expression_built_of_look_around_is_refused() {
    // (the case and pipe name, the value the target's `Source` carries)
    let rows: Vec<(&str, &str)> = vec![
        ("acontrolcharacter", "\u{1}"),
        ("twocontrolcharacters", "\u{1}\u{7}"),
        ("asinglespace", " "),
        ("asciipunctuation", "!!!"),
        ("punctuationandsymbols", "%#@ ~"),
        ("lettersoutsideascii", "日本語"),
        ("bracketsonly", "()"),
    ];

    for (case, source) in rows {
        let router = router();
        let refused = create(&router, case, event_source_body(source)).await;
        assert_refused(
            case,
            &refused,
            &format!(
                "[ECMA 262 regex \"{EVENT_SOURCE_PATTERN}\" does not match input string \
                 \"{source}\"]"
            ),
        );
        let described = describe(&router, case).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// RULE: the converse, which is the same reading of the same expression — a `@pattern` is a
/// SEARCH, so a value the expression is found ANYWHERE in is admitted and stored as sent, and a
/// read reports it back.
///
/// The rows span where in the value the expression is found (the whole value, its first
/// character, its last, the middle), which of its two branches finds it (the character class, the
/// JSON path), and the one case the unanchored search decides on its own: a value whose first
/// characters are the prefix the negative look-ahead excludes is still found one character in.
#[tokio::test]
async fn a_value_an_expression_built_of_look_around_is_found_in_is_stored() {
    // (the case and pipe name, the value the target's `Source` carries)
    let rows: Vec<(&str, &str)> = vec![
        ("anordinarysource", "emulator.pipes"),
        ("oneadmittedcharacter", "x"),
        ("admittedatthestart", "a!!!"),
        ("admittedattheend", "!!!a"),
        ("admittedinthemiddle", "!! a !!"),
        // The other branch: the path a target's `Source` is taken from the event by.
        ("ajsonpath", "$.body.source"),
        // The negative look-ahead excludes this prefix at the value's FIRST position only, and
        // the expression is searched rather than matched end to end, so it is found one
        // character in.
        ("thereservedprefix", "aws.partner"),
    ];

    for (case, source) in rows {
        let router = router();
        let created = create(&router, case, event_source_body(source)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreatePipe must accept the source {source:?}, got {created:?}"
        );
        let described = describe(&router, case).await;
        assert_eq!(
            described.member("TargetParameters")["EventBridgeEventBusParameters"]["Source"],
            json!(source),
            "case {case:?}: DescribePipe must report the source as sent, got {described:?}"
        );
    }
}
