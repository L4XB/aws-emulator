// SPDX-License-Identifier: CC0-1.0

//! The CERTIFICATE BUNDLE an enclave certificate association uploads, where Amazon S3 owns it.
//!
//! "When the IAM role is associated with the ACM certificate, the certificate, certificate
//! chain, and encrypted private key are placed in an Amazon S3 location that only the
//! associated IAM role can access" (`AssociateEnclaveCertificateIamRole`), and that location is
//! what the call answers — "the name of the Amazon S3 bucket to which the certificate was
//! uploaded" and "the Amazon S3 object key where the certificate, certificate chain, and
//! encrypted private key bundle are stored"
//! (`AssociateEnclaveCertificateIamRoleResult$CertificateS3BucketName` / `$CertificateS3ObjectKey`).
//! So the rules under test are
//!
//! 1. THE NAMES THE ASSOCIATION ANSWERS RESOLVE WHERE THE SERVICE THAT OWNS THEM HOLDS THEM:
//!    Amazon S3's own `GetObject` on the reported bucket and key answers HTTP 200, and serves a
//!    bundle holding the certificate material Certificate Manager hands out for that
//!    certificate — read back through the services that OWN the object and the certificate
//!    rather than out of EC2's state — and the same names `GetAssociatedEnclaveCertificateIamRoles`
//!    repeats resolve to that same object.
//! 2. A DISASSOCIATION TAKES THE BUNDLE WITH IT: "disassociating an IAM role from an ACM
//!    certificate removes the Amazon S3 object that contains the certificate, certificate chain,
//!    and encrypted private key from the Amazon S3 bucket"
//!    (`DisassociateEnclaveCertificateIamRole`) — that one object goes and every other role's
//!    bundle stays.
//!
//! All three services are mounted on ONE shared engine, exactly as the assembled emulator
//! mounts them, so the certificate is imported through Certificate Manager's own wire and the
//! bundle is read back from the state Amazon S3 serves its own reads from.
//!
//! The rows differ along what the rule generalises over: the Region the association is made in
//! (which is the Region the bucket is created in), whether the certificate was imported with a
//! chain of trust of its own, the form of the role's name, and how many roles one certificate's
//! bundle is uploaded for.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_acm_certificatemanager as acm;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_s3_amazons3 as s3;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code};
use super::wire::param;

/// The member the bundle document carries the PEM certificate under, and the one it carries
/// the PEM chain of trust under.
const BUNDLE_CERTIFICATE: &str = "certificate";
const BUNDLE_CERTIFICATE_CHAIN: &str = "certificateChain";

