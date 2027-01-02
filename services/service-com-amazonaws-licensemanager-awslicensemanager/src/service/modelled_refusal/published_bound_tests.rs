// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request member whose value breaks the `@pattern` or the
//! `@length` the model publishes for it, driven as awsJson1_1 requests (`POST /`,
//! `X-Amz-Target: AWSLicenseManager.<Operation>`) through the same `MultiServiceRouter`
//! the production emulator mounts.
//!
//! The rule under test: such a request is refused with HTTP 400 carrying the validating
//! layer's own constraint report — the count envelope, the value quoted exactly as the
//! request submitted it, the member's lowerCamel path, and the requirement the value
//! broke (the member's pattern source, or the length bound it had to keep) — rather than
//! a sentence of this service's own. The report states a requirement the MODEL publishes,
//! which is what the other half of the rule turns on: the refusals this service judges
//! itself, where nothing published states the requirement — an enumerated value set, a
//! numeric range, and an ARN at a parameter that names a resource — keep this service's
//! own sentence, which the second and third cases below pin.
//!
//! The rows span what the rule generalises over: both constraint classes (a pattern and a
//! length maximum), both ways a timestamp can break its grammar (the date-time separator
//! and the zone offset), the DEPTH of the member (a bound of the nested validity range
//! and a top-level parameter), the string shape the member targets (`ISO8601DateTime`,
//! `ClientToken`, `LicenseConversionTaskId`), and the operation — including one whose
//! model declares no `ValidationException` at all, where this service answers every
//! pre-handler refusal itself.

use ::serde_json::{json, Value};

use crate::state::test_support::{call, emulator, error_code, ACCOUNT_ID, SIGNING_REGION};

/// The code this service reports a caller-supplied parameter value outside a published
/// bound under.
const INVALID_PARAMETER_VALUE_EXCEPTION: &str = "InvalidParameterValueException";

/// The `@pattern` of `ISO8601DateTime`, the shape both bounds of a `DatetimeRange` target
/// (`smithy_query(query="shape",shape="ISO8601DateTime,DatetimeRange")`).
const ISO8601_PATTERN: &str = "^(-?(?:[1-9][0-9]*)?[0-9]{4})-(1[0-2]|0[1-9])-(3[0-1]|0[1-9]|\
                               [1-2][0-9])T(2[0-3]|[0-1][0-9]):([0-5][0-9]):([0-5][0-9])\
                               (\\.[0-9]+)?(Z|[+-](?:2[ 0-3]|[0-1][0-9]):[0-5][0-9])+$";

/// The `@length` maximum of `ISO8601DateTime`. See [`ISO8601_PATTERN`].
const ISO8601_MAX_LEN: usize = 50;

/// The `@pattern` of `ClientToken`, the shape the idempotency key of every minting
/// operation targets (`smithy_query(query="shape",shape="ClientToken")`).
const CLIENT_TOKEN_PATTERN: &str = "^\\S+$";

/// The `@pattern` of `LicenseConversionTaskId`
/// (`smithy_query(query="shape",shape="LicenseConversionTaskId")`).
const TASK_ID_PATTERN: &str = "^lct-[a-zA-Z0-9]*$";

/// The `@length` maximum of `LicenseConversionTaskId`. See [`TASK_ID_PATTERN`].
const TASK_ID_MAX_LEN: usize = 50;

/// The `@range` of `MaxSize100`, the shape the page member of the paged reads targets
/// (`smithy_query(query="shape",shape="MaxSize100")`).
const MAX_SIZE_100_MAX: i64 = 100;

/// The `Message` member of a refusal body, as the modelled error shapes of this service
/// carry it.
fn refusal_message(case: &str, body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no Message member in {body}"))
        .to_string()
}

/// A license ARN of this emulator's own shape, for a request refused before any handler
/// could resolve it.
fn license_arn() -> String {
    format!(
        "arn:aws:license-manager::{ACCOUNT_ID}:license:l-{}",
        "0".repeat(32)
    )
}

/// The smallest license body `CreateLicense` accepts, with `client_token` as its
/// idempotency key: a row overwrites whichever member it is about.
fn license_body(client_token: &str) -> Value {
    json!({
        "LicenseName": "published-bound-license",
        "ProductName": "Published Bound Suite",
        "ProductSKU": "sku-published-bound",
        "Issuer": {"Name": "Published Bound Issuer"},
        "HomeRegion": SIGNING_REGION,
        "Validity": {"Begin": "2026-01-01T00:00:00Z"},
        "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "10"}],
        "Beneficiary": format!("arn:aws:iam::{ACCOUNT_ID}:root"),
        "ConsumptionConfiguration": {"ProvisionalConfiguration": {"MaxTimeToLiveInMinutes": 60}},
        "ClientToken": client_token,
    })
}

