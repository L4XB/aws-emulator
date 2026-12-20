Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__events__sqs.lambda-deployment-success-event-reaches-the-rule-queue-with-its-identity
Issue-Key: codedeploy__events__sqs.lambda-deployment-success-event-reaches-the-rule-queue-with-its-identity|_wait_for#18|AssertionError|raise AssertionError(f"{what} did not happen within {budget_s:.0f}s; last {value!r}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# codedeploy__events__sqs: a successful Lambda deployment publishes no CodeDeploy deployment state-change event

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Cause 1 of 1: a CodeDeploy Lambda deployment that reaches Succeeded emits no state-change event to EventBridge.

AWS: recorded behavior only. A deployment of a Lambda compute-platform application publishes a CodeDeploy deployment state-change event whose detail names its identity — the deploymentId, application and deployment group — with state SUCCESS when the deployment succeeds, so a rule on that detail-type delivers it to its target queue.

Emulator: no event ever reaches the rule's queue — 'the SUCCESS event at the queue did not happen within 30s; last []' — even though the deployment itself completes.

Why: a release pipeline that promotes, notifies or rolls back off the deployment state-change event never advances, and there is no event record of the deployment's outcome.

Fix: the CodeDeploy deployment state machine's EventBridge publisher (the terminal-state transition in the CreateDeployment path).

Traces: the failing check below.

## Evidence
Expected: one CodeDeploy deployment state-change event with state SUCCESS naming the deploymentId, application and deployment group.
Actual: AssertionError: the SUCCESS event at the queue did not happen within 30s; last [].

## Steps to Reproduce
1. Create a Lambda-platform CodeDeploy application and deployment group with a Lambda alias revision.
2. PutRule for the CodeDeploy deployment state-change detail-type with an SQS target and the queue policy allowing events.amazonaws.com.
3. CreateDeployment and wait for it to succeed; read the queue — nothing arrives.
