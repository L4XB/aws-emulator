// SPDX-License-Identifier: CC0-1.0

//! The status a private CA reports once the certificate it was activated with has run out.
//!
//! The rule under test: `EXPIRED` is a fact about the CA's OWN certificate — "`EXPIRED` -
//! Your private CA certificate has expired." (`DescribeCertificateAuthority` docs) — so from
//! the instant that certificate's validity window ends, a CA that holds it reports `EXPIRED`
//! instead of the status it was in service in, and it reports it with the very
//! `NotBefore`/`NotAfter` window it was activated with. The transition belongs to the clock:
//! it comes due at that instant whether or not anybody calls, so every reader of the store
//! sees it, and nothing a caller asks for triggers it.
//!
//! The rows differ along the status the CA rests in when the instant passes (active with its
//! certificate, or disabled with it), along which side of the instant the read happens (a
//! certificate that has run out against one that outlasts the whole suite), and along which
//! reader is asked (`DescribeCertificateAuthority` and the whole-store read
//! `ListCertificateAuthorities`). The statuses in which a CA has no certificate of its own to
//! run out are covered by the sibling suites that drive them.
//!
//! Two further cases pin what follows from the status: an expired CA carries the status
//! matrix of one — it issues nothing, revokes nothing, cannot be updated and is deletable
//! outright, without first being disabled — and a CA that was deleted before its certificate
//! ran out keeps its restoration window while it is deleted, then reports `EXPIRED` once a
//! restore puts it back into the status it held.
//!
//! Every CA here reaches its status through the API alone: create, read the certification
//! request, sign it under the root CA certificate template for a window of this suite's
//! choosing, import it. The harness (the engine, the router, the awsJson1_1 call) is
//! [`crate::private_ca_lifecycle::Emulator`].

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    STATUS_ACTIVE, STATUS_DELETED, STATUS_DISABLED, STATUS_EXPIRED, STATUS_PENDING_CERTIFICATE,
};

use crate::private_ca_lifecycle::{
    blob, certificate_of, csr_pem, poll_until, root_ca_request, serial_in, string, Emulator,
};
use crate::resource_policy::error_message;

/// The template that produces a ROOT CA's own certificate, which is what the documented
/// activation of a root CA signs with the CA's own certification request.
const ROOT_CA_TEMPLATE: &str = "arn:aws:acm-pca:::template/RootCACertificate/V1";

/// The `SigningAlgorithm` every CA of this suite is created with and signs under.
const SIGNING_ALGORITHM: &str = "SHA256WITHRSA";

/// How long after its activation the certificate a short-lived row's CA holds stops being
/// valid.
///
/// Generous on purpose, and not a budget any case measures: the window only has to outlast
/// the handful of calls that activate the CA — and disable it, for the rows that do — which
/// is work whose duration belongs to the host. What a case waits for afterwards is the
/// CONDITION, the status the CA reports, never a span of time.
const SHORT_LIFETIME: Duration = Duration::from_secs(15);

/// The window of a control row's certificate: a year, so it outlasts the whole suite and the
/// CA stays in the status it was in service in while the short-lived rows run out.
const LONG_LIFETIME: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// What Amazon Web Services Private CA answers an issuance asked of a CA in a state that
/// cannot issue: spelled out here rather than read off the service's own constant, so a
/// re-authored sentence fails this suite.
const ISSUANCE_INVALID_STATE: &str =
    "The certificate authority is not in a valid state for issuing certificates";

/// What it answers an update of a CA outside the two statuses an update runs between.
const UPDATE_INVALID_STATE: &str =
    "The certificate authority must be in the ACTIVE or DISABLED state to be updated";

/// What it answers a request about a certificate of a CA whose status is what stands in the
/// way of the action asked for — a revocation signs and publishes with the CA's own key.
fn not_in_state_to_have_issued(certificate_authority_arn: &str) -> String {
    format!(
        "The certificate authority {certificate_authority_arn} is not in the correct state to \
         have issued certificates."
    )
}

/// The instant `lifetime` from now, in seconds since the Unix epoch — the `ABSOLUTE`
/// validity value an issuance states its end of window with.
fn absolute_instant_in(lifetime: Duration) -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the Unix epoch")
        .as_secs()
        + lifetime.as_secs()
}

/// The `CertificateAuthority` structure `DescribeCertificateAuthority` reports for `arn`.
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

/// The whole-store read's entry for `arn`, so the status a listing reports is read the same
/// way a single describe is.
async fn listed(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let listing = emulator
        .ok(case, "ListCertificateAuthorities", &json!({}))
        .await;
    listing["CertificateAuthorities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no CertificateAuthorities in {listing:?}"))
        .iter()
        .find(|authority| authority["Arn"] == json!(arn))
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the listing does not report {arn}: {listing:?}"))
}