/// A `CreateLicense` body whose validity range is `validity`, every other member
/// well-formed so the range is the only thing refused.
fn license_with_validity(client_token: &str, validity: Value) -> Value {
    let mut body = license_body(client_token);
    body["Validity"] = validity;
    body
}

/// The requirement clause a value outside its member's `@pattern` broke, as the
/// validating walk words one.
fn must_match(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement clause a value longer than `maximum` broke, as the validating walk
/// words one.
fn at_most(maximum: usize) -> String {
    format!("Member must have length less than or equal to {maximum}")
}

/// An instant that matches the modelled grammar and is exactly `length` characters long,
/// made longer by fractional-second digits alone, so only the `@length` is broken.
fn instant_of_length(length: usize) -> String {
    let base = "2099-12-31T00:00:00";
    // The fixed part is the instant, its fraction separator and its `Z`: a row shorter
    // than that names no instant this helper can build.
    let digits = length
        .checked_sub(base.len() + 2)
        .expect("a row must be longer than the fixed part of an instant");
    format!("{base}.{}Z", "1".repeat(digits))
}

/// One row: the operation, the body to send it, the member the value arrived at, the
/// value the request carried there, and the requirement it broke.
struct BoundCase {
    case: String,
    operation: &'static str,
    /// The member as the validating walk spells it on the wire (lowerCamel, every step
    /// down to it).
    member: &'static str,
    value: String,
    requirement: String,
    body: Value,
}

/// Every row of the table, built once so the case names stay beside the bodies.
fn bound_cases() -> Vec<BoundCase> {
    let over_long = instant_of_length(ISO8601_MAX_LEN + 1);
    let mut cases = vec![
        BoundCase {
            case: "a validity begin whose date and time are parted by a space".to_string(),
            operation: "CreateLicense",
            member: "validity.begin",
            value: "2026-01-01 00:00:00Z".to_string(),
            requirement: must_match(ISO8601_PATTERN),
            body: license_with_validity(
                "published-bound-begin-grammar",
                json!({"Begin": "2026-01-01 00:00:00Z"}),
            ),
        },
        BoundCase {
            case: "a validity end whose date and time are parted by a space".to_string(),
            operation: "CreateLicense",
            member: "validity.end",
            value: "2099-12-31 00:00:00Z".to_string(),
            requirement: must_match(ISO8601_PATTERN),
            body: license_with_validity(
                "published-bound-end-grammar",
                json!({"Begin": "2026-01-01T00:00:00Z", "End": "2099-12-31 00:00:00Z"}),
            ),
        },
        BoundCase {
            case: "a validity end carrying a zone offset the grammar does not admit"
                .to_string(),
            operation: "CreateLicense",
            member: "validity.end",
            value: "2099-12-31T00:00:00+24:00".to_string(),
            requirement: must_match(ISO8601_PATTERN),
            body: license_with_validity(
                "published-bound-end-offset",
                json!({"Begin": "2026-01-01T00:00:00Z", "End": "2099-12-31T00:00:00+24:00"}),
            ),
        },
        BoundCase {
            case: format!("a validity begin one character past the published length of \
                           {ISO8601_MAX_LEN}"),
            operation: "CreateLicense",
            member: "validity.begin",
            value: over_long.clone(),
            requirement: at_most(ISO8601_MAX_LEN),
            body: license_with_validity(
                "published-bound-begin-length",
                json!({"Begin": over_long.clone()}),
            ),
        },
        BoundCase {
            case: format!("a validity end one character past the published length of \
                           {ISO8601_MAX_LEN}"),
            operation: "CreateLicense",
            member: "validity.end",
            value: over_long.clone(),
            requirement: at_most(ISO8601_MAX_LEN),
            body: license_with_validity(
                "published-bound-end-length",
                json!({"Begin": "2026-01-01T00:00:00Z", "End": over_long.clone()}),
            ),
        },
        // A top-level parameter of the same operation, on another string shape: the
        // depth the value sits at changes the PATH the report names and nothing else.
        BoundCase {
            case: "a client token carrying a space".to_string(),
            operation: "CreateLicense",
            member: "clientToken",
            value: "token with a space".to_string(),
            requirement: must_match(CLIENT_TOKEN_PATTERN),
            body: license_body("token with a space"),
        },
        // The same shape at another operation's idempotency key.
        BoundCase {
            case: "a checkout client token carrying a space".to_string(),
            operation: "CheckoutLicense",
            member: "clientToken",
            value: "checkout token".to_string(),
            requirement: must_match(CLIENT_TOKEN_PATTERN),
            body: json!({
                "ProductSKU": "sku-published-bound",
                "CheckoutType": "PROVISIONAL",
                "KeyFingerprint": "aws:000000000000:Published Bound Issuer:issuer-fingerprint",
                "Entitlements": [{"Name": "seats", "Unit": "Count", "Value": "1"}],
                "ClientToken": "checkout token",
            }),
        },
    ];

    // An operation whose model declares no `ValidationException` at all, so this service
    // answers every pre-handler refusal of it: the report is the class's, not the
    // operation's.
    let over_long_task = format!("lct-{}", "a".repeat(TASK_ID_MAX_LEN + 1 - "lct-".len()));
    for (label, task_id, requirement) in [
        (
            "an id outside its published grammar",
            "not-a-task-id".to_string(),
            must_match(TASK_ID_PATTERN),
        ),
        (
            "an id one character past its published length",
            over_long_task,
            at_most(TASK_ID_MAX_LEN),
        ),
    ] {
        cases.push(BoundCase {
            case: format!("a license conversion task named by {label}"),
            operation: "GetLicenseConversionTask",
            member: "licenseConversionTaskId",
            value: task_id.clone(),
            requirement,
            body: json!({"LicenseConversionTaskId": task_id}),
        });
    }
    cases
}

#[tokio::test]
async fn a_value_outside_a_published_bound_is_refused_with_the_constraint_report() {
    let router = emulator();
    for BoundCase {
        case,
        operation,
        member,
        value,
        requirement,
        body,
    } in bound_cases()
    {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 from {operation}, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            INVALID_PARAMETER_VALUE_EXCEPTION,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE_EXCEPTION}, got {response}"
        );
        assert_eq!(
            refusal_message(&case, &response),
            format!(
                "1 validation error detected: Value '{value}' at '{member}' failed to \
                 satisfy constraint: {requirement}"
            ),
            "case {case:?}: unexpected refusal sentence in {response}"
        );
    }
}

