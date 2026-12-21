// SPDX-License-Identifier: CC0-1.0

//! Which status a private CA takes a CA certificate in, and what it requires of the request
//! besides the certificate itself.
//!
//! Three rules, each tabled below.
//!
//! 1. A private CA signs with the key pair IT holds, so it takes any certificate issued for
//!    the certification request it publishes — the one it waits for while it has none, and
//!    again one reissued for that same request once it already holds one. The reimport is how
//!    a CA certificate is renewed in place: the CA keeps its ARN and its type, serves the
//!    certificate just installed together with the validity window that certificate carries,
//!    and goes on issuing under it. The statuses that cannot take one are the ones in which
//!    the CA has no key pair in service: creation not yet settled (answered "still in
//!    progress"), a deletion waiting to be restored (the restore sentence) and a creation that
//!    failed (the import's own state sentence). The certificate a ROOT CA signs for itself is
//!    part of that path: it stands at the top of its hierarchy, so it has no parent to set it
//!    a limit ("the limit set on its parents in the CA hierarchy",
//!    `IssueCertificateRequest$Validity`) and may reach past the certificate the CA currently
//!    holds, which is what lets a root CA be renewed in place at all.
//!
//! 2. WHO signed the certificate has to be the authority the CA's `CertificateAuthorityType`
//!    names, and a certificate of the other self-signedness is INELIGIBLE for this kind of CA
//!    whatever else it carries — so it is the modelled invalid request, judged before the
//!    certificate's own fields are matched against the CA's request at all. The sentence's
//!    only variable part is the CA's type word.
//!
//! 3. A CA whose certificate is issued by an authority above it is handed the path up to that
//!    authority with it: "This parameter must be supplied when you import a subordinate CA.
//!    When you import a root CA, there is no chain."
//!    (`ImportCertificateAuthorityCertificateRequest$CertificateChain`.) An import that
//!    presents none for such a CA is refused as the invalid request it is, and the CA keeps
//!    waiting for its certificate.
//!
//! The harness (the engine, the router, the awsJson1_1 call) is
//! [`crate::private_ca_lifecycle::Emulator`]; the authorities that sign a subordinate CA's
//! certificate are [`crate::ca_certificate_chain_import::Authority`].

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    CREATE_IN_PROGRESS_MESSAGE, DELETED_INVALID_STATE_MESSAGE, EMPTY_CERTIFICATE_CHAIN_MESSAGE,
    IMPORT_INVALID_STATE_MESSAGE, STATUS_ACTIVE, STATUS_CREATING, STATUS_DELETED,
    STATUS_DISABLED, STATUS_EXPIRED, STATUS_FAILED, STATUS_PENDING_CERTIFICATE,
};

use crate::ca_certificate_chain_import::Authority;
use crate::delete_certificate_authority::force_status;
use crate::private_ca_lifecycle::{
    blob, ca_certificate_for, certificate_der, certificate_of, certificate_over,
    certificate_over_valid_until, csr_pem, poll_until, request_of, root_ca_request, string,
    subordinate_ca_request, wait_for_the_clock, Emulator,
};
use crate::resource_policy::error_message;

/// What Amazon Web Services Private CA answers when the presented certificate is for the CA's
/// own subject and over another key, spelled out here rather than read off the service's own
/// constant so a re-authored sentence fails this suite.
const PUBLIC_KEY_MISMATCH_MESSAGE: &str =
    "The certificate subject public key info field contains a different public key or key \
     algorithm than the CA certificate signing request.";

/// What it answers a certificate whose self-signedness is not the one the CA's type requires:
/// one sentence per type word.
const ROOT_NOT_SELF_SIGNED_MESSAGE: &str =
    "The CA certificate is not self-signed and hence can not be imported for a CA with type \
     Root.";
const SUBORDINATE_SELF_SIGNED_MESSAGE: &str =
    "The CA certificate is self-signed and hence can not be imported for a CA with type \
     Subordinate.";

/// How long the certificate a CA is first activated with is valid for, and how long the one
/// the reimport installs is: the second outlasts the first, so the window the CA reports and
/// the certificates it will issue move with the certificate it holds.
const FIRST_WINDOW: Duration = Duration::from_secs(365 * 24 * 60 * 60);
const RENEWED_WINDOW: Duration = Duration::from_secs(5 * 365 * 24 * 60 * 60);

