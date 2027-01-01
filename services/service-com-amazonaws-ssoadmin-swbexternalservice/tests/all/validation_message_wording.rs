// SPDX-License-Identifier: CC0-1.0

//! How a request this service's MODELLED CONSTRAINTS refuse is stated on the wire.
//!
//! The rule under test: a request that breaks a constraint the model declares is answered
//! `HTTP 400` `ValidationException` whose detail text — carried in the `Message` member,
//! which is how every error shape of this `awsJson1_1` model spells it — states ONE clause
//! per violation,
//!
//! ```text
//! Value of input '<member path>' failed to satisfy constraint: <requirement>
//! ```
//!
//! with several clauses joined by `"; "` and ordered by the MEMBER of the input they name, in
//! the order a table keyed on those members is walked — which is neither the input shape's
//! declaration order nor the order the request wrote them in; a member that broke several
//! constraints at once states its `@pattern` clause first; a request carrying a value past a
//! member's MAXIMUM length states that length alone, with no `@pattern` clause beside it for
//! that member or for any other; and a `@pattern` requirement is quoted as the service publishes
//! the expression — without the `^…$` pair the model wraps it in. The clause names the
//! member and the constraint it broke and does not quote the rejected value back.
//!
//! The table spans the class the rule generalises over rather than the one recorded
//! request: every constraint class the model puts on this service's inputs (`@pattern`,
//! `@length` at both bounds, `@range` at both published bounds, an enum value set, and an
//! absent `@required` member), the same member refused from several operations, operations
//! whose refusal names TWO members, a nested member inside a filter and inside a list, and
//! the same two members submitted in both body orders — which state the same message, because
//! the order is neither the request's nor the model's. Each quoted pattern is the member's
//! modelled one, named in the constant that holds it
//! (`smithy_query(query="operation",operation="DescribeInstance,DeleteInstance,ListTagsForResource,TagResource,ListInstances",model_path="services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json")`).
//!
//! A constraint broken by one ELEMENT of a LIST is the one violation stated somewhere other
//! than where the walk found it: the clause names the member the LIST sat at, with no element
//! position in the path, and requires the element shape's WHOLE declared constraint set nested
//! inside `Member must satisfy constraint: [ … ]` — the `@length` maximum, its minimum, then
//! the `@pattern`. The second table below asserts that over the lists of this service's
//! inputs, at the top level and nested inside a structure and inside another list's element,
//! with one offending element and with two, and with one element breaking two constraints.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so the boundary validator, the
//! service's own refusal wording and the `awsJson1_1` error envelope are all exercised
//! rather than bypassed. The harness is the one `ssoadmin_permission_sets.rs` owns.

use serde_json::{json, Value};

use crate::ssoadmin_permission_sets::{
    call, call_raw, error_code, router, TEST_REGION, UNKNOWN_INSTANCE_ARN,
};

/// The `InstanceArn` pattern, as the model declares it (`InstanceArn`, used by every
/// operation's `InstanceArn` member).
const INSTANCE_ARN_PATTERN: &str =
    r"arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}";

/// The `TaggableResourceArn` pattern, as the model declares it (`ListTagsForResource` /
/// `TagResource`'s `ResourceArn`).
const TAGGABLE_RESOURCE_ARN_PATTERN: &str = r"arn:aws(-[a-z]{1,5}){0,3}:sso::((:instance/(sso)?ins-[a-zA-Z0-9-.]{16})|(:permissionSet/(sso)?ins-[a-zA-Z0-9-.]{16}/ps-[a-zA-Z0-9-./]{16})|(\d{12}:application/(sso)?ins-[a-zA-Z0-9-.]{16}/apl-[a-zA-Z0-9]{16})|(\d{12}:trustedTokenIssuer/(sso)?ins-[a-zA-Z0-9-.]{16}/tti-[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}))";

/// The `Token` pattern, as the model declares it (every `NextToken` member).
const TOKEN_PATTERN: &str = r"[-a-zA-Z0-9+=/_]*";

