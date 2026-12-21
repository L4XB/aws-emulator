// SPDX-License-Identifier: CC0-1.0

//! The partitioned certificate revocation lists a private CA publishes.
//!
//! The RULE under test: `CrlConfiguration$CrlType` says whether the CA maintains ONE list for
//! everything it has revoked or a list per PARTITION. `COMPLETE` — "the default setting" — names
//! that single list after the authority, so the certificates it issues are bound to
//! `<path>/<ca-id>.crl`. `PARTITIONED` names each list after the partition it covers, under the
//! authority it belongs to (`<path>/<ca-id>/<CrlPartition_GUID>.crl`, the layout
//! `CrlConfiguration$CustomPath` documents), and "when using partitioned CRLs, you must validate
//! that the CRL's associated issuing distribution point (IDP) URI matches the certificate's CDP
//! URI to ensure the right CRL has been fetched. Amazon Web Services Private CA marks the IDP
//! extension as critical" (`CrlConfiguration$CrlType`) — so the object at that key carries an
//! `issuingDistributionPoint` extension, marked critical, naming the very URI the certificates
//! bound to it carry.
//!
//! Which type is in force is the CA's CURRENT configuration, so switching it binds the
//! certificates issued from then on to the list that configuration names, and leaves the ones
//! already issued pointing where they were bound.
//!
//! Every call goes over the wire through the two-service harness in
//! [`super::crl_bucket_resolution`], so what the assertions read is the object the CA itself
//! deposited.

use serde_json::{json, Value};
use x509_cert::der::{Decode, DecodePem};
use x509_cert::ext::pkix::name::DistributionPointName;
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::IssuingDistributionPoint;
use x509_cert::Certificate;

use crate::crl_bucket_resolution::Emulator;
use crate::crl_publication::{active_ca, certificate_authority_id, crl_distribution_uris, published_crl};
use crate::private_ca_lifecycle::{blob, csr_pem, string, wait_for_the_clock, REGION};

/// The `issuingDistributionPoint` CRL extension (RFC 5280 section 5.2.5), which is where a
/// partitioned CRL says which of its CA's lists it is.
const ISSUING_DISTRIBUTION_POINT_OID: &str = "2.5.29.28";

/// The revocation configuration a row submits: CRLs enabled for `bucket` under `crl_type`,
/// optionally at a custom path, with the CRLs privately held.
fn crl_configuration(bucket: &str, crl_type: Option<&str>, custom_path: Option<&str>) -> Value {
    let mut crl = json!({
        "Enabled": true,
        "S3BucketName": bucket,
        "ExpirationInDays": 7,
        "S3ObjectAcl": "BUCKET_OWNER_FULL_CONTROL",
    });
    if let Some(crl_type) = crl_type {
        crl["CrlType"] = json!(crl_type);
    }
    if let Some(path) = custom_path {
        crl["CustomPath"] = json!(path);
    }
    json!({"CrlConfiguration": crl})
}

/// Issue one certificate off `csr`, answering its ARN.
async fn issued_leaf(
    emulator: &Emulator,
    case: &str,
    ca_arn: &str,
    csr: &str,
    token: &str,
) -> String {
    let issued = emulator
        .ok(
            case,
            "IssueCertificate",
            &json!({
                "CertificateAuthorityArn": ca_arn,
                "Csr": blob(csr),
                "SigningAlgorithm": "SHA256WITHRSA",
                "Validity": {"Type": "DAYS", "Value": 30},
                // "If you change the idempotency token for each call, Amazon Web Services
                // Private CA recognizes that you are requesting multiple certificates"
                // (`IssueCertificateRequest$IdempotencyToken`).
                "IdempotencyToken": token.to_string(),
            }),
        )
        .await;
    string(&issued, "CertificateArn", case)
}

