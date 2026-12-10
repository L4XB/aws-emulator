Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-describe-users-filter-value-whitespace
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-describe-users-filter-value-whitespace elasticache-serverless-snapshot-describe-export-delete
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeUsers|2xx->4xx|$.DescribeUsersResponse
Issue-Key: elasticache|DescribeUsers|2xx->4xx|status
Issue-Key: elasticache|ExportServerlessCacheSnapshot|2xx->2xx|$.ExportServerlessCacheSnapshotResponse.ExportServerlessCacheSnapshotResult.ServerlessCacheSnapshot.Status
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 622fdbf603d5d707ab4ed9270017e4ed9d9c32cd

# ElastiCache accepted requests return wrong results for DescribeUsers filters and snapshot export status

> _Note: this issue was identified against the code base at commit `622fdbf603d5d707ab4ed9270017e4ed9d9c32cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUsers

## Description
Two net-new wire causes with one shared fault family: on requests AWS ACCEPTS, the emulator does not produce AWS's result — one read is refused outright, and one mutation returns the pre-transition state. No open ElastiCache issue covers either. Both causes must be closed before this issue is submitted.

Cause 1 of 2: DescribeUsers refuses a filter value that AWS accepts.
AWS: Smithy: DescribeUsers.Filters -> FilterList of Filter, whose Name is required with @pattern("\\S") and whose Values is a required FilterValueList @length(min 1) — the VALUES carry no pattern and no no-whitespace constraint, and the operation's only input-fault error is InvalidParameterCombinationException (code `InvalidParameterCombination`, HTTP 400); there is no modeled InvalidParameterValue on DescribeUsers at all. Recorded behavior: a filter value containing (or consisting of) whitespace is a legal request: the call is ACCEPTED with HTTP 200 and simply matches nothing, so DescribeUsersResult.Users comes back empty and ResponseMetadata carries a RequestId. Filtering is a match operation, not a validation one.
Emulator: HTTP 400 — the DescribeUsersResponse body is absent entirely, so the caller gets an error instead of an empty result set.
Why: a valid read is refused. A client that lists users by a filter value sourced from user input or from another API (a name with a leading/trailing space, or an empty-ish token) gets a hard failure instead of 'no matches', so pagination/listing code aborts where AWS returns an empty page; and because no InvalidParameterValue is modeled on DescribeUsers, the raised error is not one the client's typed handlers expect.
Fix: the Filters handling in the DescribeUsers handler in the elasticache crate — filter values must be matched, not validated; only the modeled combination faults may refuse this operation.
Traces: elasticache-describe-users-filter-value-whitespace#task#3 (cluster also covering #task#4 and #task#5).

Cause 2 of 2: ExportServerlessCacheSnapshot returns the snapshot still 'available' instead of 'exporting'.
AWS: Smithy: ExportServerlessCacheSnapshot -> ExportServerlessCacheSnapshotResponse.ServerlessCacheSnapshot -> ServerlessCacheSnapshot.Status (String; the model documents it only as "The current status of the serverless cache" and lists no enum — recorded behavior for the value set). Recorded behavior: a successful ExportServerlessCacheSnapshot on an `available` snapshot answers HTTP 200 and the returned snapshot's Status is already the in-progress value `exporting` — the export request transitions the snapshot out of `available` and the response reflects the post-request state.
Emulator: HTTP 200 with the right body shape, but ServerlessCacheSnapshot.Status is `available` — the export is accepted without moving the snapshot's status.
Why: a client that starts an export and then waits for the snapshot to leave `exporting` (or that asserts the export was accepted by reading Status) sees the snapshot as idle, so it either concludes nothing happened or treats the export as already finished and reads the S3 destination before it exists.
Fix: the state transition in the ExportServerlessCacheSnapshot handler / serverless-cache-snapshot state in the elasticache crate — set the snapshot's Status to `exporting` as part of accepting the export, and serialize that value in the response.
Traces: elasticache-serverless-snapshot-describe-export-delete#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator, service elasticache:

Cause 1 — elasticache-describe-users-filter-value-whitespace#task#3 (cluster also covering #task#4 and #task#5): status expected 200, got 400; $.DescribeUsersResponse missing — expected {'DescribeUsersResult': {'Users': ''}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}, got None. The recorded response is an EMPTY Users list with a 200; the emulator produced no DescribeUsersResponse at all.

Cause 2 — elasticache-serverless-snapshot-describe-export-delete#task#12: status 200 expected, 200 got; $.ExportServerlessCacheSnapshotResponse.ExportServerlessCacheSnapshotResult.ServerlessCacheSnapshot.Status expected 'exporting', got 'available'.

## Steps to Reproduce
Boot the emulator from this checkout and replay the elasticache wire fixtures (replay_wire_corpus, trace set simparity-wire-aws-v1).

Cause 1: signed awsQuery POST Action=DescribeUsers with Filters.member.1.Name=UserId and Filters.member.1.Values.member.1 set to a whitespace-bearing value. Expect HTTP 200 with an empty DescribeUsersResult/Users list; the emulator answers 400 with no DescribeUsersResponse. Replay elasticache-describe-users-filter-value-whitespace#task#3.

Cause 2: create a serverless cache and a snapshot of it, wait until the snapshot is `available`, then signed awsQuery POST Action=ExportServerlessCacheSnapshot&ServerlessCacheSnapshotName=<that snapshot>&S3BucketName=<a bucket>. Expect HTTP 200 with ServerlessCacheSnapshot.Status='exporting'; the emulator returns 'available'. Replay elasticache-serverless-snapshot-describe-export-delete#task#12.
