// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a refusal of a value its request carried OUTSIDE the body.
//!
//! A value bound to the REQUEST LINE — an `@httpQuery` parameter, an `@httpLabel` path
//! segment — travels in no request body, so the body-schema validator in front of this
//! service never sees it (`constraint_report_wording.rs` is that half): the SERVICE judges it,
//! and states the refusal in the envelope AWS words one of its own with — `N validation
//! error(s) detected:` over one clause per violated member, naming the member and the
//! requirement it broke.
//!
//! Two renderings inside that envelope are this service's own, and the suites below are
//! about them:
//!
//! * a value outside an enumerated type's set is stated WITHOUT the value, where every other
//!   class quotes the value the request carried;
//! * the value set is listed in the order this service's own validator holds those values in,
//!   which is neither the model's declaration order nor lexicographic. The order is computed
//!   from the declared values alone, so it belongs to the enumerated TYPE: the recorded
//!   `ListFailureModeFindings` and `ListAssertions` refusals are two rows of it.
//!
//! The suites are TABLES: a row is one input of the class the rule covers — the operation,
//! the parameter, the rule it broke, the form of the value, how many parameters one request
//! broke.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch`), so the refusal is
//! rendered by the same seam a client reaches.

use std::sync::Arc;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names this service's signing name
/// (`resiliencehub`). Signature verification is off for these tests, so the value only has to
/// parse.
const SIGNED: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTONLY00000000/20260101/us-east-1/resiliencehub/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// A well-formed `Arn` for a resource nothing was ever stored under: every operation below
/// requires one, and a constraint refusal is answered before any handler resolves it.
const WELL_FORMED_ARN: &str =
    "arn:aws:resiliencehub:us-east-1:000000000000:service/11111111-1111-4111-8111-111111111111";

/// An ARN-shaped value whose Region segment is not a Region, so it breaks `Arn`'s `@pattern`
/// while still clearing that shape's `@length` minimum of 31 — the refusal then holds the
/// pattern violation alone.
const MALFORMED_ARN: &str = "arn:aws:resiliencehub:not_a_region:000000000000:service/x";

/// `AccountId`'s `@pattern` as a clause quotes it: the model's
/// (`smithy_query(query="operation",operation="ListServices")`) without the anchors a
/// whole-value expression wraps it in, which is how AWS quotes one.
const ACCOUNT_ID_PATTERN: &str = r"[0-9]{12}";

/// `OuId`'s `@pattern`, from the same operation, quoted the same way.
const OU_ID_PATTERN: &str = r"ou-[a-z0-9]{4,32}-[a-z0-9]{8,32}";

/// `Arn`'s `@pattern`, from the same operation (`ListServices$policyArn`), quoted the same
/// way; every member of this model that carries an ARN targets this one shape.
const ARN_PATTERN: &str = r"arn:(aws|aws-cn|aws-iso|aws-iso-[a-z]{1}|aws-us-gov):[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:([a-z]{2}-((iso[a-z]{0,1}-)|(gov-)){0,1}[a-z]+-[0-9]):[0-9]{12}:[A-Za-z0-9/][A-Za-z0-9:_/+.-]{0,1023}";

/// `NextToken`'s `@pattern`, from the same operation's `nextToken`, quoted the same way.
const NEXT_TOKEN_PATTERN: &str = r"\S{1,2000}";

/// The `FindingSeverity` set as a clause lists it: the values are the model's
/// (`smithy_query(query="shape",shape="FindingSeverity")`, which declares `LOW`, `MEDIUM`,
/// `HIGH`) and the ORDER is the one this service's own validator holds them in, as the
/// recorded refusal of an out-of-set `severity` lists it.
const LISTED_FINDING_SEVERITIES: &str = "HIGH, LOW, MEDIUM";

/// The `AssertionSource` set as a clause lists it: the model declares `AI_GENERATED`, `USER`
/// (`smithy_query(query="shape",shape="AssertionSource")`) and the recorded refusal of an
/// out-of-set `source` lists them in this order.
const LISTED_ASSERTION_SOURCES: &str = "USER, AI_GENERATED";

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_resiliencehubv2_ngrhservicecore::EmulatedService::new(engine),
    );
    router
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", SIGNED)
        .header("content-type", "application/json")
        .body(bytes::Bytes::new())
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// The whole envelope over one clause: the count sentence the framework writes, then the
/// clause.
fn one_error(clause: &str) -> String {
    errors(&[clause.to_string()])
}

/// The whole envelope over `clauses`: the count the framework states, inflected as it
/// inflects it, then every clause, separated as it separates them.
fn errors(clauses: &[String]) -> String {
    let count = clauses.len();
    let plural = if count == 1 { "error" } else { "errors" };
    format!(
        "{count} validation {plural} detected: {}",
        clauses.join("; ")
    )
}

