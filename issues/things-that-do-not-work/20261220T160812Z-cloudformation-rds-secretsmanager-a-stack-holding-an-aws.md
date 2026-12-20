Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 9706bc1c0be782a4d5f2c799d134af894c6a3151

# cloudformation__rds__secretsmanager: a stack holding an AWS::CloudFormation::WaitCondition gate never settles and never surfaces the gate resource, so the SecretTargetAttachment missing-password-key scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `9706bc1c0be782a4d5f2c799d134af894c6a3151`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack that declares an AWS::CloudFormation::WaitCondition with a CreationPolicy ResourceSignal (gating a second AWS::SecretsManager::SecretTargetAttachment behind a first one) stays in CREATE_IN_PROGRESS and never shows the WaitCondition in DescribeStackResources, so a client waiting for the gate is still polling when its budget runs out. Failing check: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

AWS: recorded behavior only — CloudFormation's resource contract is not in a Smithy model (the Smithy surface here is only CreateStack/DescribeStacks/DescribeStackResources/DescribeStackEvents/SignalResource). The recording shows CloudFormation starting each resource in dependency order and surfacing it in DescribeStackResources as soon as it is started: once ConnSecret, UserOnlySecret, Db (AWS::RDS::DBInstance) and ConnAttachment reach CREATE_COMPLETE, the WaitCondition resource ('Gate', DependsOn ConnAttachment, CreationPolicy ResourceSignal Count 1 Timeout PT15M) appears as a StackResource and the stack is held at CREATE_IN_PROGRESS only until SignalResource(LogicalResourceId=Gate, Status=SUCCESS) arrives; the stack then proceeds to the held UserOnlyAttachment, which fails with the resource-handler reason `The keys "username" and "password" must exist in the secret to attach a target.` and HandlerErrorCode `InvalidRequest`, and the stack ends ROLLBACK_COMPLETE. The quoted message is fixed text for this error class; only the surrounding RequestToken in the reason envelope (`Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)`) is a per-run value.

Emulator: the check is killed — "Error: the check timed out: its process outlived its 60s budget and was killed" — while still inside its first poll, whose predicate is satisfied the moment either the Gate resource appears in DescribeStackResources OR the stack leaves CREATE_IN_PROGRESS. Neither happened for the whole budget, so the emulator left the stack in CREATE_IN_PROGRESS with no StackResource row for the WaitCondition. Sibling checks on this same service (see open issue 20261113T072129Z-cloudformation-rds-secretsmanager-aws-secretsmanager-secrettargetattachment-is-inert.md) show the comparable stack WITHOUT a WaitCondition reaching CREATE_COMPLETE promptly, so the stall is specific to the gated stack, not to provisioning the DB instance. Hypothesis: the AWS::CloudFormation::WaitCondition / CreationPolicy ResourceSignal path is not provisioned at all — the resource is neither started nor recorded, so the stack can neither progress nor be signalled.

Why: a client that uses the documented wait-condition gate (the standard way to hold a stack while an external step completes, and the only way to observe an intermediate stack state) gets a stack that is accepted and then hangs forever: DescribeStackResources never lists the gate, SignalResource has no resource to signal, no Outputs are ever published, and the subsequent rollback and its resource-handler failure reason are unreachable. DeleteStack is then the only exit.

Fix: the CloudFormation resource provisioning for AWS::CloudFormation::WaitCondition and the CreationPolicy ResourceSignal handling in the cloudformation service crate — the resource must be created and reported by DescribeStackResources/DescribeStackEvents when its DependsOn predecessors complete, must hold the stack only until SignalResource satisfies its Count (or its Timeout elapses), and must then let the remaining resources run so the stack reaches a terminal status.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

## Evidence
Expected: DescribeStackResources(StackName=<stack id>) lists LogicalResourceId 'Gate' once ConnSecret/UserOnlySecret/Db/ConnAttachment are CREATE_COMPLETE; SignalResource(Gate, SUCCESS) releases the stack; UserOnlyAttachment then goes CREATE_FAILED with reason `Resource handler returned message: "The keys "username" and "password" must exist in the secret to attach a target." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)` and the stack ends ROLLBACK_COMPLETE.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the process died inside the poll whose predicate is `gate is not None or status != 'CREATE_IN_PROGRESS'` (budget floor 300 s), i.e. for the whole run the stack reported CREATE_IN_PROGRESS and DescribeStackResources had no 'Gate' row. No RDS, Secrets Manager or rollback assertion was ever reached.

## Steps to Reproduce
1. CreateDBSubnetGroup over the account's subnets.
2. CreateStack with: ConnSecret (AWS::SecretsManager::Secret, GenerateSecretString with SecretStringTemplate '{"username":"probe"}' and GenerateStringKey "password"); UserOnlySecret (AWS::SecretsManager::Secret, SecretString '{"username":"probe"}'); Db (AWS::RDS::DBInstance, mysql, db.t3.micro, AllocatedStorage 20, DependsOn UserOnlySecret, MasterUsername/MasterUserPassword from {{resolve:secretsmanager:${ConnSecret}:SecretString:username|password}}); ConnAttachment (AWS::SecretsManager::SecretTargetAttachment on ConnSecret -> Db); Gate (AWS::CloudFormation::WaitCondition, DependsOn ConnAttachment, CreationPolicy ResourceSignal Count 1 Timeout PT15M); UserOnlyAttachment (AWS::SecretsManager::SecretTargetAttachment on UserOnlySecret -> Db, DependsOn Gate).
3. Poll DescribeStacks for the StackStatus and DescribeStackResources for LogicalResourceId 'Gate': the status stays CREATE_IN_PROGRESS and no 'Gate' resource is ever returned.
4. SignalResource(StackName=<stack id>, LogicalResourceId='Gate', UniqueId='control-read', Status='SUCCESS') therefore has nothing to release, and the stack never reaches a terminal status.
