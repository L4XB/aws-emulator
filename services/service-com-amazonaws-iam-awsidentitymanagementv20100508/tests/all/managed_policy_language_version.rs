// SPDX-License-Identifier: CC0-1.0

//! The policy-language version a MANAGED policy's document declares — end to end over the
//! awsQuery wire.
//!
//! RULE: **a managed policy's document is held to the CURRENT version of the IAM JSON policy
//! language, so a document declaring the version it supersedes is refused and nothing is
//! stored** — the modelled `MalformedPolicyDocumentException` (awsQuery code
//! `MalformedPolicyDocument`, HTTP 400) with AWS's sentence for the clause,
//! [`SUPERSEDED_VERSION`]. The clause is the document's, not the operation's: both
//! operations that write a managed policy's document — `CreatePolicy` and
//! `CreatePolicyVersion` — refuse the same document the same way, so a policy neither gains
//! a first version nor a later one from it.
//!
//! Two neighbouring clauses are driven beside it, because what separates them is what the
//! rule says: a version the language does not publish AT ALL is no policy language to read,
//! which is refused as an error in the policy's syntax ([`UNDEFINED_VERSION`]); and the
//! `Version` element is OPTIONAL in the language, so a document declaring none is stored.
//!
//! SOURCE for the published versions: the "IAM JSON policy elements: Version" reference,
//! which publishes exactly `2012-10-17` (the current language) and `2008-10-17` (the one it
//! supersedes, "do not use this version for any new policies"). The rows below span both
//! published values and a date just past each of them, and differ along where in the
//! document the element sits, how many statements the document carries and whether the value
//! is a string at all.
//!
//! Every call goes over the wire IAM speaks, through the `MultiServiceRouter` harness
//! `tests/all/user_lifecycle.rs` owns, so what is asserted is the HTTP behaviour of a
//! PERSISTED (or refused) write rather than a handler called directly.

use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{account_id, call, document_element, element, elements, error_code, router};

/// The awsQuery error code the model fixes for `MalformedPolicyDocumentException`.
const MALFORMED: &str = "MalformedPolicyDocument";

/// The awsQuery error code a read of a policy the account does not hold answers with — what
/// a refused create must leave behind.
const NO_SUCH_ENTITY: &str = "NoSuchEntity";

/// AWS's sentence for a managed policy's document declaring a policy language the current
/// one supersedes: it names the version the language is at and nothing of the document.
const SUPERSEDED_VERSION: &str = "Policy document must be version 2012-10-17 or greater.";

/// AWS's sentence for a document declaring a version the language does not publish at all:
/// there is no policy language to read it as, so the refusal reports the policy's syntax.
const UNDEFINED_VERSION: &str = "Syntax errors in policy.";

/// One document, and the sentence the managed-policy write is refused it with — `None` for a
/// document both managed writes store.
struct Row {
    case: &'static str,
    document: &'static str,
    refusal: Option<&'static str>,
}

/// The rows: both published versions, a date just past each of them, a version that is no
/// string, and a document declaring none.
const ROWS: &[Row] = &[
    Row {
        case: "the current policy language",
        document: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        refusal: None,
    },
    Row {
        case: "the current policy language, declared after the statements",
        document: r#"{"Statement":[{"Effect":"Allow","Action":"logs:PutLogEvents","Resource":"*"}],"Version":"2012-10-17"}"#,
        refusal: None,
    },
    Row {
        // `Version` is optional in the policy language, so a document declaring none
        // declares no version this clause reads.
        case: "no version element at all",
        document: r#"{"Statement":[{"Effect":"Allow","Action":"sqs:SendMessage","Resource":"arn:aws:sqs:us-west-2:000000000000:q"}]}"#,
        refusal: None,
    },
    Row {
        case: "the superseded policy language",
        document: r#"{"Version":"2008-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        refusal: Some(SUPERSEDED_VERSION),
    },
    Row {
        case: "the superseded policy language, declared after the statements",
        document: r#"{"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}],"Version":"2008-10-17"}"#,
        refusal: Some(SUPERSEDED_VERSION),
    },
    Row {
        case: "the superseded policy language over two statements",
        document: r#"{"Version":"2008-10-17","Id":"two","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"},{"Effect":"Deny","Action":"s3:DeleteObject","Resource":"arn:aws:s3:::audit/*"}]}"#,
        refusal: Some(SUPERSEDED_VERSION),
    },
    Row {
        // One day past the current published version: a value the language does not
        // publish, so it is the neighbouring clause rather than this one.
        case: "a day past the current published version",
        document: r#"{"Version":"2012-10-18","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        refusal: Some(UNDEFINED_VERSION),
    },
    Row {
        // One day past the superseded published version, for the same reason.
        case: "a day past the superseded published version",
        document: r#"{"Version":"2008-10-18","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        refusal: Some(UNDEFINED_VERSION),
    },
    Row {
        case: "a version that is not a string",
        document: r#"{"Version":20081017,"Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#,
        refusal: Some(UNDEFINED_VERSION),
    },
];

