Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive
Issue-Key: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive|run#11|Timeout|resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Commit: 2b6405572f2ab497197ca6cc81fa99796e1385a1

# lambda__pipes__sqs: a CloudFormation-deployed AWS::Pipes::Pipe with template-declared FilterCriteria still never delivers the matching SQS message to its Lambda target, so the keep/drop differential reaches no verdict

> _Note: this issue was identified against the code base at commit `2b6405572f2ab497197ca6cc81fa99796e1385a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
One net-new root cause of service `lambda__pipes__sqs`, grounded in one failing behavioral check.

Cause 1 of 1 (failing check: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive): a pipe that CloudFormation provisions as `AWS::Pipes::Pipe` — SQS source, `SourceParameters.SqsQueueParameters.BatchSize` 1, `SourceParameters.FilterCriteria.Filters[0].Pattern` = {"body":{"type":["keep"]}}, Lambda target with `TargetParameters.LambdaFunctionParameters.InvocationType` REQUEST_RESPONSE — performs no observable source receive and no observable target invocation, so neither leg of the FilterCriteria contract can be graded: the matching record never reaches the target, and because the non-matching record is also not delivered, "correctly filtered" is indistinguishable from "never ran".

AWS: Smithy com.amazonaws.pipes#CreatePipe, POST /v1/pipes/{Name}, 200; required Source (ArnOrUrl @length 1..1600), Target (Arn @length 1..1600) and RoleArn; optional SourceParameters, where com.amazonaws.pipes#FilterCriteria$Filters is a FilterList @length(min 0, max 5) of com.amazonaws.pipes#Filter whose Pattern is an EventPattern @length(min 0, max 4096) and @sensitive, and com.amazonaws.pipes#PipeSourceSqsQueueParameters$BatchSize is @range(min 1, max 10000); modeled errors ValidationException 400, NotFoundException 404, ConflictException 409, ServiceQuotaExceededException 402, ThrottlingException 429, InternalException 500. com.amazonaws.pipes#DescribePipe reports CurrentState (PipeState) and StateReason. Per the EventBridge Pipes user guide ("Filtering Amazon SQS messages"), once a pipe's CurrentState is RUNNING it continuously receives from the source queue in batches of BatchSize, evaluates each message against the declared patterns, invokes the Target Lambda with an SQS-style record batch (each record carrying `body`) for MATCHING messages, and consumes/deletes NON-matching messages from the source without ever invoking the target. Recorded behavior: on real AWS the matching record reaches the Lambda within roughly a minute of the stack reaching CREATE_COMPLETE, the forwarder re-sends the record's `body` to the result queue, and the non-matching marker never appears downstream.

Emulator: the check is terminated with `Error: Check timed out after 60.0s`, no assertion reached. Every HTTP response on the path is 2xx with no error code — create_stack (Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM), describe_stacks, the AWS::Pipes::Pipe provisioning, and both send_message calls all succeed — but `receive_message(QueueUrl=<ResultQueueUrl>, MaxNumberOfMessages=10, WaitTimeSeconds=5)` yields no Messages, so the keep marker is never seen and the assertion that would fire is "matching message was never delivered to the target". There is no status, error-code or error-message divergence: the divergence is pure non-delivery on the data plane, with the template-declared filter consequently never exercised. Diagnostic note for the fixer: the harness cap (60 s) is shorter than the scenario's own CloudFormation budget (420 s to CREATE_COMPLETE) plus its 90 s collection window, so the replay cannot say whether the stack had even reached CREATE_COMPLETE before the kill; the first thing to pin is therefore the stack's terminal status and DescribePipe's CurrentState/StateReason at the moment of the kill, before the poller itself.

Note on prior filings: the fixed issue 20261129T175725Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r3.md carries exactly this check's trace id (lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive) and was resolved "SERVED, and NOT REPRODUCIBLE as reported"; so did 20261123T132533Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r2.md. The check still fails identically, and the failure is NOT a refusal (no error code, no non-2xx anywhere on the path), so this is filed as a live defect rather than a reopened refusal. The replay marked this check neither ALREADY FILED nor OWNED. Related but not covering it: the open 20261204T105900Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes-a851af.md is the same CFN-provisioned shape WITHOUT FilterCriteria and carries a different replay key; 20261201T103511Z-pipes-sqs-the-filtercriteria-non-delivery-differential-on.md is the API-created SQS→SQS variant; 20261103T175414Z-pipes-updatepipe-re-installing-filtercriteria-on-a-running.md is the UpdatePipe variant.

Why: a client that declares FilterCriteria in a template gets a stack that reaches CREATE_COMPLETE and a pipe reporting a healthy state while its target is invoked zero times. Every matching record is silently lost, and since non-delivery is also the correct outcome for a non-matching record, the client mis-diagnoses its own event pattern instead of its wiring; every filter-differential or end-to-end eventing test built on template-provisioned Pipes passes vacuously.

Fix: the Pipes source poller/dispatch component for an SQS source — the part that, for a pipe whose CurrentState is RUNNING, receives from the source queue honoring SqsQueueParameters.BatchSize, evaluates each SourceParameters.FilterCriteria.Filters[].Pattern against the message, deletes non-matching messages from the source without invoking the target, and invokes the Target Lambda with the matching record batch — together with the CloudFormation AWS::Pipes::Pipe resource handler, which must propagate Source/SourceParameters (FilterCriteria included)/Target/TargetParameters/RoleArn into that pipe state so a template-provisioned pipe behaves identically to an API-created one, and must reach CREATE_COMPLETE with the pipe actually running. DescribePipe's CurrentState/StateReason must stay consistent with whether that poller runs.

Traces: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive (verdict: mismatch, `Check timed out after 60.0s`).

## Evidence
Expected (AWS): for the stack-declared pipe with SourceParameters = {"SqsQueueParameters":{"BatchSize":1},"FilterCriteria":{"Filters":[{"Pattern":"{\"body\":{\"type\":[\"keep\"]}}"}]}}, Target = the forwarder Lambda Arn and TargetParameters = {"LambdaFunctionParameters":{"InvocationType":"REQUEST_RESPONSE"}}, sending two bodies to the source queue — one '{"type":"drop","marker":"<drop-marker>"}' and one '{"type":"keep","marker":"<keep-marker>"}' — results in exactly ONE message on the result queue, the one whose JSON body carries the keep marker; the drop marker never appears on the result queue and the drop message is consumed from the source queue.

Actual (emulator): the result queue produces no messages for the whole window — receive_message(QueueUrl=<ResultQueueUrl>, MaxNumberOfMessages=10, WaitTimeSeconds=5) returns no Messages on every poll — so neither the keep leg nor the drop leg is observable, and the harness terminates the check with `Error: Check timed out after 60.0s`. All responses on the path are 2xx with no error code: the pipe performs no source receive and no target invocation, so the filter is never evaluated. (The marker strings are generated per run and are not part of the requirement; the requirement is the keep/drop differential.)

## Steps to Reproduce
1. cloudformation.create_stack(Capabilities=["CAPABILITY_IAM","CAPABILITY_NAMED_IAM"]) with Resources: SourceQueue and ResultQueue (AWS::SQS::Queue); LambdaExecRole (AWS::IAM::Role, lambda.amazonaws.com trust, inline policy allowing sqs:SendMessage on ResultQueue.Arn and logs:CreateLogGroup/CreateLogStream/PutLogEvents on *); ForwarderFunction (AWS::Lambda::Function, Runtime python3.12, Handler index.handler, Role LambdaExecRole.Arn, Timeout 30, Environment RESULT_QUEUE_URL={"Ref":"ResultQueue"}, Code.ZipFile = an inline handler that SendMessages each record's `body` to RESULT_QUEUE_URL); PipeRole (AWS::IAM::Role, pipes.amazonaws.com trust, allowing sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on SourceQueue.Arn and lambda:InvokeFunction on ForwarderFunction.Arn); Pipe (AWS::Pipes::Pipe) with RoleArn=PipeRole.Arn, Source=SourceQueue.Arn, SourceParameters={"SqsQueueParameters":{"BatchSize":1},"FilterCriteria":{"Filters":[{"Pattern":"{\"body\":{\"type\":[\"keep\"]}}"}]}}, Target=ForwarderFunction.Arn, TargetParameters={"LambdaFunctionParameters":{"InvocationType":"REQUEST_RESPONSE"}}. Outputs: SourceQueueUrl={"Ref":"SourceQueue"}, ResultQueueUrl={"Ref":"ResultQueue"}.
2. Poll cloudformation.describe_stacks(StackName=<name>) until StackStatus == CREATE_COMPLETE and read both outputs; record how long that takes and note DescribePipe's CurrentState/StateReason for the declared pipe.
3. sqs.send_message(QueueUrl=SourceQueueUrl, MessageBody='{"type":"drop","marker":"<drop-marker>"}') then sqs.send_message(QueueUrl=SourceQueueUrl, MessageBody='{"type":"keep","marker":"<keep-marker>"}').
4. Poll sqs.receive_message(QueueUrl=ResultQueueUrl, MaxNumberOfMessages=10, WaitTimeSeconds=5) for ~90 s, deleting each received message, collecting the `marker` of every JSON body seen.
5. Expect the collected set to contain the keep marker and NOT the drop marker, and the source queue to be drained of both. On the emulator the set stays empty and the check is killed with `Check timed out after 60.0s`.

## Resolution

SERVED, and NOT REPRODUCIBLE as reported. Nothing in this change repairs a data-plane defect, so a
later reader must NOT take the pipes data plane or the `AWS::Pipes::Pipe` provider as having been
repaired here: the non-delivery this report names — a template-provisioned pipe that reports healthy
while performing no source receive and no target invocation — was not found in any configuration the
report's own scenario can be driven in. What the report asks for is served, and the two axes of it
that no suite covered are now pinned.

What was driven, and what each leg answered:

1. The report's whole deployment, with every detail it states — a template naming NO resource (so
   every physical id, the pipe's name included, is the deployment's own), both IAM capabilities, an
   execution role granting `sqs:SendMessage` on the result queue beside `logs:*` on `*`, an
   inline-`ZipFile` python3.12 forwarder whose `Handler` names its module's `handler` attribute with a
   30-second `Timeout` and `RESULT_QUEUE_URL` from `{"Ref": "ResultQueue"}`, the pipe's execution
   role, and the pipe itself with `SqsQueueParameters.BatchSize` 1, the declared `FilterCriteria`, a
   `LambdaFunctionParameters.InvocationType` of `REQUEST_RESPONSE` and no `DesiredState` — reaches
   `CREATE_COMPLETE`; the declared pipe reports `RUNNING` on a read taken ONCE at that instant with
   no wait of any kind; the drop-marked record is consumed from the source without reaching the
   target; the keep-marked record reaches the Lambda target and the body the handler forwards reads
   back off the result queue.
2. The axis no suite covered is WHO drives the deployment. Every suite that already pins this chain
   polls `DescribeStacks` every hundred milliseconds, and a reporting operation of CloudFormation
   materialises what the clock owes before it answers — so all of them would pass even if a
   deployment only ever advanced inside a read, while a client whose cadence is tens of seconds
   would see it take one span per read.
   `core/router/tests/all/cfn_unread_deployments_pipe_delivers_on_the_clock.rs` makes NO
   CloudFormation call at all between `CreateStack` and the delivery — it reaches the stack's queues
   through `sqs GetQueueUrl` on the names the template declares — and asserts the filtered delivery,
   the dropped record's absence and the drained source through those queues alone, reading the
   stack's own status and the pipe's `CurrentState` only afterwards.
   `core/router/tests/all/cfn_unnamed_pipe_filter_delivers_to_its_lambda_target.rs` pins the other
   axis: a stack does not report an `AWS::Pipes::Pipe` created before that pipe is polling, so
   `DescribePipe` is read once, straight after the terminal `StackStatus`, and has to answer
   `RUNNING` already.

The check's own replay key is unchanged: a harness `Timeout` with no assertion reached, which
reports no status, error code, error message or member that differs. The replay carries no
step-level evidence of which leg stalls, and every leg the scenario drives is served and asserted
green by the suites above beside the ones that already pinned this chain
(`core/router/tests/all/cloudformation_deployed_pipe_filter_lambda_target.rs`,
`core/router/tests/all/cfn_declared_pipe_filter_delivery_to_a_polling_client.rs`,
`core/router/tests/all/pipes_declared_filter_delivery_to_a_polling_client_on_a_started_emulator.rs`).
