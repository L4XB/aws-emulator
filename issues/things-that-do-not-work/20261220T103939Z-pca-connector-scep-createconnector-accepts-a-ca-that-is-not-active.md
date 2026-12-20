Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pca-connector-scep.connector-failed-transition-invalid-ca-state
Issue-Shape-Id: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Key: pca-connector-scep.connector-failed-transition-invalid-ca-state|_client_error#7|AssertionError|raise AssertionError(f"expected CreateConnector to be rejected, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Trace-Services: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: af68adb781eb6d3e6378910c9a868b217dea0824

# CreateConnector accepts a CA that is not ACTIVE with 202 and defers the problem to a FAILED connector, where AWS refuses the call with 400 ValidationException

> _Note: this issue was identified against the code base at commit `af68adb781eb6d3e6378910c9a868b217dea0824`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnector

## Description
Cause 1 of 1: CreateConnector does not enforce the "the private CA this connector links must be ACTIVE" precondition synchronously. Failing check: pca-connector-scep.connector-failed-transition-invalid-ca-state.

AWS: CreateConnector resolves the `CertificateAuthorityArn` it is given against Amazon Web Services Private CA and REFUSES the call outright when that CA is in any status other than ACTIVE (the recording uses a CA left in PENDING_CERTIFICATE by creating it and never importing its certificate). The refusal is the operation's modelled `ValidationException` — Smithy: CreateConnector errors include ValidationException, errorKind client, httpError 400; CertificateAuthorityArn is @required with pattern ^arn:aws(-[a-z]+)*:acm-pca:...:certificate-authority/<uuid>$; ValidationException is documented as "An input validation error occurred." The recorded response is HTTP 400, Code `ValidationException`, Message `Validation error detected: Resource(s) are not active: <certificate-authority-arn>.` In that message the fixed text is `Validation error detected: Resource(s) are not active: ` followed by a trailing `.`; the only variable part is the certificate-authority ARN, taken verbatim from the request's `CertificateAuthorityArn` member. No connector record is created, so the CA appears under no entry of ListConnectors. Once the same CA is activated, the identical call succeeds (HTTP 202 with a ConnectorArn), so the refusal is attributable to the CA's status and not to the account being unable to create connectors.

Emulator: the same call returns HTTP 202 with a freshly minted `ConnectorArn` (e.g. `arn:aws:pca-connector-scep:<region>:<account>:connector/<uuid>`) and no error at all. The handler deliberately converts the not-ACTIVE condition into an asynchronous outcome instead of a refusal: it resolves the CA, and on `private_ca.is_not_active()` it merely sets a pending failure reason (`REASON_PRIVATECA_INVALID_STATE`), admits the record with `Status: CREATING`, and lets the clock land it in `FAILED` after the transition span. The CA therefore does show up in ListConnectors, under a connector the call should never have created. Note that an open issue, 20261215T132313Z-pca-connector-scep-createconnector-error-response--r3.md, describes this same precondition as if it were refused with 400 and argues only about which `ValidationException.Reason` it carries; the current code has drifted past that — the synchronous refusal is gone entirely, so that issue does not cover this defect.

Why: a client that creates a connector against a CA it has not yet activated is told the call succeeded and is handed a ConnectorArn. Real AWS gives it a 400 it can act on immediately (activate the CA, retry); the emulator makes it poll GetConnector for up to a transition span before the failure surfaces, and leaves a connector resource and ARN behind that AWS never created — so any "create, then confirm nothing was created" or "create, expect ValidationException" flow inverts, and idempotency tokens, connector counts and ListConnectors all diverge from AWS for the rest of the session.

Fix: the CreateConnector handler's reference-resolution/validation step — the not-ACTIVE branch must return the modelled 400 `ValidationException` with the service's shared "Resource(s) are not active" message over the request's `CertificateAuthorityArn`, before any record is admitted to state, rather than translating it into a pending FAILED transition. The asynchronous-failure path should remain only for the conditions that genuinely surface on the connector (e.g. VPC endpoint resolution, provisioning authorization), per the operation's modelled error set.

Traces: pca-connector-scep.connector-failed-transition-invalid-ca-state. Code citations for the deferring branch: services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_connector.rs:257-280 (is_not_active -> REASON_PRIVATECA_INVALID_STATE), :447-453 and :481-494 (record admitted CREATING with a pending FAILED outcome), :517-519 (202 with ConnectorArn).

## Evidence
Check pca-connector-scep.connector-failed-transition-invalid-ca-state.

Expected (real AWS, as recorded): CreateConnector with CertificateAuthorityArn = an acm-pca CA in PENDING_CERTIFICATE is rejected synchronously —
  HTTP 400
  Error.Code = "ValidationException"
  Error.Message = "Validation error detected: Resource(s) are not active: <ca-arn>."
     (fixed text: "Validation error detected: Resource(s) are not active: " + "."; variable: the CA ARN from the request)
and ListConnectors(MaxResults=1000) contains no entry whose CertificateAuthorityArn is that CA. After the CA is activated, the identical CreateConnector call returns 202 and the connector is listed.

Actual (emulator): the call SUCCEEDED —
  AssertionError: expected CreateConnector to be rejected, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 202, ...}, 'ConnectorArn': 'arn:aws:pca-connector-scep:us-west-2:000000000000:connector/<uuid>'}
No error was raised, a connector record was created for the still-pending CA, and the not-ACTIVE condition is instead scheduled to appear later as Status=FAILED / StatusReason=PRIVATECA_INVALID_STATE. (Region, account id and the connector uuid above are per-environment values, not part of the requirement.)

The check's positive control passes: CreateConnector against an already-ACTIVE CA succeeds and is listed, so the failure is specific to the not-ACTIVE precondition.

## Steps to Reproduce
1. Boot the emulator and point an acm-pca client and a pca-connector-scep client at it in one Region.
2. acm-pca CreateCertificateAuthority (ROOT, RSA_2048/SHA256WITHRSA, any CommonName) and do NOT issue/import its certificate; poll DescribeCertificateAuthority until Status is PENDING_CERTIFICATE.
3. Call pca-connector-scep CreateConnector with CertificateAuthorityArn = that CA's ARN and no other members.
4. Observe HTTP 202 and a ConnectorArn. Expected: HTTP 400 with Code "ValidationException" and Message "Validation error detected: Resource(s) are not active: <that CA ARN>."
5. Call ListConnectors(MaxResults=1000) and observe an entry whose CertificateAuthorityArn is the still-pending CA. Expected: no such entry.
6. Control: activate the CA (GetCertificateAuthorityCsr -> IssueCertificate with the RootCACertificate/V1 template -> GetCertificate -> ImportCertificateAuthorityCertificate, poll until ACTIVE) and repeat step 3 — it succeeds in both AWS and the emulator, confirming the divergence is the not-ACTIVE precondition.
