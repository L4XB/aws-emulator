Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect__kinesis.rtca-segment-types-take-a-kinesis-stream-and-s3-rejected
Issue-Key: connect__kinesis.rtca-segment-types-take-a-kinesis-stream-and-s3-rejected|run#23|AssertionError|assert code == "InvalidRequestException", (
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# connect__kinesis: AssociateInstanceStorageConfig checks for a duplicate association before validating the storage type, so S3 storage for an RTCA segments resource type is refused 409 ResourceConflictException instead of InvalidRequestException 'Storage type not supported for ResourceType: <ResourceType>'

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateInstanceStorageConfig

## Description
Cause 1 of 1 — the storage-type compatibility gate is missing from AssociateInstanceStorageConfig, and the duplicate-association gate runs in its place.
AWS: Smithy: AssociateInstanceStorageConfig (PUT /instance/{InstanceId}/storage-config) takes a required ResourceType (InstanceStorageResourceType enum) and a required StorageConfig, and models both InvalidRequestException (client, HTTP 400) and ResourceConflictException (client, HTTP 409). The real-time contact analysis segment resource types REAL_TIME_CONTACT_ANALYSIS_VOICE_SEGMENTS and REAL_TIME_CONTACT_ANALYSIS_CHAT_SEGMENTS accept only KINESIS_STREAM storage. Recorded behavior only for the refusal: offering StorageConfig.StorageType S3 for one of those resource types is refused with InvalidRequestException and Message "Storage type not supported for ResourceType: <ResourceType>" — fixed text "Storage type not supported for ResourceType: " followed by the request's own ResourceType value — and this gate is evaluated before any duplicate-association check, so it fires identically whether or not the resource type already holds an association. The refused call leaves the existing association untouched (ListInstanceStorageConfigs still lists exactly the one association id).
Emulator: the storage-type/resource-type compatibility check does not exist. With a KINESIS_STREAM association already in place for the segment resource type, the S3 call is instead refused by the duplicate gate as ResourceConflictException with the message "A storage config for resource type <ResourceType> already exists for instance <instanceId> under association <associationId>" (the instance id and association id are values from the emulator's state; the wording itself is emulator-authored and is not AWS's). A caller therefore gets a 409 for a request that is invalid regardless of existing state, and gets no signal at all that S3 is simply not a supported storage type for RTCA segments — had no association existed, the emulator would presumably have accepted the unsupported S3 configuration.
Why: a client that branches on the error class cannot distinguish "you may not use this storage type here" (a permanent request defect it must fix) from "something is already associated" (a state conflict it can resolve by disassociating and retrying). Retry logic built on ResourceConflictException will disassociate the working Kinesis stream and re-issue the invalid S3 call, and infrastructure tooling that validates storage configurations against AWS will accept configurations production refuses.
Fix: the AssociateInstanceStorageConfig handler's validation — add the resource-type/storage-type compatibility gate (RTCA voice and chat segment resource types accept KINESIS_STREAM only) and order it ahead of the existing duplicate-association check, raising InvalidRequestException with AWS's message template.
Traces: connect__kinesis.rtca-segment-types-take-a-kinesis-stream-and-s3-rejected.

## Evidence
AssertionError: S3 storage for REAL_TIME_CONTACT_ANALYSIS_VOICE_SEGMENTS gave 'ResourceConflictException': 'A storage config for resource type REAL_TIME_CONTACT_ANALYSIS_VOICE_SEGMENTS already exists for instance 4cd1aa0d-5ae8-497f-901e-e5a6892bcee8 under association d2946025-a759-444d-983b-5364e178c6e7'.
Expected: code InvalidRequestException (HTTP 400) with Message "Storage type not supported for ResourceType: REAL_TIME_CONTACT_ANALYSIS_VOICE_SEGMENTS" (fixed text plus the request's ResourceType). The instance id and association id in the emulator's message are per-run state values, not part of any requirement.

## Steps to Reproduce
1. CreateStream in Kinesis and wait for it to exist; CreateBucket in S3.
2. CreateInstance in Connect (CONNECT_MANAGED, InboundCallsEnabled=true) and wait for InstanceStatus ACTIVE.
3. For ResourceType in (REAL_TIME_CONTACT_ANALYSIS_VOICE_SEGMENTS, REAL_TIME_CONTACT_ANALYSIS_CHAT_SEGMENTS): AssociateInstanceStorageConfig with StorageConfig={"StorageType":"KINESIS_STREAM","KinesisStreamConfig":{"StreamArn":<stream arn>}} and confirm ListInstanceStorageConfigs lists it.
4. Call AssociateInstanceStorageConfig again for the same ResourceType with StorageConfig={"StorageType":"S3","S3Config":{"BucketName":<bucket>,"BucketPrefix":"segments"}}.
5. AWS refuses with InvalidRequestException "Storage type not supported for ResourceType: <ResourceType>"; the emulator refuses with ResourceConflictException naming the existing association.
