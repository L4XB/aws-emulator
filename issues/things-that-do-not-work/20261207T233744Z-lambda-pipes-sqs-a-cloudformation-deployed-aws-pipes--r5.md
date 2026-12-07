Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive
Issue-Key: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive|run#11|Timeout|resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Commit: 031f15baee71e83f82ebc126019ba02d1ca950c7

# lambda__pipes__sqs: a CloudFormation-deployed AWS::Pipes::Pipe with template-declared FilterCriteria never delivers the matching SQS message to its Lambda target

> _Note: this issue was identified against the code base at commit `031f15baee71e83f82ebc126019ba02d1ca950c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
This issue has 1 cause; it must be closed before submitting.

Cause 1 of 1: a stack that deploys SQS source queue -> AWS::Pipes::Pipe (with SourceParameters.FilterCriteria declared in the template) -> AWS::Lambda::Function -> SQS result queue reaches no delivery: the matching source message never produces a Lambda invocation, so the filter differential the check grades (matching message delivered, non-matching message dropped) is never evaluated. Failing check: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes/smithy-model/com-amazonaws-pipes-pipes.json) — com.amazonaws.pipes#CreatePipe, POST /v1/pipes/{Name}, 200, with required Name/Source/Target/RoleArn and optional SourceParameters -> PipeSourceParameters holding FilterCriteria (Filters: FilterList @length 0..5) and SqsQueueParameters (BatchSize); DescribePipe reports CurrentState from PipeState. CloudFormation's AWS::Pipes::Pipe maps onto exactly those members, and a stack reaches CREATE_COMPLETE only once the pipe has stabilized into its DesiredState. The data-plane half is recorded behavior only (the model covers the control plane): a RUNNING pipe polls its SQS source with no client action, admits only the records a FilterCriteria pattern matches — a body that spells a JSON document is matched as that document, which is what a template pattern like {"body":{"type":["keep"]}} is written against — and hands the admitted batch to a Lambda target as ONE Invoke whose payload is the JSON array of SQS record envelopes, so the function sees the records under the array (or event['Records']) with the source body verbatim under `body`. A record the filter drops is consumed from the source queue and reaches neither enrichment nor target.

Emulator: the check never completes. Replay reports `[mismatch] lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive / Error: Check timed out after 60.0s`, with no frame captured. Nothing the forwarder function would have written ever appears on the result queue, so neither assertion ("matching message was never delivered to the target" / "non-matching message leaked past FilterCriteria") produces a reading. The control plane answers in this run (CloudFormation CreateStack/DescribeStacks, IAM, Lambda and SQS all serve; lambda__pipes__sqs passed 38/41), so the divergence is that the deployed pipe performs no delivery. Hypothesis (the replay reached no assertion, so this is not confirmed by it): the same filter/SQS-source stage that fails the direct API form of this scenario — services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs `admitted`/`FilterView::format_fits` gating a structured `body` clause against a document-format payload — admits nothing here, so the Lambda target is never invoked; a stack-created pipe that never leaves its initial state, or a pipe whose template-declared FilterCriteria is not carried into the pipe record, would have the same outward signature.

Why: this is the ordinary IaC shape of an event pipeline — a queue, a pipe with a filter, a function. A client deploying it gets CREATE_COMPLETE and a pipe that DescribePipe reports as RUNNING with the template's FilterCriteria, while no message is ever processed: the function is never invoked, nothing is written downstream, and no error is raised anywhere. Against this emulator a deployment test of such a stack passes its provisioning phase and then silently observes zero events, so a real filter or wiring bug in the user's template is unprovable and the emulator cannot be used to validate the pipeline it just created.

Fix: the pipes data plane and its CloudFormation-created-pipe hand-off — services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs (`poll_pipe`, `collect_batch`/`receive` for the SQS source poll, `admitted`/`FilterView::admits`/`format_fits` for the filter stage, `deliver_batch` for the one-Invoke-per-batch Lambda delivery) together with whatever starts the poller for a pipe created by the AWS::Pipes::Pipe resource provider (the CreatePipe handler's `drive_pipe` hand-off in services/service-com-amazonaws-pipes-pipes/src/ops/), so a stack-created pipe polls and filters exactly as an API-created one does.

Caveat recorded for the fixer, not a requirement: this check runs a CloudFormation deploy with a 420 s budget and then an UNCONDITIONAL 90 s collection window, so the 60.0 s harness cap is reached inside the check's own waiting; confirm by hand or with the cap raised whether the matching message is ever delivered. Related history, named because a reader will find it: resolved issues 20261205T022742Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r4.md, 20261129T175725Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r3.md and 20261123T132533Z-lambda-pipes-sqs-a-cloudformation-deployed-aws-pipes--r2.md claimed this exact scenario fixed, so treat this as a regression of that stage. The two other lambda__pipes__sqs failures in this run are OWNED by open issues (20261206T170621Z, 20261206T201408Z) and are not part of this issue.

Traces: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): Total 182/189 passed (96.3%); Mismatched 7, Errored 0, Skipped 0, Unloadable 0. No bootstrap signal — the emulator was serving (lambda__pipes__sqs 38/41).

Failing check:
  [mismatch] lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive
  Error: Check timed out after 60.0s   (no frame reported)

Expected (the shape is the requirement; stack/queue/function names and markers are per-run values):
  1. CreateStack of a template holding SourceQueue (AWS::SQS::Queue), ResultQueue (AWS::SQS::Queue), a Lambda execution role, ForwarderFunction (python3.12, Code.ZipFile, Environment.Variables.RESULT_QUEUE_URL = Ref ResultQueue), a pipe role trusting pipes.amazonaws.com, and a Pipe (AWS::Pipes::Pipe) whose SourceParameters declare FilterCriteria {"Filters":[{"Pattern":"{\"body\":{\"type\":[\"keep\"]}}"}]} -> StackStatus CREATE_COMPLETE with Outputs SourceQueueUrl and ResultQueueUrl.
  2. SendMessage to the source queue of a non-matching body {"type":"drop","marker":"<drop-marker>"} and a matching body {"type":"keep","marker":"<keep-marker>"}.
  3. The matching message is admitted, the pipe invokes the Lambda target with the SQS record envelope(s), the handler forwards each record's `body` to the result queue, and the keep-marker appears on the result queue.
  4. Over the same window the drop-marker never appears on the result queue (the non-matching record is dropped by FilterCriteria before the target stage).

Actual: the result queue yields nothing. The check is killed at the 60.0 s cap with an empty seen-marker set, so assertion 3 ("matching message was never delivered to the target") never gets a value and assertion 4 is vacuous. No modeled error is returned — the stack provisions and the pipe is accepted — so the divergence is entirely the absent delivery.

Code corroboration: services/service-com-amazonaws-pipes-pipes/src/state/data_plane.rs — `poll_pipe` (line ~496) is the per-pipe poller, `admitted` (line ~2879) with `FilterView::admits`/`format_fits` (lines ~2979-2999) is the filter stage that decides whether a structured `body` clause fits a JSON SQS body, and `deliver_batch` (line ~3394) is the Lambda invocation path that must receive the admitted batch as one payload.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite (run_behavioral_suite). Observe lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive failing with "Check timed out after 60.0s".
2. By hand (or with the harness cap raised above the check's 420 s deploy budget and 90 s collection window): CreateStack with Capabilities CAPABILITY_IAM/CAPABILITY_NAMED_IAM for a template containing SourceQueue and ResultQueue (AWS::SQS::Queue), a Lambda role allowing sqs:SendMessage on ResultQueue plus logs:*, a python3.12 ForwarderFunction whose handler sends each record's `body` to RESULT_QUEUE_URL, a pipe role trusting pipes.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes on SourceQueue and lambda:InvokeFunction on the function, and an AWS::Pipes::Pipe wiring SourceQueue -> function with SourceParameters.FilterCriteria Pattern {"body":{"type":["keep"]}}.
3. Poll DescribeStacks until StackStatus is CREATE_COMPLETE and read Outputs SourceQueueUrl/ResultQueueUrl. Confirm DescribePipe on the created pipe reports CurrentState=="RUNNING" and echoes the template's FilterCriteria.
4. SendMessage {"type":"drop","marker":"<drop>"} and {"type":"keep","marker":"<keep>"} to SourceQueueUrl.
5. Long-poll ResultQueueUrl. The keep-marker must appear (the matching record was admitted and the Lambda target invoked). If nothing ever arrives, the deployed pipe delivers nothing — this is the defect.
6. Keep collecting over the same window: the drop-marker must never appear, and the source queue must drain (the dropped record is consumed).
7. Re-replay lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive to confirm the fix.
