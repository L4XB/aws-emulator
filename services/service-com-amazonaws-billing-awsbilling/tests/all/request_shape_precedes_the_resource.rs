// SPDX-License-Identifier: CC0-1.0

//! What this service decides about a request before it decides anything about
//! the resource the request addresses, and how it frames the refusal, end to end
//! over the awsJson1_0 wire.
//!
//! Three rules, each over a table spanning the class it generalises over rather
//! than one recorded request:
//!
//! 1. A modelled constraint this service's request walk cannot reach — one
//!    declared at a member of a UNION, whose schema codegen emits without the
//!    constraints of the shape it targets — is refused 400 `ValidationException`
//!    before the request's identifiers are resolved, in the very wording the
//!    walk states for the same constraint class. A value the bound ADMITS is not
//!    a shape refusal and goes on to be decided about the resource it names.
//!    A monetary value money cannot be computed on is refused the same way,
//!    wherever in the submission it sits: the clause names that value's own
//!    member, quotes the value it rejected and states the expression that member
//!    is held to, and it is answered before the contract, the summary or the
//!    investment is resolved.
//! 2. A refusal about the RESOURCE the ARN addresses reports the modelled
//!    `ValidationExceptionReason` `other`, while one about a member that fell
//!    outside a declared constraint reports `fieldValidationFailed`, so a client
//!    branching on `reason` can tell "fix the field" from "this resource cannot
//!    be operated on". The rows span all three operations of the tagging plane
//!    and both kinds of refusal.
//! 3. Which awsJson version an answer announces follows the component that
//!    answered it: the request-validation and tagging front door answers the
//!    `application/x-amz-json-1.0` the model declares, while the billing
//!    endpoint behind it answers `application/x-amz-json-1.1`, both on a request
//!    it serves and on a modeled error it decides itself.
//!
//! The empty-`resourceTagKeys` rule of the same plane, and the ordering of
//! `CreateBillingView`'s own required-field rule, are asserted by
//! `request_shape_precedes_the_gates.rs`; this suite does not repeat them.
//!
//! The harness (`call`, `call_with_headers`, `error_code`, `plant_view`, …) is
//! the one `billing_views.rs` owns.

use serde_json::{json, Value};

use crate::billing_views::{
    call, call_with_headers, emulator_with_engine, error_code, plant_view, ABSENT_ARN, ACCOUNT_ID,
    PRIMARY_ARN,
};
use crate::rejection_fidelity::message;

/// How many quantities one attestation may claim: `@length(max: 50)` on
/// `com.amazonaws.billing#AttestationQuantities`, per
/// `smithy_query(query="shape",shape="AttestationQuantities")` ("the list
/// contains at most 50 quantities"). Spelled out here so the expectation is
/// written independently of the service code that enforces it.
const MAX_ATTESTATION_QUANTITIES: usize = 50;

/// The member path a refusal of the attested quantities names.
const QUANTITIES_MEMBER: &str = "attestationDetails.attestationValue.attestationQuantities";

/// The member path a refusal of the attested AMOUNT's decimal names.
const ATTESTED_AMOUNT_MEMBER: &str =
    "attestationDetails.attestationValue.attestationAmount.currencyAmount";

/// The member path the distribution list arrives on.
const DISTRIBUTIONS_MEMBER: &str = "attestationDetails.investmentDistributions";

/// The expression a refusal quotes for a monetary amount: the one this service
/// PUBLISHES for `com.amazonaws.billing#CurrencyAmount`, which the recorded
/// refusal of `Amount$currencyAmount` states in the escape dialect, with the
/// sign it admits and the fraction optional — where the model snapshot spells
/// the same rule as `^[0-9]+(.[0-9]+)$`
/// (`smithy_query(query="shape",shape="Amount")`). Spelled out here so the
/// expectation is written independently of the service code.
const CURRENCY_AMOUNT_PATTERN: &str = r"-?\d+(\.\d+)?";

