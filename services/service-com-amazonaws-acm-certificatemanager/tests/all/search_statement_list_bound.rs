// SPDX-License-Identifier: CC0-1.0

//! How many member statements one `And`/`Or` list of a `SearchCertificates` filter may
//! hold, over the wire (`POST /`, `X-Amz-Target: CertificateManager.SearchCertificates`,
//! awsJson1_1).
//!
//! RULE under test: each list of member statements is bounded by the `@length` the model
//! declares for it — `CertificateFilterStatementList`, `len 1..15`
//! (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateFilterStatement")`) —
//! so a list past the maximum, or an empty one, is refused HTTP 400 `ValidationException`
//! stating that bound at the position of the list itself, and nothing is evaluated. The
//! bound is on EACH list, so a statement that nests the extra members one level down is
//! served: the refusal is about one list's length and not about how many filters the whole
//! statement carries.
//!
//! The bound is modelled but unenforced by the framework's validating walk, which does not
//! descend into a UNION member — the list sits directly on one — so the clause has to read
//! as if that walk had found it: the same envelope, the same subject (the position alone,
//! this surface stating no part of the value) and the same requirement.
//!
//! The table spans what the rule generalises over: the member (`And`, `Or`), the list's
//! length at the bound, one past it and far past it, the empty list, the DEPTH the offending
//! list sits at (top level and nested), and a statement of the same total size spread over
//! lists that each stay inside the bound.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router};

/// The most member statements one list may hold, as the model declares it.
const MAX_MEMBERS: usize = 15;

/// One leaf filter, which every row fills its lists with.
fn leaf() -> Value {
    json!({ "Filter": { "AcmCertificateMetadataFilter": { "Status": "ISSUED" } } })
}

/// A list of `count` leaf filters under `member`.
fn list_of(member: &str, count: usize) -> Value {
    json!({ member: (0..count).map(|_| leaf()).collect::<Vec<Value>>() })
}

/// The clause a refusal must state: the envelope, the position of the list, and the bound.
fn expected(path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value of the input at '{path}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement a list past the maximum states.
fn past_the_maximum() -> String {
    format!("Member must have length less than or equal to {MAX_MEMBERS}")
}

/// Search with `statement` as the `FilterStatement`, answering `(status, code, message)`.
async fn search(statement: &Value) -> (u16, String, String) {
    let router = router();
    let (status, response) = call(
        &router,
        "SearchCertificates",
        &json!({ "FilterStatement": statement }),
    )
    .await;
    (status, error_code(&response), error_message(&response))
}

/// RULE: a list outside the declared bound is refused, stating that bound at the list's own
/// position.
#[tokio::test]
async fn a_statement_list_outside_its_declared_length_is_refused() {
    // (case, the statement, the clause the refusal must state)
    let rows: Vec<(String, Value, String)> = vec![
        (
            "an And list one past the maximum".to_string(),
            list_of("And", MAX_MEMBERS + 1),
            expected("filterStatement.and", &past_the_maximum()),
        ),
        (
            "an And list far past the maximum".to_string(),
            list_of("And", 4 * MAX_MEMBERS),
            expected("filterStatement.and", &past_the_maximum()),
        ),
        (
            "an Or list one past the maximum".to_string(),
            list_of("Or", MAX_MEMBERS + 1),
            expected("filterStatement.or", &past_the_maximum()),
        ),
        (
            "an empty And list".to_string(),
            list_of("And", 0),
            expected(
                "filterStatement.and",
                "Member must have length greater than or equal to 1",
            ),
        ),
        (
            "an empty Or list".to_string(),
            list_of("Or", 0),
            expected(
                "filterStatement.or",
                "Member must have length greater than or equal to 1",
            ),
        ),
        (
            "a list past the maximum nested inside a served one".to_string(),
            json!({ "And": [list_of("Or", MAX_MEMBERS + 1)] }),
            expected("filterStatement.and.1.member.or", &past_the_maximum()),
        ),
        (
            "a list past the maximum under a Not".to_string(),
            json!({ "Not": list_of("And", MAX_MEMBERS + 1) }),
            expected("filterStatement.not.and", &past_the_maximum()),
        ),
    ];

    for (case, statement, clause) in rows {
        let (status, code, message) = search(&statement).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a list outside the declared bound must be refused, got {status} \
             {code} {message:?}"
        );
        assert_eq!(
            message, clause,
            "case {case:?}: expected the clause stating that bound, got {message:?}"
        );
    }
}

/// RULE: the bound is on EACH list, so a statement whose every list stays inside it is
/// served however many filters it carries in total — including the one that nests the
/// sixteenth member one level down.
#[tokio::test]
async fn a_statement_whose_every_list_stays_inside_the_bound_is_served() {
    // (case, the statement)
    let rows: Vec<(&str, Value)> = vec![
        ("one leaf filter, no list at all", leaf()),
        ("an And list of one", list_of("And", 1)),
        ("an And list AT the maximum", list_of("And", MAX_MEMBERS)),
        ("an Or list AT the maximum", list_of("Or", MAX_MEMBERS)),
        (
            "the sixteenth member nested one level down",
            json!({
                "And": (0..MAX_MEMBERS - 1)
                    .map(|_| leaf())
                    .chain([json!({ "And": [leaf(), leaf()] })])
                    .collect::<Vec<Value>>()
            }),
        ),
        (
            "the maximum at every level of a two-level statement",
            json!({
                "And": (0..MAX_MEMBERS)
                    .map(|_| list_of("Or", MAX_MEMBERS))
                    .collect::<Vec<Value>>()
            }),
        ),
    ];

    for (case, statement) in rows {
        let (status, code, message) = search(&statement).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a statement inside the bound at every list must be served, got \
             {status} {code} {message:?}"
        );
    }
}
