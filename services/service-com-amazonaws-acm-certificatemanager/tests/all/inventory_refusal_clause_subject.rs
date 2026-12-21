// SPDX-License-Identifier: CC0-1.0

//! WHICH words a constraint clause of ACM's organization-scoped Certificate INVENTORY
//! surface opens with, over the wire (`POST /`, `X-Amz-Target: CertificateManager.<Op>`,
//! awsJson1_1).
//!
//! RULE under test: a `ValidationException` of an inventory operation states the input
//! POSITION that failed and nothing of the value that arrived there, in that surface's own
//! phrase — `Value at '<member path>' failed to satisfy constraint: <requirement>` — inside
//! the envelope every refusal of this service carries (`N validation error(s) detected: `),
//! with the requirement naming the constraint the model declares. The certificate and tag
//! operations state the same violation in their own longer phrase (`Value of the input at
//! …`), so the wording follows the OPERATION's surface and not the member, the constraint
//! kind or the value.
//!
//! The members and bounds come from the model
//! (`smithy_query(query="operation", operation="ListInventoryUsages,\
//! ListInventoryRelatedResources,ListInventoryFindings")`): `CertificateIdentifier` is
//! required with `@length 1..64` and `@pattern ^[a-z0-9]{1,64}$`, `MaxResults` carries
//! `@range 1..100`, and `NextToken` `@length 1..2048`.
//!
//! The table spans what the rule generalises over: the operation (each inventory list
//! operation), the constraint kind (a pattern, a length maximum, both ends of a numeric
//! range), the member (an identifier, a page size), the number of clauses one refusal
//! carries and the order they are stated in, and — as the contrast — a certificate operation
//! refused for the same kind of constraint.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{call, error_code, error_message, router};

/// The envelope a single-clause refusal of this service carries.
const ONE_ERROR: &str = "1 validation error detected: ";

/// How a clause of the inventory surface names the subject of a position the request
/// carried a value at: `Value`, the position, and nothing of the value.
const INVENTORY_SUBJECT: &str = "Value at";

/// How the certificate and tag operations name that same subject.
const WITHHOLDING_SUBJECT: &str = "Value of the input at";

/// The expression `ContentHashIdentifier` is published with, as a clause states it: the
/// model's `^[a-z0-9]{1,64}$` without the anchoring a Smithy `@pattern` loses, since a
/// pattern is a FIND.
const IDENTIFIER_PATTERN: &str = "Member must satisfy regular expression pattern: [a-z0-9]{1,64}";

/// The operations of the inventory surface that address one certificate by its identifier.
const IDENTIFIED_OPERATIONS: &[&str] = &[
    "ListInventoryUsages",
    "ListInventoryRelatedResources",
    "ListInventoryFindings",
];

/// A `CertificateIdentifier` the model's expression admits, so a row that is about ANOTHER
/// member is refused for that member alone.
const GOOD_IDENTIFIER: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90";

/// The whole message a refusal must answer with: the envelope, the inventory surface's
/// subject at `path`, and the requirement.
fn clause(path: &str, requirement: &str) -> String {
    format!("{ONE_ERROR}{INVENTORY_SUBJECT} '{path}' failed to satisfy constraint: {requirement}")
}

/// RULE: every constraint an inventory operation's input declares is refused in that
/// surface's own clause.
#[tokio::test]
async fn an_inventory_refusal_states_the_position_in_its_own_phrase() {
    let router = router();

    let mut rows: Vec<(String, &str, Value, String)> = Vec::new();
    for operation in IDENTIFIED_OPERATIONS {
        // The identifier's expression: an upper-case 64-hex identifier is outside it.
        rows.push((
            format!("{operation}: an identifier outside the published expression"),
            operation,
            json!({ "CertificateIdentifier": GOOD_IDENTIFIER.to_uppercase() }),
            clause("certificateIdentifier", IDENTIFIER_PATTERN),
        ));
        // Its length maximum, which a 65-character value breaks (and the expression with
        // it, so the clause order is the service's own — asserted below by the two-clause
        // row rather than here).
        rows.push((
            format!("{operation}: a page size past the published maximum"),
            operation,
            json!({
                "CertificateIdentifier": GOOD_IDENTIFIER,
                "MaxResults": 101,
            }),
            clause(
                "maxResults",
                "Member must have value less than or equal to 100",
            ),
        ));
        rows.push((
            format!("{operation}: a page size below the published minimum"),
            operation,
            json!({
                "CertificateIdentifier": GOOD_IDENTIFIER,
                "MaxResults": 0,
            }),
            clause(
                "maxResults",
                "Member must have value greater than or equal to 1",
            ),
        ));
        rows.push((
            format!("{operation}: a pagination token past its length maximum"),
            operation,
            json!({
                "CertificateIdentifier": GOOD_IDENTIFIER,
                "NextToken": "t".repeat(2049),
            }),
            clause(
                "nextToken",
                "Member must have length less than or equal to 2048",
            ),
        ));
        rows.push((
            format!("{operation}: the required identifier absent"),
            operation,
            json!({ "MaxResults": 10 }),
            format!(
                "{ONE_ERROR}Value null at 'certificateIdentifier' failed to satisfy constraint: \
                 Member must not be null"
            ),
        ));
    }

    for (case, operation, body, expected) in rows {
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: the request must be refused 400 ValidationException, got {status} \
             {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the clause the inventory surface states, got {stated:?}"
        );
        assert!(
            !stated.contains(WITHHOLDING_SUBJECT),
            "case {case:?}: the inventory surface never states the certificate surface's \
             phrase, got {stated:?}"
        );
    }
}

