// SPDX-License-Identifier: CC0-1.0

//! What a private CA answers two reads of what it holds while it is out of service: the grant
//! set it was deleted with, and the certification request it published.
//!
//! Two rules, each tabled below.
//!
//! 1. A soft-deleted CA is waiting to be restored or permanently deleted, and the grants it
//!    carried are part of what the restoration window holds for
//!    `RestoreCertificateAuthority` — so the grant set is not reached THROUGH that CA at all:
//!    the listing of it is refused with the restore sentence exactly as a write to it is, and
//!    the restore hands the set back unchanged.
//!
//! 2. The certification request a CA publishes is a product of its own key pair, derived once
//!    when creation settles and stable from then on — so every status in which the CA reaches
//!    what it holds answers it, byte for byte: the status it waits for its certificate in and
//!    every status it holds one in, a delete/restore round trip included. The two statuses
//!    that answer no request are the two in which the CA reaches nothing it holds: creation
//!    not yet settled (which has published none) and a deletion waiting to be restored.
//!
//! The harness (the engine, the router, the awsJson1_1 call) is
//! [`crate::private_ca_lifecycle::Emulator`].

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    CREATE_IN_PROGRESS_MESSAGE, DELETED_INVALID_STATE_MESSAGE, STATUS_ACTIVE, STATUS_CREATING,
    STATUS_DELETED, STATUS_DISABLED, STATUS_EXPIRED, STATUS_PENDING_CERTIFICATE,
};

use crate::delete_certificate_authority::force_status;
use crate::private_ca_lifecycle::{
    blob, own_ca_certificate, root_ca_request, string, wait_for_the_clock, Emulator, ACCOUNT,
};
use crate::resource_policy::error_message;

/// "At this time, the only valid principal is acm.amazonaws.com"
/// (`CreatePermissionRequest$Principal`).
const PRINCIPAL: &str = "acm.amazonaws.com";

/// Every `ActionType` member the model declares
/// (`smithy_query(query="shape",shape="ActionType")`), which is what a grant for the renewals
/// a permission exists for names.
const ACTIONS: [&str; 3] = ["IssueCertificate", "GetCertificate", "ListPermissions"];

/// A CA created over the wire and settled into `PENDING_CERTIFICATE`.
async fn settled_ca(emulator: &Emulator, case: &str, label: &str) -> String {
    let created = emulator
        .ok(case, "CreateCertificateAuthority", &root_ca_request(label))
        .await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    wait_for_the_clock();
    arn
}

