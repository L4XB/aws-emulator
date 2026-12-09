Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-protected-query-cancellation
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-protected-query-cancellation
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|StartProtectedQuery|2xx->2xx|$.protectedQuery.resultConfiguration.outputConfiguration.s3.singleFileOutput
Issue-Key: cleanrooms|UpdateProtectedQuery|2xx->2xx|$.protectedQuery.resultConfiguration.outputConfiguration.s3.singleFileOutput
Issue-Key: cleanrooms|GetProtectedQuery|2xx->2xx|$.protectedQuery.resultConfiguration.outputConfiguration.s3.singleFileOutput
Issue-Key: cleanrooms|GetProtectedQuery|2xx->2xx|$.protectedQuery.statistics
Issue-Key: cleanrooms|UpdateProtectedQuery|2xx->2xx|$.protectedQuery.statistics
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# cleanrooms protected-query responses omit singleFileOutput and statistics (4 causes)

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartProtectedQuery

## Description
Every protected-query response in this emulator drops two modeled members: the S3 output configuration's `singleFileOutput` flag and, once the query reaches a settled status, the `statistics` structure. This issue bundles FOUR causes (one per operation/step where the replay observed it); all four must be closed.

For all four causes the requirement is the same:
  AWS: Smithy: ProtectedQueryS3OutputConfiguration.singleFileOutput targets Boolean and documents "Indicates whether files should be output as a single file (TRUE) or output as multiple files (FALSE)"; ProtectedQuery.statistics targets ProtectedQueryStatistics ("Statistics about protected query execution"). Recorded responses: `resultConfiguration.outputConfiguration.s3.singleFileOutput` is always present, defaulted to false when the request did not set it; and `statistics` is present with `totalDurationInMillis` (a per-run duration — the requirement is that the member and its field exist, not the number) on reads of a query that has executed or settled. The emulator must emit the explicit false rather than omitting the flag.
  Emulator: the members are absent from the response body.
  Why: absent and false are different values to every SDK — a client cannot tell that AWS defaulted single-file output to false, and a client that reports query duration (or waits on statistics to decide a query has run) gets null for a settled query.
  Fix: the protected-query result-configuration serializer (default and emit singleFileOutput) and the protected-query state/serializer for statistics.

Cause 1 of 4: StartProtectedQuery omits resultConfiguration.outputConfiguration.s3.singleFileOutput.
  Traces: cleanrooms-protected-query-cancellation#task#14.

Cause 2 of 4: UpdateProtectedQuery omits the same flag on the response to the update.
  Traces: cleanrooms-protected-query-cancellation#task#15.

Cause 3 of 4: GetProtectedQuery omits the flag AND `statistics` (expected {totalDurationInMillis: <duration>}).
  Traces: cleanrooms-protected-query-cancellation#task#16.

Cause 4 of 4: UpdateProtectedQuery on the settled query omits the flag AND `statistics`.
  Traces: cleanrooms-protected-query-cancellation#task#18.

Related but NOT covering these: the resolved issue "Protected-query responses are incomplete and the query never succeeds: StartProtectedQuery/GetProtectedQuery drop computeConfiguration, differentialPrivacy..." covered other members of the same structures and does not carry these replay keys.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout; all four steps 200 -> 200 with a diverging body.

1) cleanrooms-protected-query-cancellation#task#14 StartProtectedQuery — $.protectedQuery.resultConfiguration.outputConfiguration.s3.singleFileOutput: missing (expected False, got None).
2) cleanrooms-protected-query-cancellation#task#15 UpdateProtectedQuery — same member missing (expected False).
3) cleanrooms-protected-query-cancellation#task#16 GetProtectedQuery — singleFileOutput missing (expected False) and $.protectedQuery.statistics missing (expected {'totalDurationInMillis': <per-run duration>}).
4) cleanrooms-protected-query-cancellation#task#18 UpdateProtectedQuery — singleFileOutput missing (expected False) and $.protectedQuery.statistics missing (expected {'totalDurationInMillis': <per-run duration>}).

The duration itself is a per-run value and is not asserted; the presence of `statistics` and of `totalDurationInMillis` inside it is.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. POST /memberships/{id}/protectedQueries with an S3 resultConfiguration that omits singleFileOutput; confirm the response's resultConfiguration.outputConfiguration.s3 carries singleFileOutput: false (cause 1).
3. PATCH /memberships/{id}/protectedQueries/{queryId} (cancel) and confirm the same flag on that response (cause 2).
4. GET /memberships/{id}/protectedQueries/{queryId} and confirm both singleFileOutput and statistics.totalDurationInMillis are present (cause 3).
5. PATCH the settled query again and confirm both members on that response (cause 4).
