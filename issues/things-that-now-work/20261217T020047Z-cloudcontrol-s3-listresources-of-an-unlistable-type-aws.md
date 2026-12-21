Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing
Issue-Key: cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing|_rejection#16|AssertionError|raise AssertionError(f"expected the call to be refused, it returned {out!r}")
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.s3#AmazonS3
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# cloudcontrol__s3: ListResources of an unlistable type (AWS::MediaTailor::ChannelPolicy) answers an empty page instead of UnsupportedActionException

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
ONE net-new root cause.

Cause 1 of 1: a type with no list handler is enumerated as empty rather than refused.
AWS: AWS::MediaTailor::ChannelPolicy declares no list handler, so ListResources on it is refused with UnsupportedActionException (Smithy: com.amazonaws.cloudcontrol#UnsupportedActionException, errorKind client, @httpError 405; the recorded wire status for this service is 400) and Message "Resource type AWS::MediaTailor::ChannelPolicy does not support LIST action". The fixed text is "Resource type " + " does not support " + " action"; the variable parts are the TypeName copied from the request and the action word. The refusal is decided from the type's handler metadata, before any page is built — unlike AWS::S3::Bucket, which lists normally in the same check.
Emulator: HTTP 200 with {'TypeName': 'AWS::MediaTailor::ChannelPolicy', 'ResourceDescriptions': []}.
Why: "this type cannot be listed" is indistinguishable from "the account holds none of them". A caller enumerating resource types for inventory, drift detection or cleanup records a confirmed-empty result for a type it in fact never examined, and code branching on UnsupportedActionException to fall back to a type-specific API never fires.
Fix: the ListResources action gate, which must consult the type schema's handlers block and refuse before building a page.
Traces: cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing: expected ('UnsupportedActionException', 'Resource type AWS::MediaTailor::ChannelPolicy does not support LIST action'); got HTTP 200 {'TypeName': 'AWS::MediaTailor::ChannelPolicy', 'ResourceDescriptions': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}. The check's positive control in the same run passes: AWS::S3::Bucket lists a bucket S3 itself created and GetResource reports its BucketName.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), s3 = boto3.client("s3", endpoint_url=<emulator>).

1. s3.create_bucket(Bucket="<name>"), then cc.list_resources(TypeName="AWS::S3::Bucket") → lists the bucket (passes today).
2. cc.list_resources(TypeName="AWS::MediaTailor::ChannelPolicy") → must be refused with UnsupportedActionException and Message "Resource type AWS::MediaTailor::ChannelPolicy does not support LIST action"; observed HTTP 200 with an empty ResourceDescriptions.
