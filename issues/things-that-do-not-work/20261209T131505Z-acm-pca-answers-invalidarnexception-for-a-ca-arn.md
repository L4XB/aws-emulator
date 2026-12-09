Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-describe-audit-report-malformed-ca-arn-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-describe-audit-report-malformed-ca-arn-refused acm-pca-tag-certificate-authority-malformed-ca-arn-refused
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|DescribeCertificateAuthorityAuditReport|4xx->4xx|$.__type
Issue-Key: acm-pca|DescribeCertificateAuthorityAuditReport|4xx->4xx|$.message
Issue-Key: acm-pca|TagCertificateAuthority|4xx->4xx|$.__type
Issue-Key: acm-pca|TagCertificateAuthority|4xx->4xx|$.message
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# acm-pca answers InvalidArnException for a CA ARN AWS reports as ResourceNotFoundException 'Could not find specified CA'

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificateAuthorityAuditReport

## Description
Two acm-pca operations that resolve a private CA by `CertificateAuthorityArn` run an extra ARN-SHAPE pre-check of their own before they look the CA up, and answer that pre-check's failure with `InvalidArnException` / "Not a valid arn.". AWS Private CA resolves such an ARN against its CA store and reports the ABSENCE of the authority instead: `ResourceNotFoundException` / "Could not find specified CA". The HTTP status is the same on both sides (400), so the divergence is purely in the error code and message — exactly the two fields a client branches on. There are 2 causes in this bundle, one per operation; both are the same pre-check and both must be closed.

Cause 1 of 2: DescribeCertificateAuthorityAuditReport, with a `CertificateAuthorityArn` that satisfies the modelled `Arn` constraints but names no CA of this service.
  AWS: Smithy: DescribeCertificateAuthorityAuditReport.CertificateAuthorityArn is a required `Arn`, @length 5..200, @pattern ^arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]*:[\w+=,.@-]+(/[\w+=,.@-]+)*$; the operation models InvalidArgsException, InvalidArnException and ResourceNotFoundException, all HTTP 400. The model does not say which of InvalidArnException and ResourceNotFoundException wins for an ARN of this shape — recorded behavior decides it: the recording answers HTTP 400 with `__type` "ResourceNotFoundException" and `message` "Could not find specified CA". That message is FIXED text in its entirety — it interpolates nothing from the request (no ARN, no id), as the emulator's own `CA_NOT_FOUND_MESSAGE` constant and its doc comment already state.
  Emulator: HTTP 400 with `__type` "InvalidArnException" and `message` "Not a valid arn." (the `INVALID_ARN_MESSAGE` constant). The CA store is never consulted, so the request is refused on shape rather than on absence.
  Why: a client that distinguishes "this ARN is garbage, do not retry and do not create" from "no such CA, create it / fall through to a create-or-get path" takes the wrong branch. SDK waiters and error-matchers keyed on ResourceNotFoundException (the idiomatic "does this CA exist?" probe) never fire, and a caller matching on the message sees text AWS never emits for this condition.
  Fix: the operation's validation in the handler — the pre-lookup ARN-shape guard must not pre-empt the CA lookup for this operation; a well-formed-per-model ARN that resolves to no CA must take the existing `not_found(CA_NOT_FOUND_MESSAGE)` path.
  Traces: acm-pca-describe-audit-report-malformed-ca-arn-refused#task#1. Code under the same cause: services/service-com-amazonaws-acmpca-acmprivateca/src/ops/describe_certificate_authority_audit_report.rs lines 161-170 (the guard) vs lines 180-182 (the correct answer), and services/service-com-amazonaws-acmpca-acmprivateca/src/state.rs lines 2889-2914 (parse_certificate_authority_arn), 230 (INVALID_ARN_MESSAGE), 372 (CA_NOT_FOUND_MESSAGE).

