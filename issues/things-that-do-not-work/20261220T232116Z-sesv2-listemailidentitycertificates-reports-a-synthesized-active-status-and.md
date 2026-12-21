Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-identity-certificate-association-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-identity-certificate-association-lifecycle
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|ListEmailIdentityCertificates|2xx->2xx|$.Certificates[*].CertificateExpiryTime
Issue-Key: sesv2|ListEmailIdentityCertificates|2xx->2xx|$.Certificates[*].Status
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 8cadfbf86a4f4d2f17613b7fba07a6eced1c2245

# sesv2 ListEmailIdentityCertificates reports a synthesized ACTIVE status and expiry time for an S/MIME association AWS reports as FAILED with no CertificateExpiryTime

> _Note: this issue was identified against the code base at commit `8cadfbf86a4f4d2f17613b7fba07a6eced1c2245`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEmailIdentityCertificates

## Description
ListEmailIdentityCertificates does not report the real state of an S/MIME certificate association: it reports every association as ACTIVE and always emits a CertificateExpiryTime, so a client can never observe an association that did not complete and can never tell "no expiry known" from "expires at T". Two causes, both on fixture sesv2-identity-certificate-association-lifecycle.

Cause 1 of 2: the association status is hard-reported as ACTIVE instead of the association's actual terminal state (FAILED).
  AWS: Smithy: IdentityCertificate.Status targets the enum IdentityCertificateStatus with values PROVISIONING | INACTIVE | DEPROVISIONING | ACTIVE | FAILED, documented as "The status of the certificate association. A status of ACTIVE indicates that the certificate is ready to use for signing." ACTIVE is therefore one outcome of a lifecycle, not a constant: an association that cannot be completed settles in FAILED. The recording for this lifecycle shows the association reaching Status FAILED by the time it is listed, and the response status is 200 (ListEmailIdentityCertificates http code 200) in both the recorded and the emulated case — the divergence is purely in the reported state. Hypothesis: the emulator has no lifecycle for the association at all and stamps ACTIVE at creation time, so no input can ever produce PROVISIONING, DEPROVISIONING, INACTIVE or FAILED.
  Emulator: the Certificates[0] entry comes back with Status 'ACTIVE' where the recording has 'FAILED' ($.Certificates[0].Status: value_mismatch, expected 'FAILED', got 'ACTIVE'), HTTP 200.
  Why: a client that polls ListEmailIdentityCertificates to decide whether an S/MIME identity is ready for signing sees a ready certificate that never became usable. Failure is unobservable through this API, so retry/alarm logic keyed on FAILED never fires and code keyed on ACTIVE proceeds to sign with a certificate the service never provisioned. Code that switches on the enum is also never exercised for any value other than ACTIVE.
  Fix: the certificate-association state in the sesv2 identity state, plus the ListEmailIdentityCertificates handler that projects it — the association's status must be stored and advanced by the association lifecycle and then echoed, not substituted with a literal ACTIVE at serialization time.
  Traces: sesv2-identity-certificate-association-lifecycle#task#5.

Cause 2 of 2: CertificateExpiryTime is always populated, including for an association that has no issued certificate behind it.
  AWS: Smithy: IdentityCertificate.CertificateExpiryTime targets Timestamp and is NOT required (the IdentityCertificate structure marks no member required), documented as "The timestamp after which the certificate is no longer valid." An association with no valid certificate behind it has no such instant, and the recording shows AWS omitting the member entirely from the Certificates entry on both the task#5 and the task#7 listing. Status and CertificateExpiryTime move together in the recording: the member is absent for the non-ACTIVE association.
  Emulator: the member is present and carries a synthesized epoch value ($.Certificates[0].CertificateExpiryTime: type_mismatch, expected None, got a numeric timestamp — 1821085861 in this run, which is a per-run generated value, not a requirement). Both listings in the fixture show it, so the member is emitted unconditionally rather than only when an expiry is known.
  Why: CertificateExpiryTime is the field renewal and expiry-alarm logic reads. An unconditional value makes a client believe it holds a certificate valid until a far-future date, so it never renews and never treats the association as unusable; code that branches on the member's absence (the documented "no valid certificate" case) is dead. The value is also internally inconsistent with the FAILED/ACTIVE confusion in Cause 1 — a certificate that was never issued cannot have an expiry.
  Fix: the ListEmailIdentityCertificates serializer for IdentityCertificate (and the state it reads) — CertificateExpiryTime must be optional and emitted only when the association actually carries an issued certificate with a known not-after instant, not defaulted at response-build time.
  Traces: sesv2-identity-certificate-association-lifecycle#task#5, sesv2-identity-certificate-association-lifecycle#task#7.

No already-open issue covers either cause: the open sesv2 certificate-adjacent issue 20261220T221525Z-acm-sesv2-acm-describecertificate-inuseby-names-an-ses.md is about ACM DescribeCertificate's InUseBy naming an SES holder, a different operation and a different service surface, and it does not carry these replay keys.

## Evidence
Fixture sesv2-identity-certificate-association-lifecycle, replayed against the emulator (both steps answered HTTP 200, expected HTTP 200 — the divergence is in the response body):

Step task#5 — ListEmailIdentityCertificates:
  $.Certificates[0].Status: value_mismatch (expected 'FAILED', got 'ACTIVE')
  $.Certificates[0].CertificateExpiryTime: type_mismatch (expected None, got 1821085861)

Step task#7 — ListEmailIdentityCertificates:
  $.Certificates[0].CertificateExpiryTime: type_mismatch (expected None, got 1821085861)

Expected shape of the Certificates entry (recorded AWS): Status is the association's real lifecycle state, here 'FAILED'; CertificateExpiryTime is ABSENT from the entry.
Actual shape (emulator): Status is always 'ACTIVE'; CertificateExpiryTime is always present with a generated epoch-seconds value (1821085861 is this run's value and is not itself a requirement).

Model basis (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json):
  com.amazonaws.sesv2#IdentityCertificate — members FromAddress, Status, CertificateArn, CertificateExpiryTime; NONE required.
  com.amazonaws.sesv2#IdentityCertificateStatus — enum values PROVISIONING, INACTIVE, DEPROVISIONING, ACTIVE, FAILED.
  IdentityCertificate$Status doc: "The status of the certificate association. A status of ACTIVE indicates that the certificate is ready to use for signing."
  IdentityCertificate$CertificateExpiryTime doc: "The timestamp after which the certificate is no longer valid."
  ListEmailIdentityCertificates: POST /v2/email/identity/certificates/list, success code 200, errors BadRequestException(400) / NotFoundException(404) / TooManyRequestsException(429).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay wire fixture `sesv2-identity-certificate-association-lifecycle` (trace set simparity-wire-aws-v1).
3. Observe step `task#5`: the fixture creates an email identity, drives an S/MIME certificate association through its lifecycle, then calls ListEmailIdentityCertificates for that identity. The response is 200 in both cases, but Certificates[0].Status comes back 'ACTIVE' where the recording has 'FAILED', and Certificates[0].CertificateExpiryTime is present where the recording omits it.
4. Observe step `task#7`: a later ListEmailIdentityCertificates for the same identity again carries CertificateExpiryTime where the recording omits it.
5. Equivalent by hand: CreateEmailIdentity for a domain, associate an S/MIME certificate whose association cannot complete, then `aws sesv2 list-email-identity-certificates --email-identity <identity>`. AWS returns the entry with Status FAILED and no CertificateExpiryTime key; the emulator returns Status ACTIVE and a populated CertificateExpiryTime.
