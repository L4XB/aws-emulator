// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for the ERROR VOCABULARY this service refuses a bad request in, for the
//! refusals the request BOUNDARY raises before any handler runs.
//!
//! Every call goes over the wire the way an SDK client does — a `restJson1` `POST` of a JSON
//! body through the router that claims `lakeformation` — so what is asserted is the status,
//! the `x-amzn-errortype` header a `restJson1` client resolves the error SHAPE from, and the
//! body member the sentence is carried in.
//!
//! Three rules, each over a TABLE of inputs rather than one request:
//!
//! * A refusal this service WORDS ITSELF is carried in its modelled `InvalidInputException` —
//!   the shape every operation of this service declares for a bad request, whose own member
//!   `Message` carries the sentence — never in `ValidationException`, a shape this model
//!   declares nowhere and a client's SDK cannot resolve. Three classes are worded that way: a
//!   value outside a modelled enum's value set, a value at a member that has to be an Amazon
//!   Web Services account id (`AccountIdString`, `@pattern ^\d{12}$`), and a member supplied
//!   with no content.
//! * The sentence an account-id refusal carries is the one that member's rule is published as
//!   — the member's name and the form an account id takes — rather than a regular expression
//!   the caller never wrote.
//! * Every OTHER constraint report keeps the framework's own body and quotes the value it
//!   refused IN FULL: the report is the only place the server reports the offending input
//!   back, so a caller comparing the echo against what it sent sees its own bytes however long
//!   they are.

use serde_json::{json, Value};

use crate::glue_catalog::{
    account_catalog, emulator, error_code, lake_formation_response, member_states_nothing,
};

/// The modelled error this service answers invalid input with ("The input provided was not
/// valid", `@httpError` 400), as `x-amzn-errortype` names the shape.
const INVALID_INPUT_EXCEPTION: &str = "InvalidInputException";

/// The error shape the framework words a constraint report under. This model declares it
/// nowhere, so it may name only a refusal whose sentence IS that report — which is what this
/// service is recorded answering a value past a declared `@length` with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member the modelled error shapes of this model carry their sentence in
/// (`smithy_query(query="shape",shape="InvalidInputException")`).
const MODELLED_MESSAGE: &str = "Message";

/// The member the framework's own refusal body carries its sentence in.
const FRAMEWORK_MESSAGE: &str = "message";

/// The sentence a member that has to be an account id draws: fixed text whose one variable
/// part is the member's own name.
fn not_an_account_id(member: &str) -> String {
    format!("{member} must be a valid 12-digit AWS account ID")
}

/// The constraint report AWS words a refused value with: the envelope, the value as the
/// request sent it, the member path and the requirement.
fn constraint_report(value: &str, member_path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: {requirement}"
    )
}