/// The window the leaf of the renewal case asks for: past the certificate the CA is first
/// activated with, and inside the one the renewal installs.
const LEAF_WINDOW: Duration = Duration::from_secs(2 * 365 * 24 * 60 * 60);

/// The template that produces a ROOT CA's own certificate, which is what the documented
/// root-CA procedure signs the CA's own certification request under.
const ROOT_CA_TEMPLATE: &str = "arn:aws:acm-pca:::template/RootCACertificate/V1";

/// What Amazon Web Services Private CA answers an issuance that would outlive the issuing CA's
/// own certificate.
const VALIDITY_EXCEEDS_CA_MESSAGE: &str =
    "The certificate validity specified exceeds the certificate authority validity.";

/// An `ImportCertificateAuthorityCertificate` body, with a chain when one is presented.
fn import(arn: &str, certificate: &str, chain: Option<&str>) -> Value {
    let mut body = json!({"CertificateAuthorityArn": arn, "Certificate": blob(certificate)});
    if let Some(chain) = chain {
        body["CertificateChain"] = blob(chain);
    }
    body
}

/// The `CertificateAuthority` structure a describe reports.
async fn describe(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    described
        .get("CertificateAuthority")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no CertificateAuthority in {described:?}"))
}

/// A timestamp member as the whole seconds since the Unix epoch it carries.
fn instant(authority: &Value, member: &str, case: &str) -> u64 {
    authority
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: no {member:?} in {authority:?}")) as u64
}

/// The end of a certificate's validity window, in whole seconds since the Unix epoch — the
/// instant a reader of that certificate, and of the CA that holds it, sees.
fn not_after_of(certificate: &str, case: &str) -> u64 {
    certificate_of(certificate, case)
        .tbs_certificate
        .validity
        .not_after
        .to_unix_duration()
        .as_secs()
}

