// SPDX-License-Identifier: CC0-1.0

//! What a request that leaves `@required` members UNSTATED is answered with, and under which
//! status the tagging plane's refusals are carried, end to end over the awsJson1_0 wire.
//!
//! Two rules, each over a table spanning the class it generalises over rather than one
//! recorded request:
//!
//! 1. Every member the shape requires and the request does not state — one the body omits,
//!    one it states as `null`, and one inside a record or a list element the body states
//!    nothing at — is refused with the modelled `ValidationException` (400) BEFORE anything
//!    the request names is resolved, and ONE envelope states them all: the AWS count
//!    (`N validation error(s) detected: `) over one
//!    `Value null at '<member path>' failed to satisfy constraint: Member must not be null`
//!    clause per member, joined by `; ` in the member paths' own order, with a `fieldList`
//!    entry naming each of the same members. A member whose target is a RECORD is stated as
//!    the member it is, while a record the request states EMPTY is stated as the members IT
//!    requires. A request that states every one of them is not refused for its shape at all
//!    and goes on to be decided about the resource it names.
//! 2. Which status a refusal of the tagging plane carries follows the component that answered
//!    it: the front door that fronts that plane states an ARN it cannot resolve as HTTP 400
//!    while carrying the endpoint's own `ResourceNotFoundException` — so the plane answers no
//!    404 at all — and the refusals whose own shape binds a status keep it (the 403 of the
//!    account boundary), as does a call the plane serves.
//!
//! The harness (`call`, `error_code`, `plant_view`, …) is the one `billing_views.rs` owns.

use serde_json::{json, Value};

use crate::billing_views::{
    call, emulator_with_engine, error_code, plant_view, ABSENT_ARN, ACCOUNT_ID, PRIMARY_ARN,
};
use crate::rejection_fidelity::message;

/// The `ValidationExceptionReason` a refusal about one request member carries
/// (`state::VALIDATION_REASON_FIELD`).
const REASON_FIELD: &str = "fieldValidationFailed";

/// What a `fieldList` entry puts where it would otherwise echo the submitted value, for a
/// member that was stated with one.
const REDACTED: &str = "[redacted]";

/// An eligible investment account id, in the modelled `AccountId` form (`^[0-9]{12}$`).
const INVESTMENT_ACCOUNT: &str = "111122223333";

/// A contract ARN of the caller's account that no contract is stored under, in the modelled
/// `ArnString` form.
fn absent_contract_arn() -> String {
    format!("arn:aws:billing::{ACCOUNT_ID}:contract/ppa-no-such-contract")
}

/// A pattern-valid billing-view ARN of the caller's account with resource id `id`.
fn view_arn(id: &str) -> String {
    format!("arn:aws:billing::{ACCOUNT_ID}:billingview/{id}")
}

/// A well-formed `CreateContractualInvestmentAttestation` submission: every member the shape
/// requires stated, so the only thing a refusal can be about is what a row takes away.
fn submission() -> Value {
    json!({
        "contractArn": absent_contract_arn(),
        "contractDocumentId": "CTR-7781002",
        "investmentSummaryId": "summary-outcomes-2026",
        "investmentId": "investment-outcome-1",
        "approverDetails": {
            "name": "Dana Reyes",
            "title": "Chief Financial Officer",
            "email": "dana.reyes@example.com",
        },
        "attestationDetails": {
            "attestationValue": {
                "attestationAmount": { "currencyCode": "USD", "currencyAmount": "250.00" },
            },
        },
    })
}

/// That submission with `distributions` as the investment distributions it states.
fn submission_distributing(distributions: Value) -> Value {
    let mut request = submission();
    request["attestationDetails"]["investmentDistributions"] = distributions;
    request
}

/// One investment distribution that states every member the shape requires.
fn stated_distribution() -> Value {
    json!({
        "accountId": INVESTMENT_ACCOUNT,
        "investmentAmount": { "currencyCode": "USD", "currencyAmount": "250.00" },
    })
}