/// A `ResourceArn` the `TaggableResourceArn` pattern admits, so a row can refuse a member
/// OTHER than the resource ARN.
const TAGGABLE_INSTANCE_ARN: &str = "arn:aws:sso:::instance/ssoins-0000000000000000";

/// A `PermissionSetArn` the model's pattern admits, so a row can refuse a member OTHER
/// than the permission set ARN.
const WELL_FORMED_PERMISSION_SET_ARN: &str =
    "arn:aws:sso:::permissionSet/ssoins-0000000000000000/ps-0000000000000000";

/// The `ManagedPolicyPath` pattern, as the model declares it
/// (`CustomerManagedPolicyReference`'s `Path`).
const MANAGED_POLICY_PATH_PATTERN: &str = r"((/[A-Za-z0-9\.,\+@=_-]+)*)/";

/// The `AccountId` pattern, as the model declares it (`ListApplicationsFilter`'s
/// `ApplicationAccount`).
const ACCOUNT_ID_PATTERN: &str = r"\d{12}";

/// One clause of a refusal, for the member at `path` and the requirement it broke.
fn clause(path: &str, requirement: &str) -> String {
    format!("Value of input '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement clause for a `@pattern`.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// One row: an operation, the exact request body to send, and the `Message` the refusal
/// must carry.
struct Case {
    label: &'static str,
    operation: &'static str,
    body: fn() -> String,
    message: fn() -> String,
}

/// The rows the rule is asserted over.
const CASES: &[Case] = &[
    Case {
        label: "a malformed InstanceArn on a read",
        operation: "DescribeInstance",
        body: || r#"{"InstanceArn":"arn:aws:sso:::instance/not-a-valid-id"}"#.to_owned(),
        message: || clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN)),
    },
    Case {
        // The same member, the same clause, from a DELETE: the wording belongs to the
        // service's validator, not to one operation.
        label: "a malformed InstanceArn on a delete",
        operation: "DeleteInstance",
        body: || r#"{"InstanceArn":"arn:aws:sso:::instance/not-a-valid-id"}"#.to_owned(),
        message: || clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN)),
    },
    Case {
        label: "a malformed InstanceArn in another partition's spelling",
        operation: "DescribeInstance",
        body: || r#"{"InstanceArn":"arn:aws-us-gov:sso:::instance/ssoins-000"}"#.to_owned(),
        message: || clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN)),
    },
    Case {
        // TWO members refused by one request: the clauses come in the order the TABLE keyed on
        // the members holds them, which puts `resourceArn` ahead of `instanceArn` though
        // `ListTagsForResourceRequest` declares `InstanceArn` first.
        label: "two malformed ARNs, the resource ARN written first",
        operation: "ListTagsForResource",
        body: || r#"{"ResourceArn":"not-an-arn","InstanceArn":"not-an-arn"}"#.to_owned(),
        message: || {
            format!(
                "{}; {}",
                clause(
                    "resourceArn",
                    &pattern_requirement(TAGGABLE_RESOURCE_ARN_PATTERN)
                ),
                clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN))
            )
        },
    },
    Case {
        // The SAME message from the same two members written the other way round: the order
        // is the table's, so the request's own order cannot change it.
        label: "two malformed ARNs, the instance ARN written first",
        operation: "ListTagsForResource",
        body: || r#"{"InstanceArn":"not-an-arn","ResourceArn":"not-an-arn"}"#.to_owned(),
        message: || {
            format!(
                "{}; {}",
                clause(
                    "resourceArn",
                    &pattern_requirement(TAGGABLE_RESOURCE_ARN_PATTERN)
                ),
                clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN))
            )
        },
    },
    Case {
        // A write refusing the same two members, with its own required members satisfied.
        label: "two malformed ARNs on a tag write",
        operation: "TagResource",
        body: || {
            r#"{"ResourceArn":"not-an-arn","InstanceArn":"not-an-arn","Tags":[{"Key":"k","Value":"v"}]}"#
                .to_owned()
        },
        message: || {
            format!(
                "{}; {}",
                clause(
                    "resourceArn",
                    &pattern_requirement(TAGGABLE_RESOURCE_ARN_PATTERN)
                ),
                clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN))
            )
        },
    },
    Case {
        // Two members of one request, both outside their pattern, one of them nested: the
        // table holds `instanceArn` ahead of the structure holding the other, so its clause
        // is stated first even though the nested member was written first.
        label: "two members outside their pattern, one of them nested",
        operation: "AttachCustomerManagedPolicyReferenceToPermissionSet",
        body: || {
            format!(
                r#"{{"CustomerManagedPolicyReference":{{"Name":"policy","Path":"engineering/"}},"InstanceArn":"not-an-arn","PermissionSetArn":"{WELL_FORMED_PERMISSION_SET_ARN}"}}"#
            )
        },
        message: || {
            format!(
                "{}; {}",
                clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN)),
                clause(
                    "customerManagedPolicyReference.path",
                    &pattern_requirement(MANAGED_POLICY_PATH_PATTERN)
                )
            )
        },
    },
    Case {
        // The same two members with the nested one written second: the same message.
        label: "two members outside their pattern, the nested one written second",
        operation: "AttachCustomerManagedPolicyReferenceToPermissionSet",
        body: || {
            format!(
                r#"{{"InstanceArn":"not-an-arn","PermissionSetArn":"{WELL_FORMED_PERMISSION_SET_ARN}","CustomerManagedPolicyReference":{{"Name":"policy","Path":"engineering/"}}}}"#
            )
        },
        message: || {
            format!(
                "{}; {}",
                clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN)),
                clause(
                    "customerManagedPolicyReference.path",
                    &pattern_requirement(MANAGED_POLICY_PATH_PATTERN)
                )
            )
        },
    },
    Case {
        // `@length` and `@pattern` on ONE member, SHORT of the minimum: the value is
        // matched against the pattern too, and that clause is stated first.
        label: "an empty InstanceArn, short AND malformed",
        operation: "DescribeInstance",
        body: || r#"{"InstanceArn":""}"#.to_owned(),
        message: || {
            format!(
                "{}; {}",
                clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN)),
                clause(
                    "instanceArn",
                    "Member must have length greater than or equal to 10"
                )
            )
        },
    },
    Case {
        // The same two constraints PAST the maximum: the length is the only thing stated.
        label: "an InstanceArn past its maximum length, also malformed",
        operation: "DescribeInstance",
        body: || {
            let arn = format!("arn:aws:sso:::instance/ssoins-{}", "0".repeat(1_200));
            format!(r#"{{"InstanceArn":"{arn}"}}"#)
        },
        message: || {
            clause(
                "instanceArn",
                "Member must have length less than or equal to 1224",
            )
        },
    },
    Case {
        // …and nothing is stated about ANOTHER member outside its pattern either.
        label: "one member past its maximum beside another outside its pattern",
        operation: "TagResource",
        body: || {
            let arn = format!("arn:aws:sso:::instance/ssoins-{}", "0".repeat(2_048));
            format!(
                r#"{{"ResourceArn":"{arn}","InstanceArn":"not-an-arn","Tags":[{{"Key":"k","Value":"v"}}]}}"#
            )
        },
        message: || {
            clause(
                "resourceArn",
                "Member must have length less than or equal to 2048",
            )
        },
    },
    Case {
        // Two members past their maximum, one of them inside a list: both lengths are
        // stated, in the order the table holds the members (`name` ahead of `tags`).
        label: "two members past their maximum, one of them in a list",
        operation: "CreateInstance",
        body: || {
            format!(
                r#"{{"Name":"{}","Tags":[{{"Key":"{}","Value":"v"}}]}}"#,
                "n".repeat(256),
                "k".repeat(129)
            )
        },
        message: || {
            format!(
                "{}; {}",
                clause("name", "Member must have length less than or equal to 255"),
                clause(
                    "tags.1.member.key",
                    "Member must have length less than or equal to 128"
                )
            )
        },
    },
    Case {
        // A nested member of a filter, one past its (equal) bounds: the length alone.
        label: "a filter member past its maximum length",
        operation: "ListApplications",
        body: || {
            format!(
                r#"{{"InstanceArn":"{TAGGABLE_INSTANCE_ARN}","Filter":{{"ApplicationAccount":"1234567890123"}}}}"#
            )
        },
        message: || {
            clause(
                "filter.applicationAccount",
                "Member must have length less than or equal to 12",
            )
        },
    },
    Case {
        // The same nested member SHORT of its minimum: the pattern clause as well.
        label: "a filter member short of its minimum length",
        operation: "ListApplications",
        body: || {
            format!(
                r#"{{"InstanceArn":"{TAGGABLE_INSTANCE_ARN}","Filter":{{"ApplicationAccount":"12345678901"}}}}"#
            )
        },
        message: || {
            format!(
                "{}; {}",
                clause(
                    "filter.applicationAccount",
                    &pattern_requirement(ACCOUNT_ID_PATTERN)
                ),
                clause(
                    "filter.applicationAccount",
                    "Member must have length greater than or equal to 12"
                )
            )
        },
    },
    Case {
        // An enum member: the accepted values are published as a SET, in the order they sit
        // in a table keyed on each value's own text, where the model declares
        // `LATEST_PERMISSION_SET_PROVISIONED` first.
        label: "a value outside an enum's value set",
        operation: "ListAccountsForProvisionedPermissionSet",
        body: || {
            format!(
                r#"{{"InstanceArn":"{TAGGABLE_INSTANCE_ARN}","PermissionSetArn":"{WELL_FORMED_PERMISSION_SET_ARN}","ProvisioningStatus":"NOT_A_STATUS"}}"#
            )
        },
        message: || {
            clause(
                "provisioningStatus",
                "Member must satisfy enum value set: [LATEST_PERMISSION_SET_NOT_PROVISIONED, \
                 LATEST_PERMISSION_SET_PROVISIONED]",
            )
        },
    },
    Case {
        label: "an absent required member",
        operation: "DescribeInstance",
        body: || "{}".to_owned(),
        message: || clause("instanceArn", "Member must not be null"),
    },
    Case {
        label: "an absent required member on a tag write",
        operation: "TagResource",
        body: || r#"{"ResourceArn":"arn:aws:sso:::instance/ssoins-0000000000000000"}"#.to_owned(),
        message: || clause("tags", "Member must not be null"),
    },
    Case {
        label: "a page size past the published maximum",
        operation: "ListInstances",
        body: || r#"{"MaxResults":101}"#.to_owned(),
        message: || {
            clause(
                "maxResults",
                "Member must have value less than or equal to 100",
            )
        },
    },
    Case {
        label: "a page size below the published minimum",
        operation: "ListInstances",
        body: || r#"{"MaxResults":0}"#.to_owned(),
        message: || {
            clause(
                "maxResults",
                "Member must have value greater than or equal to 1",
            )
        },
    },
    Case {
        // A member the issue never cited, whose pattern is not an ARN at all: the same
        // rule quotes it the same way.
        label: "a pagination token outside its pattern",
        operation: "ListTagsForResource",
        body: || {
            r#"{"ResourceArn":"arn:aws:sso:::instance/ssoins-0000000000000000","NextToken":"not a token!"}"#
                .to_owned()
        },
        message: || clause("nextToken", &pattern_requirement(TOKEN_PATTERN)),
    },
    Case {
        label: "a pagination token outside its pattern on a list",
        operation: "ListInstances",
        body: || r#"{"NextToken":"not a token!"}"#.to_owned(),
        message: || clause("nextToken", &pattern_requirement(TOKEN_PATTERN)),
    },
];

