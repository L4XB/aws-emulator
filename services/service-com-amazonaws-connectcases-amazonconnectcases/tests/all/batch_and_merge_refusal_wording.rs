// SPDX-License-Identifier: CC0-1.0

//! End-to-end restJson1 tests for the BODY of the refusals and of the per-entry
//! batch errors the multi-case operations answer with, driven through the real
//! `MultiServiceRouter` so every assertion goes over the wire the SDK speaks.
//!
//! The rule under test: the message of a refusal, and of a per-entry batch
//! error, is the sentence the SERVICE words for that operation's error class —
//! its fixed text exactly, and as variable parts only what the service
//! interpolates — so two operations that refuse the same condition in different
//! words each carry their own sentence rather than one shared emulator-authored
//! template, and a sentence the service words with no variable part carries no
//! identifier of the request.
//!
//! The tables below are the classes, not one recorded call: the rows differ
//! along WHICH case of the list is the duplicate (the first entry, the last, one
//! split by another case, two duplicated at once), along HOW the duplicated case
//! is addressed (by its own id, and by its id in one entry and the reference id
//! it holds in another), along the case id the row is about (a different case
//! per row, so no sentence can pass by naming one recorded id), and along the
//! operation the same condition is put to.

use serde_json::{json, Value};

use crate::harness::{
    domain, field_of_type, fields_of_every_type, string_at, template, title_value, Emulator,
};

/// The `BatchUpdateCase` route (`PUT /cases:batchUpdateCase`).
const BATCH_UPDATE_PATH: &str = "/cases:batchUpdateCase";

/// The `BatchCreateRelatedItem` route (`POST /cases:batchCreateRelatedItem`).
const BATCH_CREATE_RELATED_ITEM_PATH: &str = "/cases:batchCreateRelatedItem";

/// The per-entry error code a batch reports for an identifier that names no
/// case of the domain: "CASE_NOT_FOUND" (`smithy_query(query="operation",
/// operation="BatchUpdateCase")`, member `failedCases`).
const CASE_NOT_FOUND_CODE: &str = "CASE_NOT_FOUND";

/// The per-entry sentence a batch reports beside [`CASE_NOT_FOUND_CODE`]: fixed
/// text, with no identifier interpolated — the entry carries the identifier that
/// failed in its own `caseIdentifier` member.
const CASE_NOT_FOUND_SENTENCE: &str = "The case could not be found";

/// The sentence `StartMergeCases` refuses a merge of a case into itself with:
/// fixed text, with neither of the two ids interpolated.
const SELF_MERGE_SENTENCE: &str = "Primary case ID and secondary case ID must be different.";

/// The reference id one case of a fixture carries, which another entry of the
/// same request addresses that case by.
const REFERENCE_ID: &str = "REF-DUPLICATE";

/// The resources every table below is applied to: one domain, one template, a
/// `Text` field a batch update writes, and four cases — the last of them
/// carrying [`REFERENCE_ID`].
struct Fixture {
    domain_id: String,
    text_field: String,
    cases: Vec<String>,
    referenced_case: String,
}

/// The `StartMergeCases` path of one primary case.
fn merge_path(domain_id: &str, case_id: &str) -> String {
    format!("/domains/{domain_id}/cases/{case_id}/merge")
}

/// The `GetMergeCasesStatus` path of one case.
fn merge_status_path(domain_id: &str, case_id: &str) -> String {
    format!("/domains/{domain_id}/cases/{case_id}/merge-status")
}

/// One `cases` entry addressing a case by its own id.
fn by_case_id(case_id: &str) -> Value {
    json!({ "caseIdentifier": { "caseId": case_id } })
}

/// One `cases` entry addressing a case by the reference id it holds.
fn by_reference_id(reference_id: &str) -> Value {
    json!({ "caseIdentifier": { "referenceId": reference_id } })
}

/// The sentence `BatchCreateRelatedItem` refuses a duplicated `caseId` with.
fn association_duplicate_sentence(case_id: &str) -> String {
    format!("Duplicate caseId found: {case_id}.")
}

/// The sentence `BatchUpdateCase` refuses a duplicated case id with. It carries
/// no trailing stop, which is what tells it from the association's sentence
/// beyond its fixed text.
fn update_duplicate_sentence(case_id: &str) -> String {
    format!("Request can not contain duplicate case IDs. Duplicate: {case_id}")
}

/// The sentence `GetMergeCasesStatus` reports for a case that takes part in no
/// merge: fixed text naming the case the report was asked about, which is the
/// one identifier the request carried.
fn no_merge_sentence(case_id: &str) -> String {
    format!("No ongoing merge exists for case {case_id}")
}

