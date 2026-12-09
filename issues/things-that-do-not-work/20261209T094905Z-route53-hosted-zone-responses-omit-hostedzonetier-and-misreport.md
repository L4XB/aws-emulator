Issue-Source: trace-sweep-divergence
Issue-Trace: route53-change-guardrail-occlusion-enable-disable
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-change-guardrail-occlusion-enable-disable route53-get-dnssec-private-zone route53-get-dnssec-zone-id-length-bound
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ALIAS_TARGET_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.ResourceRecordSetCount
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Config.HostedZoneTier
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Config.HostedZoneTier
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Related: 20261208T211403Z-route53-hostedzone-features-is-served-as-a-fixed.md
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# route53 hosted-zone responses omit HostedZoneTier and misreport the Features block

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
Every operation that serializes a HostedZone structure renders Config and Features from defaults rather than from the zone's own state: HostedZoneConfig.HostedZoneTier is never emitted, the whole Features subtree is sometimes emitted empty, and where it is populated the per-guardrail statuses and AcceleratedRecoveryStatus do not reflect what the zone was created with or updated to. 5 net-new causes, all in service route53.

Related but not covering: open issue 20261208T211403Z-route53-hostedzone-features-is-served-as-a-fixed.md reports the same serializer family on OTHER fixture steps (its replay keys are the unqualified Features/AcceleratedRecoveryStatus paths on route53-hosted-zone-comment-tags-and-not-found, route53-hosted-zone-accelerated-recovery-toggle and the unsigned/presigned fixture). None of the five clusters below is claimed by it — they are different fixtures and, for causes 2 and 3, a different symptom (an EMPTY Features element and a missing HostedZoneTier, not a fixed default block). A fixer closing that issue must still re-replay the steps named here.

Cause 1 of 5: GetHostedZone reports every ChangeGuardrail as DISABLED and omits AcceleratedRecoveryStatus for a zone created with guardrails armed.
AWS: Smithy: GetHostedZone returns `HostedZone` -> HostedZone whose optional `Features` -> HostedZoneFeatures carries AcceleratedRecoveryStatus and ChangeGuardrails (a list of ChangeGuardrail{Name: ChangeGuardrailName, Status: ChangeGuardrailStatus}, both required); ChangeGuardrailName enumerates NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK, and both CreateHostedZone and UpdateHostedZoneFeatures accept a ChangeGuardrails input list. The recording shows a zone whose NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK are ENABLED reporting exactly that, with AcceleratedRecoveryStatus present and DISABLED.
Emulator: those two guardrails come back DISABLED and AcceleratedRecoveryStatus is absent — the response reflects a fixed table, not the zone's configuration.
Why: a client cannot read back the guardrails it armed. Code that enables a guardrail and polls the zone to confirm never converges and concludes record-level protection is unavailable; a client that trusts the report believes NS checks are off when they are on and allows a change AWS would refuse.
Fix: the hosted-zone state must record per-guardrail status from CreateHostedZone/UpdateHostedZoneFeatures input, and the GetHostedZone HostedZone/Features serializer must render from it.
Traces: route53-change-guardrail-occlusion-enable-disable#task#3 (cluster also covers task#5 and task#7).

Cause 2 of 5: CreateHostedZone omits HostedZoneConfig.HostedZoneTier and serializes an EMPTY Features element.
AWS: Smithy: CreateHostedZone (POST /2013-04-01/hostedzone, success 201) returns required `HostedZone`; HostedZone.Config -> HostedZoneConfig carries HostedZoneTier -> enum HostedZoneTier with values STANDARD and ADVANCED. The recording shows the 201 body carrying Config.HostedZoneTier = STANDARD and a populated Features element: PublicDNSFallbackStatus DISABLED, ChangeHistory.Status DISABLED and the full ChangeGuardrails list (NS_FORMAT_CHECK ENABLED, the others DISABLED).
Emulator: Config has no HostedZoneTier member at all and Features is serialized as an empty element (`type_mismatch (expected {...}, got '')`).
Why: the tier decides which Route 53 features a zone may use, so a client that provisions a zone and records its tier gets nothing, and later tier-gated logic cannot run; an empty Features element tells the caller the zone has no feature configuration when in fact it has the default set, so a baseline captured from the create response is unusable for later drift comparison.
Fix: the CreateHostedZone handler's HostedZone serializer and the zone state it initialises — seed and emit the tier (STANDARD by default) and the default Features content.
Traces: route53-get-dnssec-private-zone#setup#2.

Cause 3 of 5: GetHostedZone omits HostedZoneConfig.HostedZoneTier and serializes an EMPTY Features element for the same zone.
AWS: Smithy: GetHostedZone returns the same HostedZone structure; the recording shows Config.HostedZoneTier = STANDARD and the populated Features element on the read path too, so the tier and the default feature set are durable zone state and not a create-time echo.
Emulator: same divergence as cause 2 on the read path — no HostedZoneTier, Features empty.
Why: the tier is unreadable for the lifetime of the zone, so no client can discover it at all; and a read-modify-write client that writes back what it reads propagates an empty feature set.
Fix: the GetHostedZone handler's HostedZone serializer — it should share one serialization path with CreateHostedZone rather than building Config/Features separately.
Traces: route53-get-dnssec-private-zone#task#4.

