// SPDX-License-Identifier: CC0-1.0

//! The ENROLMENT a challenge password authenticates: `PKIOperation` on the SCEP plane a
//! connector publishes, and the capabilities that plane advertises for it.
//!
//! "The SCEP protocol uses a challenge password to authenticate a request before issuing a
//! certificate from a certificate authority (CA). Your SCEP clients include the challenge
//! password as part of their certificate request to Connector for SCEP" (smithy_query
//! operation CreateChallenge). The RULE these cases assert, over a table rather than one
//! recorded request: a device that encloses a password `CreateChallenge` minted FOR THAT
//! CONNECTOR in its certification request, under a signature that verifies, is answered a
//! `CertRep` reporting SUCCESS, carrying
//! the certificate the private CA the connector links signed for it — and a device that
//! encloses anything else is answered a signed `CertRep` reporting FAILURE and is issued
//! nothing.
//!
//! Rows differ along what the rule generalises over: the content-encryption algorithm the
//! device chose (AES-128-CBC and AES-256-CBC), the form of the request (the POST this plane
//! advertises `POSTPKIOperation` for, and the GET form carrying the message base64-encoded in
//! its `message` parameter), the subject the device asks for, which of a connector's
//! challenge passwords it encloses, the Region, and — for the rejections — which part of the
//! authentication is wrong.
//!
//! The suite is a SCEP client: it builds its own key pair, certification request and
//! `pkiMessage` out of the `cms`, `x509-cert` and `aws-lc-rs` crates rather than out of
//! anything this service writes, and it reads the answer the same way, so what is asserted is
//! the wire and not the implementation. Amazon Web Services Private CA is mounted beside this
//! service on ONE engine — what the assembled emulator does — because the certificate a
//! device enrols for is one that service issues and then holds: every success is read back
//! through that service's own `GetCertificate`.

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::cipher::{
    DecryptionContext, PaddedBlockDecryptingKey, PaddedBlockEncryptingKey, UnboundCipherKey,
    AES_128, AES_256,
};
use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der, PublicKeyX509Der};
use aws_lc_rs::iv::FixedLength;
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{
    KeySize, Pkcs1PrivateDecryptingKey, Pkcs1PublicEncryptingKey, PrivateDecryptingKey,
    PublicEncryptingKey,
};
use aws_lc_rs::signature::{
    KeyPair as _, RsaKeyPair, UnparsedPublicKey, RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_SHA256,
};
use cms::cert::CertificateChoices;
use cms::content_info::{CmsVersion, ContentInfo};
use cms::enveloped_data::{
    EncryptedContentInfo, EnvelopedData, KeyTransRecipientInfo, RecipientIdentifier, RecipientInfo,
    RecipientInfos,
};
use cms::signed_data::{
    CertificateSet, EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos,
};
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;
use x509_cert::attr::Attribute;
use x509_cert::der::asn1::{Any, BitString, Null, OctetString, PrintableString, SetOfVec};
use x509_cert::der::oid::ObjectIdentifier;
use x509_cert::der::{Decode, Encode, Tag};
use x509_cert::name::Name;
use x509_cert::request::{CertReq, CertReqInfo};
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{AlgorithmIdentifier, SubjectPublicKeyInfoOwned};
use x509_cert::time::Validity;
use x509_cert::{Certificate, TbsCertificate};

use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

use crate::harness::{self, label};

// The object identifiers this suite writes and reads, each from the document that defines it;
// a client has to spell them itself, so they are spelled here rather than read out of the
// implementation.
/// `id-data` (RFC 5652 section 4).
const ID_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
/// `id-signedData` (RFC 5652 section 5).
const ID_SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
/// `id-envelopedData` (RFC 5652 section 6).
const ID_ENVELOPED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.3");
/// `id-contentType` (RFC 5652 section 11.1).
const ID_CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
/// `id-messageDigest` (RFC 5652 section 11.2).
const ID_MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
/// `challengePassword` (RFC 2985 section 5.4.1).
const ID_CHALLENGE_PASSWORD: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.7");
/// `rsaEncryption` (RFC 8017 appendix A.1).
const ID_RSA_ENCRYPTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
/// `sha256WithRSAEncryption` (RFC 8017 appendix A.2.4).
const ID_SHA256_WITH_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
/// `id-sha256` (RFC 5754 section 2.2).
const ID_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
/// `aes128-CBC` (RFC 3565 section 2.2).
const ID_AES_128_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.1.2");
/// `aes256-CBC`.
const ID_AES_256_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.1.42");
/// `des-EDE3-CBC` (RFC 3370 section 4.1), the algorithm RFC 8894's other content-encryption
/// capability names.
const ID_DES_EDE3_CBC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.3.7");
/// `id-scep-messageType` (RFC 8894 section 3.2.1).
const ID_SCEP_MESSAGE_TYPE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.2");
/// `id-scep-pkiStatus` (section 3.2.3).
const ID_SCEP_PKI_STATUS: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.3");
/// `id-scep-failInfo` (section 3.2.4).
const ID_SCEP_FAIL_INFO: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.4");
/// `id-scep-senderNonce` (section 3.2.6).
const ID_SCEP_SENDER_NONCE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.5");
/// `id-scep-recipientNonce`.
const ID_SCEP_RECIPIENT_NONCE: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.6");
/// `id-scep-transactionID` (section 3.2.5).
const ID_SCEP_TRANSACTION_ID: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.16.840.1.113733.1.9.7");

/// The media type a `pkiMessage` travels in (RFC 8894 section 4.3).
const PKI_MESSAGE_CONTENT_TYPE: &str = "application/x-pki-message";

/// `messageType` of a `PKCSReq` (RFC 8894 section 3.2.1).
const MESSAGE_TYPE_PKCS_REQ: &str = "19";
/// `messageType` of a `CertRep`.
const MESSAGE_TYPE_CERT_REP: &str = "3";
/// `messageType` of a `CertPoll` (`GetCertInitial`), a message this plane serves no
/// enrolment for.
const MESSAGE_TYPE_CERT_POLL: &str = "20";
/// `pkiStatus` SUCCESS (section 3.2.3).
const PKI_STATUS_SUCCESS: &str = "0";
/// `pkiStatus` FAILURE.
const PKI_STATUS_FAILURE: &str = "2";
/// `failInfo` badMessageCheck (section 3.2.4).
const FAIL_INFO_BAD_MESSAGE_CHECK: &str = "1";
/// `failInfo` badRequest.
const FAIL_INFO_BAD_REQUEST: &str = "2";

/// Every content-encryption capability RFC 8894 section 3.5.2 tabulates, and the algorithm
/// each one states: `AES` is "CA supports the AES128-CBC encryption algorithm", `DES3` is "CA
/// supports the triple DES-CBC encryption algorithm". These lines are the whole vocabulary a
/// device has for learning what a CA encrypts under, so an algorithm absent from the
/// advertised list is one no device can be expected to implement.
const CONTENT_ENCRYPTION_CAPABILITIES: &[(&str, ObjectIdentifier)] =
    &[("AES", ID_AES_128_CBC), ("DES3", ID_DES_EDE3_CBC)];

