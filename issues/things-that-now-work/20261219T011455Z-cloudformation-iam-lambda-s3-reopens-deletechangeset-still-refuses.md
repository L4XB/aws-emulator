Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__lambda__s3.cdk-bootstrap-asset-deploy-is-content-addressed
Issue-Key: cloudformation__iam__lambda__s3.cdk-bootstrap-asset-deploy-is-content-addressed|_cdk#18|AssertionError|assert rc == expect_rc, f"`cdk {args[0]}` rc={rc}, expected {expect_rc}: {out[-1200:]!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: cc5d4f46ba22439b606391c5bfd2d0ab79c55121

# cloudformation__iam__lambda__s3: REOPENS — DeleteChangeSet still refuses the change set `cdk deploy` just executed ("Cannot delete ChangeSet in execution status EXECUTE_COMPLETE"), so the content-addressed asset redeploy exits 1

> _Note: this issue was identified against the code base at commit `cc5d4f46ba22439b606391c5bfd2d0ab79c55121`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteChangeSet

## Description
REOPENS 20261120T150929Z-cloudformation-iam-lambda-s3-deletechangeset-refuses-the-change.md: its fix left the call refused.

Cause 1 of 1: DeleteChangeSet refuses a change set whose ExecutionStatus is EXECUTE_COMPLETE. The CDK CLI deletes the change set it has just executed as the last step of a deploy, so `cdk deploy` prints the refusal and exits 1 after the stack update has already been applied. Failing check id for this cause: cloudformation__iam__lambda__s3.cdk-bootstrap-asset-deploy-is-content-addressed.

AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation) models DeleteChangeSet with required ChangeSetName (ChangeSetNameOrId, length 1-1600) plus optional StackName, an EMPTY output shape (DeleteChangeSetOutput), and exactly ONE error — InvalidChangeSetStatusException, errorKind client, httpError 400, awsQueryError code `InvalidChangeSetStatus` / httpResponseCode 400 — documented as 'The specified change set can't be used to update the stack. For example, the change set status might be CREATE_IN_PROGRESS, or the stack status might be UPDATE_IN_PROGRESS.' That refusal is therefore scoped to a change set still being created or a stack mid-update; EXECUTE_COMPLETE is a TERMINAL ExecutionStatus. Recorded behavior: DeleteChangeSet on an executed change set answers HTTP 200 with an empty body and no error message, which is exactly why the CDK CLI issues it unconditionally once ExecuteChangeSet has settled.

Emulator: the DeleteChangeSet handler's status guard still rejects a change set in EXECUTE_COMPLETE, answering the emulator-authored sentence `Cannot delete ChangeSet in execution status EXECUTE_COMPLETE` (the whole sentence is invented fixed text; only the trailing status token is taken from the stored ExecutionStatus — AWS emits no message for this call at all, and no error for this status). `cdk deploy` surfaces that line and exits 1 after the assets have been published and the template built, so the content-addressing assertions are never reached.

Why: a client gets a FAILED deploy for a stack that actually reached its terminal CREATE/UPDATE status, cannot tell a failed update from a failed plan cleanup, and its executed change sets accumulate forever because the documented cleanup call is permanently refused. Any pipeline gated on the CDK/CLI exit code fails on a successful deployment.

Fix: the DeleteChangeSet handler's status guard and the change-set state it reads — a change set in a terminal ExecutionStatus (EXECUTE_COMPLETE, EXECUTE_FAILED, OBSOLETE, as well as AVAILABLE/UNAVAILABLE) must be deleted and answered 200 with the empty DeleteChangeSetOutput; the InvalidChangeSetStatusException branch belongs only to a change set still CREATE_IN_PROGRESS/CREATE_PENDING or a stack in a mid-update status, and must then carry the modeled code `InvalidChangeSetStatus`.

Traces: cloudformation__iam__lambda__s3.cdk-bootstrap-asset-deploy-is-content-addressed. The same root cause is carried for other service headings by open issues 20261120T150929Z-cloudformation-s3-deletechangeset-refuses-a-change-set-in.md, 20261121T003214Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so-b908f3.md, 20261218T213153Z-cloudformation-ssm-deletechangeset-refuses-a-change-set-in--r2.md and 20261218T213442Z-cloudwatch-glue-lambda-logs-s3-stepfunct-cloudwatch-glue-lambda-logs-s3-stepfunctions-deletechangeset-refuses.md; none of them carries THIS check's replay key, and the issue that did (20261120T150929Z-cloudformation-iam-lambda-s3-...) is resolved, so it no longer owns it.

## Evidence
Expected (AWS, from the model and the recording): after ExecuteChangeSet settles the stack, DeleteChangeSet(ChangeSetName=<the executed change set>) answers HTTP 200 with an empty body and no message, and `cdk deploy --require-approval never` exits 0.

Actual (emulator): `AssertionError: \`cdk deploy\` rc=1, expected 0: '... sim2real-cdkasset-<hash>: success: Published Echo/Code (...)\nsim2real-cdkasset-<hash>: success: Published sim2real-cdkasset-<hash> Template (...)\nCannot delete ChangeSet in execution status EXECUTE_COMPLETE\n'` (check_cloudformation__iam__lambda__s3_cdk_bootstrap_asset_deploy_is_content_addressed.py line 440, raised from the deploy at line 258). The refusal sentence `Cannot delete ChangeSet in execution status EXECUTE_COMPLETE` is entirely emulator-authored fixed text with the ExecutionStatus token appended; the stack name, qualifier, asset hashes and synthesis time in the transcript are per-run values and are not part of the requirement.

## Steps to Reproduce
1. `cdk bootstrap` a per-run toolkit (own --qualifier and --toolkit-stack-name) against the emulator.
2. `cdk deploy --require-approval never` an app with one Lambda function whose code is a local file asset (the CREATE path).
3. Redeploy the same stack with the asset contents changed so the CLI takes the UPDATE path: CreateChangeSet, ExecuteChangeSet to UPDATE_COMPLETE, then DeleteChangeSet on that same change set.
4. AWS: DeleteChangeSet answers 200 with an empty body and `cdk deploy` exits 0. Emulator: the deploy prints 'Cannot delete ChangeSet in execution status EXECUTE_COMPLETE' and exits 1.
5. Without the CDK: CreateChangeSet on an existing stack, ExecuteChangeSet, poll DescribeStacks to UPDATE_COMPLETE, then DeleteChangeSet(ChangeSetName=<that change set>) — expect 200 and an empty body.
6. Re-replay cloudformation__iam__lambda__s3.cdk-bootstrap-asset-deploy-is-content-addressed to confirm.
