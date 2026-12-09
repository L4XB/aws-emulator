Issue-Source: trace-sweep-divergence
Issue-Trace: key-value-store-last-modified-time-utc-iso8601
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: key-value-store-last-modified-time-utc-iso8601 response-headers-policy-last-modified-time-utc-iso8601
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateKeyValueStore|2xx->2xx|$.KeyValueStore.LastModifiedTime
Issue-Key: cloudfront|DescribeKeyValueStore|2xx->2xx|$.KeyValueStore.LastModifiedTime
Issue-Key: cloudfront|CreateResponseHeadersPolicy|2xx->2xx|$.ResponseHeadersPolicy.LastModifiedTime
Issue-Key: cloudfront|GetResponseHeadersPolicy|2xx->2xx|$.ResponseHeadersPolicy.LastModifiedTime
Issue-Key: cloudfront|ListResponseHeadersPolicies|2xx->2xx|$.ResponseHeadersPolicyList.Items.ResponseHeadersPolicySummary[*]
Issue-Related: 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront serializes LastModifiedTime with microsecond precision instead of AWS's ISO-8601 form

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyValueStore

## Description
CloudFront timestamps are serialized in a form AWS does not emit: the emulator writes a six-digit fractional second (microseconds). The corpus asserts the SHAPE of these timestamps, not their value, and the shape assertion fails on every operation that returns one. 5 net-new causes across two resource types; the instant itself is a per-run value and is NOT what this issue is about.

Cause 1 of 5: CreateKeyValueStore's LastModifiedTime.
AWS: 201 with `KeyValueStore.LastModifiedTime` as a UTC ISO-8601 date-time with at most millisecond precision (three fractional digits) and a `Z` offset. Smithy: `KeyValueStore.LastModifiedTime` -> `timestamp`, required ("The last-modified time of the key value store"); the fixture is named for the contract it checks (key-value-store-last-modified-time-utc-iso8601) and the recording's timestamps carry no microsecond field.
Emulator: 201 with a six-fractional-digit value (e.g. `...T09:58:47.594034Z`), which fails the asserted shape.
Why: a client with a strict ISO-8601/RFC-3339 millisecond parser — the precision AWS SDK timestamp deserializers are built around — rejects or truncates the value, so a freshly created store appears to have no usable modification time.
Fix: the CloudFront timestamp serializer (the REST-XML/JSON date-time formatter shared by these responses) — render at most millisecond precision.
Traces: key-value-store-last-modified-time-utc-iso8601#task#1.

Cause 2 of 5: DescribeKeyValueStore's LastModifiedTime.
AWS: 200 with the same timestamp form.
Emulator: 200 with the microsecond form.
Fix: as Cause 1.
Traces: key-value-store-last-modified-time-utc-iso8601#task#2.

Cause 3 of 5: CreateResponseHeadersPolicy's LastModifiedTime.
AWS: 201 with `ResponseHeadersPolicy.LastModifiedTime` in the same form.
Emulator: 201 with the microsecond form.
Fix: as Cause 1.
Traces: response-headers-policy-last-modified-time-utc-iso8601#task#1. (The same cluster also flags `$headers.location`; that part is host-dependent and belongs to open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md — only the timestamp is claimed here.)

Cause 4 of 5: GetResponseHeadersPolicy's LastModifiedTime.
AWS: 200 with the same form.
Emulator: 200 with the microsecond form.
Fix: as Cause 1.
Traces: response-headers-policy-last-modified-time-utc-iso8601#task#2.

Cause 5 of 5: ListResponseHeadersPolicies carries the same bad form inside each summary.
AWS: 200 and each `ResponseHeadersPolicyList.Items.ResponseHeadersPolicySummary` entry carries a `ResponseHeadersPolicy.LastModifiedTime` in the millisecond form; every other element of the summary already matches.
Emulator: 200 with the microsecond form inside the summary, so the whole summary fails comparison on that one element.
Why: the defect is in the listing path too, not only in the single-resource reads.
Fix: as Cause 1 (the same formatter, reached through the list serializer).
Traces: response-headers-policy-last-modified-time-utc-iso8601#task#3.

## Evidence
Replay of simparity-wire-aws-v1 (statuses all match; the assertions are shape assertions, '<shaped-not-asserted>' meaning 'any value of AWS's shape'):
- key-value-store-last-modified-time-utc-iso8601#task#1 (CreateKeyValueStore, 201): $.KeyValueStore.LastModifiedTime shape check fails on '2026-12-09T09:58:47.594034Z' (6 fractional digits).
- key-value-store-last-modified-time-utc-iso8601#task#2 (DescribeKeyValueStore, 200): same value, same failure.
- response-headers-policy-last-modified-time-utc-iso8601#task#1 (CreateResponseHeadersPolicy, 201): $.ResponseHeadersPolicy.LastModifiedTime '2026-12-09T09:58:00.613449Z'.
- #task#2 (GetResponseHeadersPolicy, 200): same.
- #task#3 (ListResponseHeadersPolicies, 200): the summary differs only in ResponseHeadersPolicy.LastModifiedTime ('2026-12-09T09:58:00.613449Z').
Fixture names state the asserted contract: '...-last-modified-time-utc-iso8601'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. POST /2020-05-31/key-value-store, then GET /2020-05-31/key-value-store/{Name}: both responses carry LastModifiedTime with six fractional digits.
3. POST /2020-05-31/response-headers-policy, then GET it and GET /2020-05-31/response-headers-policy (list): the same six-digit form appears in all three, including inside the list summary.
4. Re-replay the fixture steps under Traces and confirm the LastModifiedTime shape assertions pass.