/// The certification request a CA published.
async fn published_csr(emulator: &Emulator, case: &str, arn: &str) -> String {
    let reported = emulator
        .ok(
            case,
            "GetCertificateAuthorityCsr",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    string(&reported, "Csr", case)
}

/// A self-signed CA certificate for the request `csr` published, valid for `lifetime` from
/// now: the certificate a ROOT CA is activated with, over the subject and public key that
/// request carries.
fn own_certificate_valid_for(csr: &str, lifetime: Duration) -> String {
    let request = request_of(csr, "a CA certification request");
    certificate_over_valid_until(
        &request.info.subject,
        &request.info.public_key,
        &request.algorithm,
        SystemTime::now() + lifetime,
    )
}

/// A ROOT CA activated with a certificate valid for `FIRST_WINDOW`, and that certificate.
async fn active_root(emulator: &Emulator, case: &str, label: &str) -> (String, String) {
    let created = emulator
        .ok(case, "CreateCertificateAuthority", &root_ca_request(label))
        .await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    wait_for_the_clock();
    let csr = published_csr(emulator, case, &arn).await;
    let certificate = own_certificate_valid_for(&csr, FIRST_WINDOW);
    emulator
        .ok(
            case,
            "ImportCertificateAuthorityCertificate",
            &import(&arn, &certificate, None),
        )
        .await;
    (arn, certificate)
}

/// The statuses a CA takes a reissued certificate in, and what it reports once it has taken
/// one: a CA in service with a certificate stays in the status it is in service in, and one
/// whose certificate had run out is in service again with the one it has just taken.
///
/// The rows span every status in which a CA holds a certificate of its own — the status the
/// import leaves it in, the status an administrator disabled it in, and the status its
/// certificate's own expiry put it in.
#[tokio::test]
async fn a_ca_that_holds_a_certificate_takes_one_reissued_for_its_own_request() {
    let emulator = Emulator::new();

    // (the case, the status the CA is in when the reimport arrives, the status it reports
    // after it)
    let rows: [(&str, &str, &str); 3] = [
        ("a CA active with its certificate", STATUS_ACTIVE, STATUS_ACTIVE),
        (
            "a CA disabled with its certificate",
            STATUS_DISABLED,
            STATUS_DISABLED,
        ),
        (
            "a CA whose certificate has run out",
            STATUS_EXPIRED,
            STATUS_ACTIVE,
        ),
    ];

    for (index, (case, status, after)) in rows.iter().enumerate() {
        let (arn, first) = active_root(&emulator, case, &format!("reimport-{index}")).await;
        // The CA reaches the status the row reimports in: a disable is the operation that
        // performs that transition, while an expiry is the clock's and is reached through the
        // store the handlers read, since the certificate this row holds outlasts the suite.
        match *status {
            STATUS_ACTIVE => {}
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
        let before = describe(&emulator, case, &arn).await;
        assert_eq!(
            string(&before, "Status", case),
            *status,
            "case {case:?}: the row needs a CA in {status}, got {before:?}"
        );
        assert_eq!(
            instant(&before, "NotAfter", case),
            not_after_of(&first, case),
            "case {case:?}: the CA's window must be the one its certificate carries"
        );

        // The reimport: a certificate reissued for the request the CA still publishes, over
        // the same subject and key and valid for longer.
        let csr = published_csr(&emulator, case, &arn).await;
        let reissued = own_certificate_valid_for(&csr, RENEWED_WINDOW);
        assert_ne!(
            certificate_der(&reissued, case),
            certificate_der(&first, case),
            "case {case:?}: the row needs a second, distinct certificate of the same request"
        );
        let answered = emulator
            .ok(
                case,
                "ImportCertificateAuthorityCertificate",
                &import(&arn, &reissued, None),
            )
            .await;
        assert_eq!(
            answered,
            Value::Object(serde_json::Map::new()),
            "case {case:?}: a reimport answers an empty body, got {answered:?}"
        );

        // The CA is the same authority, now holding the certificate just installed: its ARN
        // and type are untouched, its status is the one its service state says, and its
        // window is the reissued certificate's.
        let described = describe(&emulator, case, &arn).await;
        assert_eq!(
            string(&described, "Arn", case),
            arn,
            "case {case:?}: a reimport mints no new authority, got {described:?}"
        );
        assert_eq!(
            string(&described, "Type", case),
            string(&before, "Type", case),
            "case {case:?}: a reimport leaves the CA's type as it was, got {described:?}"
        );
        assert_eq!(
            string(&described, "Status", case),
            *after,
            "case {case:?}: expected {after} after the reimport, got {described:?}"
        );
        assert_eq!(
            instant(&described, "NotAfter", case),
            not_after_of(&reissued, case),
            "case {case:?}: the CA must report the window of the certificate it now holds"
        );

        // And it serves that certificate.
        let served = emulator
            .ok(
                case,
                "GetCertificateAuthorityCertificate",
                &json!({"CertificateAuthorityArn": arn}),
            )
            .await;
        assert_eq!(
            certificate_der(&string(&served, "Certificate", case), case),
            certificate_der(&reissued, case),
            "case {case:?}: the CA must serve the reimported certificate"
        );

        // A CA back in service issues under the window it has just taken: a leaf that reaches
        // past the certificate the CA used to hold is inside the one it holds now.
        if *after == STATUS_ACTIVE {
            let beyond = SystemTime::now() + FIRST_WINDOW + Duration::from_secs(30 * 24 * 60 * 60);
            let issued = emulator
                .ok(
                    case,
                    "IssueCertificate",
                    &json!({
                        "CertificateAuthorityArn": arn,
                        "Csr": blob(&csr_pem("a-leaf-after-the-renewal")),
                        "SigningAlgorithm": "SHA256WITHRSA",
                        "Validity": {
                            "Type": "ABSOLUTE",
                            "Value": beyond
                                .duration_since(UNIX_EPOCH)
                                .expect("the clock is after the Unix epoch")
                                .as_secs(),
                        },
                    }),
                )
                .await;
            assert!(
                string(&issued, "CertificateArn", case)
                    .starts_with(&format!("{arn}/certificate/")),
                "case {case:?}: the renewed CA must issue under its new window, got {issued:?}"
            );
        }
    }
}

/// A reimport that is not over the key pair the CA holds is refused as the mismatch it is,
/// and the CA keeps the certificate, the status and the window it had.
#[tokio::test]
async fn a_reimport_over_another_key_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let case = "a foreign key presented to an active CA";

    let (arn, held) = active_root(&emulator, case, "reimport-foreign").await;
    // The foreign key is another CA's published key, so it is a key of this service's own
    // making and only the CA that published it holds its private half.
    let other = emulator
        .ok(case, "CreateCertificateAuthority", &root_ca_request("reimport-other"))
        .await;
    let other = string(&other, "CertificateAuthorityArn", case);
    wait_for_the_clock();
    let own = request_of(&published_csr(&emulator, case, &arn).await, case);
    let foreign = request_of(&published_csr(&emulator, case, &other).await, case);
    // Only the key diverges: the subject is the one the CA's own request carries, and the
    // certificate is self-signed, as a root CA's certificate must be.
    let presented = certificate_over(&own.info.subject, &foreign.info.public_key, &own.algorithm);

    let before = describe(&emulator, case, &arn).await;
    let answered = emulator
        .refused(
            case,
            "ImportCertificateAuthorityCertificate",
            &import(&arn, &presented, None),
            "CertificateMismatchException",
        )
        .await;
    let message = error_message(&answered, case);
    assert_eq!(
        message, PUBLIC_KEY_MISMATCH_MESSAGE,
        "case {case:?}: expected the subject-public-key-info sentence, got {message:?}"
    );

    let after = describe(&emulator, case, &arn).await;
    assert_eq!(
        after, before,
        "case {case:?}: a refused reimport must leave the CA as it was, got {after:?}"
    );
    let served = emulator
        .ok(
            case,
            "GetCertificateAuthorityCertificate",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    assert_eq!(
        certificate_der(&string(&served, "Certificate", case), case),
        certificate_der(&held, case),
        "case {case:?}: the CA must still serve the certificate it held"
    );
}

/// The statuses in which a CA takes NO certificate at all, each with the refusal it carries.
#[tokio::test]
async fn a_ca_outside_the_statuses_that_take_a_certificate_is_refused_about_its_state() {
    let emulator = Emulator::new();

    // (the case, the status the CA is forced into, the error code, the sentence)
    let rows: [(&str, &str, &str, &str); 3] = [
        (
            "a CA whose creation has not settled",
            STATUS_CREATING,
            "RequestInProgressException",
            CREATE_IN_PROGRESS_MESSAGE,
        ),
        (
            "a CA waiting out its restoration window",
            STATUS_DELETED,
            "InvalidStateException",
            DELETED_INVALID_STATE_MESSAGE,
        ),
        (
            "a CA whose creation failed",
            STATUS_FAILED,
            "InvalidStateException",
            IMPORT_INVALID_STATE_MESSAGE,
        ),
    ];

    // Every CA is created first and settled by ONE wait for the clock, then forced into the
    // status its row is about: no implemented operation reaches these three.
    let mut authorities: Vec<String> = Vec::with_capacity(rows.len());
    for (index, (case, _, _, _)) in rows.iter().enumerate() {
        let created = emulator
            .ok(
                case,
                "CreateCertificateAuthority",
                &root_ca_request(&format!("unimportable-{index}")),
            )
            .await;
        authorities.push(string(&created, "CertificateAuthorityArn", case));
    }
    wait_for_the_clock();

    for ((case, status, code, sentence), arn) in rows.iter().zip(&authorities) {
        // The certificate is read before the status is forced, since a CREATING CA publishes
        // no certification request.
        let certificate = ca_certificate_for(&published_csr(&emulator, case, arn).await);
        force_status(&emulator, arn, status, case);
        let answered = emulator
            .refused(
                case,
                "ImportCertificateAuthorityCertificate",
                &import(arn, &certificate, None),
                code,
            )
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            message, *sentence,
            "case {case:?}: expected {sentence:?}, got {message:?}"
        );
        assert!(
            !message.contains(arn.as_str()),
            "case {case:?}: the sentence names no ARN of its own, got {message:?}"
        );
    }
}

/// A certificate whose self-signedness is not the one the CA's type requires is refused as
/// the invalid request it is, BEFORE the certificate's own fields are matched against the
/// CA's certification request: the certificate is ineligible for this kind of CA whatever
/// subject and key it is over.
///
/// The rows cross the two types with a certificate of the wrong self-signedness that ALSO
/// diverges from the CA's own request — it is the certificate of ANOTHER CA's request — which
/// is what says which of the two refusals is answered first.
#[tokio::test]
async fn the_self_signedness_a_ca_type_requires_is_judged_before_the_key_match() {
    let emulator = Emulator::new();

    let signer = Authority::new("eligibility-signer");

    // (the case, the create request, whether the certificate presented is self-signed,
    // whether it is the certificate of the CA's OWN request, the sentence the refusal carries)
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&'static str, fn(&str) -> Value, bool, bool, &'static str)> = vec![
        (
            "a root CA presented a certificate another authority issued",
            root_ca_request,
            false,
            true,
            ROOT_NOT_SELF_SIGNED_MESSAGE,
        ),
        (
            "a root CA presented another CA's foreign-signed certificate",
            root_ca_request,
            false,
            false,
            ROOT_NOT_SELF_SIGNED_MESSAGE,
        ),
        (
            "a subordinate CA presented a self-signed certificate",
            subordinate_ca_request,
            true,
            true,
            SUBORDINATE_SELF_SIGNED_MESSAGE,
        ),
        (
            "a subordinate CA presented another CA's self-signed certificate",
            subordinate_ca_request,
            true,
            false,
            SUBORDINATE_SELF_SIGNED_MESSAGE,
        ),
    ];

    let mut authorities: Vec<String> = Vec::with_capacity(rows.len());
    for (index, (case, request, _, _, _)) in rows.iter().enumerate() {
        let created = emulator
            .ok(
                case,
                "CreateCertificateAuthority",
                &request(&format!("eligibility-{index}")),
            )
            .await;
        authorities.push(string(&created, "CertificateAuthorityArn", case));
    }
    // One more CA, whose published request is the one the rows that present another CA's
    // certificate are built from: such a certificate carries that CA's subject and key, so it
    // diverges from the request of the CA it is presented to in both.
    let another = "another CA's request";
    let foreign = emulator
        .ok(
            another,
            "CreateCertificateAuthority",
            &root_ca_request("eligibility-foreign"),
        )
        .await;
    let foreign = string(&foreign, "CertificateAuthorityArn", another);
    wait_for_the_clock();
    let foreign_csr = published_csr(&emulator, another, &foreign).await;

    for ((case, _, self_signed, own_request, sentence), arn) in rows.iter().zip(&authorities) {
        let csr = published_csr(&emulator, case, arn).await;
        let presented_for = if *own_request { &csr } else { &foreign_csr };
        let certificate = if *self_signed {
            ca_certificate_for(presented_for)
        } else {
            signer.certificate_for(presented_for)
        };
        let answered = emulator
            .refused(
                case,
                "ImportCertificateAuthorityCertificate",
                &import(arn, &certificate, Some(&signer.chain())),
                "InvalidRequestException",
            )
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            message, *sentence,
            "case {case:?}: expected the sentence of the type's requirement, got {message:?}"
        );

        // Nothing was installed: the CA still waits for its certificate.
        let described = describe(&emulator, case, arn).await;
        assert_eq!(
            string(&described, "Status", case),
            STATUS_PENDING_CERTIFICATE,
            "case {case:?}: a refused import must leave the CA waiting, got {described:?}"
        );
    }
}

