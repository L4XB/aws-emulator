Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-batch-apply-update-action-replication-group-id-count
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-batch-apply-update-action-replication-group-id-count elasticache-batch-stop-update-action-target-count-and-identifier-validation elasticache-describe-service-updates-status-filter-count-limit elasticache-serverless-cache-data-storage-unit elasticache-user-group-create-empty-user-id-member elasticache-user-group-modify-empty-remove-list
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|BatchApplyUpdateAction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|BatchApplyUpdateAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|BatchStopUpdateAction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|BatchStopUpdateAction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|DescribeServiceUpdates|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|DescribeServiceUpdates|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|CreateServerlessCache|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|CreateServerlessCache|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|CreateUserGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|CreateUserGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|ModifyUserGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|ModifyUserGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 622fdbf603d5d707ab4ed9270017e4ed9d9c32cd

# ElastiCache request validation returns Smithy ValidationError instead of InvalidParameterValue/InvalidParameterCombination

> _Note: this issue was identified against the code base at commit `622fdbf603d5d707ab4ed9270017e4ed9d9c32cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchApplyUpdateAction

## Description
Six distinct, net-new wire causes, all one fault family: where a request violates a modeled input constraint (list @length, enum value set, member @length/@pattern), the ElastiCache emulator answers with a generic Smithy constraint-violation envelope — error code `ValidationError` and a message of the form "<n> validation error(s) detected: Value '<v>' at '<lowerCamel member path>' failed to satisfy constraint: ..." — instead of the ElastiCache domain error the awsQuery service actually returns (`InvalidParameterValue` / `InvalidParameterCombination`) with ElastiCache's own fixed message text. The HTTP status is 400 in every case; only the Error/Code and Error/Message of the XML ErrorResponse diverge. `ValidationError` is not a modeled error on any of these operations, so clients get an unmodeled error type. None of the open ElastiCache issues covers this: the closest, '20261209T195053Z-elasticache-7-net-new-causes-name-engine-validation.md', is a behavioral-corpus issue about missing name/engine validation and other refusal messages, not about the constraint-violation envelope replacing the domain error code. All six causes must be closed before this issue is submitted.

Cause 1 of 6: BatchApplyUpdateAction target-count limit.
AWS: Smithy: BatchApplyUpdateAction.ReplicationGroupIds -> ReplicationGroupIdList @length(min 0, max 20) and .CacheClusterIds -> CacheClusterIdList @length(min 0, max 20); modeled error InvalidParameterValueException -> awsQueryError code `InvalidParameterValue`, HTTP 400. Recorded behavior: when the combined number of replication-group ids plus cache-cluster ids exceeds 20, the call is refused with HTTP 400, code `InvalidParameterValue` and the message "Too many replication group id/cache cluster id provided. Maximum 20 in total." — that text is entirely fixed apart from the limit (20), which is the modeled maximum; it is a combined-total rule, not a per-list one.
Emulator: HTTP 400 with code `ValidationError` and message "1 validation error detected: Value '21 items' at 'replicationGroupIds' failed to satisfy constraint: Member must have length less than or equal to 20".
Why: a client that catches InvalidParameterValueException (botocore's modeled exception for this operation) does not catch the emulator's unmodeled `ValidationError`, so the refusal escapes as a generic ClientError; the message also attributes the breach to one list rather than to the combined total, so a caller that trims only that list still fails on AWS.
Fix: the input validation of the BatchApplyUpdateAction handler in the elasticache crate — the combined-total check must raise the operation's modeled InvalidParameterValueException with ElastiCache's message, ahead of the generic protocol-level constraint validator.
Traces: elasticache-batch-apply-update-action-replication-group-id-count#task#1.

Cause 2 of 6: BatchStopUpdateAction target-count limit — the same fault on the sibling operation.
AWS: Smithy: BatchStopUpdateAction.ReplicationGroupIds / .CacheClusterIds, both @length(min 0, max 20); modeled error InvalidParameterValueException -> code `InvalidParameterValue`, HTTP 400. Recorded behavior: identical to Cause 1 — HTTP 400, `InvalidParameterValue`, "Too many replication group id/cache cluster id provided. Maximum 20 in total."
Emulator: HTTP 400, code `ValidationError`, message "1 validation error detected: Value '21 items' at 'replicationGroupIds' failed to satisfy constraint: Member must have length less than or equal to 20".
Why: same as Cause 1 — the modeled error type is never raised, so client error handling for this operation does not fire.
Fix: the input validation of the BatchStopUpdateAction handler in the elasticache crate (it should share the combined-target-count validator with BatchApplyUpdateAction).
Traces: elasticache-batch-stop-update-action-target-count-and-identifier-validation#task#1 (and #task#3).

Cause 3 of 6: DescribeServiceUpdates status-filter count limit.
AWS: Smithy: DescribeServiceUpdates.ServiceUpdateStatus -> ServiceUpdateStatusList @length(min 0, max 3) over enum ServiceUpdateStatus (values available | cancelled | expired); modeled errors InvalidParameterValueException -> `InvalidParameterValue` and InvalidParameterCombinationException -> `InvalidParameterCombination`, both HTTP 400. Recorded behavior: more than three status values is refused with HTTP 400, code `InvalidParameterValue` and the wholly fixed message "Too many values provided for service update status."
Emulator: HTTP 400, code `ValidationError`, message "1 validation error detected: Value '4 items' at 'serviceUpdateStatus' failed to satisfy constraint: Member must have length less than or equal to 3".
Why: as above, the unmodeled code breaks typed error handling, and a client logging/matching the message sees text AWS never emits.
Fix: the ServiceUpdateStatus validation in the DescribeServiceUpdates handler in the elasticache crate.
Traces: elasticache-describe-service-updates-status-filter-count-limit#task#2 (and #task#4).

Cause 4 of 6: CreateServerlessCache DataStorage unit enum.
AWS: Smithy: CreateServerlessCache.CacheUsageLimits -> CacheUsageLimits.DataStorage -> DataStorage.Unit (required, enum DataStorageUnit with the single value GB); modeled error InvalidParameterValueException -> code `InvalidParameterValue`, HTTP 400. Recorded behavior: a unit other than GB is refused with HTTP 400, code `InvalidParameterValue` and the fixed message "Invalid value for DataStorage unit. Must be GB."
Emulator: HTTP 400, code `ValidationError`, message "1 validation error detected: Value 'TB' at 'cacheUsageLimits.dataStorage.unit' failed to satisfy constraint: Member must satisfy enum value set: [GB]".
Why: the client sees an unmodeled error code on a create path, and the message names a lowerCamel wire path AWS does not use in its messages for this operation.
Fix: the CacheUsageLimits validation in the CreateServerlessCache handler in the elasticache crate.
Traces: elasticache-serverless-cache-data-storage-unit#task#1.

Cause 5 of 6: CreateUserGroup empty UserIds member.
AWS: Smithy: CreateUserGroup.UserIds -> UserIdListInput @length(min 1) whose member UserId is @length(min 1) @pattern("^[a-zA-Z][a-zA-Z0-9\\-]*$"); modeled error InvalidParameterValueException -> code `InvalidParameterValue`, HTTP 400. Recorded behavior: an empty-string member in UserIds is refused with HTTP 400, code `InvalidParameterValue` and the wholly fixed message "User id is required."
Emulator: HTTP 400, code `ValidationError`, message "2 validation errors detected: Value '' at 'userIds.2.member' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'userIds.2.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z][a-zA-Z0-9\\-]*$" — it also reports the same empty value twice and leaks a zero-based wire index.
Why: typed handling of InvalidParameterValueException does not fire, and the emulator's message is a pattern/length dump rather than the single sentence AWS returns.
Fix: the UserIds validation in the CreateUserGroup handler in the elasticache crate.
Traces: elasticache-user-group-create-empty-user-id-member#task#3.

Cause 6 of 6: ModifyUserGroup empty UserIdsToRemove list — and here even the error CLASS is wrong.
AWS: Smithy: ModifyUserGroup.UserIdsToAdd / .UserIdsToRemove -> UserIdListInput @length(min 1); the operation declares both InvalidParameterCombinationException -> code `InvalidParameterCombination` and InvalidParameterValueException -> `InvalidParameterValue`, HTTP 400. Recorded behavior: a ModifyUserGroup that names no user to add or remove (an empty UserIdsToRemove) is refused with HTTP 400, code `InvalidParameterCombination` and the wholly fixed message "Please specify the list of user identifiers to be added or removed." — AWS treats it as a combination fault across the two members, not a per-member value fault.
Emulator: HTTP 400, code `ValidationError`, message "1 validation error detected: Value '0 items' at 'userIdsToRemove' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the client gets neither the modeled InvalidParameterCombinationException nor any hint that the correct remedy is to name at least one id in EITHER member.
Fix: the add/remove combination validation in the ModifyUserGroup handler in the elasticache crate.
Traces: elasticache-user-group-modify-empty-remove-list#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator, service elasticache, awsQuery protocol (XML ErrorResponse):

Cause 1 — elasticache-batch-apply-update-action-replication-group-id-count#task#1: status 400 expected, 400 got; $.ErrorResponse.Error.Code expected 'InvalidParameterValue', got 'ValidationError'; $.ErrorResponse.Error.Message expected 'Too many replication group id/cache cluster id provided. Maximum 20 in total.', got "1 validation error detected: Value '21 items' at 'replicationGroupIds' failed to satisfy constraint: Member must have length less than or equal to 20".

Cause 2 — elasticache-batch-stop-update-action-target-count-and-identifier-validation#task#1 and #task#3 (cluster of 2): identical expected/actual Code and Message pair as Cause 1.

Cause 3 — elasticache-describe-service-updates-status-filter-count-limit#task#2 and #task#4 (cluster of 2): Code expected 'InvalidParameterValue', got 'ValidationError'; Message expected 'Too many values provided for service update status.', got "1 validation error detected: Value '4 items' at 'serviceUpdateStatus' failed to satisfy constraint: Member must have length less than or equal to 3".

Cause 4 — elasticache-serverless-cache-data-storage-unit#task#1: Code expected 'InvalidParameterValue', got 'ValidationError'; Message expected 'Invalid value for DataStorage unit. Must be GB.', got "1 validation error detected: Value 'TB' at 'cacheUsageLimits.dataStorage.unit' failed to satisfy constraint: Member must satisfy enum value set: [GB]".

Cause 5 — elasticache-user-group-create-empty-user-id-member#task#3: Code expected 'InvalidParameterValue', got 'ValidationError'; Message expected 'User id is required.', got "2 validation errors detected: Value '' at 'userIds.2.member' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'userIds.2.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z][a-zA-Z0-9\\-]*$".

Cause 6 — elasticache-user-group-modify-empty-remove-list#task#7: Code expected 'InvalidParameterCombination', got 'ValidationError'; Message expected 'Please specify the list of user identifiers to be added or removed.', got "1 validation error detected: Value '0 items' at 'userIdsToRemove' failed to satisfy constraint: Member must have length greater than or equal to 1".

In every cause the HTTP status (400) matched; the divergence is the error code and the message text in the XML ErrorResponse/Error element.

## Steps to Reproduce
Boot the emulator from this checkout and replay the elasticache wire fixtures (replay_wire_corpus on trace set simparity-wire-aws-v1). Each cause is one signed awsQuery POST to the elasticache endpoint:

Cause 1: Action=BatchApplyUpdateAction with ServiceUpdateName=<any> and 21 ReplicationGroupIds.member.N entries. Expect 400 / InvalidParameterValue / "Too many replication group id/cache cluster id provided. Maximum 20 in total." Replay elasticache-batch-apply-update-action-replication-group-id-count#task#1.

Cause 2: the same request shape with Action=BatchStopUpdateAction. Replay elasticache-batch-stop-update-action-target-count-and-identifier-validation#task#1.

Cause 3: Action=DescribeServiceUpdates with four ServiceUpdateStatus.member.N values. Expect 400 / InvalidParameterValue / "Too many values provided for service update status." Replay elasticache-describe-service-updates-status-filter-count-limit#task#2.

Cause 4: Action=CreateServerlessCache with CacheUsageLimits.DataStorage.Unit=TB (plus Maximum and the required ServerlessCacheName/Engine). Expect 400 / InvalidParameterValue / "Invalid value for DataStorage unit. Must be GB." Replay elasticache-serverless-cache-data-storage-unit#task#1.

Cause 5: Action=CreateUserGroup with Engine=redis and UserIds containing an empty-string member. Expect 400 / InvalidParameterValue / "User id is required." Replay elasticache-user-group-create-empty-user-id-member#task#3.

Cause 6: Action=ModifyUserGroup against an existing user group with an empty UserIdsToRemove list and no UserIdsToAdd. Expect 400 / InvalidParameterCombination / "Please specify the list of user identifiers to be added or removed." Replay elasticache-user-group-modify-empty-remove-list#task#7.
