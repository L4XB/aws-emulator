Issue-Source: trace-sweep-divergence
Issue-Trace: devicefarm-device-pool-compatibility-test-package-arn-length
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devicefarm-device-pool-compatibility-test-package-arn-length devicefarm-project-execution-role-arn-length devicefarm-test-grid-session-artifact-type-enum devicefarm-test-grid-vpc-security-group-count-bounds devicefarm-test-grid-vpc-security-group-id-pattern
Issue-Shape-Id: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Key: devicefarm|GetDevicePoolCompatibility|4xx->4xx|$.message
Issue-Key: devicefarm|CreateProject|4xx->4xx|$.message
Issue-Key: devicefarm|CreateProject|4xx->2xx|$.__type
Issue-Key: devicefarm|CreateProject|4xx->2xx|$.message
Issue-Key: devicefarm|CreateProject|4xx->2xx|status
Issue-Key: devicefarm|ListTestGridSessionArtifacts|4xx->4xx|$.message
Issue-Key: devicefarm|CreateTestGridProject|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Trace-Services: com.amazonaws.devicefarm#DeviceFarm_20150623
Issue-Commit: ae475343895a926b23f24f09b61ff58c4df3f742

# DeviceFarm request validation diverges from AWS: generic constraint messages, wrong value rendering, and a missing MaxSessionDuration check

