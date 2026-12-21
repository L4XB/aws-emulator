Issue-Source: trace-sweep-divergence
Issue-Trace: create-access-point-account-id-pattern-refused
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-access-point-account-id-pattern-refused s3control-create-access-grants-location-role-arn-of-2049-characters-refused s3control-storage-lens-group-create-tag-count-edge list-access-points-bucket-past-modelled-maximum
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|CreateAccessPoint|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|CreateAccessPoint|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|CreateAccessGrantsLocation|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|CreateAccessGrantsLocation|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|CreateStorageLensGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|CreateStorageLensGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|ListAccessPoints|4xx->4xx|$.ErrorResponse.Error.BucketName
Issue-Key: s3control|ListAccessPoints|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|ListAccessPoints|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|ListAccessPoints|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 5992addd8e58f0c1865e43f00a9b3719b3ebfefa

# s3control surfaces generic ValidationException instead of its REST-XML error codes for input constraint violations

> _Note: this issue was identified against the code base at commit `5992addd8e58f0c1865e43f00a9b3719b3ebfefa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint

## Description
S3 Control is a REST-XML service that models NO operation errors at all (every operation's `errors` list is empty), so its error vocabulary is the recorded REST-XML one: `InvalidRequest`, `TooManyTags`, `NoSuchBucket`, `InvalidURI`, `AccessDenied`. It never emits the JSON-protocol `ValidationException` shape, and never emits the "N validation error(s) detected: Value '...' at '<member>' failed to satisfy constraint: ..." message form. The emulator runs the Smithy input constraints as a generic pre-handler validator and serializes that validator's verdict as the error, so the status is often right but the code and message belong to a different protocol. This bundle collects 4 causes of that one fault.

Cause 1 of 4: CreateAccessPoint with a BucketAccountId that violates the account-id pattern.
AWS: Smithy: CreateAccessPoint.BucketAccountId -> AccountId @length(min 0, max 64) @pattern ^\d{12}$; errors: [] (recorded behavior only for the error itself). Recording: 400, Code `InvalidRequest`, Message "Request invalid" — both entirely fixed text; AWS does NOT name the offending member or echo its value.
Emulator: 400, Code `ValidationException`, Message "1 validation error detected: Value '<the submitted bucket account id>' at 'bucketAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\d{12}$".
Why: a client branching on `InvalidRequest` sees a code S3 Control never returns; the message also leaks a lowercased member name and the submitted value, neither of which appears in AWS's response.
Fix: CreateAccessPoint's input validation — map a BucketAccountId pattern violation onto the service's `InvalidRequest` error instead of emitting the generic constraint report.
Traces: create-access-point-account-id-pattern-refused#task#3 (cluster also covers task#4)

Cause 2 of 4: CreateAccessGrantsLocation with an IAMRoleArn one byte past the modeled maximum.
AWS: Smithy: CreateAccessGrantsLocation.IAMRoleArn @required @length(min 1, max 2048) @pattern ^arn:[^:]+:iam::\d{12}:role/; errors: []. Recorded behavior only: 400, Code `InvalidRequest`, Message "Invalid Request" — fixed text, no member name and no echoed value.
Emulator: 400, Code `ValidationException`, Message "1 validation error detected: Value '<the 2049-byte ARN>' at 'iAMRoleArn' failed to satisfy constraint: Member must have length less than or equal to 2048".
Why: as cause 1. Note the recorded message here is "Invalid Request" (capitalised differently from cause 1's "Request invalid"); both are fixed text for their respective routes and must be reproduced as recorded.
Fix: CreateAccessGrantsLocation's input validation.
Traces: s3control-create-access-grants-location-role-arn-of-2049-characters-refused#task#3

Cause 3 of 4: CreateStorageLensGroup with 51 tags.
AWS: Smithy: CreateStorageLensGroup.Tags -> TagList @length(min 0, max 50); errors: []. Recorded behavior only: 400, Code `TooManyTags`, Message "The number of tags exceeds the limit of 50 tags. Remove some tags and try again." — the limit (50) is the modeled maximum and the rest of the sentence is fixed text.
Emulator: 400, Code `ValidationException`, Message "1 validation error detected: Value '51 items' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50".
Why: `TooManyTags` is the code a tag-management client retries after pruning tags; it never sees it, and the actionable "Remove some tags and try again." guidance is lost.
Fix: CreateStorageLensGroup's tag validation — emit the dedicated TooManyTags error.
Traces: s3control-storage-lens-group-create-tag-count-edge#task#1

Cause 4 of 4: ListAccessPoints with a `bucket` query parameter past the modeled maximum.
AWS: Smithy: ListAccessPoints.Bucket -> BucketName @httpQuery("bucket") @length(min 3, max 255); errors: []. Recorded behavior only: AWS does not constraint-check the query value — it resolves the bucket and answers 404 with Code `NoSuchBucket`, Message "The specified bucket does not exist" (fixed text) and a `<BucketName>` member carrying the bucket name from the request.
Emulator: 400, Code `ValidationException`, Message "1 validation error detected: Value '<bucket>' at 'bucket' failed to satisfy constraint: Member must have length less than or equal to 255", with no `<BucketName>` member.
Why: the status class is wrong too (400 vs 404), so a client that treats 404/NoSuchBucket as "bucket absent, create it" instead sees a malformed-request error and aborts.
Fix: ListAccessPoints' handler — resolve the bucket and report NoSuchBucket (with its BucketName member) rather than rejecting an overlong query value up front.
Traces: list-access-points-bucket-past-modelled-maximum#task#3

## Evidence
Replay of trace set simparity-wire-aws-v1, 4 clusters, all service=s3control.
1) create-access-point-account-id-pattern-refused#task#3 (also task#4): expected Code 'InvalidRequest' / Message 'Request invalid'; got Code 'ValidationException' / "1 validation error detected: Value 'abcdefghijkl' at 'bucketAccountId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\d{12}$". Both 400.
2) s3control-create-access-grants-location-role-arn-of-2049-characters-refused#task#3: expected Code 'InvalidRequest' / Message 'Invalid Request'; got 'ValidationException' / "...at 'iAMRoleArn' failed to satisfy constraint: Member must have length less than or equal to 2048". Both 400.
3) s3control-storage-lens-group-create-tag-count-edge#task#1: expected Code 'TooManyTags' / Message 'The number of tags exceeds the limit of 50 tags. Remove some tags and try again.'; got 'ValidationException' / "1 validation error detected: Value '51 items' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50". Both 400.
4) list-access-points-bucket-past-modelled-maximum#task#3: expected 404 Code 'NoSuchBucket' / Message 'The specified bucket does not exist' / BucketName '<bucket from request>'; got 400 Code 'ValidationException' / "...at 'bucket' failed to satisfy constraint: Member must have length less than or equal to 255" / BucketName absent.

## Steps to Reproduce
1. Boot the emulator and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Fixture create-access-point-account-id-pattern-refused, step task#3: PUT /v20180820/accesspoint/<name> with a BucketAccountId of 12 non-digit characters. Observe ValidationException instead of InvalidRequest / 'Request invalid'.
3. Fixture s3control-create-access-grants-location-role-arn-of-2049-characters-refused, step task#3: POST /v20180820/accessgrantsinstance/location with a 2049-byte IAMRoleArn.
4. Fixture s3control-storage-lens-group-create-tag-count-edge, step task#1: POST /v20180820/storagelensgroup with 51 tags.
5. Fixture list-access-points-bucket-past-modelled-maximum, step task#3: GET /v20180820/accesspoint?bucket=<256+ character bucket name>.
