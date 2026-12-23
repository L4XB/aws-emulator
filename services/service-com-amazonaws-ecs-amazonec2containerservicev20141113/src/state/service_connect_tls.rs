// SPDX-License-Identifier: CC0-1.0

//! A bounded HTTP exchange between two local Service Connect proxies.
//! The client and server use rustls TLS 1.3, the selected embedded Private CA
//! and the role and policy records stored by IAM. No host socket or key files.
//! Only HTTP GET and HEAD are modelled. No rotation or secret distribution.

use crate::ops::types::ServiceConnectTlsConfiguration;
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, PrivatePkcs8KeyDer, ServerName},
    ClientConfig, ClientConnection, Connection, RootCertStore, ServerConfig, ServerConnection,
};
use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state as pca;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_common::{iam_authorization as auth, served_http_addresses::AddressAnswer};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    sync::Arc,
    time::{Duration, SystemTime},
};

type Result<T> = std::result::Result<T, &'static str>;
pub(super) type Issuer =
    Arc<dyn Fn(&ServiceConnectTlsConfiguration, &str) -> Result<Identity> + Send + Sync>;

pub(super) struct Identity {
    leaf: CertificateDer<'static>,
    root: CertificateDer<'static>,
    key: PrivatePkcs8KeyDer<'static>,
    certificate: String,
}

pub(super) fn issuer<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> Issuer {
    let weak = Arc::downgrade(engine);
    Arc::new(move |options, name| {
        let engine = weak.upgrade().ok_or("engine")?;
        issue(engine.as_ref(), options, name)
    })
}

fn permitted<Eng: Send + Sync + 'static>(engine: &Eng, role: &str, authority: &str) -> Result<()> {
    let state = iam::service_state(engine).ok_or("iam")?;
    let store = state.lock();
    let principal = store.roles.values().find(|r| r.arn == role).ok_or("role")?;
    let trust = principal
        .assume_role_policy_document
        .as_deref()
        .ok_or("trust")?;
    if service_common::iam_trust_policy::admits_service_principal(trust, "ecs.amazonaws.com")
        != Some(true)
    {
        return Err("trust");
    }
    let documents = store.principal_policies(role).ok_or("policy")?;
    if !documents.uncarried.is_empty() {
        return Err("unsupported_policy");
    }
    let boundary = store.permissions_boundary_document(role);
    let principals = [role.to_owned()];
    let context = [
        (
            "aws:ResourceTag/AmazonECSManaged".to_owned(),
            "true".to_owned(),
        ),
        (
            "acm-pca:TemplateArn".to_owned(),
            "arn:aws:acm-pca:::template/EndEntityCertificate/V1".to_owned(),
        ),
    ];
    for action in [
        "acm-pca:DescribeCertificateAuthority",
        "acm-pca:GetCertificateAuthorityCertificate",
        "acm-pca:IssueCertificate",
        "acm-pca:GetCertificate",
    ] {
        let facts = if action == "acm-pca:IssueCertificate" {
            &context[..]
        } else {
            &context[..1]
        };
        let request = auth::Request::new(action, authority, &principals)
            .with_context(facts)
            .with_complete_context();
        if auth::identity_decision(&documents.documents, &request) != auth::Decision::Allowed
            || boundary.as_ref().is_some_and(|doc| {
                auth::identity_decision(std::slice::from_ref(doc), &request)
                    != auth::Decision::Allowed
            })
        {
            return Err("policy");
        }
    }
    Ok(())
}

