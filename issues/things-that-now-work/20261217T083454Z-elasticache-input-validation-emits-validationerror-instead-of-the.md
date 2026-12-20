Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-create-replication-group-network-type-enum-edge
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-create-replication-group-network-type-enum-edge elasticache-create-replication-group-transit-encryption-mode-outside-enum-rejected elasticache-create-serverless-cache-integration-type-outside-enum-rejected elasticache-modify-replication-group-transit-encryption-mode-outside-enum-rejected elasticache-modify-user-group-engine-pattern-edge elasticache-prepare-migration-source-tls-mode-outside-enum-rejected elasticache-modify-replication-group-digit-led-user-group-id-looked-up elasticache-test-failover-letter-in-node-group-id-looked-up elasticache-modify-user-append-access-string-whitespace-only elasticache-modify-user-id-and-access-string-pattern-edge
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|CreateReplicationGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|CreateReplicationGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|CreateServerlessCache|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|CreateServerlessCache|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|ModifyReplicationGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|ModifyReplicationGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|ModifyUserGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|ModifyUserGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|PrepareMigration|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|PrepareMigration|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|ModifyReplicationGroup|4xx->4xx|status
Issue-Key: elasticache|PrepareMigration|4xx->4xx|status
Issue-Key: elasticache|TestFailover|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|TestFailover|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: elasticache|TestFailover|4xx->4xx|status
Issue-Key: elasticache|ModifyUser|2xx->4xx|$.ModifyUserResponse
Issue-Key: elasticache|ModifyUser|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# elasticache: input validation emits ValidationError instead of the modeled ElastiCache errors

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReplicationGroup

## Description
This bundle carries 9 causes that share ONE root fault: a generic Smithy-constraint pre-validation layer runs in front of every ElastiCache operation handler and, when a member violates an `@enum` or `@pattern` constraint, serializes a query-protocol error with Code `ValidationError` and the AWS-SDK-generic message template "N validation error(s) detected: Value '<value>' at '<lowerCamelMemberPath>' failed to satisfy constraint: Member must satisfy <constraint>". `ValidationError` is not a member of the ElastiCache error set at all (Smithy: the service's com.amazonaws.elasticache model declares no `ValidationError` shape; every operation's `errors` list is composed of InvalidParameterValueException/InvalidParameterCombinationException and the per-resource NotFound faults). Worse, because this layer runs BEFORE the handler, it also pre-empts resource lookups that AWS performs first, turning modeled 404 faults into 400s.

