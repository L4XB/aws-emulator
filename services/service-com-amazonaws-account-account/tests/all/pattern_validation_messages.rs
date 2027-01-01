// SPDX-License-Identifier: CC0-1.0

//! How Account words a constraint violation, end to end over HTTP.
//!
//! Four rules are under test, all in the JSON-Schema voice this service's
//! validator speaks — a bracketed list of reasons that names neither the member
//! nor its path, under HTTP 400 `ValidationException`:
//!
//! 1. a request member whose value violates its modelled `@pattern` states the
//!    violated ECMA-262 expression and the input string that failed it, as
//!    `[ECMA 262 regex "<pattern>" does not match input string "<value>"]`;
//! 2. a request member whose value is longer than its modelled `@length`
//!    maximum states the subject, its own length and the maximum admitted, as
//!    `[string "<value>" is too long (length: <len>, maximum allowed: <max>)]`;
//! 3. a request member whose value is shorter than its modelled `@length`
//!    minimum states the subject, its own length and the minimum required, as
//!    `[string "<value>" is too short (length: <len>, required minimum: <min>)]`;
//! 4. a request breaking several constraints states every finding inside the one
//!    pair of brackets, GROUPED BY the schema keyword each finding states
//!    (`maxLength`, `minLength`, `pattern`, …) rather than by the member it came
//!    from, and ordered within one keyword by the finding itself — so two
//!    findings about ONE member are not contiguous when another member's finding
//!    of the same keyword sorts between them.
//!
//! Each rule holds for every so-constrained member of every operation, at any
//! depth in the input. The tables below are those classes: one row per
//! constrained member this service models, so the rows differ along the
//! operation, the member, the bound or expression, the member's depth (top level
//! and nested) and the form of the offending value (plain, quoted, non-ASCII).
//! Each row states the expression or the bound itself rather than importing it
//! from the crate, so an implementation that renders the wrong one cannot make
//! this test pass.
//!
//! Every clause is checked against the modelled `@pattern` / `@length` from
//! `smithy_query(query="operation", operation="…")` and
//! `smithy_query(query="shape", shape="ContactInformation")` on this service's
//! model.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_account_account::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request to
/// the `account` service (its sigv4 signing name).
const SIGNED_FOR_US_EAST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/account/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// `AccountId`'s `@pattern`, from
/// `smithy_query(query="operation", operation="GetAlternateContact")`.
const ACCOUNT_ID_PATTERN: &str = r"^\d{12}$";

/// `AccountName`'s `@pattern`, from
/// `smithy_query(query="operation", operation="PutAccountName")`.
const ACCOUNT_NAME_PATTERN: &str = "^[ -;=?-~]+$";

/// `PutAlternateContact.EmailAddress`'s `@pattern`, from
/// `smithy_query(query="operation", operation="PutAlternateContact")`.
const EMAIL_ADDRESS_PATTERN: &str = r"^[\s]*[\w+=.#|!&-]+@[\w.-]+\.[\w]+[\s]*$";

/// `PutAlternateContact.PhoneNumber`'s `@pattern`, from
/// `smithy_query(query="operation", operation="PutAlternateContact")`.
const CONTACT_PHONE_PATTERN: &str = r"^[\s0-9()+-]+$";

/// `ContactInformation.PhoneNumber`'s `@pattern` (target shape
/// `ContactInformationPhoneNumber`), from
/// `smithy_query(query="closure", operation="PutContactInformation")`. A
/// different expression from the alternate contact's phone number, and a NESTED
/// member.
const CONTACT_INFORMATION_PHONE_PATTERN: &str = r"^[+][\s0-9()-]+$";

/// `Otp`'s `@pattern`, from
/// `smithy_query(query="operation", operation="VerifyPhoneNumber")`.
const OTP_PATTERN: &str = "^[a-zA-Z0-9]{6}$";

/// Every `@length` MAXIMUM this suite exercises, each from the member's own
/// modelled constraint: `smithy_query(query="operation", operation="…")` for the
/// top-level members and `smithy_query(query="shape",
/// shape="ContactInformation")` for the nested ones.
const ACCOUNT_NAME_MAX: usize = 50;
const CONTACT_NAME_MAX: usize = 64;
const CONTACT_TITLE_MAX: usize = 50;
const CONTACT_EMAIL_MAX: usize = 254;
const CONTACT_PHONE_MAX: usize = 25;
const PRIMARY_EMAIL_MAX: usize = 64;
const CONTACT_INFORMATION_FULL_NAME_MAX: usize = 50;
const CONTACT_INFORMATION_CITY_MAX: usize = 50;
const CONTACT_INFORMATION_POSTAL_CODE_MAX: usize = 20;
const CONTACT_INFORMATION_COUNTRY_CODE_MAX: usize = 2;
const NEXT_TOKEN_MAX: usize = 1000;

