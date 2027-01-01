// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refused request's message states things in: the clauses of one refusal, and the
//! accepted values inside one clause.
//!
//! Two orders, both of them about a `400 ValidationException` whose status, code and fixed text
//! are already right, and neither recorded in any model:
//!
//! 1. Several clauses are ordered by the MEMBER of the input they name, in the order a TABLE
//!    keyed on those members is walked — by ascending bucket of the member's own string hash.
//!    It is therefore NOT the input shape's declaration order, NOT its reverse and NOT the order
//!    the request wrote its members in: the same two members written either way round state the
//!    same message, and a clause about a member nested inside a structure — or inside an element
//!    of a collection — is stated with the member that holds it.
//! 2. The accepted values inside an enum clause are published as a SET, in the order the
//!    admissible values sit in a table keyed on each value's own text — which is neither the
//!    order the model declares them in nor ascending order, and which belongs to the VALUES, so
//!    one enumerated type is stated alike from whichever member, operation and depth carries
//!    it.
//!
//! Each table spans the class its rule generalises over rather than one recorded request: the
//! clause order over two members and three, over a member nested in a structure and an element
//! of a list inside one, and over both orders the same request can write those members in; the
//! value sets over every enumerated type this model puts on an input member — one value, two
//! and three, at the top level and nested — including the two the model declares in an order
//! the table does not keep.
//!
//! Every call goes through `MultiServiceRouter::dispatch`, so the boundary validator, the
//! service's own refusal wording and the `awsJson1_1` error envelope are all exercised rather
//! than bypassed. The harness is the one `ssoadmin_permission_sets.rs` owns, and the bodies are
//! sent as BYTES because a `serde_json::Value` cannot express the order a request wrote its
//! members in.

use crate::ssoadmin_permission_sets::{call_raw, error_code, router, TEST_REGION};

/// An `InstanceArn` the model's pattern admits, so a row refuses a member OTHER than it.
const WELL_FORMED_INSTANCE_ARN: &str = "arn:aws:sso:::instance/ssoins-0000000000000000";

/// A `PermissionSetArn` the model's pattern admits.
const WELL_FORMED_PERMISSION_SET_ARN: &str =
    "arn:aws:sso:::permissionSet/ssoins-0000000000000000/ps-0000000000000000";

/// An `ApplicationProviderArn` the model's pattern admits.
const WELL_FORMED_PROVIDER_ARN: &str = "arn:aws:sso::aws:applicationProvider/custom";

/// A `PrincipalId` the model's pattern admits.
const WELL_FORMED_PRINCIPAL_ID: &str = "00000000-0000-4000-8000-000000000000";

/// The `InstanceArn` pattern, as the model declares it, quoted as the service publishes it
/// (`smithy_query(query="operation",operation="UpdateInstance",model_path="services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json")`).
const INSTANCE_ARN_PATTERN: &str =
    r"arn:aws(-[a-z]{1,5}){0,3}:sso:::instance/(sso)?ins-[a-zA-Z0-9-.]{16}";

/// The `TaggableResourceArn` pattern (`ListTagsForResource` / `TagResource`'s `ResourceArn`).
const TAGGABLE_RESOURCE_ARN_PATTERN: &str = r"arn:aws(-[a-z]{1,5}){0,3}:sso::((:instance/(sso)?ins-[a-zA-Z0-9-.]{16})|(:permissionSet/(sso)?ins-[a-zA-Z0-9-.]{16}/ps-[a-zA-Z0-9-./]{16})|(\d{12}:application/(sso)?ins-[a-zA-Z0-9-.]{16}/apl-[a-zA-Z0-9]{16})|(\d{12}:trustedTokenIssuer/(sso)?ins-[a-zA-Z0-9-.]{16}/tti-[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}))";

/// The `TagKey` pattern, off the key of `TagList`'s element structure.
const TAG_KEY_PATTERN: &str = r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)";

/// The whole constraint set the element of `ApplicationArnList` declares, as a clause about the
/// collection nests it
/// (`smithy_query(query="shape",shape="ApplicationArnList",model_path="services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json")`).
const APPLICATION_ARN_ELEMENT_SET: &str = r"Member must satisfy constraint: [Member must have length less than or equal to 1224, Member must have length greater than or equal to 10, Member must satisfy regular expression pattern: arn:aws(-[a-z]{1,5}){0,3}:[a-z0-9-]+:[a-z0-9-*]*:[0-9]{12}:[-a-zA-Z0-9./:_*]+]";

