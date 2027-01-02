Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle
Issue-Key: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle|_poll#7|Timeout|return last
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.mq#mq
Issue-Commit: 79704f0fcfcf96989bcceb3b7f308c58db1f953a

# lambda__mq: the RabbitMQ absent-queue event-source-mapping lifecycle reaches no verdict — the deploy phase never converges and the check is killed at the 60 s harness cap

> _Note: this issue was identified against the code base at commit `79704f0fcfcf96989bcceb3b7f308c58db1f953a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEventSourceMapping

## Description
Cause 1 of 1: a RabbitMQ (AWS::AmazonMQ::Broker) + Lambda consumer + AWS::Lambda::EventSourceMapping estate whose mapping polls a queue that was never declared on the broker never reaches the state the scenario is graded on, so the four-phase lifecycle (deploy / solve / cleanup / destroy) produces no verdict at all. Failing check: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle.

AWS: the scenario is AWS's documented Amazon MQ event-source behaviour (https://docs.aws.amazon.com/lambda/latest/dg/with-mq.html), and the recording pins the facts the deploy phase asserts.
  * CreateStack over the template settles CREATE_COMPLETE with exactly five resources — BrokerSecret (AWS::SecretsManager::Secret), RabbitMqBroker (AWS::AmazonMQ::Broker), ConsumerRole (AWS::IAM::Role), RabbitMqConsumer (AWS::Lambda::Function), RabbitMQEventSource (AWS::Lambda::EventSourceMapping) — and the mapping's PhysicalResourceId is the UUID the stack outputs as EventSourceMappingId.
  * The mapping whose single Queues entry names an undeclared queue still becomes, and stays, State "Enabled" (Smithy: EventSourceMappingConfiguration.State, String, documented values Creating|Enabling|Enabled|Disabling|Disabled|Updating|Deleting; Queues is the "(Amazon MQ) name of the Amazon MQ broker destination queue to consume", @length 1..1), and GetEventSourceMapping reports LastProcessingResult (Smithy: "The result of the event source mapping's last processing attempt") with the fixed text `PROBLEM: Failed to connect with event source.` — recorded behavior: the transition Creating -> Enabled with that result landed about 75 s after creation and the record then stayed unchanged for the 600 s observed. The message is entirely fixed text for this error class; it carries no value from the request or from state.
  * DescribeBroker for a broker created with EngineType RABBITMQ reports EngineType back as the response spelling "RabbitMQ", BrokerState "RUNNING", and a BrokerInstances[0].ConsoleURL that serves the RabbitMQ management API the rest of the scenario drives (GET /api/queues/<vhost> -> 200 with the vhost's queue list not containing the undeclared queue, GET /api/queues/<vhost>/<queue> -> 404, GET /api/connections -> [] because a mapping that cannot bind its queue holds no connection, PUT /api/queues/<vhost>/<queue> -> 201, POST /api/exchanges/<vhost>/amq.default/publish -> {"routed": true}).
  * Because the function is never invoked while the queue is absent, /aws/lambda/<FunctionName> does not exist; once the queue is declared and a message is published, the same still-Enabled mapping delivers it and the handler logs `Queue: <queue>::<vhost> Message: <payload>` (rmqMessagesByQueue is keyed '<queue>::<vhost>').

Emulator: the check is killed by the harness at 60 s — "Check timed out after 60.0s" — with no phase reaching a verdict and no journal entry emitted. Nothing in the deploy phase converged: not one of the graded facts above was ever observed, so the solve, cleanup and destroy phases were never entered. The blocking poll is in the deploy phase, which waits first for the stack to reach a terminal status and then for GetEventSourceMapping to report a LastProcessingResult beginning with "PROBLEM" — i.e. either the AWS::AmazonMQ::Broker / AWS::Lambda::EventSourceMapping stack never settles terminal, or the emulator's RabbitMQ event source mapping never records a processing result for a queue it cannot bind, leaving LastProcessingResult absent or stuck at a non-PROBLEM value forever. Note the related already-open issues this does NOT duplicate and is not covered by: 20261216T150251Z-cloudformation-mq-a-valid-aws-amazonmq-broker-stack.md (a valid AmazonMQ::Broker stack rolls back), 20261125T201324Z-mq-describebroker-serves-brokerinstance-endpoints-that-do-not.md (the ConsoleURL this scenario drives does not identify the broker), and the analogous poller-silence issues 20261230T063330Z-kafka-lambda-a-disabled-re-enabled-msk-event-56bcdc.md and 20270101T095817Z-lambda-s3-sqs-the-sqs-event-source-mapping.md.

Why: a client that models an Amazon MQ consumer against this emulator cannot observe the single diagnostic AWS gives it for a misconfigured RabbitMQ source. On AWS the mapping stays Enabled and tells the operator, via LastProcessingResult, that it cannot connect; here there is no such signal, so runbooks and CI that poll GetEventSourceMapping for "PROBLEM: Failed to connect with event source." hang indefinitely rather than diagnosing the undeclared queue, and the positive control (declare the queue, publish, see the invocation) is equally unobservable — so "never invoked" cannot be distinguished from "could never be invoked".

Fix: the Lambda event-source-mapping poller/state machine for the Amazon MQ (RABBITMQ) source type — the component that advances a mapping out of Creating and writes State / LastProcessingResult / LastModified — together with the AmazonMQ broker state and its management-API surface the mapping binds against, and the CloudFormation resource handlers for AWS::AmazonMQ::Broker and AWS::Lambda::EventSourceMapping that must settle the stack CREATE_COMPLETE before any of it is observable.

Traces: lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle (mismatch; "Check timed out after 60.0s").

## Evidence
Suite report, ### lambda__mq:
  [mismatch] lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle
  Error: Check timed out after 60.0s

Expected (AWS / recorded):
  - CreateStack -> CREATE_COMPLETE; ListStackResources == {BrokerSecret: (AWS::SecretsManager::Secret, CREATE_COMPLETE), RabbitMqBroker: (AWS::AmazonMQ::Broker, CREATE_COMPLETE), ConsumerRole: (AWS::IAM::Role, CREATE_COMPLETE), RabbitMqConsumer: (AWS::Lambda::Function, CREATE_COMPLETE), RabbitMQEventSource: (AWS::Lambda::EventSourceMapping, CREATE_COMPLETE)}; RabbitMQEventSource's PhysicalResourceId == Outputs.EventSourceMappingId.
  - GetEventSourceMapping(UUID=<that id>) -> State == "Enabled" and LastProcessingResult == "PROBLEM: Failed to connect with event source." (fixed text; recorded ~75 s after create, then stable for 600 s).
  - DescribeBroker -> BrokerState "RUNNING", EngineType "RabbitMQ".
  - Management API on BrokerInstances[0].ConsoleURL: GET /api/queues/<vhost> -> 200 (list omits the undeclared queue); GET /api/queues/<vhost>/<queue> -> 404; GET /api/connections -> []; PUT /api/queues/<vhost>/<queue> -> 201; POST /api/exchanges/<vhost>/amq.default/publish -> {"routed": true}.
  - Before the fix, /aws/lambda/<FunctionName> absent; after declare+publish, a consumer log line reading "Queue: <queue>::<vhost> Message: <marker>".

Actual (emulator): no assertion was ever reached. The run was terminated by the harness at the 60 s cap while still inside the deploy phase, whose own budgets are _STACK_DEADLINE_S=1200 s and _ESM_FAULT_DEADLINE_S=300 s; the journal registered as the first cleanup printed no phase record, so neither the stack poll nor the GetEventSourceMapping poll ever satisfied its predicate.

Smithy (services/service-com-amazonaws-lambda-awsgirapiservice): EventSourceMappingConfiguration.LastProcessingResult : String — "The result of the event source mapping's last processing attempt."; .State : String — Creating|Enabling|Enabled|Disabling|Disabled|Updating|Deleting; .Queues : Queues @length(1,1) — "(Amazon MQ) The name of the Amazon MQ broker destination queue to consume."

## Steps to Reproduce
1. Boot the emulator and run the behavioral suite; replay check lambda__mq.e2e-rabbitmq-esm-absent-queue-delivers-nothing-lifecycle.
2. Equivalently, by hand:
   a. CreateStack with the check's rabbitmq-consumer-absent-queue template (Capabilities=[CAPABILITY_NAMED_IAM]): an AWS::SecretsManager::Secret (generated admin password), an AWS::AmazonMQ::Broker (EngineType RABBITMQ, EngineVersion 3.13, mq.m5.large, SINGLE_INSTANCE, PubliclyAccessible, one admin user resolved from the secret), an AWS::IAM::Role, an AWS::Lambda::Function (nodejs20.x, inline index.js logging rmqMessagesByQueue), and an AWS::Lambda::EventSourceMapping with EventSourceArn = the broker's Arn, Queues=["testQueue"], BatchSize 1 and SourceAccessConfigurations [BASIC_AUTH -> the secret, VIRTUAL_HOST -> "/"]. No queue named testQueue is ever declared on the broker.
   b. Poll DescribeStacks until a terminal status -> observe whether CREATE_COMPLETE is ever reached.
   c. Poll lambda GetEventSourceMapping(UUID=Outputs.EventSourceMappingId) every 10 s -> observe that State never settles "Enabled" with LastProcessingResult == "PROBLEM: Failed to connect with event source."; on AWS that record appears ~75 s after creation and persists.
   d. Then DescribeBroker and drive the broker's BrokerInstances[0].ConsoleURL management API (GET /api/queues/<vhost>, GET /api/queues/<vhost>/testQueue, GET /api/connections, PUT /api/queues/<vhost>/testQueue, POST /api/exchanges/<vhost>/amq.default/publish) and FilterLogEvents on /aws/lambda/<FunctionName> for the published marker.
3. The deploy phase never converges, so steps 2c-2d are never reached and the check is cut off at 60 s.