/// The same for an attested quantity's volume
/// (`smithy_query(query="shape",shape="AttestationQuantity")`, member
/// `attestationVolume`).
const ATTESTATION_VOLUME_PATTERN: &str = r"[0-9]+(\.[0-9]+)?";

/// The `ValidationExceptionReason` a refusal about one request member carries
/// (`state::VALIDATION_REASON_FIELD`).
const REASON_FIELD: &str = "fieldValidationFailed";

/// The `ValidationExceptionReason` a refusal about the addressed resource
/// carries (`state::VALIDATION_REASON_OTHER`).
const REASON_OTHER: &str = "other";

/// What a refusal puts where it would otherwise echo the rejected value.
const REDACTED: &str = "[redacted]";

/// The content-type the billing endpoint announces — on a request it serves and
/// on a modeled error it decides itself.
const JSON_1_1: &str = "application/x-amz-json-1.1";

/// The content-type the request-validation and tagging front door announces —
/// the version the model declares.
const JSON_1_0: &str = "application/x-amz-json-1.0";

/// A billing-view ARN of the caller's account with resource id `id`.
fn view_arn(id: &str) -> String {
    format!("arn:aws:billing::{ACCOUNT_ID}:billingview/{id}")
}

/// A contract ARN of the caller's account that no contract is stored under, in
/// the modelled `ArnString` form
/// (`^arn:aws[a-z-]*:billing::[0-9]{12}:contract/…`).
fn absent_contract_arn() -> String {
    format!("arn:aws:billing::{ACCOUNT_ID}:contract/ppa-no-such-contract")
}

/// A `CreateContractualInvestmentAttestation` submission of `count` quantities
/// against `contract_arn` — well formed in every other member, so the only
/// thing a refusal can be about is the list.
fn submission_of_quantities(contract_arn: &str, count: usize) -> Value {
    let quantities: Vec<Value> = (0..count)
        .map(|index| {
            json!({
                "attestationVolume": "1",
                "attestationUnit": format!("workloads migrated {index}"),
            })
        })
        .collect();
    json!({
        "contractArn": contract_arn,
        "contractDocumentId": "CTR-7781002",
        "investmentSummaryId": "summary-outcomes-2026",
        "investmentId": "investment-outcome-1",
        "approverDetails": {
            "name": "Dana Reyes",
            "title": "Chief Financial Officer",
            "email": "dana.reyes@example.com",
        },
        "attestationDetails": { "attestationValue": { "attestationQuantities": quantities } },
    })
}

/// The ARN of a stored `CUSTOM` view of the caller's account carrying one tag,
/// which the tagging plane serves.
fn stored_custom_view(engine: &std::sync::Arc<engine::InMemoryEngine>, id: &str) -> String {
    let arn = view_arn(id);
    plant_view(engine, &arn, |view| {
        view.billing_view_type = "CUSTOM".to_string();
        view.name = id.to_string();
        view.tags.clear();
        view.tags.insert("env".to_string(), Some("prod".to_string()));
    });
    arn
}

/// A submission attesting `amount` as a monetary value and distributing it over
/// `distributions` (each entry an account id and the decimal of its share),
/// against a contract no store holds — well formed in every other member.
fn submission_of_amount(amount: &str, distributions: &[(&str, &str)]) -> Value {
    let mut request = submission_of_quantities(&absent_contract_arn(), 1);
    request["attestationDetails"] = json!({
        "attestationValue": {
            "attestationAmount": { "currencyCode": "USD", "currencyAmount": amount },
        },
    });
    if !distributions.is_empty() {
        request["attestationDetails"]["investmentDistributions"] = Value::Array(
            distributions
                .iter()
                .map(|(account, share)| {
                    json!({
                        "accountId": account,
                        "investmentAmount": { "currencyCode": "USD", "currencyAmount": share },
                    })
                })
                .collect(),
        );
    }
    request
}