/// A CA whose certificate is issued by an authority above it is given the path up to that
/// authority with it, so an import presenting no chain for such a CA is refused and the CA
/// keeps waiting — while the same import with the parent's certificate as the chain activates
/// it. A ROOT CA, which has no chain at all, takes the same import with no chain.
///
/// The rows span how a request can present no chain (the member omitted, and the empty blob
/// the member's own length bound admits) crossed with the two types.
#[tokio::test]
async fn a_subordinate_ca_takes_no_certificate_without_the_chain_above_it() {
    let emulator = Emulator::new();

    let signer = Authority::new("chainless-signer");

    // (the case, the create request, the chain presented, the refusal — none for a row that
    // is taken)
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&'static str, fn(&str) -> Value, Option<String>, bool)> = vec![
        (
            "a subordinate CA with no chain member at all",
            subordinate_ca_request,
            None,
            true,
        ),
        (
            "a subordinate CA with an empty chain",
            subordinate_ca_request,
            Some(String::new()),
            true,
        ),
        (
            "a root CA with no chain member at all",
            root_ca_request,
            None,
            false,
        ),
        (
            "a root CA with an empty chain",
            root_ca_request,
            Some(String::new()),
            false,
        ),
    ];

    let mut authorities: Vec<String> = Vec::with_capacity(rows.len());
    for (index, (case, request, _, _)) in rows.iter().enumerate() {
        let created = emulator
            .ok(
                case,
                "CreateCertificateAuthority",
                &request(&format!("chainless-{index}")),
            )
            .await;
        authorities.push(string(&created, "CertificateAuthorityArn", case));
    }
    wait_for_the_clock();

    for ((case, _, chain, refused), arn) in rows.iter().zip(&authorities) {
        let csr = published_csr(&emulator, case, arn).await;
        // The certificate each kind of CA takes: a root's is the one it signed for itself, a
        // subordinate's the one the authority above it issued.
        let certificate = if *refused {
            signer.certificate_for(&csr)
        } else {
            ca_certificate_for(&csr)
        };
        if !*refused {
            emulator
                .ok(
                    case,
                    "ImportCertificateAuthorityCertificate",
                    &import(arn, &certificate, chain.as_deref()),
                )
                .await;
            let described = describe(&emulator, case, arn).await;
            assert_eq!(
                string(&described, "Status", case),
                STATUS_ACTIVE,
                "case {case:?}: a root CA takes its certificate with no chain, got {described:?}"
            );
            continue;
        }

        let answered = emulator
            .refused(
                case,
                "ImportCertificateAuthorityCertificate",
                &import(arn, &certificate, chain.as_deref()),
                "ValidationException",
            )
            .await;
        let message = error_message(&answered, case);
        assert_eq!(
            message, EMPTY_CERTIFICATE_CHAIN_MESSAGE,
            "case {case:?}: expected {EMPTY_CERTIFICATE_CHAIN_MESSAGE:?}, got {message:?}"
        );

        // The CA took nothing: it still waits for its certificate and serves none.
        let described = describe(&emulator, case, arn).await;
        assert_eq!(
            string(&described, "Status", case),
            STATUS_PENDING_CERTIFICATE,
            "case {case:?}: a refused import must leave the CA waiting, got {described:?}"
        );
        emulator
            .refused(
                case,
                "GetCertificateAuthorityCertificate",
                &json!({"CertificateAuthorityArn": arn}),
                "InvalidStateException",
            )
            .await;

        // And the SAME certificate, presented with the path above it, activates the CA:
        // which is what says the refusal was about the chain.
        emulator
            .ok(
                case,
                "ImportCertificateAuthorityCertificate",
                &import(arn, &certificate, Some(&signer.chain())),
            )
            .await;
        let described = describe(&emulator, case, arn).await;
        assert_eq!(
            string(&described, "Status", case),
            STATUS_ACTIVE,
            "case {case:?}: the certificate with its chain must activate the CA, got \
             {described:?}"
        );
    }
}

