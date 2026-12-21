// SPDX-License-Identifier: CC0-1.0

//! Which Amazon Web Services service asked the CA for each certificate, as its audit report
//! states it.
//!
//! The RULE under test: an audit report row carries `requestedByServicePrincipal` only for a
//! certificate another Amazon Web Services service asked the CA for on a client's behalf —
//! through the managed issuance a certificate manager and the SCEP connector use — naming that
//! service's own principal. A certificate a client asked this service's own API for was
//! requested by no service principal, so its row states none, and the CSV column it leaves
//! empty is read by position.
//!
//! The suite drives the two-service harness in [`super::crl_bucket_resolution`]: the report is
//! read out of the object storage the CA deposited it in.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    issue_through_certificate_authority, ManagedIssuanceRequest,
};

use crate::crl_bucket_resolution::Emulator;
use crate::crl_publication::active_ca;
use crate::private_ca_lifecycle::{blob, csr_pem, string};

/// The bucket the report is deposited in.
const BUCKET: &str = "audit-report-requesters";

/// The column a row states the asking service's principal in.
const REQUESTED_BY: &str = "requestedByServicePrincipal";

/// How long a certificate a certificate manager asks the CA for is valid: a year, well inside
/// the CA's own certificate, so the CA takes the issuance on.
const MANAGED_VALIDITY: std::time::Duration = std::time::Duration::from_secs(300 * 24 * 60 * 60);

/// THE RULE: the report states the asking service for a certificate a service asked for, and
/// nothing for one a client asked the API for itself.
///
/// The rows differ along what the rule generalises over: the two kinds of requester — this
/// service's own API, and another service asking through the managed entry point — and, for
/// the managed one, the principal the asking service asks as (a certificate manager and the
/// SCEP connector ask as different principals).
#[tokio::test]
async fn a_report_row_names_the_service_that_asked_the_ca_for_the_certificate() {
    let emulator = Emulator::new();
    let case = "a CA asked for certificates by the API and by other services";
    assert_eq!(
        emulator.create_bucket(BUCKET).await,
        200,
        "the bucket the report is deposited in is created through S3"
    );

    let (arn, _) = active_ca(&emulator, case, "report-requesters", None).await;

    // One certificate asked for through this service's own API.
    emulator
        .ok(
            case,
            "IssueCertificate",
            &json!({
                "CertificateAuthorityArn": arn,
                "Csr": blob(&csr_pem("api-asked-leaf")),
                "SigningAlgorithm": "SHA256WITHRSA",
                "Validity": {"Type": "DAYS", "Value": 30},
            }),
        )
        .await;

    // And one per service that asks the CA through the managed entry point those services
    // call, which is how a certificate manager and the SCEP connector have a private CA sign.
    let principals = ["acm.amazonaws.com", "pca-connector-scep.amazonaws.com"];
    for principal in principals {
        let request = csr_pem(principal);
        let issued = issue_through_certificate_authority(
            emulator.engine(),
            &arn,
            &ManagedIssuanceRequest {
                certification_request_pem: &request,
                validity: MANAGED_VALIDITY,
                requested_by_service_principal: principal,
            },
            std::time::SystemTime::now(),
        );
        assert!(
            issued.is_ok(),
            "case {case:?}: expected the CA to issue for {principal:?}, got {issued:?}"
        );
    }

    let answered = emulator
        .ok(
            case,
            "CreateCertificateAuthorityAuditReport",
            &json!({
                "CertificateAuthorityArn": arn,
                "S3BucketName": BUCKET,
                "AuditReportResponseFormat": "JSON",
            }),
        )
        .await;
    let key = string(&answered, "S3Key", case);
    let (status, body) = emulator
        .s3("GET", &format!("{BUCKET}/{key}"), &[], Vec::new())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the report to be deposited at {key:?}, got {status}"
    );
    let report: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|error| panic!("case {case:?}: the report is JSON: {error}"));
    let rows = report
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a JSON report is an array: {report:?}"));

    // The CA's own certificate is the first use of its key, and it was asked for by nobody,
    // so the rows naming a principal are exactly the two managed issuances.
    let named: Vec<String> = rows
        .iter()
        .filter_map(|row| row.get(REQUESTED_BY))
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let mut sorted = named.clone();
    sorted.sort();
    let mut expected: Vec<String> = principals.iter().map(|p| (*p).to_string()).collect();
    expected.sort();
    assert_eq!(
        sorted, expected,
        "case {case:?}: expected the managed issuances to name their askers, got {named:?} out \
         of {rows:?}"
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.get(REQUESTED_BY).is_none())
            .count(),
        rows.len() - expected.len(),
        "case {case:?}: a certificate the API was asked for names no service, got {rows:?}"
    );
}