#[tokio::test]
async fn a_value_outside_an_enum_value_set_is_the_modelled_invalid_input() {
    // Rows differ along the operation, the member and the depth the enumerated member sits
    // at: a top-level member of a listing, another listing's filter, and a member of a
    // structure the request carries. Each value set is the one the MODEL declares for that
    // member (`smithy_query(query="shape",shape="ResourceShareType,DataLakeResourceType,
    // EnableStatus")`).
    let cases: Vec<(&str, &str, Value, &str, &str, &str)> = vec![
        (
            "a listing's share-type filter",
            "ListLFTags",
            json!({ "ResourceShareType": "SOMETHING" }),
            "SOMETHING",
            "resourceShareType",
            "[FOREIGN, ALL]",
        ),
        (
            "a listing's resource-type filter",
            "ListPermissions",
            json!({ "ResourceType": "VIEW" }),
            "VIEW",
            "resourceType",
            "[ANY_RESOURCE, CATALOG, DATABASE, TABLE, DATA_LOCATION, LF_TAG, LF_TAG_POLICY, \
             LF_TAG_POLICY_DATABASE, LF_TAG_POLICY_TABLE, LF_NAMED_TAG_EXPRESSION, \
             USER_DEFINED_FUNCTION]",
        ),
        (
            "a member of a structure the request carries",
            "CreateLakeFormationIdentityCenterConfiguration",
            json!({
                "ExternalFiltering": { "Status": "PAUSED", "AuthorizedTargets": ["app"] },
            }),
            "PAUSED",
            "externalFiltering.status",
            "[ENABLED, DISABLED]",
        ),
        (
            "the value set spelled in another case",
            "ListLFTags",
            json!({ "ResourceShareType": "all" }),
            "all",
            "resourceShareType",
            "[FOREIGN, ALL]",
        ),
        (
            "a member supplied with no content at all",
            "ListPermissions",
            json!({ "ResourceType": "" }),
            "",
            "resourceType",
            "[ANY_RESOURCE, CATALOG, DATABASE, TABLE, DATA_LOCATION, LF_TAG, LF_TAG_POLICY, \
             LF_TAG_POLICY_DATABASE, LF_TAG_POLICY_TABLE, LF_NAMED_TAG_EXPRESSION, \
             USER_DEFINED_FUNCTION]",
        ),
    ];

    let router = emulator();
    for (case, operation, body, value, member_path, value_set) in &cases {
        let (status, error_type, payload) = lake_formation_response(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {payload:?}"
        );
        assert_eq!(
            error_type, INVALID_INPUT_EXCEPTION,
            "case {case:?}: expected the modelled shape in x-amzn-errortype, got \
             {error_type:?} {payload:?}"
        );
        assert_eq!(
            payload.get(MODELLED_MESSAGE).and_then(Value::as_str),
            Some(
                constraint_report(
                    value,
                    member_path,
                    &format!("Member must satisfy enum value set: {value_set}")
                )
                .as_str()
            ),
            "case {case:?}: expected the model's own constraint report in the modelled \
             member, got {payload:?}"
        );
        assert!(
            payload.get(FRAMEWORK_MESSAGE).is_none(),
            "case {case:?}: a modelled refusal carries the shape's own members alone, got \
             {payload:?}"
        );
    }
}