/// The documented root-CA renewal, driven end to end through the API: a root CA signs the
/// next certificate for ITS OWN certification request, under the root CA certificate
/// template, and takes it in place of the one it holds.
///
/// The certificate a root CA signs for itself stands at the top of its hierarchy, so it has
/// no parent to set it a limit and may reach PAST the certificate the CA currently holds —
/// which is what makes a renewal possible at all. The limit still bounds every certificate
/// the CA issues to a SUBJECT, which the leaf rows either side of the renewal show: the same
/// leaf window is refused while the CA holds the short certificate and issued once it holds
/// the long one.
#[tokio::test]
async fn a_root_ca_signs_the_next_certificate_of_its_own_request_past_the_one_it_holds() {
    let emulator = Emulator::new();
    let case = "a root CA renewed in place";

    let created = emulator
        .ok(
            case,
            "CreateCertificateAuthority",
            &root_ca_request("renewed-root"),
        )
        .await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    wait_for_the_clock();
    let csr = published_csr(&emulator, case, &arn).await;

    // The certificate the CA is activated with, and the one it is renewed with: the second
    // reaches past the first, which is what a renewal is for.
    let first = own_root_certificate(&emulator, case, &arn, &csr, FIRST_WINDOW).await;
    emulator
        .ok(
            case,
            "ImportCertificateAuthorityCertificate",
            &import(&arn, &first, None),
        )
        .await;

    // A leaf that reaches past the certificate the CA holds is refused: the limit the CA's
    // own certificate sets bounds what it issues to a subject.
    let leaf = json!({
        "CertificateAuthorityArn": arn,
        "Csr": blob(&csr_pem("a-leaf-past-the-first-window")),
        "SigningAlgorithm": "SHA256WITHRSA",
        "Validity": {"Type": "ABSOLUTE", "Value": absolute_seconds_in(LEAF_WINDOW)},
    });
    let refused = emulator
        .refused(case, "IssueCertificate", &leaf, "ValidationException")
        .await;
    let message = error_message(&refused, case);
    assert_eq!(
        message, VALIDITY_EXCEEDS_CA_MESSAGE,
        "case {case:?}: expected the CA-validity sentence, got {message:?}"
    );

    // The CA's OWN next certificate is not bounded that way, so the renewal is issued.
    let renewed = own_root_certificate(&emulator, case, &arn, &csr, RENEWED_WINDOW).await;
    assert!(
        not_after_of(&renewed, case) > not_after_of(&first, case),
        "case {case:?}: the renewal must reach past the certificate the CA holds"
    );
    emulator
        .ok(
            case,
            "ImportCertificateAuthorityCertificate",
            &import(&arn, &renewed, None),
        )
        .await;
    let described = describe(&emulator, case, &arn).await;
    assert_eq!(
        string(&described, "Status", case),
        STATUS_ACTIVE,
        "case {case:?}: the renewal leaves the CA active, got {described:?}"
    );
    assert_eq!(
        instant(&described, "NotAfter", case),
        not_after_of(&renewed, case),
        "case {case:?}: the renewed CA reports the window of the certificate it now holds"
    );

    // And the very same leaf is issued now: the window the renewal installed is the one in
    // force.
    let issued = emulator.ok(case, "IssueCertificate", &leaf).await;
    assert!(
        string(&issued, "CertificateArn", case).starts_with(&format!("{arn}/certificate/")),
        "case {case:?}: the renewed CA must issue inside its new window, got {issued:?}"
    );
}

