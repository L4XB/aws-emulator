Issue-Source: trace-sweep-divergence
Issue-Trace: memory-timestamps-epoch-seconds-millisecond-precision
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: memory-timestamps-epoch-seconds-millisecond-precision policy-engine-and-policy-timestamps-iso8601-utc
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem45134be9-367ds7tpbg"].createdAt
Issue-Key: bedrock-agentcore-control|ListMemories|2xx->2xx|$.memories[arn="arn:aws:bedrock-agentcore:us-west-2:000000000000:memory/sim2realprobetsmem45134be9-367ds7tpbg"].updatedAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol17cb421d"].createdAt
Issue-Key: bedrock-agentcore-control|ListPolicies|2xx->2xx|$.policies[name="sim2realprobetspol17cb421d"].updatedAt
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# ListMemories and ListPolicies serialize summary timestamps in the emulator's own shape, not AWS's (2 causes)

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMemories

## Description
Two net-new causes, both in how the bedrock-agentcore-control list paths serialize timestamp members of their summary structures. Related open issues exist for other operations of this service (20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md and 20261209T100707Z-bedrock-agentcore-control-timestamps-modeled-timestampformat-date-time-are-emitted-as.md); neither carries the replay keys below, so these two list operations are still unexercised and are filed here.

Cause 1 of 2: ListMemories emits MemorySummary createdAt/updatedAt with sub-millisecond precision.
AWS: Smithy: ListMemories output member `memories` targets MemorySummaryList of MemorySummary; MemorySummary.createdAt and MemorySummary.updatedAt both target smithy.api#Timestamp and are @required, with no @timestampFormat, so the restJson1 default applies and the member is serialized as epoch seconds. AWS emits epoch seconds with at most millisecond resolution (three fractional digits), which is what the recorded response's shape assertion requires.
Emulator: serializes the raw host clock float, e.g. createdAt and updatedAt rendered with seven fractional digits (microsecond precision), so the asserted timestamp shape fails for every memory in the list.
Why: a client that parses the value into a millisecond-resolution instant type (java.time/Date-based SDK date decoders, and any consumer that compares a timestamp to one it previously round-tripped) sees an instant that does not equal the one AWS would have returned, and ordering/equality checks on createdAt drift by a sub-millisecond remainder AWS never produces.
Fix: the timestamp serializer on the bedrock-agentcore-control read path for MemorySummary (the ListMemories handler's serializer), which must truncate epoch-second timestamps to millisecond resolution before writing them.
Traces: memory-timestamps-epoch-seconds-millisecond-precision#task#3 (ListMemories).

Cause 2 of 2: ListPolicies emits PolicySummary createdAt/updatedAt as epoch numbers instead of ISO-8601 strings.
AWS: Smithy: ListPolicies output member `policies` targets Policies of PolicySummary; PolicySummary.createdAt and PolicySummary.updatedAt are @required and target DateTimestamp, which carries @timestampFormat("date-time"). A date-time member is serialized as an RFC 3339 / ISO-8601 UTC string, not as a number, so AWS returns a quoted date-time string for both members of every policy summary.
Emulator: returns a JSON number (epoch seconds with microsecond precision) for both members, so the member's wire type as well as its precision diverges.
Why: a client decoding these members expects a string and gets a number; strict SDK deserializers for a date-time member fail or coerce, and anything displaying or re-sending the value as the documented ISO-8601 string cannot do so.
Fix: the serializer for PolicySummary on the ListPolicies read path, which must honour @timestampFormat("date-time") from the member/DateTimestamp shape rather than falling through to the epoch-second default.
Traces: policy-engine-and-policy-timestamps-iso8601-utc#task#6 (ListPolicies).

## Evidence
Cause 1 — fixture memory-timestamps-epoch-seconds-millisecond-precision step task#3, ListMemories, status 200 expected and 200 received; the recorded response asserts the timestamp shape of $.memories[...].createdAt and $.memories[...].updatedAt. Replay: both members value_mismatch — expected a shape-conformant epoch-second timestamp (millisecond resolution), got a value with seven fractional digits (e.g. 1796848173.1703122; the integer part is a per-run clock value and is not the requirement — the number of fractional digits is).

Cause 2 — fixture policy-engine-and-policy-timestamps-iso8601-utc step task#6, ListPolicies, status 200 expected and 200 received. Replay: $.policies[name=...].createdAt and $.policies[name=...].updatedAt value_mismatch — expected the modeled date-time shape (an ISO-8601 UTC string), got a JSON number with microsecond precision (e.g. 1796848237.5348623; the instant itself is per-run and not part of the requirement).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: replay fixture memory-timestamps-epoch-seconds-millisecond-precision and inspect step task#3 (ListMemories): every $.memories[*].createdAt/.updatedAt carries more than three fractional digits.
3. Cause 2: replay fixture policy-engine-and-policy-timestamps-iso8601-utc and inspect step task#6 (ListPolicies): $.policies[*].createdAt/.updatedAt are JSON numbers rather than ISO-8601 date-time strings.
