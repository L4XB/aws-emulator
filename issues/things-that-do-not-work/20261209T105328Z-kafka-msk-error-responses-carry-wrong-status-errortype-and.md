Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-channel-create-value-converter-outside-enum-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-channel-create-value-converter-outside-enum-rejected kafka-create-channel-iceberg-compression-type-enum kafka-create-channel-storage-class-outside-enum kafka-create-cluster-v2-network-type-outside-enum kafka-create-replicator-consumer-group-exclude-length kafka-create-replicator-topics-to-exclude-length kafka-replicator-create-name-length-bounds kafka-replication-info-update-excluded-topic-pattern-length-bounds kafka-update-replication-info-topics-to-replicate-length kafka-replicator-not-found-and-validation-errors kafka-replicator-notfound-errors kafka-replicator-notfound-paths kafka-serverless-cluster-operations-read kafka-cluster-mutations-notfound-2
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|CreateChannel|4xx->4xx|$.message
Issue-Key: kafka|CreateClusterV2|4xx->4xx|$.invalidParameter
Issue-Key: kafka|CreateClusterV2|4xx->4xx|$.message
Issue-Key: kafka|CreateReplicator|4xx->4xx|$.message
Issue-Key: kafka|UpdateReplicationInfo|4xx->4xx|$.message
Issue-Key: kafka|CreateReplicator|4xx->2xx|$.invalidParameter
Issue-Key: kafka|CreateReplicator|4xx->2xx|$.message
Issue-Key: kafka|CreateReplicator|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: kafka|CreateReplicator|4xx->2xx|status
Issue-Key: kafka|UpdateReplicationInfo|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|UpdateReplicationInfo|4xx->4xx|status
Issue-Key: kafka|UpdateReplicationInfo|4xx->4xx|$.invalidParameter
Issue-Key: kafka|DescribeReplicator|4xx->4xx|$.message
Issue-Key: kafka|ListClusterOperations|4xx->4xx|$.message
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$.message
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|status
Issue-Commit: a17d941057fd0ffc1e768650142a983b72fa5e2d

# MSK error responses carry wrong status, errortype and message text (10 causes)

