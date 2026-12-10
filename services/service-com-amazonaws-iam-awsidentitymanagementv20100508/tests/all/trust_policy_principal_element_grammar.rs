// SPDX-License-Identifier: CC0-1.0

//! The grammar of the element a trust policy names its principals in, end to end over the
//! awsQuery wire.
//!
//! RULE: a `Principal`/`NotPrincipal` element is written either as the `"*"` wildcard or as a
//! map keyed by the principal TYPE the policy language defines — `AWS`, `Service`,
//! `Federated`, `CanonicalUser` — each type naming one string or an array of them ("AWS JSON
//! policy elements: Principal", IAM User Guide). An element written any other way — keyed by
//! a name that is no principal type, naming a value that is no string and no array of
//! strings, or written as a scalar other than the wildcard — describes no principal the
//! policy parser can build, so the document is text IAM could not read as a policy: the write
//! is refused with HTTP 400, error code `MalformedPolicyDocument` and the parse-stage sentence
//! of that class, `Syntax error at position (<line>,<column>)`, whose only variable part is
//! the position in the SUBMITTED DOCUMENT where the parser stopped — the text of the value
//! the offending key names. Nothing is written: the refused create leaves no role, and the
//! refused update leaves the document the role already held.
//!
//! The rows differ along what the rule generalises over: HOW the element misses the grammar,
//! which type it is written under, where in the document the offending element sits (which is
//! what moves the reported position), whether the document carries whitespace between its
//! tokens or spans several lines, which statement of several carries it, and which of the two
//! elements names it. Each row states the TEXT the position must point at and the expected
//! position is counted over the document's own characters, so no row restates a number.
//!
//! The awsQuery harness (router, call, element, document_element) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{call, document_element, element, router};

/// A trust document the account holds, used wherever a row needs a role to exist first.
const VALID_DOCUMENT: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// One document whose principal element is outside the grammar.
struct UnreadableRow {
    case: &'static str,
    /// The document the request carries.
    document: &'static str,
    /// The text whose FIRST character the reported position must name: the text of the value
    /// the offending key names.
    stops_at: &'static str,
}

/// The line and column the position must carry for `row`, counted over the document's own
/// characters: the line `stops_at` begins on, and the character within it, both from one.
fn expected_position(row: &UnreadableRow) -> (usize, usize) {
    let offset = row
        .document
        .find(row.stops_at)
        .unwrap_or_else(|| panic!("case {:?}: the document must carry {:?}", row.case, row.stops_at));
    let read = &row.document[..offset];
    let line = read.matches('\n').count() + 1;
    let column = read
        .rsplit_once('\n')
        .map_or(read, |(_, last)| last)
        .chars()
        .count()
        + 1;
    (line, column)
}

/// The rows the refusal is asserted over.
const UNREADABLE: &[UnreadableRow] = &[
    UnreadableRow {
        case: "a type key the policy language does not define",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Lambda":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#,
        stops_at: r#"lambda.amazonaws.com"},"Action""#,
    },
    UnreadableRow {
        // The same defect further into the document — the statement carries a `Sid` — so the
        // reported position moves with the text rather than naming one fixed place.
        case: "the same undefined type key after a Sid",
        document: r#"{"Version":"2012-10-17","Statement":[{"Sid":"Trust","Effect":"Allow","Principal":{"Lambda":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#,
        stops_at: r#"lambda.amazonaws.com"},"Action""#,
    },
    UnreadableRow {
        case: "a defined type spelled in another case, which keys nothing",
        document: r#"{"Statement":[{"Effect":"Allow","Principal":{"service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#,
        stops_at: r#"ec2.amazonaws.com"},"Action""#,
    },
    UnreadableRow {
        case: "a second undefined type beside a defined one",
        document: r#"{"Statement":[{"Principal":{"Service":"ec2.amazonaws.com","Account":"210987654321"}}]}"#,
        stops_at: r#"210987654321"}}]}"#,
    },
    UnreadableRow {
        case: "a defined type naming an object instead of a string",
        document: r#"{"Statement":[{"Principal":{"AWS":{"Id":"210987654321"}}}]}"#,
        stops_at: r#"{"Id":"210987654321"}}}]}"#,
    },
    UnreadableRow {
        case: "a defined type naming a number",
        document: r#"{"Statement":[{"Principal":{"AWS":210987654321}}]}"#,
        stops_at: "210987654321}}]}",
    },
    UnreadableRow {
        case: "a defined type naming a list with something other than a string in it",
        document: r#"{"Statement":[{"Principal":{"AWS":["210987654321",17]}}]}"#,
        stops_at: r#"["210987654321",17]}}]}"#,
    },
    UnreadableRow {
        case: "an element written as a scalar that is not the wildcard",
        document: r#"{"Statement":[{"Principal":"ec2.amazonaws.com","Action":"sts:AssumeRole"}]}"#,
        stops_at: r#"ec2.amazonaws.com","Action""#,
    },
    UnreadableRow {
        case: "an element written as a list",
        document: r#"{"Statement":[{"Principal":["210987654321"]}]}"#,
        stops_at: r#"["210987654321"]}]}"#,
    },
    UnreadableRow {
        case: "the complement element names it",
        document: r#"{"Statement":[{"Effect":"Deny","NotPrincipal":{"Lambda":"lambda.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#,
        stops_at: r#"lambda.amazonaws.com"},"Action""#,
    },
    UnreadableRow {
        case: "the second statement of two names it",
        document: r#"{"Statement":[{"Principal":{"AWS":"210987654321"}},{"Principal":{"Lambda":"lambda.amazonaws.com"}}]}"#,
        stops_at: r#"lambda.amazonaws.com"}}]}"#,
    },
    UnreadableRow {
        case: "a document carrying a space after each colon and comma",
        document: r#"{"Statement": [{"Principal": {"Lambda": "lambda.amazonaws.com"}}]}"#,
        stops_at: r#"lambda.amazonaws.com"}}]}"#,
    },
    UnreadableRow {
        case: "a document written over several lines",
        document: "{\n  \"Statement\": [\n    {\"Principal\": {\"Lambda\": \"lambda.amazonaws.com\"}}\n  ]\n}",
        stops_at: r#"lambda.amazonaws.com"}}"#,
    },
];

