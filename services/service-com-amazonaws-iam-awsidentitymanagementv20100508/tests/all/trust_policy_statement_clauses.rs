// SPDX-License-Identifier: CC0-1.0

//! What a role's TRUST POLICY may say in its statements — end to end over the awsQuery wire.
//!
//! RULE: **a role's trust policy governs taking on that one role, so each of its statements
//! may name only STS's role-session actions and may name no resource at all** — a statement
//! naming another service's action is refused with the modelled
//! `MalformedPolicyDocumentException` (awsQuery code `MalformedPolicyDocument`, HTTP 400) and
//! [`FOREIGN_ACTION`], and a statement carrying a resource element is refused with the
//! sentence naming THAT element. The clauses are the DOCUMENT's, not the
//! operation's: both operations that write the member — `CreateRole` and
//! `UpdateAssumeRolePolicy` — refuse the same document the same way, so a refused create
//! leaves no role and a refused update leaves the document the role already held.
//!
//! SOURCE for the actions: STS's role-session operations, the ones a role trust policy
//! grants — `sts:AssumeRole` and its SAML and web-identity forms, `sts:TagSession`,
//! `sts:SetSourceIdentity` and `sts:SetContext`
//! (`crate::state::trust_policy_actions::TRUST_POLICY_ACTIONS`). An action is read as the
//! policy language reads one, so a wildcard standing for the family names actions of it.
//!
//! The rows differ along what the rules generalise over: which action is named, the form the
//! element takes (one string or a list), its casing, the wildcards the language admits, which
//! spelling of the element carries the value, which statement of a two-statement document
//! carries it, and which resource element the statement carries.
//!
//! Every call goes over the wire IAM speaks, through the `MultiServiceRouter` harness
//! `tests/all/user_lifecycle.rs` owns, so what is asserted is the HTTP behaviour of a
//! PERSISTED (or refused) write rather than a handler called directly.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{call, document_element, element, error_code, router};

/// The awsQuery error code the model fixes for `MalformedPolicyDocumentException`.
const MALFORMED: &str = "MalformedPolicyDocument";

/// The awsQuery error code a read of a role the account does not hold answers with — what a
/// refused create must leave behind.
const NO_SUCH_ENTITY: &str = "NoSuchEntity";

/// AWS's sentence for a trust policy naming an action that is not one of STS's role-session
/// ones: fixed text, naming neither the statement nor the action.
const FOREIGN_ACTION: &str = "AssumeRole policy may only specify STS AssumeRole actions.";

/// AWS's sentence for a trust statement carrying the resource element: the sentence a policy
/// document carrying an element its own class prohibits is refused with, naming the element.
const PROHIBITED_RESOURCE: &str = "Has prohibited field Resource";

/// The same sentence for the resource element's complement, which the clause names in its
/// own spelling.
const PROHIBITED_NOT_RESOURCE: &str = "Has prohibited field NotResource";

/// The trust policy every role this suite creates starts out with, and the document a refused
/// update must leave the role holding.
const HELD_TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// One trust document, and the sentence a write of it is refused with — `None` for a document
/// both writers store.
struct Row {
    case: &'static str,
    document: &'static str,
    refusal: Option<&'static str>,
}

/// The rows: the STS role-session actions in the forms the language names an action in, the
/// actions outside that family, and the resource elements a trust statement may not carry.
const ROWS: &[Row] = &[
    Row {
        case: "the assume itself",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#,
        refusal: None,
    },
    Row {
        case: "the whole role-session family as a list",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":["sts:AssumeRole","sts:AssumeRoleWithSAML","sts:AssumeRoleWithWebIdentity","sts:TagSession","sts:SetSourceIdentity","sts:SetContext"]}]}"#,
        refusal: None,
    },
    Row {
        case: "the family named through a service wildcard",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:*"}]}"#,
        refusal: None,
    },
    Row {
        case: "every action",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"*"}]}"#,
        refusal: None,
    },
    Row {
        // IAM compares action names case-insensitively, so another casing of a family
        // action still names it.
        case: "the assume named in another casing",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"STS:assumerole"}]}"#,
        refusal: None,
    },
    Row {
        // A statement naming no action names none outside the family.
        case: "a statement naming no action at all",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"}}]}"#,
        refusal: None,
    },
    Row {
        case: "another service's action",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"s3:GetObject"}]}"#,
        refusal: Some(FOREIGN_ACTION),
    },
    Row {
        case: "another service's actions by wildcard",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"iam:*"}]}"#,
        refusal: Some(FOREIGN_ACTION),
    },
    Row {
        case: "an STS action that is no role-session one",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:GetCallerIdentity"}]}"#,
        refusal: Some(FOREIGN_ACTION),
    },
    Row {
        case: "another service's action listed beside the assume",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":["sts:AssumeRole","sqs:SendMessage"]}]}"#,
        refusal: Some(FOREIGN_ACTION),
    },
    Row {
        case: "the second statement naming another service's action",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"},{"Effect":"Deny","Principal":{"Service":"ec2.amazonaws.com"},"Action":"kms:Decrypt"}]}"#,
        refusal: Some(FOREIGN_ACTION),
    },
    Row {
        case: "the complement spelling naming another service's actions",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Deny","Principal":{"Service":"ec2.amazonaws.com"},"NotAction":"s3:*"}]}"#,
        refusal: Some(FOREIGN_ACTION),
    },
    Row {
        case: "a statement carrying a resource",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole","Resource":"*"}]}"#,
        refusal: Some(PROHIBITED_RESOURCE),
    },
    Row {
        case: "a statement carrying the complement of the resource element",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole","NotResource":"arn:aws:iam::000000000000:role/other"}]}"#,
        refusal: Some(PROHIBITED_NOT_RESOURCE),
    },
    Row {
        case: "the second statement carrying a resource",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"},{"Effect":"Deny","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:TagSession","Resource":"*"}]}"#,
        refusal: Some(PROHIBITED_RESOURCE),
    },
];

