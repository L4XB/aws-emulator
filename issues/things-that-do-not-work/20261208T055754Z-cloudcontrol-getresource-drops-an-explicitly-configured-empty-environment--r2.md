Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol.empty-vs-absent-property-distinguished
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrol.empty-vs-absent-property-distinguished|run#26|AssertionError|assert "Environment" in props_empty, (
Issue-Commit: ef38f86e1ad79d6059732bf97fed9b1ad647487c

# CloudControl GetResource drops an explicitly-configured empty Environment block for AWS::Lambda::Function (empty vs. absent property not distinguished)

> _Note: this issue was identified against the code base at commit `ef38f86e1ad79d6059732bf97fed9b1ad647487c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
Cause 1 of 1: Cloud Control's GetResource projection of AWS::Lambda::Function collapses an explicitly-configured-but-empty `Environment` property into "not configured", so a client cannot tell an empty block from an absent one.

AWS: Lambda models the configuration property `Environment` (Smithy: com.amazonaws.lambda#Environment, a structure whose single member `Variables` targets the EnvironmentVariables map, sensitive; the read side is com.amazonaws.lambda#EnvironmentResponse with members `Variables` and `Error`). Neither shape constrains `Variables` to be non-empty and neither carries a default, so `Environment: {"Variables": {}}` supplied on create is a configured value, distinct from omitting `Environment` altogether. Recorded behavior: a function created through Cloud Control with DesiredState containing `"Environment": {"Variables": {}}` is reported by GetResource with an `Environment` key present in the ResourceDescription.Properties JSON whose `Variables` is `{}`, while a function created with no `Environment` at all is reported with no `Environment` key at all. The call succeeds in both cases (HTTP 200, no error code); the divergence is purely in the serialized Properties document, not in a status or error.

Emulator: for the function created with the explicit empty block, GetResource(TypeName="AWS::Lambda::Function", Identifier=<function name>) returns 200 and a Properties document with NO `Environment` member at all. The replayed document contained only FunctionName, Arn, Role, Handler, Description, Runtime, PackageType, MemorySize, Timeout, Architectures, TracingConfig, EphemeralStorage, LoggingConfig, SnapStartResponse, Tags and Code — i.e. the emulator renders the explicit-empty case byte-identically to the never-configured case. (The generated function name, account id, ARN and region in that document are per-run values, not part of the requirement; the requirement is the presence of the `Environment` key with `Variables == {}`.)

Why: a client that round-trips a resource through Cloud Control — drift detection, a CloudFormation/CDK diff, or any read-modify-write that re-submits the Properties it just read — sees `Environment` as unset and will either re-add it (a spurious diff on every reconcile) or silently drop the configured empty block on the next update. The empty-vs-absent distinction is the only signal that the property is under management, so erasing it makes every such reconcile loop non-idempotent against the emulator while it converges against AWS.

Fix: the Cloud Control resource-type projection for AWS::Lambda::Function — the code that builds ResourceDescription.Properties for GetResource from the underlying Lambda function state — must preserve an `Environment` structure that was present in the create/update DesiredState even when its `Variables` map is empty, instead of omitting any structure whose map members are empty. That requires the Lambda-side function state to record `Environment` as an Option/present-flag distinct from an empty map (so a stored `Some({})` is not normalized to `None` at write time), and the serializer to emit a present-but-empty structure rather than skipping it. Absent-on-create must keep emitting no `Environment` key, which the same check already asserts.

Traces: cloudcontrol.empty-vs-absent-property-distinguished.

Related (not covering this): the open issue 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are.md concerns DesiredState/PatchDocument schema validation and refusals; this is a successful read whose serialized representation is lossy, and it is not in that issue's replay key list.

## Evidence
Check cloudcontrol.empty-vs-absent-property-distinguished, verdict mismatch.

Expected (AWS): after CreateResource(TypeName="AWS::Lambda::Function", DesiredState={... "Environment": {"Variables": {}} ...}) reaches OperationStatus SUCCESS, GetResource for that identifier returns ResourceDescription.Properties containing an `Environment` member with `Variables` equal to `{}`; the sibling function created WITHOUT `Environment` returns Properties with no `Environment` member.

Actual (emulator): the assertion `"Environment" in props_empty` failed. Properties returned for the explicit-empty function were:
{'FunctionName': 'sim2real-behav-envempty-<suffix>', 'Arn': 'arn:aws:lambda:<region>:<account>:function:sim2real-behav-envempty-<suffix>', 'Role': 'arn:aws:iam::<account>:role/sim2real-behav-role-<suffix>', 'Handler': 'index.handler', 'Description': '', 'Runtime': 'python3.12', 'PackageType': 'Zip', 'MemorySize': 128, 'Timeout': 3, 'Architectures': ['x86_64'], 'TracingConfig': {'Mode': 'PassThrough'}, 'EphemeralStorage': {'Size': 512}, 'LoggingConfig': {'LogFormat': 'Text', 'LogGroup': '/aws/lambda/<function-name>'}, 'SnapStartResponse': {'ApplyOn': 'None', 'OptimizationStatus': 'Off'}, 'Tags': [{'Key': 'sim2real:managed', 'Value': 'true'}], 'Code': {}}
— no `Environment` key. Status was 200 with no error code, so the divergence is in the Properties serialization only.

Model citation: Smithy com.amazonaws.lambda#Environment.Variables -> EnvironmentVariables (map, sensitive, no length>=1 constraint, no default); com.amazonaws.lambda#EnvironmentResponse.{Variables,Error}. Nothing in the model licenses normalizing a present empty map to an absent structure.

## Steps to Reproduce
1. Create an IAM role assumable by lambda.amazonaws.com (CreateRole with a lambda.amazonaws.com sts:AssumeRole trust policy) and note its Arn.
2. CreateResource(TypeName="AWS::Lambda::Function", DesiredState=json of {FunctionName: <name-A>, Runtime: "python3.12", Handler: "index.handler", Role: <role arn>, Code: {ZipFile: <base64 zip>}, Environment: {"Variables": {}}, Tags: [...]}) and poll GetResourceRequestStatus until OperationStatus == SUCCESS; record Identifier.
3. CreateResource the same way for <name-B> but with NO `Environment` member at all; poll to SUCCESS and record its Identifier.
4. GetResource(TypeName="AWS::Lambda::Function", Identifier=<identifier A>) and json-parse ResourceDescription.Properties.
   Expected: an `Environment` member is present and `Environment.Variables == {}`.
   Actual: no `Environment` member at all.
5. GetResource for <identifier B> and json-parse Properties: `Environment` must be absent (this half already matches).
