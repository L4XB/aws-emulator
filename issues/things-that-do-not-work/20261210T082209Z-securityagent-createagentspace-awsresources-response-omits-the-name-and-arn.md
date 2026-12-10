Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-lifecycle
Issue-Step: setup#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-lifecycle securityagent-threat-model-lifecycle securityagent-threat-model-batch-delete securityagent-threat-model-job-lifecycle securityagent-threat-model-job-tasks
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.lambdaFunctionArns
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.lambdaFunctionNames
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.logGroupArns
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.logGroups
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.s3BucketArns
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.s3Buckets[*]
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.secretArns
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.secretIds
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.vpcs
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.s3Buckets
Issue-Key: securityagent|CreateAgentSpace|2xx->2xx|$.awsResources.logGroups[*]
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 62eca8dcef7fea96f11ee35ffba50018c05ec9f4

# CreateAgentSpace awsResources response omits the name and ARN companion lists

> _Note: this issue was identified against the code base at commit `62eca8dcef7fea96f11ee35ffba50018c05ec9f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgentSpace

## Description
THREE causes, all in the awsResources structure CreateAgentSpace returns. All three must be closed.

Cause 1 of 3: the resource lists that hold no members are omitted entirely instead of being serialized as empty lists.
AWS: Smithy: CreateAgentSpaceOutput.awsResources targets AWSResources, a structure of list members (vpcs, logGroups, s3Buckets, secretArns, lambdaFunctionArns, iamRoles). Recorded behavior: the service always materializes its resource lists in the response, emitting [] for every category the agent space has no resources in — the recordings show vpcs, logGroups, logGroupArns, s3Buckets, s3BucketArns, secretIds, secretArns, lambdaFunctionNames and lambdaFunctionArns all present, each either populated or [].
Emulator: emits only the categories the request supplied; every other list is absent from the JSON, so a client reads null where AWS gives an empty list.
Why: a client that iterates awsResources.<list> without a null guard faults on the emulator but works against AWS, and 'no resources of this kind' becomes indistinguishable from 'field not returned'.
Fix: the CreateAgentSpace output serializer for AWSResources (emit every list member, defaulting to empty).
Traces: securityagent-threat-model-batch-delete#setup#2 (every list expected [], all absent), securityagent-threat-lifecycle#setup#5, securityagent-threat-model-job-lifecycle#setup#6.

Cause 2 of 3: the name-form lists carry ARNs instead of bare resource names.
AWS: recorded behavior only (the model names these members but does not constrain their content). The recording shows awsResources.s3Buckets and awsResources.logGroups holding the BARE resource names — the S3 bucket name and the CloudWatch log-group name as supplied — not ARNs.
Emulator: puts the ARN form in those same lists: 'arn:aws:s3:::<bucket>' in s3Buckets and 'arn:aws:logs:<region>:<account>:log-group:<name>' in logGroups.
Why: a client that feeds awsResources.s3Buckets to an S3 call, or logGroups to a CloudWatch Logs call, passes an ARN where a name is required and the call fails; the bucket/log-group names in the examples are per-run values, the name-vs-ARN form is the requirement.
Fix: the CreateAgentSpace handler's normalization of the request's awsResources into stored state, and the serializer that projects the name lists.
Traces: securityagent-threat-lifecycle#setup#5 (s3Buckets[0] expected the bucket name, got its ARN), securityagent-threat-model-job-lifecycle#setup#6 (both logGroups[0] and s3Buckets[0]).

Cause 3 of 3: the ARN-form companion lists are never produced.
AWS: recorded behavior only. Alongside each name list the service returns the ARN list for the same resources: s3BucketArns ('arn:aws:s3:::<bucket>'), logGroupArns (the log-group ARN with a trailing ':*' wildcard, 'arn:aws:logs:<region>:<account>:log-group:<name>:*'), secretArns paired with secretIds, and lambdaFunctionArns paired with lambdaFunctionNames — so every resource category is addressable by both name and ARN.
Emulator: returns no s3BucketArns, logGroupArns, secretIds, secretArns, lambdaFunctionNames or lambdaFunctionArns member at all, even when the corresponding resource was supplied and appears in the name list.
Why: a client that builds IAM policy or cross-service references from the returned ARNs has nothing to read, and the ':*' suffixed log-group ARN form AWS supplies for policy use is lost.
Fix: the CreateAgentSpace output serializer / the state it derives ARNs from (derive and emit the ARN companion of each stored resource, including the log-group ':*' suffix).
Traces: securityagent-threat-model-job-lifecycle#setup#6 (logGroupArns and s3BucketArns expected, absent), securityagent-threat-lifecycle#setup#5, securityagent-threat-model-batch-delete#setup#2.

## Evidence
securityagent-threat-lifecycle#setup#5 (also securityagent-threat-model-lifecycle#setup#5), CreateAgentSpace, status 200 both sides: $.awsResources.vpcs / .logGroups / .logGroupArns / .s3BucketArns / .secretIds / .secretArns / .lambdaFunctionNames / .lambdaFunctionArns all expected present (mostly []), got None; $.awsResources.s3Buckets[0] expected the bare bucket name, got 'arn:aws:s3:::<bucket>'; s3BucketArns expected ['arn:aws:s3:::<bucket>'], got None.
securityagent-threat-model-batch-delete#setup#2: all nine lists (vpcs, logGroups, logGroupArns, s3Buckets, s3BucketArns, secretIds, secretArns, lambdaFunctionNames, lambdaFunctionArns) expected [], every one absent from the emulator's response.
securityagent-threat-model-job-lifecycle#setup#6 (also securityagent-threat-model-job-tasks#setup#6): $.awsResources.logGroups[0] expected the bare log-group name, got 'arn:aws:logs:<region>:<account>:log-group:<name>'; logGroupArns expected ['arn:aws:logs:<region>:<account>:log-group:<name>:*'], got None; s3Buckets[0] expected the bare bucket name, got its ARN; s3BucketArns expected the ARN list, got None; vpcs/secretIds/secretArns/lambdaFunctionNames/lambdaFunctionArns expected [], got None.

## Steps to Reproduce
1. Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator.
2. Cause 1: fixture securityagent-threat-model-batch-delete, step setup#2 — call CreateAgentSpace with no awsResources entries and inspect the returned awsResources: every list member should be present as [].
3. Causes 2+3: fixture securityagent-threat-model-job-lifecycle, step setup#6 — call CreateAgentSpace supplying an S3 bucket and a CloudWatch log group; check that s3Buckets/logGroups hold bare names and that s3BucketArns/logGroupArns hold the ARN forms (log-group ARN ending ':*').
4. Fixture securityagent-threat-lifecycle, step setup#5 — same check for the S3 bucket name/ARN split.
