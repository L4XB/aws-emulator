Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-schema-listing-membership
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-schema-listing-membership
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-46377989"].creationDateTime
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-46377989"].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: d0bec17f6098f209d262c3259eb95acde7ec134d

# Personalize ListSchemas returns Date members with sub-millisecond precision

> _Note: this issue was identified against the code base at commit `d0bec17f6098f209d262c3259eb95acde7ec134d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
One cause.

Cause 1 of 1: ListSchemas serialises every DatasetSchemaSummary `creationDateTime`/`lastUpdatedDateTime` with more sub-second precision than the shape AWS returns, so a 200 response whose status and structure are right still carries a timestamp value of a shape the real service never produces.

AWS: Smithy ListSchemas (idempotent, paginated on nextToken/maxResults, errors: InvalidNextTokenException httpError 400) returns `schemas: Schemas` (list, length 0-100) of `DatasetSchemaSummary`. That structure models `creationDateTime` and `lastUpdatedDateTime` on the target `com.amazonaws.personalize#Date` (type timestamp) with NO `timestampFormat` override, documented as "The date and time (in Unix time) that the schema was created/last updated". Under awsJson1_1 a timestamp with no override is serialised as epoch seconds, and the recorded responses carry these members as epoch-second JSON numbers whose SHAPE the corpus asserts — the instant itself is per-run, which is why the recording records it as '<shaped-not-asserted>' rather than a literal. So for the precision: recorded behavior only. Hypothesis: AWS emits epoch seconds at at-most-millisecond resolution (no more than three fractional digits). The requirement is that the number have that recorded epoch-seconds shape; it is never that it equal any one run's instant, and the digits in any single recording are a per-run value, not fixed text. No status, error code or error message is involved here: the step is 200 vs 200.

Emulator: it emits the raw f64 conversion of the stored instant, producing seven fractional digits — on this cluster `$.schemas[name="<schema name>"].creationDateTime` and `$.schemas[name="<schema name>"].lastUpdatedDateTime` both came back as 1796894444.8120449 where the recording asserts the epoch-seconds timestamp shape. Every schema summary in the listing inherits it, because all Personalize reads funnel their Date members through one shared conversion helper.

Why: a client that round-trips the value — storing it, re-sending it, or comparing it against a timestamp obtained from another AWS API — sees a precision AWS never produces. Strict deserialisers that map epoch seconds onto a millisecond-resolution instant disagree with the real service, and consumers that render, hash or diff the raw JSON number get a value that cannot occur in production. It also leaks the emulator host's wall-clock resolution inside a modelled value.

Fix: the shared timestamp serialisation helper the Personalize read handlers funnel through — the SystemTime -> aws_smithy_types::DateTime conversion in the service's state module (see Traces for the file/line) — must construct the DateTime at AWS's epoch-seconds resolution instead of being handed the full as_secs_f64 value; ListSchemas and every other Describe*/List* output then inherits the correct shape. Nothing in the ListSchemas handler itself is wrong beyond the value it is given.

Related open issue: 20261210T064126Z-personalize-mints-response-values-with-the-wrong-shape.md describes this same over-precision defect and even names ListSchemas, but its replay key for ListSchemas is bound to a different recorded run (its Issue-Key pins the schema name of that run's resource), so this cluster is NOT owned by it — the replay reports it unowned. The two should be closed together; this issue carries the replay key for the ListSchemas step as it diverges in the current corpus.

Traces: personalize-schema-listing-membership#task#2 (ListSchemas, 200 vs 200). Code: services/service-com-amazonaws-personalize-amazonpersonalize/src/state.rs lines 451-457 (`timestamp_of`, `DateTime::from_secs_f64(since_epoch.as_secs_f64())`), consumed by the schema summary builder in the same module.

## Evidence
Cause 1 — fixture personalize-schema-listing-membership, step task#2, operation ListSchemas, expected status 200, actual status 200 (verdict: mismatch). Replay detail, verbatim:
  $.schemas[name="sim2real-probe-pers-lst-sch-46377989"].creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796894444.8120449)
  $.schemas[name="sim2real-probe-pers-lst-sch-46377989"].lastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796894444.8120449)
The expected side is the recorded epoch-seconds timestamp shape (at most three fractional digits); the actual number carries seven fractional digits. The schema name in the JSONPath and the digits of the number are per-run values from the request and the emulator's clock — the requirement is the number's shape, not either literal. Divergence key: service=personalize|ListSchemas|status=200->200|keys=$.schemas[...].creationDateTime,$.schemas[...].lastUpdatedDateTime (affected_count 1). Model basis: DatasetSchemaSummary.creationDateTime / .lastUpdatedDateTime -> com.amazonaws.personalize#Date (timestamp, no timestampFormat trait) in services/service-com-amazonaws-personalize-amazonpersonalize/smithy-model/com-amazonaws-personalize-amazonpersonalize.json. Emulator source of the value: state.rs:452-457 `timestamp_of` -> DateTime::from_secs_f64(as_secs_f64()). No error code or error message is part of this divergence (both sides are 200).

## Steps to Reproduce
Cause 1: replay personalize-schema-listing-membership#task#2. Manually: (1) call CreateSchema(name=<n>, schema=<avro schema json>) against the emulator so at least one schema exists; (2) call ListSchemas with no nextToken; (3) locate the entry whose `name` is <n> in $.schemas and read $.schemas[...].creationDateTime and $.schemas[...].lastUpdatedDateTime. Both come back as epoch-second numbers with seven fractional digits (e.g. ...444.8120449) instead of AWS's at-most-millisecond epoch-seconds shape. The same inspection on any other Personalize read that returns a Date member shows the identical over-precision, since they all serialise through state.rs `timestamp_of`.
