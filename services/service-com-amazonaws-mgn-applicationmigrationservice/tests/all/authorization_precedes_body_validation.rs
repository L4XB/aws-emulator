// SPDX-License-Identifier: CC0-1.0

//! WHICH account a call may act on, decided before the request body is validated — end to end
//! over HTTP, so what is asserted is what a client sees.
//!
//! THE RULE UNDER TEST: which account a call acts on is part of the authorization question,
//! and AWS answers that question before the service reads the body. An `accountID` that is not
//! an AWS account id (the model's `AccountID`: `@length` 12..12, `@pattern` `[0-9]{12,}`,
//! `smithy_query(query="shape",shape="AccountID")`) names no account whose policies could
//! admit the call, so the request is refused `AccessDeniedException` — HTTP 403, IAM's denial
//! sentence naming the caller's principal, the `mgn:<OperationName>` action and the scope the
//! decision was taken against — whatever else the body carries, and the call changes nothing.
//! A value that IS an account id is not this refusal: the request reaches the operation, which
//! answers for itself, and the rest of the body is validated exactly as before.
//!
//! The rule is about the member that names the account ACTED ON, so it holds for every
//! operation whose input declares it and for no other member that happens to target the same
//! shape: `targetS3Configuration.s3BucketOwner` names the owner of a bucket, and a value
//! outside the shape there is a malformed body and nothing else.
//!
//! The recorded case — an `ArchiveApplication` whose `accountID` is not twelve digits,
//! answered 403 with that sentence where the body validation would have answered
//! `BadRequestException` — is one row of the table below.
//!
//! The harness (`Mgn`, `error_code`, the account constants) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};

/// The error shape this refusal names, and the status the model gives it
/// (`smithy_query(query="shape",shape="AccessDeniedException")`: `errorKind` client,
/// `httpError` 403).
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The code MGN's front end refuses a body that fails model validation with, and its status —
/// what this refusal is told apart from.
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The modelled account-state refusal, which a well-formed `accountID` naming an account
/// nothing has onboarded still reaches.
const UNINITIALIZED: &str = "UninitializedAccountException";

/// The IAM action namespace of this service, under which its actions are published
/// (`smithy_query(query="service_info")`: `awsService.arnNamespace`).
const ACTION_PREFIX: &str = "mgn";

/// A well-formed `applicationID` (`@length` 21..21, `@pattern` `^app-[0-9a-zA-Z]{17}$`) the
/// account holds no application under, so a request carrying it is refused for the account it
/// names rather than for its shape.
const UNHELD_APPLICATION: &str = "app-0123456789abcdefg";

/// A well-formed `waveID` (`@length` 22..22, `@pattern` `^wave-[0-9a-zA-Z]{17}$`), likewise.
const UNHELD_WAVE: &str = "wave-0123456789abcdefg";

/// The principal the harness's requests speak for: the IAM user whose long-term key this
/// emulator publishes, which is what `sts:GetCallerIdentity` reports for a key neither STS nor
/// IAM holds a record for.
fn caller() -> String {
    format!("arn:aws:iam::{EMULATOR_ACCOUNT}:user/emulator")
}

/// The scope the decision is taken against when the request names no account this service can
/// resolve: every resource of this service, in every region and account — the ARN form every
/// resource of it carries with each segment a decision could not resolve wildcarded.
fn every_resource() -> String {
    format!("arn:aws:{ACTION_PREFIX}:*:*:*/*")
}

/// IAM's denial sentence for `operation`: the principal, the action and the scope, closed with
/// the clause that names the policy which refused.
fn denial(operation: &str) -> String {
    format!(
        "User: {} is not authorized to perform: {ACTION_PREFIX}:{operation} on resource: {} \
         with an explicit deny in a resource-based policy",
        caller(),
        every_resource()
    )
}

/// Values that are not an AWS account id, one row per axis the shape bounds: the length
/// (under, over, empty), the alphabet (letters, punctuation, a space) and a value that is
/// digits but not twelve of them.
fn values_that_name_no_account() -> Vec<(&'static str, &'static str)> {
    vec![
        ("the recorded case: twelve characters that are not digits", "abcdefghijkl"),
        ("four digits, under the modelled length", "1234"),
        ("eleven digits, one under it", "12345678901"),
        ("thirteen digits, one over it", "1234567890123"),
        ("empty", ""),
        ("eleven digits and a letter", "00000000000A"),
        ("a space and eleven digits", " 00000000000"),
        ("digits with punctuation", "0000-0000-000"),
    ]
}

/// Every operation this suite spans, with a body whose other members are all well formed, so
/// the only thing a row varies is the account the request names. One row per kind of
/// operation: an archive, a create, two reads, a delete and an update
/// (`smithy_query(query="operation",…)` for each; every one of them declares `accountID`).
fn operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ArchiveApplication", json!({"applicationID": UNHELD_APPLICATION})),
        ("CreateApplication", json!({"name": "billing-app"})),
        ("ListApplications", json!({})),
        ("DescribeSourceServers", json!({})),
        ("DeleteWave", json!({"waveID": UNHELD_WAVE})),
        ("UpdateApplication", json!({"applicationID": UNHELD_APPLICATION, "name": "renamed"})),
    ]
}

/// `body` with `accountID` named.
fn naming(body: &Value, account: &str) -> Value {
    let mut named = body.clone();
    named["accountID"] = json!(account);
    named
}

