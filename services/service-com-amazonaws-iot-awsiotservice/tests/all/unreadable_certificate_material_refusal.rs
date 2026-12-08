// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of HOW this service refuses certificate material it cannot read,
//! over every operation that takes such material.
//!
//! RULE: an operation handed material that is not a readable X.509 certificate answers
//! `CertificateValidationException` ("The certificate is invalid", HTTP 400 —
//! `smithy_query(query="operation",operation="RegisterCertificateWithoutCA")`) with ONE fixed
//! sentence: AWS states this refusal in text that has no variable part at all, naming neither
//! the member the material arrived at nor anything of the material itself, because what the
//! caller has to learn is that the certificate it sent could not be read as one. So the
//! refusal is the same sentence whichever operation, whichever member and whichever unreadable
//! form the material took, and a refusal records nothing.
//!
//! The rows span what that rule generalises over rather than one request: every member of this
//! API that takes certificate material a caller owns — the device certificate of
//! `RegisterCertificateWithoutCA`, both members of `RegisterCertificate`, and the CA material
//! and the private-key verification certificate of `RegisterCACertificate` — crossed with the
//! forms material that is no certificate takes (text that is no PEM block, a PEM block of
//! another type, a truncated certificate block, a certificate block whose body is not
//! base64, and whitespace alone, which satisfies the modelled `length 1..65536` and is still
//! no certificate).
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — through the harness the
//! `device_certificate_registration` suite owns, so what is asserted is what an AWS SDK client
//! would see.

use serde_json::json;
use service_com_amazonaws_iot_awsiotservice::state::CERTIFICATE_MODE_SNI_ONLY;

// `automod` declares every suite as a sibling module, so the router, the CA registration, the
// device registration and the single-certificate reader are reached rather than written a
// second time.
use crate::device_certificate_registration::{
    expected_certificate_id, Authority, Emulator, Registration, Reply, REGION,
};

/// The error shape and status unreadable certificate material is refused with.
const CERTIFICATE_VALIDATION_EXCEPTION: &str = "CertificateValidationException";
const CERTIFICATE_VALIDATION_STATUS: u16 = 400;

/// The ONE sentence AWS IoT states that refusal in: fixed text, with no variable part.
const UNREADABLE_MESSAGE: &str = "The certificate could not be parsed.";

/// `CertificateMode$DEFAULT` — the mode a CA registration must carry a verification
/// certificate in ("If certificateMode is DEFAULT or not provided, the verificationCertificate
/// field must not be empty", `RegisterCACertificate$verificationCertificate`), which is how
/// that member is reached at all.
const CERTIFICATE_MODE_DEFAULT: &str = "DEFAULT";

/// Which member of which operation a row offers its unreadable material at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leg {
    /// `RegisterCertificateWithoutCA$certificatePem`.
    DeviceCertificateWithoutCa,
    /// `RegisterCertificate$certificatePem`, with a registered CA named beside it.
    DeviceCertificate,
    /// `RegisterCertificate$caCertificatePem`, with readable device material beside it.
    SigningCaMaterial,
    /// `RegisterCACertificate$caCertificate`, registered in the mode that needs no
    /// verification certificate.
    CaCertificate,
    /// `RegisterCACertificate$verificationCertificate`, with readable CA material beside it.
    VerificationCertificate,
}

impl Leg {
    /// Every leg, in the order the suite reports them.
    const ALL: [Self; 5] = [
        Self::DeviceCertificateWithoutCa,
        Self::DeviceCertificate,
        Self::SigningCaMaterial,
        Self::CaCertificate,
        Self::VerificationCertificate,
    ];