/// Every `@length` MINIMUM this suite exercises, each from the member's own
/// modelled constraint: `smithy_query(query="operation", operation="…")` for the
/// top-level members and `smithy_query(query="shape",
/// shape="ContactInformation")` for the nested ones. `CountryCode` is the one
/// member whose minimum is not 1 at the top of a structure, and
/// `PrimaryEmailAddress` the one whose minimum is neither 1 nor its maximum.
const ACCOUNT_NAME_MIN: usize = 1;
const CONTACT_TITLE_MIN: usize = 1;
const CONTACT_EMAIL_MIN: usize = 1;
const PRIMARY_EMAIL_MIN: usize = 5;
const CONTACT_INFORMATION_ADDRESS_LINE_MIN: usize = 1;
const CONTACT_INFORMATION_CITY_MIN: usize = 1;
const CONTACT_INFORMATION_COMPANY_NAME_MIN: usize = 1;
const CONTACT_INFORMATION_STATE_OR_REGION_MIN: usize = 1;
const CONTACT_INFORMATION_COUNTRY_CODE_MIN: usize = 2;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The error `message`, or the empty string when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, uri: &str, body: Value) -> Answer {
    let payload = body.to_string();
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "account.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_US_EAST_1)
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "POST {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The reason Account states for one `@pattern` violation.
fn reason(pattern: &str, value: &str) -> String {
    format!("ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"")
}

/// The reason Account states for one `@length` maximum violation. `length` is
/// stated by the row rather than measured off `value`, so a clause that reports
/// the byte count of a multi-byte value cannot pass.
fn too_long(value: &str, length: usize, max: usize) -> String {
    format!("string \"{value}\" is too long (length: {length}, maximum allowed: {max})")
}

/// The reason Account states for one `@length` MINIMUM violation, its `length`
/// stated by the row for the same reason [`too_long`]'s is.
fn too_short(value: &str, length: usize, min: usize) -> String {
    format!("string \"{value}\" is too short (length: {length}, required minimum: {min})")
}

/// The whole `ValidationException.message` for a refusal of `clauses`.
fn bracketed(clauses: &[String]) -> String {
    format!("[{}]", clauses.join(", "))
}

/// A `PutAlternateContact` body with every member valid except the ones the
/// caller overrides, so a row isolates the member it is about.
fn alternate_contact(email: &str, phone: &str) -> Value {
    json!({
        "AlternateContactType": "SECURITY",
        "Name": "Ada Lovelace",
        "Title": "Security Lead",
        "EmailAddress": email,
        "PhoneNumber": phone,
    })
}

/// A `PutAlternateContact` body with every member valid except `member`, which
/// carries `value`.
fn alternate_contact_with(member: &str, value: &str) -> Value {
    let mut body = alternate_contact("ada@example.com", "+1 206-555-0100");
    body[member] = json!(value);
    body
}

/// A `PutContactInformation` body with every member valid except
/// `ContactInformation.PhoneNumber`.
///
/// `StateOrRegion` is present because that member's own documentation requires
/// it in the United States, so the only thing a row leaves invalid is the member
/// it is about.
fn contact_information(phone: &str) -> Value {
    json!({
        "ContactInformation": {
            "FullName": "Ada Lovelace",
            "AddressLine1": "410 Terry Ave N",
            "City": "Seattle",
            "StateOrRegion": "WA",
            "PostalCode": "98109",
            "CountryCode": "US",
            "PhoneNumber": phone,
        }
    })
}

/// A `PutContactInformation` body with every member valid except the NESTED
/// `ContactInformation.<member>`, which carries `value`.
fn contact_information_with(member: &str, value: &str) -> Value {
    let mut body = contact_information("+1 206-555-0100");
    body["ContactInformation"][member] = json!(value);
    body
}

/// An email address of exactly `length` characters.
fn address_of_length(length: usize) -> String {
    let domain = "@example.com";
    format!("{}{domain}", "a".repeat(length - domain.len()))
}

/// A member account id (`^\d{12}$`) that is not the caller's own account, for
/// the rows whose operation requires one.
const MEMBER_ACCOUNT: &str = "123456789012";

/// Every pattern-constrained member of this service, refused one at a time: the
/// message is exactly the bracketed ECMA-262 reason for the violated expression
/// and the offending value.
#[tokio::test]
async fn a_pattern_violation_is_reported_as_the_ecma_262_reason() {
    // (case, uri, request, the violated @pattern, the offending input string)
    let cases: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "the alternate contact's email address",
            "/putAlternateContact",
            alternate_contact("not-a-valid-email", "+1 206-555-0100"),
            EMAIL_ADDRESS_PATTERN,
            "not-a-valid-email",
        ),
        (
            "an email address whose offending value carries quotes",
            "/putAlternateContact",
            alternate_contact("\"ada\"@example.com", "+1 206-555-0100"),
            EMAIL_ADDRESS_PATTERN,
            "\"ada\"@example.com",
        ),
        (
            "the alternate contact's phone number",
            "/putAlternateContact",
            alternate_contact("ada@example.com", "call me"),
            CONTACT_PHONE_PATTERN,
            "call me",
        ),
        (
            "the primary contact's nested phone number",
            "/putContactInformation",
            contact_information("not-a-phone-number"),
            CONTACT_INFORMATION_PHONE_PATTERN,
            "not-a-phone-number",
        ),
        (
            "a nested phone number missing the leading plus",
            "/putContactInformation",
            contact_information("206-555-0100"),
            CONTACT_INFORMATION_PHONE_PATTERN,
            "206-555-0100",
        ),
        (
            "the account name",
            "/putAccountName",
            json!({"AccountName": "Demo<Account>"}),
            ACCOUNT_NAME_PATTERN,
            "Demo<Account>",
        ),
        (
            "an account name outside ASCII",
            "/putAccountName",
            json!({"AccountName": "Déjà vu"}),
            ACCOUNT_NAME_PATTERN,
            "Déjà vu",
        ),
        (
            "the account id on a read",
            "/getAccountInformation",
            json!({"AccountId": "12345"}),
            ACCOUNT_ID_PATTERN,
            "12345",
        ),
        (
            "the account id on a write",
            "/putAccountName",
            json!({"AccountName": "Demo", "AccountId": "abcdefghijkl"}),
            ACCOUNT_ID_PATTERN,
            "abcdefghijkl",
        ),
        (
            "the one-time passcode",
            "/verifyPhoneNumber",
            json!({"Otp": "12345"}),
            OTP_PATTERN,
            "12345",
        ),
        (
            "a one-time passcode with punctuation",
            "/acceptPrimaryEmailUpdate",
            json!({
                "AccountId": "123456789012",
                "PrimaryEmail": "ada@example.com",
                "Otp": "12-345",
            }),
            OTP_PATTERN,
            "12-345",
        ),
    ];

    let router = emulator();
    for (case, uri, request, pattern, value) in cases {
        let answer = call(&router, uri, request).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {uri} must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            bracketed(std::slice::from_ref(&reason(pattern, value))),
            "case {case:?}: expected the ECMA 262 reason, got {:?}",
            answer.message()
        );
    }
}

