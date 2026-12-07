Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-domain-lifecycle
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-domain-lifecycle
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|CreateDomain|2xx->2xx|$.onboardingGeneration
Issue-Key: connecthealth|GetDomain|2xx->2xx|$.onboardingGeneration
Issue-Commit: 416227b247223a884a35613073be6f81f1f65271

# connecthealth: every created domain is stamped A2A_STREAMING, so the recorded onboardingGeneration LEGACY is never reported

> _Note: this issue was identified against the code base at commit `416227b247223a884a35613073be6f81f1f65271`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
The recorded-only top-level member `onboardingGeneration` is served with the wrong discriminator value on BOTH surfaces that report a domain. This bundle carries 2 causes, one per operation; both must be closed.

Cause 1 of 2 — CreateDomain (fixture connecthealth-domain-lifecycle, step setup#1).
AWS: recorded behavior only. The Smithy model (ConnectHealth, version 2025-01-29, restJson1) declares NO `onboardingGeneration` member on any shape — `smithy_query(query="operation",operation="CreateDomain")` reports CreateDomainOutput as exactly {domainId, arn, name, kmsKeyArn, encryptionContext, status, webAppUrl, webAppConfiguration, createdAt}, and `smithy_query(query="shape",shape="OnboardingGeneration")` reports `shape 'OnboardingGeneration' not found`. So the member is a recorded wire fact only. The recording shows the 201 response for a domain created with no onboarding-selecting input member carrying `onboardingGeneration: "LEGACY"` (the create's HTTP status, 201, matches; only this member's value diverges).
Emulator: answers 201 with `$.onboardingGeneration = "A2A_STREAMING"`. The value is a closed single-variant enum — `OnboardingGeneration` has exactly one variant, `A2aStreaming`, whose wire form is the literal "A2A_STREAMING" — and `CreateDomain` stamps that one variant onto every record it mints unconditionally, so no request of any shape can ever produce the recorded value. The in-crate comment asserts "RECORDED: a domain this service creates reports A2A_STREAMING"; the replayed recording contradicts it.
Why: a client that branches on the provisioning generation (choosing a legacy onboarding/integration path versus an agent-to-agent streaming one) takes the wrong branch for every domain the emulator creates, and a client that asserts on the field, or that round-trips the create response into a later call, sees a value AWS did not return. Because the value is stamped at creation and read back by every later response, the whole domain lifecycle reports it wrongly.
Fix: the created domain's state record and the CreateDomain handler that stamps it — the discriminator must be able to express the recorded generation and must be set from the rule the recordings show, not fixed to one variant. Hypothesis: if another recorded create does report A2A_STREAMING, the generation is derived from the create's configuration rather than constant, so the fix is a derivation (as `encryptionContext`/`webAppConfiguration` are derived in the same handler) rather than swapping one constant for another; nothing in this checkout states that rule, so the LEGACY case the corpus records is the one requirement here.
Traces: connecthealth-domain-lifecycle#setup#1.

Cause 2 of 2 — GetDomain (fixture connecthealth-domain-lifecycle, step task#2).
AWS: recorded behavior only, same member; the model's GetDomainOutput likewise declares no `onboardingGeneration`. The recorded 200 for a read of that same domain reports `onboardingGeneration: "LEGACY"` — i.e. the read reports back whatever the create reported, so the two answers agree.
Emulator: answers 200 with `$.onboardingGeneration = "A2A_STREAMING"`, because the read projects the same stored field through the shared recorded-identity projection that the create renders.
Why: the divergence is not confined to the create response a client may discard — it is observable on every subsequent read of the domain, so a client that reads a domain back (the normal path for discovering a domain's generation) is misled for the domain's whole life.
Fix: the shared projection of the stored record consumed by both answers; once the stored discriminator is correct this surface follows, so it is one root cause with two asserted surfaces — but both steps must be re-replayed, because the create and the read render through different operations.
Traces: connecthealth-domain-lifecycle#task#2.

Not covered by any open issue: the open connecthealth issues concern StartPatientInsightsJob clientToken/patientId handling, the scribe streaming endpoint's TLS/h2 negotiation, and DeleteDomain's refusal for a never-allocated domainId. None of them mentions `onboardingGeneration` or carries these replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

1) fixture connecthealth-domain-lifecycle, step setup#1, operation CreateDomain, verdict mismatch, expected_status 201, actual_status 201:
   detail: "$.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')"
2) fixture connecthealth-domain-lifecycle, step task#2, operation GetDomain, verdict mismatch, expected_status 200, actual_status 200:
   detail: "$.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')"

Expected (recorded AWS): the member's value is the string LEGACY for a domain created with no onboarding-selecting input member; everything else in both responses matches.
Actual (emulator): the string A2A_STREAMING, on both the 201 and the 200.

Emulator source the value comes from (citations, not a patch):
- services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs lines 340-359: single-variant enum `OnboardingGeneration { A2aStreaming }`, `as_wire()` -> "A2A_STREAMING", with the comment claiming A2A_STREAMING is the recorded value.
- services/service-com-amazonaws-connecthealth-connecthealth/src/state.rs lines 437-438 and 539-551: the field on `Domain` and the shared `recorded_identity_members` projection both answers render it through.
- services/service-com-amazonaws-connecthealth-connecthealth/src/ops/create_domain.rs line 463: `onboarding_generation: crate::state::OnboardingGeneration::A2aStreaming` stamped unconditionally at creation.

Model evidence: smithy_query(query="operation",operation="CreateDomain,GetDomain") lists no onboardingGeneration member; smithy_query(query="shape",shape="OnboardingGeneration") returns "shape 'OnboardingGeneration' not found".

## Steps to Reproduce
1. Boot the emulator from this checkout (cargo run -p aws-emulator-router) so the connecthealth service is mounted.
2. Replay fixture connecthealth-domain-lifecycle from trace set simparity-wire-aws-v1.
3. Step setup#1 issues CreateDomain (POST /domain) with a name and no onboarding-selecting member. Compare the 201 JSON body's top-level `onboardingGeneration` against the recording: the recording has LEGACY, the emulator answers A2A_STREAMING.
4. Step task#2 issues GetDomain (GET /domain/{domainId}) for the domain created in step 1. The 200 JSON body's top-level `onboardingGeneration` is A2A_STREAMING where the recording has LEGACY.
5. Both steps must pass after the fix; re-replay connecthealth-domain-lifecycle#setup#1 and connecthealth-domain-lifecycle#task#2.