> _Note: this issue was identified against the code base at commit `a17d941057fd0ffc1e768650142a983b72fa5e2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
The MSK (kafka) emulator's error paths diverge from AWS on all three parts of an error response that are requirements: the HTTP status, the x-amzn-errortype code, and the message/invalidParameter body. Ten distinct causes, all on the kafka service. Smithy (com.amazonaws.kafka): BadRequestException httpError 400, NotFoundException httpError 404, ForbiddenException httpError 403 — each with members invalidParameter (jsonName 'invalidParameter', "The parameter that caused the error") and message (jsonName 'message', "The description of the error"). The emulator fills message with its own prose and leaves invalidParameter unset, so none of these responses are usable by a client that keys off AWS text.

Cause 1 of 10 — body member outside a modeled enum on CreateChannel.
AWS: a request whose body carries a value outside a modeled enum (TopicConfiguration valueConverter, IcebergDestinationConfiguration compressionType, S3DestinationConfiguration storageClass) is refused during request deserialization with 400 BadRequestException and the fixed message text 'Invalid request body'. The whole message is fixed text; nothing in it comes from the request, and invalidParameter is not set. Smithy: CreateChannel POST /v1/clusters/{ClusterArn}/channels, error BadRequestException (400).
Emulator: status 400, but $.message is 'One or more of the parameters are not valid.'
Why: a client (or a console/CLI surface) matching AWS's deserialization refusal text sees an unknown message and cannot distinguish a malformed body from a semantic parameter rejection.
Fix: the CreateChannel handler's request-deserialization/enum-validation layer must emit BadRequestException with message 'Invalid request body' instead of the emulator's generic parameter prose.
Traces: kafka-channel-create-value-converter-outside-enum-rejected#task#1 (also task#2), kafka-create-channel-iceberg-compression-type-enum#task#1, kafka-create-channel-storage-class-outside-enum#task#1.

Cause 2 of 10 — CreateClusterV2 networkType outside the create-time allowed set.
AWS: when ConnectivityInfo.networkType is a value that is not permitted at create time, MSK answers 400 BadRequestException with invalidParameter 'networkType' and the fixed message 'Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported.' (entirely fixed text; the variable part is only the invalidParameter member name, which is the offending member's jsonName). Smithy: CreateClusterV2 POST /api/v2/clusters; ConnectivityInfo.NetworkType targets the NetworkType enum; BadRequestException.invalidParameter exists for exactly this.
Emulator: status 400 but $.invalidParameter is absent and $.message is 'One or more of the parameters are not valid.'
Why: a client cannot tell which member it got wrong — invalidParameter is the field AWS uses to name it — and the remediation sentence ('only IPV4 is supported') is lost.
Fix: CreateClusterV2's connectivity validation, plus the BadRequestException serializer so invalidParameter is populated.
Traces: kafka-create-cluster-v2-network-type-outside-enum#task#1, #task#2.

Cause 3 of 10 — CreateReplicator body-constraint violations.
AWS: a CreateReplicator body violating a modeled length constraint (ReplicatorName __stringMin1Max128 pattern ^[0-9A-Za-z][0-9A-Za-z-]{0,}$, topicsToExclude / consumerGroupsToExclude element lengths) is refused with 400 BadRequestException and the fixed message 'Invalid request body'.
Emulator: 400 with $.message 'One or more of the parameters are not valid.'
Why: same as Cause 1 — the constraint-violation class is indistinguishable from other 400s.
Fix: CreateReplicator's input-constraint validation / BadRequestException message construction.
Traces: kafka-create-replicator-consumer-group-exclude-length#task#1, kafka-create-replicator-topics-to-exclude-length#task#1 and #task#2, kafka-replicator-create-name-length-bounds#task#1 and #task#3.

Cause 4 of 10 — UpdateReplicationInfo body-constraint violations.
AWS: the same class of refusal on UpdateReplicationInfo (PUT /replication/v1/replicators/{ReplicatorArn}/replication-info) returns 400 BadRequestException with the fixed message 'Invalid request body'.
Emulator: 400 with $.message 'One or more of the parameters are not valid.'
Why: as above.
Fix: UpdateReplicationInfo's input-constraint validation / error serializer.
Traces: kafka-replication-info-update-excluded-topic-pattern-length-bounds#task#1, kafka-update-replication-info-topics-to-replicate-length#task#1.

Cause 5 of 10 — CreateReplicator accepts an invalid consumer-group regex (no validation at all).
AWS: a consumerGroupsToExclude entry that is not a valid/accepted regex is refused with 400 BadRequestException, invalidParameter 'consumerGroupsToExclude', and message 'The regex "<pattern>" is invalid.' — the fixed text is 'The regex "' ... '" is invalid.' and the quoted pattern is the offending value taken verbatim from the request (in the recording a 256-character pattern).
Emulator: status 200 — the replicator is created, and $.message, $.invalidParameter and the x-amzn-errortype header are all absent.
Why: the emulator silently accepts input AWS rejects, so a client's negative-path test passes against the emulator and fails against AWS, and the emulator's state now holds a replicator that could never exist.
Fix: CreateReplicator's validation of ReplicationInfo consumerGroupReplication/topicReplication pattern lists — the check is missing, not merely mis-worded.
Traces: kafka-create-replicator-consumer-group-exclude-length#task#2.

Cause 6 of 10 — UpdateReplicationInfo answers 404 for a replicator it should resolve, and never reaches currentVersion validation.
AWS: for this request AWS reaches parameter validation and answers 400 BadRequestException with message 'Invalid parameter currentVersion.' — fixed text naming the member that was wrong.
Emulator: status 404 with $.message 'Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.' and x-amzn-errortype 'NotFoundException'.
Why: the client is told the replicator does not exist when the real fault is its currentVersion token; optimistic-concurrency retry logic (re-read version, retry) never triggers.
Fix: UpdateReplicationInfo's ReplicatorArn resolution in state plus its validation ordering (resolve/validate currentVersion before concluding not-found). Hypothesis: the handler's ARN lookup does not match the ARN form the replicator was created under, so every update degrades to not-found.
Traces: kafka-replication-info-update-excluded-topic-pattern-length-bounds#task#2, kafka-update-replication-info-topics-to-replicate-length#task#2.

Cause 7 of 10 — UpdateReplicationInfo returns not-found instead of the empty-regex rejection.
AWS: an empty excluded-topic pattern is refused with 400 BadRequestException, invalidParameter 'topicsToExclude', message 'The regex "" is invalid.' (same template as Cause 5, with the empty pattern from the request).
Emulator: status 404, invalidParameter 'replicatorArn', message 'Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.', x-amzn-errortype 'NotFoundException'.
Why: the pattern-validation contract is unobservable; the client sees a resource error for a body error.
Fix: as Cause 6 (ARN resolution/ordering) plus the missing pattern validation in UpdateReplicationInfo.
Traces: kafka-replication-info-update-excluded-topic-pattern-length-bounds#task#3.

Cause 8 of 10 — DescribeReplicator's not-found message is prefixed with the emulator's own parameter prose.
AWS: DescribeReplicator on a replicator ARN that does not exist answers 404 NotFoundException with the message exactly 'The requested resource doesn\u2019t exist.' (fixed text, no member prefix, note the typographic apostrophe U+2019). Smithy: DescribeReplicator GET /replication/v1/replicators/{ReplicatorArn}, error NotFoundException (404).
Emulator: correct status and errortype, but $.message is 'Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.' — an 'Invalid parameter <member>: ' prefix AWS does not emit.
Why: clients and test suites that compare the not-found message exactly fail; the prefix also misattributes a resource-state error to a request parameter.
Fix: the kafka NotFoundException message builder — carry the member name in invalidParameter, not prepended to message.
Traces: kafka-replicator-not-found-and-validation-errors#task#1, kafka-replicator-notfound-errors#task#1, kafka-replicator-notfound-paths#task#1.

Cause 9 of 10 — ListClusterOperations' serverless refusal is the emulator's own prose.
AWS: a provisioned-only operation invoked against a serverless cluster is refused with 400 and the fixed message 'This operation cannot be performed on serverless clusters.' Smithy: ListClusterOperations GET /v1/clusters/{ClusterArn}/operations, error BadRequestException (400).
Emulator: status 400 but $.message is 'The cluster is a serverless cluster; this operation applies to provisioned clusters only.'
Why: message text is a requirement; a client keyed on AWS's sentence does not recognize the refusal. (Related but distinct from the open issue 20261102T083811Z-kafka-createconfiguration-s-unsupported-kafkaversions-refusal-message-is-the, which covers CreateConfiguration's KafkaVersions message only and does not cover this operation.)
Fix: the cluster-type guard shared by the provisioned-only cluster operations, in its message text.
Traces: kafka-serverless-cluster-operations-read#task#10.

Cause 10 of 10 — UpdateConnectivity on a nonexistent cluster answers 404 NotFoundException instead of a 403 authorization denial.
AWS: recorded behavior — MSK authorizes before resolving the cluster, so a mutation against a cluster ARN that does not exist is refused with HTTP 403 and x-amzn-errortype 'AccessDeniedException', message 'User: <caller principal ARN> is not authorized to perform: kafka:UpdateConnectivity on resource: <cluster ARN> because no resource-based policy allows the kafka:UpdateConnectivity action'. Fixed text: 'User: ', ' is not authorized to perform: ', ' on resource: ', ' because no resource-based policy allows the ', ' action'. Variable parts: the caller principal ARN (from the signing credentials), the cluster ARN (from the request path), and the action name kafka:<OperationName>. Smithy models a 403 error for this operation (ForbiddenException) but not the AccessDeniedException errortype, so the 403/AccessDeniedException pairing is recorded behavior only.
Emulator: status 404, x-amzn-errortype 'NotFoundException', message 'The requested resource doesn\u2019t exist.'
Why: a client exercising the authorization contract (and any IAM-denial test) gets a resource error, and the whole access-denied path is unreachable; existence of a cluster ARN also becomes probe-able where AWS hides it behind authorization.
Fix: the cluster-mutation authorization gate ahead of ARN resolution for UpdateConnectivity (and the AccessDeniedException error serializer/message template). The open issue 20261130T082500Z-kafka-msk-updatechannel-is-still-synchronous-updating-unreachable-createvpcconnection reports the same shape of fault on CreateVpcConnection/BatchAssociateScramSecret but does not cover UpdateConnectivity or carry this step's replay key.
Traces: kafka-cluster-mutations-notfound-2#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (65 fixtures, 300 steps, 271 passed, 29 mismatched, score 90.3%). Per cause, expected (AWS recording) vs actual (emulator):
1. CreateChannel 400/400 — $.message: expected 'Invalid request body', got 'One or more of the parameters are not valid.' (4 steps)
2. CreateClusterV2 400/400 — $.invalidParameter: expected 'networkType', got None; $.message: expected 'Invalid NetworkType value in ConnectivityInfo. When creating a cluster, only IPV4 is supported.', got 'One or more of the parameters are not valid.' (2 steps)
3. CreateReplicator 400/400 — $.message: expected 'Invalid request body', got 'One or more of the parameters are not valid.' (5 steps)
4. UpdateReplicationInfo 400/400 — $.message: expected 'Invalid request body', got 'One or more of the parameters are not valid.' (2 steps)
5. CreateReplicator — status: expected 400, got 200; $.invalidParameter expected 'consumerGroupsToExclude', got None; $.message expected 'The regex "gggg...(256 chars)" is invalid.', got None; x-amzn-errortype expected present, got None
6. UpdateReplicationInfo — status: expected 400, got 404; $.message expected 'Invalid parameter currentVersion.', got 'Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.'; x-amzn-errortype got 'NotFoundException' (2 steps)
7. UpdateReplicationInfo — status: expected 400, got 404; $.invalidParameter expected 'topicsToExclude', got 'replicatorArn'; $.message expected 'The regex "" is invalid.', got 'Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.'
8. DescribeReplicator 404/404 — $.message expected 'The requested resource doesn\u2019t exist.', got 'Invalid parameter replicatorArn: The requested resource doesn\u2019t exist.' (3 steps)
9. ListClusterOperations 400/400 — $.message expected 'This operation cannot be performed on serverless clusters.', got 'The cluster is a serverless cluster; this operation applies to provisioned clusters only.'
10. UpdateConnectivity — status: expected 403, got 404; x-amzn-errortype expected 'AccessDeniedException', got 'NotFoundException'; $.message expected 'User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: kafka:UpdateConnectivity on resource: <clusterArn> because no resource-based policy allows the kafka:UpdateConnectivity action', got 'The requested resource doesn\u2019t exist.'

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Representative: fixture kafka-channel-create-value-converter-outside-enum-rejected, step task#1 — CreateChannel with a TopicConfiguration valueConverter outside the modeled enum; observe 400 with message 'One or more of the parameters are not valid.' instead of 'Invalid request body'.
3. Replay each remaining cause's fixture#step listed in trace_ids (kafka-create-cluster-v2-network-type-outside-enum#task#1, kafka-create-replicator-consumer-group-exclude-length#task#1 and #task#2, kafka-replication-info-update-excluded-topic-pattern-length-bounds#task#1/#task#2/#task#3, kafka-replicator-not-found-and-validation-errors#task#1, kafka-serverless-cluster-operations-read#task#10, kafka-cluster-mutations-notfound-2#task#2) and compare status, x-amzn-errortype and the $.message/$.invalidParameter body members against the recorded response.
4. All ten causes must be closed before submitting; each is a separate assertion in the corpus.