/// The rule, over the whole table: 400 `ValidationException`, one clause per violation in
/// the `Message` member, naming the member and the requirement it broke.
#[tokio::test]
async fn a_refused_request_states_every_member_and_the_constraint_it_broke() {
    let router = router();

    for case in CASES {
        let sent = (case.body)();
        let (status, body) = call_raw(&router, TEST_REGION, case.operation, &sent).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400 for {sent}, got {status} {body}",
            case.label
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {:?}: expected ValidationException, got {body}",
            case.label
        );
        let expected = (case.message)();
        assert_eq!(
            body["Message"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected Message {expected:?}, got {body}",
            case.label
        );
        assert_eq!(
            body["message"],
            Value::Null,
            "case {:?}: the detail text must travel in ONE member, got {body}",
            case.label
        );
    }
}

/// Each published bound of a `@range` is INSIDE it: the refusal is for the value past the
/// bound, never for the bound itself.
#[tokio::test]
async fn a_page_size_at_either_published_bound_is_accepted() {
    let router = router();

    // `MaxResults` is `@range(min: 1, max: 100)`; each bound and one past it.
    for (case, max_results, expected_status) in [
        ("the minimum", 1, 200),
        ("the maximum", 100, 200),
        ("one below the minimum", 0, 400),
        ("one past the maximum", 101, 400),
    ] {
        let (status, body) = call(&router, "ListInstances", &json!({"MaxResults": max_results})).await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status} for MaxResults {max_results}, \
             got {status} {body}"
        );
        if expected_status == 400 {
            let expected = clause(
                "maxResults",
                if max_results < 1 {
                    "Member must have value greater than or equal to 1"
                } else {
                    "Member must have value less than or equal to 100"
                },
            );
            assert_eq!(
                body["Message"].as_str(),
                Some(expected.as_str()),
                "case {case:?}: expected Message {expected:?}, got {body}"
            );
        }
    }
}

