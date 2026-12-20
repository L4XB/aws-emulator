Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: a6c4bc0ff5db1094cee4538552d81154e0d5e880

# cloudformation__rds__secretsmanager: a SecretTargetAttachment stack whose secret has no password key never reaches a terminal stack status — the deploy hangs instead of failing the resource and rolling back

> _Note: this issue was identified against the code base at commit `a6c4bc0ff5db1094cee4538552d81154e0d5e880`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause. The open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md covers two SIBLING checks of this same group and carries only their replay keys (deploy-secret-target-attachment-rds-instance and secret-target-attachment-update-nonexistent-target-rejected); it does not carry this check's key and the suite reports this failure as unowned, so it is filed here. The two sibling checks both reach CREATE_COMPLETE and fail on later assertions, which shows the emulator can settle this template's RDS+secret+attachment shape quickly; this check's variant does not settle at all.

Cause 1 of 1: a CloudFormation stack that declares an AWS::SecretsManager::SecretTargetAttachment whose referenced secret's SecretString holds no password key never leaves an *_IN_PROGRESS status, so the deploy neither completes nor fails and the client polls forever.
AWS: recorded behavior only — CloudFormation's resource contract is not in a Smithy model (the resource is documented at https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-resource-secretsmanager-secrettargetattachment.html). Every CloudFormation stack operation reaches a terminal status: a resource whose handler refuses the request is recorded as CREATE_FAILED with a reason of the fixed form 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)' — fixed text 'Resource handler returned message: "', '" (RequestToken: ', ', HandlerErrorCode: ', ')'; the variable parts are the handler's own message, the per-run request token and the handler error code — and the stack then rolls back to ROLLBACK_COMPLETE. A SecretTargetAttachment over a secret that does not carry the credential keys the target type needs is refused by the handler rather than left pending.
Emulator: the stack never reaches any status in {CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED, UPDATE_COMPLETE, UPDATE_FAILED, UPDATE_ROLLBACK_COMPLETE, UPDATE_ROLLBACK_FAILED, DELETE_COMPLETE, DELETE_FAILED, IMPORT_COMPLETE, IMPORT_ROLLBACK_COMPLETE, IMPORT_ROLLBACK_FAILED}. DescribeStacks keeps answering an *_IN_PROGRESS status for the whole run and the check's process is killed at its budget with no response ever graded. Hypothesis: the SecretTargetAttachment provider's create handler blocks (or is never driven to a terminal progress event) when the referenced secret's SecretString lacks the password key, so the stack's resource never settles and the stack machine never advances.
Why: a client deploying the documented RDS + secret + attachment pattern with an incomplete secret gets a stack that hangs rather than a CREATE_FAILED resource with a reason naming what was wrong, followed by ROLLBACK_COMPLETE. Every waiter (aws cloudformation wait stack-create-complete, CDK deploy, the SDK's StackCreateComplete waiter) blocks until its own timeout, CI jobs stall, and the stack cannot be deleted cleanly because it is still IN_PROGRESS. The refusal wording for the bad attachment is also unobservable, so the negative contract this check pins cannot be verified at all.
Fix: the AWS::SecretsManager::SecretTargetAttachment resource provider's create handler in the cloudformation service crate, and the stack-progress machine that must always drive a resource to a terminal progress event — the handler must refuse a secret missing the password key with a handler error and reason, mark the resource CREATE_FAILED and let the stack roll back to ROLLBACK_COMPLETE.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Check cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected, replay detail verbatim:
  Error: the check timed out: its process outlived its 60s budget and was killed
Expected: the CreateStack reaches a terminal status — the attachment resource is recorded CREATE_FAILED with a reason matching 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)' (the check compiles exactly that regex, so the fixed text around the message, token and code is the requirement; the token value and the handler's message text are per-run/per-handler) and the stack settles at ROLLBACK_COMPLETE. Actual: DescribeStacks never reports a status in the check's terminal set, so the poll loop runs until the process is killed and nothing is graded.
Corroboration that this template shape is otherwise fast in this emulator: the two sibling checks of the same group, cloudformation__rds__secretsmanager.deploy-secret-target-attachment-rds-instance and .secret-target-attachment-update-nonexistent-target-rejected, both get past `assert status == "CREATE_COMPLETE"` and fail on later assertions (see open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md). The difference in this check is only that the referenced secret's SecretString has no password key, so the hang is specific to that refusal path.

## Steps to Reproduce
1. CreateDBSubnetGroup over the account's subnets.
2. CreateStack with: a secret (AWS::SecretsManager::Secret) whose SecretString holds NO password key; an AWS::RDS::DBInstance (mysql, db.t3.micro); and an AWS::SecretsManager::SecretTargetAttachment with SecretId pointing at that secret, TargetId at the DB instance and TargetType AWS::RDS::DBInstance.
3. Poll DescribeStacks(StackName=<StackId>) every 2 s: the StackStatus stays in an *_IN_PROGRESS value and never reaches CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE or any other terminal status.
4. Expected instead: DescribeStackEvents shows the attachment resource CREATE_FAILED with ResourceStatusReason 'Resource handler returned message: "<reason naming the missing password key>" (RequestToken: <uuid>, HandlerErrorCode: <code>)' and the stack settles at ROLLBACK_COMPLETE.
