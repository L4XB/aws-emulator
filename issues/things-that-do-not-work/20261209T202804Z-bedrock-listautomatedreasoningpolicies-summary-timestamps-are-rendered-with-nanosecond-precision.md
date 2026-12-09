Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-dbedad21"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-dbedad21"].updatedAt
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# ListAutomatedReasoningPolicies summary timestamps are rendered with nanosecond precision instead of a date-time instant

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomatedReasoningPolicies

## Description
One net-new cause: the policy-summary projection served by ListAutomatedReasoningPolicies renders its @timestampFormat("date-time") members with sub-millisecond (nanosecond) fractional digits, so the recorded shape assertion on those members fails.

Cause 1 of 1 - ListAutomatedReasoningPolicies automatedReasoningPolicySummaries[].createdAt / .updatedAt rendering.

AWS: Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice - AutomatedReasoningPolicySummary.createdAt and .updatedAt are @required Timestamp members carrying @timestampFormat("date-time"), i.e. each is serialized as an RFC 3339 / ISO-8601 UTC instant (trailing 'Z'). The model states the format; the recording asserts the member's shape rather than a literal instant, and AWS's recorded control-plane date-time instants carry at most millisecond fractional precision (e.g. 2026-12-09T20:23:16.686Z). Hypothesis: the fractional-second digit count beyond milliseconds is the only part of the rendering that diverges - the date, time, UTC designator and member names all match.

Emulator: each summary's createdAt and updatedAt carry nine fractional digits, e.g. '2026-12-09T20:23:16.686647441Z' (the specific instant is this run's wall clock and is not itself a requirement), and both members fail the recording's date-time shape assertion. The HTTP status is correct (200 -> 200); this is a body divergence only.

Why: createdAt/updatedAt are @required on every summary, so a client that enumerates policies always parses them. The common SDK and JSON date-time parsers accept up to millisecond fractional precision; a nanosecond rendering either fails to parse or is silently truncated, and any client that round-trips the value through a millisecond clock (ordering policies by creation time, comparing a summary's updatedAt against the value Get/Update returned, or using it as a change marker) gets a value that no longer equals the one the service reported.

Fix: the date-time timestamp serializer used by the bedrock control-plane crate's automated-reasoning responses, reached through the ListAutomatedReasoningPolicies handler's summary projection (the serialization of the summary's timestamp members - not the list/pagination code and not the stored instant).

Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#3.

Related but not covering: open issue 20261209T125847Z-bedrock-control-plane-response-bodies-carry-emulator-authored.md describes the same timestamp-precision defect for CreateAutomatedReasoningPolicy and GetAutomatedReasoningPolicy and owns those two clusters of this replay, but its ListAutomatedReasoningPolicies replay keys are bound to a per-run generated policy name (sim2real-probe-bedrock-arts-525c1580), so this replay's list cluster (policy sim2real-probe-bedrock-arts-dbedad21) is not matched by it and was reported unowned. Open issue 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md reports the same class of defect for service bedrock-agentcore-control, not for bedrock.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture automated-reasoning-policy-timestamps-utc-z-date-time, step task#3 (ListAutomatedReasoningPolicies, expected 200, actual 200):
  $.automatedReasoningPolicySummaries[name="<policy-name>"].createdAt: value_mismatch - expected '<shaped-not-asserted>' (a date-time instant), got '2026-12-09T20:23:16.686647441Z'
  $.automatedReasoningPolicySummaries[name="<policy-name>"].updatedAt: value_mismatch - expected '<shaped-not-asserted>' (a date-time instant), got '2026-12-09T20:23:16.686647441Z'

Expected rendering: an RFC 3339 UTC instant with at most millisecond fractional precision, e.g. 2026-12-09T20:23:16.686Z. Actual rendering: the same instant with nine fractional digits. The policy name, the instant itself and the generated policy id/ARN are per-run values and are not requirements; the requirement is the date-time format of both @required members.

Model citation: AutomatedReasoningPolicySummary.createdAt / .updatedAt - @required Timestamp, timestampFormat "date-time" (Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (or just fixture automated-reasoning-policy-timestamps-utc-z-date-time).
3. Step task#1 creates an Automated Reasoning policy (POST /automated-reasoning-policies); step task#3 lists them (GET /automated-reasoning-policies).
4. Inspect automatedReasoningPolicySummaries[].createdAt and .updatedAt in the task#3 body: they carry nine fractional-second digits instead of a date-time instant with at most millisecond precision, and the step's shape assertion on both members fails.
