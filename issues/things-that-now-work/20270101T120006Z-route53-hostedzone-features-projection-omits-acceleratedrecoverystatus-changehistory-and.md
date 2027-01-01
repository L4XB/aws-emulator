Issue-Source: trace-sweep-divergence
Issue-Trace: record-change-list-record-name-length-bound
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: record-change-list-record-name-length-bound record-change-list-submitted-time-pattern-bounds record-protection-list-zone-id-and-start-name-length-bounds route53-advanced-zone-change-history-batch-and-record-changes route53-deactivate-ksk-name-length-on-own-zone route53-get-dnssec-zone-id-length-bound route53-hosted-zone-change-batch-id-length-bounds route53-hosted-zone-tier-change-refusals-and-dry-run route53-change-guardrail-occlusion-enable-disable route53-reusable-delegation-set-from-zone-already-reusable-refused route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone route53-get-dnssec-private-zone route53-hosted-zone-comment-tags-and-not-found route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ACTIVE_DELEGATION_CHECK"]
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ACTIVE_RECORD_CHECK"]
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ALIAS_TARGET_CHECK"]
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_OCCLUSION_CHECK"]
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeHistory
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ACTIVE_DELEGATION_CHECK"]
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ACTIVE_RECORD_CHECK"]
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ALIAS_TARGET_CHECK"]
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_OCCLUSION_CHECK"]
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeHistory
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|CreateHostedZone|2xx->2xx|$.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|GetHostedZone|2xx->2xx|$.GetHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.AcceleratedRecoveryStatus
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status
Issue-Key: route53|UpdateHostedZoneComment|2xx->2xx|$.UpdateHostedZoneCommentResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status
Issue-Related: 20261230T095419Z-route53-create-operation-location-headers-announce-an-internal.md
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 7326f49efb88e1118700f652c22960b97f193b53

# route53 HostedZone.Features projection omits AcceleratedRecoveryStatus, ChangeHistory and guardrails

> _Note: this issue was identified against the code base at commit `7326f49efb88e1118700f652c22960b97f193b53`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
EIGHT net-new wire causes in service route53, all one fault: the HostedZone.Features structure the emulator derives for a hosted zone is incomplete and partly hard-coded, so the create path, the read path and the comment-update path all project a Features block that disagrees with AWS. All EIGHT must be closed before submitting.