/// Whatever produced it, an error body reports its detail text in `Message` and never
/// beside it: the modelled failures a handler returns, and the bodies the framework
/// renders itself.
#[tokio::test]
async fn every_error_body_reports_its_detail_text_in_the_message_member() {
    let router = router();

    // (case, operation, body) — one error per channel this service answers on: the
    // boundary refusal, a modelled failure from a handler, and the scaffold's own signal
    // for an operation nobody has implemented yet.
    let rows: [(&str, &str, Value); 3] = [
        (
            "the boundary validator's refusal",
            "DescribeInstance",
            json!({"InstanceArn": "not-an-arn"}),
        ),
        (
            "a modelled failure a handler returns",
            "DescribeInstance",
            json!({"InstanceArn": UNKNOWN_INSTANCE_ARN}),
        ),
        (
            "an operation that is still scaffolded",
            "ListTagsForResource",
            json!({"ResourceArn": TAGGABLE_INSTANCE_ARN}),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, answer) = call(&router, operation, &body).await;
        assert!(
            status >= 400,
            "case {case:?}: expected a failure, got {status} {answer}"
        );
        assert!(
            answer["Message"]
                .as_str()
                .is_some_and(|message| !message.is_empty()),
            "case {case:?}: expected the detail text in Message, got {answer}"
        );
        assert_eq!(
            answer["message"],
            Value::Null,
            "case {case:?}: the detail text must travel in ONE member, got {answer}"
        );
    }
}

