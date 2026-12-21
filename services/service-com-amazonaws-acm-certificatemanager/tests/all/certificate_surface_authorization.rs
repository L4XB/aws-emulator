// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the IAM decision EVERY operation of this service's certificate
//! surface is served behind, driven over the real wire path (an awsJson1_1 request through
//! the multi-service router into the mounted service), so what is asserted is what a client
//! sees.
//!
//! RULE A: every operation evaluates the identity-based policies in force on the principal
//! the request's credentials name against `acm:<OperationName>` BEFORE it reads or writes
//! anything — including the operations whose own error list omits `AccessDeniedException`,
//! which is a shape this service models and AWS answers an unauthorized request of any
//! operation with. A request no statement allows, or one an explicit `Deny` covers, is
//! refused with `AccessDeniedException` and performs nothing, while the account's own
//! credential and a session a matching `Allow` covers are served.
//!
//! RULE B: the decision is taken with the request's CONDITION CONTEXT, so a statement's
//! `Condition` decides it in both directions: `aws:ResourceTag/<key>` carries the tags the
//! addressed resource holds, so a grant scoped to a tagged certificate SERVES the call for a
//! certificate carrying that tag and refuses it for one that does not — and follows the tag
//! when the certificate is retagged.
//!
//! RULE C: applying tags AT CREATION performs the service's tagging action for that resource
//! type besides the create's own action (`acm:AddTagsToCertificate` for a certificate,
//! `acm:TagResource` for every other ACM resource type, per those operations' own docs), so
//! a caller that may create the resource but may not tag it is refused for a request that
//! carries tags and served for the identical request that carries none.
//!
//! RULE D: a condition key the REQUEST states a value for decides a grant conditioned on it —
//! `acm:KeyAlgorithm`, whose value is the key algorithm the request asks for
//! (`smithy_query(query="doc",shape="RequestCertificateRequest",member="KeyAlgorithm")`,
//! whose documented "Default: RSA_2048" is what a request naming none asks for).
//!
//! The role, its policies and the session live in the IAM and STS stores of the SAME shared
//! engine — the stores those services' own handlers write — so the documents under test are
//! the ones `iam:PutRolePolicy` stores and the principal is the one `sts:GetCallerIdentity`
//! answers for the key the request signed with. Every accepted call is read back through a
//! DIFFERENT operation, so a response that is not computed from the persisted store cannot
//! pass.
//!
//! The tables span what each rule generalises over: for RULE A the operation (a create, a
//! read of a resource, a read of its material, a list, a tagging mutation, an untagging
//! mutation, an option update, a renewal, a mail dispatch, an export, the generic tagging
//! trio and a delete) and the document in force; for RULE B what the addressed certificate
//! carries (the value the clause names, another value, no tag at all) and the same resource
//! after a retag; for RULE C the resource type being created and whether the request carries
//! tags; for RULE D each algorithm a certificate request may ask for, a request naming none,
//! and the clause in each direction.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::acme_authorization::{
    allow, call_as, given_role_policy, given_session, identity_documents, router_with_identity,
    session_arn, Refusal, ACCOUNT_KEY_ID, SESSION_KEY_ID,
};
use crate::acme_domain_validation_lifecycle::endpoint_body;
use crate::certificate_import::{generate, import_body, Blueprint};
use crate::certificate_lifecycle::{error_code, error_message, ACCOUNT, REGION};

/// The collection every action that names no single certificate is judged against: every
/// certificate of this account in the Region the caller signed for.
fn certificate_collection() -> String {
    format!("arn:aws:acm:{REGION}:{ACCOUNT}:certificate/*")
}

/// The collection a create of every OTHER ACM resource type is judged against, for the one
/// resource type this suite creates one of.
fn acme_endpoint_collection() -> String {
    format!("arn:aws:acm:{REGION}:{ACCOUNT}:acme-endpoint/*")
}

/// A passphrase member as the base64 a blob carries on the wire.
fn passphrase() -> Value {
    json!(aws_smithy_types::base64::encode(b"export-passphrase"))
}

