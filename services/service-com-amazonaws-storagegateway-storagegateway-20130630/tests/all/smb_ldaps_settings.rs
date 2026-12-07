// SPDX-License-Identifier: CC0-1.0

//! `UpdateSMBLdapsSettings` and the reading that reports what it stored, end to end over
//! HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: an S3 file gateway stores the LDAP transport of its last successful
//! update and the CA certificate bundle it last accepted, `DescribeSMBSettings` computes
//! what it reports of them from that record (the transport, and one entry per stored
//! certificate carrying the names and the expiry read off the certificate itself — never
//! its contents), the bundle is replace-only (a request carrying none keeps the stored one),
//! and a bundle outside what the gateway accepts, or an `LDAPS` transport with no bundle
//! anywhere, is refused under its own `errorCode` with nothing changed.
//!
//! The certificates every case is built from are MINTED here (`rcgen`), so the subject,
//! issuer and expiry a reading reports are a certificate's own rather than a literal this
//! suite holds.
//!
//! The request harness (`emulator`, `call`, `Answer` and the signing constants) is the
//! gateway suite's — see `gateway_nfs_share_lifecycle`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::gateway_nfs_share_lifecycle::{call, emulator, Answer, INVALID_GATEWAY_REQUEST, REGION};

/// `LdapTransport`'s two values (`smithy_query(query="shape",shape="LdapTransport")`).
const LDAP: &str = "LDAP";
const LDAPS: &str = "LDAPS";

/// The gateway types `ActivateGatewayInput$GatewayType` lists. `UpdateSMBLdapsSettings` is
/// "only supported for Amazon S3 file gateways" (`FILE_S3`) and `DescribeSMBSettings` "only
/// supported for file gateways" (`FILE_S3` and `FILE_FSX_SMB`).
const S3_FILE_GATEWAY: &str = "FILE_S3";
const FSX_SMB_FILE_GATEWAY: &str = "FILE_FSX_SMB";
const NON_FILE_GATEWAYS: &[&str] = &["STORED", "CACHED", "VTL"];

/// How many certificates one bundle may carry:
/// `UpdateSMBLdapsSettingsInput$LdapsCaCertificateBundle` documents "Specify 1 to 10 X.509
/// certificates", and `SMBLdapsCertificateInfoList` is modelled `@length(max: 10)`.
const MAX_CERTIFICATES: usize = 10;

/// The `error.errorCode` values `UpdateSMBLdapsSettings` documents for a bundle it will not
/// store, spelled out here rather than imported so wording the implementation changes fails
/// this suite.
const LDAPS_CERTIFICATE_INVALID: &str = "LdapsCertificateInvalid";
const LDAPS_CERTIFICATE_EXPIRED: &str = "LdapsCertificateExpired";
const LDAPS_CERTIFICATE_NOT_FOUND: &str = "LdapsCertificateNotFound";

/// The `errorCode` for a gateway ARN that names no activated gateway, and for an operation
/// addressed to a gateway it does not apply to.
const GATEWAY_NOT_FOUND: &str = "GatewayNotFound";
const NOT_SUPPORTED: &str = "NotSupported";

/// A gateway ARN of the right shape that no activation ever minted.
const NEVER_ACTIVATED_GATEWAY: &str =
    "arn:aws:storagegateway:eu-west-1:000000000000:gateway/sgw-DEADBEEF";

/// One certificate authority: the certificate and the key that signs with it.
struct Authority {
    certificate: ::rcgen::Certificate,
    key: ::rcgen::KeyPair,
}

/// A self-signed authority with `common_name`, valid from 1 January `from` to 1 January
/// `to`.
fn authority(common_name: &str, from: i32, to: i32) -> Authority {
    let key = ::rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(::rcgen::DnType::CommonName, common_name);
    params.distinguished_name = subject;
    params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
    params.not_before = ::rcgen::date_time_ymd(from, 1, 1);
    params.not_after = ::rcgen::date_time_ymd(to, 1, 1);
    let certificate = params.self_signed(&key).expect("a self-signed authority");
    Authority { certificate, key }
}