/// A managed policy ARN is `arn:aws:iam::<account>:policy<path><name>` — IAM is global, so
/// the region segment is EMPTY.
fn policy_arn(policy_name: &str) -> String {
    format!("arn:aws:iam::{}:policy/{policy_name}", account_id())
}

/// The document `GetPolicyVersion` reports for one version of a policy, percent-decoded back
/// to plain JSON as IAM's contract tells a caller to read a policy document.
async fn reported_document(
    router: &MultiServiceRouter,
    arn: &str,
    version_id: &str,
    case: &str,
) -> String {
    let (status, body) = call(
        router,
        "GetPolicyVersion",
        &[("PolicyArn", arn), ("VersionId", version_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPolicyVersion({version_id}) must succeed, got {status}: {body}"
    );
    document_element(&body, "Document")
}

/// RULE over `CreatePolicy`: a document declaring the superseded policy language creates no
/// policy, and one declaring the current language — or none — is stored and reads back.
#[tokio::test]
async fn create_policy_is_held_to_the_current_policy_language() {
    let router = router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let policy_name = format!("language-{index:02}");
        let (status, body) = call(
            &router,
            "CreatePolicy",
            &[
                ("PolicyName", policy_name.as_str()),
                ("PolicyDocument", row.document),
            ],
        )
        .await;

        let Some(refusal) = row.refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: a document the language admits must be stored, got {status}: \
                 {body}"
            );
            // Round trip: the version the create minted carries the document it was given.
            let stored = reported_document(&router, &policy_arn(&policy_name), "v1", case).await;
            assert_eq!(
                stored, row.document,
                "case {case:?}: the stored document must read back as it was sent, got {stored}"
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

        // Nothing was persisted: the policy the refused create named does not exist.
        let (read_status, read_body) = call(
            &router,
            "GetPolicy",
            &[("PolicyArn", policy_arn(&policy_name).as_str())],
        )
        .await;
        assert_eq!(
            read_status, 404,
            "case {case:?}: a refused create must persist nothing, got {read_status}: {read_body}"
        );
        let read_code = error_code(&read_body);
        assert_eq!(
            read_code, NO_SUCH_ENTITY,
            "case {case:?}: expected {NO_SUCH_ENTITY} from the read, got {read_code:?}"
        );
    }
}

/// RULE over `CreatePolicyVersion`: the same clause decides a LATER version of a policy that
/// already exists, so a refused document mints no version and leaves the policy's versions
/// as they were.
#[tokio::test]
async fn create_policy_version_is_held_to_the_current_policy_language() {
    let router = router();
    let policy_name = "versioned-language";
    let (status, body) = call(
        &router,
        "CreatePolicy",
        &[
            ("PolicyName", policy_name),
            ("PolicyDocument", ROWS[0].document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreatePolicy must succeed, got {status}: {body}"
    );
    let arn = element(&body, "Arn");

    for row in ROWS {
        let case = row.case;
        let held = elements(
            &call(&router, "ListPolicyVersions", &[("PolicyArn", arn.as_str())])
                .await
                .1,
            "VersionId",
        );
        let (status, body) = call(
            &router,
            "CreatePolicyVersion",
            &[("PolicyArn", arn.as_str()), ("PolicyDocument", row.document)],
        )
        .await;

        let Some(refusal) = row.refusal else {
            assert_eq!(
                status, 200,
                "case {case:?}: a document the language admits must mint a version, got \
                 {status}: {body}"
            );
            // Round trip: the version that was minted carries the document it was given.
            let minted = element(&body, "VersionId");
            let stored = reported_document(&router, &arn, &minted, case).await;
            assert_eq!(
                stored, row.document,
                "case {case:?}: the minted version must carry the document sent, got {stored}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected the version to be refused, got {status}: {body}"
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

        // The policy keeps exactly the versions it held before the refused write.
        let after = elements(
            &call(&router, "ListPolicyVersions", &[("PolicyArn", arn.as_str())])
                .await
                .1,
            "VersionId",
        );
        assert_eq!(
            after, held,
            "case {case:?}: a refused version must leave the policy's versions as they were, \
             got {after:?}"
        );
    }
}
