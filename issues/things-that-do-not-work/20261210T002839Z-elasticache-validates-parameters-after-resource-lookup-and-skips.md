Issue-Source: trace-sweep-divergence
Issue-Trace: describe-cache-parameter-groups-name-with-marker-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: describe-cache-parameter-groups-name-with-marker-rejected elasticache-describe-user-groups-id-with-marker-combination elasticache-batch-apply-update-action-replication-group-id-count elasticache-batch-stop-update-action-target-count-and-identifier-validation elasticache-export-serverless-cache-snapshot-name-validation
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheParameterGroups|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|DescribeCacheParameterGroups|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|DescribeUserGroups|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|DescribeUserGroups|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|BatchApplyUpdateAction|4xx->4xx|status
Issue-Key: elasticache|BatchStopUpdateAction|4xx->4xx|status
Issue-Key: elasticache|ExportServerlessCacheSnapshot|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|ExportServerlessCacheSnapshot|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|ExportServerlessCacheSnapshot|4xx->4xx|status
Issue-Related: 20261210T002839Z-elasticache-request-validation-returns-smithy-validationerror-instead-of.md
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 622fdbf603d5d707ab4ed9270017e4ed9d9c32cd

# ElastiCache validates parameters after resource lookup and skips InvalidParameterCombination checks