/// What one data-plane call answered.
struct Answer {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

/// An emulator holding this service AND Amazon Web Services Private CA over one shared
/// engine, which is what the assembled emulator does.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere;
        // these cases are about this service's behaviour.
        router.set_request_authentication(false);
        router.register_service(scep::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_acmpca_acmprivateca::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router, engine }
    }

    /// One UNSIGNED call of a published SCEP URL, exactly as a device sends it: no AWS
    /// credential at all, and the `Host` the published URL names.
    async fn fetch(&self, method: &str, url: &str, body: Vec<u8>) -> Answer {
        let authority = url
            .split_once("://")
            .map(|(_scheme, rest)| rest.split(['/', '?']).next().unwrap_or(rest))
            .expect("a published URL carries a scheme");
        let mut request = http::Request::builder()
            .method(method)
            .uri(url)
            .header("host", authority);
        if !body.is_empty() {
            request = request.header("content-type", PKI_MESSAGE_CONTENT_TYPE);
        }
        let request = request
            .body(bytes::Bytes::from(body))
            .expect("build the SCEP request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        Answer {
            status,
            content_type,
            body: response.into_body().to_vec(),
        }
    }

    /// A private CA in service, with the PEM certificate that service holds for it.
    async fn active_private_ca(&self, region: &str, common_name: &str) -> (String, String) {
        harness::active_private_ca(&self.router, &self.engine, region, common_name).await
    }

    /// An ACTIVE connector linking `ca_arn`, with the `Endpoint` it publishes.
    async fn active_connector(&self, region: &str, ca_arn: &str) -> (String, String) {
        let created = harness::call(
            &self.router,
            region,
            "POST",
            "/connectors",
            Some(json!({"CertificateAuthorityArn": ca_arn})),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "creating a connector must be accepted, got {} / {:?}",
            created.status, created.body
        );
        let arn = created.text("ConnectorArn");
        // The CREATING -> ACTIVE transition this service owes the connector, made due rather
        // than waited for.
        harness::release_pending(&self.engine, &arn);
        let read = harness::call(
            &self.router,
            region,
            "GET",
            &format!("/connectors/{}", label(&arn)),
            None,
        )
        .await;
        assert_eq!(
            read.connector("Status").as_str(),
            Some("ACTIVE"),
            "the connector must be ACTIVE before it serves, got {:?}",
            read.body
        );
        let endpoint = read
            .connector("Endpoint")
            .as_str()
            .expect("an ACTIVE connector publishes an Endpoint")
            .to_string();
        (arn, endpoint)
    }

    /// One challenge password `CreateChallenge` minted for `connector_arn`.
    async fn challenge_password(&self, region: &str, connector_arn: &str) -> String {
        let created = harness::call(
            &self.router,
            region,
            "POST",
            "/challenges",
            Some(json!({"ConnectorArn": connector_arn})),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "CreateChallenge must be accepted, got {} / {:?}",
            created.status, created.body
        );
        created
            .challenge("Password")
            .as_str()
            .expect("CreateChallenge answers the challenge password")
            .to_string()
    }

    /// The certificate Amazon Web Services Private CA itself holds under `certificate_arn`,
    /// as PEM: the read that says the certificate a device was handed really was issued by
    /// that service and is held by it.
    async fn issued_certificate(
        &self,
        region: &str,
        ca_arn: &str,
        certificate_arn: &str,
    ) -> Option<String> {
        // The instant an issued certificate becomes readable is one that service's clock
        // owes; this moves it rather than waiting for it.
        harness::release_private_ca_clock(&self.engine);
        harness::private_ca_client(&self.router, region)
            .get_certificate()
            .certificate_authority_arn(ca_arn)
            .certificate_arn(certificate_arn)
            .send()
            .await
            .ok()
            .and_then(|answer| answer.certificate)
    }
}

/// The device enrolling: its key pair, the self-signed certificate it signs its messages
/// with, and the certification request it asks for a certificate with.
struct Device {
    key_pair: RsaKeyPair,
    private_key_pkcs8: Vec<u8>,
    public_key_der: Vec<u8>,
    certificate: Certificate,
    subject: Name,
}

impl Device {
    /// A device with a fresh RSA key pair, asking for the subject `CN=<common_name>`.
    fn new(common_name: &str) -> Self {
        let key_pair = RsaKeyPair::generate(KeySize::Rsa2048).expect("generate the device key");
        let private_key_pkcs8: Pkcs8V1Der = AsDer::as_der(&key_pair).expect("PKCS#8 of the key");
        let public_key_der: PublicKeyX509Der =
            AsDer::as_der(key_pair.public_key()).expect("SubjectPublicKeyInfo of the key");
        let public_key_der = public_key_der.as_ref().to_vec();
        let subject =
            Name::from_str(&format!("CN={common_name}")).expect("the device's own subject");
        let certificate = self_signed_certificate(&key_pair, &public_key_der, &subject);
        Self {
            key_pair,
            private_key_pkcs8: private_key_pkcs8.as_ref().to_vec(),
            public_key_der,
            certificate,
            subject,
        }
    }

    /// The signature this device's key makes over `message` (PKCS#1 v1.5 over SHA-256).
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        signature_of(&self.key_pair, message)
    }

    /// The `SubjectPublicKeyInfo` of this device's public key.
    fn public_key(&self) -> SubjectPublicKeyInfoOwned {
        SubjectPublicKeyInfoOwned::from_der(&self.public_key_der)
            .expect("the device's public key info")
    }

    /// The PKCS#10 certification request this device enrols with, carrying `password` as its
    /// `challengePassword` attribute when it carries one at all.
    fn certification_request(&self, password: Option<&str>) -> Vec<u8> {
        let attributes = match password {
            Some(password) => SetOfVec::try_from(vec![Attribute {
                oid: ID_CHALLENGE_PASSWORD,
                values: SetOfVec::try_from(vec![printable(password)])
                    .expect("one attribute value"),
            }])
            .expect("one attribute"),
            None => SetOfVec::new(),
        };
        let info = CertReqInfo {
            version: x509_cert::request::Version::V1,
            subject: self.subject.clone(),
            public_key: self.public_key(),
            attributes,
        };
        let signature = self.sign(&info.to_der().expect("the request body"));
        CertReq {
            info,
            algorithm: AlgorithmIdentifier {
                oid: ID_SHA256_WITH_RSA,
                parameters: Some(Any::from(Null)),
            },
            signature: BitString::from_bytes(&signature).expect("the request's signature"),
        }
        .to_der()
        .expect("the certification request encodes")
    }

    /// The content-encryption key `transported` carries, opened with this device's private
    /// key — which is how the device reads the answer addressed to it.
    fn open_transported_key(&self, transported: &[u8]) -> Vec<u8> {
        let key = Pkcs1PrivateDecryptingKey::new(
            PrivateDecryptingKey::from_pkcs8(&self.private_key_pkcs8).expect("the device's key"),
        )
        .expect("the device's decrypting key");
        let mut plaintext = vec![0u8; key.key_size_bytes()];
        let read = key
            .decrypt(transported, &mut plaintext)
            .expect("the device opens the transported key")
            .len();
        plaintext.truncate(read);
        plaintext
    }
}

/// The signature `key_pair` makes over `message`: PKCS#1 v1.5 over SHA-256, which is what the
/// device's own certificate and messages name.
fn signature_of(key_pair: &RsaKeyPair, message: &[u8]) -> Vec<u8> {
    let mut signature = vec![0u8; key_pair.public_modulus_len()];
    key_pair
        .sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            message,
            &mut signature,
        )
        .expect("the device signs");
    signature
}

/// The self-signed certificate a device signs its `pkiMessage` with, which is also the public
/// key the answer comes back encrypted to (RFC 8894 section 2.3).
fn self_signed_certificate(
    key_pair: &RsaKeyPair,
    public_key_der: &[u8],
    subject: &Name,
) -> Certificate {
    let algorithm = AlgorithmIdentifier {
        oid: ID_SHA256_WITH_RSA,
        parameters: Some(Any::from(Null)),
    };
    let tbs_certificate = TbsCertificate {
        version: x509_cert::Version::V3,
        serial_number: SerialNumber::new(&[0x2a]).expect("a serial number"),
        signature: algorithm.clone(),
        issuer: subject.clone(),
        validity: Validity::from_now(Duration::from_secs(60 * 60 * 24))
            .expect("a validity window"),
        subject: subject.clone(),
        subject_public_key_info: SubjectPublicKeyInfoOwned::from_der(public_key_der)
            .expect("the device's public key info"),
        issuer_unique_id: None,
        subject_unique_id: None,
        extensions: None,
    };
    let signature = signature_of(
        key_pair,
        &tbs_certificate.to_der().expect("the certificate body"),
    );
    Certificate {
        tbs_certificate,
        signature_algorithm: algorithm,
        signature: BitString::from_bytes(&signature).expect("the certificate's signature"),
    }
}