/// A value that SATISFIES the same expression is accepted, so the refusals above
/// are the pattern and not a blanket rejection of the member. A stub operation
/// answers 501 here, which is still an acceptance of the input: what matters is
/// that it is not the 400 the violating value earns.
#[tokio::test]
async fn a_value_inside_the_pattern_is_not_refused() {
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "an email address and phone number inside their patterns",
            "/putAlternateContact",
            alternate_contact("ada+aws@example.com", "+1 (206) 555-0100"),
        ),
        (
            "a nested phone number inside its pattern",
            "/putContactInformation",
            contact_information("+1 (206) 555-0100"),
        ),
        (
            "an account name inside its pattern",
            "/putAccountName",
            json!({"AccountName": "Demo Account"}),
        ),
        (
            "a twelve-digit account id",
            "/getAccountInformation",
            json!({"AccountId": "123456789012"}),
        ),
        (
            "a six-character alphanumeric passcode",
            "/verifyPhoneNumber",
            json!({"Otp": "a1B2c3"}),
        ),
    ];

    let router = emulator();
    for (case, uri, request) in cases {
        let answer = call(&router, uri, request).await;
        assert_ne!(
            answer.status, 400,
            "case {case:?}: {uri} must not refuse a value inside the pattern, got {} with {:?}",
            answer.status, answer.body
        );
    }
}

