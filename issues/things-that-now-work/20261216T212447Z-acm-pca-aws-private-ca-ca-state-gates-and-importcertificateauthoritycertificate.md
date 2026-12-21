Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca.acm-renewal-permission-survives-ca-delete-and-restore acm-pca.ca-csr-read-rejected-while-deleted-then-restored-unchanged acm-pca.foreign-key-reimport-onto-active-root-rejected acm-pca.reissued-subordinate-certificate-extends-active-ca-in-place acm-pca.root-ca-import-of-ca-signed-certificate-rejected acm-pca.subordinate-ca-chain-containing-the-imported-certificate-rejected acm-pca.subordinate-ca-import-of-self-signed-certificate-rejected acm-pca.subordinate-ca-import-without-certificate-chain-rejected
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca.acm-renewal-permission-survives-ca-delete-and-restore|_refusal#19|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: acm-pca|GetCertificateAuthorityCsr|InvalidStateException
Issue-Key: acm-pca.foreign-key-reimport-onto-active-root-rejected|run#20|AssertionError|assert got == (
Issue-Key: acm-pca|ImportCertificateAuthorityCertificate|InvalidStateException
Issue-Key: acm-pca.root-ca-import-of-ca-signed-certificate-rejected|run#12|AssertionError|assert got == (
Issue-Key: acm-pca.subordinate-ca-chain-containing-the-imported-certificate-rejected|run#12|AssertionError|assert got == (
Issue-Key: acm-pca.subordinate-ca-import-of-self-signed-certificate-rejected|run#15|AssertionError|assert got == (
Issue-Key: acm-pca.subordinate-ca-import-without-certificate-chain-rejected|_refusal#11|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# AWS Private CA: CA-state gates and ImportCertificateAuthorityCertificate validation diverge (6 causes)

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportCertificateAuthorityCertificate

## Description
Six net-new root causes in the acm-pca emulator, all grounded in failing behavioral checks. Each is numbered below with its own failing check ids; all six must be closed before this issue is submitted.

Cause 1 of 6: ListPermissions and DeletePermission answer normally for a CA in the DELETED state.
AWS:      Smithy: ListPermissions and DeletePermission both declare InvalidStateException (errorKind client, httpError 400). Recorded behavior: on a CA whose Status is DELETED (deleted with PermanentDeletionTimeInDays, not yet permanently removed) both operations are refused with HTTP 400, Error.Code 'InvalidStateException' and Error.Message 'The certificate authority is in the DELETED state and must be restored to complete this action.' That message is entirely fixed text for this error class - it carries no request- or state-derived values. The grant itself is retained while the CA is DELETED and is readable again, unchanged, after RestoreCertificateAuthority.
Emulator: ListPermissions on the DELETED CA returns HTTP 200 with the full Permissions list (the acm.amazonaws.com grant with its Actions, SourceAccount and Policy). No state gate is applied at all.
Why:      A client that uses the refusal to detect that a CA is in the restore window instead reads a successful listing, so it treats a retired CA as live; code that distinguishes 'CA deleted' from 'permission gone' cannot do so, and DeletePermission against a DELETED CA appears to be allowed.
Fix:      The CA-status gate in the ListPermissions and DeletePermission handlers of the acm-pca service (the permissions handlers must reject a DELETED CA before reading state).
Traces:   acm-pca.acm-renewal-permission-survives-ca-delete-and-restore

Cause 2 of 6: GetCertificateAuthorityCsr refuses a DISABLED CA.
AWS:      Smithy: GetCertificateAuthorityCsr declares InvalidStateException (client, 400). Recorded behavior: the CSR is readable and byte-identical in PENDING_CERTIFICATE, ACTIVE and DISABLED, and is also unchanged after a delete/restore round trip. Only a DELETED CA is refused, with Error.Code 'InvalidStateException' and the fixed message 'The certificate authority is in the DELETED state and must be restored to complete this action.'
Emulator: GetCertificateAuthorityCsr on a DISABLED CA raises InvalidStateException with the message 'the certificate authority <ca arn> is in state DISABLED, which cannot return a certificate signing request'. Both the gate (DISABLED should be allowed) and the wording diverge: AWS's text for this class is the fixed DELETED-state sentence above, never a lowercase sentence naming the current state.
Why:      A caller that re-reads a CA's CSR to re-sign/renew it after disabling the CA cannot - the read is refused - and a caller matching on the DELETED-state message never sees it.
Fix:      The state gate and error message of the GetCertificateAuthorityCsr handler in the acm-pca service.
Traces:   acm-pca.ca-csr-read-rejected-while-deleted-then-restored-unchanged

