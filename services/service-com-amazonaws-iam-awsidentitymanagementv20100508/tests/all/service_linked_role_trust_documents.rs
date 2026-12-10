// SPDX-License-Identifier: CC0-1.0

//! The trust document a SERVICE-LINKED role carries, end to end over the awsQuery wire.
//!
//! RULE: for a service-linked role the trust policy is composed by AWS rather than by the
//! caller, and it is answered in the two forms every trust document is answered in: the
//! create restates the document it was HANDED — here the one IAM composed, which carries a
//! space after each `:` and `,`, states the action it allows first, names no `Sid`, and
//! writes both the action and the service principal as one-element ARRAYS — while the account
//! HOLDS the rendering of that text, which every later read reports: compact, its statement's
//! elements in the order a held policy states them, and each one-element string-or-array
//! element written as its string. Both are percent-encoded, which is how IAM carries a policy
//! document ("policies returned by this operation are URL-encoded compliant with RFC 3986",
//! `GetRole`). What a client hashes or diffs to detect drift is the document's TEXT, so one
//! text has to come back from every READER of the role — `GetRole`, `UpdateRoleDescription`'s
//! own answer and a page of `ListRoles`.
//!
//! The rows differ along what the rule generalises over: which service the role is linked to
//! (how many labels its principal carries included), how the request spelled the principal's
//! case, and whether the role was asked for under a custom suffix — so a document computed
//! from anything but the principal, or a reader that echoed the create's text instead of the
//! held one, is caught whichever row drives it.
//!
//! The awsQuery harness (router, call, element, document_element) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use crate::policy_document_encoding::assert_percent_encoded;
use crate::role_lifecycle::{borrowed, param};
use crate::user_lifecycle::{call, document_element, document_elements, element, router};

/// One role this suite stands up, with the two texts it must report.
struct TrustDocumentCase {
    /// What makes the row its own case.
    case: String,
    /// `AWSServiceName` as the request spells it.
    service_name: String,
    /// `CustomSuffix`, for the rows that ask for the role under one.
    custom_suffix: Option<&'static str>,
}

/// The document IAM COMPOSES for a service-linked role of `service_principal`, which the
/// create restates: a space after each `:` and `,`, the action first, and the action and the
/// principal each a one-element array.
pub fn composed_document(service_principal: &str) -> String {
    format!(
        r#"{{"Version": "2012-10-17", "Statement": [{{"Action": ["sts:AssumeRole"], "Effect": "Allow", "Principal": {{"Service": ["{service_principal}"]}}}}]}}"#
    )
}

/// The document the account HOLDS for that role, which every read reports: the composed text
/// rendered — compact, the statement's elements in the held order, and the action and the
/// principal each written as the string their one-element array held.
pub fn held_document(service_principal: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"Service":"{service_principal}"}},"Action":"sts:AssumeRole"}}]}}"#
    )
}

/// The table: services whose principals differ in how many labels they carry, one named in a
/// different case (a principal is a DNS-style name, so another spelling addresses the same
/// service), and one asked for under a custom suffix. Source: the published names
/// `tests/all/service_linked_roles.rs` pins.
fn cases() -> Vec<TrustDocumentCase> {
    let mut cases: Vec<TrustDocumentCase> = Vec::new();
    for principal in [
        "autoscaling.amazonaws.com",
        "elasticbeanstalk.amazonaws.com",
        "ecs.amazonaws.com",
        "rds.application-autoscaling.amazonaws.com",
    ] {
        cases.push(TrustDocumentCase {
            case: format!("{principal} is linked to its own role"),
            service_name: principal.to_string(),
            custom_suffix: None,
        });
    }
    cases.push(TrustDocumentCase {
        case: "a principal named in a different case".to_string(),
        service_name: "AutoScaling.amazonaws.com".to_string(),
        custom_suffix: Some("shouted"),
    });
    cases.push(TrustDocumentCase {
        case: "a role asked for under a custom suffix".to_string(),
        service_name: "cloudtrail.amazonaws.com".to_string(),
        custom_suffix: Some("probe"),
    });
    cases
}

/// Stand up one row's service-linked role, answering the name the create reported and the
/// document its own answer carried.
async fn create_role(router: &MultiServiceRouter, case: &TrustDocumentCase) -> (String, String) {
    let mut params = vec![param("AWSServiceName", &case.service_name)];
    if let Some(suffix) = case.custom_suffix {
        params.push(param("CustomSuffix", suffix));
    }
    let (status, body) = call(router, "CreateServiceLinkedRole", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: CreateServiceLinkedRole must succeed, got {status}: {body}",
        case.case
    );
    assert_percent_encoded(&case.case, &element(&body, "AssumeRolePolicyDocument"));
    (
        element(&body, "RoleName"),
        document_element(&body, "AssumeRolePolicyDocument"),
    )
}