/// The certificate `certificate_arn` names, read back through `GetCertificate` and parsed.
async fn served_certificate(
    emulator: &Emulator,
    case: &str,
    ca_arn: &str,
    certificate_arn: &str,
) -> Certificate {
    let served = emulator
        .ok(
            case,
            "GetCertificate",
            &json!({
                "CertificateAuthorityArn": ca_arn,
                "CertificateArn": certificate_arn,
            }),
        )
        .await;
    Certificate::from_pem(string(&served, "Certificate", case).as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: the certificate parses: {error}"))
}

/// The ONE CRL distribution point URI a certificate names, or a panic naming the case.
fn the_distribution_point(certificate: &Certificate, case: &str) -> String {
    let uris = crl_distribution_uris(certificate, case);
    assert_eq!(
        uris.len(),
        1,
        "case {case:?}: expected exactly one distribution point, got {uris:?}"
    );
    uris.into_iter().next().unwrap_or_default()
}

/// The path segments of a `http://<host>/<path>` URI, and the host it names.
fn host_and_segments(uri: &str, case: &str) -> (String, Vec<String>) {
    let rest = uri
        .strip_prefix("http://")
        .unwrap_or_else(|| panic!("case {case:?}: expected an http URI, got {uri:?}"));
    let (host, path) = rest
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected a path in {uri:?}"));
    (
        host.to_string(),
        path.split('/').map(str::to_string).collect(),
    )
}

/// The serials a CRL lists, as the VALUES they denote: a DER integer carries no leading zero,
/// and one is added only to keep the value positive, so two spellings compare equal once
/// stripped.
fn listed_serials(crl: &x509_cert::crl::CertificateList) -> Vec<Vec<u8>> {
    crl.tbs_cert_list
        .revoked_certificates
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|entry| serial_value(entry.serial_number.as_bytes()))
        .collect()
}

/// A serial as that same value, for the hex spelling an issued certificate's ARN ends in.
fn serial_value(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().copied().skip_while(|byte| *byte == 0).collect()
}

/// One row of the CDP-layout table: the `CrlType` and `CustomPath` a CA is configured with,
/// and the folder its lists are keyed under.
struct LayoutRow {
    /// The case every assertion names.
    case: &'static str,
    /// The CA's subject common name.
    common_name: &'static str,
    /// The `CrlType` the configuration names, or none at all.
    crl_type: Option<&'static str>,
    /// The `CustomPath` it names, or none at all.
    custom_path: Option<&'static str>,
    /// The folder the key starts with.
    folder: &'static str,
    /// Whether the layout is the partitioned one.
    partitioned: bool,
}

