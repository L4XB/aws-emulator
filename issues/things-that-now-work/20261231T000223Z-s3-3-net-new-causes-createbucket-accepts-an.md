Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.create-bucket-unknown-data-redundancy-rejected s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part s3.update-object-encryption-error-preconditions
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.create-bucket-unknown-data-redundancy-rejected|_refusal#4|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part|run#17|AssertionError|assert _checksums(full) == {"ChecksumCRC32C": expected}, (
Issue-Key: s3.update-object-encryption-error-preconditions|run#31|AssertionError|assert message == expected_denial, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ce459e0900ae840a5c233e2f4bc74f3fe40391a1

# s3: 3 net-new causes — CreateBucket accepts an unknown DataRedundancy, GetPart invents a CRC64NVME checksum, and the KMS explicit-deny message carries a trailing period

> _Note: this issue was identified against the code base at commit `ce459e0900ae840a5c233e2f4bc74f3fe40391a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
Three independent root causes in the s3 emulator. Each must be closed before this issue is submitted.

Cause 1 of 3: CreateBucket accepts a CreateBucketConfiguration.Bucket.DataRedundancy value outside the modeled enum and creates the bucket.
AWS: Smithy: `com.amazonaws.s3#DataRedundancy` is an enum whose only values are `SingleAvailabilityZone` and `SingleLocalZone`; it is reached through `CreateBucketConfiguration.Bucket` (`BucketInfo.DataRedundancy`). A value outside that set fails the request's XML schema validation, so CreateBucket is refused with HTTP 400 `MalformedXML` and the message `The XML you provided was not well-formed or did not validate against our published schema` (fixed text; no variable part), and no bucket is created — a following HeadBucket on the same name answers 404.
Emulator: the create succeeds with HTTP 200, returning Location and BucketArn for the named bucket, so the bucket exists.
Why: a client that relies on S3 to reject a malformed CreateBucketConfiguration gets a bucket it never validly asked for, under a redundancy setting the service does not support; the refusal class the caller codes against (MalformedXML) never arrives, and the name is consumed.
Fix: CreateBucket's request validation / XML deserialization for CreateBucketConfiguration.Bucket — enum members must be validated against the model before the bucket is created.
Traces: s3.create-bucket-unknown-data-redundancy-rejected.

Cause 2 of 3: GetPart with ChecksumMode=ENABLED returns a CRC64NVME checksum the part never carried, alongside the stored CRC32C.
AWS: Smithy: `GetPart` output declares one header member per algorithm (`ChecksumCRC32`, `ChecksumCRC32C`, `ChecksumCRC64NVME`, `ChecksumSHA1/256/512`, `ChecksumMD5`, `ChecksumXXHASH*`) and `httpChecksum.responseAlgorithms`; only the checksum the part was uploaded with is populated. A part created by CreateMultipartUpload/UploadPart with `ChecksumAlgorithm=CRC32C` reads back with `ChecksumCRC32C` and nothing else.
Emulator: the whole-part read reports BOTH `ChecksumCRC32C` (correct value) and `ChecksumCRC64NVME`, i.e. it computes and serves a checksum the upload never requested.
Why: a client that enumerates the checksum members of a GetPart response to learn which algorithm protects the part sees two, cannot tell which one S3 actually stored, and may verify against an algorithm the object was never written with.
Fix: GetPart's response serializer / the part's stored-checksum projection — emit only the algorithm recorded for that part, never a default CRC64NVME.
Traces: s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part.

Cause 3 of 3: the AccessDenied S3 returns when a KMS key policy explicitly denies the encryption operation ends the denial sentence with a full stop AWS does not emit.
AWS: recorded behavior only for the punctuation. The sentence is `User: <caller ARN> is not authorized to perform: <kms action> on resource: <key ARN> with an explicit deny in a resource-based policy` and ends there. Fixed text: `User: `, ` is not authorized to perform: `, ` on resource: `, ` with an explicit deny in a resource-based policy`; variable parts from request/state: the caller principal ARN, the denied KMS action (here `kms:Encrypt`) and the key ARN. Status 403, code AccessDenied.
Emulator: appends a trailing `.`.
Why: clients and tests that match AWS's denial wording do not match the emulator's string. (The same punctuation defect is filed against other services — e.g. 20261230T143004Z-kms-secretsmanager-..., 20261230T210158Z-iam-kms-... — but none carries this check's replay key.)
Fix: the KMS denial-message formatter on S3's object-encryption-update path.
Traces: s3.update-object-encryption-error-preconditions.

## Evidence
Cause 1 — s3.create-bucket-unknown-data-redundancy-rejected:
  request: CreateBucket(Bucket=<name>, CreateBucketConfiguration={'LocationConstraint': <region>, 'Bucket': {'DataRedundancy': 'TripleRegion'}})
  expected: ClientError ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema'), then HeadBucket -> 404
  actual: HTTP 200 with {'Location': '.../<name>/', 'BucketArn': 'arn:aws:s3:::<name>'} — 'the call was expected to be refused but returned {...}'

Cause 2 — s3.get-part-checksum-returned-only-when-the-range-covers-the-whole-part:
  part uploaded with ChecksumAlgorithm=CRC32C; GetPart(PartNumber=1, ChecksumMode=ENABLED)
  expected checksum members: {'ChecksumCRC32C': <crc32c of the part>}
  actual: {'ChecksumCRC32C': <crc32c of the part>, 'ChecksumCRC64NVME': <invented>}

Cause 3 — s3.update-object-encryption-error-preconditions:
  expected message 'User: arn:aws:iam::<account>:user/<user> is not authorized to perform: kms:Encrypt on resource: arn:aws:kms:<region>:<account>:key/<key-id> with an explicit deny in a resource-based policy'
  actual: the same string with a trailing '.'

## Steps to Reproduce
Cause 1: s3.create_bucket(Bucket=<new name>, CreateBucketConfiguration={'LocationConstraint': <region>, 'Bucket': {'DataRedundancy': 'TripleRegion'}}) — expect MalformedXML and HeadBucket 404; the emulator returns 200 and creates the bucket.
Cause 2: create_multipart_upload(ChecksumAlgorithm='CRC32C'), upload_part(PartNumber=1, ChecksumAlgorithm='CRC32C'), complete_multipart_upload, then get_part(PartNumber=1, ChecksumMode='ENABLED') and list the response members beginning with 'Checksum' — expect only ChecksumCRC32C; the emulator also returns ChecksumCRC64NVME.
Cause 3: seal an object with a CMK, put a key policy explicitly denying kms:Encrypt to the caller, then change the object's encryption configuration to SSE-KMS under that key and read Error.Message — expect the denial sentence with no trailing period.