/// The certificate the CA at `arn` signs for its OWN certification request, valid for
/// `lifetime` from now: the documented root-CA path — issue under the root CA certificate
/// template, then read the certificate back once the issuance has completed.
async fn own_root_certificate(
    emulator: &Emulator,
    case: &str,
    arn: &str,
    csr: &str,
    lifetime: Duration,
) -> String {
    let issued = emulator
        .ok(
            case,
            "IssueCertificate",
            &json!({
                "CertificateAuthorityArn": arn,
                "Csr": blob(csr),
                "SigningAlgorithm": "SHA256WITHRSA",
                "TemplateArn": ROOT_CA_TEMPLATE,
                "Validity": {"Type": "ABSOLUTE", "Value": absolute_seconds_in(lifetime)},
            }),
        )
        .await;
    let certificate_arn = string(&issued, "CertificateArn", case);
    // An issuance completes on the clock, so the suite looks again until the certificate is
    // served rather than waiting a span of its own.
    let served = poll_until(
        emulator,
        case,
        "GetCertificate",
        &json!({"CertificateAuthorityArn": arn, "CertificateArn": certificate_arn}),
        |http, _| http == 200,
    )
    .await;
    string(&served, "Certificate", case)
}

/// The instant `lifetime` from now, in seconds since the Unix epoch — the `ABSOLUTE` validity
/// value an issuance states its end of window with.
fn absolute_seconds_in(lifetime: Duration) -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the Unix epoch")
        .as_secs()
        + lifetime.as_secs()
}
