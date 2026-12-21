Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__devops-agent.deploy-devopsagent-association-untrusted-role-rejected-and-rolled-back
Issue-Key: cloudformation__devops-agent.deploy-devopsagent-association-untrusted-role-rejected-and-rolled-back|failed_reason#9|AssertionError|assert len(rows) == 1, f"expected one {status} row for {logical_id}, got {rows!r}"
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: 2f2dc575151d221d942d60f50700a748ee8badaf

# cloudformation__devops-agent: a stack that rolls back records no CREATE_FAILED resource event, so the failing AWS::DevOpsAgent::Association carries no handler reason

> _Note: this issue was identified against the code base at commit `2f2dc575151d221d942d60f50700a748ee8badaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackEvents

## Description
Cause 1 of 1: a CreateStack that ends in ROLLBACK_COMPLETE publishes no CREATE_FAILED event for the resource whose handler refused, so DescribeStackEvents never names what failed or why.

AWS: CloudFormation records, for every resource whose provisioning fails, exactly one DescribeStackEvents row with LogicalResourceId = that resource's logical id, ResourceStatus = CREATE_FAILED and a ResourceStatusReason carrying the registry handler's failure (Smithy: StackEvent.LogicalResourceId, StackEvent.ResourceStatus (enum, CREATE_FAILED), StackEvent.ResourceStatusReason — "Success/failure message associated with the resource"). For a resource provisioned through a registry handler the reason has the fixed shape `Resource handler returned message: "<handler message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)`, where the handler message and HandlerErrorCode come from the downstream service's refusal and RequestToken is the per-operation token. For this scenario the recorded behavior is a message of `Error occurred during operation 'AWS::DevOpsAgent::Association: Invalid STS role configuration for session monitorVerificationAssociationRoleSession. Verify the role's trust policy. (Service: DevOpsAgent, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)'.` with HandlerErrorCode `GeneralServiceException` — the fixed text is everything but `<id>`, `<n>` and the RequestToken uuid (per-run values) and the session name, which DevOps Agent derives from the association's AccountType (`monitor` here). Only after that CREATE_FAILED row does the stack roll back, and the rollback removes the AgentSpace the stack had created.

Emulator: the stack does reach ROLLBACK_COMPLETE, but DescribeStackEvents contains no CREATE_FAILED row for the logical resource `Association` at all — the check's helper collecting rows with LogicalResourceId == "Association" and ResourceStatus == "CREATE_FAILED" gets `[]` (`AssertionError: expected one CREATE_FAILED row for Association, got []`). The rollback therefore happens with no per-resource failure event and no ResourceStatusReason anywhere attributing it, so it cannot be told from the event stream whether the Association handler refused at all or some other resource of the stack failed.

Why: DescribeStackEvents is the only way a client (console, CDK/CLI `deploy`, CI) learns why a deployment rolled back. With the CREATE_FAILED row missing, a rolled-back stack is indistinguishable from an unexplained one: automation that greps the events for the failed logical id and its reason finds nothing, retries blindly, and the actual refusal (an association role whose trust policy names another account) is never surfaced to the operator.

Fix: the cloudformation service crate's stack-provisioning engine — the path that marks a resource failed and transitions the stack into rollback must append a StackEvent (LogicalResourceId, PhysicalResourceId, ResourceType, ResourceStatus=CREATE_FAILED, ResourceStatusReason=the handler-wrapped message, ClientRequestToken) before the ROLLBACK_IN_PROGRESS transition, and the AWS::DevOpsAgent::Association resource provider must surface the DevOps Agent STS role-validation refusal as that handler reason (`Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: GeneralServiceException)`) rather than failing the stack silently.

Traces: cloudformation__devops-agent.deploy-devopsagent-association-untrusted-role-rejected-and-rolled-back (fails at the Association CREATE_FAILED lookup, after the stack has already settled at ROLLBACK_COMPLETE).

## Evidence
Expected (AWS): DescribeStackEvents for the rolled-back stack contains exactly one row with LogicalResourceId="Association", ResourceStatus="CREATE_FAILED" and ResourceStatusReason = 'Resource handler returned message: "Error occurred during operation \'AWS::DevOpsAgent::Association: Invalid STS role configuration for session monitorVerificationAssociationRoleSession. Verify the role\'s trust policy. (Service: DevOpsAgent, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)\'." (RequestToken: <uuid>, HandlerErrorCode: GeneralServiceException)'.

Actual (emulator): the stack reaches ROLLBACK_COMPLETE (that assertion passes) but the event list holds no CREATE_FAILED row for "Association":
  File "check_cloudformation__devops_agent_deploy_devopsagent_association_untrusted_role_rejected_and_rolled_back.py", line 138, in failed_reason
    assert len(rows) == 1, f"expected one {status} row for {logical_id}, got {rows!r}"
  AssertionError: expected one CREATE_FAILED row for Association, got []

So no resource-level failure status and no ResourceStatusReason is published for the resource that caused the rollback.

## Steps to Reproduce
1. CreateStack with Capabilities=["CAPABILITY_NAMED_IAM"] over a template holding: an AWS::DevOpsAgent::AgentSpace ("Space"), an AWS::IAM::Role ("AssocRole") whose trust policy allows aidevops.amazonaws.com to sts:AssumeRole only when aws:SourceAccount equals an account OTHER than the caller's (e.g. 111122223333), and an AWS::DevOpsAgent::Association ("Association") with AgentSpaceId={Ref Space}, ServiceId="aws", Configuration.Aws={AccountId: {Ref AWS::AccountId}, AccountType: "monitor", AssumableRoleArn: {Fn::GetAtt AssocRole.Arn}}.
2. Poll DescribeStacks(StackName=<StackId>) until a terminal status — it reports ROLLBACK_COMPLETE.
3. Page DescribeStackEvents(StackName=<StackId>) and select the rows with LogicalResourceId=="Association" and ResourceStatus=="CREATE_FAILED".
4. Observe the selection is empty: no CREATE_FAILED event and no ResourceStatusReason explains the rollback. AWS returns exactly one such row carrying the handler reason above.