/// One `pkiMessage` this suite sends, and the facts it has to be answered against.
struct Enrolment {
    /// The DER of the whole message.
    der: Vec<u8>,
    /// The `transactionID` it names.
    transaction_id: String,
    /// The `senderNonce` it carries, which the answer has to echo.
    sender_nonce: Vec<u8>,
}

/// Build the `pkiMessage` a device sends: the certification request, encrypted to the
/// recipient `recipient` under `content_encryption`, inside a `SignedData` the device signed.
fn pki_message(
    device: &Device,
    recipient: &Certificate,
    certification_request: &[u8],
    message_type: &str,
    transaction_id: &str,
    content_encryption: ContentEncryption,
) -> Enrolment {
    pki_message_signed_by(
        device,
        device,
        recipient,
        certification_request,
        message_type,
        transaction_id,
        content_encryption,
    )
}

/// The same message, signed by `signed_by` rather than by the device whose certificate it
/// encloses — which is how a case sends a message whose signature does not verify against the
/// certificate it names.
fn pki_message_signed_by(
    device: &Device,
    signed_by: &Device,
    recipient: &Certificate,
    certification_request: &[u8],
    message_type: &str,
    transaction_id: &str,
    content_encryption: ContentEncryption,
) -> Enrolment {
    let enveloped = enveloped_for(recipient, certification_request, content_encryption);
    let sender_nonce = random_bytes(16);
    let attributes = SetOfVec::try_from(vec![
        attribute(ID_CONTENT_TYPE, Any::encode_from(&ID_DATA).expect("content type")),
        attribute(ID_MESSAGE_DIGEST, octets(&sha256(&enveloped))),
        attribute(ID_SCEP_TRANSACTION_ID, printable(transaction_id)),
        attribute(ID_SCEP_MESSAGE_TYPE, printable(message_type)),
        attribute(ID_SCEP_SENDER_NONCE, octets(&sender_nonce)),
    ])
    .expect("the signed attributes");
    let signature = signed_by.sign(&attributes.to_der().expect("the attributes encode"));
    let signed = SignedData {
        version: CmsVersion::V1,
        digest_algorithms: SetOfVec::try_from(vec![digest_algorithm()]).expect("one digest"),
        encap_content_info: EncapsulatedContentInfo {
            econtent_type: ID_DATA,
            econtent: Some(
                Any::new(Tag::OctetString, enveloped.as_slice()).expect("the enclosed envelope"),
            ),
        },
        certificates: Some(CertificateSet(
            SetOfVec::try_from(vec![CertificateChoices::Certificate(
                device.certificate.clone(),
            )])
            .expect("the device's certificate"),
        )),
        crls: None,
        signer_infos: SignerInfos(
            SetOfVec::try_from(vec![SignerInfo {
                version: CmsVersion::V1,
                sid: SignerIdentifier::IssuerAndSerialNumber(issuer_and_serial(
                    &device.certificate,
                )),
                digest_alg: digest_algorithm(),
                signed_attrs: Some(attributes),
                signature_algorithm: AlgorithmIdentifier {
                    oid: ID_SHA256_WITH_RSA,
                    parameters: Some(Any::from(Null)),
                },
                signature: OctetString::new(signature).expect("the signature"),
                unsigned_attrs: None,
            }])
            .expect("one signer"),
        ),
    };
    Enrolment {
        der: content_info(ID_SIGNED_DATA, &signed),
        transaction_id: transaction_id.to_string(),
        sender_nonce,
    }
}

/// Which content-encryption algorithm a device chose for its envelope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContentEncryption {
    Aes128Cbc,
    Aes256Cbc,
}

impl ContentEncryption {
    /// The object identifier naming it.
    fn oid(self) -> ObjectIdentifier {
        match self {
            Self::Aes128Cbc => ID_AES_128_CBC,
            Self::Aes256Cbc => ID_AES_256_CBC,
        }
    }

    /// The cipher it names, and the key length in bytes.
    fn cipher(self) -> (&'static aws_lc_rs::cipher::Algorithm, usize) {
        match self {
            Self::Aes128Cbc => (&AES_128, 16),
            Self::Aes256Cbc => (&AES_256, 32),
        }
    }

    /// The algorithm `oid` names, or `None` for one no AES-CBC algorithm this suite reads.
    fn of(oid: &ObjectIdentifier) -> Option<Self> {
        match *oid {
            ID_AES_128_CBC => Some(Self::Aes128Cbc),
            ID_AES_256_CBC => Some(Self::Aes256Cbc),
            _ => None,
        }
    }
}

/// A `pkcsPKIEnvelope` carrying `content`, encrypted to `recipient`'s public key.
fn enveloped_for(
    recipient: &Certificate,
    content: &[u8],
    content_encryption: ContentEncryption,
) -> Vec<u8> {
    let (cipher, key_length) = content_encryption.cipher();
    let key = random_bytes(key_length);
    let encrypting = PaddedBlockEncryptingKey::cbc_pkcs7(
        UnboundCipherKey::new(cipher, &key).expect("the content key"),
    )
    .expect("the content cipher");
    let mut ciphertext = content.to_vec();
    let context = encrypting
        .encrypt(&mut ciphertext)
        .expect("the content encrypts");
    let DecryptionContext::Iv128(initialisation_vector) = context else {
        panic!("AES-CBC states its initialisation vector");
    };
    let public_key = recipient
        .tbs_certificate
        .subject_public_key_info
        .to_der()
        .expect("the recipient's public key");
    let transporting = Pkcs1PublicEncryptingKey::new(
        PublicEncryptingKey::from_der(&public_key).expect("the recipient's RSA key"),
    )
    .expect("the transporting key");
    let mut transported = vec![0u8; transporting.key_size_bytes()];
    let written = transporting
        .encrypt(&key, &mut transported)
        .expect("the content key is transported")
        .len();
    transported.truncate(written);

    let envelope = EnvelopedData {
        version: CmsVersion::V0,
        originator_info: None,
        recip_infos: RecipientInfos(
            SetOfVec::try_from(vec![RecipientInfo::Ktri(KeyTransRecipientInfo {
                version: CmsVersion::V0,
                rid: RecipientIdentifier::IssuerAndSerialNumber(issuer_and_serial(recipient)),
                key_enc_alg: AlgorithmIdentifier {
                    oid: ID_RSA_ENCRYPTION,
                    parameters: Some(Any::from(Null)),
                },
                enc_key: OctetString::new(transported).expect("the transported key"),
            })])
            .expect("one recipient"),
        ),
        encrypted_content: EncryptedContentInfo {
            content_type: ID_DATA,
            content_enc_alg: AlgorithmIdentifier {
                oid: content_encryption.oid(),
                parameters: Some(octets(initialisation_vector.as_ref())),
            },
            encrypted_content: Some(OctetString::new(ciphertext).expect("the ciphertext")),
        },
        unprotected_attrs: None,
    };
    content_info(ID_ENVELOPED_DATA, &envelope)
}

/// What one `CertRep` reported, as a device reads it.
struct CertRep {
    message_type: String,
    pki_status: String,
    fail_info: Option<String>,
    transaction_id: String,
    recipient_nonce: Vec<u8>,
    /// The certificates the answer carried, when it carried a `pkcsPKIEnvelope` at all.
    certificates: Vec<Certificate>,
    /// The content-encryption algorithm the answer's `pkcsPKIEnvelope` named, when it carried
    /// one: the algorithm a device has to implement to read the answer at all.
    content_encryption: Option<ObjectIdentifier>,
    /// Whether the answer enclosed any content: a FAILURE encloses none.
    enclosed_content: bool,
    /// Whether the signature on the answer verifies against the CA's own public key.
    signature_verifies: bool,
}

