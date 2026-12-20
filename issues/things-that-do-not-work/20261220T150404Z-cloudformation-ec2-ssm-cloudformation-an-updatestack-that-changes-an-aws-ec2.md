Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__ssm.deploy-ec2-3-instance-type-update-reboots-in-place-tags-do-not-drift-tracks-out-of-band-ingress
Issue-Key: cloudformation__ec2__ssm.deploy-ec2-3-instance-type-update-reboots-in-place-tags-do-not-drift-tracks-out-of-band-ingress|run#21|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b

# cloudformation: an UpdateStack that changes an AWS::EC2::Instance property in place fails the resource with a 'NotImplemented' reason and rolls the whole stack back (1 cause)

> _Note: this issue was identified against the code base at commit `0467b0c3c30b7089ae1d48ff49d998b15ffe0e4b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
One net-new root cause: the AWS::EC2::Instance resource provider has no update handler at all.

Cause 1 of 1: a stack update that changes an existing AWS::EC2::Instance's InstanceType is refused by the resource provider instead of being applied.
AWS: InstanceType is an updatable (non-create-only) property of AWS::EC2::Instance. CloudFormation applies such a change to the SAME instance — it stops the instance, calls ModifyInstanceAttribute for the new instance type and starts it again — so the resource row reaches UPDATE_COMPLETE with the same PhysicalResourceId, the stack reaches UPDATE_COMPLETE, and the instance's tags and other properties are untouched (no drift). Recorded behavior only for the exact event sequence; the EC2 model (services/service-com-amazonaws-ec2-amazonec2) provides ModifyInstanceAttribute/StopInstances/StartInstances, the calls that update requires, so nothing in the model makes this change unsupportable.
Emulator: the Instance resource row goes UPDATE_FAILED with ResourceStatusReason 'NotImplemented: this emulator does not change the properties of an existing AWS::EC2::Instance in place; the resource was left as it is.', and the stack ends UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE. The reason text is also not a shape CloudFormation ever emits: a real resource-handler failure reason is 'Resource handler returned message: "<message>" (RequestToken: <token>, HandlerErrorCode: <code>)', so the bare 'NotImplemented: ...' string is itself divergent on top of the missing behavior.
Why: every CloudFormation-managed EC2 fleet is resized by a stack update. A caller gets a rolled-back stack for a change AWS applies in place, so no stack containing an instance can ever be re-deployed with a new instance type; the template and the live estate permanently diverge, and anything chained behind that update (tag propagation, drift checks, out-of-band-change tracking — all of which this check goes on to assert) is unreachable.
Fix: the AWS::EC2::Instance resource provider's update handler in the CloudFormation provisioning layer — it must classify InstanceType as an in-place-updatable property and perform stop / ModifyInstanceAttribute / start against the existing instance id rather than returning a not-implemented refusal; and any failure it does raise must be wrapped in the standard 'Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)' reason format.
Traces: cloudformation__ec2__ssm.deploy-ec2-3-instance-type-update-reboots-in-place-tags-do-not-drift-tracks-out-of-band-ingress.

## Evidence
Check cloudformation__ec2__ssm.deploy-ec2-3-instance-type-update-reboots-in-place-tags-do-not-drift-tracks-out-of-band-ingress, [mismatch].
The check deploys a stack with an instance at _FROM_TYPE = 't3.micro' and then updates the template to _TO_TYPE = 't3.small'.
Expected (check line 88): the updated stack settles 'UPDATE_COMPLETE'.
Got: 'UPDATE_ROLLBACK_COMPLETE', with the decisive resource rows [('Instance', 'UPDATE_FAILED', 'NotImplemented: this emulator does not change the properties of an existing AWS::EC2::Instance in place; the resource was left as it is.')].
So the create path works and only the update path is refused. The instance id, stack id and the two instance types are per-run/request values; the requirement is that an updatable Instance property change is applied in place and the stack reaches UPDATE_COMPLETE, and that any handler failure reason is rendered in CloudFormation's 'Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)' form.
No existing open issue covers AWS::EC2::Instance in-place updates (the nearest in-place issues are 20261112T113237Z (AWS::Logs::LogStream), 20261117T121318Z (AWS::ECS::CapacityProvider), 20261123T115828Z (AWS::SQS::Queue) and 20261217T040416Z (AWS::XRay::*)); the open cloudformation__ec2__ssm issues concern SSM Run Command and SendCommand wording, not the Instance update handler.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::EC2::Instance whose InstanceType is 't3.micro' (plus the VPC/subnet/security-group it needs) and wait for CREATE_COMPLETE.
2. UpdateStack with the same template but InstanceType 't3.small'.
3. Wait for the stack to settle and read DescribeStackEvents.
4. Observe the Instance row UPDATE_FAILED with reason 'NotImplemented: this emulator does not change the properties of an existing AWS::EC2::Instance in place; the resource was left as it is.' and the stack ending UPDATE_ROLLBACK_COMPLETE, where AWS stops/modifies/starts the same instance and reaches UPDATE_COMPLETE.
5. Re-replay cloudformation__ec2__ssm.deploy-ec2-3-instance-type-update-reboots-in-place-tags-do-not-drift-tracks-out-of-band-ingress to confirm.