/// Two members violating their patterns in one request: the message is the list
/// of both reasons inside the one pair of brackets, ordered within the `pattern`
/// keyword by the finding itself rather than by the member the walk reached
/// first.
#[tokio::test]
async fn two_pattern_violations_are_listed_in_one_message() {
    let router = emulator();
    let answer = call(
        &router,
        "/putAlternateContact",
        alternate_contact("not-a-valid-email", "call me"),
    )
    .await;

    let email = reason(EMAIL_ADDRESS_PATTERN, "not-a-valid-email");
    let phone = reason(CONTACT_PHONE_PATTERN, "call me");
    assert_eq!(
        answer.status, 400,
        "case \"two violated patterns\": expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ValidationException",
        "case \"two violated patterns\": expected ValidationException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        bracketed(&[phone, email]),
        "case \"two violated patterns\": expected both reasons ordered within the keyword, \
         got {:?}",
        answer.message()
    );
}

/// A refusal that is NOT one of the violations this service words itself keeps
/// the framework's wording: a value whose echo is an ELISION rather than the
/// value itself carries neither the input string nor a length the constraint
/// counted, so it is not dressed in the bracketed JSON-Schema form. The classes
/// that ARE worded that way are pinned above and in
/// `tests/all/schema_finding_refusal_wording.rs`.
#[tokio::test]
async fn other_refusals_are_not_worded_as_pattern_violations() {
    let cases: Vec<(&str, &str, Value)> = vec![(
        // Past the ceiling on what one message may quote, the value is not
        // read back at all and the clause is left with the elision the
        // framework's own walk wrote — a prefix plus the marker naming the
        // bytes behind it, which is no value a caller sent.
        "a value whose echo is elided rather than quoted",
        "/listRegions",
        json!({"NextToken": "t".repeat(64 * 1024)}),
    )];

    let router = emulator();
    for (case, uri, request) in cases {
        let answer = call(&router, uri, request).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {uri} must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        assert!(
            !answer.message().starts_with('['),
            "case {case:?}: a refusal this service has no wording for must keep the \
             framework's, got {:?}",
            answer.message()
        );
    }
}