/// One clause of a refusal: the member at `path` and the requirement it broke.
fn clause(path: &str, requirement: &str) -> String {
    format!("Value of input '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement clause for a `@pattern`.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement clause for a value outside an enumerated type's set.
fn enum_requirement(values: &[&str]) -> String {
    format!("Member must satisfy enum value set: [{}]", values.join(", "))
}

/// An excluded application ARN past the 1224-character maximum its element shape declares.
fn over_long_application_arn() -> String {
    format!(
        "arn:aws:sso::123456789012:application/{}",
        "a".repeat(1_300)
    )
}

/// The refusal `operation` answers the exact bytes `body`: its `Message`, asserted to be a
/// `400 ValidationException`.
async fn refusal_message(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &str,
) -> String {
    let (status, answered) = call_raw(router, TEST_REGION, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 for {body}, got {status} {answered}"
    );
    assert_eq!(
        error_code(&answered),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {answered}"
    );
    answered["Message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Message member, got {answered}"))
        .to_owned()
}

/// The clauses of one refusal come in the order the table keyed on the members they name holds
/// those members, whichever order the request wrote them in.
#[tokio::test]
async fn the_clauses_follow_the_member_table_and_not_the_request() {
    let router = router();
    let instance_clause = || clause("instanceArn", &pattern_requirement(INSTANCE_ARN_PATTERN));
    let resource_clause = || {
        clause(
            "resourceArn",
            &pattern_requirement(TAGGABLE_RESOURCE_ARN_PATTERN),
        )
    };
    let excluded_clause = || {
        clause(
            "networkConfiguration.excludeApplicationArns",
            APPLICATION_ARN_ELEMENT_SET,
        )
    };
    let tag_key_clause = || clause("tags.1.member.key", &pattern_requirement(TAG_KEY_PATTERN));
    let network_configuration = || {
        format!(
            r#"{{"VpceAccessRequired":true,"ExcludeApplicationArns":["{}"]}}"#,
            over_long_application_arn()
        )
    };

    // (case, the operation, the exact bytes to send, the clauses in the order they must be
    // stated)
    let rows: Vec<(&str, &str, String, Vec<String>)> = vec![
        (
            // An element of a list nested in a structure, beside another refused member: one
            // clause about the collection, and the table holds the structure holding it ahead
            // of `instanceArn`.
            "a nested collection written before a malformed instance ARN",
            "UpdateInstance",
            format!(
                r#"{{"NetworkConfiguration":{},"InstanceArn":"not-an-arn"}}"#,
                network_configuration()
            ),
            vec![excluded_clause(), instance_clause()],
        ),
        (
            "the same two members with the instance ARN written first",
            "UpdateInstance",
            format!(
                r#"{{"InstanceArn":"not-an-arn","NetworkConfiguration":{}}}"#,
                network_configuration()
            ),
            vec![excluded_clause(), instance_clause()],
        ),
        (
            // Three refused members, one of them inside the element of a list: every clause
            // is stated with the member of the input it is about, in the table's order.
            "three refused members, the resource ARN written last",
            "TagResource",
            r#"{"InstanceArn":"not-an-arn","Tags":[{"Key":"bad key!","Value":"v"}],"ResourceArn":"not-an-arn"}"#
                .to_owned(),
            vec![resource_clause(), instance_clause(), tag_key_clause()],
        ),
        (
            "the same three members in the reverse order",
            "TagResource",
            r#"{"ResourceArn":"not-an-arn","Tags":[{"Key":"bad key!","Value":"v"}],"InstanceArn":"not-an-arn"}"#
                .to_owned(),
            vec![resource_clause(), instance_clause(), tag_key_clause()],
        ),
        (
            "the same three members with the tag list written last",
            "TagResource",
            r#"{"ResourceArn":"not-an-arn","InstanceArn":"not-an-arn","Tags":[{"Key":"bad key!","Value":"v"}]}"#
                .to_owned(),
            vec![resource_clause(), instance_clause(), tag_key_clause()],
        ),
    ];

    for (case, operation, body, clauses) in rows {
        let stated = refusal_message(&router, case, operation, &body).await;
        let expected = clauses.join("; ");
        assert_eq!(
            stated, expected,
            "case {case:?}: expected Message {expected:?}, got {stated:?}"
        );
    }
}

/// The accepted values inside an enum clause are published in the order the value table holds
/// them, for every enumerated type this model puts on an input member.
#[tokio::test]
async fn an_enum_value_set_is_stated_in_the_value_tables_order() {
    let router = router();
    // (case, the operation, the exact bytes to send, the member the clause names, the set it
    // must publish)
    let rows: Vec<(&str, &str, String, &str, Vec<&str>)> = vec![
        (
            // `ApplicationVisibility`, nested inside `PortalOptions`: declared ENABLED then
            // DISABLED, and the table holds it in that order.
            "an application's portal visibility",
            "CreateApplication",
            format!(
                r#"{{"InstanceArn":"{WELL_FORMED_INSTANCE_ARN}","ApplicationProviderArn":"{WELL_FORMED_PROVIDER_ARN}","Name":"app","PortalOptions":{{"Visibility":"HIDDEN"}}}}"#
            ),
            "portalOptions.visibility",
            vec!["ENABLED", "DISABLED"],
        ),
        (
            // `ApplicationStatus`: the same two values from a top-level member of the same
            // request, so the set belongs to the values and not to where they are carried.
            "an application's status",
            "CreateApplication",
            format!(
                r#"{{"InstanceArn":"{WELL_FORMED_INSTANCE_ARN}","ApplicationProviderArn":"{WELL_FORMED_PROVIDER_ARN}","Name":"app","Status":"SUSPENDED"}}"#
            ),
            "status",
            vec!["ENABLED", "DISABLED"],
        ),
        (
            // `ProvisionTargetType`: declared AWS_ACCOUNT then ALL_PROVISIONED_ACCOUNTS, which
            // ascending order would state the other way round.
            "a provisioning target type",
            "ProvisionPermissionSet",
            format!(
                r#"{{"InstanceArn":"{WELL_FORMED_INSTANCE_ARN}","PermissionSetArn":"{WELL_FORMED_PERMISSION_SET_ARN}","TargetType":"ACCOUNT"}}"#
            ),
            "targetType",
            vec!["AWS_ACCOUNT", "ALL_PROVISIONED_ACCOUNTS"],
        ),
        (
            // `ProvisioningStatus`: declared provisioned-first and stated the other way
            // round, which declaration order would get wrong.
            "a provisioning status filter",
            "ListAccountsForProvisionedPermissionSet",
            format!(
                r#"{{"InstanceArn":"{WELL_FORMED_INSTANCE_ARN}","PermissionSetArn":"{WELL_FORMED_PERMISSION_SET_ARN}","ProvisioningStatus":"PROVISIONED"}}"#
            ),
            "provisioningStatus",
            vec![
                "LATEST_PERMISSION_SET_NOT_PROVISIONED",
                "LATEST_PERMISSION_SET_PROVISIONED",
            ],
        ),
        (
            // `StatusValues`, nested inside a filter: a three-value set, in neither the
            // declared nor the ascending order.
            "an operation status filter",
            "ListPermissionSetProvisioningStatus",
            format!(
                r#"{{"InstanceArn":"{WELL_FORMED_INSTANCE_ARN}","Filter":{{"Status":"PENDING"}}}}"#
            ),
            "filter.status",
            vec!["SUCCEEDED", "IN_PROGRESS", "FAILED"],
        ),
        (
            "an assignment's principal type",
            "CreateAccountAssignment",
            format!(
                r#"{{"InstanceArn":"{WELL_FORMED_INSTANCE_ARN}","TargetId":"123456789012","TargetType":"AWS_ACCOUNT","PermissionSetArn":"{WELL_FORMED_PERMISSION_SET_ARN}","PrincipalType":"ROBOT","PrincipalId":"{WELL_FORMED_PRINCIPAL_ID}"}}"#
            ),
            "principalType",
            vec!["USER", "GROUP"],
        ),
        (
            // A one-value set: the whole set is stated, however short it is.
            "an assignment's target type",
            "CreateAccountAssignment",
            format!(
                r#"{{"InstanceArn":"{WELL_FORMED_INSTANCE_ARN}","TargetId":"123456789012","TargetType":"ORGANIZATION","PermissionSetArn":"{WELL_FORMED_PERMISSION_SET_ARN}","PrincipalType":"USER","PrincipalId":"{WELL_FORMED_PRINCIPAL_ID}"}}"#
            ),
            "targetType",
            vec!["AWS_ACCOUNT"],
        ),
    ];

    for (case, operation, body, member, values) in rows {
        let stated = refusal_message(&router, case, operation, &body).await;
        let expected = clause(member, &enum_requirement(&values));
        assert_eq!(
            stated, expected,
            "case {case:?}: expected Message {expected:?}, got {stated:?}"
        );
    }
}