/// THE RULE: a `PARTITIONED` configuration binds the certificates a CA issues to a list of its
/// own — `<folder>/<ca-id>/<partition>.crl`, three segments — while a `COMPLETE` one (and a
/// configuration naming no type, which takes that default) binds them to the single
/// `<folder>/<ca-id>.crl`. The object the certificate names is the object the CA deposited.
///
/// The rows differ along what the rule generalises over: the `CrlType` named (both members and
/// none at all) and the folder the lists are keyed under (the default and a custom path).
#[tokio::test]
async fn the_crl_type_decides_the_list_a_leaf_is_bound_to() {
    let emulator = Emulator::new();
    let bucket = "partitioned-crl-layout";
    assert_eq!(
        emulator.create_bucket(bucket).await,
        200,
        "the bucket the CRLs are published to is created through S3"
    );
    let host = format!("{bucket}.s3.{REGION}.amazonaws.com");

    let rows: [LayoutRow; 4] = [
        LayoutRow {
            case: "a partitioned configuration at the default path",
            common_name: "partitioned-default",
            crl_type: Some("PARTITIONED"),
            custom_path: None,
            folder: "crl",
            partitioned: true,
        },
        LayoutRow {
            case: "a partitioned configuration under a custom path",
            common_name: "partitioned-custom",
            crl_type: Some("PARTITIONED"),
            custom_path: Some("revocation/crls"),
            folder: "revocation/crls",
            partitioned: true,
        },
        LayoutRow {
            case: "a complete configuration at the default path",
            common_name: "complete-default",
            crl_type: Some("COMPLETE"),
            custom_path: None,
            folder: "crl",
            partitioned: false,
        },
        LayoutRow {
            case: "a configuration naming no type, which takes the default",
            common_name: "complete-implied",
            crl_type: None,
            custom_path: None,
            folder: "crl",
            partitioned: false,
        },
    ];

    let csr = csr_pem("layout-leaf");
    let mut issued: Vec<(&LayoutRow, String, String)> = Vec::new();
    for row in &rows {
        let configuration = crl_configuration(bucket, row.crl_type, row.custom_path);
        let (arn, _) = active_ca(&emulator, row.case, row.common_name, Some(&configuration)).await;
        let certificate_arn =
            issued_leaf(&emulator, row.case, &arn, &csr, row.common_name).await;
        issued.push((row, arn, certificate_arn));
    }
    // A certificate becomes retrievable on the clock; a test may wait for a due instant.
    wait_for_the_clock();

    for (row, arn, certificate_arn) in &issued {
        let case = row.case;
        let certificate = served_certificate(&emulator, case, arn, certificate_arn).await;
        let uri = the_distribution_point(&certificate, case);
        let (named_host, segments) = host_and_segments(&uri, case);
        assert_eq!(
            named_host, host,
            "case {case:?}: expected the bucket's own host, got {named_host:?}"
        );
        let id = certificate_authority_id(arn, case);
        let folder: Vec<String> = row.folder.split('/').map(str::to_string).collect();
        assert_eq!(
            segments[..folder.len()],
            folder[..],
            "case {case:?}: expected the configured folder {folder:?}, got {segments:?}"
        );
        let under_folder = &segments[folder.len()..];

        if row.partitioned {
            assert_eq!(
                under_folder.len(),
                2,
                "case {case:?}: a partitioned list sits under its authority, got {segments:?}"
            );
            assert_eq!(
                under_folder[0], id,
                "case {case:?}: expected the authority's own folder, got {segments:?}"
            );
            let partition = under_folder[1]
                .strip_suffix(".crl")
                .unwrap_or_else(|| panic!("case {case:?}: expected a .crl object, got {uri:?}"));
            assert_ne!(
                partition, id,
                "case {case:?}: a partition is named apart from its authority, got {uri:?}"
            );
            // `<CrlPartition_GUID>` — the GUID shape AWS names a partition by.
            assert_eq!(
                partition.split('-').map(str::len).collect::<Vec<usize>>(),
                vec![8, 4, 4, 4, 12],
                "case {case:?}: expected a GUID-shaped partition, got {partition:?}"
            );
        } else {
            assert_eq!(
                under_folder,
                [format!("{id}.crl")],
                "case {case:?}: a complete list is named after its authority, got {segments:?}"
            );
        }

        // What the certificate names is where the CA actually put its list.
        let key = segments.join("/");
        published_crl(&emulator, case, bucket, &key).await;
    }
}