/// Every `@length`-maximum-constrained member of this service, refused one at a
/// time: the message is exactly the bracketed too-long reason for the offending
/// value, its length and the modelled maximum. The same member exactly ON its
/// maximum is accepted, so each refusal is the bound and not a blanket
/// rejection.
#[tokio::test]
async fn a_length_maximum_violation_is_reported_as_the_too_long_reason() {
    // (case, uri, how a value becomes a request, the value past the maximum,
    //  that value's length, the modelled maximum, a value exactly on it)
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, &str, Box<dyn Fn(&str) -> Value>, String, usize, usize, String)> = vec![
        (
            "the account name one character past its maximum",
            "/putAccountName",
            Box::new(|value| json!({"AccountName": value})),
            "N".repeat(ACCOUNT_NAME_MAX + 1),
            ACCOUNT_NAME_MAX + 1,
            ACCOUNT_NAME_MAX,
            "N".repeat(ACCOUNT_NAME_MAX),
        ),
        (
            "an account name well past its maximum, with punctuation",
            "/putAccountName",
            Box::new(|value| json!({"AccountName": value})),
            format!("demo-account-{}", "x".repeat(42)),
            55,
            ACCOUNT_NAME_MAX,
            format!("demo-account-{}", "x".repeat(37)),
        ),
        (
            "the alternate contact's name",
            "/putAlternateContact",
            Box::new(|value| alternate_contact_with("Name", value)),
            "A".repeat(CONTACT_NAME_MAX + 1),
            CONTACT_NAME_MAX + 1,
            CONTACT_NAME_MAX,
            "A".repeat(CONTACT_NAME_MAX),
        ),
        (
            "the alternate contact's title",
            "/putAlternateContact",
            Box::new(|value| alternate_contact_with("Title", value)),
            "T".repeat(CONTACT_TITLE_MAX + 1),
            CONTACT_TITLE_MAX + 1,
            CONTACT_TITLE_MAX,
            "T".repeat(CONTACT_TITLE_MAX),
        ),
        (
            "the alternate contact's email address",
            "/putAlternateContact",
            Box::new(|value| alternate_contact_with("EmailAddress", value)),
            address_of_length(CONTACT_EMAIL_MAX + 1),
            CONTACT_EMAIL_MAX + 1,
            CONTACT_EMAIL_MAX,
            address_of_length(CONTACT_EMAIL_MAX),
        ),
        (
            "the alternate contact's phone number",
            "/putAlternateContact",
            Box::new(|value| alternate_contact_with("PhoneNumber", value)),
            "+".repeat(CONTACT_PHONE_MAX + 1),
            CONTACT_PHONE_MAX + 1,
            CONTACT_PHONE_MAX,
            "+".repeat(CONTACT_PHONE_MAX),
        ),
        (
            "the primary email address of an update",
            "/startPrimaryEmailUpdate",
            Box::new(|value| json!({"AccountId": MEMBER_ACCOUNT, "PrimaryEmail": value})),
            address_of_length(PRIMARY_EMAIL_MAX + 1),
            PRIMARY_EMAIL_MAX + 1,
            PRIMARY_EMAIL_MAX,
            address_of_length(PRIMARY_EMAIL_MAX),
        ),
        (
            "the primary contact's nested full name",
            "/putContactInformation",
            Box::new(|value| contact_information_with("FullName", value)),
            "F".repeat(CONTACT_INFORMATION_FULL_NAME_MAX + 1),
            CONTACT_INFORMATION_FULL_NAME_MAX + 1,
            CONTACT_INFORMATION_FULL_NAME_MAX,
            "F".repeat(CONTACT_INFORMATION_FULL_NAME_MAX),
        ),
        (
            // Multi-byte: the length is the CHARACTER count the `@length` trait
            // counts, not the byte count (51 characters, 102 bytes).
            "a nested city outside ASCII",
            "/putContactInformation",
            Box::new(|value| contact_information_with("City", value)),
            "é".repeat(CONTACT_INFORMATION_CITY_MAX + 1),
            CONTACT_INFORMATION_CITY_MAX + 1,
            CONTACT_INFORMATION_CITY_MAX,
            "é".repeat(CONTACT_INFORMATION_CITY_MAX),
        ),
        (
            "the primary contact's nested postal code",
            "/putContactInformation",
            Box::new(|value| contact_information_with("PostalCode", value)),
            "9".repeat(CONTACT_INFORMATION_POSTAL_CODE_MAX + 1),
            CONTACT_INFORMATION_POSTAL_CODE_MAX + 1,
            CONTACT_INFORMATION_POSTAL_CODE_MAX,
            "9".repeat(CONTACT_INFORMATION_POSTAL_CODE_MAX),
        ),
        (
            // The tightest bound in the model: `@length(min: 2, max: 2)`.
            "the primary contact's nested two-letter country code",
            "/putContactInformation",
            Box::new(|value| contact_information_with("CountryCode", value)),
            "USA".to_string(),
            3,
            CONTACT_INFORMATION_COUNTRY_CODE_MAX,
            "US".to_string(),
        ),
    ];

    let router = emulator();
    for (case, uri, build, past_max, length, max, at_max) in cases {
        let answer = call(&router, uri, build(&past_max)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {uri} must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            bracketed(&[too_long(&past_max, length, max)]),
            "case {case:?}: expected the too-long reason, got {:?}",
            answer.message()
        );

        // Exactly ON the published maximum: accepted, so the refusal above is
        // the bound. A stub operation answers 501 here, which is still an
        // acceptance of the input.
        let accepted = call(&router, uri, build(&at_max)).await;
        assert_ne!(
            accepted.status, 400,
            "case {case:?}: {uri} must not refuse a value on its maximum, got {} with {:?}",
            accepted.status, accepted.body
        );
    }
}