/// A submission attesting `volumes` as quantities against the same contract.
fn submission_of_volumes(volumes: &[&str]) -> Value {
    let mut request = submission_of_quantities(&absent_contract_arn(), 1);
    request["attestationDetails"] = json!({
        "attestationValue": {
            "attestationQuantities": volumes
                .iter()
                .enumerate()
                .map(|(index, volume)| json!({
                    "attestationVolume": volume,
                    "attestationUnit": format!("workloads migrated {index}"),
                }))
                .collect::<Vec<Value>>(),
        },
    });
    request
}

/// The envelope a refusal of one member carries, as the renderer every
/// constraint refusal of this service goes through states it, for a clause an
/// operation words about a member of its own — which STATES the value it
/// rejected.
fn one_error_detected_quoting(member: &str, value: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

#[tokio::test]
async fn an_unreadable_monetary_value_is_refused_before_the_resource_is_resolved() {
    let (router, _engine) = emulator_with_engine();

    // An eligible investment account of a contract; no row reaches a contract at
    // all, so what it names is immaterial to the refusal.
    let account = "111122223333";
    // (case, request, the member the clause names, the value it rejected, the
    // expression it quotes).
    // The rows span every place a monetary value can sit in this submission —
    // the attested amount, an attested quantity's volume, and a distribution's
    // own amount at more than one position — and every value below SATISFIES the
    // expression its member is modelled with as the model snapshot spells it, so
    // each row is refused by the rule this service states about a value money
    // cannot be computed on rather than by the request walk.
    let rows: Vec<(&str, Value, String, &str, &str)> = vec![
        (
            "a decimal comma in the attested amount",
            submission_of_amount("25,00", &[]),
            ATTESTED_AMOUNT_MEMBER.to_string(),
            "25,00",
            CURRENCY_AMOUNT_PATTERN,
        ),
        (
            "three fraction digits in the attested amount",
            submission_of_amount("7.777", &[]),
            ATTESTED_AMOUNT_MEMBER.to_string(),
            "7.777",
            CURRENCY_AMOUNT_PATTERN,
        ),
        (
            "a decimal comma in the first distribution's amount",
            submission_of_amount("250.00", &[(account, "25,00")]),
            format!("{DISTRIBUTIONS_MEMBER}.1.member.investmentAmount.currencyAmount"),
            "25,00",
            CURRENCY_AMOUNT_PATTERN,
        ),
        (
            "three fraction digits in the second distribution's amount",
            submission_of_amount("250.00", &[(account, "100.00"), (account, "150.123")]),
            format!("{DISTRIBUTIONS_MEMBER}.2.member.investmentAmount.currencyAmount"),
            "150.123",
            CURRENCY_AMOUNT_PATTERN,
        ),
        (
            "three fraction digits in the second quantity's volume",
            submission_of_volumes(&["1.5", "2.345"]),
            format!("{QUANTITIES_MEMBER}.2.member.attestationVolume"),
            "2.345",
            ATTESTATION_VOLUME_PATTERN,
        ),
    ];

    for (case, request, member, value, pattern) in &rows {
        let (status, body) = call(
            &router,
            "CreateContractualInvestmentAttestation",
            request,
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the malformed value to be refused 400 before the contract \
             is resolved, got {status} {body:?}"
        );
        let requirement = format!("Member must satisfy regular expression pattern: {pattern}");
        assert_eq!(
            message(&body),
            one_error_detected_quoting(member, value, &requirement),
            "case {case:?}: expected the clause to name {member:?} and quote {value:?}, got {:?}",
            message(&body)
        );
        assert_eq!(
            (
                body["reason"].as_str(),
                body["fieldList"][0]["name"].as_str(),
            ),
            (Some(REASON_FIELD), Some(member.as_str())),
            "case {case:?}: expected the refusal over {member:?}, got {body:?}"
        );
    }

    // The control: every value readable, so nothing about the request's form is
    // wrong and the submission goes on to be decided about the contract it names
    // — which this emulator holds nothing under.
    let (status, body) = call(
        &router,
        "CreateContractualInvestmentAttestation",
        &submission_of_amount("250.00", &[(account, "100.00"), (account, "150.00")]),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (404, "ResourceNotFoundException"),
        "case \"every value readable\": expected the lookup to decide it, got {status} {body:?}"
    );
}

#[tokio::test]
async fn a_bound_the_walk_cannot_reach_is_refused_before_the_resource_is_resolved() {
    let (router, _engine) = emulator_with_engine();

    // The rows walk the modelled bound: inside it, exactly at it, one past it,
    // and well past it. A list the bound ADMITS is not a shape refusal — the
    // submission goes on to be decided about the contract it names, which this
    // emulator holds nothing under, so it is answered 404 — while a list past
    // the bound is the 400 whatever that contract would have said.
    let rows: Vec<(String, usize, u16, &str)> = vec![
        ("one quantity".to_string(), 1, 404, "ResourceNotFoundException"),
        (
            "quantities at the modelled maximum".to_string(),
            MAX_ATTESTATION_QUANTITIES,
            404,
            "ResourceNotFoundException",
        ),
        (
            "one quantity past the modelled maximum".to_string(),
            MAX_ATTESTATION_QUANTITIES + 1,
            400,
            "ValidationException",
        ),
        (
            "twice the modelled maximum".to_string(),
            MAX_ATTESTATION_QUANTITIES * 2,
            400,
            "ValidationException",
        ),
        (
            "four times the modelled maximum".to_string(),
            MAX_ATTESTATION_QUANTITIES * 4,
            400,
            "ValidationException",
        ),
    ];

    // The clause the refusal carries: the AWS envelope over a member path and
    // the constraint that member had to satisfy, with nothing of the list in it.
    let requirement =
        format!("Member must have length less than or equal to {MAX_ATTESTATION_QUANTITIES}");

    for (case, count, expected_status, expected_code) in &rows {
        let (status, body) = call(
            &router,
            "CreateContractualInvestmentAttestation",
            &submission_of_quantities(&absent_contract_arn(), *count),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (*expected_status, *expected_code),
            "case {case:?}: expected {expected_status} {expected_code}, got {status} {body:?}"
        );
        if *expected_status != 400 {
            continue;
        }
        assert_eq!(
            message(&body),
            format!(
                "1 validation error detected: Value at '{QUANTITIES_MEMBER}' failed to satisfy \
                 constraint: {requirement}"
            ),
            "case {case:?}: expected the envelope the walk states, got {:?}",
            message(&body)
        );
        // The refusal names the member that broke the bound and states the
        // bound, and nowhere echoes the list it rejected.
        assert_eq!(
            (
                body["reason"].as_str(),
                body["fieldList"][0]["name"].as_str(),
                body["fieldList"][0]["message"].as_str(),
            ),
            (
                Some(REASON_FIELD),
                Some(QUANTITIES_MEMBER),
                Some(format!("Value {REDACTED} failed to satisfy constraint: {requirement}").as_str()),
            ),
            "case {case:?}: expected the refusal over {QUANTITIES_MEMBER}, got {body:?}"
        );
        assert!(
            !body.to_string().contains("workloads migrated"),
            "case {case:?}: a refusal never echoes the submitted list back, got {body:?}"
        );
    }
}

#[tokio::test]
async fn a_resource_refusal_and_a_member_refusal_carry_different_reasons() {
    let (router, _engine) = emulator_with_engine();
    let over_long_key = "k".repeat(129);

    // (case, operation, request, the reason the refusal carries). The rows span
    // every operation of the tagging plane refusing the view the service manages
    // — a refusal about the resource the ARN addresses — beside refusals of a
    // MEMBER of the same operations' requests, which report the field reason.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "TagResource against a managed view",
            "TagResource",
            json!({
                "resourceArn": PRIMARY_ARN,
                "resourceTags": [{ "key": "env", "value": "prod" }],
            }),
            REASON_OTHER,
        ),
        (
            "UntagResource against a managed view",
            "UntagResource",
            json!({ "resourceArn": PRIMARY_ARN, "resourceTagKeys": ["env"] }),
            REASON_OTHER,
        ),
        (
            "ListTagsForResource against a managed view",
            "ListTagsForResource",
            json!({ "resourceArn": PRIMARY_ARN }),
            REASON_OTHER,
        ),
        (
            "an ARN outside its modelled pattern",
            "ListTagsForResource",
            json!({ "resourceArn": "not-an-arn" }),
            REASON_FIELD,
        ),
        (
            "a tag key past its modelled length",
            "UntagResource",
            json!({ "resourceArn": PRIMARY_ARN, "resourceTagKeys": [over_long_key] }),
            REASON_FIELD,
        ),
        (
            "a tag key below its modelled length",
            "TagResource",
            json!({ "resourceArn": PRIMARY_ARN, "resourceTags": [{ "key": "", "value": "v" }] }),
            REASON_FIELD,
        ),
    ];

    for (case, operation, request, expected) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {body:?}"
        );
        assert_eq!(
            body["reason"].as_str(),
            Some(expected),
            "case {case:?}: expected reason {expected:?}, got {:?}",
            body["reason"]
        );
    }
}