/// Read the `CertRep` in `der` the way the device that sent `enrolment` reads it: the
/// attributes it reports, the signature verified against the CA's public key, and the
/// certificates inside the envelope addressed to the device.
fn read_cert_rep(
    der: &[u8],
    device: &Device,
    authority_certificate: &Certificate,
    case: &str,
) -> CertRep {
    let signed = signed_data(der, case);
    let signer = signed
        .signer_infos
        .0
        .as_slice()
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: a CertRep carries one signer"));
    let attributes = signer
        .signed_attrs
        .as_ref()
        .unwrap_or_else(|| panic!("case {case:?}: a CertRep carries signed attributes"));
    let signature_verifies = UnparsedPublicKey::new(
        &RSA_PKCS1_2048_8192_SHA256,
        authority_certificate
            .tbs_certificate
            .subject_public_key_info
            .subject_public_key
            .raw_bytes(),
    )
    .verify(
        &attributes
            .to_der()
            .unwrap_or_else(|error| panic!("case {case:?}: the attributes re-encode: {error}")),
        signer.signature.as_bytes(),
    )
    .is_ok();

    let enclosed = signed
        .encap_content_info
        .econtent
        .as_ref()
        .map(|content| {
            OctetString::from_der(
                &content
                    .to_der()
                    .unwrap_or_else(|error| panic!("case {case:?}: enclosed content: {error}")),
            )
            .unwrap_or_else(|error| panic!("case {case:?}: enclosed OCTET STRING: {error}"))
            .into_bytes()
        });
    let (certificates, content_encryption) = match enclosed.as_deref() {
        Some(enveloped) => {
            let (certificates, algorithm) = certificates_in_envelope(enveloped, device, case);
            (certificates, Some(algorithm))
        }
        None => (Vec::new(), None),
    };

    CertRep {
        message_type: attribute_text(attributes, &ID_SCEP_MESSAGE_TYPE, case)
            .unwrap_or_else(|| panic!("case {case:?}: a CertRep names its messageType")),
        pki_status: attribute_text(attributes, &ID_SCEP_PKI_STATUS, case)
            .unwrap_or_else(|| panic!("case {case:?}: a CertRep names its pkiStatus")),
        fail_info: attribute_text(attributes, &ID_SCEP_FAIL_INFO, case),
        transaction_id: attribute_text(attributes, &ID_SCEP_TRANSACTION_ID, case)
            .unwrap_or_else(|| panic!("case {case:?}: a CertRep names its transactionID")),
        recipient_nonce: attribute_bytes(attributes, &ID_SCEP_RECIPIENT_NONCE),
        certificates,
        content_encryption,
        enclosed_content: enclosed.is_some(),
        signature_verifies,
    }
}