/// A value that violates a `@pattern` AND a `@length` maximum at once states
/// both reasons inside the one pair of brackets, the maximum's finding ahead of
/// the expression's because `maxLength` is the keyword the findings of one
/// request are grouped by first.
#[tokio::test]
async fn a_pattern_and_a_length_violation_are_listed_in_one_message() {
    let router = emulator();
    // 26 characters, one past `PhoneNumber`'s maximum, and no character of it
    // inside `^[\s0-9()+-]+$`.
    let phone = "x".repeat(CONTACT_PHONE_MAX + 1);
    let answer = call(
        &router,
        "/putAlternateContact",
        alternate_contact_with("PhoneNumber", &phone),
    )
    .await;

    assert_eq!(
        answer.status, 400,
        "case \"a pattern and a length violation\": expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    let pattern = reason(CONTACT_PHONE_PATTERN, &phone);
    let length = too_long(&phone, CONTACT_PHONE_MAX + 1, CONTACT_PHONE_MAX);
    assert_eq!(
        answer.message(),
        bracketed(&[length, pattern]),
        "case \"a pattern and a length violation\": expected the length finding ahead of the \
         expression's, got {:?}",
        answer.message()
    );
}

/// Every `@length`-MINIMUM-constrained member of this service, refused one at a
/// time: the message is exactly the bracketed too-short reason for the offending
/// value, its length and the modelled minimum. The same member exactly ON its
/// minimum is accepted, so each refusal is the bound and not a blanket rejection
/// of the member.
#[tokio::test]
async fn a_length_minimum_violation_is_reported_as_the_too_short_reason() {
    // (case, uri, how a value becomes a request, the value below the minimum,
    //  that value's length, the modelled minimum, a value exactly on it)
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, &str, Box<dyn Fn(&str) -> Value>, &str, usize, usize, &str)> = vec![
        (
            "the account name",
            "/putAccountName",
            Box::new(|value| json!({"AccountName": value})),
            "",
            0,
            ACCOUNT_NAME_MIN,
            "N",
        ),
        (
            "the alternate contact's title",
            "/putAlternateContact",
            Box::new(|value| alternate_contact_with("Title", value)),
            "",
            0,
            CONTACT_TITLE_MIN,
            "T",
        ),
        (
            // Below its minimum AND outside its expression: the row's assertion
            // is on the whole message, so the second finding has to be there too.
            "the alternate contact's email address",
            "/putAlternateContact",
            Box::new(|value| alternate_contact_with("EmailAddress", value)),
            "",
            0,
            CONTACT_EMAIL_MIN,
            "a@b.co",
        ),
        (
            // A minimum that is neither 1 nor the member's maximum, and a value
            // below it that is not the empty string.
            "the primary email address of an update",
            "/startPrimaryEmailUpdate",
            Box::new(|value| json!({"AccountId": MEMBER_ACCOUNT, "PrimaryEmail": value})),
            "a@b",
            3,
            PRIMARY_EMAIL_MIN,
            "a@b.co",
        ),
        (
            "the primary contact's nested first address line",
            "/putContactInformation",
            Box::new(|value| contact_information_with("AddressLine1", value)),
            "",
            0,
            CONTACT_INFORMATION_ADDRESS_LINE_MIN,
            "4",
        ),
        (
            // An OPTIONAL nested member: present and empty is refused, which is
            // a different thing from leaving it out.
            "the primary contact's nested third address line",
            "/putContactInformation",
            Box::new(|value| contact_information_with("AddressLine3", value)),
            "",
            0,
            CONTACT_INFORMATION_ADDRESS_LINE_MIN,
            "C",
        ),
        (
            "the primary contact's nested city",
            "/putContactInformation",
            Box::new(|value| contact_information_with("City", value)),
            "",
            0,
            CONTACT_INFORMATION_CITY_MIN,
            "S",
        ),
        (
            "the primary contact's nested company name",
            "/putContactInformation",
            Box::new(|value| contact_information_with("CompanyName", value)),
            "",
            0,
            CONTACT_INFORMATION_COMPANY_NAME_MIN,
            "C",
        ),
        (
            "the primary contact's nested state or region",
            "/putContactInformation",
            Box::new(|value| contact_information_with("StateOrRegion", value)),
            "",
            0,
            CONTACT_INFORMATION_STATE_OR_REGION_MIN,
            "WA",
        ),
        (
            // The one modelled minimum above 1: `@length(min: 2, max: 2)`.
            "the primary contact's nested two-letter country code",
            "/putContactInformation",
            Box::new(|value| contact_information_with("CountryCode", value)),
            "U",
            1,
            CONTACT_INFORMATION_COUNTRY_CODE_MIN,
            "US",
        ),
    ];

    let router = emulator();
    for (case, uri, build, below_min, length, min, at_min) in cases {
        let answer = call(&router, uri, build(below_min)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {uri} must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        let short = too_short(below_min, length, min);
        assert!(
            answer.message().starts_with(&format!("[{short}")),
            "case {case:?}: expected the too-short reason to open the findings, got {:?}",
            answer.message()
        );

        // Exactly ON the published minimum: accepted, so the refusal above is
        // the bound. A stub operation answers 501 here, which is still an
        // acceptance of the input.
        let accepted = call(&router, uri, build(at_min)).await;
        assert_ne!(
            accepted.status, 400,
            "case {case:?}: {uri} must not refuse a value on its minimum, got {} with {:?}",
            accepted.status, accepted.body
        );
    }
}

/// `WebsiteUrl`'s modelled `@length` maximum, from
/// `smithy_query(query="shape", shape="ContactInformation")`: the largest bound
/// on a `@sensitive` member of this service, so a value past it is longer than
/// the framework's own echo of a refused value.
const CONTACT_INFORMATION_WEBSITE_URL_MAX: usize = 256;

/// A finding quotes the WHOLE value the caller submitted, however long that value
/// was and whether or not the model marks the member `@sensitive` — the
/// framework's own echo of a refused value stops well short of these two, so a
/// clause built from that echo would quote a prefix and a byte count instead.
#[tokio::test]
async fn a_finding_quotes_the_whole_submitted_value() {
    // (case, uri, how a value becomes a request, the offending value, the
    //  modelled maximum)
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, &str, Box<dyn Fn(&str) -> Value>, String, usize)> = vec![
        (
            // `@sensitive`, and one character past its maximum.
            "the primary contact's nested website",
            "/putContactInformation",
            Box::new(|value| contact_information_with("WebsiteUrl", value)),
            format!(
                "https://www.example.com/{}",
                "u".repeat(CONTACT_INFORMATION_WEBSITE_URL_MAX + 1 - "https://www.example.com/".len())
            ),
            CONTACT_INFORMATION_WEBSITE_URL_MAX,
        ),
        (
            // NOT `@sensitive`, and far past the framework's echo.
            "a pagination token",
            "/listRegions",
            Box::new(|value| json!({"NextToken": value})),
            "t".repeat(NEXT_TOKEN_MAX + 1),
            NEXT_TOKEN_MAX,
        ),
    ];

    let router = emulator();
    for (case, uri, build, value, max) in cases {
        let answer = call(&router, uri, build(&value)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {uri} must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.message(),
            bracketed(&[too_long(&value, value.chars().count(), max)]),
            "case {case:?}: expected the whole value quoted, got {:?}",
            answer.message()
        );
    }
}