/// A success is not an error body: nothing about it is rewritten.
#[tokio::test]
async fn a_successful_answer_is_untouched() {
    let router = router();

    let (status, body) = call(&router, "ListInstances", &json!({})).await;
    assert_eq!(status, 200, "ListInstances expected 200, got {status} {body}");
    assert!(
        body["Instances"].is_array(),
        "a success must answer with the modelled members, got {body}"
    );
    assert_eq!(
        body["Message"],
        Value::Null,
        "a success carries no detail text, got {body}"
    );
}

/// The requirement a clause states at a COLLECTION member: the element shape's whole declared
/// constraint set, nested in the sentence that holds it.
fn element_set(requirements: &[&str]) -> String {
    format!("Member must satisfy constraint: [{}]", requirements.join(", "))
}

/// The `@length` maximum clause for an element shape.
fn max_length(bound: u32) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The `@length` minimum clause for an element shape.
fn min_length(bound: u32) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The `TagKey` expression, as the model declares it on `TagKeyList`'s element
/// (`smithy_query(query="shape",shape="TagKeyList")`).
const TAG_KEY_PATTERN: &str = r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)";

/// The `AccessControlAttributeValueSource` expression, off the element of
/// `AccessControlAttributeValueSourceList`
/// (`smithy_query(query="shape",shape="AccessControlAttributeValueSourceList")`).
const ATTRIBUTE_SOURCE_PATTERN: &str = r#"[\p{L}\p{Z}\p{N}_.:\/=+\-@\[\]\{\}\$\\"]*"#;

