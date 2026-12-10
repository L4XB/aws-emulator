Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-613f7e1d"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-613f7e1d"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 312f32ac503e3420fc86710a95bc6aef31106260

# bedrock ListAutomatedReasoningPolicies serves summary createdAt/updatedAt with nanosecond fractional precision instead of a date-time instant

> _Note: this issue was identified against the code base at commit `312f32ac503e3420fc86710a95bc6aef31106260`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomatedReasoningPolicies

## Description
One cause.

Cause 1 of 1: ListAutomatedReasoningPolicies renders each policy summary's createdAt/updatedAt with 9 fractional-second digits.

AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) ListAutomatedReasoningPolicies -> GET /automated-reasoning-policies, 200, output automatedReasoningPolicySummaries @required (list of AutomatedReasoningPolicySummary). AutomatedReasoningPolicySummary.createdAt and .updatedAt are both @required Timestamp with @timestampFormat("date-time") — an RFC 3339 / ISO-8601 UTC instant (the form every AWS bedrock control-plane date-time member uses, fractional seconds at most millisecond precision, e.g. 2026-12-10T06:28:04.864Z). Recorded behavior: the fixture asserts the shape of both members on each summary and does not pin a literal instant, because the instant itself is per-run.

Emulator: serves both members with nanosecond precision — 9 fractional digits (observed rendering: a value of the form <date>T<time>.<9 digits>Z) — and the recording's date-time shape assertion on $.automatedReasoningPolicySummaries[].createdAt and .updatedAt fails. The status is correct (200 -> 200); this is a body-serialization divergence only.

Why: a client parsing a @required date-time member with the common SDK/JSON date parsers (which accept at most millisecond fractional digits) either fails to parse the list response or truncates the value, so enumerating automated-reasoning policies breaks on a response that reported success; anything round-tripping the instant through a millisecond clock also cannot reproduce the value it was given.

Fix: the date-time timestamp serializer used by the bedrock control-plane crate's automated-reasoning responses, reached here through the ListAutomatedReasoningPolicies handler's summary projection — emit the date-time instant with at most millisecond fractional precision rather than the raw nanosecond clock reading. Not a pagination or state defect: the summaries' membership and all other members match.

Related but not covering: open issue 20261209T125847Z-bedrock-control-plane-response-bodies-carry-emulator-authored.md describes this same serializer defect (its causes 1-3, including this list path) but its replay keys name a previous run's generated policy name (sim2real-probe-bedrock-arts-525c1580), so this run's ListAutomatedReasoningPolicies cluster is NOT among its keys and is reported un-owned by the replay. A fixer closing that issue should close this one with it; it is filed separately so the cluster carries a replay key that resolves.

Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 299/362 steps passed).

Cluster service=bedrock|ListAutomatedReasoningPolicies|status=200->200|keys=$.automatedReasoningPolicySummaries[...].createdAt,$.automatedReasoningPolicySummaries[...].updatedAt — fixture automated-reasoning-policy-timestamps-utc-z-date-time, step task#3, verdict mismatch, expected status 200, actual status 200, owned_by empty, stub_path empty, affected_count 1.

Detail as replayed:
  $.automatedReasoningPolicySummaries[name="<policy name>"].createdAt: value_mismatch (expected '<shaped-not-asserted>' i.e. a date-time instant, got '2026-12-10T06:28:04.864926184Z')
  $.automatedReasoningPolicySummaries[name="<policy name>"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T06:28:04.864926184Z')

The requirement is the rendering: a date-time instant whose fractional part is no finer than milliseconds. The particular instant, the generated policy name and the policy id/ARN above are per-run values and are not themselves requirements; the 9-digit fractional part is the divergence.

Model citation: AutomatedReasoningPolicySummary.createdAt / .updatedAt — @required, target Timestamp, @timestampFormat("date-time").

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay simparity-wire-aws-v1, fixture automated-reasoning-policy-timestamps-utc-z-date-time: POST /automated-reasoning-policies to create a policy (task#1), then GET /automated-reasoning-policies (task#3).
3. Inspect the 200 body's automatedReasoningPolicySummaries[].createdAt and .updatedAt: the emulator emits 9 fractional-second digits before the Z, where AWS's date-time rendering carries at most 3.
4. The step is reported as a mismatch cluster keyed service=bedrock|ListAutomatedReasoningPolicies|status=200->200 on those two members.