/// An intermediate authority with `common_name`, issued BY `issuer`, so a reading's
/// `Issuer` is a different name from its `CommonName`.
fn intermediate(common_name: &str, from: i32, to: i32, issuer: &Authority) -> String {
    let key = ::rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        ::rcgen::CertificateParams::new(Vec::<String>::new()).expect("certificate parameters");
    let mut subject = ::rcgen::DistinguishedName::new();
    subject.push(::rcgen::DnType::CommonName, common_name);
    params.distinguished_name = subject;
    params.is_ca = ::rcgen::IsCa::Ca(::rcgen::BasicConstraints::Unconstrained);
    params.not_before = ::rcgen::date_time_ymd(from, 1, 1);
    params.not_after = ::rcgen::date_time_ymd(to, 1, 1);
    params
        .signed_by(&key, &issuer.certificate, &issuer.key)
        .expect("an issued intermediate")
        .pem()
}

/// The PEM of a self-signed authority.
fn authority_pem(common_name: &str, from: i32, to: i32) -> String {
    authority(common_name, from, to).certificate.pem()
}

/// The epoch second 1 January `year` names — the instant a certificate minted here expires
/// at, read back from the same calendar the mint used rather than from the emulator.
fn year_start(year: i32) -> f64 {
    ::rcgen::date_time_ymd(year, 1, 1).unix_timestamp() as f64
}