/// THE RULE: the partitioned list a leaf is bound to carries that leaf's revocation, under an
/// `issuingDistributionPoint` extension marked CRITICAL whose URI is the very distribution
/// point the leaf names — which is what lets a client check it fetched the right list.
#[tokio::test]
async fn a_partitioned_list_names_the_distribution_point_its_leaves_carry() {
    let emulator = Emulator::new();
    let bucket = "partitioned-crl-idp";
    let case = "a partitioned CA whose leaf is revoked";
    assert_eq!(
        emulator.create_bucket(bucket).await,
        200,
        "the bucket the CRLs are published to is created through S3"
    );

    let configuration = crl_configuration(bucket, Some("PARTITIONED"), None);
    let (arn, _) = active_ca(&emulator, case, "partitioned-idp", Some(&configuration)).await;
    let csr = csr_pem("partitioned-idp-leaf");
    let certificate_arn = issued_leaf(&emulator, case, &arn, &csr, "partitioned-idp").await;
    let serial = certificate_arn
        .rsplit_once("/certificate/")
        .map(|(_, serial)| serial.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: no serial in {certificate_arn:?}"));
    wait_for_the_clock();

    let certificate = served_certificate(&emulator, case, &arn, &certificate_arn).await;
    let uri = the_distribution_point(&certificate, case);
    let (_, segments) = host_and_segments(&uri, case);
    let key = segments.join("/");

    emulator
        .ok(
            case,
            "RevokeCertificate",
            &json!({
                "CertificateAuthorityArn": arn,
                "CertificateSerial": serial,
                "RevocationReason": "KEY_COMPROMISE",
            }),
        )
        .await;

    let crl = published_crl(&emulator, case, bucket, &key).await;
    let listed = listed_serials(&crl);
    let expected = serial_value(&hex::decode(&serial).expect("a hex serial"));
    assert_eq!(
        listed,
        vec![expected.clone()],
        "case {case:?}: expected the list at {key:?} to carry the revoked serial {:?}, got {:?}",
        hex::encode(&expected),
        listed.iter().map(hex::encode).collect::<Vec<String>>()
    );

    let extension = crl
        .tbs_cert_list
        .crl_extensions
        .as_ref()
        .and_then(|extensions| {
            extensions
                .iter()
                .find(|extension| extension.extn_id.to_string() == ISSUING_DISTRIBUTION_POINT_OID)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected an issuingDistributionPoint extension on {key:?}, got \
                 {:?}",
                crl.tbs_cert_list.crl_extensions
            )
        });
    assert!(
        extension.critical,
        "case {case:?}: AWS marks the IDP extension as critical, got {extension:?}"
    );
    let point = IssuingDistributionPoint::from_der(extension.extn_value.as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: the IDP parses: {error}"));
    let named: Vec<String> = match point.distribution_point {
        Some(DistributionPointName::FullName(ref names)) => names
            .iter()
            .filter_map(|name| match name {
                GeneralName::UniformResourceIdentifier(uri) => Some(uri.as_str().to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    assert_eq!(
        named,
        vec![uri.clone()],
        "case {case:?}: expected the IDP to name the leaf's own distribution point {uri:?}, got \
         {named:?}"
    );
}

/// THE RULE, the other way round: the type in force is the CA's CURRENT configuration, so
/// switching a partitioned CA back to `COMPLETE` binds the certificates it issues from then on
/// to the single list named after the authority, while the leaf issued before the switch keeps
/// the partition it was bound to.
#[tokio::test]
async fn switching_a_partitioned_configuration_to_complete_rebinds_later_leaves() {
    let emulator = Emulator::new();
    let bucket = "partitioned-crl-switch";
    let case = "a CA switched from partitioned to complete";
    assert_eq!(
        emulator.create_bucket(bucket).await,
        200,
        "the bucket the CRLs are published to is created through S3"
    );

    let (arn, _) = active_ca(
        &emulator,
        case,
        "partitioned-switch",
        Some(&crl_configuration(bucket, Some("PARTITIONED"), None)),
    )
    .await;
    let id = certificate_authority_id(&arn, case);
    let csr = csr_pem("switch-leaf");
    let before = issued_leaf(&emulator, case, &arn, &csr, "before-the-switch").await;

    emulator
        .ok(
            case,
            "UpdateCertificateAuthority",
            &json!({
                "CertificateAuthorityArn": arn,
                "RevocationConfiguration": crl_configuration(bucket, Some("COMPLETE"), None),
            }),
        )
        .await;
    let after = issued_leaf(&emulator, case, &arn, &csr, "after-the-switch").await;
    wait_for_the_clock();

    let partitioned = the_distribution_point(
        &served_certificate(&emulator, case, &arn, &before).await,
        case,
    );
    let (_, segments) = host_and_segments(&partitioned, case);
    assert_eq!(
        segments.len(),
        3,
        "case {case:?}: the leaf issued under the partitioned configuration keeps its \
         partition, got {segments:?}"
    );

    let complete = the_distribution_point(
        &served_certificate(&emulator, case, &arn, &after).await,
        case,
    );
    let (_, segments) = host_and_segments(&complete, case);
    assert_eq!(
        segments,
        vec!["crl".to_string(), format!("{id}.crl")],
        "case {case:?}: expected the later leaf bound to the CA's own list, got {segments:?}"
    );
    // And the list it names is the one the switch made the CA publish.
    published_crl(&emulator, case, bucket, &segments.join("/")).await;
}