> _Note: this issue was identified against the code base at commit `ae475343895a926b23f24f09b61ff58c4df3f742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevicePoolCompatibility

## Description
The Device Farm emulator rejects or accepts malformed input at the right HTTP status in most cases, but the body it produces for a rejected request is not the body AWS produces, and one AWS-side semantic check is not implemented at all. Five distinct causes, all in Device Farm request validation / error rendering. A fixer must close ALL FIVE before submitting.

Cause 1 of 5 — GetDevicePoolCompatibility: an ARN member that fails its ARN shape is reported with a generic Smithy constraint message instead of DeviceFarm's ARN-specific ArgumentException (fixture devicefarm-device-pool-compatibility-test-package-arn-length, step task#3).
AWS: Smithy: GetDevicePoolCompatibility.test -> ScheduleRunTest.testPackageArn targets AmazonResourceName, @length min 32 max 1011, @pattern ^arn:aws:devicefarm:.+$; modeled error ArgumentException (client, HTTP 400). Recorded behavior for the message text: AWS answers 400 with __type ArgumentException and message " Invalid arn <value>" — the fixed text is the literal " Invalid arn " (note the leading space) and the variable part is the offending ARN string copied verbatim out of the request. AWS does NOT emit a Smithy "N validation error(s) detected" envelope for Device Farm ARN members; it collapses every ARN defect (too short, bad prefix) into that one ArgumentException sentence.
Emulator: answers 400 with the right __type but the generic envelope "1 validation error detected: Value '<arn>' at 'test.testPackageArn' failed to satisfy constraint: Member must have length greater than or equal to 32".
Why: a client that matches or surfaces DeviceFarm's ARN rejection text (log scraping, retry/classification on " Invalid arn", test assertions) sees an unrecognized message, and a caller that passes a short-but-well-formed ARN is told about a length constraint AWS never mentions.
Fix: the GetDevicePoolCompatibility handler's input validation — ARN members must be checked by a DeviceFarm ARN validator that raises ArgumentException(" Invalid arn <value>"), ahead of (and instead of) the generic constraint-validation pass for those members.

Cause 2 of 5 — CreateProject: executionRoleArn defects get the same generic envelope, and get it twice (fixture devicefarm-project-execution-role-arn-length, step task#2).
AWS: Smithy: CreateProject.executionRoleArn targets AmazonRoleResourceName, @length min 20 max 2048, @pattern ^arn:aws:iam::[0-9]{12}:role/.+$; modeled error ArgumentException (client, HTTP 400). Recorded behavior: 400, __type ArgumentException, message " Invalid arn <value>" — fixed text " Invalid arn ", variable part the executionRoleArn value from the request. One sentence, regardless of how many constraints the value breaks.
Emulator: 400 with "2 validation errors detected: Value '<arn>' at 'executionRoleArn' failed to satisfy constraint: Member must have length greater than or equal to 20; Value '<arn>' at 'executionRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws:iam::[0-9]{12}:role/.+$" — i.e. it aggregates every violated constraint on the member and leaks the model's regex.
Why: clients get a message shape AWS never returns, and the internal pattern of the model is exposed as if it were API-documented text.
Fix: CreateProject's input validation — route executionRoleArn through the same DeviceFarm ARN validator as Cause 1 so a single ArgumentException is raised, not an aggregated constraint report.

Cause 3 of 5 — CreateProject: the role MaxSessionDuration check is missing, so an invalid project is created with 200 (fixture devicefarm-project-execution-role-arn-length, step task#5).
AWS: Smithy: CreateProject.defaultJobTimeoutMinutes (JobTimeoutMinutes) and CreateProject.executionRoleArn; modeled error ArgumentException (client, HTTP 400). Recorded behavior: when the requested job timeout exceeds the MaxSessionDuration of the IAM role named by executionRoleArn, AWS refuses the create with 400, __type ArgumentException and message "The value of JobTimeoutMinutes in your project or job exceeds the MaxSessionDuration set for role: <executionRoleArn>" — the fixed text is that whole sentence up to and including "set for role: ", and the only variable part is the executionRoleArn value taken from the request.
Emulator: returns HTTP 200 with a created Project and no __type / message at all; the semantic cross-check between the timeout and the role is simply absent.
Why: the emulator accepts a project configuration AWS rejects, so a client's negative test passes against the emulator and then fails in production, and subsequent steps in the fixture operate on a project that could not exist on AWS.
Fix: CreateProject's handler/validation — add the timeout-vs-role check after ARN validation, raising ArgumentException with that message; the role's session-duration limit belongs in the emulator's IAM-role state view that CreateProject consults.

Cause 4 of 5 — ListTestGridSessionArtifacts: the enum value set in the validation message is rendered in the wrong order (fixture devicefarm-test-grid-session-artifact-type-enum, step task#1).
AWS: Smithy: ListTestGridSessionArtifacts.type targets TestGridSessionArtifactCategory, an enum whose declaration order is VIDEO, LOG; modeled error ArgumentException (client, HTTP 400). Recorded behavior for the text: 400 with message "1 validation error detected: Value '<value>' at 'type' failed to satisfy constraint: Member must satisfy enum value set: [LOG, VIDEO]" — fixed text is the envelope plus the bracketed value set, the variable part is only the rejected value from the request. AWS enumerates the permitted values in a stable order that is NOT the model's declaration order (recording shows LOG before VIDEO).
Emulator: emits the same envelope but with "[VIDEO, LOG]", i.e. it prints the members in model-declaration order.
Why: the permitted-value list is part of the error message contract; a client (or test) comparing the message, or parsing the bracketed set to show the user the allowed values, gets text that never appears on AWS.
Fix: the shared enum-constraint message formatter used by the serializer — it must emit the value set in AWS's order for the enum rather than declaration order.

Cause 5 of 5 — CreateTestGridProject: an empty list member is rendered as an item count instead of as the list value (fixture devicefarm-test-grid-vpc-security-group-count-bounds, step task#1; same cluster also covers devicefarm-test-grid-vpc-security-group-id-pattern).
AWS: Smithy: CreateTestGridProject.vpcConfig -> TestGridVpcConfig.securityGroupIds is required, @length min 1 max 5 (subnetIds min 1 max 8); modeled error ArgumentException (client, HTTP 400). Recorded behavior for the text: 400 with message "1 validation error detected: Value '[]' at 'vpcConfig.securityGroupIds' failed to satisfy constraint: Member must have length greater than or equal to 1" — AWS renders the offending collection as its literal value (an empty list is '[]'), with the member path and the bound as the fixed parts and the value/bound taken from the request and the model.
Emulator: emits "Value '0 items' at 'vpcConfig.securityGroupIds' ...", substituting a count-of-items phrase for the value.
Why: the message no longer shows the value that was rejected, and does not match AWS for any client asserting on or displaying it; the same formatter is used for every list/collection constraint in the service, so the defect is service-wide, not specific to this field.
Fix: the collection-constraint message formatter in the validation/serializer layer — render the collection's value (e.g. '[]' for an empty list) in the 'Value ...' slot instead of an "N items" summary.

Note: the only other open Device Farm issue (20261109T130344Z-cloudformation-devicefarm-no-aws-devicefarm-resource-type-is) is about CloudFormation not registering AWS::DeviceFarm::* resource types and does not cover any of these causes.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — devicefarm-device-pool-compatibility-test-package-arn-length#task#3 (GetDevicePoolCompatibility), expected 400 / actual 400:
  expected $.message: " Invalid arn arn:aws:devicefarm:pppppppppppp"
  actual   $.message: "1 validation error detected: Value 'arn:aws:devicefarm:pppppppppppp' at 'test.testPackageArn' failed to satisfy constraint: Member must have length greater than or equal to 32"
  also affected: devicefarm-device-pool-compatibility-test-package-arn-length#task#6

Cause 2 — devicefarm-project-execution-role-arn-length#task#2 (CreateProject), expected 400 / actual 400:
  expected $.message: " Invalid arn arn:aws:iam::000000"
  actual   $.message: "2 validation errors detected: Value 'arn:aws:iam::000000' at 'executionRoleArn' failed to satisfy constraint: Member must have length greater than or equal to 20; Value 'arn:aws:iam::000000' at 'executionRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:aws:iam::[0-9]{12}:role/.+$"
  also affected: #task#3, #task#4

Cause 3 — devicefarm-project-execution-role-arn-length#task#5 (CreateProject), expected 400 / actual 200:
  expected $.__type: "ArgumentException"; actual: absent
  expected $.message: "The value of JobTimeoutMinutes in your project or job exceeds the MaxSessionDuration set for role: <executionRoleArn>" (recording uses a 12-zero account id and a long 'r...' role name); actual: absent — a Project was returned instead

Cause 4 — devicefarm-test-grid-session-artifact-type-enum#task#1 (ListTestGridSessionArtifacts), expected 400 / actual 400:
  expected $.message: "1 validation error detected: Value 'SCREENSHOT' at 'type' failed to satisfy constraint: Member must satisfy enum value set: [LOG, VIDEO]"
  actual   $.message: "... enum value set: [VIDEO, LOG]"
  also affected: #task#2

Cause 5 — devicefarm-test-grid-vpc-security-group-count-bounds#task#1 (CreateTestGridProject), expected 400 / actual 400:
  expected $.message: "1 validation error detected: Value '[]' at 'vpcConfig.securityGroupIds' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual   $.message: "1 validation error detected: Value '0 items' at 'vpcConfig.securityGroupIds' failed to satisfy constraint: Member must have length greater than or equal to 1"
  also affected: #task#2..#task#4 and devicefarm-test-grid-vpc-security-group-id-pattern#task#1..#task#3

Model facts cited (Smithy, com-amazonaws-devicefarm-devicefarm-20150623): ScheduleRunTest.testPackageArn -> AmazonResourceName @length 32..1011 @pattern ^arn:aws:devicefarm:.+$; CreateProject.executionRoleArn -> AmazonRoleResourceName @length 20..2048 @pattern ^arn:aws:iam::[0-9]{12}:role/.+$; TestGridSessionArtifactCategory values [VIDEO, LOG]; TestGridVpcConfig.securityGroupIds required @length 1..5; ArgumentException is a client error defaulting to HTTP 400 on all four operations.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: replay devicefarm-device-pool-compatibility-test-package-arn-length step task#3 — GetDevicePoolCompatibility with test.testPackageArn set to an ARN shorter than 32 chars; compare $.message to the expected " Invalid arn <value>".
4. Cause 2: replay devicefarm-project-execution-role-arn-length step task#2 — CreateProject with executionRoleArn that is both too short and non-matching; compare $.message.
5. Cause 3: replay devicefarm-project-execution-role-arn-length step task#5 — CreateProject with a job timeout above the execution role's MaxSessionDuration; expect 400 ArgumentException, observe 200 + Project.
6. Cause 4: replay devicefarm-test-grid-session-artifact-type-enum step task#1 — ListTestGridSessionArtifacts with type=SCREENSHOT; compare the bracketed enum value set in $.message.
7. Cause 5: replay devicefarm-test-grid-vpc-security-group-count-bounds step task#1 — CreateTestGridProject with vpcConfig.securityGroupIds = []; compare the 'Value ...' slot in $.message ('[]' vs '0 items'). The companion fixture devicefarm-test-grid-vpc-security-group-id-pattern exercises the same formatter.