Cause 4 of 5: CreateHostedZone reports armed guardrails as DISABLED and omits AcceleratedRecoveryStatus.
AWS: Smithy: CreateHostedZone accepts a `ChangeGuardrails` input list (@length min 1) and returns the resulting HostedZone; the recording shows the 201 body reporting NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK as ENABLED and AcceleratedRecoveryStatus as DISABLED.
Emulator: both guardrails come back DISABLED and AcceleratedRecoveryStatus is absent — the ChangeGuardrails input is dropped rather than stored.
Why: the create response is the caller's confirmation that the zone was created as requested. Reporting the guardrails off means the client either retries the creation or proceeds believing protection it asked for is absent.
Fix: CreateHostedZone must persist the ChangeGuardrails input on the zone and serialize it back, and must seed AcceleratedRecoveryStatus as DISABLED.
Traces: route53-get-dnssec-zone-id-length-bound#setup#1.

Cause 5 of 5: after a guardrail/feature sequence, GetHostedZone reports the wrong ResourceRecordSetCount and inverted guardrail statuses.
AWS: Smithy: HostedZone.ResourceRecordSetCount is the number of record sets in the zone; the recording shows 2 at this point of the sequence, with NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK ENABLED, ALIAS_TARGET_CHECK DISABLED and AcceleratedRecoveryStatus DISABLED.
Emulator: reports ResourceRecordSetCount 4, those two guardrails DISABLED, ALIAS_TARGET_CHECK ENABLED and no AcceleratedRecoveryStatus. The count is 4 because the record-set change AWS refuses at this point was accepted (that refusal is filed separately as the change-guardrail enforcement issue); the guardrail statuses are inverted relative to the zone's configuration.
Why: a client reconciling a zone sees two record sets it never successfully created and a guardrail configuration that is the opposite of what it set, so any inventory, drift check or safety decision taken from this response is wrong.
Fix: the GetHostedZone HostedZone serializer plus the zone's guardrail state (as in cause 1); the count follows from enforcing the guardrail on ChangeResourceRecordSets.
Traces: route53-change-guardrail-occlusion-enable-disable#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 (80 fixtures, 566 steps, 496 passed, 69 mismatched, score 87.6%). All 5 bundled clusters are verdict=mismatch on route53 with matching statuses (200->200 / 201->201); only the HostedZone subtree diverges.

1) route53-change-guardrail-occlusion-enable-disable#task#3 (GetHostedZone, cluster also covers task#5, task#7): $.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None); ...ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED'); ...ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status: value_mismatch (expected 'ENABLED', got 'DISABLED').
2) route53-get-dnssec-private-zone#setup#2 (CreateHostedZone, 201->201): $.CreateHostedZoneResponse.HostedZone.Config.HostedZoneTier: missing (expected 'STANDARD', got None); $.CreateHostedZoneResponse.HostedZone.Features: type_mismatch (expected {'PublicDNSFallbackStatus': 'DISABLED', 'ChangeHistory': {'Status': 'DISABLED'}, 'ChangeGuardrails': {'ChangeGuardrail': [{'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, {'Name': 'NS_FORMAT_CHECK', 'Status': 'ENABLED'}, {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}]}}, got '').
3) route53-get-dnssec-private-zone#task#4 (GetHostedZone, 200->200): the same two divergences on $.GetHostedZoneResponse.HostedZone.Config.HostedZoneTier and $.GetHostedZoneResponse.HostedZone.Features.
4) route53-get-dnssec-zone-id-length-bound#setup#1 (CreateHostedZone, 201->201): $.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None); ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status and ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status: expected 'ENABLED', got 'DISABLED'.
5) route53-change-guardrail-occlusion-enable-disable#task#12 (GetHostedZone, 200->200): $.GetHostedZoneResponse.HostedZone.ResourceRecordSetCount: value_mismatch (expected '2', got '4'); Features.AcceleratedRecoveryStatus missing; NS_DELEGATION_AUTHORITY_CHECK and NS_FORMAT_CHECK expected 'ENABLED' got 'DISABLED'; ALIAS_TARGET_CHECK expected 'DISABLED' got 'ENABLED'.

Model evidence: com.amazonaws.route53#HostedZoneTier is an enum with values STANDARD and ADVANCED; HostedZone.Features -> HostedZoneFeatures{AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, ChangeGuardrails}; ChangeGuardrail{Name, Status} both required; ChangeGuardrailName enumerates NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK; CreateHostedZone and UpdateHostedZoneFeatures both take a ChangeGuardrails input list.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: fixture route53-change-guardrail-occlusion-enable-disable, step task#3 (also task#5, task#7) — GetHostedZone on a zone whose NS guardrails are armed; diff $.GetHostedZoneResponse.HostedZone.Features against the fixture.
4. Cause 2: fixture route53-get-dnssec-private-zone, step setup#2 — CreateHostedZone for a private zone; the 201 body has no Config.HostedZoneTier and an empty Features element.
5. Cause 3: same fixture, step task#4 — GetHostedZone on that zone; the same two members diverge on the read path.
6. Cause 4: fixture route53-get-dnssec-zone-id-length-bound, step setup#1 — CreateHostedZone with guardrails armed; the 201 body reports them DISABLED and omits AcceleratedRecoveryStatus.
7. Cause 5: fixture route53-change-guardrail-occlusion-enable-disable, step task#12 — GetHostedZone after the guardrail sequence; ResourceRecordSetCount is 4 instead of 2 and the guardrail statuses are inverted.