/// RULE: a request naming an `accountID` that is not an AWS account id is refused 403
/// `AccessDeniedException` with IAM's denial sentence, for every operation that declares the
/// member and for every way the value can fail the shape.
#[tokio::test]
async fn an_account_id_that_names_no_account_is_denied() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    for (operation, body) in operations() {
        for (case, account) in values_that_name_no_account() {
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(operation, &naming(&body, account))
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (ACCESS_DENIED_STATUS, ACCESS_DENIED),
                "case {case:?} on {operation}: expected {ACCESS_DENIED_STATUS} \
                 {ACCESS_DENIED}, got {status} with {answer:?}"
            );
            assert_eq!(
                error_type.as_deref(),
                Some(ACCESS_DENIED),
                "case {case:?} on {operation}: expected x-amzn-errortype {ACCESS_DENIED}, got \
                 {error_type:?}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(denial(operation).as_str()),
                "case {case:?} on {operation}: expected IAM's denial sentence, got {:?}",
                answer["message"]
            );
        }
    }
}

/// RULE: the decision comes BEFORE the body is validated, so a request whose body is malformed
/// in other ways too is still the denial — while the same malformed body under an account id
/// the service can resolve is the front end's refusal.
#[tokio::test]
async fn the_decision_is_taken_ahead_of_the_body() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // (case, operation, the body beside the account, whether the account is resolvable)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "an applicationID outside its pattern beside an unresolvable account",
            "ArchiveApplication",
            json!({"applicationID": "not-an-app-id"}),
            false,
        ),
        (
            "a name outside its pattern beside an unresolvable account",
            "CreateApplication",
            json!({"name": " billing-app"}),
            false,
        ),
        (
            "a maxResults outside its range beside an unresolvable account",
            "ListApplications",
            json!({"maxResults": 0}),
            false,
        ),
        (
            "the same applicationID under the caller's own account",
            "ArchiveApplication",
            json!({"applicationID": "not-an-app-id"}),
            true,
        ),
        (
            "the same name under the caller's own account",
            "CreateApplication",
            json!({"name": " billing-app"}),
            true,
        ),
    ];

    for (case, operation, body, resolvable) in rows {
        let account = if resolvable {
            EMULATOR_ACCOUNT
        } else {
            "not-an-account"
        };
        let (status, answer) = mgn.call(operation, &naming(&body, account)).await;
        let expected = if resolvable {
            (BAD_REQUEST_STATUS, BAD_REQUEST)
        } else {
            (ACCESS_DENIED_STATUS, ACCESS_DENIED)
        };
        assert_eq!(
            (status, error_code(&answer)),
            expected,
            "case {case:?} on {operation}: expected {expected:?}, got {status} with {answer:?}"
        );
    }
}

/// RULE: an `accountID` that IS an account id is not this refusal — the request reaches the
/// operation, which answers for itself: the caller's own account is served, and an account
/// nothing has onboarded meets the account gate.
#[tokio::test]
async fn an_account_id_that_names_an_account_reaches_the_operation() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    for (case, account, served) in [
        ("the caller's own account", EMULATOR_ACCOUNT, true),
        ("an account nothing has onboarded", OTHER_ACCOUNT, false),
    ] {
        let (status, answer) = mgn
            .call("ListApplications", &naming(&json!({}), account))
            .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the served account must be answered 200, got {status} with \
                 {answer:?}"
            );
        } else {
            assert_eq!(
                (status, error_code(&answer)),
                (BAD_REQUEST_STATUS, UNINITIALIZED),
                "case {case:?}: expected the account gate, got {status} with {answer:?}"
            );
        }
    }
}

/// RULE: only the member that names the account ACTED ON carries the decision. A member that
/// targets the same shape but names the owner of something the request refers to is a body
/// value like any other: outside the shape it is the front end's refusal.
#[tokio::test]
async fn another_member_of_the_same_shape_is_a_body_value() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let request = json!({
        "name": "network-plan",
        "targetS3Configuration": {
            "s3Bucket": "migration-artifacts",
            "s3BucketOwner": "not-an-account",
        },
        "targetNetwork": {"topology": "ISOLATED_VPC"},
    });
    let (status, answer) = mgn
        .call(
            "network-migration/CreateNetworkMigrationDefinition",
            &request,
        )
        .await;
    assert_eq!(
        (status, error_code(&answer)),
        (BAD_REQUEST_STATUS, BAD_REQUEST),
        "a bucket owner outside the shape is a malformed body, got {status} with {answer:?}"
    );
}

/// RULE: a denied request changes nothing — the create it named never happened.
#[tokio::test]
async fn a_denied_request_creates_nothing() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let (status, answer) = mgn
        .call(
            "CreateApplication",
            &naming(&json!({"name": "billing-app"}), "not-an-account"),
        )
        .await;
    assert_eq!(
        (status, error_code(&answer)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED),
        "the create must be denied, got {status} with {answer:?}"
    );

    let (status, listed) = mgn.call("ListApplications", &json!({})).await;
    assert_eq!(
        status, 200,
        "the listing expected 200, got {status} with {listed:?}"
    );
    assert_eq!(
        listed["items"].as_array().map(Vec::len),
        Some(0),
        "a denied create must have stored nothing, got {listed:?}"
    );
}