Model basis used throughout (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZone.Features -> HostedZoneFeatures {AcceleratedRecoveryStatus -> AcceleratedRecoveryStatus enum [ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED], PublicDNSFallbackStatus -> FeatureStatus [ENABLED, DISABLED, ENABLING, DISABLING], ChangeHistory -> ChangeHistoryFeature {Status -> FeatureEnablement (ENABLED = Change History is on for the zone, DISABLED = off; 'Route 53 turns Change History on or off when the hosted zone moves to or from a tier that includes it'), RetentionStartsAt (returned only when Status is ENABLED)}, FailureReasons, ChangeGuardrails (list, @length min 1) of ChangeGuardrail {Name required -> ChangeGuardrailName [NS_FORMAT_CHECK, NS_DELEGATION_AUTHORITY_CHECK, NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK], Status required -> ChangeGuardrailStatus [ENABLED, DISABLED]}}. CreateHostedZone additionally takes an input member ChangeGuardrails (list, @length min 1), so which guardrails a new zone carries and in which status is a property of the request and of the zone's tier, never a constant. The values asserted below are recorded behavior only.

Context on prior issues: 20261229T012553Z-route53-serves-hostedzone-features-as-an-empty-element.md (open) covers the case where Features is serialized as an EMPTY element on the private-zone create/read paths and in the list projection, and 20261230T095419Z-route53-listhostedzones-projects-every-row-s-hostedzone-features.md (open) covers the same for ListHostedZones. Neither covers the causes below: here Features IS serialized as a structure, and the replay reports no cluster of these steps as owned by either issue. No open issue names AcceleratedRecoveryStatus or a wrong ChangeGuardrail Status anywhere.

Cause 1 of 8: CreateHostedZone omits Features.AcceleratedRecoveryStatus on the public-zone create path.
AWS: Smithy HostedZoneFeatures.AcceleratedRecoveryStatus -> AcceleratedRecoveryStatus ('The current status of accelerated recovery for the hosted zone'); recorded behavior only for the value — the recorded 201 CreateHostedZone body for a zone created without accelerated recovery carries AcceleratedRecoveryStatus=DISABLED, i.e. the member is always present and states that the feature is applicable-but-off.
Emulator: the 201 body's Features structure has no AcceleratedRecoveryStatus member at all (replay: missing, expected 'DISABLED', got None).
Why: a client that enables accelerated recovery and then polls the zone for the ENABLING -> ENABLED (or ENABLE_FAILED / ENABLING_HOSTED_ZONE_LOCKED) progression has no baseline to poll from; an absent member is indistinguishable from 'this deployment does not know the feature', so generated clients deserialize Option::None and feature-gating code takes the wrong branch.
Fix: the CreateHostedZone handler's Features projection and the hosted-zone feature state it initialises (the operation's handler plus the service's state module) — initialise and always project AcceleratedRecoveryStatus for a newly created zone.
Traces: record-change-list-record-name-length-bound#setup#1 (cluster representative; 8 affected steps, also record-change-list-submitted-time-pattern-bounds#setup#1, record-protection-list-zone-id-and-start-name-length-bounds#setup#1, route53-advanced-zone-change-history-batch-and-record-changes#task#1, route53-deactivate-ksk-name-length-on-own-zone#setup#1, route53-get-dnssec-zone-id-length-bound#setup#1, route53-hosted-zone-change-batch-id-length-bounds#setup#1, route53-hosted-zone-tier-change-refusals-and-dry-run#setup#1).

Cause 2 of 8: GetHostedZone omits Features.AcceleratedRecoveryStatus on the read path.
AWS: same shape as Cause 1; recorded behavior only — the recorded 200 GetHostedZone body carries AcceleratedRecoveryStatus=DISABLED for the same zone.
Emulator: the member is absent from the 200 body's Features structure.
Why: the read path is where the feature's status is meant to be observed after a toggle; with the member missing, no client can ever confirm that enabling or disabling accelerated recovery took effect, and the read view silently disagrees with what AWS reports for the identical zone.
Fix: the GetHostedZone handler's Features projection over the same zone feature state as Cause 1.
Traces: route53-advanced-zone-change-history-batch-and-record-changes#task#3 (cluster representative; 11 affected steps across route53-change-guardrail-occlusion-enable-disable, route53-hosted-zone-tier-change-refusals-and-dry-run, route53-reusable-delegation-set-from-zone-already-reusable-refused and route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone).

Cause 3 of 8: CreateHostedZone for a PRIVATE zone projects a Features structure that is missing ChangeHistory and four of the five guardrails.
AWS: same shapes; recorded behavior only — the recorded 201 body for a private zone (VPC association, PrivateZone=true, no feature configuration) carries ChangeHistory.Status=DISABLED and a ChangeGuardrails list holding NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK and ACTIVE_DELEGATION_CHECK (all DISABLED) alongside NS_FORMAT_CHECK; NS_DELEGATION_AUTHORITY_CHECK is absent, matching the model's note that it applies only to public hosted zones.
Emulator: Features is present but holds only PublicDNSFallbackStatus and a single NS_FORMAT_CHECK guardrail — ChangeHistory is missing, and the four guardrails above are missing (replay: each reported missing, got None).
Why: the guardrail list is the contract telling a client which record changes ChangeResourceRecordSets will reject; a list that names one guardrail where AWS names five makes a client believe checks are absent that are merely off, and a missing ChangeHistory makes change-history capability undiscoverable on a private zone.
Fix: the CreateHostedZone Features derivation for private zones — derive the full guardrail set for the zone's tier (minus the public-only NS_DELEGATION_AUTHORITY_CHECK) and a ChangeHistory entry, from the zone feature state rather than a single hard-coded entry.
Traces: route53-get-dnssec-private-zone#setup#2.

Cause 4 of 8: GetHostedZone on a PRIVATE zone projects the same truncated Features structure.
AWS: as Cause 3; recorded behavior only — the recorded 200 body carries ChangeHistory.Status=DISABLED and the same five private-zone guardrails.
Emulator: ChangeHistory and the four guardrails NS_OCCLUSION_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK are absent from the 200 body.
Why: a client re-reading the zone to learn which guardrails it must satisfy before submitting a change batch is told about one guardrail instead of five, so it cannot predict which changes will be refused.
Fix: the GetHostedZone Features projection over the same private-zone feature state as Cause 3.
Traces: route53-get-dnssec-private-zone#task#4.

Cause 5 of 8: CreateHostedZone reports NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK as ENABLED where the created zone has them DISABLED, and omits AcceleratedRecoveryStatus.
AWS: Smithy ChangeGuardrail.Status is a required per-guardrail ENABLED|DISABLED, and CreateHostedZone accepts a ChangeGuardrails input list, so a guardrail's status follows the request and the zone's tier; recorded behavior only for the values — the recorded 201 body for this zone carries NS_FORMAT_CHECK=DISABLED, NS_DELEGATION_AUTHORITY_CHECK=DISABLED and AcceleratedRecoveryStatus=DISABLED.
Emulator: both guardrails are reported ENABLED (value_mismatch, expected 'DISABLED', got 'ENABLED') and AcceleratedRecoveryStatus is missing — i.e. the statuses come from a fixed table instead of from what the zone was created with. Hypothesis: the projection emits a constant guardrail table and never reads the request's ChangeGuardrails or the zone's tier.
Why: a client reads the guardrail statuses back to confirm the zone it asked for, and is told two checks are turned on that it turned off; it will then suppress changes AWS would accept, or mis-attribute a later refusal to a guardrail that is not actually in force.
Fix: the CreateHostedZone guardrail projection and the per-zone guardrail state it writes — store the statuses the request and tier determine and project those, instead of a constant per-name status.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#1.

Cause 6 of 8: GetHostedZone reports the same two guardrails as ENABLED and omits AcceleratedRecoveryStatus for that zone.
AWS: as Cause 5; recorded behavior only — the recorded 200 body reports NS_FORMAT_CHECK=DISABLED, NS_DELEGATION_AUTHORITY_CHECK=DISABLED, AcceleratedRecoveryStatus=DISABLED.
Emulator: both guardrails ENABLED, AcceleratedRecoveryStatus absent.
Why: the read path cannot be used to audit a zone's guardrail configuration at all — it reports the same constants for every zone, so two zones configured differently are indistinguishable.
Fix: the GetHostedZone guardrail projection over the per-zone guardrail state from Cause 5.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#3 (cluster representative; also route53-hosted-zone-comment-tags-and-not-found#task#13).

Cause 7 of 8: UpdateHostedZoneComment returns the same wrong Features block in its response HostedZone.
AWS: UpdateHostedZoneComment returns the full HostedZone (output member HostedZone required), so its Features must match what GetHostedZone reports for the same zone; recorded behavior only — the recorded 200 body reports NS_FORMAT_CHECK=DISABLED, NS_DELEGATION_AUTHORITY_CHECK=DISABLED and AcceleratedRecoveryStatus=DISABLED.
Emulator: the 200 response's Features reports both guardrails ENABLED and has no AcceleratedRecoveryStatus member.
Why: a client that updates a comment and uses the returned zone as its refreshed view of the zone caches guardrail statuses and a feature set that never matched the zone, without ever issuing a read it could compare.
Fix: the UpdateHostedZoneComment handler's HostedZone projection — share the single Features projection used by the read path rather than rebuilding it.
Traces: route53-hosted-zone-comment-tags-and-not-found#task#12.

Cause 8 of 8: CreateHostedZone omits Features.AcceleratedRecoveryStatus on the record-routing fixtures' create step (a second create path clustered separately because the same response also diverges on the Location header).
AWS: as Cause 1; recorded behavior only — the recorded 201 body carries AcceleratedRecoveryStatus=DISABLED.
Emulator: the member is absent from the 201 body's Features structure.
Why: same as Cause 1 — the feature's status is unreadable for zones created on this path.
Fix: same projection as Cause 1; this cause exists only to keep the replay pointer covering these two fixtures, so it closes with Cause 1. NOTE: the co-reported $headers.location divergence on this same step is NOT part of this issue — it is already carried by the open issue 20261230T095419Z-route53-create-operation-location-headers-announce-an-internal.md.
Traces: route53-record-geoproximity-location-refusals#task#1 (cluster representative; also route53-record-routing-policy-change-batch-refusals#task#1).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 980/1039 steps passed (94.3%), bootstrap_signal=false, emulator_up=true, 14 divergence clusters; the eight below carry an empty stub_path and an empty owned_by.

Cause 1 — fixture record-change-list-record-name-length-bound, step setup#1, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)
  affected (8): record-change-list-record-name-length-bound#setup#1, record-change-list-submitted-time-pattern-bounds#setup#1, record-protection-list-zone-id-and-start-name-length-bounds#setup#1, route53-advanced-zone-change-history-batch-and-record-changes#task#1, route53-deactivate-ksk-name-length-on-own-zone#setup#1, route53-get-dnssec-zone-id-length-bound#setup#1, route53-hosted-zone-change-batch-id-length-bounds#setup#1, route53-hosted-zone-tier-change-refusals-and-dry-run#setup#1

Cause 2 — fixture route53-advanced-zone-change-history-batch-and-record-changes, step task#3, GetHostedZone, expected 200 / actual 200:
  $.GetHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)
  affected (11): route53-advanced-zone-change-history-batch-and-record-changes#task#3, route53-change-guardrail-occlusion-enable-disable#task#3/#task#5/#task#7/#task#12, route53-hosted-zone-tier-change-refusals-and-dry-run#task#6, route53-reusable-delegation-set-from-zone-already-reusable-refused#task#3, route53-unsigned-presigned-and-iso-8859-1-header-requests-to-a-hosted-zone#task#5/#task#8/#task#9/#task#10

