Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-agent-space-lifecycle
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-agent-space-lifecycle securityagent-agent-space-target-domain-association securityagent-artifact-batch-and-error-paths securityagent-artifact-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources
Issue-Key: securityagent|BatchGetAgentSpaces|2xx->2xx|$.agentInstances[*].awsResources
Issue-Key: securityagent|BatchGetAgentSpaces|2xx->2xx|$.agentSpaces[*].awsResources
Issue-Key: securityagent|UpdateAgentSpace|2xx->2xx|$.awsResources
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: ffddfbcc0a4a5d380b93e9daa3401b6e810af242

# securityagent agent-space responses serialize a non-modeled awsResources object where AWS omits it

> _Note: this issue was identified against the code base at commit `ffddfbcc0a4a5d380b93e9daa3401b6e810af242`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgentSpace

## Description
The emulator's agent-space serializer always materializes the optional `awsResources` member, and the object it materializes is not the modeled `AWSResources` shape. Three operations share the one defect; each must be closed before this issue is submitted.

Cause 1 of 3: CreateAgentSpace (fixture securityagent-agent-space-lifecycle, step setup#1)
  AWS: `awsResources` is an OPTIONAL member of CreateAgentSpaceOutput (Smithy: CreateAgentSpace.output.awsResources -> AWSResources, not @required). When the request supplies no AWS resources, the recorded 200 response omits the member entirely rather than emitting an empty container. Smithy: AWSResources has exactly six members - `vpcs` (VpcConfigs), `logGroups` (LogGroupArns), `s3Buckets` (S3BucketArns), `secretArns` (SecretArns), `lambdaFunctionArns` (LambdaFunctionArns), `iamRoles` (IamRoles).
  Emulator: returns HTTP 200 with `awsResources` present and set to an object carrying nine keys - `vpcs`, `logGroups`, `s3Buckets`, `secretArns`, `lambdaFunctionArns`, `logGroupArns`, `s3BucketArns`, `secretIds`, `lambdaFunctionNames` - each an empty list. Four of those keys (`logGroupArns`, `s3BucketArns`, `secretIds`, `lambdaFunctionNames`) do not exist on the AWSResources shape at all, and the one modeled member `iamRoles` is absent.
  Why: a client that tests `awsResources` for presence to decide whether an agent space has any attached AWS resources concludes it does, because the member is present; and a client that round-trips the returned structure back into UpdateAgentSpace sends members the real service does not model, so the call that succeeds against the emulator is rejected against AWS. Code generated from the model also never sees `iamRoles`, so attached IAM roles are invisible.
  Fix: the CreateAgentSpace response serializer / the agent-space-to-wire projection in the securityagent service crate - omit `awsResources` when the agent space has no AWS resources, and when it does, serialize exactly the six modeled members.
  Traces: securityagent-agent-space-lifecycle#setup#1 (cluster also covers securityagent-agent-space-target-domain-association#setup#2, securityagent-artifact-batch-and-error-paths#task#1, securityagent-artifact-lifecycle#setup#1).

Cause 2 of 3: BatchGetAgentSpaces (fixture securityagent-agent-space-lifecycle, step task#3)
  AWS: Smithy: BatchGetAgentSpaces.output.agentSpaces -> AgentSpaceList, whose members carry the same optional `awsResources` -> AWSResources. The recorded 200 response omits `awsResources` on every returned agent space and on every returned agent instance that has no AWS resources attached.
  Emulator: returns HTTP 200 but emits the same nine-key empty object at `$.agentSpaces[0].awsResources` AND at `$.agentInstances[0].awsResources`, so the defect is in the shared projection, not in one handler.
  Why: as above, and on a batch read it is amplified - every element of the list reports resources it does not have.
  Fix: same shared agent-space/agent-instance projection used by the BatchGetAgentSpaces handler.
  Traces: securityagent-agent-space-lifecycle#task#3 (cluster also covers securityagent-agent-space-lifecycle#task#5, securityagent-agent-space-target-domain-association#task#3).

Cause 3 of 3: UpdateAgentSpace (fixture securityagent-agent-space-lifecycle, step task#4)
  AWS: Smithy: UpdateAgentSpace.output.awsResources -> AWSResources, optional. An update that does not set AWS resources returns 200 with the member omitted.
  Emulator: returns HTTP 200 with `$.awsResources` set to the same nine-key empty object.
  Why: a client reading back the result of an update cannot distinguish "no AWS resources" from "AWS resources present but empty", and sees four unmodeled keys.
  Fix: the UpdateAgentSpace response serializer / the same shared projection.
  Traces: securityagent-agent-space-lifecycle#task#4 (cluster also covers securityagent-agent-space-target-domain-association#task#4).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator.

Cause 1 - CreateAgentSpace, securityagent-agent-space-lifecycle#setup#1: expected status 200, actual 200; body diff `$.awsResources: type_mismatch (expected None, got {'vpcs': [], 'logGroups': [], 's3Buckets': [], 'secretArns': [], 'lambdaFunctionArns': [], 'logGroupArns': [], 's3BucketArns': [], 'secretIds': [], 'lambdaFunctionNames': []})`. 4 steps affected.

Cause 2 - BatchGetAgentSpaces, securityagent-agent-space-lifecycle#task#3: expected 200, actual 200; body diff `$.agentInstances[0].awsResources: type_mismatch (expected None, got {...same nine empty lists...})` and `$.agentSpaces[0].awsResources: type_mismatch (expected None, got {...same nine empty lists...})`. 3 steps affected.

Cause 3 - UpdateAgentSpace, securityagent-agent-space-lifecycle#task#4: expected 200, actual 200; body diff `$.awsResources: type_mismatch (expected None, got {...same nine empty lists...})`. 2 steps affected.

Model evidence: smithy_query shape AWSResources -> members {vpcs, logGroups, s3Buckets, secretArns, lambdaFunctionArns, iamRoles}. The keys logGroupArns, s3BucketArns, secretIds and lambdaFunctionNames emitted by the emulator are not members of that shape; iamRoles is a member and is not emitted. smithy_query operation CreateAgentSpace/UpdateAgentSpace/BatchGetAgentSpaces confirms awsResources is optional on every one of those outputs.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `securityagent-agent-space-lifecycle`.
2. Step setup#1 calls POST /CreateAgentSpace with no awsResources in the request; observe the 200 body contains an `awsResources` object of nine empty lists instead of omitting the member.
3. Step task#3 calls POST /BatchGetAgentSpaces for that agent space; observe `agentSpaces[0].awsResources` and `agentInstances[0].awsResources` carry the same nine-key empty object.
4. Step task#4 calls POST /UpdateAgentSpace without awsResources; observe `$.awsResources` is again emitted.
5. Compare each against the recorded AWS response, which omits the member.
