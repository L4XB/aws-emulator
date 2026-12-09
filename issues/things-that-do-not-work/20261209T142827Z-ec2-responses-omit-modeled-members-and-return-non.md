Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-volume-modify-size-grow-completes-and-shrink-refused
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-volume-modify-size-grow-completes-and-shrink-refused ec2-volume-status-new-gp3-volume-ok-and-impaired-filter-empty ec2-instance-profile-disassociate-from-running-instance ec2-flow-log-athena-integration-template ec2-instance-event-window-and-application-status-check-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeVolumesModifications|2xx->2xx|$.DescribeVolumesModificationsResponse.volumeModificationSet.item.operator
Issue-Key: ec2|DescribeVolumeStatus|2xx->2xx|$.DescribeVolumeStatusResponse.volumeStatusSet.item.operator
Issue-Key: ec2|DisassociateIamInstanceProfile|2xx->2xx|$.DisassociateIamInstanceProfileResponse.iamInstanceProfileAssociation.instanceMetadataPathPrefix
Issue-Key: ec2|GetFlowLogsIntegrationTemplate|2xx->2xx|$.GetFlowLogsIntegrationTemplateResponse.result
Issue-Key: ec2|CreateApplicationStatusCheck|2xx->2xx|$.CreateApplicationStatusCheckResponse.applicationStatusCheck.applicationStatusCheckId
Issue-Commit: 71c93715de9875e1e90b67013efca69713ad07f3

# ec2 responses omit modeled members and return non-AWS payload values

> _Note: this issue was identified against the code base at commit `71c93715de9875e1e90b67013efca69713ad07f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVolumesModifications

## Description
Several EC2 reads answer 200 but with a payload that is not AWS's: members AWS always populates are absent, and one operation returns a completely different kind of value. 5 causes.

Cause 1 of 5 - DescribeVolumesModifications omits the operator block.
AWS: each volumeModificationSet item carries `operator` with `managed` and `hiddenByDefault` (recorded as 'false'/'false' for a customer-owned volume).
Emulator: `$.DescribeVolumesModificationsResponse.volumeModificationSet.item.operator` is absent.
Why: a client that filters out operator-managed resources cannot tell whether a modification belongs to a managed resource.
Fix: the DescribeVolumesModifications serializer and the volume-modification state it reads (services/service-com-amazonaws-ec2-amazonec2/src/ops/describe_volumes_modifications.rs).
Traces: ec2-volume-modify-size-grow-completes-and-shrink-refused#task#4.

Cause 2 of 5 - DescribeVolumeStatus omits the same operator block.
AWS: each volumeStatusSet item carries `operator` with `managed` and `hiddenByDefault`.
Emulator: the member is absent.
Why: same as cause 1, on the status read.
Fix: the DescribeVolumeStatus serializer (.../ops/describe_volume_status.rs).
Traces: ec2-volume-status-new-gp3-volume-ok-and-impaired-filter-empty#task#3.

Cause 3 of 5 - DisassociateIamInstanceProfile omits instanceMetadataPathPrefix.
AWS: recorded behavior only (the member is newer than the on-disk model's IamInstanceProfileAssociation shape, which carries associationId, instanceId, iamInstanceProfile, state and timestamp): the association returned by DisassociateIamInstanceProfile includes `instanceMetadataPathPrefix` = `iam/security-credentials`.
Emulator: `$.DisassociateIamInstanceProfileResponse.iamInstanceProfileAssociation.instanceMetadataPathPrefix` is absent.
Why: a client that derives the IMDS credential path from the association response has nothing to read.
Fix: the DisassociateIamInstanceProfile response builder and the association state behind it (.../ops/disassociate_iam_instance_profile.rs).
Traces: ec2-instance-profile-disassociate-from-running-instance#task#10.

Cause 4 of 5 - GetFlowLogsIntegrationTemplate returns the template body instead of its S3 URL.
AWS: Smithy: GetFlowLogsIntegrationTemplateResult.Result is a String (xmlName `result`). Recorded behavior: EC2 uploads the generated CloudFormation template to the ConfigDeliveryS3DestinationArn bucket and returns the HTTPS URL of that object (an https://<bucket>.s3.<region>.amazonaws.com/templates/VPCFlowLogsIntegrationTemplate_<flow-log-id>_<timestamp>.yml form); the object itself then exists in the bucket.
Emulator: `result` carries the JSON/YAML template document inline, and no object is written to the destination bucket (the paired S3 ListObjectsV2 step reports KeyCount 0 - that S3 read is owned by the open issue 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md, but the EC2 side of the divergence is this cause).
Why: a client feeds `result` to CloudFormation as a template URL; an inline document is not a URL, and the template is never delivered to the bucket the caller named.
Fix: the GetFlowLogsIntegrationTemplate handler - it must persist the template to the named S3 destination and return that object's URL (.../ops/get_flow_logs_integration_template.rs).
Traces: ec2-flow-log-athena-integration-template#task#5.

Cause 5 of 5 - CreateApplicationStatusCheck mints an id outside the recorded id shape.
AWS: the response's `applicationStatusCheck.applicationStatusCheckId` matches the EC2 resource-id shape the recording asserts for this member (recorded behavior only - the value itself is per-run and is not a requirement).
Emulator: returns `asc-29631b700af9a4b98`, which fails that shape assertion.
Why: clients and tooling that validate EC2 resource-id forms reject the minted id.
Fix: the id minting used by the CreateApplicationStatusCheck handler (.../ops/create_application_status_check.rs).
Traces: ec2-instance-event-window-and-application-status-check-lifecycle#task#5.

## Evidence
Replay of simparity-wire-aws-v1, status 200 on both sides:
- 'volumeModificationSet.item.operator: missing (expected {hiddenByDefault: false, managed: false}, got None)'.
- 'volumeStatusSet.item.operator: missing (expected {managed: false, hiddenByDefault: false}, got None)'.
- 'iamInstanceProfileAssociation.instanceMetadataPathPrefix: missing (expected iam/security-credentials, got None)'.
- GetFlowLogsIntegrationTemplate result: expected an 'https://<bucket>.s3.us-west-2.amazonaws.com/templates/VPCFlowLogsIntegrationTemplate_<flow-log-id>_<timestamp>.yml' URL; got an inline '{ "AWSTemplateFormatVersion": "2010-09-09", ... }' document.
- 'applicationStatusCheck.applicationStatusCheckId: value_mismatch (expected <shaped>, got asc-29631b700af9a4b98)'.

## Steps to Reproduce
1. Replay ec2-volume-modify-size-grow-completes-and-shrink-refused#task#4 and ec2-volume-status-new-gp3-volume-ok-and-impaired-filter-empty#task#3; check for the operator block.
2. Replay ec2-instance-profile-disassociate-from-running-instance#task#10; check instanceMetadataPathPrefix.
3. Replay ec2-flow-log-athena-integration-template#task#5; check that result is an S3 URL and that the object exists.
4. Replay ec2-instance-event-window-and-application-status-check-lifecycle#task#5; check the minted applicationStatusCheckId form.
