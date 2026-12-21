Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected
Issue-Key: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected|run#19|AssertionError|assert states == dict.fromkeys(found, "CREATE_COMPLETE"), f"before the gate: {states!r}"
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 67584d23ccbaf776d4479880791ef9cc09c98009

# cloudformation__rds__secretsmanager: a stack resource is started/reported while the resource its DependsOn names is still CREATE_IN_PROGRESS

> _Note: this issue was identified against the code base at commit `67584d23ccbaf776d4479880791ef9cc09c98009`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation begins (and DescribeStackResources reports) a resource whose DependsOn predecessor has not reached CREATE_COMPLETE. In the recorded scenario the WaitCondition "Gate" (DependsOn: ConnAttachment) is already present in DescribeStackResources while both "Db" (AWS::RDS::DBInstance) and "ConnAttachment" (AWS::SecretsManager::SecretTargetAttachment, whose TargetId is {"Ref": "Db"}) are still CREATE_IN_PROGRESS. Failing check: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected.

AWS: recorded behavior only (resource scheduling is not in the Smithy model; DescribeStackResources/DescribeStackEvents just report what the stack did). AWS CloudFormation creates a resource only after every resource in its DependsOn list — and every resource it references via Ref/Fn::GetAtt — has reached CREATE_COMPLETE, and DescribeStackResources only returns rows for resources whose creation has begun. In the recording, by the time the Gate row exists, ConnSecret, UserOnlySecret, Db and ConnAttachment are all CREATE_COMPLETE; the attachment can only complete after the DB instance is available, because it merges the instance's host/port/engine/dbInstanceIdentifier into the secret. The stack-event order AWS produced was ConnAttachment CREATE_COMPLETE, Gate CREATE_COMPLETE, UserOnlyAttachment CREATE_FAILED, Db DELETE_COMPLETE, UserOnlySecret DELETE_COMPLETE.

Emulator: the Gate row is returned by DescribeStackResources while its dependency chain is unfinished — the check's own poll stops as soon as the Gate resource exists and then reads {'ConnSecret': 'CREATE_COMPLETE', 'UserOnlySecret': 'CREATE_COMPLETE', 'Db': 'CREATE_IN_PROGRESS', 'ConnAttachment': 'CREATE_IN_PROGRESS'}. Hypothesis: either the provisioner does not gate a resource on its DependsOn/Ref predecessors, or DescribeStackResources lists resources that have not been started yet; the replay cannot separate the two, but both are the same observable divergence.

Why: a client cannot use DependsOn (or a Ref) as an ordering guarantee. Anything sequenced behind a slow resource — a WaitCondition gate, a SecretTargetAttachment behind its DB instance, a custom resource behind its bucket — runs or is reported too early, so it reads attributes that do not exist yet and a deploy that AWS orders deterministically becomes a race. It also makes DescribeStackResources unusable as a progress signal, since a listed resource no longer means CloudFormation has started it.

Fix: the CloudFormation stack provisioning/scheduling component (resource dependency graph: DependsOn plus Ref/Fn::GetAtt edges) and the DescribeStackResources projection, which must expose only resources whose creation has begun.

Traces: cloudformation__rds__secretsmanager.deploy-target-attachment-to-secret-missing-password-key-rejected (check line 352: assert states == dict.fromkeys(found, "CREATE_COMPLETE")).

## Evidence
Expected: when DescribeStackResources first returns a row for the WaitCondition "Gate" (whose DependsOn is ["ConnAttachment"]), every resource ahead of it is terminal — ConnSecret, UserOnlySecret, Db and ConnAttachment all have ResourceStatus CREATE_COMPLETE (the logical ids are the template's; the requirement is that a DependsOn predecessor is CREATE_COMPLETE before its dependent is started or reported).
Actual: AssertionError: before the gate: {'ConnSecret': 'CREATE_COMPLETE', 'UserOnlySecret': 'CREATE_COMPLETE', 'Db': 'CREATE_IN_PROGRESS', 'ConnAttachment': 'CREATE_IN_PROGRESS'} — the Gate row is present while its predecessor ConnAttachment, and the DB instance that attachment references, are both still CREATE_IN_PROGRESS.

## Steps to Reproduce
1. CreateStack with a template containing: an AWS::SecretsManager::Secret (generated password), a second AWS::SecretsManager::Secret, an AWS::RDS::DBInstance "Db" (DependsOn the second secret), an AWS::SecretsManager::SecretTargetAttachment "ConnAttachment" with TargetId {"Ref": "Db"}, and an AWS::CloudFormation::WaitCondition "Gate" with DependsOn ["ConnAttachment"].
2. Poll DescribeStackResources(StackName=<stack id>) until a row with LogicalResourceId "Gate" appears.
3. Read the ResourceStatus of ConnSecret, UserOnlySecret, Db and ConnAttachment at that moment: Db and ConnAttachment are still CREATE_IN_PROGRESS, so the dependent resource was exposed before its DependsOn predecessor completed.