/// EC2, Certificate Manager and Amazon S3 over ONE shared engine, exactly as the assembled
/// router mounts them: the certificate is that service's resource, and the bucket the bundle is
/// uploaded into and the object in it are that other service's.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere.
        router.set_request_authentication(false);
        router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(acm::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(s3::EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    /// The SigV4 `Authorization` whose credential scope names `service` in `region`, which is
    /// what routes the request and names the Region it is answered for. The signature is never
    /// checked.
    fn authorization(service: &str, region: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{region}/{service}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=00"
        )
    }

    /// One of EC2's own ec2Query actions, signed for `region`.
    async fn ec2_call(
        &self,
        region: &str,
        action: &str,
        params: &[(String, String)],
    ) -> (u16, String) {
        super::ec2_query::call(&self.router, region, action, params).await
    }

    /// One of EC2's own actions, requiring a 200, and the body it answered.
    async fn ec2_ok(
        &self,
        case: &str,
        region: &str,
        action: &str,
        params: &[(String, String)],
    ) -> String {
        let (status, body) = self.ec2_call(region, action, params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
        );
        body
    }

    /// One `awsJson1_1` call into Certificate Manager in `region`, as its status and body.
    async fn acm_call(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(format!("https://acm.{region}.amazonaws.com/"))
            .header("host", format!("acm.{region}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("CertificateManager.{operation}"))
            .header("authorization", Self::authorization("acm", region))
            .body(Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed certificate request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = ::serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// One Amazon S3 REST call in `region`, path style: the status and the body.
    async fn s3_call(&self, region: &str, method: &str, path: &str) -> (u16, String) {
        let request = ::http::Request::builder()
            .method(method)
            .uri(path.to_string())
            .header("host", format!("s3.{region}.amazonaws.com"))
            .header("authorization", Self::authorization("s3", region))
            .body(Bytes::new())
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(response.body()).to_string();
        (status, body)
    }

    /// `GetObject` of `bucket`/`object_key`, asked of the service that OWNS the object.
    async fn object(&self, region: &str, bucket: &str, object_key: &str) -> (u16, String) {
        self.s3_call(region, "GET", &format!("/{bucket}/{object_key}"))
            .await
    }

    /// Import a real certificate into Certificate Manager through its OWN `ImportCertificate`,
    /// answering the ARN that service minted — so the bundle's content is material the owning
    /// service holds rather than material this suite made up.
    ///
    /// With `chain`, the leaf is ISSUED by the authority offered as its chain of trust;
    /// without, the certificate is its own issuer and the import carries no chain at all.
    async fn imported_certificate(&self, region: &str, common_name: &str, chain: bool) -> String {
        let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("a key pair");
        let mut request = json!({ "PrivateKey": blob(&key.serialize_pem()) });
        let certificate = if chain {
            let authority_key =
                rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("a key pair");
            let authority = certificate_params(&format!("ca.{common_name}"), true)
                .self_signed(&authority_key)
                .expect("a certificate authority");
            request["CertificateChain"] = blob(&authority.pem());
            certificate_params(common_name, false)
                .signed_by(&key, &authority, &authority_key)
                .expect("a certificate the authority signed")
                .pem()
        } else {
            certificate_params(common_name, false)
                .self_signed(&key)
                .expect("a self-signed certificate")
                .pem()
        };
        request["Certificate"] = blob(&certificate);
        let (status, body) = self.acm_call(region, "ImportCertificate", &request).await;
        assert_eq!(
            status, 200,
            "setup: ImportCertificate must answer 200, got {status} with body {body}"
        );
        body["CertificateArn"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: no CertificateArn in {body}"))
            .to_string()
    }

    /// The material Certificate Manager hands out for `certificate_arn`, through its own
    /// `GetCertificate`: the certificate and the chain of trust it is served with.
    async fn handed_out_material(&self, region: &str, certificate_arn: &str) -> (String, String) {
        let (status, body) = self
            .acm_call(
                region,
                "GetCertificate",
                &json!({ "CertificateArn": certificate_arn }),
            )
            .await;
        assert_eq!(
            status, 200,
            "setup: GetCertificate must answer 200, got {status} with body {body}"
        );
        let text = |member: &str| {
            body[member]
                .as_str()
                .unwrap_or_else(|| panic!("setup: no {member} in {body}"))
                .to_string()
        };
        (text("Certificate"), text("CertificateChain"))
    }

    /// Associate `role_arn` with `certificate_arn` in `region`, answering the bucket and the
    /// object key the call reported the bundle at.
    async fn associate(
        &self,
        case: &str,
        region: &str,
        certificate_arn: &str,
        role_arn: &str,
    ) -> (String, String) {
        let body = self
            .ec2_ok(
                case,
                region,
                "AssociateEnclaveCertificateIamRole",
                &[
                    param("CertificateArn", certificate_arn),
                    param("RoleArn", role_arn),
                ],
            )
            .await;
        let value = |name: &str| {
            element(&body, name)
                .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
        };
        (
            value("certificateS3BucketName"),
            value("certificateS3ObjectKey"),
        )
    }

    /// Disassociate `role_arn` from `certificate_arn` in `region`.
    async fn disassociate(&self, case: &str, region: &str, certificate_arn: &str, role_arn: &str) {
        let body = self
            .ec2_ok(
                case,
                region,
                "DisassociateEnclaveCertificateIamRole",
                &[
                    param("CertificateArn", certificate_arn),
                    param("RoleArn", role_arn),
                ],
            )
            .await;
        assert_eq!(
            element(&body, "return").as_deref(),
            Some("true"),
            "case {case:?}: expected the disassociation to answer true, got {body}"
        );
    }
}

/// A PEM body as the base64 a blob member carries on the wire.
fn blob(pem: &str) -> Value {
    json!(::aws_smithy_types::base64::encode(pem.as_bytes()))
}

/// The parameters of a certificate for `common_name`, inside a validity window open across any
/// instant this suite runs at — so the import is inside the certificate's validity period —
/// asserting `BasicConstraints` ca=true when `ca`.
fn certificate_params(common_name: &str, ca: bool) -> rcgen::CertificateParams {
    let mut params =
        rcgen::CertificateParams::new(vec![common_name.to_string()]).expect("certificate params");
    let mut subject = rcgen::DistinguishedName::new();
    subject.push(rcgen::DnType::CommonName, common_name);
    params.distinguished_name = subject;
    params.not_before = rcgen::date_time_ymd(2020, 1, 1);
    params.not_after = rcgen::date_time_ymd(2100, 1, 1);
    params.is_ca = if ca {
        rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained)
    } else {
        rcgen::IsCa::ExplicitNoCa
    };
    params
}

/// An IAM role ARN of this account under `name`, which may carry a path.
fn role_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{account}:role/{name}",
        account = engine::emulator_account_id()
    )
}

/// The bundle Amazon S3 serves at `bucket`/`object_key`, requiring the read to be SERVED and
/// the bytes to be the JSON document a reader of a bundle is handed.
async fn served_bundle(
    emulator: &Emulator,
    case: &str,
    region: &str,
    bucket: &str,
    object_key: &str,
) -> Value {
    let (status, served) = emulator.object(region, bucket, object_key).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetObject({bucket}/{object_key}) must answer 200, got {status} with \
         {served}"
    );
    ::serde_json::from_str(&served).unwrap_or_else(|error| {
        panic!("case {case:?}: the bundle must be a JSON document ({error}): {served}")
    })
}

/// RULE 1: the bucket and the key the association answers name an object Amazon S3 really
/// serves, and that object holds the certificate material Certificate Manager hands out for the
/// certificate the association is about.
///
/// The rows span the Region the association is made in, whether the certificate carries a chain
/// of trust of its own, and the form of the role's name — so no row is the specification.
#[tokio::test]
async fn the_association_uploads_the_bundle_the_names_it_answers_resolve_to() {
    let emulator = Emulator::new();

    // (case, the Region, whether the certificate was imported with a chain, the role's name)
    let rows: &[(&str, &str, bool, &str)] = &[
        (
            "a certificate with a chain of trust",
            "us-east-1",
            true,
            "enclave-certificate-role",
        ),
        (
            "a certificate the account imported without one",
            "us-east-1",
            false,
            "enclave-no-chain-role",
        ),
        (
            "an association made in another Region",
            "us-west-2",
            true,
            "enclave-west-role",
        ),
        (
            "a role carrying a path",
            "us-east-1",
            true,
            "enclaves/production/enclave-path-role",
        ),
    ];

    for (case, region, with_chain, role_name) in rows {
        let certificate_arn = emulator
            .imported_certificate(region, &format!("{role_name}.example.com"), *with_chain)
            .await;
        let role = role_arn(role_name);
        let (bucket, object_key) = emulator
            .associate(case, region, &certificate_arn, &role)
            .await;
        assert_eq!(
            object_key,
            format!("{role}/{certificate_arn}"),
            "case {case:?}: expected the object key role_arn/certificate_arn, got {object_key:?}"
        );

        // The object, asked of the service that OWNS it...
        let bundle = served_bundle(&emulator, case, region, &bucket, &object_key).await;
        // ...holding the material asked of the service that OWNS the certificate.
        let (certificate, chain) = emulator.handed_out_material(region, &certificate_arn).await;
        assert_eq!(
            bundle[BUNDLE_CERTIFICATE].as_str(),
            Some(certificate.as_str()),
            "case {case:?}: the bundle must hold the certificate ACM hands out, got {bundle}"
        );
        assert_eq!(
            bundle[BUNDLE_CERTIFICATE_CHAIN].as_str(),
            Some(chain.as_str()),
            "case {case:?}: the bundle must hold the chain of trust ACM hands out, got {bundle}"
        );

        // The names the REPORT of the association repeats resolve to that same object.
        let reported = emulator
            .ec2_ok(
                case,
                region,
                "GetAssociatedEnclaveCertificateIamRoles",
                &[param("CertificateArn", &certificate_arn)],
            )
            .await;
        let reported_bucket = element(&reported, "certificateS3BucketName");
        let reported_key = element(&reported, "certificateS3ObjectKey");
        assert_eq!(
            (reported_bucket.as_deref(), reported_key.as_deref()),
            (Some(bucket.as_str()), Some(object_key.as_str())),
            "case {case:?}: expected the report to name the bundle the association answered, \
             got {reported}"
        );
        let (status, served) = emulator
            .object(
                region,
                &reported_bucket.unwrap_or_default(),
                &reported_key.unwrap_or_default(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the names the report repeats must resolve too, got {status} with \
             {served}"
        );
    }
}

/// RULE 2: a disassociation removes the bundle object of the pair it names, and leaves every
/// other role's bundle of the same certificate where it is.
///
/// One certificate, several roles: each role's bundle is its own object, because the key is the
/// pair.
#[tokio::test]
async fn a_disassociation_removes_only_the_bundle_of_the_pair_it_names() {
    let emulator = Emulator::new();
    let case = "three roles of one certificate";
    let region = "us-east-1";
    let certificate_arn = emulator
        .imported_certificate(region, "enclave-bundle.example.com", true)
        .await;

    let roles: Vec<String> = ["reader-one", "reader-two", "readers/reader-three"]
        .iter()
        .map(|name| role_arn(name))
        .collect();
    let mut bundles: Vec<(String, String)> = Vec::new();
    for role in &roles {
        let located = emulator.associate(case, region, &certificate_arn, role).await;
        // Every role's bundle is an object of its own, and each is really there.
        served_bundle(&emulator, case, region, &located.0, &located.1).await;
        bundles.push(located);
    }

    // The middle role goes...
    emulator
        .disassociate(case, region, &certificate_arn, &roles[1])
        .await;
    let (bucket, object_key) = bundles[1].clone();
    let (status, body) = emulator.object(region, &bucket, &object_key).await;
    assert_ne!(
        status, 200,
        "case {case:?}: the disassociated role's bundle must be gone, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchKey",
        "case {case:?}: expected the object store to answer that the object is gone, got {body}"
    );

    // ...and the bundles of the roles that are still associated stay.
    for index in [0, 2] {
        let (bucket, object_key) = bundles[index].clone();
        let bundle = served_bundle(&emulator, case, region, &bucket, &object_key).await;
        assert!(
            bundle[BUNDLE_CERTIFICATE].is_string(),
            "case {case:?}: the bundle of {} must still hold the certificate, got {bundle}",
            roles[index]
        );
    }
}
