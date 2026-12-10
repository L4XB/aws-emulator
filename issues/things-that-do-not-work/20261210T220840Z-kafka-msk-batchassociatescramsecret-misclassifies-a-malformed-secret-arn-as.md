Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka.scram-associate-invalid-arn-rejected kafka.channel-update-unicode-fields-round-trip kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka.scram-associate-invalid-arn-rejected|run#5|AssertionError|assert malformed == ("BadRequestException", "The provided secret ARN is invalid."), (
Issue-Key: kafka.channel-update-unicode-fields-round-trip|_wait_cluster_operation_ok#24|Timeout|return
Issue-Key: kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted|_invoke#2|Timeout|return out
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 5a249cd596ae97f530480c31c6b347b395a0ea18

# MSK: BatchAssociateScramSecret misclassifies a malformed secret ARN as NotFoundException, and the channel-update and transactional-isolation contracts reach no verdict inside the per-check budget (3 causes)

> _Note: this issue was identified against the code base at commit `5a249cd596ae97f530480c31c6b347b395a0ea18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchAssociateScramSecret

## Description
Three distinct net-new root causes in the kafka (MSK) emulator, all grounded in failing behavioral checks. Numbered below; each must be closed before this issue is submitted.

Cause 1 of 3: BatchAssociateScramSecret does not validate the shape of SecretArnList entries, so a non-Secrets-Manager ARN is classified as a missing resource.
AWS: Smithy (services/service-com-amazonaws-kafka-kafka) BatchAssociateScramSecret POST /v1/clusters/{ClusterArn}/scram-secrets, input SecretArnList (required, jsonName secretArnList); modeled errors include BadRequestException (httpError 400) and NotFoundException (httpError 404). Recorded behavior: when any element of SecretArnList is not a Secrets Manager secret ARN, real MSK refuses the request with HTTP 400, error code BadRequestException and message exactly "The provided secret ARN is invalid." — that message is fixed text with no variable part. The secret-ARN shape is checked BEFORE the cluster is resolved, so the malformed-ARN refusal wins even when ClusterArn names a cluster that does not exist. Only when every secret ARN is well formed and the cluster is absent does MSK answer HTTP 404 NotFoundException with the message "The requested resource doesn\u2019t exist." (fixed text, U+2019 apostrophe).
Emulator: for SecretArnList=["not-a-secrets-manager-arn"] against a well-formed but nonexistent cluster ARN the emulator answers ('NotFoundException', 'The requested resource doesn\u2019t exist.') — it resolves the cluster first and never inspects the secret ARNs, so the malformed-input class is never produced at all.
Why: a client that distinguishes a bad request from a missing resource takes the wrong branch — a 404 tells it to create/choose another cluster and retry, when the real fault is an unfixable 400 in its own argument. SDK retry/error-mapping layers and IaC providers that treat NotFoundException as "converge by creating" will loop instead of surfacing the invalid ARN.
Fix: the BatchAssociateScramSecret handler's input validation in the kafka service crate — validate every SecretArnList element as a Secrets Manager ARN and raise BadRequestException("The provided secret ARN is invalid.") before the cluster lookup; leave the cluster-missing path answering NotFoundException.
Traces: kafka.scram-associate-invalid-arn-rejected.

Cause 2 of 3: the channel representation round trip reaches no verdict — express-cluster/channel bring-up and the UpdateChannel cluster operation never settle inside a client-sized budget.
AWS: Smithy CreateChannel/DescribeChannel/UpdateChannel: DescribeChannel returns required Status (ChannelStatus enum) and the stored ChannelName, S3DestinationConfiguration.Storage.OutputPrefix and Tags; UpdateChannel (PUT /v1/clusters/{ClusterArn}/channels/{ChannelArn}) returns ClusterOperationArn and the channel returns to ACTIVE with the updated S3DestinationConfiguration.DataFreshnessInSeconds. Recorded behavior: on real MSK the whole sequence — express cluster ACTIVE, topic ACTIVE, channel CREATING->ACTIVE, UpdateChannel's cluster operation reaching a terminal successful state, channel ACTIVE again — completes well inside the check's budget, and the unicode ChannelName, OutputPrefix and tag value read back byte-identical before and after the unrelated update.
Emulator: the check is killed by its 60.0s budget ("Check timed out after 60.0s") before any assertion runs, so no DescribeChannel comparison is ever made. One of the polled lifecycles (express cluster ACTIVE, channel ACTIVE, or the UpdateChannel cluster operation reaching a terminal state) never advances out of its transient state, and the poll loop spins until the budget is gone.
Why: every client that waits for a channel to become usable — a waiter, a CDK/CloudFormation deployment, an operator script — hangs indefinitely instead of proceeding; the unicode representation contract (name, S3 prefix and tag preserved across an unrelated update) is untestable and unproven against the emulator.
Fix: the channel lifecycle in the kafka service's state/transition machinery and the UpdateChannel handler — advance channel status to ACTIVE and drive the emitted cluster operation to a terminal successful state so the documented statuses are observable promptly. Related open issue 20261114T065925Z-kafka-msk-asynchronous-lifecycles-never-settle-channel-configuration-delete.md describes non-settling channel lifecycles but does not carry this check's replay key; it is listed here rather than relied on.
Traces: kafka.channel-update-unicode-fields-round-trip.

Cause 3 of 3: the native transactional isolation contract reaches no verdict — the in-VPC SASL/IAM transactional run never completes inside the per-check budget.
AWS: recorded behavior only (Kafka wire protocol, not the MSK Smithy control-plane model). On real MSK Serverless the only listener is SASL/IAM over TLS on 9098; records written inside a transaction that is ABORTED are never returned to a consumer configured with isolation.level=read_committed, while a read_uncommitted consumer does see them, and the in-VPC producer/consumer run finishes inside the check's budget.
Emulator: the check is killed by its 60.0s budget ("Check timed out after 60.0s"); the in-VPC transactional produce/abort/consume run never gets far enough for any isolation assertion to execute, so read_committed vs read_uncommitted visibility is never exercised.
Why: a client relying on exactly-once/transactional semantics cannot validate them at all; worse, an application whose correctness depends on aborted records staying invisible to read_committed consumers gets no signal that the emulator does not honour it, and any wait on the brokers hangs.
Fix: the MSK data-plane brokers in the kafka service crate — the cluster bring-up/broker reachability path plus transaction-coordinator support (InitProducerId/AddPartitionsToTxn/EndTxn and the abort marker) so an in-VPC client can complete a transactional round trip promptly. Related open issue 20261208T202057Z-kafka-msk-native-data-plane-the-transactional-abort-isolation--r2.md covers the same contract but does not carry this check's replay key.
Traces: kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted.

## Evidence
Cause 1 — kafka.scram-associate-invalid-arn-rejected:
  expected: ('BadRequestException', 'The provided secret ARN is invalid.')  [HTTP 400]
  actual:   ('NotFoundException', 'The requested resource doesn\u2019t exist.')  [HTTP 404]
  AssertionError: malformed secret ARN must be BadRequestException, got ('NotFoundException', 'The requested resource doesn\u2019t exist.')
  Request: BatchAssociateScramSecret(ClusterArn=<well-formed, nonexistent cluster ARN in this account/region>, SecretArnList=["not-a-secrets-manager-arn"]). The positive control (ListKafkaVersions) succeeded, so the client and credentials are healthy.
  Fixed text of the required message: "The provided secret ARN is invalid." (no interpolated values).

Cause 2 — kafka.channel-update-unicode-fields-round-trip:
  expected: CreateChannel -> channel ACTIVE; DescribeChannel echoes ChannelName, S3DestinationConfiguration.Storage.OutputPrefix and the unicode tag value; UpdateChannel(S3DestinationUpdate={DataFreshnessInSeconds:600}) returns a ClusterOperationArn that reaches a terminal successful state; channel ACTIVE again; DescribeChannel still echoes name/prefix/tag and now reports DataFreshnessInSeconds 600.
  actual:   "Check timed out after 60.0s" — no assertion executed; a polled lifecycle (cluster ACTIVE / channel ACTIVE / UpdateChannel cluster operation) never leaves its transient state.

Cause 3 — kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted:
  expected: aborted-transaction records invisible to a read_committed consumer and visible to a read_uncommitted consumer, over SASL/IAM on port 9098 from inside the VPC, within the check budget.
  actual:   "Check timed out after 60.0s" — the in-VPC transactional run never reaches the isolation assertions.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the built emulator.
2. Cause 1: call BatchAssociateScramSecret with a well-formed-but-nonexistent cluster ARN and SecretArnList=["not-a-secrets-manager-arn"]; observe HTTP 404 NotFoundException "The requested resource doesn\u2019t exist." where real MSK answers HTTP 400 BadRequestException "The provided secret ARN is invalid." Then repeat with a well-formed arn:aws:secretsmanager:<region>:<account>:secret:AmazonMSK_<name>-<suffix> and confirm the 404 NotFoundException is still correct for that case.
3. Cause 2: replay kafka.channel-update-unicode-fields-round-trip — create an express cluster, a topic, then a channel with a unicode ChannelName/tag and an S3 Storage.OutputPrefix, poll DescribeChannel for ACTIVE, call UpdateChannel with S3DestinationUpdate={"DataFreshnessInSeconds":600} and poll the returned ClusterOperationArn; observe the poll never terminates and the check is killed at 60.0s.
4. Cause 3: replay kafka.msk-transactional-abort-invisible-to-read-committed-visible-to-read-uncommitted — from an in-VPC client, produce inside a transaction over SASL/IAM:9098, abort it, then consume with isolation.level=read_committed and read_uncommitted; observe the run never completes and the check is killed at 60.0s.