/// RULE: a request breaking SEVERAL of an inventory operation's constraints states one
/// clause per violation, counted in the envelope and joined as this service joins them —
/// each clause in the same phrase, the positions in the order the request presents them and
/// several clauses about ONE position in the order that surface states them: the FORM the
/// value had to have, then the bound it went past.
#[tokio::test]
async fn several_inventory_violations_are_counted_and_joined() {
    let router = router();

    // Two positions, one clause each: the order is the order the request presents the
    // members in.
    let case = "an identifier outside its expression beside a page size past its maximum";
    let (status, response) = call(
        &router,
        "ListInventoryUsages",
        &json!({
            "CertificateIdentifier": GOOD_IDENTIFIER.to_uppercase(),
            "MaxResults": 101,
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ValidationException"),
        "case {case:?}: the request must be refused 400 ValidationException, got {status} \
         {response}"
    );
    let stated = error_message(&response);
    assert_eq!(
        stated,
        format!(
            "2 validation errors detected: {INVENTORY_SUBJECT} 'certificateIdentifier' failed to \
             satisfy constraint: {IDENTIFIER_PATTERN}; {INVENTORY_SUBJECT} 'maxResults' failed to \
             satisfy constraint: Member must have value less than or equal to 100"
        ),
        "case {case:?}: expected one clause per position in the counted envelope, got {stated:?}"
    );

    // ONE position breaking two of its own requirements: a 65-character identifier is both
    // past the length maximum and outside the expression, and this surface states the
    // expression first.
    let case = "an identifier one character past its maximum, which is outside its expression too";
    let (status, response) = call(
        &router,
        "ListInventoryRelatedResources",
        &json!({ "CertificateIdentifier": "a".repeat(65) }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ValidationException"),
        "case {case:?}: the request must be refused 400 ValidationException, got {status} \
         {response}"
    );
    let stated = error_message(&response);
    assert_eq!(
        stated,
        format!(
            "2 validation errors detected: {INVENTORY_SUBJECT} 'certificateIdentifier' failed to \
             satisfy constraint: {IDENTIFIER_PATTERN}; {INVENTORY_SUBJECT} 'certificateIdentifier' \
             failed to satisfy constraint: Member must have length less than or equal to 64"
        ),
        "case {case:?}: expected the form clause before the bound it went past, got {stated:?}"
    );
}

/// RULE (the contrast): the phrase belongs to the SURFACE, so a certificate operation
/// refused for the same kinds of constraint states the longer one.
#[tokio::test]
async fn a_certificate_operation_states_the_same_violations_in_its_own_phrase() {
    let router = router();
    // (case, operation, body, the position the clause must name)
    let rows: &[(&str, &str, Value, &str)] = &[
        (
            "a certificate ARN outside its expression",
            "DescribeCertificate",
            json!({ "CertificateArn": "not an arn!" }),
            "certificateArn",
        ),
        (
            "a page size past the published maximum",
            "ListCertificates",
            json!({ "MaxItems": 1001 }),
            "maxItems",
        ),
    ];

    for (case, operation, body, path) in rows {
        let (status, response) = call(&router, operation, body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: the request must be refused 400 ValidationException, got {status} \
             {response}"
        );
        let stated = error_message(&response);
        assert!(
            stated.contains(&format!("{WITHHOLDING_SUBJECT} '{path}'")),
            "case {case:?}: expected the certificate surface's phrase at {path}, got {stated:?}"
        );
    }
}
