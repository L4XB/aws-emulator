Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-0e455953"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-0e455953"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: cc5b21d59ad33c046c8c89129ad30880f4460bda

# ListAutomatedReasoningPolicies summary date-time timestamps are rendered with nanosecond precision

> _Note: this issue was identified against the code base at commit `cc5b21d59ad33c046c8c89129ad30880f4460bda`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomatedReasoningPolicies

## Description
One net-new cause: the Automated Reasoning policy-summary projection served by ListAutomatedReasoningPolicies renders its @timestampFormat("date-time") members with sub-millisecond (nanosecond) fractional digits, so the recorded date-time shape assertion on those members fails.

Cause 1 of 1 - ListAutomatedReasoningPolicies automatedReasoningPolicySummaries[].createdAt / .updatedAt rendering (fixture automated-reasoning-policy-timestamps-utc-z-date-time, step task#3).

AWS: Smithy com.amazonaws.bedrock#AutomatedReasoningPolicySummary.createdAt and .updatedAt are @required Timestamp members carrying @timestampFormat("date-time") (model services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json). Each is therefore serialized as an RFC 3339 / ISO-8601 UTC instant with a trailing 'Z'. The model states the format; the recording asserts the members' shape rather than any literal instant, and AWS's recorded bedrock control-plane date-time instants carry at most millisecond fractional precision (e.g. 2026-12-10T00:23:17.279Z). The HTTP status is modeled and recorded as 200 with no error code, and the emulator's status is correct, so the status/error-code requirement is met; only the body rendering diverges. Hypothesis: the count of fractional-second digits beyond milliseconds is the only diverging part of the rendering - date, time, UTC designator and member names all match.

Emulator: every summary's createdAt and updatedAt carry nine fractional-second digits and fail the recording's date-time shape assertion. The instant itself is this run's wall clock and is not a requirement; the requirement is the date-time format of both @required members.

Why: createdAt and updatedAt are @required on every summary, so any client enumerating Automated Reasoning policies always parses them. Common SDK and JSON date-time parsers accept at most millisecond fractional precision, so a nanosecond rendering either fails to parse or is silently truncated. A client that orders policies by creation time, compares a summary's updatedAt with the value Create/Get/Update returned, or uses it as a change marker then sees a value that no longer equals what the service reported for the same policy.

Fix: the date-time timestamp serializer used by the bedrock control-plane crate's Automated Reasoning responses, reached through the ListAutomatedReasoningPolicies handler's summary projection - the serialization of the summary's timestamp members, not the list/pagination code and not the stored instant.

Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#3.

Related but NOT covering this cluster:
- Open issue 20261209T202804Z-bedrock-listautomatedreasoningpolicies-summary-timestamps-are-rendered-with-nanosecond-precision.md describes the same defect on the same fixture and step, but its recorded replay keys are bound to a per-run generated policy name (sim2real-probe-bedrock-arts-dbedad21). This replay's list cluster is keyed on the policy name generated in this run (sim2real-probe-bedrock-arts-0e455953), so that issue's replay key does not match and the replay reported this cluster unowned. Fixing the serializer closes both; the per-run policy name in either key is not part of the requirement.
- Open issue 20261209T125847Z-bedrock-control-plane-response-bodies-carry-emulator-authored.md owns the same timestamp-precision divergence for CreateAutomatedReasoningPolicy (task#1) and GetAutomatedReasoningPolicy (task#2) of this fixture, but not the ListAutomatedReasoningPolicies cluster.
- Open issue 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md reports the same class of defect for service bedrock-agentcore-control, not for bedrock.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, score 82.6%).

Fixture automated-reasoning-policy-timestamps-utc-z-date-time, step task#3 - ListAutomatedReasoningPolicies, expected status 200, actual status 200, verdict mismatch, owned_by: [] (unowned), stub_path: "":
  $.automatedReasoningPolicySummaries[name="<policy-name>"].createdAt: value_mismatch - expected '<shaped-not-asserted>' (a date-time instant), got '2026-12-10T00:23:17.279806107Z'
  $.automatedReasoningPolicySummaries[name="<policy-name>"].updatedAt: value_mismatch - expected '<shaped-not-asserted>' (a date-time instant), got '2026-12-10T00:23:17.279806107Z'

Expected rendering: an RFC 3339 UTC instant with at most millisecond fractional precision, e.g. 2026-12-10T00:23:17.279Z. Actual rendering: the same instant with nine fractional digits. The generated policy name, policy id/ARN and the instant are per-run values and are not requirements.

Model citation: AutomatedReasoningPolicySummary.createdAt / .updatedAt - @required Timestamp, timestampFormat "date-time" (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json). No error is involved: status 200 on both sides.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus, or just fixture automated-reasoning-policy-timestamps-utc-z-date-time.
3. Step task#1 creates an Automated Reasoning policy (POST /automated-reasoning-policies); step task#3 lists them (GET /automated-reasoning-policies).
4. Inspect automatedReasoningPolicySummaries[].createdAt and .updatedAt in the task#3 response body: both carry nine fractional-second digits instead of a date-time instant with at most millisecond precision, and the step's shape assertion on both members fails while the status stays 200.