/// Create a case carrying `fields` beside the `title` every create must supply,
/// and hand back the id the service minted.
async fn case_with(
    emulator: &Emulator,
    label: &str,
    domain_id: &str,
    template_id: &str,
    fields: Vec<Value>,
) -> String {
    let mut body = vec![title_value(label)];
    body.extend(fields);
    let created = emulator
        .ok(
            label,
            "POST",
            &format!("/domains/{domain_id}/cases"),
            json!({ "templateId": template_id, "fields": body }),
        )
        .await;
    string_at(&created, "caseId", label)
}

async fn fixture(emulator: &Emulator, name: &str) -> Fixture {
    let domain_id = domain(emulator, name).await;
    let fields = fields_of_every_type(emulator, &domain_id).await;
    let text_field = field_of_type(&fields, "Text");
    let template_id = template(emulator, &domain_id, &format!("{name}-template"), &[]).await;
    let mut cases = Vec::new();
    for ordinal in 0..3 {
        cases.push(
            case_with(
                emulator,
                &format!("{name} case {ordinal}"),
                &domain_id,
                &template_id,
                vec![json!({
                    "id": text_field,
                    "value": { "stringValue": format!("what case {ordinal} held") },
                })],
            )
            .await,
        );
    }
    let referenced_case = case_with(
        emulator,
        &format!("{name} referenced case"),
        &domain_id,
        &template_id,
        vec![json!({ "id": "reference_id", "value": { "stringValue": REFERENCE_ID } })],
    )
    .await;
    cases.push(referenced_case.clone());
    Fixture {
        domain_id,
        text_field,
        cases,
        referenced_case,
    }
}

/// One row of the duplicate-case table: how the request addresses its cases, and
/// the case id the refusal must name.
struct Duplicate {
    label: &'static str,
    cases: Vec<Value>,
    duplicated: String,
}

/// The entries of one list member of a batch answer.
fn entries(answer: &Value, member: &str, label: &str) -> Vec<Value> {
    answer
        .get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {label:?}: no {member} list in {answer:?}"))
        .clone()
}

/// The value `GetCase` reports for one field of one case, or `None` when the
/// answer carries none for it.
async fn read_field(
    emulator: &Emulator,
    label: &str,
    domain_id: &str,
    case_id: &str,
    field_id: &str,
) -> Option<Value> {
    let answer = emulator
        .ok(
            label,
            "POST",
            &format!("/domains/{domain_id}/cases/{case_id}"),
            json!({ "fields": [{ "id": field_id }] }),
        )
        .await;
    answer
        .get("fields")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {label:?}: no fields list in {answer:?}"))
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(field_id))
        .and_then(|entry| entry.get("value").cloned())
}

