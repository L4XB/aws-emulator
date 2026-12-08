Issue-Source: trace-sweep-divergence
Issue-Trace: s3tables-error-paths-table-conflicts-and-notfound
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3tables-error-paths-table-conflicts-and-notfound s3tables-s3t-get-table-with-both-the-arn-and-the-triple-rejected s3tables-table-create-and-inspect s3tables-table-lifecycle-iceberg
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|GetTable|2xx->2xx|$.modifiedAt
Issue-Commit: 98f9a0d6ad8e3f4dd843048b7f8196df7a7b3254

# s3tables GetTable omits required modifiedAt timestamp from response

> _Note: this issue was identified against the code base at commit `98f9a0d6ad8e3f4dd843048b7f8196df7a7b3254`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTable

## Description
Cause 1 of 1: GetTable returns HTTP 200 with an otherwise well-formed table description, but the `modifiedAt` member is absent from the JSON body entirely.

AWS: Smithy model services/service-com-amazonaws-s3tables-s3tablebuckets/smithy-model/com-amazonaws-s3tables-s3tablebuckets.json, operation GetTable (GET /get-table, success code 200). `GetTableResponse.modifiedAt` targets `Timestamp` and is declared `@required` with `@timestampFormat("date-time")`. It sits alongside the other required audit members `createdAt`, `createdBy`, `modifiedBy` and `ownerAccountId`. Because the member is `@required`, AWS always serializes it on a 200 response as an RFC3339 date-time string; its value is the instant the table record was last mutated (it equals `createdAt` for a table that has never been updated, and advances on every mutating operation such as UpdateTableMetadataLocation). The value is per-run state, not a fixed constant — only its presence and date-time format are the requirement.

Emulator: the response body has no `modifiedAt` key at all. Replay reports `$.modifiedAt: missing` on the 200 body for every GetTable step in the corpus (expected a date-time string, got None). The status itself is correct (200 expected, 200 actual), and no other member of the response diverges, so `createdAt`/`modifiedBy` are being populated while `modifiedAt` is not — the gap is specific to this one member rather than to the audit block as a whole.

Why: `modifiedAt` is a required member, so a generated AWS SDK models it as non-optional and a client may dereference it unconditionally. Omitting it makes SDKs that enforce required-member presence fail to deserialize the GetTable response, turning a successful call into a client-side parse error. Clients that do tolerate the absence lose change detection entirely: any workflow that polls GetTable and compares `modifiedAt` to decide whether a table's metadata moved (cache invalidation, Iceberg metadata-location refresh, drift detection, reconciliation loops) can never observe a change and will either spin forever or silently serve stale metadata. It also breaks the AWS invariant that `modifiedAt >= createdAt` on every table.

Fix: the GetTable path for s3tables. If the stored table record already tracks a last-modified instant, the GetTable output serializer is dropping it and must emit it as an RFC3339 date-time under key `modifiedAt`. If the record carries no such field, the table state needs one: set it to the creation instant in CreateTable and advance it in every mutating table operation, then serialize it from GetTable. Whichever layer it is, `modifiedAt` must be unconditionally present on a 200 GetTable response, since the model marks it required.

Traces: 8 steps in one cluster, divergence_key `service=s3tables|GetTable|status=200->200|keys=$.modifiedAt` — s3tables-error-paths-table-conflicts-and-notfound#task#6 and #task#8; s3tables-s3t-get-table-with-both-the-arn-and-the-triple-rejected#task#6 and #task#7; s3tables-table-create-and-inspect#task#4 and #task#5; s3tables-table-lifecycle-iceberg#task#4 and #task#5. The fault reproduces on freshly created tables and on tables inspected after lifecycle operations alike, so it is unconditional and not tied to a particular table's history.

## Evidence
Replay of trace set simparity-wire-aws-v1 (61 fixtures, 582 steps, 574 passed, 8 mismatched, score 98.6%).

Verdict: mismatch. Expected status 200, actual status 200 — the divergence is in the response body only.
Detail reported by replay: `$.modifiedAt: missing (expected '2026-09-05T10:31:31.378424172Z', got None)`. The recorded literal is one run's clock value and is NOT the requirement; the requirement is that the key is present and holds an RFC3339 date-time reflecting the table's last-modified instant.

Expected (AWS, per Smithy): GetTable 200 body contains `modifiedAt` as a required `@timestampFormat("date-time")` string, alongside the other required members `name`, `type`, `tableARN`, `namespace`, `versionToken`, `warehouseLocation`, `createdAt`, `createdBy`, `modifiedBy`, `ownerAccountId`, `format`.
Actual (emulator): 200 body with `modifiedAt` absent; every other asserted member matches.

Cluster: divergence_key `service=s3tables|GetTable|status=200->200|keys=$.modifiedAt`, affected_count 8, all GetTable, all status 200->200, all failing on the same single JSON path.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `s3tables-error-paths-table-conflicts-and-notfound`, step `task#6` (the representative). It performs a GetTable against an existing table and asserts the 200 response body.
3. Observe the response is HTTP 200 but its JSON body has no `modifiedAt` key, so the assertion on `$.modifiedAt` fails with `missing`.
4. The same failure reproduces on the other 7 steps of the cluster: `s3tables-error-paths-table-conflicts-and-notfound#task#8`, `s3tables-s3t-get-table-with-both-the-arn-and-the-triple-rejected#task#6` and `#task#7`, `s3tables-table-create-and-inspect#task#4` and `#task#5`, `s3tables-table-lifecycle-iceberg#task#4` and `#task#5`.
5. Minimal path: CreateTable a table, then GetTable it by ARN (or by the bucket/namespace/name triple) and inspect the body — `modifiedAt` should be an RFC3339 date-time equal to `createdAt` for a never-updated table, and should advance after a mutating operation such as UpdateTableMetadataLocation.