#[tokio::test]
async fn the_announced_protocol_version_follows_the_component_that_answered() {
    let (router, engine) = emulator_with_engine();
    let custom = stored_custom_view(&engine, "content-type");

    // (case, operation, request, expected status, expected content-type). The
    // rows span every component that can answer: the endpoint serving a request,
    // the request walk refusing one, the shape rule beside it, the tagging
    // plane's own refusals, and a modeled error the private-pricing plane
    // decides itself.
    let rows: Vec<(&str, &str, Value, u16, &str)> = vec![
        (
            "a read of a stored view's tags",
            "ListTagsForResource",
            json!({ "resourceArn": custom }),
            200,
            JSON_1_1,
        ),
        (
            "a removal the plane serves",
            "UntagResource",
            json!({ "resourceArn": custom, "resourceTagKeys": ["env"] }),
            200,
            JSON_1_1,
        ),
        (
            "an ARN outside its modelled pattern",
            "ListTagsForResource",
            json!({ "resourceArn": "not-an-arn" }),
            400,
            JSON_1_0,
        ),
        (
            "too many attested quantities",
            "CreateContractualInvestmentAttestation",
            submission_of_quantities(&absent_contract_arn(), MAX_ATTESTATION_QUANTITIES + 1),
            400,
            JSON_1_0,
        ),
        (
            "a view the service manages",
            "ListTagsForResource",
            json!({ "resourceArn": PRIMARY_ARN }),
            400,
            JSON_1_0,
        ),
        (
            "an ARN nothing is stored under",
            "ListTagsForResource",
            json!({ "resourceArn": ABSENT_ARN }),
            400,
            JSON_1_0,
        ),
        (
            "an ARN of another account",
            "ListTagsForResource",
            json!({ "resourceArn": "arn:aws:billing::111122223333:billingview/primary" }),
            403,
            JSON_1_0,
        ),
        (
            "a contract that does not resolve",
            "CreateContractualInvestmentAttestation",
            submission_of_quantities(&absent_contract_arn(), 1),
            404,
            JSON_1_1,
        ),
    ];

    for (case, operation, request, expected_status, expected_type) in rows {
        let (status, headers, body) = call_with_headers(&router, operation, &request).await;
        let announced = headers
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            (status, announced.as_str()),
            (expected_status, expected_type),
            "case {case:?}: expected {expected_status} {expected_type}, got {status} \
             {announced:?} {body:?}"
        );
    }
}