#[tokio::test]
async fn a_member_that_has_to_be_an_account_id_names_the_member_and_the_form() {
    // Rows differ along HOW the value fails to be a 12-digit account id: one digit short, one
    // digit long, digits with something else among them, something that is not digits at all,
    // and a value with no content. The two operations are the two whose input declares a
    // member targeting `AccountIdString`
    // (`smithy_query(query="shape",shape="RegisterResourceRequest,UpdateResourceRequest")`).
    let operations: [(&str, Value); 2] = [
        (
            "RegisterResource",
            json!({
                "ResourceArn": "arn:aws:s3:::probe-bucket/",
                "UseServiceLinkedRole": true,
            }),
        ),
        (
            "UpdateResource",
            json!({
                "ResourceArn": "arn:aws:s3:::probe-bucket/",
                "RoleArn": format!("arn:aws:iam::{}:role/probe", account_catalog()),
            }),
        ),
    ];
    let cases: Vec<(&str, String)> = vec![
        ("one digit short", "12345678901".to_string()),
        ("one digit too many", "1234567890123".to_string()),
        ("digits with a hyphen among them", "1234-5678-901".to_string()),
        ("not digits at all", "my-own-account".to_string()),
        ("no content at all", String::new()),
        ("an account id with leading whitespace", " 123456789012".to_string()),
    ];

    let router = emulator();
    for (operation, base) in &operations {
        for (case, value) in &cases {
            let mut body = base.clone();
            body["ExpectedResourceOwnerAccount"] = json!(value);
            let (status, error_type, payload) =
                lake_formation_response(&router, operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected 400, got {status} {payload:?}"
            );
            assert_eq!(
                error_type, INVALID_INPUT_EXCEPTION,
                "case {case:?} on {operation}: expected the modelled shape in \
                 x-amzn-errortype, got {error_type:?} {payload:?}"
            );
            assert_eq!(
                error_code(&payload),
                INVALID_INPUT_EXCEPTION,
                "case {case:?} on {operation}: expected the modelled shape, got {payload:?}"
            );
            assert_eq!(
                payload.get(MODELLED_MESSAGE).and_then(Value::as_str),
                Some(not_an_account_id("ExpectedResourceOwnerAccount").as_str()),
                "case {case:?} on {operation}: expected the published sentence in the \
                 modelled member, got {payload:?}"
            );
            assert!(
                payload.get(FRAMEWORK_MESSAGE).is_none(),
                "case {case:?} on {operation}: a modelled refusal carries the shape's own \
                 members alone, got {payload:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_constraint_report_quotes_the_whole_value_the_request_sent() {
    // Rows differ along the operation, the member, and HOW long the refused value is: just
    // past its bound, far past it, and a value of multi-byte characters — the class the
    // framework's own walk shortens, since it shortens by BYTES. `DescriptionString` and
    // `PredicateString` are `@length(min: 0, max: 2048)`
    // (`smithy_query(query="shape",shape="DescriptionString,PredicateString")`).
    let bound = 2048_usize;
    let cases: Vec<(&str, &str, &str, &str, String)> = vec![
        (
            "a description one character past its bound",
            "CreateLFTagExpression",
            "Description",
            "description",
            "d".repeat(bound + 1),
        ),
        (
            "a description far past its bound",
            "CreateLFTagExpression",
            "Description",
            "description",
            "d".repeat(bound * 3),
        ),
        (
            "a description of multi-byte characters past its bound",
            "UpdateLFTagExpression",
            "Description",
            "description",
            "é".repeat(bound + 1),
        ),
        (
            "a filter expression past its bound",
            "UpdateRLSPolicy",
            "FilterExpression",
            "filterExpression",
            format!("country = '{}'", "x".repeat(bound)),
        ),
    ];

    let router = emulator();
    for (case, operation, member, member_path, value) in &cases {
        let mut body = match *operation {
            "UpdateRLSPolicy" => json!({ "Name": "rows" }),
            _ => json!({
                "Name": "expression",
                "Expression": [{ "TagKey": "team", "TagValues": ["eng"] }],
            }),
        };
        body[*member] = json!(value);
        let (status, error_type, payload) = lake_formation_response(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {payload:?}"
        );
        assert_eq!(
            error_type, VALIDATION_EXCEPTION,
            "case {case:?}: expected the framework's own constraint report, got \
             {error_type:?}"
        );
        let reported = payload
            .get(FRAMEWORK_MESSAGE)
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            reported,
            constraint_report(
                value,
                member_path,
                &format!("Member must have length less than or equal to {bound}")
            ),
            "case {case:?}: expected the whole submitted value quoted back, got a report of \
             {} characters",
            reported.chars().count()
        );
    }
}

#[tokio::test]
async fn a_member_supplied_with_no_content_is_the_modelled_invalid_input_too() {
    // The neighbouring rule, asserted here so the vocabulary of the two boundary classes is
    // pinned in one place: a member bounded below by one character and supplied empty is the
    // modelled `InvalidInputException` naming that member.
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a listing's catalog identifier",
            "ListLFTags",
            json!({ "CatalogId": "" }),
            "CatalogId",
        ),
        (
            "a tag key",
            "GetLFTag",
            json!({ "TagKey": "" }),
            "TagKey",
        ),
    ];

    let router = emulator();
    for (case, operation, body, member) in &cases {
        let (status, error_type, payload) = lake_formation_response(&router, operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} {payload:?}"
        );
        assert_eq!(
            error_type, INVALID_INPUT_EXCEPTION,
            "case {case:?}: expected the modelled shape, got {error_type:?} {payload:?}"
        );
        assert_eq!(
            payload.get(MODELLED_MESSAGE).and_then(Value::as_str),
            Some(member_states_nothing(member).as_str()),
            "case {case:?}: expected the service's own sentence for a blank member, got \
             {payload:?}"
        );
    }
}
