Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-describe-audit-report-id-length-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-describe-audit-report-id-length-bounds
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|DescribeCertificateAuthorityAuditReport|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# DescribeCertificateAuthorityAuditReport emits AuditReportId constraint violations pattern-before-length

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificateAuthorityAuditReport

## Description
The emulator builds AWS's standard multi-violation validation body itself and concatenates the clauses for a single member in the wrong order when one member violates both its @length and its @pattern constraint. HTTP status (400) and the error code match; only the `message` text diverges, so the defect is in the shared constraint-violation message builder, not in the operation's own gating.

Cause 1 of 1: DescribeCertificateAuthorityAuditReport, multi-violation clause ordering for one member (fixture acm-pca-describe-audit-report-id-length-bounds, step task#3; the same cluster also covers step task#4).
AWS: Smithy (services/service-com-amazonaws-acmpca-acmprivateca/smithy-model/com-amazonaws-acmpca-acmprivateca.json) DescribeCertificateAuthorityAuditReport input member AuditReportId is @required with @length min 36 / max 36 and @pattern ^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$; the modeled client errors are InvalidArgsException / InvalidArnException / ResourceNotFoundException (all httpError 400). When one supplied value breaks BOTH constraints, the recorded AWS response is a single HTTP 400 whose message reports both violations joined by '; ', with the LENGTH clause first and the PATTERN clause second: "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}". Message anatomy: the FIXED text is "<n> validation errors detected: ", the per-clause frame "Value at '<member>' failed to satisfy constraint: ", the clause bodies "Member must have length less than or equal to <max>" and "Member must satisfy regular expression pattern: <pattern>", the '; ' joiner, and the length-before-pattern ordering. The VARIABLE parts are the violation count, the wire member name taken from the request (auditReportId), and the limit and pattern read from the model's constraints on that member; the offending value itself from any one recording is not part of the template.
Emulator: returns the same 400 and the same two clauses but in the opposite order — pattern clause first, length clause second: "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}; Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36".
Why: the validation message is an asserted-on part of the response. A client, SDK test suite, golden-file comparison or log scraper that matches AWS's text does not match the emulator's, and a caller that parses the first clause to decide which constraint to surface to a user reports the wrong constraint, even though the set of violations found is identical.
Fix: the shared validation-error message builder used by the acm-pca request validation layer — emit a member's violations in AWS's fixed order (length before pattern) instead of checker-registration order, when several constraints on one member fail together.
Traces: acm-pca-describe-audit-report-id-length-bounds#task#3 (representative) and #task#4 (same cluster).

Related, but does NOT cover this: open issue 20261217T045355Z-acm-pca-aws-private-ca-constraint-violation-messages-render-null.md discusses null-value rendering in the same builder and mentions ordering in prose, but its replay key is bound to CreateCertificateAuthorityAssociation (acm-pca-create-ca-association-refusals#task#4) and the replay report attributes no owner to this cluster, so this divergence is still live and unexercised by that issue's pointer.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 271 steps, 268 passed, 3 mismatched, score 98.9%. Cluster divergence_key service=acm-pca|DescribeCertificateAuthorityAuditReport|status=400->400|keys=$.message, affected_count 2 (acm-pca-describe-audit-report-id-length-bounds#task#3, #task#4).

expected_status 400, actual_status 400 — error code matched, $.message value_mismatch:
  expected: "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}"
  actual:   "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}; Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36"

Model evidence: AuditReportId @required, @length {min:36,max:36}, @pattern ^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$ (smithy_query operation=DescribeCertificateAuthorityAuditReport).

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from this checkout.
2. Replay the corpus (replay_wire_corpus) and look at fixture acm-pca-describe-audit-report-id-length-bounds, steps task#3 and task#4.
3. Equivalently, call DescribeCertificateAuthorityAuditReport with a valid CertificateAuthorityArn and an AuditReportId that violates BOTH constraints (longer than 36 characters AND not matching the uuid-style pattern).
4. Observe HTTP 400 with the two constraint clauses emitted pattern-first.
5. Expected: AWS's text with the length clause first and the pattern clause second, joined by '; ', prefixed by "2 validation errors detected: ", with the member name taken from the request and the limit/pattern taken from the model's constraints.
