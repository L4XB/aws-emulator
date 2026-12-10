Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-28b6c191/d3607579-e20c-419f-8aa0-8e2e55da6c46-1"].creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-28b6c191/d3607579-e20c-419f-8aa0-8e2e55da6c46-1"].latestRevision.creationTime
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 377ebcb95de471a947adc8e28736f6da6d1c3e07

# ListConfigurations renders creationTime with six fractional digits instead of MSK milliseconds

> _Note: this issue was identified against the code base at commit `377ebcb95de471a947adc8e28736f6da6d1c3e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConfigurations

## Description
Cause 1 of 1 — ListConfigurations serializes configuration timestamps with microsecond precision, so every element of the list body carries a timestamp shape AWS never emits.

AWS: Smithy (services/service-com-amazonaws-kafka-kafka) models ListConfigurations as GET /v1/configurations returning Configurations: __listOfConfiguration; Configuration.CreationTime and Configuration.LatestRevision.CreationTime both target com.amazonaws.kafka#__timestampIso8601 with timestampFormat 'date-time' (RFC3339). The model fixes the format but not the precision, so for precision this is recorded behavior only: MSK accepts up to nine fractional digits on write and renders the value on read as a UTC RFC3339 instant with exactly three fractional digits and a 'Z' offset (<yyyy-mm-dd>T<hh:mm:ss>.<mmm>Z). The requirement is that serialized shape — three fractional digits, UTC 'Z' — for each listed configuration; the instant itself is a per-run value and is not asserted.

Emulator: the list path emits six fractional digits — $.configurations[*].creationTime and $.configurations[*].latestRevision.creationTime come back like '...T...:39.510003Z' / '...T...:39.525474Z' (microseconds), which fails the recorded three-digit shape assertion. Status is 200 on both sides, so the body is well-formed but wrongly shaped.

Why: a client that parses, string-compares or round-trips MSK timestamps (fixed-width RFC3339 parsers, golden-file/console comparisons, config-drift tooling that diffs a listed configuration against a described one) sees a precision AWS never produces; the same configuration can even compare unequal between a list and a describe response.

Fix: the kafka timestamp serializer used by the ListConfigurations response path (the Configuration list-element serializer) — truncate/round __timestampIso8601 to milliseconds before rendering, and apply it to LatestRevision.CreationTime as well as CreationTime.

Note on an existing issue: open issue 20261209T105328Z-kafka-msk-read-responses-omit-server-side-defaults-and.md describes this same precision class and mentions ListConfigurations, but its ListConfigurations replay keys are pinned to a different run's generated configuration ARN, so they do not match this step and the replay reports this cluster as unowned — it is filed here so the ListConfigurations step is actually gated and re-replayed.

Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (65 fixtures, 300 steps, 271 passed, 29 mismatched, score 90.3%).

Cluster service=kafka|ListConfigurations|status=200->200, fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read step task#7, owned_by: none, stub_path: none.

Expected (AWS recording) vs actual (emulator), both HTTP 200:
- $.configurations[arn="...configuration/<name>/<id>-1"].creationTime: expected the recorded three-fractional-digit UTC 'Z' shape (shape-asserted, value not asserted), got '2026-12-10T01:08:39.510003Z' (six fractional digits).
- $.configurations[arn="...configuration/<name>/<id>-1"].latestRevision.creationTime: expected the same three-fractional-digit UTC 'Z' shape, got '2026-12-10T01:08:39.525474Z'.

The ARNs, names and instants above are per-run values from this replay; the requirement is the fractional-digit count and the 'Z' offset.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Representative: fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read, step task#7 — the fixture creates an MSK configuration (CreateConfiguration, with a sub-millisecond write precision), then calls ListConfigurations (GET /v1/configurations).
3. In the 200 response, inspect each element of $.configurations: count the fractional-second digits of .creationTime and .latestRevision.creationTime.
4. AWS/recorded: exactly three fractional digits with a 'Z' offset. Emulator: six fractional digits, so the step mismatches.
5. Confirm the fix by re-replaying that fixture step; the describe/revision paths of the same fixture are covered by the separate open issue noted in the description.
