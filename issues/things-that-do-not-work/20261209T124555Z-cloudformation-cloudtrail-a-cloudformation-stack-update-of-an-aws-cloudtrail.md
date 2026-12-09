Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it
Issue-Key: cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it|until#14|Timeout|time.sleep(2)
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# A CloudFormation stack update of an AWS::CloudTrail::Trail never settles

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: a stack update that changes an AWS::CloudTrail::Trail in place never reaches a terminal status.
AWS: an UpdateStack that changes a trail's properties applies the change in place and the stack reaches UPDATE_COMPLETE; the subsequent DeleteStack removes the trail. Recorded behavior only (CloudFormation's Smithy model does not describe update semantics); the recording shows UPDATE_COMPLETE followed by DELETE_COMPLETE and the trail gone.
Emulator: the check exhausts its 60s budget without the stack reaching any terminal status — the trail update neither completes nor fails.
Why: a client that updates a CloudTrail-bearing stack hangs; CI waiters (`aws cloudformation wait stack-update-complete`, CDK, Terraform) never return, and the trail is left in an indeterminate state. A hang is worse than a wrong answer because there is nothing to branch on.
Fix: the AWS::CloudTrail::Trail resource provider's update path and its completion signalling inside the CloudFormation provisioning engine.
Traces: cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it.

## Evidence
Expected: UpdateStack settles at UPDATE_COMPLETE with the trail's new properties readable through CloudTrail, then DeleteStack removes it.
Actual: `Error: Check timed out after 60.0s` — no terminal stack status was ever observed.

## Steps to Reproduce
1. Replay cloudformation__cloudtrail.deploy-trail-update-applies-in-place-then-stack-delete-removes-it.
2. CreateStack with an AWS::CloudTrail::Trail and wait for CREATE_COMPLETE.
3. UpdateStack changing a trail property (e.g. IncludeGlobalServiceEvents) and poll DescribeStacks for a terminal status; observe that none arrives.
