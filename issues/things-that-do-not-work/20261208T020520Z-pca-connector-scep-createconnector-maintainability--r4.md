Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: de01e4285abac0b40dbf7a3b6ad68cd04f008f19

# Fold the two copies of the SCEP plane's private-CA certificate read into one

_Filed: 2026-12-08T02:05:20Z_
_Operation: CreateConnector | Class: maintainability_

> _Note: this issue was identified against the code base at commit `de01e4285abac0b40dbf7a3b6ad68cd04f008f19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The SCEP data plane this service publishes on a connector's `Endpoint` reads the linked private CA's certificate on two paths — `GetCACert` (`ScepDataPlane::get_ca_cert`) and the enrolment's `PKIOperation` (`enrolment::authority_certificate`) — and the whole read is spelled TWICE: the same `GetCertificateAuthorityCertificate` call through `crate::service::private_ca::client`, the same `warn!` sentence on a failed call, the same `MAX_CA_CERTIFICATE_BYTES` bound on the PEM body, and the same `CA_UNAVAILABLE_STATUS` refusal sentence on an unreadable answer.

The enrolment copy's own doc comment asserts the two are one read ("the same read `GetCACert` answers from"), but they are two implementations, and they have ALREADY drifted in what they accept out of the PEM body: `certificate_der` reads ONE block with `::pem::parse`, checks only the block tag and that the contents are non-empty, and never decodes X.509; `certificates_of_pem` reads the body with `::pem::parse_many`, filters by tag, and keeps only blocks that `Certificate::from_der` decodes, taking the first. So for one and the same answer from Private CA (a CERTIFICATE block whose bytes are not a decodable X.509 certificate) `GetCACert` serves those bytes as `application/x-x509-ca-cert` with HTTP 200 while the enrolment path treats the CA as holding no certificate and answers 502 — a divergence nothing in either module asks for, since both comments say the two paths read the same thing.

The duplicated part (issue the call, log the failure, apply the byte ceiling, hand back the PEM body) is one computation and belongs in one function the two callers share, each keeping its own reading of the body so no response and no existing test changes. The two `PEM_LABEL_CERTIFICATE` declarations (scep.rs:144 and enrolment.rs:98) are the same split.

## Evidence

Copy 1 — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep.rs:277-308:
```rust
        let answer = super::private_ca::client(ctx, region)
            .get_certificate_authority_certificate()
            .certificate_authority_arn(certificate_authority_arn)
            .send()
            .await;
        let certificate = match answer {
            Ok(answer) => answer.certificate,
            Err(error) => {
                ::tracing::warn!(
                    ...
                    "the connector's private CA did not answer with its certificate"
                );
                return refused(
                    CA_UNAVAILABLE_STATUS,
                    "The private certificate authority this connector links holds no \
                     certificate to present.",
                );
            }
        };
        let Some(der) = certificate
            .as_deref()
            .filter(|pem| pem.len() <= MAX_CA_CERTIFICATE_BYTES)
            .and_then(certificate_der)
```
and its body reading, scep.rs:318-322:
```rust
fn certificate_der(body: &str) -> Option<Vec<u8>> {
    let block = ::pem::parse(body).ok()?;
    (block.tag() == PEM_LABEL_CERTIFICATE && !block.contents().is_empty())
        .then(|| block.contents().to_vec())
}
```

Copy 2 — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:384-417, whose doc claims it is the same read:
```rust
/// The certificate Amazon Web Services Private CA holds for `certificate_authority_arn`, read
/// through that service's own `GetCertificateAuthorityCertificate` — the same read `GetCACert`
/// answers from.
async fn authority_certificate(...) -> Option<Certificate> {
    let answer = crate::service::private_ca::client(ctx, region)
        .get_certificate_authority_certificate()
        .certificate_authority_arn(certificate_authority_arn)
        .send()
        .await;
    let certificate = match answer {
        Ok(answer) => answer.certificate,
        Err(error) => {
            ::tracing::warn!(
                ...
                "the connector's private CA did not answer with its certificate"
            );
            return None;
        }
    };
    certificates_of_pem(
        certificate
            .as_deref()
            .filter(|pem| pem.len() <= super::MAX_CA_CERTIFICATE_BYTES)?,
    )
    .into_iter()
    .next()
}
```
and its divergent body reading, enrolment.rs:421-428:
```rust
fn certificates_of_pem(body: &str) -> Vec<Certificate> {
    ::pem::parse_many(body)
        .unwrap_or_default()
        .into_iter()
        .filter(|block| block.tag() == PEM_LABEL_CERTIFICATE)
        .filter_map(|block| Certificate::from_der(block.contents()).ok())
        .collect()
}
```
The same label constant is declared twice: scep.rs:144 `const PEM_LABEL_CERTIFICATE: &str = "CERTIFICATE";` and enrolment.rs:98 `const PEM_LABEL_CERTIFICATE: &str = "CERTIFICATE";`.

Tests that pin both copies and must keep passing unchanged: tests/all/connector_scep_endpoint.rs:458 `get_ca_cert_answers_the_certificate_of_the_connectors_private_ca` and tests/all/connector_scep_endpoint.rs:510 `the_scep_plane_refuses_what_it_cannot_serve` (row "a connector whose private CA is no longer there", expecting 502 — connector_scep_endpoint.rs:601-605) for copy 1; tests/all/connector_scep_enrolment.rs:1013 `an_enrolment_authenticated_by_a_challenge_password_is_issued_a_certificate` and :1378 `a_challenge_password_authenticates_more_than_one_enrolment` for copy 2.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep.rs:271-322` — the `GetCACert` path: call `private_ca::client(ctx, region).get_certificate_authority_certificate()`, `warn!("the connector's private CA did not answer with its certificate")` on error, bound the PEM by `MAX_CA_CERTIFICATE_BYTES`, read the body with `certificate_der` (`::pem::parse`, tag + non-empty contents, no X.509 decode).
2. Read `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:384-428` — the `PKIOperation` path: the identical call, the identical `warn!` sentence, the identical `super::MAX_CA_CERTIFICATE_BYTES` bound, then a DIFFERENT body reading (`::pem::parse_many`, tag filter, `Certificate::from_der`, first match) under a doc comment that says it is "the same read `GetCACert` answers from".
3. Note the consequence of the drift already present: for one Private CA answer carrying a CERTIFICATE block whose bytes do not decode as X.509, `GET <Endpoint>?operation=GetCACert` answers 200 `application/x-x509-ca-cert` while `POST <Endpoint>?operation=PKIOperation` against the same connector answers 502 with "The private certificate authority this connector links holds no certificate to present."
4. Factor the shared half (call, failure logging, byte ceiling, PEM body) into one function both callers use, leaving each caller's own body reading and every response as is; re-run the four tests named in the evidence.