/// The `FirstOrThirdPartyApplicationArnType` expression, off the element of
/// `ApplicationArnList` (`smithy_query(query="shape",shape="ApplicationArnList")`).
const EXCLUDED_APPLICATION_ARN_PATTERN: &str =
    r"arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+";

/// The `ScopeTarget` expression, off the element of `ScopeTargets`
/// (`smithy_query(query="shape",shape="ScopeTargets")`).
const SCOPE_TARGET_PATTERN: &str = r"arn:aws(-[a-z]{1,5}){0,3}:sso::(\d{12}:application/(sso)?ins-[a-zA-Z0-9-.]{16}/apl-[a-zA-Z0-9]{16}|:instance/(sso)?ins-[a-zA-Z0-9-.]{16})";

/// An `ApplicationArn` the model's pattern admits, so a row can refuse a LIST member of an
/// application write rather than its application ARN.
const VALID_APPLICATION_ARN: &str =
    "arn:aws:sso::123456789012:application/ssoins-0000000000000000/apl-0000000000000000";

/// A constraint one element of a list broke is stated at the member the LIST sat at, over the
/// element shape's whole declared set.
#[tokio::test]
async fn a_collection_whose_elements_are_refused_names_the_collection_and_its_element_set() {
    let router = router();

    let tag_key_set = || {
        element_set(&[
            &max_length(128),
            &min_length(1),
            &pattern_requirement(TAG_KEY_PATTERN),
        ])
    };
    let excluded_arn_set = || {
        element_set(&[
            &max_length(1224),
            &min_length(10),
            &pattern_requirement(EXCLUDED_APPLICATION_ARN_PATTERN),
        ])
    };

    // (case, operation, request body, the Message the refusal must carry)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a tag key outside its expression",
            "UntagResource",
            json!({"ResourceArn": TAGGABLE_INSTANCE_ARN, "TagKeys": ["bad key!"]}),
            clause("tagKeys", &tag_key_set()),
        ),
        (
            // TWO offending elements of one list: one member, one clause.
            "two tag keys outside their expression",
            "UntagResource",
            json!({"ResourceArn": TAGGABLE_INSTANCE_ARN, "TagKeys": ["bad key!", "worse key?"]}),
            clause("tagKeys", &tag_key_set()),
        ),
        (
            // A list member of a nested structure, inside the element of ANOTHER list: the
            // leaf's own position and collection step leave the path, nothing else does.
            "an attribute value source outside its expression",
            "CreateInstanceAccessControlAttributeConfiguration",
            json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "InstanceAccessControlAttributeConfiguration": {
                    "AccessControlAttributes": [
                        {"Key": "department", "Value": {"Source": ["bad source!"]}}
                    ]
                }
            }),
            clause(
                "instanceAccessControlAttributeConfiguration.accessControlAttributes.1.member.value.source",
                &element_set(&[
                    &max_length(256),
                    &min_length(0),
                    &pattern_requirement(ATTRIBUTE_SOURCE_PATTERN),
                ]),
            ),
        ),
        (
            // The same member on the UPDATE: the wording belongs to the validator, not to
            // one operation.
            "an attribute value source outside its expression on the update",
            "UpdateInstanceAccessControlAttributeConfiguration",
            json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "InstanceAccessControlAttributeConfiguration": {
                    "AccessControlAttributes": [
                        {"Key": "department", "Value": {"Source": ["bad source!"]}}
                    ]
                }
            }),
            clause(
                "instanceAccessControlAttributeConfiguration.accessControlAttributes.1.member.value.source",
                &element_set(&[
                    &max_length(256),
                    &min_length(0),
                    &pattern_requirement(ATTRIBUTE_SOURCE_PATTERN),
                ]),
            ),
        ),
        (
            "an excluded application ARN outside its expression",
            "UpdateInstance",
            json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "NetworkConfiguration": {
                    "VpceAccessRequired": true,
                    "ExcludeApplicationArns": ["not-an-arn"]
                }
            }),
            clause(
                "networkConfiguration.excludeApplicationArns",
                &excluded_arn_set(),
            ),
        ),
        (
            // ONE element breaking TWO of its constraints — past the maximum length AND
            // outside the expression — is still one clause about one member.
            "an excluded application ARN past its maximum length",
            "UpdateInstance",
            json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "NetworkConfiguration": {
                    "VpceAccessRequired": true,
                    "ExcludeApplicationArns": ["x".repeat(1225)]
                }
            }),
            clause(
                "networkConfiguration.excludeApplicationArns",
                &excluded_arn_set(),
            ),
        ),
        (
            // A member no recorded refusal of this family named, on an operation of another
            // resource: the same rule, read off the same model.
            "an access-scope target outside its expression",
            "PutApplicationAccessScope",
            json!({
                "ApplicationArn": VALID_APPLICATION_ARN,
                "Scope": "sso:account:access",
                "AuthorizedTargets": ["not-an-arn"]
            }),
            clause(
                "authorizedTargets",
                &element_set(&[
                    &max_length(100),
                    &min_length(1),
                    &pattern_requirement(SCOPE_TARGET_PATTERN),
                ]),
            ),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, answer) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {body}, got {status} {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answer}"
        );
        assert_eq!(
            answer["Message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected Message {expected:?}, got {answer}"
        );
    }
}