/// The message a refusal of the members at `paths` carries: the AWS envelope over one clause
/// per member, in the order the paths are given. Written out here so the expectation does not
/// read the service's own renderer.
fn validation_errors_detected(paths: &[&str]) -> String {
    let clauses: Vec<String> = paths
        .iter()
        .map(|path| {
            format!(
                "Value null at '{path}' failed to satisfy constraint: Member must not be null"
            )
        })
        .collect();
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        count => format!("{count} validation errors detected: {}", clauses.join("; ")),
    }
}

#[tokio::test]
async fn every_required_member_a_submission_leaves_unstated_is_stated_in_one_refusal() {
    let (router, _engine) = emulator_with_engine();

    // (case, the request, the members the clauses name). The rows span what the rule
    // generalises over: HOW a member is left unstated (omitted, stated null, inside a record
    // or an element the body states nothing at), HOW MANY are (one, two, three), the DEPTH the
    // member sits at (a member of the request, a member of a record it nests, a member of the
    // record a list carries), and the POSITION of the offending element in that list. A member
    // whose own target is a RECORD is stated as the member it is — that is the member a value
    // has to be put in — while a record the request states EMPTY is stated as the members IT
    // requires, which is the trail the recorded refusal of a distribution names.
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a distribution element stating no member at all",
            submission_distributing(json!([{}])),
            vec![
                "attestationDetails.investmentDistributions.1.member.accountId",
                "attestationDetails.investmentDistributions.1.member.investmentAmount",
            ],
        ),
        (
            "a distribution element whose members are stated null",
            submission_distributing(json!([{
                "accountId": null,
                "investmentAmount": { "currencyAmount": null, "currencyCode": null },
            }])),
            vec![
                "attestationDetails.investmentDistributions.1.member.accountId",
                "attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount",
                "attestationDetails.investmentDistributions.1.member.investmentAmount.currencyCode",
            ],
        ),
        (
            "a distribution element stated null",
            submission_distributing(json!([null])),
            vec![
                "attestationDetails.investmentDistributions.1.member.accountId",
                "attestationDetails.investmentDistributions.1.member.investmentAmount",
            ],
        ),
        (
            "a distribution whose amount is stated null",
            submission_distributing(json!([{
                "accountId": INVESTMENT_ACCOUNT,
                "investmentAmount": null,
            }])),
            vec!["attestationDetails.investmentDistributions.1.member.investmentAmount"],
        ),
        (
            "a distribution amount stating one of its two members",
            submission_distributing(json!([{
                "accountId": INVESTMENT_ACCOUNT,
                "investmentAmount": { "currencyCode": "USD" },
            }])),
            vec![
                "attestationDetails.investmentDistributions.1.member.investmentAmount.currencyAmount",
            ],
        ),
        (
            "a distribution stating its amount but not its account",
            submission_distributing(json!([{
                "investmentAmount": { "currencyCode": "USD", "currencyAmount": "250.00" },
            }])),
            vec!["attestationDetails.investmentDistributions.1.member.accountId"],
        ),
        (
            "the second of two distributions",
            submission_distributing(json!([stated_distribution(), {}])),
            vec![
                "attestationDetails.investmentDistributions.2.member.accountId",
                "attestationDetails.investmentDistributions.2.member.investmentAmount",
            ],
        ),
        (
            "the approver record the request omits",
            {
                let mut request = submission();
                request
                    .as_object_mut()
                    .expect("the request is a JSON record")
                    .remove("approverDetails");
                request
            },
            vec!["approverDetails"],
        ),
        (
            "two members of the request itself",
            {
                let mut request = submission();
                let members = request
                    .as_object_mut()
                    .expect("the request is a JSON record");
                members.remove("contractDocumentId");
                members.remove("investmentId");
                request
            },
            vec!["contractDocumentId", "investmentId"],
        ),
    ];

    for (case, request, paths) in &rows {
        let (status, body) = call(
            &router,
            "CreateContractualInvestmentAttestation",
            request,
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the unstated members to be refused 400 before the contract \
             is resolved, got {status} {body:?}"
        );
        assert_eq!(
            message(&body),
            validation_errors_detected(paths),
            "case {case:?}: expected one clause per unstated member, got {:?}",
            message(&body)
        );
        assert_eq!(
            body["reason"].as_str(),
            Some(REASON_FIELD),
            "case {case:?}: expected the member reason, got {:?}",
            body["reason"]
        );
        let named: Vec<&str> = body["fieldList"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry["name"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            named, *paths,
            "case {case:?}: expected one fieldList entry per clause, got {:?}",
            body["fieldList"]
        );
        assert!(
            !body.to_string().contains(REDACTED),
            "case {case:?}: an unstated member has no submitted value to stand in for, got \
             {body:?}"
        );
    }

    // The control: every required member stated, so nothing about the request's shape is
    // wrong and the submission goes on to be decided about the contract it names — which this
    // emulator holds nothing under.
    let (status, body) = call(
        &router,
        "CreateContractualInvestmentAttestation",
        &submission_distributing(json!([stated_distribution()])),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (404, "ResourceNotFoundException"),
        "case \"every required member stated\": expected the lookup to decide it, got {status} \
         {body:?}"
    );
}