/// Documents whose principal element the grammar admits, so the write is served.
const READABLE: &[(&str, &str)] = &[
    (
        "the wildcard, which names every principal",
        r#"{"Statement":[{"Effect":"Allow","Principal":"*","Action":"sts:AssumeRole"}]}"#,
    ),
    (
        "a service principal under its own type",
        r#"{"Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#,
    ),
    (
        "a list of accounts under the account type",
        r#"{"Statement":[{"Effect":"Allow","Principal":{"AWS":["210987654321","123456789012"]},"Action":"sts:AssumeRole"}]}"#,
    ),
    (
        "several defined types at once",
        r#"{"Statement":[{"Effect":"Allow","Principal":{"AWS":"210987654321","Service":["ec2.amazonaws.com"],"Federated":"accounts.google.com"},"Action":"sts:AssumeRole"}]}"#,
    ),
];

/// Create a role named `role_name` whose trust document is `document`.
async fn create_role(
    router: &MultiServiceRouter,
    role_name: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", document),
        ],
    )
    .await
}

/// Assert `body` is the parse-stage refusal at `line`,`column`.
fn assert_syntax_error(case: &str, status: u16, body: &str, line: usize, column: usize) {
    assert_eq!(
        status, 400,
        "case {case:?}: an unreadable principal element must be refused, got {status}: {body}"
    );
    let code = element(body, "Code");
    assert_eq!(
        code, "MalformedPolicyDocument",
        "case {case:?}: expected the malformed-document code, got {code:?}"
    );
    let message = element(body, "Message");
    let expected = format!("Syntax error at position ({line},{column})");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// RULE: `CreateRole` refuses a document whose principal element is outside the grammar, with
/// the position in the submitted text where the parser stopped, and creates no role.
#[tokio::test]
async fn a_create_is_refused_at_the_position_the_parser_stopped() {
    let router = router();

    for (index, row) in UNREADABLE.iter().enumerate() {
        let (line, column) = expected_position(row);
        let role_name = format!("PrincipalGrammar{index}");
        let (status, body) = create_role(&router, &role_name, row.document).await;
        assert_syntax_error(row.case, status, &body, line, column);

        // Nothing was written: the account holds no role under that name.
        let (status, read) = call(&router, "GetRole", &[("RoleName", &role_name)]).await;
        assert_eq!(
            status, 404,
            "case {:?}: the refused create must leave no role, got {status}: {read}",
            row.case
        );
    }
}

/// RULE, continued: `UpdateAssumeRolePolicy` refuses the same documents the same way, and the
/// role keeps the document it already held.
#[tokio::test]
async fn an_update_is_refused_and_leaves_the_held_document() {
    let router = router();
    let role_name = "PrincipalGrammarHeld";
    let (status, created) = create_role(&router, role_name, VALID_DOCUMENT).await;
    assert_eq!(status, 200, "the fixture create must succeed: {created}");

    for row in UNREADABLE {
        let (line, column) = expected_position(row);
        let (status, body) = call(
            &router,
            "UpdateAssumeRolePolicy",
            &[("RoleName", role_name), ("PolicyDocument", row.document)],
        )
        .await;
        assert_syntax_error(row.case, status, &body, line, column);

        let (status, read) = call(&router, "GetRole", &[("RoleName", role_name)]).await;
        assert_eq!(
            status, 200,
            "case {:?}: the role must still be readable, got {status}: {read}",
            row.case
        );
        let held = document_element(&read, "AssumeRolePolicyDocument");
        assert_eq!(
            held, VALID_DOCUMENT,
            "case {:?}: the refused update must leave the held document, got {held:?}",
            row.case
        );
    }
}

/// RULE, continued: a document whose principal element the grammar admits is served, and the
/// role reads back carrying it — so the clause refuses the class it is about and nothing else.
#[tokio::test]
async fn a_readable_principal_element_is_served_and_reads_back() {
    let router = router();

    for (index, (case, document)) in READABLE.iter().enumerate() {
        let role_name = format!("PrincipalGrammarOk{index}");
        let (status, created) = create_role(&router, &role_name, document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must succeed, got {status}: {created}"
        );

        let (status, read) = call(&router, "GetRole", &[("RoleName", &role_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetRole must report the created role, got {status}: {read}"
        );
        let held = document_element(&read, "AssumeRolePolicyDocument");
        let stored =
            service_com_amazonaws_iam_awsidentitymanagementv20100508::state::stored_trust_policy(
                document,
            );
        assert_eq!(
            held, stored,
            "case {case:?}: expected the role to hold {stored:?}, got {held:?}"
        );
    }
}