Cause 3 of 6: ImportCertificateAuthorityCertificate refuses every import onto an ACTIVE CA.
AWS:      Smithy: ImportCertificateAuthorityCertificate declares CertificateMismatchException, InvalidRequestException, InvalidStateException and MalformedCertificateException (all client/400) and returns an empty body (output shape Unit) on success. Recorded behavior: an ACTIVE CA accepts a reimport of a certificate reissued for the same key pair (same CSR public key) with HTTP 200 and an empty body - it stays ACTIVE, keeps its Arn and Type, and afterwards serves the reissued certificate and the longer NotAfter, with later leaves chaining through it. A reimport whose certificate carries a DIFFERENT public key is refused with Error.Code 'CertificateMismatchException' and Error.Message 'The certificate subject public key info field contains a different public key or key algorithm than the CA certificate signing request.' (fixed text), and the CA keeps its Status, NotAfter and served certificate.
Emulator: both the matching and the mismatching import onto an ACTIVE CA are refused with HTTP 400 'InvalidStateException' / 'The certificate authority is not in a valid state for importing a certificate authority certificate.' - the handler treats ACTIVE as an un-importable state instead of validating the certificate against the CA's CSR.
Why:      CA renewal/reactivation is impossible against the emulator: clients that renew a CA certificate in place (the documented renewal path) are blocked, and a client probing for a key mismatch gets a state error, so it retries instead of correcting the certificate.
Fix:      The state gate and key-match validation of the ImportCertificateAuthorityCertificate handler in the acm-pca service.
Traces:   acm-pca.foreign-key-reimport-onto-active-root-rejected, acm-pca.reissued-subordinate-certificate-extends-active-ca-in-place

Cause 4 of 6: a certificate whose self-signedness does not match the CA type is refused with the wrong error code and message.
AWS:      Recorded behavior (consistent with the modeled InvalidRequestException on this operation): importing a CA-signed (non-self-issued) certificate into a CA of type ROOT is refused with Error.Code 'InvalidRequestException' and Error.Message 'The CA certificate is not self-signed and hence can not be imported for a CA with type Root.'; importing a self-signed certificate into a CA of type SUBORDINATE is refused with 'InvalidRequestException' and 'The CA certificate is self-signed and hence can not be imported for a CA with type Subordinate.' The only variable part of either message is the CA's type word ('Root'/'Subordinate'), taken from the CA's state; the rest is fixed text. In both cases the CA stays PENDING_CERTIFICATE and GetCertificateAuthorityCertificate stays refused.
Emulator: the ROOT case answers ('CertificateMismatchException', 'Only a self-signed certificate can be imported as a root CA.') and the SUBORDINATE case answers ('CertificateMismatchException', 'The certificate subject public key info field contains a different public key or key algorithm than the CA certificate signing request.') - i.e. the self-signedness-vs-CA-type check is either misclassified or missing entirely, letting the request fall through to the key-match check.
Why:      A client branching on InvalidRequestException (a malformed/ineligible certificate for this CA type, which it must fix) instead sees CertificateMismatchException (a key mismatch), so it re-issues against the wrong CSR; the SUBORDINATE message actively misdiagnoses the cause.
Fix:      The validation order and error classification in the ImportCertificateAuthorityCertificate handler of the acm-pca service.
Traces:   acm-pca.root-ca-import-of-ca-signed-certificate-rejected, acm-pca.subordinate-ca-import-of-self-signed-certificate-rejected

Cause 5 of 6: the 'chain contains the imported certificate' refusal uses non-AWS wording.
AWS:      Recorded behavior: when CertificateChain includes the very certificate being imported, the call is refused with Error.Code 'CertificateMismatchException' and Error.Message 'The certificate chain must not include the certificate that you are importing. Check the format of your certificate chain and try again.' - entirely fixed text, no request-derived values.
Emulator: same code but the message 'Your certificate chain must not include the private CA certificate that you are importing.' (different wording and missing the second sentence).
Why:      Clients and test suites that match the error text to tell this case apart from other CertificateMismatchException causes do not match.
Fix:      The chain validation message in the ImportCertificateAuthorityCertificate handler of the acm-pca service.
Traces:   acm-pca.subordinate-ca-chain-containing-the-imported-certificate-rejected