#[tokio::test]
async fn a_tagging_refusal_carries_the_status_of_the_component_that_answered_it() {
    let (router, engine) = emulator_with_engine();
    let served = view_arn("status-of-the-answering-component");
    plant_view(&engine, &served, |view| {
        view.billing_view_type = "CUSTOM".to_string();
        view.name = "status-of-the-answering-component".to_string();
        view.tags.clear();
        view.tags.insert("env".to_string(), Some("prod".to_string()));
    });

    // (case, the ARN, the status, the error code — `None` where the plane SERVES the call).
    // The rows span the refusal classes of the plane beside the call it serves: an ARN of the
    // caller's own account that names nothing, in more than one shape; an ARN of another
    // account; the view the service manages; and a stored CUSTOM view.
    let rows: Vec<(&str, String, u16, Option<&str>)> = vec![
        (
            "an arn nothing is stored under",
            ABSENT_ARN.to_string(),
            400,
            Some("ResourceNotFoundException"),
        ),
        (
            "an absent id in the minted form",
            view_arn("custom-a1b2c3d4-e5f6-47a8-9b0c-d1e2f3a4b5c6"),
            400,
            Some("ResourceNotFoundException"),
        ),
        (
            "an absent resource of another type",
            format!("arn:aws:billing::{ACCOUNT_ID}:budget/none"),
            400,
            Some("ResourceNotFoundException"),
        ),
        (
            "an arn of another account",
            "arn:aws:billing::111122223333:billingview/primary".to_string(),
            403,
            Some("AccessDeniedException"),
        ),
        (
            "the view the service manages",
            PRIMARY_ARN.to_string(),
            400,
            Some("ValidationException"),
        ),
        ("a stored custom view", served.clone(), 200, None),
    ];

    for (case, arn, expected_status, expected_code) in &rows {
        for operation in ["ListTagsForResource", "TagResource", "UntagResource"] {
            let mut request = json!({ "resourceArn": arn });
            match operation {
                "TagResource" => {
                    request["resourceTags"] = json!([{ "key": "env", "value": "prod" }]);
                }
                "UntagResource" => request["resourceTagKeys"] = json!(["absent-key"]),
                _ => {}
            }
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, *expected_status,
                "case {case:?}/{operation}: expected HTTP {expected_status}, got {status} \
                 {body:?}"
            );
            // The status the plane's not-found is RESTATED from, which is what lets it be
            // restated from the answer at all: no refusal of these three operations carries
            // the endpoint's own 404.
            assert_ne!(
                status, 404,
                "case {case:?}/{operation}: the tagging plane answers no 404, got {body:?}"
            );
            match expected_code {
                None => assert!(
                    body.get("__type").is_none(),
                    "case {case:?}/{operation}: expected the call to be served, got {body:?}"
                ),
                Some(code) => assert_eq!(
                    error_code(&body).as_str(),
                    *code,
                    "case {case:?}/{operation}: expected {code}, got {body:?}"
                ),
            }
        }
    }
}
