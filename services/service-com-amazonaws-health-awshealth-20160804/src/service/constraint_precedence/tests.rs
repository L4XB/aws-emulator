// SPDX-License-Identifier: CC0-1.0

//! RULE: a request that breaks a rule this service's model declares about its input — a
//! value outside a member's `@range`, `@length`, `@pattern` or value set, or a member the
//! input shape requires and the request omits — is refused with HTTP 400 and the awsJson
//! `ValidationException` envelope, naming the member and the requirement it broke,
//! WHATEVER Amazon Web Services Support plan the calling account holds. The account-level
//! subscription refusal answers a request that is otherwise well formed.
//!
//! The sentence is AWS's own: `<N> validation error(s) detected: ` over one clause per
//! rule, each `Value '<value>' at '<member path>' failed to satisfy constraint:
//! <requirement>`, with a `@pattern` requirement quoted without the whole-value anchors
//! the model wraps it in and a collection's length clause stated with no value.
//!
//! The rules themselves are the model's, read with
//! `smithy_query(query="shape", shape="<Operation>Request", model_path=...)`; every bound
//! and value set this suite states cites the member it came from.
//!
//! Each case drives the real wire path — `MultiServiceRouter::dispatch` over an
//! awsJson1_1 `POST /` with `X-Amz-Target: AWSHealth_20160804.<Op>` — so what is asserted
//! is what a client sees, and every row is driven under BOTH an account that may use the
//! API and one that may not, because the answer may not depend on the plan.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// An Amazon Web Services Support plan that may use this API, and one that may not (see
/// `crate::state::QUALIFYING_SUPPORT_PLANS`). `None` is an account holding no plan at all.
const PLANS: [Option<&str>; 3] = [None, Some("basic"), Some("enterprise")];

/// The wire code of the refusal every broken input rule is answered with, and its status:
/// the pair the Health API is recorded answering such a request with, and the pair AWS
/// answers a constraint refusal with on the JSON protocols.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The code the account-level gate answers a well-formed call from an account with no
/// qualifying plan with.
const SUBSCRIPTION_REQUIRED: &str = "SubscriptionRequiredException";

/// An event ARN of the shape `eventArn` documents, so a row carrying it breaks no rule
/// about the request and reaches the account gate or the handler.
const WELL_FORMED_EVENT_ARN: &str =
    "arn:aws:health:us-east-1::event/EC2/AWS_EC2_ABSENT_EVENT/AWS_EC2_ABSENT_EVENT_0000";

/// One emulator over its own engine, with `plan` recorded as the account's Support plan.
fn router_with_plan(plan: Option<&str>) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    crate::state::service_state(&*engine)
        .expect("the health store is reachable from the shared in-memory engine")
        .lock()
        .support_plan = plan.map(str::to_string);
    let mut router = MultiServiceRouter::new();
    // These cases exercise request validation, not SigV4 verification.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// One awsJson1_1 Health request. The SigV4 credential scope names `health`, the routing
