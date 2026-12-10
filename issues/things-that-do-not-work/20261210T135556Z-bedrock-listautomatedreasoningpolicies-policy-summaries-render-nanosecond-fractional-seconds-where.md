Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-5631eaca"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-5631eaca"].updatedAt
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: e820faef5d2a09202f966768a9707d0d62656018

# ListAutomatedReasoningPolicies policy summaries render nanosecond fractional seconds where AWS renders a date-time instant

> _Note: this issue was identified against the code base at commit `e820faef5d2a09202f966768a9707d0d62656018`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAutomatedReasoningPolicies

## Description
One cause.

Cause 1 of 1: ListAutomatedReasoningPolicies serializes every automated-reasoning policy summary's createdAt and updatedAt with a 9-digit fractional-second part (the raw nanosecond clock reading) instead of an AWS date-time instant, so the recorded shape assertion on those two members of each summary fails.

AWS: Smithy model services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/smithy-model/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json - com.amazonaws.bedrock#AutomatedReasoningPolicySummary.createdAt and .updatedAt are both @required, target Timestamp, with @timestampFormat("date-time"), i.e. an RFC 3339 / ISO-8601 UTC instant as every bedrock control-plane date-time member is rendered on the wire, whose fractional-second part is no finer than milliseconds (e.g. 2026-12-10T13:51:16.710Z). ListAutomatedReasoningPolicies answers 200 with automatedReasoningPolicySummaries. The recording asserts the SHAPE of both members per summary and pins no literal instant, because the instant is a per-run value; the requirement is therefore the rendering, not any particular timestamp.

Emulator: answers 200 (status matches) with the summary membership and every other member matching, but emits createdAt and updatedAt as <date>T<time>.<9 fractional digits>Z on each summary. This is purely a body date-time serialization divergence, not a pagination, ordering or state defect.

Why: createdAt/updatedAt are @required members a client must deserialize. Common AWS SDK and JSON date-time parsers accept at most millisecond fractional precision, so a client enumerating automated-reasoning policies either fails to parse a response that reported success or silently truncates the instant, and a consumer that round-trips the value through a millisecond clock cannot reproduce the value it was handed. Listing is the normal discovery path for these policies, so the entire listing is unusable rather than one field.

Fix: the date-time timestamp serializer used by the bedrock control-plane crate's automated-reasoning response projections, reached through the ListAutomatedReasoningPolicies handler's summary projection - render the date-time instant with at most millisecond fractional precision rather than the nanosecond clock reading.

Related but NOT covering: open issues 20261209T202804Z-bedrock-listautomatedreasoningpolicies-summary-timestamps-are-rendered-with-nanosecond-precision.md, 20261210T002745Z-bedrock-listautomatedreasoningpolicies-summary-date-time-timestamps-are-rendered-with.md, 20261210T063240Z-bedrock-listautomatedreasoningpolicies-serves-summary-createdat-updatedat-with-nanosecond.md, 20261210T130819Z-bedrock-listautomatedreasoningpolicies-summary-createdat-updatedat-are-serialized-with.md and 20261209T125847Z-bedrock-control-plane-response-bodies-carry-emulator-authored.md all describe this same serializer defect, but their replay keys name earlier runs' generated policy names (sim2real-probe-bedrock-arts-525c1580, -613f7e1d, -361bae9c), so none of their keys resolves to this run's cluster - the replay reports this cluster un-owned (owned_by empty). It is filed so the cluster carries a replay key that resolves; a fixer closing any of those should close this one with it.

Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true, bootstrap_signal false, 299/362 steps passed, 63 mismatched, 27 divergence clusters, score_pct 82.6. 26 of the 27 clusters are already owned by open issues; this is the only un-owned cluster (owned_by empty, stub_path empty).

Cluster divergence_key: service=bedrock|ListAutomatedReasoningPolicies|status=200->200|keys=$.automatedReasoningPolicySummaries[name="<policy name>"].createdAt,$.automatedReasoningPolicySummaries[name="<policy name>"].updatedAt - fixture automated-reasoning-policy-timestamps-utc-z-date-time, step task#3, verdict mismatch, expected_status 200, actual_status 200, affected_count 1.

Detail as replayed:
  $.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-5631eaca"].createdAt: value_mismatch (expected '<shaped-not-asserted>', i.e. a date-time instant, got '2026-12-10T13:51:16.710910503Z')
  $.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-5631eaca"].updatedAt: value_mismatch (expected '<shaped-not-asserted>', got '2026-12-10T13:51:16.710910503Z')

Expected vs actual as a requirement: each summary's createdAt/updatedAt must be a date-time instant whose fractional-second part is at most 3 digits; the emulator emits 9. The particular instant, the generated policy name and the policy id/ARN in the recording are per-run values and are NOT part of the requirement - the 9-digit fractional part is the divergence.

Model citation: AutomatedReasoningPolicySummary.createdAt / .updatedAt - @required, target Timestamp, @timestampFormat("date-time").

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1, fixture automated-reasoning-policy-timestamps-utc-z-date-time: task#1 creates an automated-reasoning policy (POST /automated-reasoning-policies), task#3 lists them (GET /automated-reasoning-policies).
3. Inspect the task#3 200 body: every automatedReasoningPolicySummaries[].createdAt and .updatedAt carries 9 fractional-second digits before the Z, where AWS's date-time rendering carries at most 3.
4. The step is reported as a mismatch cluster keyed service=bedrock|ListAutomatedReasoningPolicies|status=200->200 on those two members, with owned_by empty.