/// The clause for a value outside an enumerated type's set: the member it was sent for and
/// the set it had to come from, with the value the request carried left out.
fn outside_the_value_set(member: &str, listed: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy enum value \
         set: [{listed}]"
    )
}

/// The clause for a value outside its member's `@pattern`: the value the request carried, the
/// member it was sent for, and the expression quoted without its anchors.
fn outside_the_pattern(value: &str, member: &str, pattern: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {pattern}"
    )
}

/// The clause for a string under its member's `@length` minimum.
fn under_the_length_minimum(value: &str, member: &str, min: usize) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have length \
         greater than or equal to {min}"
    )
}

/// Drive one request and assert the whole refusal: the status, the modelled error code and the
/// message.
async fn assert_refusal(router: &MultiServiceRouter, case: &str, uri: &str, expected: &str) {
    let (status, body) = call(router, "GET", uri).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} and {body:?}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "ValidationException",
        "case {case:?}: expected ValidationException, got {code:?}"
    );
    let actual = message(&body);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
}

/// RULE: a query parameter outside the set its enumerated type declares is refused 400
/// `ValidationException` with the counted envelope over one clause NAMING the parameter and
/// the set its value had to come from, and stating no value at all.
///
/// The rows span the operation and the parameter, the enumerated type (so the set is the
/// one the member targets rather than a sibling's) and the form of the rejected value: a
/// value of the right shape that is in no set, one differing from an admitted value only in
/// case, and the empty string.
#[tokio::test]
async fn a_query_parameter_outside_its_value_set_names_the_parameter_and_the_set() {
    let router = emulator();
    // (case, the request line, the parameter, the set as the clause lists it)
    let rows: [(&str, String, &str, &str); 6] = [
        (
            "ListFailureModeFindings severity outside its modelled value set",
            format!("/v2/list-failure-mode-findings?serviceArn={WELL_FORMED_ARN}&severity=CRITICAL"),
            "severity",
            LISTED_FINDING_SEVERITIES,
        ),
        (
            "ListFailureModeFindings severity in the wrong case",
            format!("/v2/list-failure-mode-findings?serviceArn={WELL_FORMED_ARN}&severity=high"),
            "severity",
            LISTED_FINDING_SEVERITIES,
        ),
        (
            "ListFailureModeFindings severity empty",
            format!("/v2/list-failure-mode-findings?serviceArn={WELL_FORMED_ARN}&severity="),
            "severity",
            LISTED_FINDING_SEVERITIES,
        ),
        (
            "ListAssertions source in the wrong case",
            format!("/v2/list-assertions?serviceArn={WELL_FORMED_ARN}&source=user"),
            "source",
            LISTED_ASSERTION_SOURCES,
        ),
        (
            "ListAssertions source outside its modelled value set",
            format!("/v2/list-assertions?serviceArn={WELL_FORMED_ARN}&source=NOT_A_SOURCE"),
            "source",
            LISTED_ASSERTION_SOURCES,
        ),
        (
            "ListAssertions source empty",
            format!("/v2/list-assertions?serviceArn={WELL_FORMED_ARN}&source="),
            "source",
            LISTED_ASSERTION_SOURCES,
        ),
    ];

    for (case, uri, member, listed) in rows {
        let expected = one_error(&outside_the_value_set(member, listed));
        assert_refusal(&router, case, &uri, &expected).await;
    }
}

/// The values `AssessmentStatus` admits, from
/// `smithy_query(query="shape", shape="AssessmentStatus")`.
const ASSESSMENT_STATUS_VALUES: [&str; 5] = [
    "NOT_STARTED",
    "PENDING",
    "IN_PROGRESS",
    "FAILED",
    "SUCCESS",
];

/// RULE: the set a clause lists holds exactly the values the MODEL declares for the type the
/// member targets — the order is the validator's, the membership is the model's — so a type
/// no recording covers is still listed from the model and not from a list of its own.
#[tokio::test]
async fn the_listed_value_set_holds_exactly_the_modelled_values() {
    let router = emulator();

    let (status, body) = call(
        &router,
        "GET",
        "/v2/list-services?assessmentStatus=NOT_A_STATUS",
    )
    .await;
    assert_eq!(status, 400, "expected 400, got {status} and {body:?}");
    let actual = message(&body);
    let opening = "1 validation error detected: Value at 'assessmentStatus' failed to satisfy \
                   constraint: Member must satisfy enum value set: [";
    let listed = actual
        .strip_prefix(opening)
        .and_then(|tail| tail.strip_suffix(']'))
        .unwrap_or_else(|| {
            panic!("case \"an assessment status outside its set\": expected the clause {opening:?}, got {actual:?}")
        });
    let mut stated: Vec<&str> = listed.split(", ").collect();
    stated.sort_unstable();
    let mut declared: Vec<&str> = ASSESSMENT_STATUS_VALUES.to_vec();
    declared.sort_unstable();
    assert_eq!(
        stated, declared,
        "case \"an assessment status outside its set\": expected every modelled value exactly \
         once, got {listed:?}"
    );
}