/// Activate one gateway of `gateway_type` and answer its ARN.
async fn activate(router: &MultiServiceRouter, name: &str, gateway_type: &str) -> String {
    let answer = call(
        router,
        "ActivateGateway",
        json!({
            "ActivationKey": format!("activation-key-{name}"),
            "GatewayName": name,
            "GatewayTimezone": "GMT",
            "GatewayRegion": REGION,
            "GatewayType": gateway_type,
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name}/{gateway_type}: expected HTTP 200 from ActivateGateway, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("GatewayARN")
}

/// An S3 file gateway, the only kind `UpdateSMBLdapsSettings` serves.
async fn file_gateway(router: &MultiServiceRouter, name: &str) -> String {
    activate(router, name, S3_FILE_GATEWAY).await
}

/// One `UpdateSMBLdapsSettings` request: the transport, and the bundle when the case
/// carries one.
fn update_request(gateway_arn: &str, transport: &str, bundle: Option<&str>) -> Value {
    let mut request = json!({ "GatewayARN": gateway_arn, "Transport": transport });
    if let Some(bundle) = bundle {
        request["LdapsCaCertificateBundle"] = json!(bundle);
    }
    request
}

/// Call `UpdateSMBLdapsSettings`.
async fn update(
    router: &MultiServiceRouter,
    gateway_arn: &str,
    transport: &str,
    bundle: Option<&str>,
) -> Answer {
    call(
        router,
        "UpdateSMBLdapsSettings",
        update_request(gateway_arn, transport, bundle),
    )
    .await
}

/// Call `UpdateSMBLdapsSettings` and require it to succeed, answering the `GatewayARN` it
/// reports.
async fn update_ok(
    router: &MultiServiceRouter,
    case: &str,
    gateway_arn: &str,
    transport: &str,
    bundle: Option<&str>,
) -> String {
    let answer = update(router, gateway_arn, transport, bundle).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 from UpdateSMBLdapsSettings, got {} with {:?}",
        answer.status, answer.body
    );
    answer.string("GatewayARN")
}

/// The whole `DescribeSMBSettings` answer for `gateway_arn`, which must succeed.
async fn describe(router: &MultiServiceRouter, case: &str, gateway_arn: &str) -> Answer {
    let answer = call(
        router,
        "DescribeSMBSettings",
        json!({ "GatewayARN": gateway_arn }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected HTTP 200 from DescribeSMBSettings, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// The `SMBLdapsSettings` member of that answer.
async fn ldaps_settings(router: &MultiServiceRouter, case: &str, gateway_arn: &str) -> Value {
    let answer = describe(router, case, gateway_arn).await;
    let settings = answer.body["SMBLdapsSettings"].clone();
    assert!(
        settings.is_object(),
        "case {case}: DescribeSMBSettings must report an SMBLdapsSettings object, got {:?}",
        answer.body
    );
    settings
}

/// The `Transport` and the `Certificates` entries a reading reports (an absent list is
/// `None`, which is not the same as an empty one).
async fn reported(
    router: &MultiServiceRouter,
    case: &str,
    gateway_arn: &str,
) -> (String, Option<Vec<Value>>) {
    let settings = ldaps_settings(router, case, gateway_arn).await;
    let transport = settings["Transport"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let certificates = settings
        .get("Certificates")
        .and_then(|list| list.as_array().cloned());
    (transport, certificates)
}

/// The `CommonName` of every reported certificate, in the order they are reported.
fn common_names(certificates: &[Value]) -> Vec<String> {
    certificates
        .iter()
        .map(|entry| {
            entry["CommonName"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One case of the stored-and-reported table: a transport, the certificates the bundle
/// frames, and what a reading must then report for each of them.
struct Stored {
    case: &'static str,
    transport: &'static str,
    bundle: String,
    /// `(CommonName, Issuer, ExpiresAt)` per certificate, in bundle order.
    expected: Vec<(String, String, f64)>,
}

/// The table: the rows differ along everything the rule generalises over — both transport
/// values, one certificate and the published maximum of ten, a self-signed authority and an
/// issued intermediate (whose issuer is another name), several expiries, and a bundle
/// carrying explanatory text around its PEM blocks.
fn stored_cases() -> Vec<Stored> {
    let root = authority("ldaps-root-ca", 2020, 2100);
    let root_pem = root.certificate.pem();
    let issued = intermediate("ldaps-intermediate-ca", 2020, 2099, &root);

    let mut ten = String::new();
    let mut ten_expected = Vec::new();
    for index in 0..MAX_CERTIFICATES {
        let name = format!("ldaps-ca-{index}");
        // A different expiry per certificate, so each reported entry must come from ITS
        // own certificate rather than from the first one parsed.
        let expires = 2090 + i32::try_from(index).expect("ten fits in an i32");
        ten.push_str(&authority_pem(&name, 2020, expires));
        ten_expected.push((name.clone(), name, year_start(expires)));
    }

    vec![
        Stored {
            case: "LDAPS with one self-signed authority",
            transport: LDAPS,
            bundle: root_pem.clone(),
            expected: vec![(
                "ldaps-root-ca".to_string(),
                "ldaps-root-ca".to_string(),
                year_start(2100),
            )],
        },
        Stored {
            case: "LDAP with a bundle, which the gateway stores for a later switch",
            transport: LDAP,
            bundle: root_pem.clone(),
            expected: vec![(
                "ldaps-root-ca".to_string(),
                "ldaps-root-ca".to_string(),
                year_start(2100),
            )],
        },
        Stored {
            case: "LDAPS with an authority and the intermediate it issued",
            transport: LDAPS,
            bundle: format!("{root_pem}{issued}"),
            expected: vec![
                (
                    "ldaps-root-ca".to_string(),
                    "ldaps-root-ca".to_string(),
                    year_start(2100),
                ),
                (
                    "ldaps-intermediate-ca".to_string(),
                    "ldaps-root-ca".to_string(),
                    year_start(2099),
                ),
            ],
        },
        Stored {
            case: "LDAPS with ten certificates, the published maximum",
            transport: LDAPS,
            bundle: ten,
            expected: ten_expected,
        },
        Stored {
            case: "LDAPS with explanatory text around the PEM block",
            transport: LDAPS,
            bundle: format!(
                "Bag Attributes\n    friendlyName: ldaps-framed-ca\n{}trailing notes\n",
                authority_pem("ldaps-framed-ca", 2020, 2098)
            ),
            expected: vec![(
                "ldaps-framed-ca".to_string(),
                "ldaps-framed-ca".to_string(),
                year_start(2098),
            )],
        },
    ]
}

/// What an update stored is what a reading reports: the transport, and one entry per
/// certificate carrying the names and the expiry read off that certificate.
#[tokio::test]
async fn an_update_stores_the_transport_and_the_bundle_a_reading_reports() {
    let router = emulator();

    for (index, case) in stored_cases().into_iter().enumerate() {
        let Stored {
            case,
            transport,
            bundle,
            expected,
        } = case;
        // A fresh gateway per row, so a row stands on its own update alone.
        let gateway = file_gateway(&router, &format!("ldaps-gateway-{index}")).await;

        let answered = update_ok(&router, case, &gateway, transport, Some(&bundle)).await;
        assert_eq!(
            answered, gateway,
            "case {case}: UpdateSMBLdapsSettings must answer the gateway it updated, got \
             {answered:?}"
        );

        let (reported_transport, certificates) = reported(&router, case, &gateway).await;
        assert_eq!(
            reported_transport, transport,
            "case {case}: expected Transport {transport:?}, got {reported_transport:?}"
        );
        let certificates = certificates.unwrap_or_else(|| {
            panic!("case {case}: a stored bundle must be reported as a Certificates list")
        });
        assert_eq!(
            certificates.len(),
            expected.len(),
            "case {case}: expected {} certificates, got {certificates:?}",
            expected.len()
        );
        for (entry, (common_name, issuer, expires_at)) in certificates.iter().zip(&expected) {
            assert_eq!(
                entry["CommonName"].as_str(),
                Some(common_name.as_str()),
                "case {case}: expected CommonName {common_name:?}, got {entry:?}"
            );
            assert_eq!(
                entry["Issuer"].as_str(),
                Some(issuer.as_str()),
                "case {case}: expected Issuer {issuer:?}, got {entry:?}"
            );
            assert_eq!(
                entry["ExpiresAt"].as_f64(),
                Some(*expires_at),
                "case {case}: expected ExpiresAt {expires_at}, got {entry:?}"
            );
        }

        // "All certificates in one bundle have the same value" — the instant the gateway
        // accepted the bundle, which is the gateway's and not the certificate's.
        let imported: Vec<Option<f64>> = certificates
            .iter()
            .map(|entry| entry["ImportedAt"].as_f64())
            .collect();
        assert!(
            imported.iter().all(|at| at.is_some()) && imported.windows(2).all(|pair| pair[0] == pair[1]),
            "case {case}: every certificate of one bundle must carry the same ImportedAt, \
             got {imported:?}"
        );
        assert!(
            imported[0] != Some(expected[0].2),
            "case {case}: ImportedAt must be when the gateway accepted the bundle, not the \
             certificate's expiry, got {imported:?}"
        );

        // "The certificate contents are never returned."
        let rendered = describe(&router, case, &gateway).await.body.to_string();
        assert!(
            !rendered.contains("BEGIN CERTIFICATE") && !rendered.contains(base64_body(&bundle)),
            "case {case}: a reading must carry no certificate contents, got {rendered:?}"
        );
    }
}

/// The longest base64 line of the first PEM block in `bundle` — a fragment of the
/// certificate's own contents, which no answer may carry.
fn base64_body(bundle: &str) -> &str {
    bundle
        .lines()
        .filter(|line| !line.starts_with('-'))
        .max_by_key(|line| line.len())
        .unwrap_or("")
}

/// A gateway nothing has updated reports the two documented defaults, and the Active
/// Directory membership it does not have.
#[tokio::test]
async fn a_gateway_nothing_updated_reports_the_documented_defaults() {
    let router = emulator();

    // Both file gateway types: `DescribeSMBSettings` is "only supported for file gateways".
    for gateway_type in [S3_FILE_GATEWAY, FSX_SMB_FILE_GATEWAY] {
        let gateway = activate(&router, &format!("fresh-{gateway_type}"), gateway_type).await;
        let answer = describe(&router, gateway_type, &gateway).await;
        assert_eq!(
            answer.string("GatewayARN"),
            gateway,
            "case {gateway_type}: DescribeSMBSettings must answer the gateway it read, got {:?}",
            answer.body
        );
        let settings = &answer.body["SMBLdapsSettings"];
        assert_eq!(
            settings["Transport"].as_str(),
            Some(LDAP),
            "case {gateway_type}: a gateway whose transport was never set reports {LDAP}, got \
             {settings:?}"
        );
        assert!(
            settings.get("Certificates").is_none(),
            "case {gateway_type}: a gateway with no stored bundle reports no Certificates \
             list, got {settings:?}"
        );
        // "DETACHED: Indicates that gateway is not joined to a domain", and no domain name
        // to report for a membership it does not have.
        assert_eq!(
            answer.body["ActiveDirectoryStatus"].as_str(),
            Some("DETACHED"),
            "case {gateway_type}: expected DETACHED, got {:?}",
            answer.body
        );
        assert!(
            answer.body.get("DomainName").is_none(),
            "case {gateway_type}: a gateway joined to no domain reports no DomainName, got {:?}",
            answer.body
        );
    }

    // "This value is true if a password for the guest user smbguest is set, otherwise
    // false" — none is — and the member is "Only supported for S3 File Gateways".
    let s3 = activate(&router, "guest-password-s3", S3_FILE_GATEWAY).await;
    let fsx = activate(&router, "guest-password-fsx", FSX_SMB_FILE_GATEWAY).await;
    assert_eq!(
        describe(&router, S3_FILE_GATEWAY, &s3).await.body["SMBGuestPasswordSet"].as_bool(),
        Some(false),
        "case {S3_FILE_GATEWAY}: a gateway with no guest password reports false"
    );
    assert!(
        describe(&router, FSX_SMB_FILE_GATEWAY, &fsx)
            .await
            .body
            .get("SMBGuestPasswordSet")
            .is_none(),
        "case {FSX_SMB_FILE_GATEWAY}: the member is only supported for S3 File Gateways"
    );
}

/// The bundle is replace-only: a request carrying one replaces it, a request carrying none
/// keeps it — through a switch to `LDAP` and back.
#[tokio::test]
async fn the_stored_bundle_is_replaced_only_by_a_request_that_carries_one() {
    let router = emulator();
    let gateway = file_gateway(&router, "replace-only").await;
    let first = authority_pem("first-root-ca", 2020, 2100);
    let second = authority_pem("second-root-ca", 2020, 2097);

    update_ok(&router, "the first bundle", &gateway, LDAPS, Some(&first)).await;
    let (transport, certificates) = reported(&router, "the first bundle", &gateway).await;
    assert_eq!(transport, LDAPS, "case the first bundle: expected {LDAPS}");
    assert_eq!(
        common_names(&certificates.unwrap_or_default()),
        vec!["first-root-ca".to_string()],
        "case the first bundle: the stored bundle is the one the update carried"
    );

    // "Switching the transport to LDAP keeps the stored bundle."
    update_ok(&router, "a switch to LDAP", &gateway, LDAP, None).await;
    let (transport, certificates) = reported(&router, "a switch to LDAP", &gateway).await;
    assert_eq!(transport, LDAP, "case a switch to LDAP: expected {LDAP}");
    assert_eq!(
        common_names(&certificates.unwrap_or_default()),
        vec!["first-root-ca".to_string()],
        "case a switch to LDAP: the stored bundle is kept"
    );

    // "You can call ... LDAPS later without supplying it again": the stored bundle is what
    // the switch back stands on.
    update_ok(&router, "a switch back to LDAPS", &gateway, LDAPS, None).await;
    let (transport, certificates) = reported(&router, "a switch back to LDAPS", &gateway).await;
    assert_eq!(
        transport, LDAPS,
        "case a switch back to LDAPS: expected {LDAPS}"
    );
    let kept = certificates.unwrap_or_default();
    assert_eq!(
        common_names(&kept),
        vec!["first-root-ca".to_string()],
        "case a switch back to LDAPS: the stored bundle is still the first one"
    );
    let first_imported = kept[0]["ImportedAt"].as_f64();

    // "If you specify LdapsCaCertificateBundle, it replaces the bundle that the gateway
    // stores": the second bundle is the whole stored bundle, not an addition to it.
    update_ok(&router, "a replacement bundle", &gateway, LDAPS, Some(&second)).await;
    let (_, certificates) = reported(&router, "a replacement bundle", &gateway).await;
    let replaced = certificates.unwrap_or_default();
    assert_eq!(
        common_names(&replaced),
        vec!["second-root-ca".to_string()],
        "case a replacement bundle: the stored bundle is replaced, not added to"
    );
    assert!(
        replaced[0]["ImportedAt"].as_f64() >= first_imported,
        "case a replacement bundle: the replacement was accepted no earlier than the bundle \
         it replaced, got {replaced:?}"
    );
}

/// `LDAPS` stands on a bundle: with none in the request and none stored, the update is
/// refused and the gateway is left as it was.
#[tokio::test]
async fn an_update_to_ldaps_with_no_bundle_anywhere_is_refused() {
    let router = emulator();
    let gateway = file_gateway(&router, "ldaps-without-a-bundle").await;

    let answer = update(&router, &gateway, LDAPS, None).await;
    assert_refused(
        &answer,
        "LDAPS with no bundle in the request and none stored",
        LDAPS_CERTIFICATE_NOT_FOUND,
        "You specified LDAPS, but the request has no LdapsCaCertificateBundle and the gateway \
         has none stored.",
    );
    let (transport, certificates) = reported(&router, "the refused update", &gateway).await;
    assert!(
        transport == LDAP && certificates.is_none(),
        "case the refused update: nothing is changed, got {transport:?} and {certificates:?}"
    );

    // `LDAP` needs none of it, and once a bundle is stored the same `LDAPS` request works.
    update_ok(&router, "LDAP with no bundle", &gateway, LDAP, None).await;
    let bundle = authority_pem("late-root-ca", 2020, 2100);
    update_ok(&router, "a bundle at last", &gateway, LDAP, Some(&bundle)).await;
    update_ok(&router, "LDAPS on the stored bundle", &gateway, LDAPS, None).await;
    let (transport, certificates) = reported(&router, "LDAPS on the stored bundle", &gateway).await;
    assert_eq!(
        transport, LDAPS,
        "case LDAPS on the stored bundle: expected {LDAPS}"
    );
    assert_eq!(
        common_names(&certificates.unwrap_or_default()),
        vec!["late-root-ca".to_string()],
        "case LDAPS on the stored bundle: the stored bundle is the one that was supplied"
    );
}

/// Check one refusal: the wire error, the `error.errorCode` a caller branches on, the whole
/// message, and that no part of the (sensitive) bundle's contents is quoted back.
fn assert_refused(answer: &Answer, case: &str, expected_code: &str, expected_message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        INVALID_GATEWAY_REQUEST,
        "case {case}: expected {INVALID_GATEWAY_REQUEST}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.storage_gateway_error_code(),
        expected_code,
        "case {case}: expected error.errorCode {expected_code:?}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.message(),
        expected_message,
        "case {case}: expected message {expected_message:?}, got {:?}",
        answer.message()
    );
    assert!(
        !answer.message().contains("-----"),
        "case {case}: the message must quote no part of the certificate material, got {:?}",
        answer.message()
    );
}

/// One refusal case: the transport and bundle submitted, and the refusal it earns.
struct Refusal {
    case: &'static str,
    transport: &'static str,
    bundle: String,
    code: &'static str,
    message: String,
}

/// The table: one row per condition the two documented certificate `errorCode` values name
/// — framing, block kind, count, parseability and expiry — plus a bad bundle submitted with
/// each transport, because a bundle is validated whichever transport it arrives with.
fn refusal_cases() -> Vec<Refusal> {
    let valid = authority_pem("still-valid-ca", 2020, 2100);
    let expired = authority_pem("expired-ca", 2020, 2021);

    let mut eleven = String::new();
    for index in 0..=MAX_CERTIFICATES {
        eleven.push_str(&authority_pem(&format!("too-many-{index}"), 2020, 2100));
    }

    let expired_message = "At least one certificate in LdapsCaCertificateBundle has expired.";
    vec![
        Refusal {
            case: "one certificate past its expiry",
            transport: LDAPS,
            bundle: expired.clone(),
            code: LDAPS_CERTIFICATE_EXPIRED,
            message: expired_message.to_string(),
        },
        Refusal {
            case: "a valid certificate beside an expired one",
            transport: LDAPS,
            bundle: format!("{valid}{expired}"),
            code: LDAPS_CERTIFICATE_EXPIRED,
            message: expired_message.to_string(),
        },
        Refusal {
            case: "an expired certificate submitted with LDAP",
            transport: LDAP,
            bundle: expired.clone(),
            code: LDAPS_CERTIFICATE_EXPIRED,
            message: expired_message.to_string(),
        },
        Refusal {
            case: "eleven certificates, one past the maximum",
            transport: LDAPS,
            bundle: eleven,
            code: LDAPS_CERTIFICATE_INVALID,
            message: format!(
                "LdapsCaCertificateBundle contains {} certificates, more than the maximum of \
                 {MAX_CERTIFICATES}.",
                MAX_CERTIFICATES + 1
            ),
        },
        Refusal {
            case: "a private key beside the certificate",
            transport: LDAPS,
            bundle: format!(
                "{valid}-----BEGIN PRIVATE KEY-----\nQUFBQQ==\n-----END PRIVATE KEY-----\n"
            ),
            code: LDAPS_CERTIFICATE_INVALID,
            message: "LdapsCaCertificateBundle contains a private key, which isn't a certificate."
                .to_string(),
        },
        Refusal {
            case: "a block that is no certificate at all",
            transport: LDAPS,
            bundle: "-----BEGIN CERTIFICATE REQUEST-----\nQUFBQQ==\n-----END CERTIFICATE \
                     REQUEST-----\n"
                .to_string(),
            code: LDAPS_CERTIFICATE_INVALID,
            message: "LdapsCaCertificateBundle contains a CERTIFICATE REQUEST block, which isn't \
                      a certificate."
                .to_string(),
        },
        Refusal {
            case: "text framing nothing",
            transport: LDAPS,
            bundle: "the certificates are in the other file".to_string(),
            code: LDAPS_CERTIFICATE_INVALID,
            message: "LdapsCaCertificateBundle contains no certificate.".to_string(),
        },
        Refusal {
            case: "a block that is never closed",
            transport: LDAPS,
            bundle: valid.replace("-----END CERTIFICATE-----", ""),
            code: LDAPS_CERTIFICATE_INVALID,
            message: "LdapsCaCertificateBundle isn't in PEM format.".to_string(),
        },
        Refusal {
            case: "a certificate block framing something else",
            transport: LDAPS,
            bundle: "-----BEGIN CERTIFICATE-----\nQUFBQQ==\n-----END CERTIFICATE-----\n"
                .to_string(),
            code: LDAPS_CERTIFICATE_INVALID,
            message: "LdapsCaCertificateBundle contains a certificate that can't be parsed."
                .to_string(),
        },
    ]
}

/// Every refusal names its own `errorCode`, and leaves the gateway's stored settings exactly
/// as they were: "Nothing is changed."
#[tokio::test]
async fn a_bundle_the_gateway_cannot_store_is_refused_and_changes_nothing() {
    let router = emulator();
    let gateway = file_gateway(&router, "refusing-bundles").await;
    let kept = authority_pem("kept-root-ca", 2020, 2100);
    update_ok(&router, "the bundle that stays", &gateway, LDAPS, Some(&kept)).await;
    let (_, before) = reported(&router, "the bundle that stays", &gateway).await;
    let before = before.unwrap_or_default();

    for case in refusal_cases() {
        let Refusal {
            case,
            transport,
            bundle,
            code,
            message,
        } = case;
        let answer = update(&router, &gateway, transport, Some(&bundle)).await;
        assert_refused(&answer, case, code, &message);

        let (reported_transport, certificates) = reported(&router, case, &gateway).await;
        assert_eq!(
            reported_transport, LDAPS,
            "case {case}: a refused update must leave the transport alone"
        );
        assert_eq!(
            common_names(&certificates.clone().unwrap_or_default()),
            common_names(&before),
            "case {case}: a refused update must leave the stored bundle alone, got \
             {certificates:?}"
        );
    }
}

/// The wire error code a refusal taken BEFORE any handler runs carries, and the fixed half
/// of the sentence this service words it with. Both spelled out here rather than imported,
/// so a change to either fails this test.
const BOUNDARY_REFUSAL: &str = "ValidationException";
const INVALID_INPUT_PREFIX: &str = "The following request fields contain invalid input: ";

/// A request breaking a constraint the model declares on this operation's input is refused
/// before the handler runs, naming the request fields that were wrong — and the gateway's
/// stored settings are untouched.
#[tokio::test]
async fn an_input_outside_what_the_model_declares_is_refused_before_anything_is_stored() {
    let router = emulator();
    let gateway = file_gateway(&router, "modelled-constraints").await;
    let stored = authority_pem("constraints-root-ca", 2020, 2100);
    update_ok(&router, "the bundle that stays", &gateway, LDAPS, Some(&stored)).await;

    // The rows differ along the constraint classes the model declares on this input: a
    // value no enum admits, a required member absent, a string under and over a `@length`
    // bound, and two wrong members in one request.
    let huge = "A".repeat(32_769);
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a transport outside LdapTransport's two values",
            json!({ "GatewayARN": &gateway, "Transport": "LDAPSS" }),
            vec!["transport"],
        ),
        (
            "no transport at all",
            json!({ "GatewayARN": &gateway }),
            vec!["transport"],
        ),
        (
            "a gateway ARN under GatewayARN's 50-character minimum",
            json!({ "GatewayARN": "arn:aws:storagegateway:eu-west-1::gateway/x", "Transport": LDAP }),
            vec!["gatewayARN"],
        ),
        (
            "an empty bundle, under LdapsCaCertificateBundle's minimum of one character",
            json!({ "GatewayARN": &gateway, "Transport": LDAPS, "LdapsCaCertificateBundle": "" }),
            vec!["ldapsCaCertificateBundle"],
        ),
        (
            "a bundle over LdapsCaCertificateBundle's 32768-character maximum",
            json!({
                "GatewayARN": &gateway,
                "Transport": LDAPS,
                "LdapsCaCertificateBundle": huge,
            }),
            vec!["ldapsCaCertificateBundle"],
        ),
        (
            "two wrong members in one request",
            json!({ "GatewayARN": "too-short", "Transport": "LDAPSS" }),
            vec!["gatewayARN", "transport"],
        ),
    ];

    for (case, request, fields) in rows {
        let answer = call(&router, "UpdateSMBLdapsSettings", request).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            BOUNDARY_REFUSAL,
            "case {case}: expected {BOUNDARY_REFUSAL}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            format!("{INVALID_INPUT_PREFIX}{}.", fields.join(", ")),
            "case {case}: expected the fields {fields:?} named in one sentence, got {:?}",
            answer.message()
        );
    }

    // Nothing any of them carried was stored.
    let (transport, certificates) = reported(&router, "after the refusals", &gateway).await;
    assert_eq!(
        transport, LDAPS,
        "case after the refusals: the transport is the one the last successful update set"
    );
    assert_eq!(
        common_names(&certificates.unwrap_or_default()),
        vec!["constraints-root-ca".to_string()],
        "case after the refusals: the stored bundle is the one the last successful update \
         carried"
    );
}

/// The settings belong to the gateway the request names: a gateway nothing activated is
/// refused as missing, a gateway of another type is refused as unsupported, and an update
/// to one gateway is invisible on another.
#[tokio::test]
async fn smb_ldaps_settings_belong_to_the_gateway_the_request_names() {
    let router = emulator();
    let updated = file_gateway(&router, "updated-gateway").await;
    let untouched = file_gateway(&router, "untouched-gateway").await;
    let bundle = authority_pem("one-gateways-ca", 2020, 2100);
    update_ok(&router, "one of two gateways", &updated, LDAPS, Some(&bundle)).await;

    let (transport, certificates) = reported(&router, "the other gateway", &untouched).await;
    assert!(
        transport == LDAP && certificates.is_none(),
        "case the other gateway: an update to one gateway changes no other, got {transport:?} \
         and {certificates:?}"
    );

    // A gateway ARN that names no activated gateway: both operations refuse it as a missing
    // gateway, with that error class's fixed sentence.
    for operation in ["UpdateSMBLdapsSettings", "DescribeSMBSettings"] {
        let answer = call(
            &router,
            operation,
            update_request(NEVER_ACTIVATED_GATEWAY, LDAP, None),
        )
        .await;
        assert_refused(
            &answer,
            operation,
            GATEWAY_NOT_FOUND,
            "The specified gateway was not found.",
        );
    }

    // "This action is only supported for Amazon S3 file gateways": every other gateway type
    // is refused, and an FSx File Gateway is refused by the update but READ by the
    // description, which serves every file gateway.
    let mut unsupported: Vec<&str> = NON_FILE_GATEWAYS.to_vec();
    unsupported.push(FSX_SMB_FILE_GATEWAY);
    for gateway_type in unsupported {
        let gateway = activate(&router, &format!("typed-{gateway_type}"), gateway_type).await;
        let answer = update(&router, &gateway, LDAPS, Some(&bundle)).await;
        assert_refused(
            &answer,
            gateway_type,
            NOT_SUPPORTED,
            "UpdateSMBLdapsSettings is only supported for FILE_S3 gateways.",
        );
    }
    for gateway_type in NON_FILE_GATEWAYS {
        let gateway = activate(&router, &format!("described-{gateway_type}"), gateway_type).await;
        let answer = call(
            &router,
            "DescribeSMBSettings",
            json!({ "GatewayARN": gateway }),
        )
        .await;
        assert_refused(
            &answer,
            gateway_type,
            NOT_SUPPORTED,
            "DescribeSMBSettings is only supported for FILE_S3 and FILE_FSX_SMB gateways.",
        );
    }
}