/// The certification request the CA `arn` publishes, or the refusal it answers instead.
async fn read_csr(emulator: &Emulator, arn: &str) -> (u16, Value) {
    emulator
        .call(
            "GetCertificateAuthorityCsr",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await
}

/// Both operations of a private CA's grant set are refused with the restore sentence while
/// the CA is soft-deleted, and the grant the CA was deleted with is handed back unchanged by
/// the restore.
///
/// The rows are the read and the write of the set, so the rule is asserted over the whole
/// pair rather than over the write alone: the set is not reached through a deleted CA at all.
#[tokio::test]
async fn a_deleted_cas_grant_set_is_neither_listed_nor_revoked_until_it_is_restored() {
    let emulator = Emulator::new();
    let case = "a CA deleted with a grant in force";

    let arn = settled_ca(&emulator, case, "gated-grants").await;
    emulator
        .ok(
            case,
            "CreatePermission",
            &json!({
                "CertificateAuthorityArn": arn,
                "Principal": PRINCIPAL,
                "Actions": ACTIONS,
            }),
        )
        .await;
    let granted = emulator
        .ok(case, "ListPermissions", &json!({"CertificateAuthorityArn": arn}))
        .await;
    emulator
        .ok(
            case,
            "DeleteCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn, "PermanentDeletionTimeInDays": 7}),
        )
        .await;
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    assert_eq!(
        string(&described["CertificateAuthority"], "Status", case),
        STATUS_DELETED,
        "case {case:?}: the rows need a soft-deleted CA, got {described:?}"
    );

    // (the case, the operation, its body)
    let rows: [(&str, &str, Value); 2] = [
        (
            "the grant set listed",
            "ListPermissions",
            json!({"CertificateAuthorityArn": arn}),
        ),
        (
            "the grant in force revoked",
            "DeletePermission",
            json!({"CertificateAuthorityArn": arn, "Principal": PRINCIPAL}),
        ),
    ];
    for (row, operation, body) in &rows {
        let answered = emulator
            .refused(row, operation, body, "InvalidStateException")
            .await;
        let message = error_message(&answered, row);
        assert_eq!(
            message, DELETED_INVALID_STATE_MESSAGE,
            "case {row:?}: expected {DELETED_INVALID_STATE_MESSAGE:?}, got {message:?}"
        );
        assert!(
            !message.contains(arn.as_str()) && !message.contains(PRINCIPAL),
            "case {row:?}: the sentence is fixed text, got {message:?}"
        );
    }

    // The restore hands the set back exactly as it was: the grant was retained through the
    // window, which is what the refusals above were protecting.
    emulator
        .ok(
            case,
            "RestoreCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let restored = emulator
        .ok(case, "ListPermissions", &json!({"CertificateAuthorityArn": arn}))
        .await;
    assert_eq!(
        restored["Permissions"], granted["Permissions"],
        "case {case:?}: expected the restored CA to hold the grant it was deleted with, got \
         {restored:?}"
    );
    assert_eq!(
        restored["Permissions"][0]["SourceAccount"],
        json!(ACCOUNT),
        "case {case:?}: the grant is the one this account assigned, got {restored:?}"
    );
}

/// The certification request a CA published reads back, byte for byte, in every status in
/// which the CA reaches what it holds — and is refused in the two in which it reaches none of
/// it, each with its own answer.
///
/// The rows span the statuses a CA rests in: the one it waits for its certificate in, the one
/// it is in service in, the one an administrator disabled it in, the one its certificate's
/// expiry put it in, the one a deletion withdrew it into and the status a restore puts it back
/// into.
#[tokio::test]
async fn the_published_certification_request_reads_back_in_every_status_that_serves_it() {
    let emulator = Emulator::new();
    let case = "the CA under test";

    let arn = settled_ca(&emulator, case, "gated-csr").await;
    let published = {
        let (status, answered) = read_csr(&emulator, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a settled CA publishes its request, got {status} {answered:?}"
        );
        string(&answered, "Csr", case)
    };

    // A CA still CREATING has published no request at all, which is the one status whose
    // answer is the create's own "still in progress".
    let creating = settled_ca(&emulator, "a CA still being created", "gated-csr-creating").await;
    force_status(&emulator, &creating, STATUS_CREATING, "a CA still being created");
    let answered = emulator
        .refused(
            "a CA still being created",
            "GetCertificateAuthorityCsr",
            &json!({"CertificateAuthorityArn": creating}),
            "RequestInProgressException",
        )
        .await;
    let message = error_message(&answered, "a CA still being created");
    assert_eq!(
        message, CREATE_IN_PROGRESS_MESSAGE,
        "case \"a CA still being created\": expected {CREATE_IN_PROGRESS_MESSAGE:?}, got \
         {message:?}"
    );

    // Now the one CA under test, walked through the statuses it rests in. PENDING_CERTIFICATE
    // is where the clock left it; ACTIVE is where its own certificate puts it; DISABLED is the
    // operation that performs that transition; EXPIRED is the clock's and is reached through
    // the store the handlers read, since the certificate this CA holds outlasts the suite.
    for status in [
        STATUS_PENDING_CERTIFICATE,
        STATUS_ACTIVE,
        STATUS_DISABLED,
        STATUS_EXPIRED,
    ] {
        let case = format!("a CA in {status}");
        let case = case.as_str();
        match status {
            STATUS_PENDING_CERTIFICATE => {}
            STATUS_ACTIVE => {
                let own = own_ca_certificate(&emulator, case, &arn).await;
                emulator
                    .ok(
                        case,
                        "ImportCertificateAuthorityCertificate",
                        &json!({
                            "CertificateAuthorityArn": arn,
                            "Certificate": blob(&own),
                        }),
                    )
                    .await;
            }
            STATUS_DISABLED => {
                emulator
                    .ok(
                        case,
                        "UpdateCertificateAuthority",
                        &json!({"CertificateAuthorityArn": arn, "Status": STATUS_DISABLED}),
                    )
                    .await;
            }
            other => force_status(&emulator, &arn, other, case),
        }
        let described = emulator
            .ok(
                case,
                "DescribeCertificateAuthority",
                &json!({"CertificateAuthorityArn": arn}),
            )
            .await;
        assert_eq!(
            string(&described["CertificateAuthority"], "Status", case),
            status,
            "case {case:?}: the row needs a CA in {status}, got {described:?}"
        );
        let (http, answered) = read_csr(&emulator, &arn).await;
        assert_eq!(
            http, 200,
            "case {case:?}: expected the request to read back, got {http} {answered:?}"
        );
        let read_back = string(&answered, "Csr", case);
        assert_eq!(
            read_back, published,
            "case {case:?}: expected the request the CA published, got {read_back:?}"
        );
    }

    // A deletion withdraws the CA from service, so it reaches nothing it holds — the request
    // included — until a restore puts it back, which is the restore sentence.
    let case = "a CA waiting out its restoration window";
    emulator
        .ok(
            case,
            "DeleteCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn, "PermanentDeletionTimeInDays": 30}),
        )
        .await;
    let answered = emulator
        .refused(
            case,
            "GetCertificateAuthorityCsr",
            &json!({"CertificateAuthorityArn": arn}),
            "InvalidStateException",
        )
        .await;
    let message = error_message(&answered, case);
    assert_eq!(
        message, DELETED_INVALID_STATE_MESSAGE,
        "case {case:?}: expected {DELETED_INVALID_STATE_MESSAGE:?}, got {message:?}"
    );
    assert!(
        !message.contains(arn.as_str()),
        "case {case:?}: the sentence names no ARN of its own, got {message:?}"
    );

    // And the restore hands the very same request back, unchanged by the round trip.
    let case = "a restored CA";
    emulator
        .ok(
            case,
            "RestoreCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let (http, answered) = read_csr(&emulator, &arn).await;
    assert_eq!(
        http, 200,
        "case {case:?}: expected the request to read back, got {http} {answered:?}"
    );
    let read_back = string(&answered, "Csr", case);
    assert_eq!(
        read_back, published,
        "case {case:?}: a delete and restore leaves the published request unchanged, got \
         {read_back:?}"
    );
}