Cause 6 of 6: a SUBORDINATE CA import with no CertificateChain is accepted.
AWS:      Smithy: CertificateChain is an optional blob (length 0-2097152), so the emptiness rule is enforced at runtime, not by the model. Recorded behavior: importing a certificate for a SUBORDINATE CA without CertificateChain is refused with HTTP 400, Error.Code 'ValidationException' and Error.Message 'Certificate chain cannot be empty.' (fixed text); the CA stays PENDING_CERTIFICATE and the same import with the parent's certificate as chain then activates it.
Emulator: the chain-less import returns HTTP 200 with an empty body, activating the subordinate CA with no chain.
Why:      A client that relies on the refusal ships a subordinate CA with no chain to serve, so GetCertificateAuthorityCertificate returns no CertificateChain and leaves issued downstream from it unverifiable.
Fix:      The required-chain validation of the ImportCertificateAuthorityCertificate handler in the acm-pca service, for CAs of type SUBORDINATE.
Traces:   acm-pca.subordinate-ca-import-without-certificate-chain-rejected

## Evidence
Cause 1: expected ('InvalidStateException', 'The certificate authority is in the DELETED state and must be restored to complete this action.'); got HTTP 200 with {'Permissions': [{'Principal': 'acm.amazonaws.com', ...}], 'ResponseMetadata': {'HTTPStatusCode': 200}}.
Cause 2: expected the CSR bytes (HTTP 200) for the DISABLED CA; got botocore.errorfactory.InvalidStateException: 'the certificate authority <arn> is in state DISABLED, which cannot return a certificate signing request'.
Cause 3: expected HTTP 200/empty body for the matching reimport and ('CertificateMismatchException', 'The certificate subject public key info field contains a different public key or key algorithm than the CA certificate signing request.') for the foreign-key reimport; got ('InvalidStateException', 'The certificate authority is not in a valid state for importing a certificate authority certificate.') for both.
Cause 4: ROOT - expected ('InvalidRequestException', 'The CA certificate is not self-signed and hence can not be imported for a CA with type Root.'), got ('CertificateMismatchException', 'Only a self-signed certificate can be imported as a root CA.'). SUBORDINATE - expected ('InvalidRequestException', 'The CA certificate is self-signed and hence can not be imported for a CA with type Subordinate.'), got ('CertificateMismatchException', 'The certificate subject public key info field contains a different public key or key algorithm than the CA certificate signing request.').
Cause 5: expected ('CertificateMismatchException', 'The certificate chain must not include the certificate that you are importing. Check the format of your certificate chain and try again.'); got ('CertificateMismatchException', 'Your certificate chain must not include the private CA certificate that you are importing.').
Cause 6: expected ('ValidationException', 'Certificate chain cannot be empty.'); got {'ResponseMetadata': {'HTTPStatusCode': 200, ...}} with an empty JSON body.

## Steps to Reproduce
1. Cause 1: CreateCertificateAuthority (ROOT), CreatePermission for acm.amazonaws.com, DeleteCertificateAuthority with PermanentDeletionTimeInDays=7, wait for Status DELETED, then ListPermissions / DeletePermission on that CA.
2. Cause 2: create a ROOT CA, activate it, UpdateCertificateAuthority Status=DISABLED, then GetCertificateAuthorityCsr.
3. Cause 3: activate a CA, then ImportCertificateAuthorityCertificate with (a) a certificate reissued for the same CSR and (b) a certificate for a different key pair.
4. Cause 4: ImportCertificateAuthorityCertificate of a CA-signed certificate into a PENDING_CERTIFICATE ROOT CA; and of a self-signed certificate into a PENDING_CERTIFICATE SUBORDINATE CA.
5. Cause 5: ImportCertificateAuthorityCertificate for a SUBORDINATE CA with CertificateChain = the imported certificate followed by the parent certificate.
6. Cause 6: ImportCertificateAuthorityCertificate for a SUBORDINATE CA with Certificate set and CertificateChain omitted.
Replay: the check ids listed in trace_ids.
