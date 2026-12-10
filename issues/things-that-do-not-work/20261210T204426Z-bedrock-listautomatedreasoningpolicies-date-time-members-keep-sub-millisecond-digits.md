Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-e0e9edaa"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-e0e9edaa"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 04b4434f3d2e7bd5359cf17e23e937fd1cc88c0c

# ListAutomatedReasoningPolicies date-time members keep sub-millisecond digits AWS never emits

> _Note: this issue was identified against the code base at commit `04b4434f3d2e7bd5359cf17e23e937fd1cc88c0c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomatedReasoningPolicies

## Description
Cause 1 of 1: ListAutomatedReasoningPolicies serializes the required summary timestamps createdAt and updatedAt with nanosecond fractional precision, which is not the date-time instant form AWS emits on this list path.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) AutomatedReasoningPolicySummary.createdAt and .updatedAt both target Timestamp, are `required: true`, and carry @timestampFormat("date-time"). A date-time member is serialized as an RFC3339 instant, and AWS Bedrock renders these control-plane instants to at most millisecond precision (e.g. `2026-01-02T03:04:05.678Z`, or whole seconds `2026-01-02T03:04:05Z`); the fixture asserts the shape of the instant, not a literal clock value, and the recorded response satisfies that date-time shape. Sub-millisecond (microsecond/nanosecond) fractional digits are not part of the form AWS emits.

Emulator: the replayed step answers 200 but every element of $.automatedReasoningPolicySummaries carries a 9-fractional-digit instant — the recorded run shows `$.automatedReasoningPolicySummaries[name=...].createdAt` and `.updatedAt` as `2026-12-10T20:39:27.503647113Z` where the fixture expects a date-time-shaped instant. The clock value itself is per-run and is NOT the requirement; the extra fractional digits are.

Why: a client that parses these members with a date-time parser bounded to AWS's rendering (SDK/formatter configurations and strict RFC3339 parsers that accept at most 3 fractional digits, plus any consumer round-tripping the value back into a policy ARN/version listing or a change-detection comparison) either rejects the field or silently reformats it, so a listing that works against AWS fails or compares unequal against the emulator even though the policy data is the same.

Fix: the list-path response projection for the bedrock automated-reasoning policy summaries — the serializer that encodes AutomatedReasoningPolicySummary.createdAt/updatedAt in the ListAutomatedReasoningPolicies handler — must emit the member through the model's date-time encoder (truncating to the precision AWS renders) rather than the emulator's default full-precision instant formatter. The same summary struct is projected elsewhere, so the fix belongs in the shared timestamp encoder used by that projection, not in a one-off format string at the call site.

Traces: fixture `automated-reasoning-policy-timestamps-utc-z-date-time` step `task#3` (ListAutomatedReasoningPolicies, expected 200 / got 200, keys $.automatedReasoningPolicySummaries[...].createdAt and .updatedAt).

Related open issues (none of which carries this fixture step's replay key, so this step is not re-run when they are closed): 20261209T125847Z-bedrock-control-plane-response-bodies-carry-emulator-authored.md owns the Create/Get paths of this same fixture (task#1, task#2) but not the list path; 20261209T202804Z-bedrock-listautomatedreasoningpolicies-summary-timestamps-are-rendered-with-nanosecond-precision.md, 20261210T002745Z-bedrock-listautomatedreasoningpolicies-summary-date-time-timestamps-are-rendered-with.md, 20261210T063240Z-bedrock-listautomatedreasoningpolicies-serves-summary-createdat-updatedat-with-nanosecond.md, 20261210T130819Z-bedrock-listautomatedreasoningpolicies-summary-createdat-updatedat-are-serialized-with.md and 20261210T135556Z-bedrock-listautomatedreasoningpolicies-policy-summaries-render-nanosecond-fractional-seconds-where.md describe the same fault without this replay binding.

## Evidence
Replay step: service=bedrock, operation=ListAutomatedReasoningPolicies, fixture `automated-reasoning-policy-timestamps-utc-z-date-time`, step `task#3`, verdict mismatch, expected_status 200, actual_status 200.

Expected (recorded AWS response): $.automatedReasoningPolicySummaries[name="<policy name>"].createdAt and .updatedAt are date-time instants (RFC3339, UTC `Z`, at most millisecond fractional precision) — asserted by shape, not by literal value.

Actual (emulator): both members rendered with nanosecond fractional precision, e.g. `2026-12-10T20:39:27.503647113Z`, failing the date-time shape assertion:
  $.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-e0e9edaa"].createdAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T20:39:27.503647113Z')
  $.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-e0e9edaa"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T20:39:27.503647113Z')

Model evidence: AutomatedReasoningPolicySummary.createdAt / .updatedAt -> Timestamp, required, @timestampFormat("date-time").

The policy name, the clock value and the request id in the recording are per-run values and are not part of the requirement; the fractional-second precision of the serialized instant is.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (`simparity-wire-aws-v1`).
2. Replay fixture `automated-reasoning-policy-timestamps-utc-z-date-time`: step task#1 creates an automated-reasoning policy (CreateAutomatedReasoningPolicy), step task#2 reads it back, step task#3 calls ListAutomatedReasoningPolicies.
3. Inspect the task#3 response body: each element of $.automatedReasoningPolicySummaries carries createdAt/updatedAt with 9 fractional-second digits (e.g. `...T20:39:27.503647113Z`).
4. AWS answers the same call with a date-time instant of at most millisecond precision, so the step is reported as a mismatch on $.automatedReasoningPolicySummaries[...].createdAt and .updatedAt while the status stays 200.