Cause 3 — fixture route53-get-dnssec-private-zone, step setup#2, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeHistory: missing (expected {'Status': 'DISABLED'}, got None)
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_OCCLUSION_CHECK"]: missing (expected {'Name': 'NS_OCCLUSION_CHECK', 'Status': 'DISABLED'}, got None)
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ALIAS_TARGET_CHECK"]: missing (expected {'Name': 'ALIAS_TARGET_CHECK', 'Status': 'DISABLED'}, got None)
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ACTIVE_RECORD_CHECK"]: missing (expected {'Name': 'ACTIVE_RECORD_CHECK', 'Status': 'DISABLED'}, got None)
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="ACTIVE_DELEGATION_CHECK"]: missing (expected {'Name': 'ACTIVE_DELEGATION_CHECK', 'Status': 'DISABLED'}, got None)
  affected (1): route53-get-dnssec-private-zone#setup#2

Cause 4 — fixture route53-get-dnssec-private-zone, step task#4, GetHostedZone, expected 200 / actual 200: the same five paths under $.GetHostedZoneResponse.HostedZone.Features reported missing.
  affected (1): route53-get-dnssec-private-zone#task#4

Cause 5 — fixture route53-hosted-zone-comment-tags-and-not-found, step task#1, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_DELEGATION_AUTHORITY_CHECK"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')
  $.CreateHostedZoneResponse.HostedZone.Features.ChangeGuardrails.ChangeGuardrail[Name="NS_FORMAT_CHECK"].Status: value_mismatch (expected 'DISABLED', got 'ENABLED')
  affected (1): route53-hosted-zone-comment-tags-and-not-found#task#1

