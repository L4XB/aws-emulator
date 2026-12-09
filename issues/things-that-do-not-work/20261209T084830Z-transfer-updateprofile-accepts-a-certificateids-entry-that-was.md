Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: transfer.update-profile-unimported-certificate-rejected
Issue-Shape-Id: com.amazonaws.transfer#TransferService
Issue-Key: transfer.update-profile-unimported-certificate-rejected|_code_and_message#8|AssertionError|raise AssertionError(f"the call was accepted, expected a refusal: {out!r}")
Issue-Commit: af93e56ab54424a12b08ecb0180959688a61ff90

# transfer UpdateProfile accepts a CertificateIds entry that was never imported, returning 200 instead of 404 ResourceNotFoundException "Unknown certificate <certificateId>"

> _Note: this issue was identified against the code base at commit `af93e56ab54424a12b08ecb0180959688a61ff90`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfile

## Description
One net-new root cause in the transfer emulator, grounded in a failing behavioral check of this suite.

=== Cause 1 of 1: UpdateProfile does not resolve the certificate ids it is given, so an id that names no imported certificate is attached instead of refused ===

AWS: Smithy `UpdateProfile` takes `ProfileId` (@required, @length 19..19, @pattern ^p-([0-9a-f]{17})$) plus the optional list `CertificateIds`, and models `ResourceNotFoundException` (client, httpError 404) alongside `InvalidRequestException` (400) — "This exception is thrown when a resource is not found by the Amazon Web Services Transfer Family service." The certificate ids in that list are references to certificates imported with `ImportCertificate`, so the service resolves each one before the write. Recorded behavior: `UpdateProfile` naming a well-formed but never-imported certificate id (shape `cert-<17 hex>`) is refused with HTTP 404 `ResourceNotFoundException` and the message `Unknown certificate <certificateId>` — the fixed text is `Unknown certificate ` and the single variable part is the unresolvable certificate id taken verbatim from the request's `CertificateIds` — and the refused update changes nothing: `DescribeProfile` still reports exactly the certificate ids the profile held before the call. The same request naming only imported certificate ids succeeds (200, `ProfileId` echoed) and `DescribeProfile` then reports that full set. (Note on the id shown in the replay output: `p-00000000000000003` is one run's generated profile id, not part of any requirement.)

Emulator: `UpdateProfile(ProfileId=<existing profile>, CertificateIds=[<imported cert id>, <never-imported cert id>])` returns HTTP 200 with `{"ProfileId": "<the profile id>"}` and applies the whole list, so the profile is left holding a certificate reference that resolves to nothing. No refusal of any kind is produced: the handler's only failure path is "the profile itself is absent". `CreateProfile` on the same state, and the `ResourceNotFoundException` for an unknown *profile*, both behave correctly — only certificate-reference resolution is missing.

Why: a client that uses the 404 to detect a stale or mistyped certificate id (a re-apply of config whose certificate was deleted, an IaC drift check, a partner-onboarding form validating ids) gets a success instead and believes the attachment landed. Worse, the over-permissive write is destructive: because `CertificateIds` REPLACES the stored list, the dangling id is persisted into the profile, so a later AS2 exchange fails at signing/encryption time with no provisioning-time signal, and the state a client reads back differs from what AWS would ever have allowed to exist. A client comparing emulator and AWS also sees opposite outcomes for the identical request.

Fix: reference validation in the `UpdateProfile` handler of the transfer service crate — resolve every entry of `CertificateIds` against the service's imported-certificate store before mutating the profile, and raise the modeled `ResourceNotFoundException` (404) with the `Unknown certificate <id>` sentence for the first entry that does not resolve, leaving the profile's attachments untouched. The same rule belongs on `CreateProfile`'s `CertificateIds` and on the connector/agreement members that reference certificate ids, so the two paths agree.

Traces: transfer.update-profile-unimported-certificate-rejected.

Note: open issue 20261022T202037Z-transfer-input-validation-authorization-and-reference-data-diverge.md collects other over-permissive transfer control-plane writes (CreateConnector Url, CreateUser LOGICAL home directory, ImportSshPublicKey duplicates, IAM denials, DescribeAccess classification, reference data) but says nothing about certificate-reference resolution on profiles, so it does not cover this cause.

## Evidence
Expected (AWS / recording): UpdateProfile(ProfileId=<profile created with CertificateIds=[first]>, CertificateIds=[first, ghost]) where `ghost` is a well-formed `cert-<17 hex>` id that was never imported -> HTTP 404, Error.Code `ResourceNotFoundException`, Error.Message `Unknown certificate <ghost>` (fixed text `Unknown certificate `, variable part = the request's unresolvable certificate id); DescribeProfile(ProfileId)['Profile']['CertificateIds'] still == [first]. A follow-up UpdateProfile(CertificateIds=[first, second]) with both ids imported -> HTTP 200 echoing ProfileId, and DescribeProfile then reports both.

Actual (emulator): the refusal leg returns HTTP 200 with body {'ProfileId': '<profile id>'} — replay output: `AssertionError: the call was accepted, expected a refusal: {'ProfileId': 'p-00000000000000003', 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '35', ...}}}` (check_transfer_update_profile_unimported_certificate_rejected.py line 93 -> _code_and_message line 60). The unresolvable id is persisted into the profile's CertificateIds because the handler applies the list unconditionally.

Code: services/service-com-amazonaws-transfer-transferservice/src/ops/update_profile.rs lines 169-178 — the only refusal is the profile lookup (`guard.profiles.get_mut(...)` -> ResourceNotFoundException/unknown_profile), after which the comment states "Nothing can be refused past here" and `stored.apply_certificate_ids(input.certificate_ids)` writes the request's list verbatim; the imported-certificate store is never consulted.

Model: smithy_query(operation="UpdateProfile") on services/service-com-amazonaws-transfer-transferservice/smithy-model/com-amazonaws-transfer-transferservice.json -> errors include ResourceNotFoundException (errorKind client, httpError 404) and InvalidRequestException (400); input members ProfileId (required) and CertificateIds (list).

## Steps to Reproduce
1. Boot the emulator and point botocore's transfer client at it.
2. Import two certificates: first = transfer.import_certificate(Usage='SIGNING', Certificate=<self-signed PEM>)['CertificateId']; second = same with another PEM. Both ids match cert-[0-9a-f]{17}.
3. pid = transfer.create_profile(As2Id=<unique>, ProfileType='PARTNER', CertificateIds=[first])['ProfileId'].
4. ghost = 'cert-' + uuid.uuid4().hex[:17]  (well formed, never imported).
5. Call transfer.update_profile(ProfileId=pid, CertificateIds=[first, ghost]). Observe HTTP 200 and {'ProfileId': pid} instead of HTTP 404 ResourceNotFoundException with message 'Unknown certificate ' + ghost.
6. Call transfer.describe_profile(ProfileId=pid) and inspect ['Profile']['CertificateIds']: the dangling ghost id is now attached, where AWS leaves [first] untouched.
7. Call transfer.update_profile(ProfileId=pid, CertificateIds=[first, second]) — this legal leg must succeed and DescribeProfile must then report both imported ids.
