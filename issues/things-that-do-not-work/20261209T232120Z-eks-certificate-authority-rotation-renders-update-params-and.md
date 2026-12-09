Issue-Source: trace-sweep-divergence
Issue-Trace: cluster-trust-bundle-rotation-and-kro-capability-lifecycle
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cluster-trust-bundle-rotation-and-kro-capability-lifecycle
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|CreateCertificateAuthority|2xx->2xx|$.update.params[*]
Issue-Key: eks|CreateCertificateAuthority|2xx->2xx|$.update.params[*].type
Issue-Key: eks|CreateCertificateAuthority|2xx->2xx|$.update.params[*].value
Issue-Key: eks|DescribeCertificateAuthority|2xx->2xx|$.certificateAuthority.scheduledEvents
Issue-Key: eks|DescribeCertificateAuthority|2xx->2xx|$.certificateAuthority.rollbackAvailable
Issue-Key: eks|DeleteCertificateAuthority|2xx->2xx|$.update.params[*]
Issue-Key: eks|DescribeUpdate|2xx->2xx|$.update.params[*]
Issue-Commit: 8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7

# eks certificate-authority rotation renders Update params and CertificateAuthority fields unlike AWS

> _Note: this issue was identified against the code base at commit `8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority

## Description
Five net-new wire divergences in the EKS certificate-authority (trust-bundle rotation) surface: the Update records returned by CA mutations carry the wrong update-param types and drop params, and the CertificateAuthority object itself carries a scheduledEvents object AWS omits and reports rollbackAvailable false where AWS reports true. None is marked owned by an open issue. Related but distinct open issues: 20261208T083400Z-eks-the-certificate-authority-lifecycle-after-the-in.md (the lifecycle being unreachable after the IN_USE refusal) and 20261205T033635Z-eks-5-net-new-root-causes-no-multi.md (asynchronous CA settlement); neither covers the Update params or the two CertificateAuthority members below.

Cause 1 of 5: CreateCertificateAuthority's Update reports the wrong param types and omits the trusted-CA param.
AWS: Smithy — CreateCertificateAuthority returns {update: Update}; Update.params is a list of UpdateParam whose type targets the UpdateParamType enum, which includes ActiveCertificateAuthority, TrustedCertificateAuthorities, CertificateAuthorityId and SigningStatus. Recorded behavior: creating a successor CA answers 200 with update.params containing TWO entries — one of type 'ActiveCertificateAuthority' whose value is the id of the CA that is the cluster's signer, and one of type 'TrustedCertificateAuthorities' whose value is the comma-and-space-joined list of all CA ids the cluster now trusts. The param types are fixed enum tokens; the values are CA ids taken from cluster state.
Emulator: update.params has a single entry of type 'CertificateAuthorityId' whose value is the newly created CA's own id; the ActiveCertificateAuthority and TrustedCertificateAuthorities params are not emitted.
Why: a client driving a CA rotation reads these params to learn which CA is the active signer and which CAs the cluster trusts after the change — the whole point of the Update record. With a single CertificateAuthorityId param it cannot tell the active signer from the new CA, so rotation orchestration (activate successor, verify trust distribution, retire outgoing) cannot be written against the emulator at all, and an UpdateParamType value real AWS never uses on this path reaches enum-matching client code.
Fix: the Update construction in the CreateCertificateAuthority handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_certificate_authority.rs) — emit ActiveCertificateAuthority (the current signer's id) and TrustedCertificateAuthorities (the joined trusted-id list) instead of CertificateAuthorityId.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#14.

Cause 2 of 5: DescribeCertificateAuthority returns a scheduledEvents object AWS omits.
AWS: Smithy — CertificateAuthority.scheduledEvents targets CertificateAuthorityScheduledEvents, 'The scheduled auto-activation events for the certificate authority, computed from its validity period'. Recorded behavior: for the CA in the state this step reads, the response does NOT include scheduledEvents — the member is absent, because no auto-activation is scheduled for it.
Emulator: the response carries scheduledEvents with firstAutoActivation and finalAutoActivation timestamps.
Why: scheduledEvents present means EKS will auto-activate this CA at a stated time. A client that reads the member to decide whether an automatic rotation is pending sees a scheduled rotation that does not exist, and may cancel or pre-empt it.
Fix: the CertificateAuthority serializer / CA state in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_certificate_authority.rs) — only emit scheduledEvents for a CA that actually has auto-activation scheduled.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#13.

Cause 3 of 5: DescribeCertificateAuthority reports rollbackAvailable false where AWS reports true.
AWS: Smithy — CertificateAuthority.rollbackAvailable (BoxedBoolean), 'Indicates whether CA rollback is still available for this certificate authority. After you activate a successor CA, rollback lets you revert to the outgoing CA for a limited' period. Recorded behavior: after a successor CA has been activated, the describe of the CA involved in the rotation returns rollbackAvailable true, i.e. the rollback window is open.
Emulator: rollbackAvailable is false for that same CA at that same point in the rotation.
Why: the member is the gate a client checks before attempting a revert. Reported false, the client believes the rollback window has closed and will not attempt the recovery path that real AWS still allows — a failed rotation becomes unrecoverable.
Fix: the rollback-window computation behind rollbackAvailable in the CA state of the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_certificate_authority.rs) — derive it from the activation of the successor CA rather than hard-coding false.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#25.

Cause 4 of 5: DeleteCertificateAuthority's Update omits the SigningStatus param.
AWS: Smithy — DeleteCertificateAuthority returns {update: Update}; UpdateParamType includes SigningStatus, and CertificateAuthority.signingStatus documents NOT_USED as 'trusted by the cluster ... but isn't the signer'. Recorded behavior: deleting a retired CA answers 200 with update.params carrying TWO entries, the second of type 'SigningStatus' with value 'NOT_USED' — fixed param type, and the value taken from the CA's signing status in state.
Emulator: only the first param is emitted; params[1] (SigningStatus / NOT_USED) is missing.
Why: a client confirms from this param that the CA being deleted is not the cluster's signer before proceeding. Without it the confirmation is unavailable and a rotation workflow cannot verify it is deleting the outgoing CA rather than the active one.
Fix: the Update construction in the DeleteCertificateAuthority handler in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/delete_certificate_authority.rs).
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#28.

Cause 5 of 5: DescribeUpdate replays the same Update with the SigningStatus param still missing.
AWS: Smithy — DescribeUpdate returns the stored Update, including its params. Recorded behavior: describing the CA-deletion update returns the same two params, including {type: 'SigningStatus', value: 'NOT_USED'}.
Emulator: params[1] is missing from the describe as well, so the omission is in the persisted Update, not only in the mutation's response.
Why: a client that polls DescribeUpdate (the normal way to follow an asynchronous EKS update) never sees the param, so the gap is not recoverable by re-reading; every param-driven assertion on the update's history fails.
Fix: the persisted Update record and its serializer, reached from DescribeUpdate in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_update.rs) — store the full param list produced by the CA mutation.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#29.

## Evidence
Cause 1 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#14 CreateCertificateAuthority (200/200): $.update.params[0].type value_mismatch — expected 'ActiveCertificateAuthority', got 'CertificateAuthorityId'; $.update.params[0].value value_mismatch — expected the active signer's CA id, got the new CA's own id; $.update.params[1] missing — expected {'type': 'TrustedCertificateAuthorities', 'value': '<ca-id>, <ca-id>'}, got None.
Cause 2 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#13 DescribeCertificateAuthority (200/200): $.certificateAuthority.scheduledEvents type_mismatch — expected None, got {'firstAutoActivation': <epoch>, 'finalAutoActivation': <epoch>}.
Cause 3 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#25 DescribeCertificateAuthority (200/200): $.certificateAuthority.rollbackAvailable value_mismatch — expected True, got False.
Cause 4 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#28 DeleteCertificateAuthority (200/200): $.update.params[1] missing — expected {'type': 'SigningStatus', 'value': 'NOT_USED'}, got None.
Cause 5 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#29 DescribeUpdate (200/200): $.update.params[1] missing — expected {'type': 'SigningStatus', 'value': 'NOT_USED'}, got None.

## Steps to Reproduce
1. Replay fixture cluster-trust-bundle-rotation-and-kro-capability-lifecycle, steps task#13, task#14, task#25, task#28 and task#29.
2. By hand on an ACTIVE cluster: eks.create_certificate_authority(clusterName=<c>, ...) — assert the returned update.params contains {'type':'ActiveCertificateAuthority','value':<current signer CA id>} and {'type':'TrustedCertificateAuthorities','value':'<id>, <id>'}, and contains no 'CertificateAuthorityId' param.
3. eks.describe_certificate_authority(clusterName=<c>, id=<the new CA>) before any auto-activation is scheduled — assert 'scheduledEvents' is absent from certificateAuthority.
4. Activate the successor CA, then eks.describe_certificate_authority on the CA involved in the rotation — assert rollbackAvailable is True while the rollback window is open.
5. eks.delete_certificate_authority(clusterName=<c>, id=<the retired CA>) — assert update.params includes {'type':'SigningStatus','value':'NOT_USED'}; then eks.describe_update(name=<c>, updateId=<that update id>) and assert the same param is present in the stored update.