/// The certificates the `pkcsPKIEnvelope` `enveloped` carries, opened with the device's own
/// key — which is the only key that opens an answer addressed to it — and the
/// content-encryption algorithm it was sealed under.
fn certificates_in_envelope(
    enveloped: &[u8],
    device: &Device,
    case: &str,
) -> (Vec<Certificate>, ObjectIdentifier) {
    let content_info = ContentInfo::from_der(enveloped)
        .unwrap_or_else(|error| panic!("case {case:?}: the envelope is a ContentInfo: {error}"));
    assert_eq!(
        content_info.content_type, ID_ENVELOPED_DATA,
        "case {case:?}: the enclosed content is a pkcsPKIEnvelope"
    );
    let envelope = EnvelopedData::from_der(
        &content_info
            .content
            .to_der()
            .unwrap_or_else(|error| panic!("case {case:?}: the envelope encodes: {error}")),
    )
    .unwrap_or_else(|error| panic!("case {case:?}: the envelope is EnvelopedData: {error}"));
    let transported = envelope
        .recip_infos
        .0
        .as_slice()
        .iter()
        .find_map(|recipient| match recipient {
            RecipientInfo::Ktri(transported) => Some(transported),
            _ => None,
        })
        .unwrap_or_else(|| panic!("case {case:?}: the answer names a key-transport recipient"));
    let key = device.open_transported_key(transported.enc_key.as_bytes());
    let content = &envelope.encrypted_content;
    let (cipher, _length) = ContentEncryption::of(&content.content_enc_alg.oid)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the answer encrypted under an AES-CBC algorithm, got \
                 {:?}",
                content.content_enc_alg.oid
            )
        })
        .cipher();
    let initialisation_vector = OctetString::from_der(
        &content
            .content_enc_alg
            .parameters
            .as_ref()
            .unwrap_or_else(|| panic!("case {case:?}: AES-CBC carries its vector"))
            .to_der()
            .unwrap_or_else(|error| panic!("case {case:?}: the vector encodes: {error}")),
    )
    .unwrap_or_else(|error| panic!("case {case:?}: the vector is an OCTET STRING: {error}"));
    let vector: FixedLength<16> = FixedLength::try_from(initialisation_vector.as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: a 16-byte vector: {error}"));
    let decrypting = PaddedBlockDecryptingKey::cbc_pkcs7(
        UnboundCipherKey::new(cipher, &key)
            .unwrap_or_else(|error| panic!("case {case:?}: the content key: {error}")),
    )
    .unwrap_or_else(|error| panic!("case {case:?}: the content cipher: {error}"));
    let mut buffer = content
        .encrypted_content
        .as_ref()
        .unwrap_or_else(|| panic!("case {case:?}: the envelope carries content"))
        .as_bytes()
        .to_vec();
    let plaintext = decrypting
        .decrypt(&mut buffer, DecryptionContext::Iv128(vector))
        .unwrap_or_else(|error| panic!("case {case:?}: the device opens the answer: {error}"));
    let inner = signed_data(plaintext, case);
    let certificates = inner
        .certificates
        .as_ref()
        .map(|set| {
            set.0
                .as_slice()
                .iter()
                .filter_map(|choice| match choice {
                    CertificateChoices::Certificate(certificate) => Some(certificate.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    (certificates, content.content_enc_alg.oid)
}

/// The `SignedData` a CMS `ContentInfo` of that type encloses.
fn signed_data(der: &[u8], case: &str) -> SignedData {
    let content_info = ContentInfo::from_der(der)
        .unwrap_or_else(|error| panic!("case {case:?}: a CMS ContentInfo: {error}"));
    assert_eq!(
        content_info.content_type, ID_SIGNED_DATA,
        "case {case:?}: the message is signedData"
    );
    SignedData::from_der(
        &content_info
            .content
            .to_der()
            .unwrap_or_else(|error| panic!("case {case:?}: the content encodes: {error}")),
    )
    .unwrap_or_else(|error| panic!("case {case:?}: the content is SignedData: {error}"))
}

/// One signed attribute.
fn attribute(oid: ObjectIdentifier, value: Any) -> Attribute {
    Attribute {
        oid,
        values: SetOfVec::try_from(vec![value]).expect("one attribute value"),
    }
}

/// `text` as a PrintableString attribute value.
fn printable(text: &str) -> Any {
    Any::encode_from(&PrintableString::new(text).expect("a printable string"))
        .expect("the value encodes")
}

/// `bytes` as an OCTET STRING attribute value.
fn octets(bytes: &[u8]) -> Any {
    Any::encode_from(&OctetString::new(bytes).expect("an octet string")).expect("the value encodes")
}

/// The text of the attribute `oid` names, when the set carries it.
fn attribute_text(
    attributes: &SetOfVec<Attribute>,
    oid: &ObjectIdentifier,
    case: &str,
) -> Option<String> {
    let value = attributes
        .as_slice()
        .iter()
        .find(|attribute| &attribute.oid == oid)?
        .values
        .as_slice()
        .first()?;
    Some(
        String::from_utf8(value.value().to_vec())
            .unwrap_or_else(|error| panic!("case {case:?}: an attribute's text: {error}")),
    )
}

/// The bytes of the attribute `oid` names, or none when the set carries it not.
fn attribute_bytes(attributes: &SetOfVec<Attribute>, oid: &ObjectIdentifier) -> Vec<u8> {
    attributes
        .as_slice()
        .iter()
        .find(|attribute| &attribute.oid == oid)
        .and_then(|attribute| attribute.values.as_slice().first())
        .map(|value| value.value().to_vec())
        .unwrap_or_default()
}

/// One CMS `ContentInfo` of `content_type` enclosing `content`.
fn content_info<T: x509_cert::der::EncodeValue + x509_cert::der::Tagged>(
    content_type: ObjectIdentifier,
    content: &T,
) -> Vec<u8> {
    ContentInfo {
        content_type,
        content: Any::encode_from(content).expect("the content encodes"),
    }
    .to_der()
    .expect("the ContentInfo encodes")
}

/// The issuer and serial number identifying `certificate`.
fn issuer_and_serial(certificate: &Certificate) -> cms::cert::IssuerAndSerialNumber {
    cms::cert::IssuerAndSerialNumber {
        issuer: certificate.tbs_certificate.issuer.clone(),
        serial_number: certificate.tbs_certificate.serial_number.clone(),
    }
}

/// The SHA-256 digest algorithm identifier.
fn digest_algorithm() -> x509_cert::spki::AlgorithmIdentifierOwned {
    AlgorithmIdentifier {
        oid: ID_SHA256,
        parameters: None,
    }
}

/// The SHA-256 digest of `bytes`.
fn sha256(bytes: &[u8]) -> Vec<u8> {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes).to_vec()
}

/// `length` bytes from the system's randomness.
fn random_bytes(length: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; length];
    aws_lc_rs::rand::fill(&mut bytes).expect("the system's randomness");
    bytes
}

/// A certificate read out of a PEM body.
fn certificate_of_pem(body: &str, case: &str) -> Certificate {
    let block = pem::parse(body)
        .unwrap_or_else(|error| panic!("case {case:?}: a PEM body: {error}"));
    Certificate::from_der(block.contents())
        .unwrap_or_else(|error| panic!("case {case:?}: a DER certificate: {error}"))
}

/// The ARN Amazon Web Services Private CA holds an issued certificate under: the CA's own
/// ARN, then the hexadecimal serial the certificate carries
/// (`GetCertificateRequest$CertificateArn`).
///
/// A serial number is an INTEGER (RFC 5280 section 4.1.2.2), so the DER a certificate carries
/// it in states a leading zero octet when the high bit of the value is set — that octet is
/// not part of the value, and the ARN names the value.
fn certificate_arn(ca_arn: &str, certificate: &Certificate) -> String {
    let serial = certificate.tbs_certificate.serial_number.as_bytes();
    let serial = serial.strip_prefix(&[0u8]).unwrap_or(serial);
    format!("{ca_arn}/certificate/{}", hex::encode(serial))
}

/// How a device sent its message: the POST this plane advertises `POSTPKIOperation` for, or
/// the GET form that carries it base64-encoded in the `message` parameter (RFC 8894 section
/// 4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transport {
    Post,
    Get,
}

/// Send `enrolment` to `endpoint` over `transport`.
async fn send(
    emulator: &Emulator,
    endpoint: &str,
    enrolment: &Enrolment,
    transport: Transport,
) -> Answer {
    match transport {
        Transport::Post => {
            emulator
                .fetch(
                    "POST",
                    &format!("{endpoint}?operation=PKIOperation"),
                    enrolment.der.clone(),
                )
                .await
        }
        Transport::Get => {
            let message = base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &enrolment.der,
            );
            emulator
                .fetch(
                    "GET",
                    &format!(
                        "{endpoint}?operation=PKIOperation&message={}",
                        label(&message)
                    ),
                    Vec::new(),
                )
                .await
        }
    }
}

/// One row of the enrolment table: what the device chose, and how it sent the message.
#[derive(Debug)]
struct EnrolmentRow {
    name: &'static str,
    region: &'static str,
    common_name: &'static str,
    content_encryption: ContentEncryption,
    transport: Transport,
    /// Which of the connector's challenge passwords the device enclosed: the connector is
    /// given three, as `CreateChallenge` allows ("To create additional challenge passwords
    /// for the connector, call `CreateChallenge` again").
    challenge_index: usize,
    transaction_id: &'static str,
}

/// The table: both content-encryption algorithms, both forms of the request, three Regions,
/// different subjects, and a different one of the connector's challenge passwords each time.
fn enrolment_rows() -> Vec<EnrolmentRow> {
    vec![
        EnrolmentRow {
            name: "AES-256-CBC, posted, the connector's first challenge password",
            region: "us-east-1",
            common_name: "device-one",
            content_encryption: ContentEncryption::Aes256Cbc,
            transport: Transport::Post,
            challenge_index: 0,
            transaction_id: "transaction-one",
        },
        EnrolmentRow {
            name: "AES-128-CBC, posted, the connector's second challenge password",
            region: "eu-west-1",
            common_name: "device-two",
            content_encryption: ContentEncryption::Aes128Cbc,
            transport: Transport::Post,
            challenge_index: 1,
            transaction_id: "transaction-two",
        },
        EnrolmentRow {
            name: "AES-256-CBC, sent on the GET form, the third challenge password",
            region: "ap-south-1",
            common_name: "device-three-with-a-longer-common-name",
            content_encryption: ContentEncryption::Aes256Cbc,
            transport: Transport::Get,
            challenge_index: 2,
            transaction_id: "transaction-three",
        },
        EnrolmentRow {
            name: "AES-128-CBC, sent on the GET form, the first challenge password again",
            region: "us-west-2",
            common_name: "device-four",
            content_encryption: ContentEncryption::Aes128Cbc,
            transport: Transport::Get,
            challenge_index: 0,
            transaction_id: "transaction-four",
        },
    ]
}

/// A device enclosing a challenge password of the connector it enrols with is issued the
/// certificate its certification request asks for, signed by the private CA that connector
/// links — and that certificate is one Private CA itself then holds.
#[tokio::test]
async fn an_enrolment_authenticated_by_a_challenge_password_is_issued_a_certificate() {
    for row in enrolment_rows() {
        let case = row.name;
        let emulator = Emulator::new();
        let (ca_arn, ca_certificate) = emulator
            .active_private_ca(row.region, "scep-enrolment-root")
            .await;
        let authority_certificate = certificate_of_pem(&ca_certificate, case);
        let (connector_arn, endpoint) = emulator.active_connector(row.region, &ca_arn).await;
        let mut passwords = Vec::new();
        for _ in 0..3 {
            passwords.push(
                emulator
                    .challenge_password(row.region, &connector_arn)
                    .await,
            );
        }

        let device = Device::new(row.common_name);
        let enrolment = pki_message(
            &device,
            &authority_certificate,
            &device.certification_request(Some(&passwords[row.challenge_index])),
            MESSAGE_TYPE_PKCS_REQ,
            row.transaction_id,
            row.content_encryption,
        );
        let answer = send(&emulator, &endpoint, &enrolment, row.transport).await;

        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from an authenticated enrolment, got {} / {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.content_type, PKI_MESSAGE_CONTENT_TYPE,
            "case {case:?}: expected the pkiMessage media type, got {:?}",
            answer.content_type
        );
        let cert_rep = read_cert_rep(&answer.body, &device, &authority_certificate, case);
        assert_eq!(
            (
                cert_rep.message_type.as_str(),
                cert_rep.pki_status.as_str(),
                cert_rep.fail_info.as_deref(),
            ),
            (MESSAGE_TYPE_CERT_REP, PKI_STATUS_SUCCESS, None),
            "case {case:?}: expected a CertRep reporting SUCCESS, got {:?}",
            (
                &cert_rep.message_type,
                &cert_rep.pki_status,
                &cert_rep.fail_info
            )
        );
        assert_eq!(
            cert_rep.transaction_id, enrolment.transaction_id,
            "case {case:?}: expected the device's own transactionID echoed, got {:?}",
            cert_rep.transaction_id
        );
        assert_eq!(
            cert_rep.recipient_nonce, enrolment.sender_nonce,
            "case {case:?}: expected the device's senderNonce echoed as the recipientNonce, \
             got {:?}",
            cert_rep.recipient_nonce
        );
        assert!(
            cert_rep.signature_verifies,
            "case {case:?}: expected the answer to be signed by the private CA the connector \
             links, which is the certificate GetCACert publishes"
        );

        // Whichever algorithm the device chose for its own request, the answer comes back
        // under the one the plane's capability list states, because that list is all a device
        // has to decide what it must implement to read the answer.
        assert_eq!(
            cert_rep.content_encryption,
            Some(ID_AES_128_CBC),
            "case {case:?}: expected the answer sealed under the advertised AES128-CBC, got {:?}",
            cert_rep.content_encryption
        );

        let issued = cert_rep
            .certificates
            .iter()
            .find(|certificate| {
                certificate.tbs_certificate.subject.to_string() == device.subject.to_string()
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the certificate issued for {:?} among {:?}",
                    device.subject.to_string(),
                    cert_rep
                        .certificates
                        .iter()
                        .map(|certificate| certificate.tbs_certificate.subject.to_string())
                        .collect::<Vec<String>>()
                )
            });
        assert_eq!(
            issued.tbs_certificate.subject_public_key_info,
            device.public_key(),
            "case {case:?}: expected the device's own public key in the issued certificate"
        );
        assert_eq!(
            issued.tbs_certificate.issuer.to_string(),
            authority_certificate.tbs_certificate.subject.to_string(),
            "case {case:?}: expected the connector's private CA as the issuer, got {:?}",
            issued.tbs_certificate.issuer.to_string()
        );
        // The chain the CA issues under travels with the certificate, so a device can build
        // the path up to the CA it trusts. A `SignedData` carries its certificates as a SET,
        // so each is found by its subject rather than by its position.
        assert!(
            cert_rep.certificates.iter().any(|certificate| {
                certificate.tbs_certificate.subject.to_string()
                    == authority_certificate.tbs_certificate.subject.to_string()
            }),
            "case {case:?}: expected the issuing CA's own certificate carried with the \
             issued one, got {:?}",
            cert_rep
                .certificates
                .iter()
                .map(|certificate| certificate.tbs_certificate.subject.to_string())
                .collect::<Vec<String>>()
        );

        // BACKED: the certificate the device was handed is one the OWNING service issued and
        // now holds, read back through its own GetCertificate.
        let held = emulator
            .issued_certificate(row.region, &ca_arn, &certificate_arn(&ca_arn, issued))
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected Private CA to hold the certificate it issued \
                     under {:?}",
                    certificate_arn(&ca_arn, issued)
                )
            });
        assert_eq!(
            certificate_of_pem(&held, case)
                .to_der()
                .expect("the held certificate encodes"),
            issued.to_der().expect("the issued certificate encodes"),
            "case {case:?}: expected the certificate the device was handed to be the one \
             Private CA holds"
        );
    }
}