    /// The member the leg carries the unreadable material at, which the refusal must NOT
    /// name.
    fn member(self) -> &'static str {
        match self {
            Self::DeviceCertificateWithoutCa | Self::DeviceCertificate => "certificatePem",
            Self::SigningCaMaterial => "caCertificatePem",
            Self::CaCertificate => "caCertificate",
            Self::VerificationCertificate => "verificationCertificate",
        }
    }

    /// Whether material that is only whitespace is unreadable material AT this member: a
    /// blank optional member names nothing at all rather than naming material that cannot be
    /// read.
    fn reads_blank_material(self) -> bool {
        matches!(
            self,
            Self::DeviceCertificateWithoutCa | Self::DeviceCertificate | Self::CaCertificate
        )
    }

    /// Offer `material` at this leg's member, with readable material at every other member
    /// the request carries.
    async fn offer(self, emulator: &Emulator, fixtures: &Fixtures, material: &str) -> Reply {
        match self {
            Self::DeviceCertificateWithoutCa => {
                register_without_ca(emulator, material).await
            }
            Self::DeviceCertificate => {
                emulator
                    .register(&Registration::of(material).signed_by(&fixtures.ca_pem))
                    .await
            }
            Self::SigningCaMaterial => {
                emulator
                    .register(&Registration::of(&fixtures.device_pem).signed_by(material))
                    .await
            }
            Self::CaCertificate => {
                register_ca(emulator, material, CERTIFICATE_MODE_SNI_ONLY, None).await
            }
            Self::VerificationCertificate => {
                register_ca(
                    emulator,
                    &fixtures.fresh_ca_pem,
                    CERTIFICATE_MODE_DEFAULT,
                    Some(material),
                )
                .await
            }
        }
    }
}

/// The readable material every row carries beside its unreadable half.
struct Fixtures {
    /// A CA certificate this account has registered, which a `RegisterCertificate` row names
    /// as the signer.
    ca_pem: String,
    /// A device certificate that CA signed.
    device_pem: String,
    /// CA material the account has NOT registered, for the row whose unreadable half is the
    /// verification certificate: the registration must be refused for the material it could
    /// not read and not for a collision.
    fresh_ca_pem: String,
}

/// `RegisterCertificateWithoutCA`: `POST /certificate/register-no-ca`.
async fn register_without_ca(emulator: &Emulator, certificate_pem: &str) -> Reply {
    emulator
        .call(
            "POST",
            REGION,
            "/certificate/register-no-ca",
            Some(&json!({ "certificatePem": certificate_pem })),
        )
        .await
}

/// `RegisterCACertificate`: `POST /cacertificate`, with the verification certificate named
/// only where the row names one.
async fn register_ca(
    emulator: &Emulator,
    ca_certificate: &str,
    mode: &str,
    verification_certificate: Option<&str>,
) -> Reply {
    let mut body = json!({
        "caCertificate": ca_certificate,
        "certificateMode": mode,
    });
    if let Some(verification_certificate) = verification_certificate {
        body["verificationCertificate"] = json!(verification_certificate);
    }
    emulator
        .call("POST", REGION, "/cacertificate?setAsActive=true", Some(&body))
        .await
}

/// The forms material that is not a readable certificate takes, each with a label.
fn unreadable_forms(certificate_pem: &str) -> Vec<(&'static str, String)> {
    vec![
        ("no PEM block at all", "certainly not a certificate".to_string()),
        (
            "a PEM block of another type",
            "-----BEGIN PUBLIC KEY-----\nQUFBQQ==\n-----END PUBLIC KEY-----\n".to_string(),
        ),
        (
            "a truncated certificate block",
            certificate_pem.chars().take(60).collect::<String>(),
        ),
        (
            "a certificate block whose body is not base64",
            "-----BEGIN CERTIFICATE-----\nnot base64 at all\n-----END CERTIFICATE-----\n"
                .to_string(),
        ),
        ("whitespace alone", "   \n".to_string()),
    ]
}