/// A timestamp member as the whole seconds since the Unix epoch it carries.
fn instant(authority: &Value, member: &str, case: &str) -> u64 {
    let seconds = authority
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: no {member:?} in {authority:?}"));
    assert!(
        seconds > 0.0,
        "case {case:?}: expected {member:?} to be an instant, got {seconds}"
    );
    seconds as u64
}

/// Poll `DescribeCertificateAuthority` until the CA reports `status`.
///
/// A status the clock owes comes due at an instant of its own, so a case looks again until
/// the condition holds rather than waiting a span of time.
async fn poll_for_status(emulator: &Emulator, case: &str, arn: &str, status: &str) -> Value {
    let wanted = json!(status);
    let answered = poll_until(
        emulator,
        case,
        "DescribeCertificateAuthority",
        &json!({"CertificateAuthorityArn": arn}),
        |http, answer| http == 200 && answer["CertificateAuthority"]["Status"] == wanted,
    )
    .await;
    answered["CertificateAuthority"].clone()
}

/// Poll `GetCertificate` until the issuance `certificate_arn` names has completed, and answer
/// the PEM it serves.
async fn served_certificate(
    emulator: &Emulator,
    case: &str,
    ca_arn: &str,
    certificate_arn: &str,
) -> String {
    let served = poll_until(
        emulator,
        case,
        "GetCertificate",
        &json!({"CertificateAuthorityArn": ca_arn, "CertificateArn": certificate_arn}),
        |http, _| http == 200,
    )
    .await;
    string(&served, "Certificate", case)
}

