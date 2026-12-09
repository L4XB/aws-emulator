Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 30a41cad614460d16db6cba90b30c5667b64a7d0

# An imported CA certificate whose basicConstraints extension is NOT marked critical is accepted, though the operation's requirement list says it must be

_Filed: 2026-12-09T03:53:11Z_
_Operation: ImportCertificateAuthorityCertificate | Class: validation_

> _Note: this issue was identified against the code base at commit `30a41cad614460d16db6cba90b30c5667b64a7d0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The operation's "Enforcement of Critical Constraints" section publishes two rules: which extensions MAY be marked critical in the imported CA certificate or chain, and — for basic constraints alone — that it "must be marked critical". The crate implements only the first half.

`crate::state::marks_a_disallowed_extension_critical` walks the presented certificate and every certificate of its chain and refuses a certificate only when it marks critical an extension that is NOT on the allowed list. Nothing anywhere on the import path looks at whether a basicConstraints extension that IS present carries the critical mark, so a CA certificate stating `basicConstraints` non-critical — the one extension the published requirement singles out as mandatory-critical — passes every gate, is written to `record.ca_certificate_pem`, and moves the CA to ACTIVE. The CA then signs end-entity certificates under a certificate whose CA flag a conforming relying party must ignore (it is the only extension whose criticality the published list constrains).

The crate is aware of the rule: the doc comment over `EXTENSIONS_ALLOWED_CRITICAL` quotes the parenthetical verbatim and then uses the list for the allowed/rejected check only.

Scope of the defect, stated narrowly on purpose: the existing suite pins acceptance of an imported CA certificate that carries NO basicConstraints at all (the rows that import a certificate carrying a single other extension and expect 200), so the gap filed here is the UNCHECKED CRITICAL MARK of a basicConstraints extension that the presented certificate (or a certificate of its chain) does carry. No test in the suite covers that case: the table's only BASIC_CONSTRAINTS row marks it critical.

## Evidence

Smithy, `ImportCertificateAuthorityCertificate` operation doc (smithy_query query="doc" shape="com.amazonaws.acmpca#ImportCertificateAuthorityCertificate"):

  "Amazon Web Services Private CA allows the following extensions to be marked critical in the imported CA certificate or chain." … "Basic constraints (must be marked critical)"

The crate quotes that very requirement and implements only the allow-list half — services/service-com-amazonaws-acmpca-acmprivateca/src/state/import_requirements.rs:39-46:
```
/// The list `ImportCertificateAuthorityCertificate` publishes, in the order it publishes it:
/// authority key identifier, basic constraints ("must be marked critical"), certificate
/// policies, extended key usage, inhibit anyPolicy, issuer alternative name, key usage, name
/// constraints, policy mappings, subject alternative name, subject directory attributes,
/// subject key identifier and subject information access. Every other extension — the four
/// the same documentation names (authority information access, CRL distribution points,
/// freshest CRL, policy constraints) and any extension at all outside this list — is
/// rejected when it is marked critical.
```
The only predicate the import path applies over criticality — src/state/import_requirements.rs:95-114:
```
pub fn marks_a_disallowed_extension_critical(
    certificate: &Certificate,
    chain: &[Certificate],
) -> bool {
    ::std::iter::once(certificate)
        .chain(chain)
        .any(disallowed_critical_extension)
}
...
        .any(|extension| {
            extension.critical && !EXTENSIONS_ALLOWED_CRITICAL.contains(&extension.extn_id)
        })
```
(`extension.critical` is only ever read to REJECT; no branch requires a mark.)

The handler's one call of it, and the sentence it answers — src/ops/import_certificate_authority_certificate.rs:258-267:
```
        // Which extensions a CA certificate and its chain may mark CRITICAL is a property of
        // those bodies alone, and what it decides is whether the certificate is one this
        // service reads at all rather than whether it is THIS CA's
        ...
        if crate::state::marks_a_disallowed_extension_critical(&presented, &presented_chain) {
            return Err(malformed_certificate());
        }
```
After it, the only further gates are the CSR match, the root/subordinate signing rule and the chain walk, and then the CA is activated — src/ops/import_certificate_authority_certificate.rs:351-375 (`record.ca_certificate_pem = Some(certificate); … record.status = crate::state::STATUS_ACTIVE.to_string();`).

Test coverage, and why this case is not pinned — tests/all/ca_certificate_chain_import.rs:898-950: the table's basic-constraints row is `("critical basic constraints", BASIC_CONSTRAINTS, true, None)`; the only non-critical rows are `CRL_DISTRIBUTION_POINTS` and `OUTSIDE_EVERY_LIST`. The suite's doc for the row (tests/all/ca_certificate_chain_import.rs:574) even restates the rule — "`basicConstraints` (section 4.2.1.9), allowed critical: \"must be marked critical\"." — without a row that imports it non-critical. grepping the suite finds no assertion over a non-critical basicConstraints import.

## Steps to Reproduce

1. CreateCertificateAuthority with CertificateAuthorityType=ROOT; poll DescribeCertificateAuthority until Status=PENDING_CERTIFICATE.
2. GetCertificateAuthorityCsr to read the CA's published certification request.
3. Self-sign that CSR into an X.509 certificate that carries a `basicConstraints` extension (cA=TRUE) with the critical bit CLEARED (everything else as the documented root-CA activation).
4. Call ImportCertificateAuthorityCertificate with that certificate and no CertificateChain.
5. Observed: HTTP 200, and DescribeCertificateAuthority reports Status=ACTIVE — the CA signs with a certificate whose basic constraints are non-critical. Expected per the operation's published requirement list ("Basic constraints (must be marked critical)"): the certificate is refused as a malformed certificate, the refusal this handler already answers for the criticality rules (MalformedCertificateException, src/ops/import_certificate_authority_certificate.rs:265).
6. Same with the extension marked critical: accepted (and pinned by tests/all/ca_certificate_chain_import.rs:899), showing the mark is never consulted for this extension.