/// A list whose elements are INSIDE their constraints is not refused on that member: the
/// element set is a requirement stated about a refusal, not a refusal of its own.
#[tokio::test]
async fn a_collection_whose_elements_satisfy_their_constraints_is_not_refused_on_it() {
    let router = router();

    // (case, operation, body) — each list carries a value its element shape admits.
    let rows: [(&str, &str, Value); 3] = [
        (
            "a tag key inside its expression",
            "UntagResource",
            json!({"ResourceArn": TAGGABLE_INSTANCE_ARN, "TagKeys": ["team.owner"]}),
        ),
        (
            "an excluded application ARN inside its expression",
            "UpdateInstance",
            json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "NetworkConfiguration": {
                    "VpceAccessRequired": true,
                    "ExcludeApplicationArns": [VALID_APPLICATION_ARN]
                }
            }),
        ),
        (
            "an attribute value source inside its expression",
            "CreateInstanceAccessControlAttributeConfiguration",
            json!({
                "InstanceArn": UNKNOWN_INSTANCE_ARN,
                "InstanceAccessControlAttributeConfiguration": {
                    "AccessControlAttributes": [
                        {"Key": "department", "Value": {"Source": ["path:department"]}}
                    ]
                }
            }),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, answer) = call(&router, operation, &body).await;
        // Every list a row carries holds a value its element shape admits, so whatever the
        // operation answers — a success, or its own refusal about the resource — it is never
        // a constraint refusal, and no element set is stated anywhere in it.
        assert_ne!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: a list inside its constraints must not be refused by them, got \
             {status} {answer}"
        );
        let message = answer["Message"].as_str().unwrap_or_default();
        assert!(
            !message.contains("Member must satisfy constraint: ["),
            "case {case:?}: a satisfied element set must not be stated, got {answer}"
        );
    }
}
