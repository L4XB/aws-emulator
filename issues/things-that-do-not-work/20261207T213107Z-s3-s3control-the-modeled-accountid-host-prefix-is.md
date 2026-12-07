Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__s3control.tag-resource-rejects-tag-key-outside-allowed-character-set
Issue-Key: s3__s3control.tag-resource-rejects-tag-key-outside-allowed-character-set|<lambda>#8|EgressRefused|lambda: s3c.tag_resource(
Issue-Commit: f2b243562c92f3697f8f442c2d8ef57640aefeb4

# s3__s3control: the modeled {AccountId}. host prefix is unserved, so the TagResource invalid-tag-key rejection check never reaches the emulator (1 cause)

> _Note: this issue was identified against the code base at commit `f2b243562c92f3697f8f442c2d8ef57640aefeb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
This bundle has 1 cause; it must be closed.

Cause 1 of 1: the emulator serves no address for the account-id-prefixed s3control host the API model mandates, so s3control TagResource/ListTagsForResource are unreachable and the tag-key character-set rejection can never be observed. Failing check id: s3__s3control.tag-resource-rejects-tag-key-outside-allowed-character-set.

AWS: Smithy (services/service-com-amazonaws-s3control-awss3controlservicev20180820/smithy-model/com-amazonaws-s3control-awss3controlservicev20180820.json, com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml): TagResource is POST /v20180820/tags/{ResourceArn+} (success code 204) and ListTagsForResource is GET /v20180820/tags/{ResourceArn+} (200); both carry @endpoint(hostPrefix: "{AccountId}.") and bind AccountId as @httpHeader("x-amz-account-id") + @hostLabel with pattern ^\d{12}$. An AWS SDK therefore addresses '<12-digit account id>.' + the endpoint authority (real AWS: <account-id>.s3-control.<region>.amazonaws.com) and AWS answers there; the account id comes from the request, the dot-prefix placement is fixed by the model. Behind that address, AWS refuses a tag key containing a character outside the allowed set with error code InvalidTag and the message (fixed text, no request-derived variable parts) "This request contains a tag key or value that isn't valid. Valid characters include the following: [a-zA-Z+-=._:/]. Tag keys can contain up to 128 characters. Tag values can contain up to 256 characters." (recorded behavior; the model declares no modeled error member for TagResource), and leaves the resource's tag set unchanged, while a key built only from the allowed set is accepted and reads back through ListTagsForResource.

Emulator: only the bare serving authority is announced/served. When the SDK applies the modeled host prefix the request is refused before any HTTP request is issued: 'CapabilityNotOffered: the target serves no address for <account id>.<endpoint host>' / simparity.egress.EgressRefused ('... is not the endpoint under test ...'). There is no HTTP status, no error code and no body at all. (The run's 000000000000 and 127.0.0.1 are per-environment values; the requirement is that <12-digit account id>.<served authority> is served.)

Why: a client relying on AWS's behavior cannot tag, untag or read tags on any s3control resource, and cannot get the InvalidTag refusal that protects it from writing a malformed tag key — every account-scoped s3control call fails at address resolution instead of answering. A client sees a connection/endpoint error rather than the modeled 204/200 or the InvalidTag refusal.

Fix: the emulator's HTTP front door — the authorities it announces it serves and its host-based dispatch — must accept and route the modeled '{AccountId}.' prefix for the s3control endpoint (validating the leftmost label against the x-amz-account-id header and ^\d{12}$) onto the same s3control tagging handlers that answer on the bare authority; once reachable, TagResource's validation must reject a tag key outside [a-zA-Z+-=._:/] with InvalidTag and the message above without mutating stored tags. Same root cause as open issue 20261116T222947Z-s3-s3control-the-s3control-account-id-host-prefix.md, which carries only the two xsvc tagging checks' replay keys and does not cover this check.

Traces: s3__s3control.tag-resource-rejects-tag-key-outside-allowed-character-set.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1), check s3__s3control.tag-resource-rejects-tag-key-outside-allowed-character-set [mismatch]:

  Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve
    File "egress.py", line 317, in refuse
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

Expected (AWS): the request is delivered to '<account id>.<endpoint authority>' per @endpoint(hostPrefix "{AccountId}."); s3control TagResource with Tags=[{Key: 'bad#key', Value: 'x'}] on arn:aws:s3:::<bucket> is refused with Error.Code 'InvalidTag' and Error.Message "This request contains a tag key or value that isn't valid. Valid characters include the following: [a-zA-Z+-=._:/]. Tag keys can contain up to 128 characters. Tag values can contain up to 256 characters."; ListTagsForResource then reports no tags, and TagResource with Key 'good.key:1' succeeds (204) and reads back as {'good.key:1': 'x'}.

Actual (emulator): the call never leaves the client — the host bearing the modeled account-id prefix is served by nothing, so no HTTP status, error code or body exists, and neither the refusal nor the positive control is exercised.

## Steps to Reproduce
1. Boot the emulator.
2. Create a bucket with the S3 client (us-east-1 without a LocationConstraint, any other region with CreateBucketConfiguration.LocationConstraint=<region>).
3. With boto3's s3control client pointed at the emulator, call tag_resource(AccountId=<12-digit account id>, ResourceArn='arn:aws:s3:::<bucket>', Tags=[{'Key': 'bad#key', 'Value': 'x'}]).
4. Observe botocore address '<account id>.<emulator authority>' (the modeled @endpoint hostPrefix "{AccountId}.") and the request fail at resolution: 'the target serves no address for <account id>.<authority>'.
5. After the fix the host-prefixed request must route to the s3control tagging handlers, the call must be refused InvalidTag with AWS's message, list_tags_for_resource must report no tags, and tag_resource with Key 'good.key:1' must succeed and read back.
6. Re-replay s3__s3control.tag-resource-rejects-tag-key-outside-allowed-character-set.