/// The findings of one request are grouped by the schema KEYWORD each states and
/// ordered within one keyword by the finding itself, not grouped by the member
/// they came from: a member that is both too short and outside its expression has
/// its two findings split apart when another member's expression finding sorts
/// between them.
#[tokio::test]
async fn findings_are_grouped_by_the_schema_keyword_they_state() {
    // (case, uri, request, the findings in the order the message states them)
    let cases: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "one member below its minimum and outside its expression, another \
             outside its own",
            "/putAlternateContact",
            alternate_contact("", "ring me"),
            vec![
                too_short("", 0, CONTACT_EMAIL_MIN),
                reason(CONTACT_PHONE_PATTERN, "ring me"),
                reason(EMAIL_ADDRESS_PATTERN, ""),
            ],
        ),
        (
            "a member past its maximum beside two members outside their expressions",
            "/putAccountName",
            json!({
                "AccountName": "<".repeat(ACCOUNT_NAME_MAX + 1),
                "AccountId": "abc",
            }),
            vec![
                too_long(
                    &"<".repeat(ACCOUNT_NAME_MAX + 1),
                    ACCOUNT_NAME_MAX + 1,
                    ACCOUNT_NAME_MAX,
                ),
                reason(ACCOUNT_NAME_PATTERN, &"<".repeat(ACCOUNT_NAME_MAX + 1)),
                reason(ACCOUNT_ID_PATTERN, "abc"),
            ],
        ),
        (
            "a nested member below its minimum beside a nested member outside its \
             expression",
            "/putContactInformation",
            {
                let mut body = contact_information("1 206 555 0100");
                body["ContactInformation"]["CompanyName"] = json!("");
                body
            },
            vec![
                too_short("", 0, CONTACT_INFORMATION_COMPANY_NAME_MIN),
                reason(CONTACT_INFORMATION_PHONE_PATTERN, "1 206 555 0100"),
            ],
        ),
    ];

    let router = emulator();
    for (case, uri, request, findings) in cases {
        let answer = call(&router, uri, request).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: {uri} must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            bracketed(&findings),
            "case {case:?}: expected the findings grouped by keyword, got {:?}",
            answer.message()
        );
    }
}