/// RULE: a query parameter outside any OTHER modelled constraint is refused with the same
/// envelope, and that clause QUOTES the value the request carried — only the value set's
/// clause leaves it out.
///
/// The rows span the constraint class (a `@pattern`, a `@length` minimum, a `@range` minimum
/// and maximum), the operation, and how many rules one value broke — a token at zero length
/// is under its minimum AND outside its expression, which is two clauses under one count.
#[tokio::test]
async fn a_query_parameter_outside_another_constraint_quotes_the_value() {
    let router = emulator();
    // (case, the request line, the clauses the envelope states)
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "ListServices accountId of twelve non-digits",
            "/v2/list-services?accountId=notanaccount".to_string(),
            vec![outside_the_pattern(
                "notanaccount",
                "accountId",
                ACCOUNT_ID_PATTERN,
            )],
        ),
        (
            "ListServices ouId in upper case",
            "/v2/list-services?ouId=ou-ABCD-EFGHIJKL".to_string(),
            vec![outside_the_pattern(
                "ou-ABCD-EFGHIJKL",
                "ouId",
                OU_ID_PATTERN,
            )],
        ),
        (
            "ListServices policyArn whose Region segment is not a Region",
            format!("/v2/list-services?policyArn={MALFORMED_ARN}"),
            vec![outside_the_pattern(MALFORMED_ARN, "policyArn", ARN_PATTERN)],
        ),
        (
            "GetSystem systemArn whose Region segment is not a Region",
            format!("/v2/get-system?systemArn={MALFORMED_ARN}"),
            vec![outside_the_pattern(MALFORMED_ARN, "systemArn", ARN_PATTERN)],
        ),
        (
            "ListServices maxResults below MaxResults' minimum",
            "/v2/list-services?maxResults=0".to_string(),
            vec!["Value '0' at 'maxResults' failed to satisfy constraint: Member must have \
                  value greater than or equal to 1"
                .to_string()],
        ),
        (
            "ListServices maxResults above MaxResults' maximum",
            "/v2/list-services?maxResults=101".to_string(),
            vec!["Value '101' at 'maxResults' failed to satisfy constraint: Member must have \
                  value less than or equal to 100"
                .to_string()],
        ),
        (
            "ListServices nextToken at zero length, under its minimum and outside its \
             expression",
            "/v2/list-services?nextToken=".to_string(),
            vec![
                under_the_length_minimum("", "nextToken", 1),
                outside_the_pattern("", "nextToken", NEXT_TOKEN_PATTERN),
            ],
        ),
    ];

    for (case, uri, clauses) in rows {
        let expected = errors(&clauses);
        assert_refusal(&router, case, &uri, &expected).await;
    }

    // Each published bound is INSIDE the range, so a value AT it is served rather than
    // refused: `MaxResults` is 1..100.
    for (case, uri) in [
        ("maxResults at its minimum", "/v2/list-services?maxResults=1"),
        (
            "maxResults at its maximum",
            "/v2/list-services?maxResults=100",
        ),
    ] {
        let (status, body) = call(&router, "GET", uri).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a value at a published bound must be served, got {status} and \
             {body:?}"
        );
    }
}

/// RULE: two parameters outside their own constraints are COUNTED — the envelope states how
/// many clauses follow, and every one of them is stated, separated as the framework separates
/// them.
#[tokio::test]
async fn two_parameters_outside_their_constraints_are_counted() {
    let router = emulator();

    let (status, body) = call(
        &router,
        "GET",
        "/v2/list-services?accountId=notanaccount&ouId=ou-ABCD-EFGHIJKL",
    )
    .await;
    assert_eq!(status, 400, "expected 400, got {status} and {body:?}");
    let actual = message(&body);
    let account = outside_the_pattern("notanaccount", "accountId", ACCOUNT_ID_PATTERN);
    let ou = outside_the_pattern("ou-ABCD-EFGHIJKL", "ouId", OU_ID_PATTERN);
    // The clauses come out in the order the validating walk found the members, which is the
    // model's own member order; both orderings are the same two clauses under one count.
    let orderings = [
        errors(&[account.clone(), ou.clone()]),
        errors(&[ou, account]),
    ];
    assert!(
        orderings.contains(&actual),
        "case \"two parameters outside their patterns\": expected one of {orderings:?}, got \
         {actual:?}"
    );
}