/// The trust policy `GetRole` reports for a role the account holds, percent-decoded back to
/// plain JSON as IAM's contract tells a caller to read a policy document.
async fn reported_trust_policy(
    router: &MultiServiceRouter,
    role_name: &str,
    case: &str,
) -> String {
    let (status, body) = call(router, "GetRole", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetRole must succeed, got {status}: {body}"
    );
    document_element(&body, "AssumeRolePolicyDocument")
}

/// RULE over `CreateRole`: a trust document breaking either clause creates no role, and one
/// breaking neither is stored and reads back.
#[tokio::test]
async fn create_role_is_held_to_what_a_trust_policy_may_state() {
    let router = router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let role_name = format!("trust-clause-{index:02}");
        let (status, body) = call(
            &router,
            "CreateRole",
            &[
                ("RoleName", role_name.as_str()),
                ("AssumeRolePolicyDocument", row.document),
            ],
        )
        .await;

        let Some(refusal) = row.refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: a trust document the clauses admit must be stored, got \
                 {status}: {body}"
            );
            let stored = reported_trust_policy(&router, &role_name, case).await;
            assert_eq!(
                stored, row.document,
                "case {case:?}: the stored trust policy must read back as it was sent, got \
                 {stored}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, MALFORMED,
            "case {case:?}: expected the modelled awsQuery code, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, refusal,
            "case {case:?}: expected the refusal worded {refusal:?}, got {message:?}"
        );

        // Nothing was persisted: the role the refused create named does not exist.
        let (read_status, read_body) =
            call(&router, "GetRole", &[("RoleName", role_name.as_str())]).await;
        assert_eq!(
            read_status, 404,
            "case {case:?}: a refused create must persist nothing, got {read_status}: \
             {read_body}"
        );
        let read_code = error_code(&read_body);
        assert_eq!(
            read_code, NO_SUCH_ENTITY,
            "case {case:?}: expected {NO_SUCH_ENTITY} from the read, got {read_code:?}"
        );
    }
}

/// RULE over `UpdateAssumeRolePolicy`: the same clauses decide a REPLACEMENT of the member,
/// and a refused replacement leaves the role holding the document it had.
#[tokio::test]
async fn update_assume_role_policy_is_held_to_the_same_clauses() {
    let router = router();
    let role_name = "trust-clause-updates";
    let (status, body) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", HELD_TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreateRole must succeed, got {status}: {body}"
    );

    for row in ROWS {
        let case = row.case;
        let held = reported_trust_policy(&router, role_name, case).await;
        let (status, body) = call(
            &router,
            "UpdateAssumeRolePolicy",
            &[("RoleName", role_name), ("PolicyDocument", row.document)],
        )
        .await;

        let Some(refusal) = row.refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: a trust document the clauses admit must replace the held one, \
                 got {status}: {body}"
            );
            let stored = reported_trust_policy(&router, role_name, case).await;
            assert_eq!(
                stored, row.document,
                "case {case:?}: the replacement must read back as it was sent, got {stored}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected the update to be refused, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, MALFORMED,
            "case {case:?}: expected the modelled awsQuery code, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message, refusal,
            "case {case:?}: expected the refusal worded {refusal:?}, got {message:?}"
        );

        let after = reported_trust_policy(&router, role_name, case).await;
        assert_eq!(
            after, held,
            "case {case:?}: a refused update must leave the held document as it was, got \
             {after}"
        );
    }
}