Cause 1 of 9: CreateReplicationGroup with NetworkType outside the enum.
  AWS: rejects with HTTP 400, Code `InvalidParameterValue` (Smithy: CreateReplicationGroup errors include InvalidParameterValueException -> awsQueryError code `InvalidParameterValue`, httpResponseCode 400; member NetworkType targets enum NetworkType with values [ipv4, ipv6, dual_stack]). Message template, fixed text exactly: `Invalid parameter value for NetworkType:<value>.` — `<value>` is the rejected NetworkType taken verbatim from the request.
  Emulator: HTTP 400 with Code `ValidationError` and message "1 validation error detected: Value '<value>' at 'networkType' failed to satisfy constraint: Member must satisfy enum value set: [ipv4, ipv6, dual_stack]".
  Why: a client that branches on `InvalidParameterValue` (or on the SDK's modeled InvalidParameterValueException) sees an unmodelled error code and falls through to its generic/retry path instead of reporting a bad parameter.
  Fix: CreateReplicationGroup's validation — the enum check must raise the service's InvalidParameterValueException rather than the shared constraint reporter.
  Traces: elasticache-create-replication-group-network-type-enum-edge#task#1 (also #task#2, and elasticache-create-replication-group-transit-encryption-mode-outside-enum-rejected#task#1/#task#2).

Cause 2 of 9: CreateServerlessCache with Integrations[].IntegrationType outside the enum.
  AWS: HTTP 400, Code `InvalidParameterValue` (Smithy: CreateServerlessCache errors include InvalidParameterValueException -> `InvalidParameterValue`/400; IntegrationType enum values [dynamodb]). Message template, fixed text exactly: `Integration type <value> not supported.` — `<value>` is the requested integration type from the request.
  Emulator: Code `ValidationError`, message "1 validation error detected: Value '<value>' at 'integrations.1.member.integrationType' failed to satisfy constraint: Member must satisfy enum value set: [dynamodb]".
  Why: same as cause 1; additionally the emulator leaks an SDK-internal member path (`integrations.1.member.integrationType`) that no ElastiCache message contains.
  Fix: CreateServerlessCache's validation.
  Traces: elasticache-create-serverless-cache-integration-type-outside-enum-rejected#task#1 (also #task#2).

Cause 3 of 9: ModifyReplicationGroup with TransitEncryptionMode outside the enum.
  AWS: HTTP 400, Code `InvalidParameterValue` (Smithy: ModifyReplicationGroup errors include InvalidParameterValueException -> `InvalidParameterValue`/400; TransitEncryptionMode enum values [preferred, required]). Message template, fixed text exactly: `Invalid parameter value for TransitEncryptionMode:<value>.` — `<value>` from the request.
  Emulator: Code `ValidationError`, message "1 validation error detected: Value '<value>' at 'transitEncryptionMode' failed to satisfy constraint: Member must satisfy enum value set: [preferred, required]".
  Why: same as cause 1.
  Fix: ModifyReplicationGroup's validation.
  Traces: elasticache-modify-replication-group-transit-encryption-mode-outside-enum-rejected#task#1.

Cause 4 of 9: ModifyUserGroup with an Engine value that violates the member pattern.
  AWS: does not report the pattern at all; it rejects on the ACL/engine rule with HTTP 400, Code `InvalidParameterValue` (Smithy: ModifyUserGroup errors include InvalidParameterValueException -> `InvalidParameterValue`/400; member Engine targets EngineType with pattern ^[a-zA-Z]*$). Message, entirely fixed text: `Access control options are available for Redis version 6.0 onwards.` (no variable parts).
  Emulator: Code `ValidationError`, message "1 validation error detected: Value '<value>' at 'engine' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z]*$".
  Why: the client is told the field is syntactically malformed instead of being told access control requires Redis >= 6.0, and on an unmodelled code.
  Fix: ModifyUserGroup's validation.
  Traces: elasticache-modify-user-group-engine-pattern-edge#task#4 (also #task#5).

Cause 5 of 9: PrepareMigration with SourceTlsConfiguration.SourceTlsMode outside the enum.
  AWS: HTTP 400, Code `InvalidParameterValue` (Smithy: PrepareMigration errors include InvalidParameterValueException -> `InvalidParameterValue`/400). Message template, fixed text exactly: `Unknown TLS mode: <value>` — `<value>` is the rejected mode from the request.
  Emulator: Code `ValidationError`, message "1 validation error detected: Value '<value>' at 'sourceTlsConfiguration.sourceTlsMode' failed to satisfy constraint: Member must satisfy enum value set: [none, verify-ca]".
  Why: same as cause 1.
  Fix: PrepareMigration's validation.
  Traces: elasticache-prepare-migration-source-tls-mode-outside-enum-rejected#task#1.

Cause 6 of 9: ModifyReplicationGroup with a digit-led id in UserGroupIdsToAdd — pre-validation pre-empts the user-group lookup, so the modeled 404 becomes a 400.
  AWS: looks the user group up and answers HTTP 404, Code `UserGroupNotFound` (Smithy: ModifyReplicationGroup errors include UserGroupNotFoundFault -> awsQueryError code `UserGroupNotFound`, httpResponseCode 404). AWS does NOT enforce UserGroupIdList's member pattern ^[a-zA-Z][a-zA-Z0-9\-]*$ on the wire for this input. Message template, fixed text exactly: `User group <userGroupId> not found.` — `<userGroupId>` is the requested id from the request.
  Emulator: HTTP 400, Code `ValidationError`, message "1 validation error detected: Value '<id>' at 'userGroupIdsToAdd.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z][a-zA-Z0-9\\-]*$".
  Why: both the status class (400 vs 404) and the code are wrong, so a client cannot distinguish "no such user group" from "malformed request" and its not-found handling never fires.
  Fix: ModifyReplicationGroup's handler — resolve UserGroupIdsToAdd against state and raise UserGroupNotFoundFault; drop the pattern pre-check.
  Traces: elasticache-modify-replication-group-digit-led-user-group-id-looked-up#task#6 (also elasticache-modify-replication-group-transit-encryption-mode-outside-enum-rejected#task#2).

Cause 7 of 9: PrepareMigration with an upper-case SourceTlsMode ('NONE') — pre-validation rejects the casing instead of resolving the serverless cache.
  AWS: accepts the enum value case-insensitively here and proceeds to resolve ServerlessCacheName, answering HTTP 404 Code `ServerlessCacheNotFoundFault` (Smithy: PrepareMigration errors include ServerlessCacheNotFoundFault -> `ServerlessCacheNotFoundFault`/404). Message template, fixed text exactly: `Serverless cache with name <serverlessCacheName> not found.` — `<serverlessCacheName>` from the request.
  Emulator: HTTP 400, Code `ValidationError`, message "1 validation error detected: Value 'NONE' at 'sourceTlsConfiguration.sourceTlsMode' failed to satisfy constraint: Member must satisfy enum value set: [none, verify-ca]".
  Why: the client is told its TLS mode is invalid when the real fault is a missing cache, and gets 400 where AWS gives 404.
  Fix: PrepareMigration's validation/handler ordering — accept the enum value, then do the serverless-cache lookup.
  Traces: elasticache-prepare-migration-source-tls-mode-outside-enum-rejected#task#2.

Cause 8 of 9: TestFailover with a non-numeric NodeGroupId — pre-validation pre-empts the node-group lookup.
  AWS: resolves the node group and answers HTTP 404, Code `NodeGroupNotFoundFault` (Smithy: TestFailover errors include NodeGroupNotFoundFault -> `NodeGroupNotFoundFault`/404; NodeGroupId targets AllowedNodeGroupId, length 1-4, pattern ^\d+$, which AWS does not surface as a wire error here). Message template, fixed text exactly: `Node group <nodeGroupId> was not found for replication group <replicationGroupId>` — both values come from the request.
  Emulator: HTTP 400, Code `ValidationError`, message "1 validation error detected: Value '<id>' at 'nodeGroupId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\d+$".
  Why: 400/ValidationError instead of 404/NodeGroupNotFoundFault; not-found handling never fires.
  Fix: TestFailover's handler — look the node group up in replication-group state and raise NodeGroupNotFoundFault.
  Traces: elasticache-test-failover-letter-in-node-group-id-looked-up#task#6.

Cause 9 of 9: ModifyUser with a whitespace-only AppendAccessString is rejected outright instead of succeeding.
  AWS: accepts the call and returns HTTP 200 with the full User shape (UserId, UserName, Status, Engine, MinimumEngineVersion, AccessString, UserGroupIds, Authentication, ARN); appending whitespace leaves the effective AccessString as it already was. (Smithy: ModifyUser.AppendAccessString targets AccessString with pattern `\S`, an unanchored "contains a non-whitespace character" check that AWS does not turn into a wire rejection for this input; recorded behavior confirms 200.)
  Emulator: HTTP 400 with no `ModifyUserResponse` element in the body at all.
  Why: a perfectly valid ModifyUser is refused, so any client that appends an access-string fragment (including a no-op append) fails hard where AWS succeeds.
  Fix: ModifyUser's validation — stop rejecting on the AccessString/AppendAccessString pattern pre-check and let the handler apply the append.
  Traces: elasticache-modify-user-append-access-string-whitespace-only#task#3 (also elasticache-modify-user-id-and-access-string-pattern-edge#task#7).

## Evidence
All 9 causes are mismatch clusters from trace set simparity-wire-aws-v1 (replay score 89.5%, 61/580 steps mismatched).

Cause 1 — elasticache-create-replication-group-network-type-enum-edge#task#1, status 400->400: $.ErrorResponse.Error.Code expected 'InvalidParameterValue', got 'ValidationError'; $.ErrorResponse.Error.Message expected 'Invalid parameter value for NetworkType:ipv5.', got "1 validation error detected: Value 'ipv5' at 'networkType' failed to satisfy constraint: Member must satisfy enum value set: [ipv4, ipv6, dual_stack]". Cluster covers 4 steps.
Cause 2 — elasticache-create-serverless-cache-integration-type-outside-enum-rejected#task#1, 400->400: Code expected 'InvalidParameterValue', got 'ValidationError'; Message expected 'Integration type dynamo not supported.', got "1 validation error detected: Value 'dynamo' at 'integrations.1.member.integrationType' failed to satisfy constraint: Member must satisfy enum value set: [dynamodb]".
Cause 3 — elasticache-modify-replication-group-transit-encryption-mode-outside-enum-rejected#task#1, 400->400: Code expected 'InvalidParameterValue', got 'ValidationError'; Message expected 'Invalid parameter value for TransitEncryptionMode:optional.', got "1 validation error detected: Value 'optional' at 'transitEncryptionMode' failed to satisfy constraint: Member must satisfy enum value set: [preferred, required]".
Cause 4 — elasticache-modify-user-group-engine-pattern-edge#task#4, 400->400: Code expected 'InvalidParameterValue', got 'ValidationError'; Message expected 'Access control options are available for Redis version 6.0 onwards.', got "1 validation error detected: Value 'redis7' at 'engine' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z]*$".
Cause 5 — elasticache-prepare-migration-source-tls-mode-outside-enum-rejected#task#1, 400->400: Code expected 'InvalidParameterValue', got 'ValidationError'; Message expected 'Unknown TLS mode: verify-full', got "1 validation error detected: Value 'verify-full' at 'sourceTlsConfiguration.sourceTlsMode' failed to satisfy constraint: Member must satisfy enum value set: [none, verify-ca]".
Cause 6 — elasticache-modify-replication-group-digit-led-user-group-id-looked-up#task#6: status expected 404, got 400; Code expected 'UserGroupNotFound', got 'ValidationError'; Message expected 'User group 2sim2real-probe-ecmu-26ea99cf not found.', got "1 validation error detected: Value '2sim2real-probe-ecmu-26ea99cf' at 'userGroupIdsToAdd.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z][a-zA-Z0-9\\-]*$".
Cause 7 — elasticache-prepare-migration-source-tls-mode-outside-enum-rejected#task#2: status expected 404, got 400; Code expected 'ServerlessCacheNotFoundFault', got 'ValidationError'; Message expected 'Serverless cache with name sim2real-probe-ectls-b-ceec5aa1 not found.', got "1 validation error detected: Value 'NONE' at 'sourceTlsConfiguration.sourceTlsMode' failed to satisfy constraint: Member must satisfy enum value set: [none, verify-ca]".
Cause 8 — elasticache-test-failover-letter-in-node-group-id-looked-up#task#6: status expected 404, got 400; Code expected 'NodeGroupNotFoundFault', got 'ValidationError'; Message expected 'Node group 00a1 was not found for replication group sim2real-probe-ectr-859a1cd3', got "1 validation error detected: Value '00a1' at 'nodeGroupId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\d+$".
Cause 9 — elasticache-modify-user-append-access-string-whitespace-only#task#3: status expected 200, got 400; $.ModifyUserResponse missing (expected the full ModifyUserResult/User document, got None).

(The recorded ids/values above — 'ipv5', 'sim2real-probe-ectr-859a1cd3', '2sim2real-probe-ecmu-26ea99cf' etc. — are this run's fillers for the message templates, not requirements.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: fixture elasticache-create-replication-group-network-type-enum-edge, step task#1 — CreateReplicationGroup with NetworkType set to a value outside [ipv4, ipv6, dual_stack]; observe Error.Code 'ValidationError' instead of 'InvalidParameterValue'.
3. Cause 2: elasticache-create-serverless-cache-integration-type-outside-enum-rejected#task#1 — CreateServerlessCache with Integrations.member.1.IntegrationType outside [dynamodb].
4. Cause 3: elasticache-modify-replication-group-transit-encryption-mode-outside-enum-rejected#task#1 — ModifyReplicationGroup with TransitEncryptionMode outside [preferred, required].
5. Cause 4: elasticache-modify-user-group-engine-pattern-edge#task#4 — ModifyUserGroup with Engine containing a digit.
6. Cause 5: elasticache-prepare-migration-source-tls-mode-outside-enum-rejected#task#1 — PrepareMigration with SourceTlsConfiguration.SourceTlsMode outside [none, verify-ca].
7. Cause 6: elasticache-modify-replication-group-digit-led-user-group-id-looked-up#task#6 — ModifyReplicationGroup with a digit-led id in UserGroupIdsToAdd; expect 404 UserGroupNotFound.
8. Cause 7: elasticache-prepare-migration-source-tls-mode-outside-enum-rejected#task#2 — PrepareMigration with SourceTlsMode 'NONE' against a non-existent serverless cache; expect 404 ServerlessCacheNotFoundFault.
9. Cause 8: elasticache-test-failover-letter-in-node-group-id-looked-up#task#6 — TestFailover with a NodeGroupId containing a letter; expect 404 NodeGroupNotFoundFault.
10. Cause 9: elasticache-modify-user-append-access-string-whitespace-only#task#3 — ModifyUser with a whitespace-only AppendAccessString; expect 200 and a full User document.