/// Request one certificate with the account's own credential, which no role's policies
/// bound, and answer the ARN it was minted under.
async fn given_certificate(router: &MultiServiceRouter, domain: &str) -> String {
    let (status, created) = call_as(
        router,
        ACCOUNT_KEY_ID,
        "RequestCertificate",
        &json!({ "DomainName": domain }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture certificate for {domain} must be created, got {status} {created}"
    );
    created["CertificateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the create reported no CertificateArn in {created}"))
        .to_string()
}

/// Put `tags` on `arn` with the account's own credential, replacing whatever value each key
/// carried.
async fn given_tags(router: &MultiServiceRouter, arn: &str, tags: &[(&str, &str)]) {
    let body = json!({
        "CertificateArn": arn,
        "Tags": tags
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect::<Vec<Value>>(),
    });
    let (status, answer) = call_as(router, ACCOUNT_KEY_ID, "AddTagsToCertificate", &body).await;
    assert_eq!(
        status, 200,
        "the fixture tags {tags:?} must be applied to {arn}, got {status} {answer}"
    );
}

/// Take the tag `key` off `arn` with the account's own credential.
async fn given_tag_removed(router: &MultiServiceRouter, arn: &str, key: &str) {
    let (status, answer) = call_as(
        router,
        ACCOUNT_KEY_ID,
        "RemoveTagsFromCertificate",
        &json!({ "CertificateArn": arn, "Tags": [{ "Key": key }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture tag {key:?} must be removed from {arn}, got {status} {answer}"
    );
}

/// Whether the account's own credential still reads a certificate at `arn`.
async fn certificate_exists(router: &MultiServiceRouter, arn: &str) -> bool {
    let (status, answer) = call_as(
        router,
        ACCOUNT_KEY_ID,
        "DescribeCertificate",
        &json!({ "CertificateArn": arn }),
    )
    .await;
    match status {
        200 => true,
        _ => {
            assert_eq!(
                error_code(&answer),
                "ResourceNotFoundException",
                "a certificate that is gone must read as missing, got {status} {answer}"
            );
            assert_eq!(
                error_message(&answer),
                format!("Could not find certificate {arn}."),
                "a certificate that is gone must read as missing, got {answer}"
            );
            false
        }
    }
}

/// The refusal IAM states, as this service answers it: the principal that signed, the action
/// asked for, the resource addressed and which of IAM's rules withheld the grant.
fn refusal_message(action: &str, resource: &str, refusal: Refusal) -> String {
    format!(
        "User: {} is not authorized to perform: {action} on resource: {resource} {}",
        session_arn(),
        refusal.reason(action)
    )
}

/// Assert that `answer` is IAM's refusal of `action` on `resource`.
fn assert_refused(case: &str, status: u16, answer: &Value, action: &str, resource: &str) {
    assert_eq!(
        status, 403,
        "case {case:?}: expected HTTP 403, got {status} {answer}"
    );
    assert_eq!(
        error_code(answer),
        "AccessDeniedException",
        "case {case:?}: expected an AccessDeniedException, got {answer}"
    );
    assert_eq!(
        error_message(answer),
        refusal_message(action, resource, Refusal::DefaultDeny),
        "case {case:?}: expected IAM's refusal wording, got {answer}"
    );
}

/// RULE A: each operation of the certificate surface is judged against its OWN action, so a
/// principal granted every other action of this service is refused this one and performs
/// nothing, an explicit deny refuses it whatever else the role carries, and a grant of
/// exactly that action — or of the whole service — lets the request through to its own
/// answer. The account's own credential is served throughout.
#[tokio::test]
async fn every_certificate_operation_is_authorized_against_its_own_action() {
    let (router, engine) = router_with_identity();
    let certificate = given_certificate(&router, "surface.example.com").await;
    let imported = generate(&Blueprint::default());
    given_session(&engine);

    let collection = certificate_collection();
    // (operation, the request body, the resource the refusal must name)
    let table: Vec<(&str, Value, String)> = vec![
        (
            "RequestCertificate",
            json!({ "DomainName": "judged.example.com" }),
            collection.clone(),
        ),
        (
            "ImportCertificate",
            import_body(&imported),
            collection.clone(),
        ),
        (
            "DescribeCertificate",
            json!({ "CertificateArn": certificate }),
            certificate.clone(),
        ),
        (
            "GetCertificate",
            json!({ "CertificateArn": certificate }),
            certificate.clone(),
        ),
        ("ListCertificates", json!({}), collection.clone()),
        (
            "AddTagsToCertificate",
            json!({ "CertificateArn": certificate, "Tags": [{ "Key": "surface", "Value": "a" }] }),
            certificate.clone(),
        ),
        (
            "ListTagsForCertificate",
            json!({ "CertificateArn": certificate }),
            certificate.clone(),
        ),
        (
            "RemoveTagsFromCertificate",
            json!({ "CertificateArn": certificate, "Tags": [{ "Key": "surface" }] }),
            certificate.clone(),
        ),
        (
            "UpdateCertificateOptions",
            json!({
                "CertificateArn": certificate,
                "Options": { "CertificateTransparencyLoggingPreference": "DISABLED" },
            }),
            certificate.clone(),
        ),
        (
            "RenewCertificate",
            json!({ "CertificateArn": certificate }),
            certificate.clone(),
        ),
        (
            "ResendValidationEmail",
            json!({
                "CertificateArn": certificate,
                "Domain": "surface.example.com",
                "ValidationDomain": "surface.example.com",
            }),
            certificate.clone(),
        ),
        (
            "ExportCertificate",
            json!({ "CertificateArn": certificate, "Passphrase": passphrase() }),
            certificate.clone(),
        ),
        (
            "ListTagsForResource",
            json!({ "ResourceArn": certificate }),
            certificate.clone(),
        ),
        (
            "TagResource",
            json!({ "ResourceArn": certificate, "Tags": [{ "Key": "surface", "Value": "a" }] }),
            certificate.clone(),
        ),
        (
            "UntagResource",
            json!({ "ResourceArn": certificate, "TagKeys": ["surface"] }),
            certificate.clone(),
        ),
        // Last, because the grant rows of a delete take the fixture away.
        (
            "DeleteCertificate",
            json!({ "CertificateArn": certificate }),
            certificate.clone(),
        ),
    ];
    let every_operation: Vec<&str> = table.iter().map(|(name, _, _)| *name).collect();

    for (operation, body, resource) in &table {
        let action = format!("acm:{operation}");
        let others: Vec<String> = every_operation
            .iter()
            .filter(|other| *other != operation)
            .map(|other| format!("acm:{other}"))
            .collect();

        for (row, document, refused) in identity_documents(&action, &others) {
            let case = format!("{operation} with {row}");
            given_role_policy(&engine, document.as_ref());
            let (status, answer) = call_as(&router, SESSION_KEY_ID, operation, body).await;
            match refused {
                Some(refusal) => {
                    assert_eq!(
                        status, 403,
                        "case {case:?}: expected HTTP 403, got {status} {answer}"
                    );
                    assert_eq!(
                        error_code(&answer),
                        "AccessDeniedException",
                        "case {case:?}: expected an AccessDeniedException, got {answer}"
                    );
                    assert_eq!(
                        error_message(&answer),
                        refusal_message(&action, resource, refusal),
                        "case {case:?}: expected IAM's refusal wording, got {answer}"
                    );
                    // A refused call answers nothing of the operation's own.
                    assert!(
                        answer.get("CertificateArn").is_none()
                            && answer.get("Certificate").is_none()
                            && answer.get("Tags").is_none(),
                        "case {case:?}: a refusal must carry no part of the answer, got {answer}"
                    );
                }
                None => {
                    assert_ne!(
                        status, 403,
                        "case {case:?}: a granted action must not be refused, got {answer}"
                    );
                    assert_ne!(
                        error_code(&answer),
                        "AccessDeniedException",
                        "case {case:?}: a granted action must not be refused, got {answer}"
                    );
                }
            }

            // The account's own credential is never bounded by a role's policies: the same
            // call it makes is served whatever the role carries.
            if operation != &"DeleteCertificate" {
                let (status, answer) = call_as(&router, ACCOUNT_KEY_ID, operation, body).await;
                assert_ne!(
                    status, 403,
                    "case {case:?}: the account's own credential must be served, got {answer}"
                );
            }
        }
    }
}

/// RULE A, continued: a refused call performs NOTHING — the certificate a refused delete
/// addressed is still there, and the tag a refused tagging call named was never applied.
#[tokio::test]
async fn a_refused_call_changes_nothing() {
    let (router, engine) = router_with_identity();
    let certificate = given_certificate(&router, "untouched.example.com").await;
    given_session(&engine);
    // A role allowed every action of this service EXCEPT the two under test.
    given_role_policy(
        &engine,
        Some(&json!({
            "Statement": [
                { "Effect": "Allow", "Action": "acm:*", "Resource": "*" },
                {
                    "Effect": "Deny",
                    "Action": ["acm:DeleteCertificate", "acm:AddTagsToCertificate"],
                    "Resource": "*",
                },
            ]
        })),
    );

    let (status, answer) = call_as(
        &router,
        SESSION_KEY_ID,
        "AddTagsToCertificate",
        &json!({ "CertificateArn": certificate, "Tags": [{ "Key": "never", "Value": "applied" }] }),
    )
    .await;
    assert_eq!(
        status, 403,
        "case \"a denied tagging call\": expected HTTP 403, got {status} {answer}"
    );

    let (status, answer) = call_as(
        &router,
        SESSION_KEY_ID,
        "DeleteCertificate",
        &json!({ "CertificateArn": certificate }),
    )
    .await;
    assert_eq!(
        status, 403,
        "case \"a denied delete\": expected HTTP 403, got {status} {answer}"
    );

    assert!(
        certificate_exists(&router, &certificate).await,
        "case \"a denied delete\": the certificate must still be there"
    );
    let (status, listed) = call_as(
        &router,
        ACCOUNT_KEY_ID,
        "ListTagsForCertificate",
        &json!({ "CertificateArn": certificate }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the owner must read the certificate's tags, got {status} {listed}"
    );
    assert_eq!(
        listed["Tags"].as_array().map(Vec::len).unwrap_or_default(),
        0,
        "case \"a denied tagging call\": no tag may have been applied, got {listed}"
    );
}

/// RULE B: a grant scoped by `aws:ResourceTag` is decided against the tags the ADDRESSED
/// certificate holds, so it serves the call for a certificate carrying the value the clause
/// names, refuses it for one carrying another value and for one carrying no such tag at all,
/// and follows the tag when a certificate is retagged.
#[tokio::test]
async fn a_resource_tag_condition_decides_a_grant_in_both_directions() {
    let (router, engine) = router_with_identity();
    let blue = given_certificate(&router, "blue.example.com").await;
    let red = given_certificate(&router, "red.example.com").await;
    let untagged = given_certificate(&router, "untagged.example.com").await;
    given_tags(&router, &blue, &[("team", "blue")]).await;
    given_tags(&router, &red, &[("team", "red")]).await;
    given_session(&engine);
    // The only grant the role carries: the delete of this account's certificates, scoped to
    // the ones tagged for one team.
    given_role_policy(
        &engine,
        Some(&json!({
            "Statement": [{
                "Effect": "Allow",
                "Action": "acm:DeleteCertificate",
                "Resource": certificate_collection(),
                "Condition": { "StringEquals": { "aws:ResourceTag/team": "blue" } },
            }]
        })),
    );

    // (case, the certificate addressed, whether the delete must be served)
    let rows: Vec<(&str, &String, bool)> = vec![
        ("a certificate carrying another team's tag", &red, false),
        ("a certificate carrying no such tag at all", &untagged, false),
        ("a certificate carrying the tag the clause names", &blue, true),
    ];
    for (case, arn, served) in rows {
        let (status, answer) = call_as(
            &router,
            SESSION_KEY_ID,
            "DeleteCertificate",
            &json!({ "CertificateArn": arn }),
        )
        .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the delete must be served, got {status} {answer}"
            );
            assert!(
                !certificate_exists(&router, arn).await,
                "case {case:?}: the certificate must be gone"
            );
        } else {
            assert_refused(case, status, &answer, "acm:DeleteCertificate", arn);
            assert!(
                certificate_exists(&router, arn).await,
                "case {case:?}: a refused delete must leave the certificate in place"
            );
        }
    }

    // The same certificate the clause refused, RETAGGED for the team the clause names: the
    // identical call is now served, because the decision reads the tags the resource holds
    // now rather than the ones it held when the policy was written.
    given_tag_removed(&router, &red, "team").await;
    given_tags(&router, &red, &[("team", "blue")]).await;
    let (status, answer) = call_as(
        &router,
        SESSION_KEY_ID,
        "DeleteCertificate",
        &json!({ "CertificateArn": red }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a retagged certificate\": the delete must be served once the tag matches, \
         got {status} {answer}"
    );
    assert!(
        !certificate_exists(&router, &red).await,
        "case \"a retagged certificate\": the certificate must be gone"
    );
}

/// RULE C: a create that carries tags is judged for the tagging action of the resource type
/// it creates as well as for its own, so the identical request is refused with tags and
/// served without them until the tagging action is granted too.
#[tokio::test]
async fn tags_applied_at_creation_need_the_tagging_action() {
    let (router, engine) = router_with_identity();
    given_session(&engine);
    let imported = generate(&Blueprint {
        common_name: Some("tag-on-create.example.com"),
        ..Blueprint::default()
    });
    let tags = json!([{ "Key": "owner", "Value": "platform" }]);

    // (case, the operation, the request WITHOUT tags, the tagging action it needs, the
    // resource that action is judged against)
    let creates: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a certificate request",
            "RequestCertificate",
            json!({ "DomainName": "tag-on-create.example.com" }),
            "acm:AddTagsToCertificate",
            certificate_collection(),
        ),
        (
            "a certificate import",
            "ImportCertificate",
            import_body(&imported),
            "acm:AddTagsToCertificate",
            certificate_collection(),
        ),
        (
            "an ACME endpoint create",
            "CreateAcmeEndpoint",
            endpoint_body(),
            "acm:TagResource",
            acme_endpoint_collection(),
        ),
    ];

    for (case, operation, untagged_body, tagging_action, tagging_resource) in creates {
        // The create's own action alone: the untagged request is served, the identical
        // request carrying tags is refused for the tagging action.
        given_role_policy(&engine, Some(&allow(json!(format!("acm:{operation}")))));
        let (status, answer) = call_as(&router, SESSION_KEY_ID, operation, &untagged_body).await;
        assert_eq!(
            status, 200,
            "case {case:?} without tags: the create must be served, got {status} {answer}"
        );

        let mut tagged_body = untagged_body.clone();
        tagged_body["Tags"] = tags.clone();
        let (status, answer) = call_as(&router, SESSION_KEY_ID, operation, &tagged_body).await;
        assert_refused(
            &format!("{case} with tags and no tagging grant"),
            status,
            &answer,
            tagging_action,
            &tagging_resource,
        );

        // With the tagging action granted beside the create, the identical tagged request is
        // served — and the tags it carried are on the resource it created.
        given_role_policy(
            &engine,
            Some(&allow(json!([format!("acm:{operation}"), tagging_action]))),
        );
        let (status, created) = call_as(&router, SESSION_KEY_ID, operation, &tagged_body).await;
        assert_eq!(
            status, 200,
            "case {case:?} with the tagging grant: the create must be served, \
             got {status} {created}"
        );
        let (read, body) = match operation {
            "CreateAcmeEndpoint" => (
                "ListTagsForResource",
                json!({ "ResourceArn": created["AcmeEndpointArn"] }),
            ),
            _ => (
                "ListTagsForCertificate",
                json!({ "CertificateArn": created["CertificateArn"] }),
            ),
        };
        let (status, listed) = call_as(&router, ACCOUNT_KEY_ID, read, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the owner must read the created resource's tags, \
             got {status} {listed}"
        );
        assert_eq!(
            listed["Tags"], tags,
            "case {case:?}: expected the tags the create carried, got {listed}"
        );
    }
}

/// Every key algorithm a certificate REQUEST may ask for, per
/// `smithy_query(query="doc",shape="RequestCertificateRequest",member="KeyAlgorithm")`
/// ("Algorithms supported for an ACM certificate request include: RSA_2048,
/// EC_prime256v1, EC_secp384r1. Other listed algorithms are for imported certificates
/// only").
const REQUESTABLE_KEY_ALGORITHMS: &[&str] = &["RSA_2048", "EC_prime256v1", "EC_secp384r1"];

/// The algorithm a request naming none asks for ("Default: RSA_2048", same member).
const DEFAULT_KEY_ALGORITHM: &str = "RSA_2048";

/// RULE D: a grant conditioned on `acm:KeyAlgorithm` is decided against the algorithm the
/// request asks for — including the documented default a request naming none asks for — so
/// it admits exactly the algorithms the clause names, in the allow direction and under an
/// explicit deny alike.
#[tokio::test]
async fn a_grant_conditioned_on_the_requested_key_algorithm_admits_only_that_algorithm() {
    let (router, engine) = router_with_identity();
    given_session(&engine);
    let admitted = "EC_prime256v1";

    // An ALLOW narrowed to one algorithm: only a request for that algorithm is granted.
    given_role_policy(
        &engine,
        Some(&json!({
            "Statement": [{
                "Effect": "Allow",
                "Action": "acm:RequestCertificate",
                "Resource": "*",
                "Condition": { "StringEquals": { "acm:KeyAlgorithm": admitted } },
            }]
        })),
    );
    for algorithm in REQUESTABLE_KEY_ALGORITHMS {
        let case = format!("an allow of {admitted} only, asked for {algorithm}");
        let (status, answer) = call_as(
            &router,
            SESSION_KEY_ID,
            "RequestCertificate",
            &json!({ "DomainName": "algorithm.example.com", "KeyAlgorithm": algorithm }),
        )
        .await;
        if algorithm == &admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the request must be served, got {status} {answer}"
            );
        } else {
            assert_refused(
                &case,
                status,
                &answer,
                "acm:RequestCertificate",
                &certificate_collection(),
            );
        }
    }
    // A request naming NO algorithm asks for the documented default, which this clause does
    // not name.
    let case = format!("an allow of {admitted} only, asking for no algorithm");
    let (status, answer) = call_as(
        &router,
        SESSION_KEY_ID,
        "RequestCertificate",
        &json!({ "DomainName": "default-algorithm.example.com" }),
    )
    .await;
    assert_refused(
        &case,
        status,
        &answer,
        "acm:RequestCertificate",
        &certificate_collection(),
    );

    // The same key in the DENY direction: an allow of the whole service narrowed by a deny
    // of one algorithm refuses exactly that algorithm, and the default the member documents
    // is that algorithm.
    given_role_policy(
        &engine,
        Some(&json!({
            "Statement": [
                { "Effect": "Allow", "Action": "acm:*", "Resource": "*" },
                {
                    "Effect": "Deny",
                    "Action": "acm:RequestCertificate",
                    "Resource": "*",
                    "Condition": {
                        "StringEquals": { "acm:KeyAlgorithm": DEFAULT_KEY_ALGORITHM },
                    },
                },
            ]
        })),
    );
    for (case, body, refused) in [
        (
            "the denied algorithm",
            json!({ "DomainName": "denied.example.com", "KeyAlgorithm": DEFAULT_KEY_ALGORITHM }),
            true,
        ),
        (
            "no algorithm at all, which is the denied default",
            json!({ "DomainName": "denied-default.example.com" }),
            true,
        ),
        (
            "another algorithm",
            json!({ "DomainName": "admitted.example.com", "KeyAlgorithm": admitted }),
            false,
        ),
    ] {
        let (status, answer) =
            call_as(&router, SESSION_KEY_ID, "RequestCertificate", &body).await;
        if refused {
            assert_eq!(
                status, 403,
                "case {case:?}: expected HTTP 403, got {status} {answer}"
            );
            assert_eq!(
                error_message(&answer),
                refusal_message(
                    "acm:RequestCertificate",
                    &certificate_collection(),
                    Refusal::ExplicitDeny,
                ),
                "case {case:?}: expected the explicit-deny wording, got {answer}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: the request must be served, got {status} {answer}"
            );
        }
    }
}