/// RULE: every operation that takes certificate material refuses material it cannot read as an
/// X.509 certificate with `CertificateValidationException` (400) in the one fixed sentence that
/// refusal has — the same for every member and every unreadable form, naming neither the member
/// nor the material.
#[tokio::test]
async fn unreadable_certificate_material_is_refused_in_one_fixed_sentence() {
    let emulator = Emulator::new();
    let authority = Authority::new("parse-refusal-ca.example.com");
    let fixtures = Fixtures {
        ca_pem: authority.pem(),
        device_pem: authority.signed_device_certificate("parse-refusal-device", 2021, 2041),
        fresh_ca_pem: Authority::new("parse-refusal-fresh-ca.example.com").pem(),
    };
    let registered_ca = emulator
        .register_ca(REGION, &fixtures.ca_pem, CERTIFICATE_MODE_SNI_ONLY)
        .await;
    assert_eq!(
        registered_ca.status, 200,
        "the signing CA must be registered before the rows run, got {registered_ca:?}"
    );

    for leg in Leg::ALL {
        for (form, material) in unreadable_forms(&fixtures.device_pem) {
            if material.trim().is_empty() && !leg.reads_blank_material() {
                continue;
            }
            let case = format!("{form} at {}", leg.member());
            let refused = leg.offer(&emulator, &fixtures, &material).await;
            assert_eq!(
                (refused.status, refused.code()),
                (
                    CERTIFICATE_VALIDATION_STATUS,
                    Some(CERTIFICATE_VALIDATION_EXCEPTION)
                ),
                "case {case:?}: expected {CERTIFICATE_VALIDATION_STATUS} \
                 {CERTIFICATE_VALIDATION_EXCEPTION}, got {refused:?}"
            );
            let message = refused.message();
            assert_eq!(
                message, UNREADABLE_MESSAGE,
                "case {case:?}: expected the one sentence this refusal has, got {message:?}"
            );
            assert!(
                !message.contains(leg.member()),
                "case {case:?}: the sentence names no member, got {message:?}"
            );
            assert!(
                material.trim().is_empty() || !message.contains(material.trim()),
                "case {case:?}: the sentence echoes nothing of the material, got {message:?}"
            );
        }
    }

    // A refusal records nothing: neither the readable device material a row carried beside its
    // unreadable half nor the CA material the verification rows named is known to a reader.
    let device_id = expected_certificate_id(&fixtures.device_pem);
    let described = emulator.describe(REGION, &device_id).await;
    assert_eq!(
        described.status, 404,
        "a refused registration records no device certificate, got {described:?}"
    );
    let fresh_ca_id = expected_certificate_id(&fixtures.fresh_ca_pem);
    let described_ca = emulator
        .call("GET", REGION, &format!("/cacertificate/{fresh_ca_id}"), None)
        .await;
    assert_eq!(
        described_ca.status, 404,
        "a refused CA registration records no CA certificate, got {described_ca:?}"
    );
}

/// RULE: the same sentence is what a readable certificate's OTHER refusals are told apart
/// from — a readable certificate that is not a certificate authority is refused for what it
/// is, not for being unreadable — so the parse refusal is reported only where the material
/// could not be read.
#[tokio::test]
async fn readable_material_is_never_refused_as_unreadable() {
    let emulator = Emulator::new();
    let authority = Authority::new("readable-material-ca.example.com");
    let end_entity = authority.signed_device_certificate("readable-end-entity", 2021, 2041);

    // An end-entity certificate is readable material that is no certificate authority, so
    // `RegisterCACertificate` refuses it — and not with the parse sentence.
    let refused = register_ca(&emulator, &end_entity, CERTIFICATE_MODE_SNI_ONLY, None).await;
    assert_eq!(
        (refused.status, refused.code()),
        (
            CERTIFICATE_VALIDATION_STATUS,
            Some(CERTIFICATE_VALIDATION_EXCEPTION)
        ),
        "expected {CERTIFICATE_VALIDATION_STATUS} {CERTIFICATE_VALIDATION_EXCEPTION}, got \
         {refused:?}"
    );
    assert_ne!(
        refused.message(),
        UNREADABLE_MESSAGE,
        "material that WAS read is not refused as unreadable, got {refused:?}"
    );

    // And readable material the operation accepts is served, so no row above was refused for
    // the shape of the request rather than for the material.
    let registered = emulator
        .register_ca(REGION, &authority.pem(), CERTIFICATE_MODE_SNI_ONLY)
        .await;
    assert_eq!(
        registered.status, 200,
        "readable CA material must be registered, got {registered:?}"
    );
    let registered_device = emulator
        .register(&Registration::of(&end_entity).signed_by(&authority.pem()))
        .await;
    assert_eq!(
        registered_device.status, 200,
        "readable device material must be registered, got {registered_device:?}"
    );
    let described = emulator
        .describe(REGION, &expected_certificate_id(&end_entity))
        .await;
    assert_eq!(
        described.status, 200,
        "the registered certificate must be readable, got {described:?}"
    );
    assert_eq!(
        described.described_text("certificateMode").as_deref(),
        Some(CERTIFICATE_MODE_SNI_ONLY),
        "the registered certificate carries its signing CA's mode, got {described:?}"
    );
}
