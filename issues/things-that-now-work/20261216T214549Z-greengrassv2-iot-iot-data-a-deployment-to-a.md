Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: greengrassv2__iot__iot-data.create-deployment-colon-thing-name-target-rejected greengrassv2__iot__iot-data.thing-deployment-delivered-through-managed-named-shadow greengrassv2__iot__iot-data.thing-deployment-published-to-managed-named-shadow greengrassv2__iot__iot-data.thing-group-deployment-writes-no-managed-shadow-for-member
Issue-Key: greengrassv2__iot__iot-data.create-deployment-colon-thing-name-target-rejected|_deploy_or_refusal#10|AssertionError|raise AssertionError(f"the deployment was expected to be refused but was created: {result!r}")
Issue-Key: greengrassv2__iot__iot-data.thing-deployment-delivered-through-managed-named-shadow|run#14|AssertionError|assert "iotJobId" not in created and "iotJobArn" not in created, (
Issue-Key: greengrassv2__iot__iot-data.thing-deployment-published-to-managed-named-shadow|_wait_for#18|Timeout|time.sleep(2)
Issue-Key: greengrassv2__iot__iot-data.thing-group-deployment-writes-no-managed-shadow-for-member|_wait_for#18|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Trace-Services: com.amazonaws.greengrassv2#GreengrassV2 com.amazonaws.iot#AWSIotService com.amazonaws.iotdataplane#IotMoonrakerService
Issue-Commit: e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1

# greengrassv2__iot__iot-data: a deployment to a THING target is delivered as an IoT job instead of through the AWSManagedGreengrassV2Deployment named shadow, and a colon-bearing thing targetArn is accepted instead of refused with ValidationException (2 causes, 4 checks)

> _Note: this issue was identified against the code base at commit `e6c6843d1bd7a2f9f31743f76cc0f7c8df6731e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeployment

## Description
Two net-new root causes in greengrassv2 CreateDeployment's target handling. Every failing check under the report heading `### greengrassv2__iot__iot-data` is grounded here; none is marked ALREADY FILED or OWNED.

