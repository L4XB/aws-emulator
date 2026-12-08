Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-error-paths
Issue-Step: setup#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-error-paths
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ImportCertificate|2xx->4xx|status
Issue-Commit: 58ea5a7b5d60f4956872cdfd62a3a00faaf48247

# ACM wire replay: ImportCertificate refuses material AWS accepted (fixed)

> _SPLIT. This report was filed as a two-cause bundle, "the DNS-validation CNAME target
> names no host the service answers for, and ImportCertificate refuses material AWS
> accepted". Cause 2 — the `ImportCertificate` admission gate, the replay key
> `acm|ImportCertificate|2xx->4xx|status` — is FIXED and is what this report now covers;
> the whole `acm-certificate-error-paths` fixture, including the step the refusal used to
> block, replays clean. Cause 1 — the DNS-validation CNAME target, the replay key
> `acm|DescribeCertificate|2xx->2xx|$.Certificate.DomainValidationOptions[*].ResourceRecord.Value`
> — does NOT pass and is re-filed, with the blocker and the required core change, as
> `issues/things-that-do-not-work/20261208T000000Z-acm-the-dns-validation-cname-target-names-no-host-this.md`,
> so it is not recorded as working._

## Operation
ImportCertificate

## Description
ImportCertificate refused, with HTTP 400, an import the recording shows ACM accepting with
HTTP 200 — and the refusal blocked the rest of the fixture.

AWS: `com.amazonaws.acm#ImportCertificate` documents the guidelines an import is held to
("You must enter the private key that matches the certificate you are importing", "The
private key must be unencrypted", "The certificate, private key, and certificate chain must
be PEM-encoded", "The current time must be between the Not Before and Not After certificate
fields", "The Issuer field must not be empty", …). The recorded response for this step is
HTTP 200 carrying a `CertificateArn`, so ACM admitted this material and stored a certificate
under it.

Emulator (before the fix): the step diverged on status alone — "status: expected 200, got
400" — with `ValidationException` "The certificate is expired. You can Import a certificate
only during its validity period.", and nothing was stored, so a further step of the same
fixture was reported blocked. The handler read the validity window the material carries as an
ADMISSION GATE against the serving instant, for the imported certificate and for every
certificate its `CertificateChain` framed, so fixed recorded material refused the import for
no defect of the request at all.

## Fix as applied
The window a certificate's own material carries is a FACT the service REPORTS — `NotBefore`,
`NotAfter`, and the `CertificateStatus` that window places the resource in: `ISSUED` while it
is open and `EXPIRED` once its `NotAfter` has passed, the enum value the model carries for
exactly that — and not a gate the material is admitted by. The move into `EXPIRED` is a
transition the CLOCK owes at the certificate's own `NotAfter`, so it is materialised by the
pass every handler already makes (`Certificate::materialize_due`), applies only to an
`ISSUED` certificate, and is the one reading both the import and every reader use. What
refuses an import is a defect of the MATERIAL the request carries (the documented
guidelines); the `CertificateChain` body is held to being a PEM encoding of certificates and
to nothing about those certificates' own windows or path. The one placement no status
describes — a window that has not opened yet — keeps the documented refusal under AWS's fixed
sentence.

Code: `services/service-com-amazonaws-acm-certificatemanager/src/ops/import_certificate.rs`
(the leaf and chain window gates removed, `not_valid_yet` kept) and
`services/service-com-amazonaws-acm-certificatemanager/src/state.rs`
(`STATUS_EXPIRED`, `Certificate::materialize_expiry`).

Tests: `tests/all/imported_material_expires_by_the_clock.rs` (new), plus the five import
suites whose rows pinned the removed refusals now asserting the status the window places the
record in.

## Evidence
Replay of the issue's units after the fix: `acm-certificate-error-paths` passes
(`acm|ImportCertificate|2xx->4xx|status` = fixed), `other_causes` empty.

## Steps to Reproduce (the original divergence)
1. Boot the emulator and replay fixture `acm-certificate-error-paths`, step `setup#1` —
   `acm.import_certificate(Certificate=…, PrivateKey=…)` with the fixture's recorded bodies,
   whose recorded validity window has lapsed relative to the serving instant.
2. Before the fix: HTTP 400 `ValidationException` "The certificate is expired. …" and nothing
   stored, blocking the following step. After it: HTTP 200 with the `CertificateArn`, the
   certificate readable back through `DescribeCertificate` (reported `EXPIRED`, with the
   window its own DER carries) and `GetCertificate` (the bodies as imported).