#[tokio::test]
async fn a_refusal_this_service_judges_itself_keeps_its_own_sentence() {
    let router = emulator();
    // The other half of the rule: where nothing the model publishes states the
    // requirement, the refusal is this service's own — an enumerated value set and a
    // numeric range name the parameter and the value, and an ARN at a parameter that
    // identifies a resource names that resource.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a renewal frequency outside the modelled enum",
            "CreateLicense",
            {
                let mut body = license_body("published-bound-renew-type");
                body["ConsumptionConfiguration"] = json!({"RenewType": "monthly"});
                body
            },
            "Invalid parameter value monthly for consumptionConfiguration.renewType"
                .to_string(),
        ),
        (
            "an entitlement unit outside the modelled enum",
            "CreateLicense",
            {
                let mut body = license_body("published-bound-unit");
                body["Entitlements"] = json!([{"Name": "seats", "Unit": "Second", "Value": "1"}]);
                body
            },
            "Invalid parameter value Second for entitlements.1.member.unit".to_string(),
        ),
        (
            "a page size one above the published maximum",
            "ListLicenseVersions",
            json!({"LicenseArn": license_arn(), "MaxResults": MAX_SIZE_100_MAX + 1}),
            format!(
                "Invalid parameter value {} for maxResults",
                MAX_SIZE_100_MAX + 1
            ),
        ),
        (
            "an ARN the grammar does not admit at a parameter naming a resource",
            "GetLicenseAssetGroup",
            json!({"LicenseAssetGroupArn": "not-an-arn"}),
            "Invalid license asset group ARN not-an-arn.".to_string(),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 from {operation}, got {status} {response}"
        );
        assert_eq!(
            refusal_message(case, &response),
            expected,
            "case {case:?}: unexpected refusal sentence in {response}"
        );
    }
}

#[tokio::test]
async fn a_value_inside_its_published_bound_is_not_refused_for_that_bound() {
    let router = emulator();
    // The accepted side of each bound the rows above step past: a value ON the published
    // length and one well inside the published grammar is not refused for it. The id is
    // exactly as long as its member admits, so nothing may report a length clause about
    // it — whatever the operation behind the check then answers about the task it names.
    let longest = format!("lct-{}", "a".repeat(TASK_ID_MAX_LEN - "lct-".len()));
    assert_eq!(
        longest.chars().count(),
        TASK_ID_MAX_LEN,
        "the accepted id must sit exactly on the published length, got {longest:?}"
    );
    let (_, response) = call(
        &router,
        "GetLicenseConversionTask",
        &json!({"LicenseConversionTaskId": longest}),
    )
    .await;
    let stated = response
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !stated.contains("failed to satisfy constraint"),
        "case {longest:?}: an id on the published length must not be refused for its \
         length, got {response}"
    );

    // A well-formed license body is served, so the refusals above are about the VALUE
    // each row carried rather than about the member carrying one at all.
    let (status, response) = call(
        &router,
        "CreateLicense",
        &license_with_validity(
            "published-bound-accepted",
            json!({"Begin": "2026-01-01T00:00:00Z", "End": "2099-12-31T00:00:00Z"}),
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "a license whose every value sits inside its published bounds is served, got \
         {status} {response}"
    );
}
