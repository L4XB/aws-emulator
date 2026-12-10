Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-schema-listing-membership
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-schema-listing-membership
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-f70e2e1e"].creationDateTime
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-f70e2e1e"].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 00f5430af5b9bee0cde3828dc250b2b408a4c9f3

# Personalize ListSchemas emits schema timestamps with sub-millisecond precision AWS never returns

> _Note: this issue was identified against the code base at commit `00f5430af5b9bee0cde3828dc250b2b408a4c9f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
One cause.

Cause 1 of 1: ListSchemas serialises each DatasetSchemaSummary's creationDateTime/lastUpdatedDateTime with more sub-second precision than the shape AWS returns, so the two Date members of every listed schema diverge even though the status matches (200 vs 200).

AWS: Smithy ListSchemas returns ListSchemasResponse.schemas (target Schemas, list of DatasetSchemaSummary, @length 0-100) plus nextToken; DatasetSchemaSummary.creationDateTime and .lastUpdatedDateTime both target `Date` (type timestamp, docs "The date and time (in Unix time) that the schema was created/last updated") with NO timestampFormat override, so under awsJson1_1 they are serialised as epoch-seconds numbers. The model does not state a precision, so: recorded behavior only — the recorded responses carry these members as epoch-second numbers at AWS's at-most-millisecond resolution, and because the literal instant is per-run the corpus asserts only the shape ('<shaped-not-asserted>'). The requirement is that the emitted number have the recorded epoch-seconds timestamp shape; the specific instant from any single run (1796901701.1193452, or the 1796883858.1483595 an earlier run recorded) is never part of it. No HTTP status, error code or error message is involved — both sides are 200.

Emulator: it emits the raw f64 conversion of its stored instant, i.e. seven fractional digits — replay reports "$.schemas[name=\"<schema-name>\"].creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796901701.1193452)" and the same for lastUpdatedDateTime — a precision the real service does not produce.

Why: a client that round-trips the value (persisting it, re-sending it, or comparing it with a timestamp obtained from another AWS API) sees a resolution AWS never emits; strict deserialisers that map epoch-seconds onto a millisecond-resolution instant, and consumers that render, hash or diff the raw JSON number, disagree with the real service. It also leaks the emulator host's wall-clock resolution through a modelled member.

Fix: the shared timestamp serialisation helper the Personalize read handlers funnel through — the SystemTime -> aws_smithy_types::DateTime conversion in the service's state module (see Traces) — must build the DateTime at AWS's epoch-seconds resolution rather than from the full as_secs_f64 value; the ListSchemas serializer then inherits the correct shape along with the other Describe*/List* outputs.

Related open issue: 20261210T064126Z-personalize-mints-response-values-with-the-wrong-shape.md describes this same over-precise-timestamp defect and lists a ListSchemas trace, but it does NOT carry this replay step's key (its ListSchemas Issue-Key is pinned to a different per-run schema name), so this cluster is reported un-owned and is filed with its own replay key; the two should be closed together.

Traces: personalize-schema-listing-membership#task#2 (ListSchemas, 200 vs 200, cluster of 1). Code: services/service-com-amazonaws-personalize-amazonpersonalize/src/state.rs lines 451-457 (`timestamp_of`, `DateTime::from_secs_f64(since_epoch.as_secs_f64())`).

## Evidence
Cause 1 — personalize-schema-listing-membership#task#2, ListSchemas, expected status 200 / actual status 200, verdict mismatch:
  $.schemas[name="sim2real-probe-pers-lst-sch-f70e2e1e"].creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796901701.1193452)
  $.schemas[name="sim2real-probe-pers-lst-sch-f70e2e1e"].lastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796901701.1193452)
Expected: an epoch-seconds number with the recorded timestamp shape (at most millisecond resolution, i.e. no more than three fractional digits). Actual: the same instant emitted with seven fractional digits. The schema name in the JSONPath and the digits of the instant are per-run values, not requirements; the diverging property is the fractional precision of the Date members. No error code or message is in play (both responses are 200).

## Steps to Reproduce
1. CreateSchema(name=<n>, schema=<avro schema json>) in the Personalize emulator.
2. Call ListSchemas and locate the summary whose `name` is <n>.
3. Read $.schemas[...].creationDateTime and $.schemas[...].lastUpdatedDateTime: both come back as epoch-seconds numbers carrying sub-millisecond (seven-fractional-digit) precision, instead of the at-most-millisecond epoch-seconds shape AWS returns.
Replay: personalize-schema-listing-membership#task#2.
