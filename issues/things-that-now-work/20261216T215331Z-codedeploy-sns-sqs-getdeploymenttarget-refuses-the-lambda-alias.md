Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__sns__sqs.stopped-lambda-deployment-notifies-only-the-stop-trigger-and-holds-the-canary
Issue-Key: codedeploy|GetDeploymentTarget|DeploymentTargetDoesNotExistException
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# codedeploy__sns__sqs: GetDeploymentTarget refuses the Lambda alias target of its own deployment with DeploymentTargetDoesNotExistException

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeploymentTarget

## Description
Cause 1 of 1 — a Lambda deployment's own target is not registered as a deployment target.
AWS: CreateDeployment for a Lambda compute-platform application registers the function alias as a deployment target; GetDeploymentTarget(deploymentId=<that deployment>, targetId=<the alias target id>) returns that target with its LambdaTarget details (including the canary traffic weights), for the whole life of the deployment and after it is stopped.
Emulator: the call is refused with DeploymentTargetDoesNotExistException and the message 'The target <function alias ARN> is not part of deployment <deployment id>' — the deployment it was just created under does not know its own target. (Fixed text is the sentence; the ARN and deployment id come from the request.)
Why: the client cannot read the state of the deployment it created — the canary weight, the target's lifecycle events and the stop behaviour are all unreachable, so a deployment-progress poller errors out instead of reporting progress.
Fix: deployment-target registration in the CodeDeploy CreateDeployment path for the Lambda compute platform, and the lookup in the GetDeploymentTarget handler.
Traces: codedeploy__sns__sqs.stopped-lambda-deployment-notifies-only-the-stop-trigger-and-holds-the-canary.

## Evidence
botocore.errorfactory.DeploymentTargetDoesNotExistException: An error occurred (DeploymentTargetDoesNotExistException) when calling the GetDeploymentTarget operation: The target arn:aws:lambda:us-west-2:000000000000:function:<fn>:serving is not part of deployment d-7P83LQ41S — where AWS returns the deployment target of that very deployment.

## Steps to Reproduce
1. Create a Lambda function with an alias and a CodeDeploy application/deployment group on the Lambda compute platform with a canary configuration and a DeploymentStop trigger.
2. CreateDeployment with an AppSpec moving the alias, then call GetDeploymentTarget with the deployment id and the alias target id.
3. AWS returns the target; the emulator refuses DeploymentTargetDoesNotExistException.
