// SPDX-License-Identifier: CC0-1.0

//! End-to-end restJson1 tests for the ONE rule a reference the API REQUIRES
//! follows when a request names it in NEITHER of its two identifier forms.
//!
//! A reference the API requires is modelled as a pair of optional members —
//! `CreateCase` addresses its template by `templateId`, which carries an added
//! default of NULL, or by `templateName`
//! (`smithy_query(query="operation", operation="CreateCase")`) — so the reader
//! ahead of the handler cannot see the omission and the service states it
//! itself. It states it as what the request LEFT OUT: a null-constraint
//! violation on the member the API requires (the id form), in the validation
//! envelope every refusal of an absent required member of this tree carries,
//! and NOT as a sentence about the pair of forms. The identifier-form sentence
//! belongs to a reference the API does NOT require, where leaving both forms out
//! asks for nothing and is no missing member at all; the last suite below pins
//! that boundary so neither wording can drift onto the other's case.
//!
//! The rows span WHAT ELSE the body carries while naming no template — nothing
//! at all, field values, the empty field list, an idempotency token, the case's
//! own top-level parameters, tags, the entity that performed the create, and a
//! field id the domain does not define — because the rule is about the absent
//! reference and nothing else about the request: the reference is resolved
//! before any rule about the case's field values is applied, so no other
//! refusal can stand in for it.

use serde_json::{json, Value};

use crate::harness::{domain, string_at, template, title_value, Emulator};

/// The sentence this service states for a member the body left out, at the path
/// the input shape gives that member: the framework's own null-member clause in
/// the shared validation envelope. Written out here, rather than borrowed from
/// the service, so a suite pins the WIRE text a client matches on.
fn absent(member: &str) -> String {
    format!(
        "1 validation error detected: Value null at '{member}' failed to satisfy constraint: \
         Member must not be null"
    )
}

/// The member `CreateCase`'s required template reference is reported absent as:
/// the id form of the pair, which is the member the API requires
/// (`smithy_query(query="operation", operation="CreateCase")`, `templateId`).
const REQUIRED_TEMPLATE_MEMBER: &str = "templateId";

/// The name form of that pair, which a refusal for the absent reference must
/// NOT name: the request left out the required member, not a choice between two
/// spellings.
const TEMPLATE_NAME_MEMBER: &str = "templateName";

#[tokio::test]
async fn a_create_case_naming_no_template_in_either_form_is_refused_as_the_absent_required_member() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "absent-template-reference-domain").await;
    let path = format!("/domains/{domain_id}/cases");
    let title = title_value("a case naming no template");

    // The rows differ in how the omission is spelled and in what else the body
    // carries; every one of them names no template in either form.
    let rows: Vec<(&str, Value)> = vec![
        ("no template member at all", json!({ "fields": [title.clone()] })),
        ("an otherwise empty body", json!({})),
        ("no template, the empty field list", json!({ "fields": [] })),
        (
            "no template, the entity that performed the create",
            json!({
                "performedBy": {
                    "userArn": "arn:aws:connect:us-east-1:000000000000:instance/i-1/agent/a-1",
                },
                "fields": [title.clone()],
            }),
        ),
        (
            "no template, a field id the domain does not define",
            json!({
                "fields": [
                    title.clone(),
                    { "id": "no-such-field", "value": { "stringValue": "a note" } },
                ],
            }),
        ),
        (
            "no template, an idempotency token",
            json!({ "clientToken": "a-token-no-case-was-minted-under", "fields": [title.clone()] }),
        ),
        (
            "no template, the case's own top-level parameters",
            json!({
                "title": "a case titled at the top level",
                "status": "Open",
                "customerId": "arn:aws:profile:us-east-1:000000000000:domains/d/profiles/p",
            }),
        ),
        (
            "no template, tags",
            json!({ "tags": { "owner": "ops" }, "fields": [title.clone()] }),
        ),
    ];

    let expected = absent(REQUIRED_TEMPLATE_MEMBER);
    for (case, body) in rows {
        let (status, code, message) = emulator
            .failure_detail(case, "POST", &path, Some(body))
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code}: {message}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The refusal is about the one member the API requires, so it states a
        // single clause and names neither the other form nor the pair.
        assert!(
            !message.contains(TEMPLATE_NAME_MEMBER) && !message.contains("; "),
            "case {case:?}: expected one clause naming {REQUIRED_TEMPLATE_MEMBER:?} alone, got \
             {message:?}"
        );
    }
}

#[tokio::test]
async fn either_form_of_the_required_template_reference_still_resolves_and_both_is_still_refused() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "resolved-template-reference-domain").await;
    let path = format!("/domains/{domain_id}/cases");
    let template_name = "resolved-template";
    let template_id = template(&emulator, &domain_id, template_name, &[]).await;
    let title = title_value("a case naming its template");

    // A body that names the template by EITHER form is served: the refusal
    // above is for the reference being absent, not for the form it arrived in.
    for (case, body) in [
        (
            "the template addressed by its id",
            json!({ "templateId": template_id, "fields": [title.clone()] }),
        ),
        (
            "the template addressed by its name",
            json!({ "templateName": template_name, "fields": [title.clone()] }),
        ),
    ] {
        let created = emulator.ok(case, "POST", &path, body).await;
        let case_id = string_at(&created, "caseId", case);
        assert!(
            !case_id.is_empty(),
            "case {case:?}: expected a created case, got {created:?}"
        );
    }

    // Naming BOTH forms says two things at once, which stays the pair's own
    // refusal: a body that names both left no required member out.
    let both = json!({
        "templateId": template_id,
        "templateName": template_name,
        "fields": [title.clone()],
    });
    let (status, code, message) = emulator
        .failure_detail("both forms", "POST", &path, Some(both))
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case \"both forms\": expected 400 ValidationException, got {status} {code}: {message}"
    );
    assert_eq!(
        message,
        format!(
            "the request carries both {REQUIRED_TEMPLATE_MEMBER} and {TEMPLATE_NAME_MEMBER}; \
             provide {REQUIRED_TEMPLATE_MEMBER} or {TEMPLATE_NAME_MEMBER}, not both."
        ),
        "case \"both forms\": the pair's own refusal, got {message:?}"
    );
}

#[tokio::test]
async fn a_reference_the_api_does_not_require_is_still_refused_as_the_pair_it_names_neither_of() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "optional-reference-domain").await;
    let template_name = "optional-reference-template";
    let template_id = template(&emulator, &domain_id, template_name, &[]).await;

    // A `fields` entry addresses its field by `id` or by `name`
    // (`smithy_query(query="shape", shape="FieldValue")`); the API requires
    // neither member, so an entry naming no form asks for nothing and is
    // refused as the pair it named neither of — not as an absent member.
    let (status, code, message) = emulator
        .failure_detail(
            "a field value naming neither form",
            "POST",
            &format!("/domains/{domain_id}/cases"),
            Some(json!({
                "templateId": template_id,
                "fields": [{ "value": { "stringValue": "a note" } }],
            })),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case \"a field value naming neither form\": expected 400 ValidationException, got \
         {status} {code}: {message}"
    );
    assert_eq!(
        message, "fields carries neither id nor name; provide id or name.",
        "case \"a field value naming neither form\": expected the pair's own sentence, got \
         {message:?}"
    );
}
