// SPDX-License-Identifier: CC0-1.0

//! What ACM answers a `RequestCertificate` that names a root hierarchy it issues no
//! certificate from, over `POST /` with `X-Amz-Target: CertificateManager.<Op>`
//! (awsJson1_1).
//!
//! RULE under test: a `RootHierarchyType` is taken at the SHAPE whatever it spells, and a
//! hierarchy ACM issues no certificate from is refused on the ISSUANCE rule — HTTP 400
//! `ValidationException` stating that the named hierarchy is not supported for certificate
//! issuance — rather than as a member that failed an enum's value set. The hierarchies ACM
//! DOES issue from are the two the model declares, and a request naming one of those is
//! served; a request whose shape fails somewhere else is still refused for THAT, since a
//! request ACM cannot read at all never reaches the issuance rule.
//!
//! Every call goes through [`MultiServiceRouter::dispatch`], the path the emulator serves
//! real traffic on, and every refusal is read back against the store, so a refusal that
//! quietly created a certificate cannot pass.

use serde_json::{json, Value};

use crate::certificate_lifecycle::{
    call, error_code, error_message, list_all_arns, request_certificate, router,
};

/// Every `RootHierarchyType` the model declares, which are the hierarchies ACM issues a
/// certificate from (`smithy_query(query="shape",
/// shape="com.amazonaws.acm#RootHierarchyType")`).
const ISSUABLE_ROOT_HIERARCHY_TYPES: &[&str] = &["N2_AMAZON_MANAGED", "N2_SFG2_AMAZON_MANAGED"];

/// `IdempotencyToken`'s modelled maximum length (`smithy_query(query="operation",
/// operation="RequestCertificate")`: `len 1..32`).
const IDEMPOTENCY_TOKEN_MAX: usize = 32;

/// The `RequestCertificate` body for one row: a public DNS-validated request for `domain`,
/// with `root_hierarchy_type` as the hierarchy it asks to be issued from.
fn request(domain: &str, root_hierarchy_type: &str) -> Value {
    json!({
        "DomainName": domain,
        // An Amazon N2 certificate request must specify a ValidationMethod of DNS, and
        // RSA_2048 is one of the key algorithms such a request supports, so no other rule
        // of those parameters can explain a row's outcome.
        "ValidationMethod": "DNS",
        "KeyAlgorithm": "RSA_2048",
        "RootHierarchyType": root_hierarchy_type,
    })
}

/// RULE: a root hierarchy outside the issuance set is refused with HTTP 400
/// `ValidationException` naming that hierarchy and the issuance rule, and nothing is
/// stored for it.
#[tokio::test]
async fn a_root_hierarchy_acm_does_not_issue_from_is_refused_on_the_issuance_rule() {
    // Rows differ along the FORM the unissuable value takes: a hierarchy of another
    // product family, a hierarchy of this family that is not an issuance one, the spelling
    // of a declared value in another case, and a value of another shape entirely.
    let rows: &[(&str, &str)] = &[
        (
            "a public TLS hierarchy, which is not an issuance hierarchy",
            "TLS_AMAZON_MANAGED_PUBLIC",
        ),
        (
            "a cross-signed public TLS hierarchy",
            "TLS_SFG2_AMAZON_MANAGED_PUBLIC",
        ),
        (
            "a declared hierarchy spelled in lower case",
            "n2_amazon_managed",
        ),
        ("a hierarchy of no known family", "LEGACY_ROOT"),
    ];

    for (case, root_hierarchy_type) in rows {
        let router = router();
        let body = request("issuance.example.com", root_hierarchy_type);
        let (status, response) = call(&router, "RequestCertificate", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the request to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response}"
        );
        assert_eq!(
            error_message(&response),
            format!(
                "Root hierarchy type {root_hierarchy_type} is not supported for certificate \
                 issuance."
            ),
            "case {case:?}: expected the issuance rule as the refusal, got {response}"
        );
        // The refusal created nothing: no certificate is listed, under any hierarchy or
        // none.
        let stored = list_all_arns(&router, &json!({})).await;
        let n2 = list_all_arns(
            &router,
            &json!({ "RootHierarchyTypes": ISSUABLE_ROOT_HIERARCHY_TYPES }),
        )
        .await;
        assert!(
            stored.is_empty() && n2.is_empty(),
            "case {case:?}: a refused request stores no certificate, got {stored:?} and {n2:?}"
        );
    }
}

/// RULE: the hierarchies ACM issues from are served — the issuance refusal is about WHICH
/// hierarchy was named and not about naming one at all.
#[tokio::test]
async fn every_issuable_root_hierarchy_is_served() {
    let router = router();
    for root_hierarchy_type in ISSUABLE_ROOT_HIERARCHY_TYPES {
        let domain = format!(
            "{}.issuable.example.com",
            root_hierarchy_type.to_lowercase().replace('_', "-")
        );
        let arn = request_certificate(&router, &request(&domain, root_hierarchy_type)).await;
        let (status, response) = call(
            &router,
            "DescribeCertificate",
            &json!({ "CertificateArn": arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {root_hierarchy_type:?}: DescribeCertificate must succeed, got {status} \
             {response}"
        );
        assert_eq!(
            response["Certificate"]["RootHierarchyType"].as_str(),
            Some(*root_hierarchy_type),
            "case {root_hierarchy_type:?}: the record must carry the hierarchy requested, got \
             {response}"
        );
    }
}

/// RULE: a request whose SHAPE fails elsewhere is refused for that failure — the issuance
/// rule is reached only by a request ACM could otherwise read.
#[tokio::test]
async fn a_shape_failure_beside_an_unissuable_hierarchy_is_refused_for_the_shape() {
    let router = router();
    let mut body = request("shape.example.com", "TLS_AMAZON_MANAGED_PUBLIC");
    // A token past its modelled maximum: a member the request carried a value at, whose
    // own declared bound the value broke.
    body["IdempotencyToken"] = json!("t".repeat(IDEMPOTENCY_TOKEN_MAX + 1));
    let (status, response) = call(&router, "RequestCertificate", &body).await;
    assert_eq!(
        status, 400,
        "expected the request to be refused, got {status} {response}"
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "expected ValidationException, got {response}"
    );
    assert_eq!(
        error_message(&response),
        format!(
            "1 validation error detected: Value of the input at 'idempotencyToken' failed to \
             satisfy constraint: Member must have length less than or equal to \
             {IDEMPOTENCY_TOKEN_MAX}"
        ),
        "expected the clause about the member whose own bound failed, got {response}"
    );
    let stored = list_all_arns(&router, &json!({})).await;
    assert!(
        stored.is_empty(),
        "a refused request stores no certificate, got {stored:?}"
    );
}