/// What is wrong with one rejected enrolment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wrong {
    /// A password no challenge of any connector holds.
    UnknownPassword,
    /// No `challengePassword` attribute at all.
    NoPassword,
    /// A password that authenticates an enrolment of ANOTHER connector.
    AnotherConnectorsPassword,
    /// A connector that has no challenge password at all.
    ConnectorWithNoChallenge,
    /// A message that is not a `PKCSReq`.
    NotAnEnrolment,
    /// An envelope addressed to the device itself rather than to the CA, which the CA cannot
    /// open.
    AddressedElsewhere,
    /// A message whose signature was made by a key other than the one the certificate it
    /// encloses is for.
    SignedByAnotherKey,
}

/// One row of the rejection table.
#[derive(Debug)]
struct RejectionRow {
    name: &'static str,
    wrong: Wrong,
    /// The `failInfo` RFC 8894 section 3.2.4 states for it.
    fail_info: &'static str,
}

/// The table: every way the authentication of an enrolment can fail, and the `failInfo` each
/// is reported with.
fn rejection_rows() -> Vec<RejectionRow> {
    vec![
        RejectionRow {
            name: "a password no challenge holds",
            wrong: Wrong::UnknownPassword,
            fail_info: FAIL_INFO_BAD_REQUEST,
        },
        RejectionRow {
            name: "a certification request carrying no challenge password",
            wrong: Wrong::NoPassword,
            fail_info: FAIL_INFO_BAD_REQUEST,
        },
        RejectionRow {
            name: "another connector's challenge password",
            wrong: Wrong::AnotherConnectorsPassword,
            fail_info: FAIL_INFO_BAD_REQUEST,
        },
        RejectionRow {
            name: "a connector no challenge password was minted for",
            wrong: Wrong::ConnectorWithNoChallenge,
            fail_info: FAIL_INFO_BAD_REQUEST,
        },
        RejectionRow {
            name: "a message that is not an enrolment",
            wrong: Wrong::NotAnEnrolment,
            fail_info: FAIL_INFO_BAD_REQUEST,
        },
        RejectionRow {
            name: "an envelope the certification authority cannot open",
            wrong: Wrong::AddressedElsewhere,
            fail_info: FAIL_INFO_BAD_MESSAGE_CHECK,
        },
        RejectionRow {
            name: "a message signed by a key other than the enclosed certificate's",
            wrong: Wrong::SignedByAnotherKey,
            fail_info: FAIL_INFO_BAD_MESSAGE_CHECK,
        },
    ]
}