Cause 2 of 2: TagCertificateAuthority, same input condition.
  AWS: Smithy: TagCertificateAuthority.CertificateAuthorityArn is a required `Arn` with the same @length 5..200 and the same acm-pca @pattern; the operation models InvalidArnException, InvalidStateException, InvalidTagException, ResourceNotFoundException and TooManyTagsException, all HTTP 400. Recorded behavior: HTTP 400, `__type` "ResourceNotFoundException", `message` "Could not find specified CA" — again entirely fixed text with no request- or state-derived parts.
  Emulator: HTTP 400, `__type` "InvalidArnException", `message` "Not a valid arn.".
  Why: tagging is commonly done right after a create or against an ARN held in configuration; a caller that treats ResourceNotFoundException as "CA gone, re-resolve or recreate" and InvalidArnException as "bad configuration, fail hard" fails hard on a condition AWS reports as a missing resource. The tag write is correctly refused either way, so no state is corrupted — only the diagnosis is wrong.
  Fix: the operation's validation in the handler — same guard, same correction: fall through to the `not_found(CA_NOT_FOUND_MESSAGE)` path the handler already has.
  Traces: acm-pca-tag-certificate-authority-malformed-ca-arn-refused#task#1. Code under the same cause: services/service-com-amazonaws-acmpca-acmprivateca/src/ops/tag_certificate_authority.rs lines 194-201 (the guard) vs lines 224-227 (the correct answer).

Note on scope: `InvalidArnException` is still a real modelled error of this service and other recorded paths rely on it (state.rs documents a recorded `acm-pca.ca-arn-validation-precedes-resource-lookup` case), so the fix is NOT to delete the exception — it is to stop these two operations from preferring it over the CA lookup for an ARN the model's own pattern accepts. No existing open acm-pca issue covers this: the open ones concern IssueCertificate metrics, ImportCertificateAuthorityCertificate basicConstraints, ListTags pagination internals and a service-quotas catalog.

## Evidence
Replay of trace set simparity-wire-aws-v1 (19 fixtures, 142 steps, 140 passed, 2 mismatched).

Cause 1 — fixture acm-pca-describe-audit-report-malformed-ca-arn-refused, step task#1, operation DescribeCertificateAuthorityAuditReport:
  expected status 400, actual status 400
  $.__type: expected 'ResourceNotFoundException', got 'InvalidArnException'
  $.message: expected 'Could not find specified CA', got 'Not a valid arn.'

Cause 2 — fixture acm-pca-tag-certificate-authority-malformed-ca-arn-refused, step task#1, operation TagCertificateAuthority:
  expected status 400, actual status 400
  $.__type: expected 'ResourceNotFoundException', got 'InvalidArnException'
  $.message: expected 'Could not find specified CA', got 'Not a valid arn.'

Both clusters carry affected_count 1 and neither has a stub_path or an owning open issue.

Smithy evidence (services/service-com-amazonaws-acmpca-acmprivateca/smithy-model/com-amazonaws-acmpca-acmprivateca.json): both operations model ResourceNotFoundException ("A resource such as a private CA, S3 bucket, certificate, audit report, or policy cannot be found.", HTTP 400) and InvalidArnException ("The requested Amazon Resource Name (ARN) does not refer to an existing resource.", HTTP 400); CertificateAuthorityArn is required with @length 5..200 and the acm-pca ARN @pattern.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or drive the two steps directly:
2. Cause 1: call DescribeCertificateAuthorityAuditReport with a CertificateAuthorityArn that satisfies the modelled Arn length/pattern but is not a resolvable `arn:<partition>:acm-pca:<region>:<12-digit account>:certificate-authority/<id>` of the store, plus any well-formed 36-character AuditReportId. Observe HTTP 400 with __type 'InvalidArnException' and message 'Not a valid arn.'; AWS answers HTTP 400 with __type 'ResourceNotFoundException' and message 'Could not find specified CA'.
3. Cause 2: call TagCertificateAuthority with the same kind of CertificateAuthorityArn and any valid single-entry Tags list. Observe the same InvalidArnException / 'Not a valid arn.' instead of ResourceNotFoundException / 'Could not find specified CA'.
4. Confirm with the two fixture steps: acm-pca-describe-audit-report-malformed-ca-arn-refused#task#1 and acm-pca-tag-certificate-authority-malformed-ca-arn-refused#task#1.
