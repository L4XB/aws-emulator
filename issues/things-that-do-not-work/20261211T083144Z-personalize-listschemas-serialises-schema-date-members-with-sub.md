Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-schema-listing-membership
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-schema-listing-membership
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-6db4dc27"].creationDateTime
Issue-Key: personalize|ListSchemas|2xx->2xx|$.schemas[name="sim2real-probe-pers-lst-sch-6db4dc27"].lastUpdatedDateTime
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# Personalize ListSchemas serialises schema Date members with sub-millisecond precision

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
ListSchemas returns each DatasetSchemaSummary's creationDateTime/lastUpdatedDateTime as an epoch-seconds number carrying more sub-second precision than AWS ever serialises, so the timestamp members of the listing fail the recorded timestamp shape even though the status matches (200 vs 200). 1 cause.

Cause 1 of 1: $.schemas[*].creationDateTime and $.schemas[*].lastUpdatedDateTime are emitted with sub-millisecond (microsecond/nanosecond-derived) digits.
AWS: Smithy ListSchemas -> ListSchemasResponse.schemas (DatasetSchemaSummary); DatasetSchemaSummary.creationDateTime and .lastUpdatedDateTime both target `Date` (com.amazonaws.personalize#Date, type timestamp) with no `timestampFormat` override, documented as "The date and time (in Unix time) that the schema was created/last updated". Under the service's awsJson1_1 protocol a timestamp with no override is serialised as epoch seconds. The literal instant is per-run, so the corpus records it as '<shaped-not-asserted>' and asserts only its shape: recorded behavior only for the precision. Hypothesis: the recorded shape is epoch seconds at AWS's at-most-millisecond resolution (at most three fractional digits). The requirement is that the number have that recorded epoch-seconds shape; it is never that it equal any one run's instant.
Emulator: it serialises the raw f64 conversion of the stored instant - the replay shows `got 1796976990.4534528` for both members, seven fractional digits - a precision the real service does not produce. No status, error code or error message is involved (200 vs 200 on both sides).
Why: a client that round-trips the value (persisting it, re-sending it, or comparing it with a timestamp obtained from another AWS API) sees a resolution AWS never emits; strict deserialisers that map epoch-seconds onto a millisecond-resolution instant, and consumers that render or hash the raw JSON number, disagree with the real service. It also leaks the emulator host's wall-clock resolution through a modelled value.
Fix: the shared timestamp serialisation used by the Personalize read handlers - the SystemTime -> aws_smithy_types::DateTime conversion in the service's state module (`timestamp_of` in services/service-com-amazonaws-personalize-amazonpersonalize/src/state.rs, which hands `DateTime::from_secs_f64` the full `as_secs_f64` value) - must build the DateTime at AWS's epoch-seconds resolution; the ListSchemas serializer then inherits the correct shape along with the other Describe*/List* outputs.
Traces: personalize-schema-listing-membership#task#2 (ListSchemas, cluster of 1).

Related open issue: 20261210T064126Z-personalize-mints-response-values-with-the-wrong-shape.md describes the same timestamp-precision defect on DescribeDatasetGroup/DescribeDatasetExportJob/ListDatasets/ListEventTrackers (and names a ListSchemas step), but it does NOT carry this replayed cluster's key - the replay reports this ListSchemas cluster as unowned - so it is filed here with its own fixture step and the two should be closed together.

## Evidence
personalize-schema-listing-membership#task#2, ListSchemas, expected status 200, actual status 200, verdict mismatch:
  "$.schemas[name=\"sim2real-probe-pers-lst-sch-6db4dc27\"].creationDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796976990.4534528)"
  "$.schemas[name=\"sim2real-probe-pers-lst-sch-6db4dc27\"].lastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796976990.4534528)"
Expected: an epoch-seconds number with the recorded timestamp shape (AWS's at-most-millisecond resolution). Actual: an epoch-seconds number with seven fractional digits. The schema name in the JSON path (`sim2real-probe-pers-lst-sch-6db4dc27`) and the instant itself are per-run values, not requirements; the requirement is the shape of the number. Smithy cited: ListSchemas / DatasetSchemaSummary.creationDateTime, .lastUpdatedDateTime -> target com.amazonaws.personalize#Date (timestamp, no timestampFormat trait).

## Steps to Reproduce
1. Replay fixture personalize-schema-listing-membership, step task#2.
2. Equivalently, by hand: CreateSchema(name=<n>, schema=<avro json>) against the emulator, then call ListSchemas and read $.schemas[?name==<n>].creationDateTime / .lastUpdatedDateTime.
3. Count the fractional digits of the epoch-seconds number: the emulator returns seven (e.g. ...0.4534528), while AWS returns at most three (millisecond resolution), so the value fails the recorded timestamp shape.