#[tokio::test]
async fn each_batch_operation_words_a_duplicated_case_with_its_own_sentence() {
    let emulator = Emulator::new();
    let fixture = fixture(&emulator, "duplicate-case-wording-domain").await;
    let domain_id = fixture.domain_id.clone();
    let [first, second, third, referenced] = <[String; 4]>::try_from(fixture.cases.clone())
        .expect("the fixture creates four cases");

    // The rows differ in WHERE the duplicate sits in the list, in how many cases
    // the list repeats, in how the duplicated case is addressed, and in which
    // case of the fixture the duplicate is.
    let rows: Vec<Duplicate> = vec![
        Duplicate {
            label: "the same case twice",
            cases: vec![by_case_id(&first), by_case_id(&first)],
            duplicated: first.clone(),
        },
        Duplicate {
            label: "a duplicate ahead of a distinct case",
            cases: vec![by_case_id(&second), by_case_id(&second), by_case_id(&first)],
            duplicated: second.clone(),
        },
        Duplicate {
            label: "a duplicate behind two distinct cases",
            cases: vec![
                by_case_id(&first),
                by_case_id(&second),
                by_case_id(&third),
                by_case_id(&third),
            ],
            duplicated: third.clone(),
        },
        Duplicate {
            label: "a duplicate split by another case",
            cases: vec![by_case_id(&third), by_case_id(&first), by_case_id(&third)],
            duplicated: third.clone(),
        },
        Duplicate {
            label: "two cases each addressed twice",
            cases: vec![
                by_case_id(&second),
                by_case_id(&third),
                by_case_id(&second),
                by_case_id(&third),
            ],
            duplicated: second.clone(),
        },
        Duplicate {
            label: "one case addressed by its id and by the reference id it holds",
            cases: vec![
                by_reference_id(REFERENCE_ID),
                by_case_id(&first),
                by_case_id(&referenced),
            ],
            duplicated: referenced.clone(),
        },
    ];

    for row in &rows {
        let Duplicate {
            label,
            cases,
            duplicated,
        } = row;

        let case = format!("BatchUpdateCase with {label}");
        let (status, code, message) = emulator
            .failure_detail(
                &case,
                "PUT",
                BATCH_UPDATE_PATH,
                Some(json!({
                    "domainId": domain_id,
                    "cases": cases,
                    "fields": [{
                        "fieldIdentifier": { "id": fixture.text_field },
                        "value": { "stringValue": "written by a refused batch" },
                    }],
                })),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code}: {message}"
        );
        let expected_update = update_duplicate_sentence(duplicated);
        assert_eq!(
            message, expected_update,
            "case {case:?}: expected {expected_update:?}, got {message:?}"
        );
        // The sentence this operation words carries no trailing stop, so it is
        // not the sentence the association operation words either.
        assert!(
            !message.ends_with('.'),
            "case {case:?}: the sentence ends in no stop, got {message:?}"
        );

        let case = format!("BatchCreateRelatedItem with {label}");
        let (status, code, association_message) = emulator
            .failure_detail(
                &case,
                "POST",
                BATCH_CREATE_RELATED_ITEM_PATH,
                Some(json!({
                    "domainId": domain_id,
                    "content": {
                        "comment": { "body": "a refused comment", "contentType": "Text/Plain" }
                    },
                    "cases": cases,
                })),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code}: \
             {association_message}"
        );
        let expected_association = association_duplicate_sentence(duplicated);
        assert_eq!(
            association_message, expected_association,
            "case {case:?}: expected {expected_association:?}, got {association_message:?}"
        );
        // Neither operation answers the other's sentence: a client matching one
        // operation's text never classifies the other's refusal.
        assert_ne!(
            association_message, message,
            "case {label:?}: the two operations word the same condition differently, got \
             {association_message:?} for both"
        );
    }

    // Every row above wrote nothing: each case still holds the value it was
    // created with, and no comment was associated with any of them.
    for (ordinal, case_id) in [&first, &second, &third].into_iter().enumerate() {
        let label = format!("case {ordinal} after every refused batch");
        assert_eq!(
            read_field(
                &emulator,
                &label,
                &domain_id,
                case_id,
                &fixture.text_field
            )
            .await,
            Some(json!({ "stringValue": format!("what case {ordinal} held") })),
            "case {label:?}: a refused batch writes nothing"
        );
    }
    let searched = emulator
        .ok(
            "SearchAllRelatedItems after every refused batch",
            "POST",
            &format!("/domains/{domain_id}/related-items-search"),
            json!({}),
        )
        .await;
    assert_eq!(
        entries(&searched, "relatedItems", "SearchAllRelatedItems").len(),
        0,
        "case \"SearchAllRelatedItems after every refused batch\": a refused batch association \
         creates nothing, got {searched:?}"
    );
}