/// key the framework resolves a request by.
fn health_request(operation: &str, body: &Value) -> http::Request<bytes::Bytes> {
    http::Request::builder()
        .method("POST")
        .uri("https://health.us-east-1.amazonaws.com/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSHealth_20160804.{operation}"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEMULATORTEST/20260101/us-east-1/health/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid request")
}

/// Call one operation and return its HTTP status and parsed body.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let response = router.dispatch(health_request(operation, &body)).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation} answered {status} with a body that is not JSON: {error}: {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of an error response (`__type`, possibly namespace-qualified).
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence an error response carries.
fn error_message(body: &Value) -> String {
    body["message"].as_str().unwrap_or("<no message>").to_string()
}

/// Assert one call was refused for its input, with the sentence AWS states for that
/// refusal: the number of rules broken, then one clause per rule naming the value, the
/// member and the requirement.
fn assert_validation_exception(case: &str, status: u16, body: &Value, clauses: &[String]) {
    let expected = match clauses {
        [one] => format!("1 validation error detected: {one}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    };
    assert_eq!(
        status, VALIDATION_EXCEPTION_STATUS,
        "case {case:?}: expected HTTP {VALIDATION_EXCEPTION_STATUS}, got {status} {body}"
    );
    let code = error_code(body);
    assert_eq!(
        code, VALIDATION_EXCEPTION,
        "case {case:?}: expected error code {VALIDATION_EXCEPTION}, got {code:?} in {body}"
    );
    let message = error_message(body);
    assert_eq!(
        message, expected,
        "case {case:?}: expected message {expected:?}, got {message:?}"
    );
}

/// Every operation whose input declares a `@range` on `maxResults`, the input it needs to
/// reach that member (each operation's `@required` members), and that member's modelled
/// bounds.
///
/// Source: this service's model, per operation request shape — `DescribeTags`,
/// `DescribeTagsForOrganization`, `DescribeEvents` and `DescribeAffectedEntities` target
/// `maxResultsLowerRange` (`@range` 1..100); `DescribeEventTypes`,
/// `DescribeEventAggregates` and `DescribeAffectedAccountsForOrganization` target
/// `maxResults` (`@range` 10..100); `DescribeServiceLifecycle` targets
/// `LifecycleMaxResults` (`@range` 1..20). The three distinct ceilings are why the bound
/// is read from the member rather than from one constant.
fn paged_operations() -> Vec<(&'static str, Value, i64, i64)> {
    vec![
        ("DescribeTags", json!({}), 1, 100),
        ("DescribeTagsForOrganization", json!({}), 1, 100),
        ("DescribeEvents", json!({}), 1, 100),
        (
            "DescribeAffectedEntities",
            json!({ "filter": { "eventArns": [WELL_FORMED_EVENT_ARN] } }),
            1,
            100,
        ),
        ("DescribeEventTypes", json!({}), 10, 100),
        (
            "DescribeEventAggregates",
            json!({ "aggregateField": "eventTypeCategory" }),
            10,
            100,
        ),
        (
            "DescribeAffectedAccountsForOrganization",
            json!({ "eventArn": WELL_FORMED_EVENT_ARN }),
            10,
            100,
        ),
        ("DescribeServiceLifecycle", json!({}), 1, 20),
    ]
}

/// `base` with `maxResults` set to `value`.
fn with_max_results(base: &Value, value: i64) -> Value {
    let mut input = base.clone();
    input["maxResults"] = json!(value);
    input
}

/// RULE: `maxResults` outside the `@range` its member declares is refused for THAT, in
/// AWS's constraint-violation sentence, whatever plan the account holds.
///
/// Rows span the operations that model the member, the three distinct bounds their
/// members declare, and both ends of each range — one below the minimum and one above the
/// maximum, so a ceiling of 20 is not satisfied by a ceiling of 100.
#[tokio::test]
async fn max_results_outside_its_modelled_range_is_refused_as_invalid_input() {
    for plan in PLANS {
        let router = router_with_plan(plan);
        for (operation, base, min, max) in paged_operations() {
            for (value, requirement) in [
                (min - 1, format!("Member must have value greater than or equal to {min}")),
                (max + 1, format!("Member must have value less than or equal to {max}")),
            ] {
                let (status, body) =
                    call(&router, operation, with_max_results(&base, value)).await;
                assert_validation_exception(
                    &format!("{operation} with maxResults {value} under plan {plan:?}"),
                    status,
                    &body,
                    &[format!(
                        "Value '{value}' at 'maxResults' failed to satisfy constraint: \
                         {requirement}"
                    )],
                );
            }
        }
    }
}

/// RULE: the published bounds themselves are INSIDE the range, so a call at either end is
/// not an input refusal — it is served, or refused for the account's plan, like any other
/// well-formed call.
#[tokio::test]
async fn each_published_bound_is_accepted() {
    for plan in PLANS {
        let router = router_with_plan(plan);
        for (operation, base, min, max) in paged_operations() {
            for value in [min, max] {
                let case = format!("{operation} with maxResults {value} under plan {plan:?}");
                let (status, body) =
                    call(&router, operation, with_max_results(&base, value)).await;
                assert_ne!(
                    error_code(&body),
                    VALIDATION_EXCEPTION,
                    "case {case:?}: a value at a published bound is inside the range, \
                     got {status} {body}"
                );
            }
        }
    }
}

/// RULE: it is not the `@range` trait that is special — every rule the model declares
/// about an input is answered the same way. Rows differ along the KIND of rule broken: a
/// string's minimum length, a list's maximum length, a member's `@pattern`, a value set,
/// and a member the shape requires.
#[tokio::test]
async fn every_class_of_modelled_input_rule_is_refused_as_invalid_input() {
    let rows: [(&str, &str, Value, Vec<String>); 6] = [
        (
            // Too short for `nextToken`'s `@length` minimum of 4 AND for its `@pattern`,
            // which repeats that minimum: both rules are broken, so both clauses are
            // stated and the envelope counts them.
            "nextToken shorter than its modelled minimum length of 4",
            "DescribeTags",
            json!({ "nextToken": "abc" }),
            vec![
                "Value 'abc' at 'nextToken' failed to satisfy constraint: Member must have \
                 length greater than or equal to 4"
                    .to_string(),
                "Value 'abc' at 'nextToken' failed to satisfy constraint: Member must \
                 satisfy regular expression pattern: [a-zA-Z0-9=/+_.-]{4,10000}"
                    .to_string(),
            ],
        ),
        (
            "locale shorter than its modelled minimum length of 2",
            "DescribeEvents",
            json!({ "locale": "f" }),
            vec![
                "Value 'f' at 'locale' failed to satisfy constraint: Member must have \
                 length greater than or equal to 2"
                    .to_string(),
                "Value 'f' at 'locale' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: .{2,256}"
                    .to_string(),
            ],
        ),
        (
            // A list has no scalar rendering to quote, so AWS states its length clause
            // with no value at all.
            "eventArns longer than its modelled maximum of 10",
            "DescribeEventDetails",
            json!({ "eventArns": vec![WELL_FORMED_EVENT_ARN; 11] }),
            vec![
                "Value at 'eventArns' failed to satisfy constraint: Member must have \
                 length less than or equal to 10"
                    .to_string(),
            ],
        ),
        (
            "an eventArn outside the modelled pattern of eventArn",
            "DescribeEventDetails",
            json!({ "eventArns": ["not-an-arn"] }),
            vec![
                "Value 'not-an-arn' at 'eventArns.1.member' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: \
                 arn:aws(-[a-z]+(-[a-z]+)?)?:health:[^:]*:[^:]*:event(?:/[\\w-]+){3}"
                    .to_string(),
            ],
        ),
        (
            "the required filter absent",
            "DescribeAffectedEntities",
            json!({}),
            vec![
                "Value null at 'filter' failed to satisfy constraint: Member must not be \
                 null"
                    .to_string(),
            ],
        ),
        (
            "aggregateField outside the modelled value set of eventAggregateField",
            "DescribeEventAggregates",
            json!({ "aggregateField": "notAField" }),
            vec![
                "Value 'notAField' at 'aggregateField' failed to satisfy constraint: \
                 Member must satisfy enum value set: [eventTypeCategory]"
                    .to_string(),
            ],
        ),
    ];
    for plan in PLANS {
        let router = router_with_plan(plan);
        for (case, operation, input, clauses) in &rows {
            let (status, body) = call(&router, operation, input.clone()).await;
            assert_validation_exception(
                &format!("{operation}: {case} under plan {plan:?}"),
                status,
                &body,
                clauses,
            );
        }
    }
}

/// RULE: the account gate still answers a request that breaks no rule about its input —
/// the input refusal takes precedence over it, it does not replace it. The same call with
/// a well-formed page size is a subscription refusal for an account with no qualifying
/// plan, and reaches its operation for one that has it.
#[tokio::test]
async fn a_well_formed_call_is_still_answered_by_the_account_gate() {
    for plan in [None, Some("basic")] {
        let router = router_with_plan(plan);
        let (status, body) = call(&router, "DescribeTags", json!({ "maxResults": 50 })).await;
        assert_eq!(
            error_code(&body),
            SUBSCRIPTION_REQUIRED,
            "plan {plan:?}: a well-formed call is refused for the account's plan, \
             got {status} {body}"
        );
    }
    let router = router_with_plan(Some("enterprise"));
    let (status, body) = call(&router, "DescribeTags", json!({ "maxResults": 50 })).await;
    assert_eq!(
        status, 200,
        "a qualifying plan must reach the handler, got {status} {body}"
    );
}