fn issue<Eng: Send + Sync + 'static>(
    engine: &Eng,
    options: &ServiceConnectTlsConfiguration,
    name: &str,
) -> Result<Identity> {
    if options.kms_key.is_some() {
        return Err("unsupported_kms");
    }
    let authority = options
        .issuer_certificate_authority
        .aws_pca_authority_arn
        .as_deref()
        .ok_or("authority")?;
    let role = options.role_arn.as_deref().ok_or("role")?;
    let now = SystemTime::now();
    let anchor = {
        let state = pca::service_state(engine).ok_or("pca")?;
        let mut store = state.lock();
        let ca = store
            .certificate_authority_mut(authority, now)
            .ok_or("authority")?;
        if ca.status != "ACTIVE" {
            return Err("inactive");
        }
        if !ca
            .tags
            .iter()
            .any(|t| t.key == "AmazonECSManaged" && t.value.as_deref() == Some("true"))
        {
            return Err("tag");
        }
        ca.ca_certificate_pem.clone().ok_or("anchor")?
    };
    permitted(engine, role, authority)?;
    let mut params = rcgen::CertificateParams::new(vec![name.to_owned()]).map_err(|_| "name")?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, name);
    let key = rcgen::KeyPair::generate().map_err(|_| "key")?;
    let csr = params
        .serialize_request(&key)
        .map_err(|_| "csr")?
        .pem()
        .map_err(|_| "pem")?;
    let request = pca::ManagedIssuanceRequest {
        certification_request_pem: &csr,
        validity: Duration::from_secs(86400),
        requested_by_service_principal: "ecs.amazonaws.com",
    };
    let issued = pca::issue_through_certificate_authority(engine, authority, &request, now)
        .map_err(|_| "issuance")?;
    let root = CertificateDer::from_pem_slice(anchor.as_bytes()).map_err(|_| "root")?;
    let leaf =
        CertificateDer::from_pem_slice(issued.certificate_pem.as_bytes()).map_err(|_| "leaf")?;
    Ok(Identity {
        leaf,
        root,
        key: PrivatePkcs8KeyDer::from(key.serialize_der()),
        certificate: issued.certificate_arn,
    })
}

// Move only real TLS records between independent endpoints. Do not retain wire bytes.
fn transfer(sender: &mut Connection, receiver: &mut Connection) -> Result<usize> {
    let mut buf = Vec::new();
    while sender.wants_write() {
        let n = sender.write_tls(&mut buf).map_err(|_| "encode")?;
        if n == 0 || buf.len() > 256 * 1024 {
            return Err("record_limit");
        }
    }
    let mut records = buf.as_slice();
    while !records.is_empty() {
        if receiver.read_tls(&mut records).map_err(|_| "decode")? == 0 {
            return Err("short_record");
        }
        receiver.process_new_packets().map_err(|_| "verification")?;
    }
    Ok(buf.len())
}