#[tokio::test]
async fn a_batch_entry_for_an_unheld_case_carries_the_fixed_not_found_sentence() {
    let emulator = Emulator::new();
    let other = fixture(&emulator, "entry-not-found-other-domain").await;
    let fixture = fixture(&emulator, "entry-not-found-wording-domain").await;
    let domain_id = fixture.domain_id.clone();
    let held = fixture.cases[0].clone();

    // The rows differ in WHAT the unresolvable id is: a well-formed id of the
    // minted form, another one, and the id of a case that exists in ANOTHER
    // domain — a batch resolves ids only against the domain it names.
    let rows: Vec<(&str, String)> = vec![
        (
            "an id of the minted form that no case holds",
            "11111111-2222-3333-4444-555555555555".to_string(),
        ),
        (
            "another id of the minted form that no case holds",
            "99999999-8888-7777-6666-555555555555".to_string(),
        ),
        (
            "the id of a case of another domain",
            other.cases[0].clone(),
        ),
    ];

    for (label, unheld) in &rows {
        // The batch succeeds and updates the case it resolved: only the entry
        // that could not be resolved fails, and it fails with the fixed
        // sentence.
        let case = format!("BatchUpdateCase naming {label}");
        let written = format!("written beside {label}");
        let answer = emulator
            .ok(
                &case,
                "PUT",
                BATCH_UPDATE_PATH,
                json!({
                    "domainId": domain_id,
                    "cases": [by_case_id(&held), by_case_id(unheld)],
                    "fields": [{
                        "fieldIdentifier": { "id": fixture.text_field },
                        "value": { "stringValue": written },
                    }],
                }),
            )
            .await;
        assert_eq!(
            entries(&answer, "failedCases", &case),
            vec![json!({
                "caseIdentifier": { "caseId": unheld },
                "errorCode": CASE_NOT_FOUND_CODE,
                "errorMessage": CASE_NOT_FOUND_SENTENCE,
            })],
            "case {case:?}: the unresolved entry carries the service's fixed sentence, got \
             {answer:?}"
        );
        assert_eq!(
            entries(&answer, "successfulCases", &case)
                .iter()
                .map(|entry| string_at(
                    entry
                        .get("caseIdentifier")
                        .unwrap_or_else(|| panic!("case {case:?}: no caseIdentifier in {entry:?}")),
                    "caseId",
                    &case
                ))
                .collect::<Vec<String>>(),
            vec![held.clone()],
            "case {case:?}: the case the batch resolved is still updated, got {answer:?}"
        );
        // Round trip: the entry that failed did not stop the write the batch
        // made to the case it resolved.
        assert_eq!(
            read_field(&emulator, &case, &domain_id, &held, &fixture.text_field).await,
            Some(json!({ "stringValue": written })),
            "case {case:?}: the resolved case holds what the batch wrote"
        );

        let case = format!("BatchCreateRelatedItem naming {label}");
        let answer = emulator
            .ok(
                &case,
                "POST",
                BATCH_CREATE_RELATED_ITEM_PATH,
                json!({
                    "domainId": domain_id,
                    "content": {
                        "comment": {
                            "body": format!("a comment beside {label}"),
                            "contentType": "Text/Plain",
                        }
                    },
                    "cases": [by_case_id(&held), by_case_id(unheld)],
                }),
            )
            .await;
        let failed = entries(&answer, "failedItems", &case);
        assert_eq!(
            failed,
            vec![json!({
                "caseIdentifier": { "caseId": unheld },
                "errorCode": CASE_NOT_FOUND_CODE,
                "errorMessage": CASE_NOT_FOUND_SENTENCE,
            })],
            "case {case:?}: the unresolved entry carries the service's fixed sentence, got \
             {answer:?}"
        );
        assert_eq!(
            entries(&answer, "successfulItems", &case).len(),
            1,
            "case {case:?}: the case the batch resolved is still associated, got {answer:?}"
        );
        // The sentence has no variable part: it names neither the id that could
        // not be resolved nor the domain it was looked up in.
        let reported = string_at(&failed[0], "errorMessage", &case);
        for (what, absent) in [
            ("the unresolved case id", unheld.as_str()),
            ("the domain id", domain_id.as_str()),
        ] {
            assert!(
                !reported.contains(absent),
                "case {case:?}: the sentence carries no {what} ({absent:?}), got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn merging_a_case_into_itself_is_refused_with_the_services_fixed_sentence() {
    let emulator = Emulator::new();
    let fixture = fixture(&emulator, "self-merge-wording-domain").await;
    let domain_id = fixture.domain_id.clone();

    // The rows differ in WHICH case is merged into itself — one per case of the
    // fixture, the one carrying a reference id included — so a sentence that
    // interpolated any of their ids could not pass every row.
    for (ordinal, case_id) in fixture.cases.iter().enumerate() {
        let label = format!("case {ordinal} merged into itself");
        let (status, code, message) = emulator
            .failure_detail(
                &label,
                "POST",
                &merge_path(&domain_id, case_id),
                Some(json!({ "secondaryCaseIds": [case_id] })),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected 400 ValidationException, got {status} {code}: {message}"
        );
        assert_eq!(
            message, SELF_MERGE_SENTENCE,
            "case {label:?}: expected the service's fixed self-merge sentence, got {message:?}"
        );
        // The sentence has no variable part: it names neither of the two ids the
        // request carried.
        assert!(
            !message.contains(case_id.as_str()),
            "case {label:?}: the sentence carries no case id, got {message:?}"
        );
        // A refused merge starts none, so the case takes part in no merge —
        // reported with the service's own sentence for that, which names the
        // case the report was asked about and nothing else.
        let (status, body) = emulator
            .send(
                "POST",
                &merge_status_path(&domain_id, case_id),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 404,
            "case {label:?}: a refused merge starts none, so the case takes part in no merge, \
             got {status} with body {body:?}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(no_merge_sentence(case_id).as_str()),
            "case {label:?}: expected the service's no-ongoing-merge sentence, got {body:?}"
        );
    }

    // The sentence is the refusal of THIS condition, not of merging: a merge of
    // two distinct cases of the same fixture is accepted.
    let primary = fixture.cases[0].clone();
    let secondary = fixture.referenced_case.clone();
    emulator
        .ok(
            "StartMergeCases over two distinct cases",
            "POST",
            &merge_path(&domain_id, &primary),
            json!({ "secondaryCaseIds": [secondary] }),
        )
        .await;
}