Cause 1 of 2: CreateDeployment whose targetArn is a THING (a single core device) is served as if it were a thing-group deployment — it returns iotJobId/iotJobArn and creates an IoT job — and it never publishes the deployment as the desired state of that thing's AWSManagedGreengrassV2Deployment named shadow, which therefore never exists.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment — POST /greengrass/v2/deployments, success code 201; input targetArn is required with pattern ^arn:[^:]*:iot:[^:]*:[0-9]+:(thing|thinggroup)/.+$; output members are deploymentId, iotJobId and iotJobArn. The two target kinds differ: a THING-GROUP deployment is carried to its members by an IoT job, so the response carries iotJobId/iotJobArn and each member gains a job execution (QUEUED when created); a deployment to a single THING carries NO IoT job, so iotJobId and iotJobArn are absent from the response, and the deployment is delivered by writing the thing's reserved named shadow AWSManagedGreengrassV2Deployment (https://docs.aws.amazon.com/greengrass/v2/developerguide/ipc-local-shadows.html). That managed shadow does not exist before the first deployment — a read answers ResourceNotFoundException with message "No shadow exists with name: 'AWSManagedGreengrassV2Deployment'", whose quoted sentence is fixed text and whose shadow name comes from the request — and after the deployment its state.desired holds exactly the two keys desiredStatus and fleetConfig, with desiredStatus "COMPLETED" and fleetConfig a JSON string carrying the deployment's deploymentId, deploymentName, components (each as {"version": "<v>"}) and a configurationArn of the form arn:<partition>:greengrass:<region>:<account>:configuration:thing/<thingName>:<revision> (revision 1 for the thing's first deployment). A thing that is only a MEMBER of a targeted thing group gains no managed deployment shadow at all.
Emulator: a thing-target CreateDeployment returns the job fields — observed, verbatim: "a single-thing deployment returned IoT job fields: ['iotJobArn', 'iotJobId']" (HTTP 201 with deploymentId, iotJobId and iotJobArn present) — and no managed shadow is ever written for the target thing: the two checks that wait for it are killed at the harness budget, "Check timed out after 60.0s", with their get_thing_shadow(shadowName='AWSManagedGreengrassV2Deployment') poll still answering ResourceNotFoundException. The generated thing/component/deployment names, the deployment and job ids and the ARN account/region are per-run values; the requirements are the ABSENCE of iotJobId/iotJobArn for a thing target, the EXISTENCE of the managed named shadow after the deployment, and the shape of its desired state as described above.
Why: a Greengrass core device reads its next deployment from its local AWSManagedGreengrassV2Deployment shadow. With the shadow never written, a device following the documented path receives no deployment at all while the control plane reports one created; and a client that branches on the response (job fields present => a fleet/group deployment to track with IoT job APIs, absent => a single-device deployment tracked through the shadow) takes the wrong branch for every single-thing deployment and waits on an IoT job that AWS would never have made.
Fix: the greengrassv2 CreateDeployment handler and its deployment-delivery state — it must dispatch on the targetArn's resource kind: for `thinggroup` keep the IoT-job path (and the member job executions it creates), and for `thing` omit iotJobId/iotJobArn from the response and instead write the thing's AWSManagedGreengrassV2Deployment named shadow in the iot-data shadow state with desired.desiredStatus and desired.fleetConfig as specified, writing no managed shadow for things that are merely group members.
Traces: greengrassv2__iot__iot-data.thing-deployment-delivered-through-managed-named-shadow (the response fields), greengrassv2__iot__iot-data.thing-deployment-published-to-managed-named-shadow and greengrassv2__iot__iot-data.thing-group-deployment-writes-no-managed-shadow-for-member (both killed at 60 s waiting for the managed shadow; the latter also pins that the group's member gains a QUEUED job execution and NO managed shadow).

Cause 2 of 2: CreateDeployment accepts a targetArn naming a thing whose name contains a colon, creating the deployment, instead of refusing it with ValidationException.
AWS: Smithy com.amazonaws.greengrassv2#CreateDeployment models ValidationException (client error, HTTP 400). IoT itself accepts a colon in a thing name (CreateThing/DescribeThing succeed and return the ARN), but Greengrass refuses such a thing as a core-device target: the refusal is HTTP 400 ValidationException whose message opens with the fixed text "targetArn is invalid: ", contains the fixed restriction wording "we currently do not support `:` in the Greengrass core device name or the Iot thing group name", and closes with the targetArn taken from the request. The fixed text is those two sentences; the trailing ARN is the request's own value. A refused target is also left with no AWSManagedGreengrassV2Deployment shadow, and a colon-free thing deployed immediately afterwards is accepted and does gain one.
Emulator: the colon target is accepted. Observed, verbatim: "the deployment was expected to be refused but was created: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'deploymentId': '...', 'iotJobId': '...', 'iotJobArn': 'arn:aws:iot:us-west-2:000000000000:job/...'}" — HTTP 201 with a deployment and (per cause 1) IoT job fields, instead of HTTP 400 ValidationException. The ids and the account/region in that body are per-run values; the divergence is the 201-with-a-deployment where AWS gives 400 ValidationException with the message above.
Why: a client that provisions core devices from an existing IoT thing inventory gets no signal that a colon-bearing name is unusable: it sees a successful deployment that can never be delivered, instead of the 400 that tells it to rename the thing. Validation tests for the restriction pass vacuously, and the emulator additionally leaves a stray deployment behind.
Fix: the greengrassv2 CreateDeployment handler's input validation — reject a targetArn whose thing or thing-group name contains ':' with the modeled ValidationException (400) and the message described above, before any deployment or shadow state is created.
Traces: greengrassv2__iot__iot-data.create-deployment-colon-thing-name-target-rejected.

## Evidence
Suite: 105/125 passed. Per-service: greengrassv2__iot__iot-data 0/4 (0%), 4 failed.

Cause 1:
[mismatch] greengrassv2__iot__iot-data.thing-deployment-delivered-through-managed-named-shadow
  AssertionError: a single-thing deployment returned IoT job fields: ['iotJobArn', 'iotJobId']
  Expected: CreateDeployment(targetArn=<thingArn>) -> 201 with deploymentId and NO iotJobId / iotJobArn.
  Actual: 201 carrying both job fields.

[mismatch] greengrassv2__iot__iot-data.thing-deployment-published-to-managed-named-shadow
  Error detail, verbatim: `Check timed out after 60.0s`
  Expected: before the deployment, get_thing_shadow(thingName=<core>, shadowName='AWSManagedGreengrassV2Deployment') -> ResourceNotFoundException "No shadow exists with name: 'AWSManagedGreengrassV2Deployment'" (asserted and passed); after CreateDeployment(targetArn=<thingArn>, components={<comp>:{componentVersion:'1.0.0'}}), the managed shadow exists with sorted(state.desired) == ['desiredStatus','fleetConfig'], desired.desiredStatus == 'COMPLETED', and fleetConfig JSON holding deploymentId == the created id, deploymentName == the created name, components == {<comp>:{'version':'1.0.0'}} and configurationArn == arn:<partition>:greengrass:<region>:<account>:configuration:thing/<core>:1.
  Actual: the shadow never appears; the check is killed at 60 s inside the poll (its own budget was 120 s), the last read being None (ResourceNotFoundException).

[mismatch] greengrassv2__iot__iot-data.thing-group-deployment-writes-no-managed-shadow-for-member
  Error detail, verbatim: `Check timed out after 60.0s`
  Expected: a group deployment yields iotJobId and a QUEUED execution of that job for the member thing; a deployment to a separate thing then writes that thing's managed shadow carrying its own deploymentId, while the group MEMBER never gains one.
  Actual: killed at 60 s with no managed shadow for the direct thing ever appearing, so neither the positive leg nor the negative leg reaches a verdict.

Cause 2:
[mismatch] greengrassv2__iot__iot-data.create-deployment-colon-thing-name-target-rejected
  AssertionError: the deployment was expected to be refused but was created: {'ResponseMetadata': {'HTTPStatusCode': 201, 'HTTPHeaders': {...}, 'RetryAttempts': 0}, 'deploymentId': '6410bf3d-e348-497f-bbc2-51c29fb9e959', 'iotJobId': '0dbf01ba-e93b-4479-bfd4-0de5d22c1255', 'iotJobArn': 'arn:aws:iot:us-west-2:000000000000:job/0dbf01ba-e93b-4479-bfd4-0de5d22c1255'}
  Expected: HTTP 400 ValidationException whose Message starts with "targetArn is invalid: ", contains "we currently do not support `:` in the Greengrass core device name or the Iot thing group name", and ends with the request's targetArn; the colon thing keeps no AWSManagedGreengrassV2Deployment shadow; a colon-free thing deployed next is accepted and gains one, and ListDeployments(targetArn=<cleanArn>) returns exactly that one deployment.
  Actual: HTTP 201 with a created deployment (and IoT job fields). The ids, account and region above are per-run values; the status 201-vs-400 and the missing error code/message are the divergence.

## Steps to Reproduce
Cause 1:
1. Boot the emulator. iot CreateThing(thingName=<core>) and note thingArn.
2. iot-data GetThingShadow(thingName=<core>, shadowName='AWSManagedGreengrassV2Deployment') -> ResourceNotFoundException (correct today).
3. greengrassv2 CreateComponentVersion with an inline recipe (RecipeFormatVersion 2020-01-25, one linux manifest with an empty Lifecycle); wait for DescribeComponent status.componentState == DEPLOYABLE.
4. greengrassv2 CreateDeployment(targetArn=<thingArn>, deploymentName=<name>, components={<comp>:{componentVersion:'1.0.0'}}).
5. Observe the 201 response carries iotJobId and iotJobArn, which AWS omits for a thing target.
6. Poll iot-data GetThingShadow(thingName=<core>, shadowName='AWSManagedGreengrassV2Deployment'): it keeps answering ResourceNotFoundException instead of returning a document whose state.desired is {desiredStatus:'COMPLETED', fleetConfig:'<json>'} with the deploymentId/deploymentName/components/configurationArn described above.
7. Repeat with a thing GROUP target plus a member thing: the member must gain a QUEUED execution of the returned iotJobId and NO managed shadow, while a separate direct-thing deployment does write one.
8. Re-replay greengrassv2__iot__iot-data.thing-deployment-delivered-through-managed-named-shadow, greengrassv2__iot__iot-data.thing-deployment-published-to-managed-named-shadow, greengrassv2__iot__iot-data.thing-group-deployment-writes-no-managed-shadow-for-member.

Cause 2:
1. iot CreateThing with a thing name containing a colon (e.g. 'sim2real-xsvc-ggcn:abcd'); DescribeThing confirms it exists and returns its ARN.
2. greengrassv2 CreateDeployment(targetArn=<that thing ARN>, deploymentName=<name>).
3. Observe HTTP 201 with a deploymentId instead of HTTP 400 ValidationException with Message "targetArn is invalid: ... we currently do not support `:` in the Greengrass core device name or the Iot thing group name<targetArn>".
4. Confirm with a colon-free thing that CreateDeployment is accepted and its AWSManagedGreengrassV2Deployment shadow appears, and that ListDeployments(targetArn=<cleanArn>) returns only that deployment.
5. Re-replay greengrassv2__iot__iot-data.create-deployment-colon-thing-name-target-rejected.