> _Note: this issue was identified against the code base at commit `622fdbf603d5d707ab4ed9270017e4ed9d9c32cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameterGroups

## Description
Five distinct, net-new wire causes, all one fault family: the ElastiCache emulator evaluates a request's parameters in the wrong order and on the wrong dimension. Two operations never perform the mutually-exclusive-parameter (InvalidParameterCombination) check at all and instead reject the pagination token as an invalid value; three operations perform a resource lookup BEFORE validating the request, so a request that AWS refuses as malformed input (HTTP 400, InvalidParameterValue) comes back as a not-found fault (HTTP 404). In AWS's awsQuery services, request validation always precedes resource resolution, so the status, the error code and the message all diverge. No open ElastiCache issue covers this family. All five causes must be closed before this issue is submitted.

Cause 1 of 5: DescribeCacheParameterGroups does not detect CacheParameterGroupName + Marker as a combination fault.
AWS: Smithy: DescribeCacheParameterGroups input has CacheParameterGroupName (String), Marker (String) and MaxRecords, is @paginated(inputToken: Marker), and declares InvalidParameterCombinationException -> awsQueryError code `InvalidParameterCombination`, HTTP 400 alongside InvalidParameterValueException. Recorded behavior: naming CacheParameterGroupName together with Marker is refused with HTTP 400, code `InvalidParameterCombination` and the wholly fixed message "CacheParameterGroupName and Marker cannot both be provided." — the two member names in that sentence are the modeled member names, and no request value appears in it. The marker's own value is irrelevant: the request is refused because the two members are mutually exclusive.
Emulator: HTTP 400 with code `InvalidParameterValue` and message "Invalid value <marker> for Marker." — it skips the combination rule and instead fails the marker as an unparseable value.
Why: a client that catches InvalidParameterCombinationException, or that reads the message to learn which two members conflict, sees a value error on Marker instead and is told to fix the token — but any token value fails while the name is also present, so the advice is a dead end.
Fix: the input validation of the DescribeCacheParameterGroups handler in the elasticache crate — the mutually-exclusive CacheParameterGroupName/Marker check must run before the Marker token is decoded.
Traces: describe-cache-parameter-groups-name-with-marker-rejected#task#1.

Cause 2 of 5: DescribeUserGroups does not detect UserGroupId + Marker as a combination fault.
AWS: Smithy: DescribeUserGroups input has UserGroupId, Marker and MaxRecords, is @paginated(inputToken: Marker), and declares InvalidParameterCombinationException -> code `InvalidParameterCombination`, HTTP 400. Recorded behavior: naming UserGroupId together with Marker is refused with HTTP 400, code `InvalidParameterCombination` and the wholly fixed message "UserGroup id can't be specified at the same time as Marker."
Emulator: HTTP 400 with code `InvalidParameterValue` and message "Invalid value <marker> for Marker." — the same substitution as Cause 1.
Why: same as Cause 1 — typed handling of the combination fault never fires and the message misdirects the caller to the token.
Fix: the input validation of the DescribeUserGroups handler in the elasticache crate (the shared id/Marker exclusivity rule should run ahead of marker decoding).
Traces: elasticache-describe-user-groups-id-with-marker-combination#task#1.

Cause 3 of 5: BatchApplyUpdateAction resolves ServiceUpdateName before validating the target count.
AWS: Smithy: BatchApplyUpdateAction.ServiceUpdateName is required; ReplicationGroupIds and CacheClusterIds are @length(min 0, max 20); the operation declares InvalidParameterValueException (code `InvalidParameterValue`, HTTP 400) and ServiceUpdateNotFoundFault (code `ServiceUpdateNotFoundFault`, HTTP 404). Recorded behavior: when the request both names a non-existent service update AND exceeds the 20-target total, AWS answers the INPUT fault — HTTP 400, code `InvalidParameterValue`, message "Too many replication group id/cache cluster id provided. Maximum 20 in total." (fixed text; 20 is the modeled maximum). Validation precedes the service-update lookup.
Emulator: HTTP 404 with code `ServiceUpdateNotFoundFault` and message "ServiceUpdate <service-update-name> not found." — the lookup ran first, so the request-level breach is never reported.
Why: the status class changes from 400 to 404, so a client's retry/branching on 4xx sub-class and on the modeled exception type both pick the wrong branch; a caller told the service update does not exist will go create or rename one and still be refused, because the real defect is the target count.
Fix: handler ordering in BatchApplyUpdateAction in the elasticache crate — run full input validation before resolving ServiceUpdateName in state.
Traces: elasticache-batch-apply-update-action-replication-group-id-count#task#3.

Cause 4 of 5: BatchStopUpdateAction has the same ordering inversion.
AWS: Smithy: BatchStopUpdateAction with the same required ServiceUpdateName, the same @length(max 20) target lists and the same InvalidParameterValueException (400) / ServiceUpdateNotFoundFault (404) pair. Recorded behavior: HTTP 400, code `InvalidParameterValue`, message "Too many replication group id/cache cluster id provided. Maximum 20 in total."
Emulator: HTTP 404, code `ServiceUpdateNotFoundFault`, message "ServiceUpdate <service-update-name> not found."
Why: same as Cause 3.
Fix: handler ordering in BatchStopUpdateAction in the elasticache crate (shared validator with BatchApplyUpdateAction, invoked before state lookup).
Traces: elasticache-batch-stop-update-action-target-count-and-identifier-validation#task#2 (and #task#7, #task#8).

Cause 5 of 5: ExportServerlessCacheSnapshot looks up a blank snapshot name instead of rejecting it.
AWS: Smithy: ExportServerlessCacheSnapshot.ServerlessCacheSnapshotName and .S3BucketName are both required Strings; the operation declares InvalidParameterValueException -> code `InvalidParameterValue`, HTTP 400 and ServerlessCacheSnapshotNotFoundFault -> code `ServerlessCacheSnapshotNotFoundFault`, HTTP 404. Recorded behavior: a blank (empty or whitespace-only) ServerlessCacheSnapshotName is refused as an input fault — HTTP 400, code `InvalidParameterValue`, message "Source serverless snapshot name must not be blank." (wholly fixed text) — the name is never used as a lookup key.
Emulator: HTTP 404 with code `ServerlessCacheSnapshotNotFoundFault` and message "Serverless cache snapshot with specified name does not exists." — the blank name is fed straight into the snapshot lookup.
Why: 404-vs-400 flips the error class a client branches on, and the message asserts a snapshot is missing when the request simply named none, so a caller cannot distinguish 'bad request' from 'snapshot deleted'.
Fix: the input validation of the ExportServerlessCacheSnapshot handler in the elasticache crate — blank-name validation before the snapshot lookup.
Traces: elasticache-export-serverless-cache-snapshot-name-validation#task#1 (and #task#2).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator, service elasticache, awsQuery protocol (XML ErrorResponse):

Cause 1 — describe-cache-parameter-groups-name-with-marker-rejected#task#1: status 400 expected, 400 got; $.ErrorResponse.Error.Code expected 'InvalidParameterCombination', got 'InvalidParameterValue'; $.ErrorResponse.Error.Message expected 'CacheParameterGroupName and Marker cannot both be provided.', got 'Invalid value page-marker for Marker.' (the 'page-marker' token is the fixture's request value; the requirement is the fixed sentence, which carries no request value).

Cause 2 — elasticache-describe-user-groups-id-with-marker-combination#task#1: status 400/400; Code expected 'InvalidParameterCombination', got 'InvalidParameterValue'; Message expected "UserGroup id can't be specified at the same time as Marker.", got 'Invalid value <marker> for Marker.'

Cause 3 — elasticache-batch-apply-update-action-replication-group-id-count#task#3: status expected 400, got 404; Code expected 'InvalidParameterValue', got 'ServiceUpdateNotFoundFault'; Message expected 'Too many replication group id/cache cluster id provided. Maximum 20 in total.', got 'ServiceUpdate <service-update-name> not found.'

Cause 4 — elasticache-batch-stop-update-action-target-count-and-identifier-validation#task#2 (cluster also covering #task#7 and #task#8): status expected 400, got 404; Code expected 'InvalidParameterValue', got 'ServiceUpdateNotFoundFault'; Message expected 'Too many replication group id/cache cluster id provided. Maximum 20 in total.', got 'ServiceUpdate <service-update-name> not found.'

Cause 5 — elasticache-export-serverless-cache-snapshot-name-validation#task#1 (cluster also covering #task#2): status expected 400, got 404; Code expected 'InvalidParameterValue', got 'ServerlessCacheSnapshotNotFoundFault'; Message expected 'Source serverless snapshot name must not be blank.', got 'Serverless cache snapshot with specified name does not exists.'

The service-update names and marker tokens in the actual messages are per-run fixture values and are not themselves the finding; the finding is the status/code/fixed-message divergence.

## Steps to Reproduce
Boot the emulator from this checkout and replay the elasticache wire fixtures (replay_wire_corpus, trace set simparity-wire-aws-v1). Each cause is one signed awsQuery POST:

Cause 1: Action=DescribeCacheParameterGroups&CacheParameterGroupName=<any>&Marker=<any token>. Expect 400 / InvalidParameterCombination / 'CacheParameterGroupName and Marker cannot both be provided.' Replay describe-cache-parameter-groups-name-with-marker-rejected#task#1.

Cause 2: Action=DescribeUserGroups&UserGroupId=<any>&Marker=<any token>. Expect 400 / InvalidParameterCombination / "UserGroup id can't be specified at the same time as Marker." Replay elasticache-describe-user-groups-id-with-marker-combination#task#1.

Cause 3: Action=BatchApplyUpdateAction&ServiceUpdateName=<a name that does not exist> with 21 ReplicationGroupIds.member.N entries. Expect 400 / InvalidParameterValue / 'Too many replication group id/cache cluster id provided. Maximum 20 in total.' Replay elasticache-batch-apply-update-action-replication-group-id-count#task#3.

Cause 4: the same request with Action=BatchStopUpdateAction. Replay elasticache-batch-stop-update-action-target-count-and-identifier-validation#task#2.

Cause 5: Action=ExportServerlessCacheSnapshot&ServerlessCacheSnapshotName=&S3BucketName=<any>. Expect 400 / InvalidParameterValue / 'Source serverless snapshot name must not be blank.' Replay elasticache-export-serverless-cache-snapshot-name-validation#task#1.