/// An enrolment this plane does not authenticate — a message whose own signature does not
/// verify, or a certification request carrying no challenge password of the addressed
/// connector — is answered a signed `CertRep` reporting FAILURE, with the `failInfo` that says
/// why, and is issued no certificate at all.
#[tokio::test]
async fn an_enrolment_no_challenge_password_authenticates_is_rejected() {
    let region = "eu-central-1";
    let emulator = Emulator::new();
    let (ca_arn, ca_certificate) = emulator
        .active_private_ca(region, "scep-rejection-root")
        .await;
    let authority_certificate = certificate_of_pem(&ca_certificate, "the fixture");
    let (connector_arn, endpoint) = emulator.active_connector(region, &ca_arn).await;
    let password = emulator.challenge_password(region, &connector_arn).await;
    // A second connector on the same CA, with its own challenge password, and a third that
    // was never given one.
    let (other_arn, _other_endpoint) = emulator.active_connector(region, &ca_arn).await;
    let other_password = emulator.challenge_password(region, &other_arn).await;
    let (_bare_arn, bare_endpoint) = emulator.active_connector(region, &ca_arn).await;

    for row in rejection_rows() {
        let case = row.name;
        let device = Device::new("device-rejected");
        let (endpoint, enrolment) = match row.wrong {
            Wrong::UnknownPassword => (
                endpoint.clone(),
                pki_message(
                    &device,
                    &authority_certificate,
                    &device.certification_request(Some("bb0f1a0e-1b47-4ac6-9b62-0f7a0b0d5e39")),
                    MESSAGE_TYPE_PKCS_REQ,
                    "rejected-one",
                    ContentEncryption::Aes256Cbc,
                ),
            ),
            Wrong::NoPassword => (
                endpoint.clone(),
                pki_message(
                    &device,
                    &authority_certificate,
                    &device.certification_request(None),
                    MESSAGE_TYPE_PKCS_REQ,
                    "rejected-two",
                    ContentEncryption::Aes256Cbc,
                ),
            ),
            Wrong::AnotherConnectorsPassword => (
                endpoint.clone(),
                pki_message(
                    &device,
                    &authority_certificate,
                    &device.certification_request(Some(&other_password)),
                    MESSAGE_TYPE_PKCS_REQ,
                    "rejected-three",
                    ContentEncryption::Aes256Cbc,
                ),
            ),
            Wrong::ConnectorWithNoChallenge => (
                bare_endpoint.clone(),
                pki_message(
                    &device,
                    &authority_certificate,
                    &device.certification_request(Some(&password)),
                    MESSAGE_TYPE_PKCS_REQ,
                    "rejected-four",
                    ContentEncryption::Aes256Cbc,
                ),
            ),
            Wrong::NotAnEnrolment => (
                endpoint.clone(),
                pki_message(
                    &device,
                    &authority_certificate,
                    &device.certification_request(Some(&password)),
                    MESSAGE_TYPE_CERT_POLL,
                    "rejected-five",
                    ContentEncryption::Aes256Cbc,
                ),
            ),
            Wrong::AddressedElsewhere => (
                endpoint.clone(),
                pki_message(
                    &device,
                    &device.certificate.clone(),
                    &device.certification_request(Some(&password)),
                    MESSAGE_TYPE_PKCS_REQ,
                    "rejected-six",
                    ContentEncryption::Aes256Cbc,
                ),
            ),
            Wrong::SignedByAnotherKey => (
                endpoint.clone(),
                pki_message_signed_by(
                    &device,
                    &Device::new("device-impostor"),
                    &authority_certificate,
                    &device.certification_request(Some(&password)),
                    MESSAGE_TYPE_PKCS_REQ,
                    "rejected-seven",
                    ContentEncryption::Aes256Cbc,
                ),
            ),
        };

        let answer = send(&emulator, &endpoint, &enrolment, Transport::Post).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a rejected enrolment is still answered in the protocol, got {} / \
             {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let cert_rep = read_cert_rep(&answer.body, &device, &authority_certificate, case);
        assert_eq!(
            (
                cert_rep.message_type.as_str(),
                cert_rep.pki_status.as_str(),
                cert_rep.fail_info.as_deref(),
            ),
            (
                MESSAGE_TYPE_CERT_REP,
                PKI_STATUS_FAILURE,
                Some(row.fail_info)
            ),
            "case {case:?}: expected a CertRep reporting FAILURE with failInfo {:?}, got {:?}",
            row.fail_info,
            (
                &cert_rep.message_type,
                &cert_rep.pki_status,
                &cert_rep.fail_info
            )
        );
        assert!(
            cert_rep.signature_verifies,
            "case {case:?}: a rejection is signed by the CA too, so the device can trust it"
        );
        assert!(
            !cert_rep.enclosed_content,
            "case {case:?}: a FAILURE carries no pkcsPKIEnvelope, so no certificate is handed \
             out"
        );
        assert_eq!(
            cert_rep.transaction_id, enrolment.transaction_id,
            "case {case:?}: expected the device's own transactionID echoed, got {:?}",
            cert_rep.transaction_id
        );
    }
}

/// A challenge password is not consumed by an enrolment: nothing in this service's model
/// retires one, so the same password authenticates the next device too and
/// `GetChallengePassword` keeps handing it back.
#[tokio::test]
async fn a_challenge_password_authenticates_more_than_one_enrolment() {
    let region = "us-east-2";
    let emulator = Emulator::new();
    let (ca_arn, ca_certificate) = emulator
        .active_private_ca(region, "scep-reuse-root")
        .await;
    let authority_certificate = certificate_of_pem(&ca_certificate, "the fixture");
    let (connector_arn, endpoint) = emulator.active_connector(region, &ca_arn).await;
    let password = emulator.challenge_password(region, &connector_arn).await;

    for round in ["the first device", "the second device"] {
        let device = Device::new(&format!("device-of-{}", round.replace(' ', "-")));
        let enrolment = pki_message(
            &device,
            &authority_certificate,
            &device.certification_request(Some(&password)),
            MESSAGE_TYPE_PKCS_REQ,
            "reuse-transaction",
            ContentEncryption::Aes256Cbc,
        );
        let answer = send(&emulator, &endpoint, &enrolment, Transport::Post).await;
        assert_eq!(
            answer.status, 200,
            "case {round:?}: expected 200, got {} / {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let cert_rep = read_cert_rep(&answer.body, &device, &authority_certificate, round);
        assert_eq!(
            cert_rep.pki_status, PKI_STATUS_SUCCESS,
            "case {round:?}: expected the same password to authenticate this enrolment too, \
             got pkiStatus {:?} / failInfo {:?}",
            cert_rep.pki_status, cert_rep.fail_info
        );
        assert!(
            cert_rep.certificates.iter().any(|certificate| {
                certificate.tbs_certificate.subject.to_string() == device.subject.to_string()
            }),
            "case {round:?}: expected each device its own certificate, got {:?}",
            cert_rep
                .certificates
                .iter()
                .map(|certificate| certificate.tbs_certificate.subject.to_string())
                .collect::<Vec<String>>()
        );
    }

    // And the password is still the one the connector reports for that challenge.
    let listed = harness::call(
        &emulator.router,
        region,
        "GET",
        &format!("/challengeMetadata?ConnectorArn={}", label(&connector_arn)),
        None,
    )
    .await;
    let challenge_arn = listed.body["Challenges"][0]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the connector's challenge listed, got {:?}", listed.body))
        .to_string();
    let read = harness::call(
        &emulator.router,
        region,
        "GET",
        &format!("/challengePasswords/{}", label(&challenge_arn)),
        None,
    )
    .await;
    assert_eq!(
        read.body["Password"].as_str(),
        Some(password.as_str()),
        "expected GetChallengePassword to still hand the same password back, got {:?}",
        read.body
    );
}

/// Bytes that are not a `pkiMessage` name no transaction to answer, so they are refused on
/// the HTTP wire rather than in a `CertRep`.
#[tokio::test]
async fn a_pki_operation_without_a_readable_message_is_refused() {
    let region = "eu-west-2";
    let emulator = Emulator::new();
    let (ca_arn, _ca_certificate) = emulator
        .active_private_ca(region, "scep-unreadable-root")
        .await;
    let (_connector_arn, endpoint) = emulator.active_connector(region, &ca_arn).await;

    let rows: &[(&str, &str, Vec<u8>, String)] = &[
        (
            "no message at all",
            "GET",
            Vec::new(),
            format!("{endpoint}?operation=PKIOperation"),
        ),
        (
            "a body that is not DER",
            "POST",
            b"not a pkiMessage".to_vec(),
            format!("{endpoint}?operation=PKIOperation"),
        ),
        (
            "a message parameter that is not base64",
            "GET",
            Vec::new(),
            format!("{endpoint}?operation=PKIOperation&message=%7Bnot-base64%7D"),
        ),
    ];
    for (case, method, body, url) in rows {
        let answer = emulator.fetch(method, url, body.clone()).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400 from {url:?}, got {} / {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_ne!(
            answer.content_type, PKI_MESSAGE_CONTENT_TYPE,
            "case {case:?}: a refusal of unreadable bytes is not a pkiMessage"
        );
    }
}

/// `GetCACaps` answers the capabilities this plane implements, one per line, and names none it
/// does not: a client reads the list to decide how to send its next message.
#[tokio::test]
async fn get_ca_caps_advertises_the_capabilities_this_plane_implements() {
    let region = "ap-northeast-1";
    let emulator = Emulator::new();
    let (ca_arn, _ca_certificate) = emulator
        .active_private_ca(region, "scep-capabilities-root")
        .await;
    let (connector_arn, endpoint) = emulator.active_connector(region, &ca_arn).await;

    // Both addressings a connector is published at: the address this emulator announced, and
    // the SCEP host AWS publishes for a client that resolves its hostnames.
    let published = scep::state::connector_endpoint(
        region,
        connector_arn
            .rsplit_once('/')
            .expect("a connector ARN ends `connector/<id>`")
            .1,
        None,
    );
    for (case, dialled) in [
        ("the announced address", endpoint.clone()),
        ("the published SCEP host", published),
    ] {
        let answer = emulator
            .fetch("GET", &format!("{dialled}?operation=GetCACaps"), Vec::new())
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from GetCACaps at {dialled:?}, got {} / {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert!(
            answer.content_type.starts_with("text/plain"),
            "case {case:?}: RFC 8894 section 3.5.2 states the capabilities as plain text, got \
             {:?}",
            answer.content_type
        );
        let body = String::from_utf8(answer.body.clone())
            .unwrap_or_else(|error| panic!("case {case:?}: the capabilities are text: {error}"));
        let advertised: Vec<&str> = body.lines().filter(|line| !line.is_empty()).collect();
        assert_eq!(
            advertised,
            vec!["AES", "POSTPKIOperation", "SHA-256"],
            "case {case:?}: expected exactly the capabilities this plane implements, got {:?}",
            advertised
        );
        // Every capability of RFC 8894 section 3.5.2 this plane does not implement is absent:
        // advertising one would make a client send a message that is then refused.
        for absent in [
            "GetNextCACert",
            "Renewal",
            "SCEPStandard",
            "DES3",
            "SHA-1",
            "SHA-512",
            "Update",
        ] {
            assert!(
                !advertised.contains(&absent),
                "case {case:?}: {absent:?} is not implemented, so it must not be advertised"
            );
        }
    }
}

/// One row of the content-encryption table: the algorithm the device chose for its OWN
/// request, and the form it sent the message in.
#[derive(Debug)]
struct ContentEncryptionRow {
    name: &'static str,
    content_encryption: ContentEncryption,
    transport: Transport,
    common_name: &'static str,
    transaction_id: &'static str,
}

/// The table: both content-encryption algorithms a device may choose, over both forms of the
/// request — what the rule generalises over is the device's own choice, which does not change
/// what the CA uses for its answer.
fn content_encryption_rows() -> Vec<ContentEncryptionRow> {
    vec![
        ContentEncryptionRow {
            name: "the device chose the advertised AES-128-CBC and posted its message",
            content_encryption: ContentEncryption::Aes128Cbc,
            transport: Transport::Post,
            common_name: "sealed-device-one",
            transaction_id: "sealed-transaction-one",
        },
        ContentEncryptionRow {
            name: "the device chose AES-256-CBC and posted its message",
            content_encryption: ContentEncryption::Aes256Cbc,
            transport: Transport::Post,
            common_name: "sealed-device-two",
            transaction_id: "sealed-transaction-two",
        },
        ContentEncryptionRow {
            name: "the device chose the advertised AES-128-CBC and sent it on the GET form",
            content_encryption: ContentEncryption::Aes128Cbc,
            transport: Transport::Get,
            common_name: "sealed-device-three",
            transaction_id: "sealed-transaction-three",
        },
        ContentEncryptionRow {
            name: "the device chose AES-256-CBC and sent it on the GET form",
            content_encryption: ContentEncryption::Aes256Cbc,
            transport: Transport::Get,
            common_name: "sealed-device-four-with-a-longer-common-name",
            transaction_id: "sealed-transaction-four",
        },
    ]
}

/// The `pkcsPKIEnvelope` this plane SEALS is sealed under a content-encryption algorithm its
/// own `GetCACaps` advertises a capability for, whatever algorithm the device chose for its
/// request: the capability list is all a device has to decide what it must implement, so an
/// answer under an algorithm no advertised capability names is an enrolment outcome — and an
/// issued certificate — the device cannot read.
#[tokio::test]
async fn an_answer_is_sealed_under_a_content_encryption_algorithm_get_ca_caps_advertises() {
    let region = "ca-central-1";
    let emulator = Emulator::new();
    let (ca_arn, ca_certificate) = emulator
        .active_private_ca(region, "scep-content-encryption-root")
        .await;
    let authority_certificate = certificate_of_pem(&ca_certificate, "the fixture");
    let (connector_arn, endpoint) = emulator.active_connector(region, &ca_arn).await;

    // What this plane itself says it can do, read the way a device reads it before deciding
    // what to implement.
    let capabilities = emulator
        .fetch("GET", &format!("{endpoint}?operation=GetCACaps"), Vec::new())
        .await;
    assert_eq!(
        capabilities.status, 200,
        "expected 200 from GetCACaps, got {} / {:?}",
        capabilities.status,
        String::from_utf8_lossy(&capabilities.body)
    );
    let body = String::from_utf8(capabilities.body.clone())
        .expect("RFC 8894 section 3.5.2 states the capabilities as plain text");
    let advertised: Vec<&str> = body.lines().filter(|line| !line.is_empty()).collect();
    let advertised_algorithms: Vec<ObjectIdentifier> = CONTENT_ENCRYPTION_CAPABILITIES
        .iter()
        .filter(|(capability, _algorithm)| advertised.contains(capability))
        .map(|(_capability, algorithm)| *algorithm)
        .collect();
    assert!(
        !advertised_algorithms.is_empty(),
        "a plane that seals an answer advertises a capability for the algorithm it seals it \
         under, got {advertised:?}"
    );

    for row in content_encryption_rows() {
        let case = row.name;
        let password = emulator.challenge_password(region, &connector_arn).await;
        let device = Device::new(row.common_name);
        let enrolment = pki_message(
            &device,
            &authority_certificate,
            &device.certification_request(Some(&password)),
            MESSAGE_TYPE_PKCS_REQ,
            row.transaction_id,
            row.content_encryption,
        );
        let answer = send(&emulator, &endpoint, &enrolment, row.transport).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from an authenticated enrolment, got {} / {:?}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );

        let cert_rep = read_cert_rep(&answer.body, &device, &authority_certificate, case);
        assert_eq!(
            cert_rep.pki_status, PKI_STATUS_SUCCESS,
            "case {case:?}: expected a CertRep reporting SUCCESS, got {:?} / {:?}",
            cert_rep.pki_status, cert_rep.fail_info
        );
        let sealed_under = cert_rep.content_encryption.unwrap_or_else(|| {
            panic!("case {case:?}: expected a SUCCESS to enclose a pkcsPKIEnvelope")
        });
        assert!(
            advertised_algorithms.contains(&sealed_under),
            "case {case:?}: expected the answer sealed under one of the advertised \
             {advertised_algorithms:?}, got {sealed_under:?}"
        );
        // A capability this plane does NOT advertise promises a device nothing, so no answer
        // of this plane may be sealed under the algorithm that capability states.
        for (capability, algorithm) in CONTENT_ENCRYPTION_CAPABILITIES {
            if !advertised.contains(capability) {
                assert_ne!(
                    &sealed_under, algorithm,
                    "case {case:?}: {capability:?} is not advertised, so no answer is sealed \
                     under {algorithm:?}"
                );
            }
        }
        // And the device really did open it: the certificates were read out of that envelope
        // with the cipher the advertised algorithm names.
        assert!(
            cert_rep.certificates.iter().any(|certificate| {
                certificate.tbs_certificate.subject.to_string() == device.subject.to_string()
            }),
            "case {case:?}: expected the device to open the answer and find the certificate \
             issued for {:?}, got {:?}",
            device.subject.to_string(),
            cert_rep
                .certificates
                .iter()
                .map(|certificate| certificate.tbs_certificate.subject.to_string())
                .collect::<Vec<String>>()
        );
    }
}
