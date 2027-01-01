Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle
Issue-Key: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle|_poll#7|Timeout|return last
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.mq#mq
Issue-Commit: edcf8e6c84c95973629e17fa23e50107e6d39f0b

# lambda__mq: the RabbitMQ event-source-mapping lifecycle reaches no verdict — the AWS::AmazonMQ::Broker consumer estate never stands up inside the check's budget

> _Note: this issue was identified against the code base at commit `edcf8e6c84c95973629e17fa23e50107e6d39f0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
Cause 1 of 1: the end-to-end RabbitMQ event-source-mapping lifecycle never gets past its deploy phase, so none of the contract it records can be observed: a mapping polling an undeclared queue must stay Enabled while reporting its connect failure, the broker must hold no consumer and the function must never be invoked, and declaring the queue must make the same mapping deliver a published message into the handler's log. The check is killed with its whole budget spent and reaches no verdict at all; lambda__mq is 1/2 in this run.

AWS: recorded behavior only (the lambda Smithy model types the AmazonMQ event source and the mapping's State/LastProcessingResult, but the RabbitMQ polling semantics are documented prose — https://docs.aws.amazon.com/lambda/latest/dg/with-mq.html). The recording shows: a CloudFormation stack whose BrokerSecret (AWS::SecretsManager::Secret), RabbitMqBroker (AWS::AmazonMQ::Broker), ConsumerRole (AWS::IAM::Role), RabbitMqConsumer (AWS::Lambda::Function) and RabbitMQEventSource (AWS::Lambda::EventSourceMapping) all reach CREATE_COMPLETE, the mapping's physical id being the UUID the stack outputs; the broker reaches RUNNING; the mapping transitions Creating -> Enabled and reports LastProcessingResult "PROBLEM: Failed to connect with event source." while the queue is absent, and that record stays unchanged; once the queue is declared over the broker's management endpoint and a message is published, the consumer function logs the message body.

Emulator: the check never reaches any of those assertions — "Error: Check timed out after 60.0s" — so the stack's resources, the broker state, the mapping's State/LastProcessingResult, the absence of a consumer on the broker and the post-declaration delivery are all unobserved.

Why: a client that wires a RabbitMQ broker to a Lambda function through an event source mapping has no way to tell a mapping that cannot connect from one that works — neither the diagnostic LastProcessingResult nor the eventual delivery is produced — so an Amazon MQ driven workload cannot be built or debugged against the emulator.

Fix: the lambda AmazonMQ event-source-mapping poller and the state it publishes (State, LastProcessingResult), plus whatever in the AWS::AmazonMQ::Broker / AWS::Lambda::EventSourceMapping stand-up path keeps the estate from becoming readable within a client-sized budget.

Related open issues: 20261216T150251Z-cloudformation-mq-a-valid-aws-amazonmq-broker-stack.md and 20261227T060906Z-mq-a-running-broker-s-published-ssl-openwire.md describe Amazon MQ broker-stack and broker-endpoint defects, but neither carries this check's replay key and neither covers the lambda-side mapping behaviour, so this is filed separately.

Traces: failing check lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle (verdict: mismatch).

## Evidence
Expected (AWS, recorded): the stack's resources read back as {BrokerSecret: AWS::SecretsManager::Secret CREATE_COMPLETE, RabbitMqBroker: AWS::AmazonMQ::Broker CREATE_COMPLETE, ConsumerRole: AWS::IAM::Role CREATE_COMPLETE, RabbitMqConsumer: AWS::Lambda::Function CREATE_COMPLETE, RabbitMQEventSource: AWS::Lambda::EventSourceMapping CREATE_COMPLETE}, the mapping's physical id equals the stack's EventSourceMappingId output, the broker reaches RUNNING, GetEventSourceMapping reports State Enabled with LastProcessingResult "PROBLEM: Failed to connect with event source." while the queue is undeclared, no invocation occurs, and after the queue is declared and a message published the consumer's log carries the decoded body.

Actual (emulator): "Error: Check timed out after 60.0s" with no assertion reached — the deploy phase never completes, so no broker state, mapping state, LastProcessingResult or delivery is ever read back. Service pass rate: lambda__mq 1/2 (50%).

## Steps to Reproduce
1. Deploy the rabbitmq-consumer-absent-queue stack (SecretsManager secret, AWS::AmazonMQ::Broker RabbitMQ broker, IAM role, Lambda consumer function, AWS::Lambda::EventSourceMapping on the broker naming a queue that is never declared).
2. Wait for the stack and the broker to become readable and call GetEventSourceMapping; observe State/LastProcessingResult are never the Enabled + "PROBLEM: Failed to connect with event source." pair.
3. Declare the queue over the broker's management endpoint (PUT /api/queues/<vhost>/<queue>) and publish a message (POST /api/exchanges/<vhost>/amq.default/publish); observe the consumer function logs nothing.
4. Replay check lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle.