Cause 6 — fixture route53-hosted-zone-comment-tags-and-not-found, step task#3, GetHostedZone, expected 200 / actual 200: the same three paths under $.GetHostedZoneResponse.HostedZone.Features.
  affected (2): route53-hosted-zone-comment-tags-and-not-found#task#3, route53-hosted-zone-comment-tags-and-not-found#task#13

Cause 7 — fixture route53-hosted-zone-comment-tags-and-not-found, step task#12, UpdateHostedZoneComment, expected 200 / actual 200: the same three paths under $.UpdateHostedZoneCommentResponse.HostedZone.Features.
  affected (1): route53-hosted-zone-comment-tags-and-not-found#task#12

Cause 8 — fixture route53-record-geoproximity-location-refusals, step task#1, CreateHostedZone, expected 201 / actual 201:
  $.CreateHostedZoneResponse.HostedZone.Features.AcceleratedRecoveryStatus: missing (expected 'DISABLED', got None)
  (the same cluster also reports $headers.location, owned by 20261230T095419Z-route53-create-operation-location-headers-announce-an-internal.md)
  affected (2): route53-record-geoproximity-location-refusals#task#1, route53-record-routing-policy-change-batch-refusals#task#1

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZoneFeatures {AcceleratedRecoveryStatus, PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1}; AcceleratedRecoveryStatus enum values ENABLING | ENABLE_FAILED | ENABLING_HOSTED_ZONE_LOCKED | ENABLED | DISABLING | DISABLE_FAILED | DISABLED | DISABLING_HOSTED_ZONE_LOCKED; ChangeGuardrail {Name required, Status required -> ENABLED|DISABLED}; CreateHostedZone input member ChangeGuardrails (list, @length min 1). Zone names, zone ids and ports in the recordings are per-run generated values and are not part of the requirement.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay record-change-list-record-name-length-bound step setup#1 — the 201 CreateHostedZone body's HostedZone.Features must carry AcceleratedRecoveryStatus (DISABLED for a zone created without accelerated recovery).
4. Cause 2: replay route53-advanced-zone-change-history-batch-and-record-changes step task#3 — GetHostedZone must report the same AcceleratedRecoveryStatus.
5. Causes 3 and 4: replay route53-get-dnssec-private-zone steps setup#2 and task#4 — a private zone's Features must carry ChangeHistory.Status and the full private-zone guardrail list (NS_OCCLUSION_CHECK, NS_FORMAT_CHECK, ALIAS_TARGET_CHECK, ACTIVE_RECORD_CHECK, ACTIVE_DELEGATION_CHECK), not a single guardrail.
6. Causes 5, 6 and 7: replay route53-hosted-zone-comment-tags-and-not-found steps task#1, task#3 (and task#13) and task#12 — the create, read and comment-update responses must report NS_FORMAT_CHECK and NS_DELEGATION_AUTHORITY_CHECK with the status the zone was created with (DISABLED here, not a constant ENABLED) and must carry AcceleratedRecoveryStatus.
7. Cause 8: replay route53-record-geoproximity-location-refusals step task#1 (and route53-record-routing-policy-change-batch-refusals step task#1) — the 201 body's Features must carry AcceleratedRecoveryStatus.
8. Each step must come back with no missing/value_mismatch report on any ...HostedZone.Features path.