/// The document `GetRole` reports for `role_name`.
async fn read_document(router: &MultiServiceRouter, case: &str, role_name: &str) -> String {
    let (status, body) = call(router, "GetRole", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetRole must report the held role, got {status}: {body}"
    );
    assert_percent_encoded(case, &element(&body, "AssumeRolePolicyDocument"));
    document_element(&body, "AssumeRolePolicyDocument")
}

/// RULE: the create restates the document IAM composed for the role, and every later reader
/// reports the rendering the account holds for it.
#[tokio::test]
async fn a_service_linked_role_is_created_with_the_composed_document_and_read_as_the_held_one() {
    let router = router();

    for case in cases() {
        let composed = composed_document(&case.service_name);
        let held = held_document(&case.service_name);
        let (role_name, created) = create_role(&router, &case).await;
        assert_eq!(
            created, composed,
            "case {:?}: expected the create to report the composed document {composed:?}, got \
             {created:?}",
            case.case
        );

        let read = read_document(&router, &case.case, &role_name).await;
        assert_eq!(
            read, held,
            "case {:?}: expected GetRole to report the held document {held:?}, got {read:?}",
            case.case
        );

        // The mutating call a service-linked role admits — "you can edit the description of a
        // service-linked role" — answers with the role, so its body carries the HELD text.
        let params = vec![
            param("RoleName", &role_name),
            param("Description", "driven by the suite"),
        ];
        let (status, body) = call(&router, "UpdateRoleDescription", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {:?}: UpdateRoleDescription must succeed on a service-linked role, got \
             {status}: {body}",
            case.case
        );
        assert_percent_encoded(&case.case, &element(&body, "AssumeRolePolicyDocument"));
        let updated = document_element(&body, "AssumeRolePolicyDocument");
        assert_eq!(
            updated, held,
            "case {:?}: expected UpdateRoleDescription's own answer to report {held:?}, got \
             {updated:?}",
            case.case
        );

        // And the write changed nothing about the document: the read after it reports the
        // same text.
        let again = read_document(&router, &case.case, &role_name).await;
        assert_eq!(
            again, held,
            "case {:?}: expected the document to survive the description update, got {again:?}",
            case.case
        );
    }
}

/// RULE, continued: the listing of the account's roles reports the held text for each of
/// them, so a client that enumerates roles sees what a single read reports.
#[tokio::test]
async fn a_listing_reports_the_held_service_linked_trust_documents() {
    let router = router();
    let cases = cases();
    for case in &cases {
        create_role(&router, case).await;
    }

    let (status, body) = call(
        &router,
        "ListRoles",
        &[("PathPrefix", "/aws-service-role/"), ("MaxItems", "1000")],
    )
    .await;
    assert_eq!(status, 200, "ListRoles must succeed, got {status}: {body}");
    let listed = document_elements(&body, "AssumeRolePolicyDocument");
    for case in &cases {
        let held = held_document(&case.service_name);
        assert!(
            listed.contains(&held),
            "case {:?}: expected the listing to report {held:?}, got {listed:?}",
            case.case
        );
        let composed = composed_document(&case.service_name);
        assert!(
            !listed.contains(&composed),
            "case {:?}: a listing reports the HELD document, not the composed one, got \
             {listed:?}",
            case.case
        );
    }
}

/// RULE, continued: the two forms are two spellings of ONE policy — the held text is what a
/// rendering of the composed text produces, and rendering it again changes nothing — so a
/// client that reads the document back and submits it somewhere stores the same text again.
#[tokio::test]
async fn the_held_document_is_the_rendering_of_the_composed_one() {
    for case in cases() {
        let composed = composed_document(&case.service_name);
        let held = held_document(&case.service_name);
        assert_ne!(
            composed, held,
            "case {:?}: the two forms must differ for this suite to mean anything",
            case.case
        );
        let rendered =
            service_com_amazonaws_iam_awsidentitymanagementv20100508::state::stored_trust_policy(
                &composed,
            );
        assert_eq!(
            rendered, held,
            "case {:?}: expected the composed document to render to {held:?}, got {rendered:?}",
            case.case
        );
        let again =
            service_com_amazonaws_iam_awsidentitymanagementv20100508::state::stored_trust_policy(
                &held,
            );
        assert_eq!(
            again, held,
            "case {:?}: the held document must be a fixed point, got {again:?}",
            case.case
        );
    }
}
