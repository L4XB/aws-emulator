Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__sagemaker.deploy-sagemaker-cfn-image-nonexistent-role-arn-rejected
Issue-Key: cloudformation__iam__sagemaker.deploy-sagemaker-cfn-image-nonexistent-role-arn-rejected|run#15|AssertionError|assert got == rejected, f"Image reason {got!r}, expected {rejected!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sagemaker#SageMaker
Issue-Commit: 3e4021e1fa60a5d386f5b1fe3c7bbc56e197e42e

# cloudformation: the AWS::SageMaker::Image CREATE_FAILED handler reason reports the assume-role failure instead of SageMaker's own "failed to create" operation message

> _Note: this issue was identified against the code base at commit `3e4021e1fa60a5d386f5b1fe3c7bbc56e197e42e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the resource-handler failure reason CloudFormation records for an AWS::SageMaker::Image whose ImageRoleArn names no role is not the message AWS reports.

AWS: recorded behavior only (the reason text is not in any model). When an AWS::SageMaker::Image resource fails to create because its ImageRoleArn names a role that does not exist, the stack rolls back (ROLLBACK_COMPLETE) and the Image resource's ResourceStatusReason is `Resource handler returned message: "Error occurred during operation 'AWS::SageMaker::Image [<image arn>] failed to create.'." (RequestToken: <token>, HandlerErrorCode: GeneralServiceException)`. The fixed text of the inner message is "Error occurred during operation '" + "<resource type> [<physical resource arn>] failed to create." + "'."; its only variable parts are the resource type and the image's own ARN (partition, region, account and image name taken from the request and the stack's environment). The HandlerErrorCode is GeneralServiceException.
Emulator: the stack does roll back, and the HandlerErrorCode is already GeneralServiceException, but the inner message is `Unable to assume role with RoleArn arn:aws:iam::<account>:role/<role name>` — it names the role the handler could not assume rather than the operation that failed, and it carries no image ARN at all.
Why: a client that parses the handler reason to identify WHICH resource failed (the ARN inside the message is the only place the physical id appears on a rolled-back create) gets a role ARN instead, so failure-triage tooling and any assertion on the handler message diverge; the wording also leaks the handler's internal assume-role step, which AWS does not report for this resource type.
Fix: the AWS::SageMaker::Image create handler's failure reporting in the CloudFormation resource-provider layer — emit the service's `Error occurred during operation '<type> [<arn>] failed to create.'.` message for a create failure of this type, keeping HandlerErrorCode GeneralServiceException. The rollback itself, the absence of the image from ListImages/DescribeImage and the NoSuchEntity on the missing role are already correct.
Failing check: cloudformation__iam__sagemaker.deploy-sagemaker-cfn-image-nonexistent-role-arn-rejected

## Evidence
Expected handler reason (message, HandlerErrorCode): ("Error occurred during operation 'AWS::SageMaker::Image [arn:aws:sagemaker:<region>:<account>:image/<name>] failed to create.'.", 'GeneralServiceException').
Got: ('Unable to assume role with RoleArn arn:aws:iam::<account>:role/sim2real-cfn-smimgneg-missing-role-<suffix>', 'GeneralServiceException').
The preceding assertions in the same check pass: the bad stack ends ROLLBACK_COMPLETE, so only the recorded reason text diverges.

## Steps to Reproduce
1. CreateStack with Capabilities=[CAPABILITY_NAMED_IAM] and a template holding an AWS::IAM::Role (trusting sagemaker.amazonaws.com) and an AWS::SageMaker::Image whose ImageRoleArn is `{"Fn::Sub": "arn:${AWS::Partition}:iam::${AWS::AccountId}:role/<a role name that does not exist>"}`.
2. Wait for the stack to reach ROLLBACK_COMPLETE.
3. Read the Image resource's CREATE_FAILED event and parse ResourceStatusReason with `^Resource handler returned message: "(?P<message>.*)" \(RequestToken: [0-9a-f-]+, HandlerErrorCode: (?P<code>[A-Za-z]+)\)$`; compare the message with "Error occurred during operation 'AWS::SageMaker::Image [<image arn>] failed to create.'.".