fn send(
    sender: &mut Connection,
    receiver: &mut Connection,
    plain: &[u8],
) -> Result<(Vec<u8>, usize)> {
    if plain.len() > 8192 {
        return Err("payload_limit");
    }
    sender.writer().write_all(plain).map_err(|_| "send")?;
    let size = transfer(sender, receiver)?;
    let mut message = vec![0; plain.len()];
    receiver
        .reader()
        .read_exact(&mut message)
        .map_err(|_| "receive")?;
    if message != plain || size <= plain.len() {
        return Err("delivery");
    }
    Ok((message, size))
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(super) fn exchange(
    identity: Identity,
    name: &str,
    method: &str,
    path: &str,
    receipt: &mut Value,
    serve: impl FnOnce(&str, &str) -> Option<AddressAnswer>,
) -> Result<AddressAnswer> {
    if !matches!(method, "GET" | "HEAD") || !path.starts_with('/') || path.bytes().any(|x| x <= 32)
    {
        return Err("http");
    }
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let versions = &[&rustls::version::TLS13];
    let mut roots = RootCertStore::empty();
    roots.add(identity.root.clone()).map_err(|_| "anchor")?;
    let client = ClientConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(versions)
        .map_err(|_| "client")?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let server = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .map_err(|_| "server")?
        .with_no_client_auth()
        .with_single_cert(vec![identity.leaf.clone()], identity.key.into())
        .map_err(|_| "binding")?;
    let host = ServerName::try_from(name.to_owned()).map_err(|_| "hostname")?;
    let mut left =
        Connection::Client(ClientConnection::new(Arc::new(client), host).map_err(|_| "client")?);
    let mut right =
        Connection::Server(ServerConnection::new(Arc::new(server)).map_err(|_| "server")?);
    let mut handshake = 0;
    for _ in 0..8 {
        handshake += transfer(&mut left, &mut right)?;
        handshake += transfer(&mut right, &mut left)?;
        if !left.is_handshaking() && !right.is_handshaking() {
            break;
        }
    }
    if left.is_handshaking()
        || right.is_handshaking()
        || left.protocol_version() != Some(rustls::ProtocolVersion::TLSv1_3)
        || left.peer_certificates().and_then(|v| v.first()) != Some(&identity.leaf)
    {
        return Err("peer");
    }
    receipt["certificate"] = json!(identity.certificate);
    receipt["leaf"] = json!(hash(identity.leaf.as_ref()));
    receipt["anchor"] = json!(hash(identity.root.as_ref()));
    receipt["protocol"] = json!("TLSv1.3");
    receipt["handshake"] = json!(handshake);
    let request = format!("{method} {path} HTTP/1.1\r\nHost: {name}\r\n\r\n");
    let (received, up) = send(&mut left, &mut right, request.as_bytes())?;
    let mut parts = std::str::from_utf8(&received)
        .map_err(|_| "request")?
        .split_ascii_whitespace();
    let reply =
        serve(parts.next().ok_or("method")?, parts.next().ok_or("path")?).ok_or("unserved")?;
    let mut response = format!(
        "HTTP/1.1 {} Response\r\nContent-Length: {}\r\n",
        reply.status,
        reply.body.len()
    );
    if let Some(mime) = reply.content_type {
        if mime.contains(['\r', '\n']) {
            return Err("type");
        }
        response.push_str(&format!("Content-Type: {mime}\r\n"));
    }
    response.push_str("\r\n");
    let mut message = response.into_bytes();
    message.extend_from_slice(&reply.body);
    let (decoded, down) = send(&mut right, &mut left, &message)?;
    let offset = decoded
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("response")?;
    let headers = std::str::from_utf8(&decoded[..offset]).map_err(|_| "headers")?;
    let status = headers
        .split_ascii_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<u16>().ok())
        .ok_or("status")?;
    let content_type = headers
        .lines()
        .find_map(|s| s.strip_prefix("Content-Type: "))
        .map(str::to_owned);
    let body = decoded[offset + 4..].to_vec();
    receipt["up"] = json!(up);
    receipt["down"] = json!(down);
    receipt["status"] = json!(status);
    receipt["body"] = json!(hash(&body));
    Ok(AddressAnswer {
        status,
        content_type,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> Identity {
        let root_key = rcgen::KeyPair::generate().unwrap();
        let mut ca = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let root = ca.self_signed(&root_key).unwrap();
        let key = rcgen::KeyPair::generate().unwrap();
        let mut subject = rcgen::CertificateParams::new(vec!["service.test".to_owned()]).unwrap();
        subject
            .distinguished_name
            .push(rcgen::DnType::CommonName, "service.test");
        let leaf = subject.signed_by(&key, &root, &root_key).unwrap();
        Identity {
            leaf: leaf.der().clone(),
            root: root.der().clone(),
            key: PrivatePkcs8KeyDer::from(key.serialize_der()),
            certificate: "local".to_owned(),
        }
    }

    #[test]
    fn both_directions_use_the_authenticated_channel() {
        let body = b"one\r\n\r\ntwo\0";
        let mut event = json!({});
        let result = exchange(
            identity(),
            "service.test",
            "GET",
            "/health",
            &mut event,
            |method, path| {
                assert_eq!((method, path), ("GET", "/health"));
                Some(AddressAnswer {
                    status: 201,
                    content_type: Some("application/octet-stream".to_owned()),
                    body: body.to_vec(),
                })
            },
        )
        .unwrap();
        assert_eq!(result.body, body);
        assert_eq!(result.status, 201);
        assert_eq!(event["protocol"], "TLSv1.3");
        assert_eq!(event["body"], hash(body));
    }

    #[test]
    fn wrong_peer_never_reaches_the_server_program() {
        let mut event = json!({});
        let result = exchange(identity(), "other.test", "GET", "/", &mut event, |_, _| {
            panic!("unexpected delivery")
        });
        assert_eq!(result.err(), Some("verification"));
        assert!(event.get("status").is_none());
    }
}
