Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete
Issue-Key: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete|until#18|Timeout|time.sleep(2)
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# cloudformation__glue: the AWS::Glue::Workflow round-trip deploy reaches no verdict — the check is cut off at the 60 s harness cap

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a stack declaring AWS::Glue::Workflow + AWS::Glue::Trigger + AWS::Glue::Crawler (plus its database, landing bucket and crawler role) never gets far enough for the workflow round-trip to be observed; the check is cut off at the harness's 60 s cap with no verdict.
AWS: CreateStack with those types reaches CREATE_COMPLETE promptly; Ref on the workflow is its name, GetWorkflow reads back Name/Description/MaxConcurrentRuns/DefaultRunProperties from the template, an UpdateStack changes them in place (same CreatedOn), StartWorkflowRun is refused while the workflow has no starting trigger and records no run, a further update adds the ON_DEMAND trigger (graph nodes TRIGGER+CRAWLER), the identical StartWorkflowRun then succeeds and the run finishes COMPLETED with Statistics TotalActions 1 / SucceededActions 1 / FailedActions 0, and DeleteStack removes the workflow (GetWorkflow then refused, ListWorkflows no longer lists it). Smithy: glue GetWorkflow/StartWorkflowRun/GetWorkflowRun(s) and the cloudformation CreateStack/UpdateStack/DeleteStack lifecycle; the per-step statuses above are recorded behavior.
Emulator: the replay produces no response-level verdict at all — the harness reports 'Check timed out after 60.0s', so some call or poll in that flow never settles. Hypothesis: the first unbounded wait in the flow is the stack reaching CREATE_COMPLETE (the check then polls the workflow run and the crawler state), so a stack that never reaches a terminal status, or a workflow run/crawl that never reaches a terminal state, holds the check to the cap. Neither the model nor the recording states which of those stalls.
Why: a client deploying a Glue workflow with CloudFormation cannot tell whether its stack ever settles, and the entire CFN-declared workflow/trigger/crawler surface (read-back, in-place update, start refusal without a trigger, run completion, stack delete) is unverifiable.
Fix: whichever of the AWS::Glue::Workflow/Trigger/Crawler resource handlers' create-and-settle path, or the Glue workflow-run / crawler state machine behind it, does not reach a terminal state; the stack-status progression in the CloudFormation stack engine belongs here too. This is not covered by open issue 20261109T223435Z-cloudformation-glue-4-net-new-causes-eight-aws.md, which lists eight other AWS::Glue::* types and does not carry this check id.
Traces: cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete.

## Evidence
Replay verdict: [mismatch] cloudformation__glue.deploy-glue-workflow-round-trip-start-refused-without-trigger-and-stack-delete — 'Error: Check timed out after 60.0s'. No assertion in the check body was reached, so no status, error code or payload was compared; against AWS the same flow settles each stack operation and ends with the workflow deleted and unlisted.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite).
2. CreateStack with Resources = AWS::Glue::Workflow (Description, MaxConcurrentRuns, DefaultRunProperties), AWS::Glue::Crawler + its role, AWS::Glue::Database, an S3 landing bucket, and Outputs.FlowRef = Ref of the workflow.
3. Poll DescribeStacks for a terminal stack status and note how long it takes to reach CREATE_COMPLETE.
4. Then GetWorkflow(Name), UpdateStack with changed workflow properties, StartWorkflowRun before and after an ON_DEMAND trigger is added, and DeleteStack — observing which step fails to settle.