/// A ROOT CA driven to ACTIVE the way the documented procedure drives one, holding a
/// certificate whose validity window ends `lifetime` from the issuance.
///
/// Answers the CA's ARN with the end of that window as the CERTIFICATE carries it: a
/// certificate's validity is stated to the second, so that is the instant a reader of the
/// certificate — and of the CA that holds it — sees.
async fn active_root_expiring_in(
    emulator: &Emulator,
    case: &str,
    common_name: &str,
    lifetime: Duration,
) -> (String, u64) {
    let created = emulator
        .ok(
            case,
            "CreateCertificateAuthority",
            &root_ca_request(common_name),
        )
        .await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    // Creation settles on the clock, so the suite looks again until the CA is waiting for the
    // certificate it published a request for.
    poll_for_status(emulator, case, &arn, STATUS_PENDING_CERTIFICATE).await;
    let published = emulator
        .ok(
            case,
            "GetCertificateAuthorityCsr",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let csr = string(&published, "Csr", case);

    let requested_not_after = absolute_instant_in(lifetime);
    let issued = emulator
        .ok(
            case,
            "IssueCertificate",
            &json!({
                "CertificateAuthorityArn": arn,
                "Csr": blob(&csr),
                "SigningAlgorithm": SIGNING_ALGORITHM,
                "TemplateArn": ROOT_CA_TEMPLATE,
                "Validity": {"Type": "ABSOLUTE", "Value": requested_not_after},
            }),
        )
        .await;
    let certificate_arn = string(&issued, "CertificateArn", case);
    let certificate = served_certificate(emulator, case, &arn, &certificate_arn).await;
    emulator
        .ok(
            case,
            "ImportCertificateAuthorityCertificate",
            &json!({"CertificateAuthorityArn": arn, "Certificate": blob(&certificate)}),
        )
        .await;

    let carried = certificate_of(&certificate, case)
        .tbs_certificate
        .validity
        .not_after
        .to_unix_duration()
        .as_secs();
    assert_eq!(
        carried, requested_not_after,
        "case {case:?}: expected the CA's own certificate to end where the issuance asked \
         ({requested_not_after}), got {carried}"
    );
    (arn, carried)
}

/// Disable a CA through the operation that performs that transition.
async fn disable(emulator: &Emulator, case: &str, arn: &str) {
    emulator
        .ok(
            case,
            "UpdateCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn, "Status": STATUS_DISABLED}),
        )
        .await;
}

/// A CA reports `EXPIRED` once the certificate it holds has run out, whichever status it was
/// in service in — and keeps reporting the window that certificate carries.
#[tokio::test]
async fn a_ca_reports_expired_once_the_certificate_it_holds_runs_out() {
    let emulator = Emulator::new();

    // (case, whether the CA is disabled once it is activated, the window of the certificate
    // it is activated with, the status it reports once that window has run out). The
    // short-lived rows come first, so their windows run while the control rows are built.
    let rows: Vec<(&str, bool, Duration, &str)> = vec![
        (
            "a CA active with a certificate that runs out",
            false,
            SHORT_LIFETIME,
            STATUS_EXPIRED,
        ),
        (
            "a CA disabled with a certificate that runs out",
            true,
            SHORT_LIFETIME,
            STATUS_EXPIRED,
        ),
        (
            "a CA active with a certificate that outlasts the suite",
            false,
            LONG_LIFETIME,
            STATUS_ACTIVE,
        ),
        (
            "a CA disabled with a certificate that outlasts the suite",
            true,
            LONG_LIFETIME,
            STATUS_DISABLED,
        ),
    ];

    // Every CA is activated first, so one wait for the clock covers every row rather than one
    // wait per row.
    let mut built: Vec<(&str, String, u64, &str)> = Vec::new();
    for (index, (case, disabled, lifetime, expected)) in rows.iter().enumerate() {
        let (arn, not_after) =
            active_root_expiring_in(&emulator, case, &format!("expiry-row-{index}"), *lifetime)
                .await;
        if *disabled {
            disable(&emulator, case, &arn).await;
        }
        built.push((*case, arn, not_after, *expected));
    }

    for (case, arn, _, expected) in &built {
        if *expected == STATUS_EXPIRED {
            poll_for_status(&emulator, case, arn, STATUS_EXPIRED).await;
        }
    }

    for (case, arn, not_after, expected) in &built {
        let authority = describe(&emulator, case, arn).await;
        let status = string(&authority, "Status", case);
        assert_eq!(
            status, *expected,
            "case {case:?}: expected the CA to report {expected:?}, got {status:?}"
        );
        // The status says the certificate ran out; the window it ran out of is still what the
        // CA reports, because it is a property of the certificate the CA holds.
        let reported = instant(&authority, "NotAfter", case);
        assert_eq!(
            reported, *not_after,
            "case {case:?}: expected the CA to keep reporting the NotAfter of the certificate \
             it took ({not_after}), got {reported}"
        );
        let changed_at = instant(&authority, "LastStateChangeAt", case);
        if *expected == STATUS_EXPIRED {
            assert_eq!(
                changed_at, *not_after,
                "case {case:?}: the CA changed status when its certificate ran out \
                 ({not_after}), got {changed_at}"
            );
        } else {
            assert!(
                changed_at < *not_after,
                "case {case:?}: a CA whose certificate has not run out last changed status \
                 before {not_after}, got {changed_at}"
            );
        }
        // Every reader of the store answers the same status: the transition came due at the
        // certificate's instant, not when one of them was called.
        let in_listing = listed(&emulator, case, arn).await;
        let listed_status = string(&in_listing, "Status", case);
        assert_eq!(
            listed_status, *expected,
            "case {case:?}: expected the listing to report {expected:?} as well, got \
             {listed_status:?}"
        );
    }
}

/// What follows from the status: a CA whose certificate has run out answers for ITS OWN
/// STATE, and is deletable outright.
#[tokio::test]
async fn an_expired_ca_carries_the_status_matrix_of_an_expired_ca() {
    let emulator = Emulator::new();
    let case = "a CA whose certificate runs out under it";
    let (arn, not_after) =
        active_root_expiring_in(&emulator, case, "expiring-issuer", SHORT_LIFETIME).await;

    // A certificate the CA issues while it still holds a valid one of its own: once the CA's
    // certificate has run out, the revocation it would have to sign and publish is one it can
    // no longer make.
    let issued = emulator
        .ok(
            case,
            "IssueCertificate",
            &json!({
                "CertificateAuthorityArn": arn,
                "Csr": blob(&csr_pem("a-subject-of-the-expiring-ca")),
                "SigningAlgorithm": SIGNING_ALGORITHM,
                "Validity": {"Type": "ABSOLUTE", "Value": not_after},
            }),
        )
        .await;
    let serial = serial_in(&string(&issued, "CertificateArn", case), case);

    poll_for_status(&emulator, case, &arn, STATUS_EXPIRED).await;

    // The issuance is refused for the CA's STATE, not for the window the CA no longer has:
    // the state of the authority is judged before the validity the request asks for.
    let refused = emulator
        .refused(
            case,
            "IssueCertificate",
            &json!({
                "CertificateAuthorityArn": arn,
                "Csr": blob(&csr_pem("a-later-subject")),
                "SigningAlgorithm": SIGNING_ALGORITHM,
                "Validity": {"Type": "DAYS", "Value": 1},
            }),
            "InvalidStateException",
        )
        .await;
    let message = error_message(&refused, case);
    assert_eq!(
        message, ISSUANCE_INVALID_STATE,
        "case {case:?}: expected the issuance state sentence, got {message:?}"
    );

    // An update runs between ACTIVE and DISABLED, so an expired CA is outside what it can
    // change: a caller cannot put the CA back in service by asking for a status.
    let refused = emulator
        .refused(
            case,
            "UpdateCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn, "Status": STATUS_ACTIVE}),
            "InvalidStateException",
        )
        .await;
    let message = error_message(&refused, case);
    assert_eq!(
        message, UPDATE_INVALID_STATE,
        "case {case:?}: expected the update state sentence, got {message:?}"
    );

    // A revocation is signed with the CA's own key and published in its revocation
    // information, which a CA that cannot sign any more makes no more of.
    let refused = emulator
        .refused(
            case,
            "RevokeCertificate",
            &json!({
                "CertificateAuthorityArn": arn,
                "CertificateSerial": serial,
                "RevocationReason": "UNSPECIFIED",
            }),
            "InvalidStateException",
        )
        .await;
    let message = error_message(&refused, case);
    assert_eq!(
        message,
        not_in_state_to_have_issued(&arn),
        "case {case:?}: expected the sentence about the authority, got {message:?}"
    );

    // And the deletion the status DOES admit: an expired CA is deleted without being disabled
    // first, which is what an ACTIVE CA has to be.
    emulator
        .ok(
            case,
            "DeleteCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let authority = describe(&emulator, case, &arn).await;
    let status = string(&authority, "Status", case);
    assert_eq!(
        status, STATUS_DELETED,
        "case {case:?}: expected the deletion to be performed, got {status:?}"
    );
    let restorable_until = instant(&authority, "RestorableUntil", case);
    assert!(
        restorable_until > not_after,
        "case {case:?}: expected the deletion to open a restoration window past the \
         certificate's end ({not_after}), got {restorable_until}"
    );
}

/// A CA that was deleted before its certificate ran out stays deleted: the restoration window
/// a deletion opened is not spent by the certificate running out, and the status the restore
/// puts the CA back into is judged against that certificate again.
#[tokio::test]
async fn a_deleted_ca_whose_certificate_ran_out_reports_expired_once_it_is_restored() {
    let emulator = Emulator::new();
    let case = "a CA deleted before its certificate ran out";
    let (arn, not_after) =
        active_root_expiring_in(&emulator, case, "deleted-before-expiry", SHORT_LIFETIME).await;
    disable(&emulator, case, &arn).await;
    emulator
        .ok(
            case,
            "DeleteCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;

    // What tells the suite the instant has passed is another CA of the same store whose
    // certificate runs out no earlier: a deleted CA reports no condition of its own to wait
    // for, and no case waits for a span of time.
    let sentinel_case = "the CA that marks the instant";
    let (sentinel, sentinel_not_after) =
        active_root_expiring_in(&emulator, sentinel_case, "expiry-sentinel", SHORT_LIFETIME).await;
    assert!(
        sentinel_not_after >= not_after,
        "case {sentinel_case:?}: the marker's certificate must not run out before the deleted \
         CA's ({not_after}), got {sentinel_not_after}"
    );
    poll_for_status(&emulator, sentinel_case, &sentinel, STATUS_EXPIRED).await;

    // The deleted CA is still deleted, and still restorable: the certificate running out moved
    // nothing while the CA was withdrawn from service.
    let authority = describe(&emulator, case, &arn).await;
    let status = string(&authority, "Status", case);
    assert_eq!(
        status, STATUS_DELETED,
        "case {case:?}: expected the CA to stay deleted while it was withdrawn, got {status:?}"
    );
    let restorable_until = instant(&authority, "RestorableUntil", case);
    assert!(
        restorable_until > not_after,
        "case {case:?}: expected the restoration window to outlast the certificate \
         ({not_after}), got {restorable_until}"
    );

    emulator
        .ok(
            case,
            "RestoreCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let authority = describe(&emulator, case, &arn).await;
    let status = string(&authority, "Status", case);
    assert_eq!(
        status, STATUS_EXPIRED,
        "case {case:?}: a CA restored into a status whose certificate has run out reports \
         EXPIRED, got {status:?}"
    );
    let changed_at = instant(&authority, "LastStateChangeAt", case);
    assert_eq!(
        changed_at, not_after,
        "case {case:?}: the restored CA changed status when its certificate ran out \
         ({not_after}), got {changed_at}"
    );
}
