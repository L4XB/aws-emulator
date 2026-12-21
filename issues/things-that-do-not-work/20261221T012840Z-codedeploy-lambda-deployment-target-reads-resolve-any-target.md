Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.lambda-batch-get-deployment-targets-returns-only-known-ids codedeploy.lambda-deployment-target-bare-function-name-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.lambda-batch-get-deployment-targets-returns-only-known-ids|run#34|AssertionError|assert alone == [], f"an id that is no target answered {alone!r}"
Issue-Key: codedeploy.lambda-deployment-target-bare-function-name-rejected|_error#31|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Commit: e3b9b254ef613686d82454b4adaba7ea4546cf09

# CodeDeploy Lambda deployment-target reads resolve ANY target id to the deployment's sole target: BatchGetDeploymentTargets answers a foreign alias id, and GetDeploymentTarget serves a bare function name instead of refusing it (2 causes)

> _Note: this issue was identified against the code base at commit `e3b9b254ef613686d82454b4adaba7ea4546cf09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetDeploymentTargets

## Description
This bundle has 2 net-new root causes in the codedeploy service, both on the Lambda deployment-target read surface. Both must be closed before submitting. They share one symptom — the target-id supplied by the caller is not actually used to resolve or validate anything, so the deployment's one LambdaTarget is returned for whatever id is asked — but they are two separate gates in two handlers.

SHARED AWS GROUNDING. Smithy services/service-com-amazonaws-codedeploy-codedeploy-20141006/smithy-model/com-amazonaws-codedeploy-codedeploy-20141006.json (com.amazonaws.codedeploy#CodeDeploy_20141006). BatchGetDeploymentTargets(deploymentId @required, targetIds @required TargetIdList) -> deploymentTargets: DeploymentTargetList. GetDeploymentTarget(deploymentId @required, targetId @required) -> deploymentTarget, binding among others DeploymentTargetDoesNotExistException and InvalidInstanceNameException (errorKind client, httpError 400). For a Lambda deployment a target id is '<function-name>:<alias-name>'.

Cause 1 of 2 — BatchGetDeploymentTargets returns a LambdaTarget for a target id that is NOT a target of the deployment.
AWS: BatchGetDeploymentTargets answers only the ids that ARE targets of the named deployment; an alias of the same function that the deployment never shifted is simply absent from deploymentTargets (the call succeeds, the unknown id is left out, it is not refused). With a known and an unknown id the answer contains exactly the known target; with only the unknown id the answer is an empty deploymentTargets list. Recorded behavior only for the omit-vs-refuse choice — the model only says the output is a list, and the recording shows the unknown id dropped and HTTP 200.
Emulator: for targetIds=['<fn>:live','<fn>:untouched'] and for targetIds=['<fn>:untouched'] alike it returns the deployment's single LambdaTarget with targetId '<fn>:live' (and its full lifecycleEvents/lambdaFunctionInfo). The requested id is never compared with the deployment's targets, so a foreign id is answered with another target's data.
Why: a client that batch-reads a set of candidate ids to learn WHICH of them this deployment touched gets every id reported as touched, and the targetId it reads back does not match the id it asked about — so per-id bookkeeping (mapping an answer back to the requested id) silently attributes one target's status to an alias the deployment never shifted.
Fix: the BatchGetDeploymentTargets handler's target resolution — look each requested targetId up in the deployment's target set and emit only the matches, omitting ids that are not targets, instead of returning the deployment's target unconditionally.
Traces: codedeploy.lambda-batch-get-deployment-targets-returns-only-known-ids.

Cause 2 of 2 — GetDeploymentTarget accepts a MALFORMED Lambda target id (a bare function name, no ':<alias>') and serves a target instead of refusing it.
AWS: for a Lambda deployment the target id must have the form '<function-name>:<alias-name>'; a bare function name fails that shape check and is refused HTTP 400 with __type InvalidInstanceNameException and the message 'Invalid id <targetId> for Lambda deployment, valid Id should be in format <function-name>:<alias-name>'. Fixed text: 'Invalid id ' and ' for Lambda deployment, valid Id should be in format <function-name>:<alias-name>'; the single variable part is the targetId copied verbatim from the request. The alias-qualified id of the same function is served normally (200, LambdaTarget).
Emulator: HTTP 200 with the full deploymentTarget for the bare function name — deploymentTargetType 'LambdaTarget', lambdaTarget.targetId '<fn>:live', targetArn 'arn:aws:lambda:<region>:<account>:function:<fn>:live', status 'Succeeded'. No refusal at all: the format gate is absent and the bare name is resolved to the deployment's target.
Why: a request AWS rejects is accepted, so a client never learns its id is mis-shaped; worse, it receives data for '<fn>:live' while having asked about '<fn>', and a negative test for InvalidInstanceNameException passes against the emulator and fails against AWS.
Fix: the GetDeploymentTarget handler's target-id resolution for Lambda deployments — apply the '<function-name>:<alias-name>' shape check BEFORE lookup and raise InvalidInstanceNameException with the message above, falling through to DeploymentTargetDoesNotExistException only for correctly shaped ids that the deployment does not contain.
NOTE on an open issue that does NOT cover this: 20261218T071012Z-codedeploy-lambda-deployment-target-reads-empty-targetids-message.md names this same check in its trace ids, but it describes the handler REFUSING with the wrong class (400 DeploymentTargetDoesNotExistException, 'The target <functionArn> is not part of deployment <deploymentId>'). The emulator no longer refuses at all — it now answers 200 with a target — so the behavior that issue describes is not the behavior replayed here, and the replay no longer matches its recorded key. Fixing that issue's wording cause alone leaves this call served.
Traces: codedeploy.lambda-deployment-target-bare-function-name-rejected.

## Evidence
Replayed the behavioral suite (simparity-behavioral-aws-v1) against the booted emulator: 186/235 passed; service codedeploy 165/187 with 22 failures, of which these two are the only ones neither already filed nor marked OWNED by an open issue.

Cause 1 (codedeploy.lambda-batch-get-deployment-targets-returns-only-known-ids): after a Succeeded Lambda deployment that shifted alias 'live' from version 1 to version 2, BatchGetDeploymentTargets(deploymentId=<d>, targetIds=['<fn>:untouched']) — an alias the deployment never shifted — returned HTTP 200 with one element. AssertionError: "an id that is no target answered [{'deploymentTargetType': 'LambdaTarget', 'lambdaTarget': {'deploymentId': 'd-X9RWQ8ZB3', 'targetId': 'sim2real-cdki-fn-d7068a6e6691:live', 'targetArn': 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-cdki-fn-d7068a6e6691:live', 'status': 'Succeeded', ... 'lambdaFunctionInfo': {'functionName': 'sim2real-cdki-fn-d7068a6e6691', 'functionAlias': 'live', 'currentVersion': '1', 'targetVersion': '2', 'targetVersionWeight': 1.0}}}]" — expected []. The function name, deployment id, account and timestamps are per-run values; the requirement is that an id which is not a target of the deployment is absent from deploymentTargets.

Cause 2 (codedeploy.lambda-deployment-target-bare-function-name-rejected): on the same kind of Succeeded Lambda deployment, GetDeploymentTarget(deploymentId=<d>, targetId='<functionName>') (no ':live' suffix) returned HTTP 200. AssertionError: "expected a refusal, but the call returned {'deploymentTarget': {'deploymentTargetType': 'LambdaTarget', 'lambdaTarget': {'deploymentId': 'd-96RC7V63H', 'targetId': 'sim2real-cdbn-fn-6cfd32e9e565:live', 'targetArn': 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-cdbn-fn-6cfd32e9e565:live', 'status': 'Succeeded', ...}}, 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}". Expected 400 ('InvalidInstanceNameException', 'Invalid id <functionName> for Lambda deployment, valid Id should be in format <function-name>:<alias-name>') — the function name is the only value taken from the request, the rest of the sentence is fixed. The immediately preceding GetDeploymentTarget with '<functionName>:live' returned the LambdaTarget correctly, so only the shape gate is missing.

## Steps to Reproduce
1. Boot the emulator and point AWS SDK/CLI clients for codedeploy, lambda and iam at it.
2. Create an IAM execution role for lambda.amazonaws.com and a service role for codedeploy.amazonaws.com allowing lambda:GetAlias/UpdateAlias/GetFunction/GetFunctionConfiguration on the function and its qualifiers.
3. Create a Lambda function (python3.12), publish version 1, update its code, publish version 2, and create alias 'live' on version 1.
4. CreateApplication(computePlatform='Lambda') and CreateDeploymentGroup(deploymentConfigName='CodeDeployDefault.LambdaAllAtOnce', deploymentStyle={deploymentType:'BLUE_GREEN', deploymentOption:'WITH_TRAFFIC_CONTROL'}).
5. CreateDeployment with an AppSpec shifting alias 'live' from version 1 to 2; wait for status 'Succeeded'.
6. Cause 1: BatchGetDeploymentTargets(deploymentId=<d>, targetIds=['<fn>:live','<fn>:untouched']) -> expect exactly one element whose lambdaTarget.targetId is '<fn>:live'. Then BatchGetDeploymentTargets(deploymentId=<d>, targetIds=['<fn>:untouched']) -> expect HTTP 200 with deploymentTargets == []; observe the '<fn>:live' LambdaTarget returned instead.
7. Cause 2: GetDeploymentTarget(deploymentId=<d>, targetId='<fn>') with NO ':<alias>' suffix -> expect 400 InvalidInstanceNameException with 'Invalid id <fn> for Lambda deployment, valid Id should be in format <function-name>:<alias-name>'; observe HTTP 200 with the '<fn>:live' LambdaTarget. GetDeploymentTarget(deploymentId=<d>, targetId='<fn>:live') must keep returning the target.
8. Re-replay the checks in trace_ids.
