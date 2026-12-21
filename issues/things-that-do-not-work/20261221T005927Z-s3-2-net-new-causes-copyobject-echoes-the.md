Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.copy-object-defaults-to-the-composite-sources-sha256-as-a-full-object-digest s3.s3-csv-copy-of-a-multipart-csv-is-a-single-part-object s3.s3-multipart-object-copied-by-copy-object-lists-the-plain-md5-etag s3.create-bucket-reserved-prefix-or-suffix-rejected s3.directory-bucket-config-on-name-without-x-s3-suffix-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.copy-object-defaults-to-the-composite-sources-sha256-as-a-full-object-digest|run#21|AssertionError|assert outcome.get("ETag") == want_etag, (
Issue-Key: s3.s3-csv-copy-of-a-multipart-csv-is-a-single-part-object|run#16|AssertionError|assert copied["CopyObjectResult"]["ETag"] == md5, (
Issue-Key: s3.s3-multipart-object-copied-by-copy-object-lists-the-plain-md5-etag|run#12|AssertionError|assert res["CopyObjectResult"]["ETag"] == plain, (
Issue-Key: s3.create-bucket-reserved-prefix-or-suffix-rejected|_assert_malformed_xml#15|AssertionError|assert code == "MalformedXML", f"{reason}: expected MalformedXML, got {code!r} ({message!r})"
Issue-Key: s3.directory-bucket-config-on-name-without-x-s3-suffix-rejected|run#12|AssertionError|assert got == ("MalformedXML", "The XML you provided was not well-formed or did not validate "
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# s3: 2 net-new causes — CopyObject echoes the source's composite multipart ETag instead of storing a single-part copy, and a name/CreateBucketConfiguration shape mismatch is refused InvalidBucketName instead of MalformedXML

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyObject

## Description
Two distinct root causes under the suite's `s3` heading. Both must be closed before this issue is submitted.

Cause 1 of 2: CopyObject of a multipart-uploaded source reports (and stores) the source's composite `md5-of-md5s-<partcount>` ETag instead of the single-part plain-MD5 ETag of the copy.
  AWS: Smithy: `CopyObject` returns `CopyObjectOutput.CopyObjectResult` (httpPayload) whose `ETag` member carries the ETag of the newly written object; the operation's HTTP binding is `PUT /{Bucket}/{Key+}?x-id=CopyObject` with success code 200. Recorded behavior: a server-side copy writes a NEW, single-part object, so its ETag is the plain hex MD5 of the copied bytes wrapped in double quotes and carries NO `-<partcount>` suffix, whatever the source was. The format is fixed — `"` + 32 lowercase hex digits + `"`; the digits themselves come from the copied bytes.
  Emulator: `CopyObjectResult.ETag` is the SOURCE object's composite ETag, suffix and all. Replays show `"64901df69b9e8bb2e2f9c02349874970-2"` where the plain MD5 `"358cf407d76108266165766dee82ac5c"` is required, `"508a3ccd48b640c8ef06db0daeadf07e-2"` where `"ae8dc062d4e1d077db63fe9313ff551e"` is required, and `"99e1467f23063cea5bbdeed7bf18c5bd-1"` where `"d7844136bb6090320c16dfae2fa11766"` is required — note the third case copies a ONE-part multipart object and still emits a `-1` suffix.
  Why: comparing two buckets by ETag, and every incremental-sync tool that does so, depends on a server-side copy rewriting the ETag while the bytes stay identical. A client that copies an object and then compares the destination's ETag against the MD5 it computed locally always mismatches, and a client that reads `PartNumber=N` on the copy is told the copy still has parts it does not have.
  Fix: the CopyObject handler and the object-state writer — a copy must materialise a single-part object and recompute its ETag from the copied bytes, rather than carrying the source's part-count ETag across. The open issues about the 5 GiB copy boundary (20261130T223009Z-..., 20261206T220058Z-..., 20261213T211944Z-...) are about a copy producing no answer at all and do not carry these checks' replay keys.
  Traces: s3.copy-object-defaults-to-the-composite-sources-sha256-as-a-full-object-digest, s3.s3-csv-copy-of-a-multipart-csv-is-a-single-part-object, s3.s3-multipart-object-copied-by-copy-object-lists-the-plain-md5-etag

Cause 2 of 2: CreateBucket judges a mismatch between the bucket NAME shape and the CreateBucketConfiguration BODY shape as a bad name instead of a schema mismatch.
  AWS: Smithy: `CreateBucket` takes `Bucket` (httpLabel) and `CreateBucketConfiguration` (httpPayload, xmlName CreateBucketConfiguration); only `BucketAlreadyExists` and `BucketAlreadyOwnedByYou` are modeled, so the refusal codes here are recorded behavior only. Recorded behavior: when the name shape and the configuration body disagree, S3 refuses the REQUEST BODY, answering code `MalformedXML` with the message `The XML you provided was not well-formed or did not validate against our published schema` (entirely fixed text, no request-derived part). This holds in both directions: a directory-bucket-shaped name (`...--x-s3` suffix) sent with a general-purpose `<CreateBucketConfiguration><LocationConstraint>` body, and a general-purpose name (no `--<zone-id>--x-s3` suffix) sent with a Directory `<Bucket><Type>Directory</Type>...` body. Name-shape refusals are a different class and keep their own codes — `InvalidBucketName` / 'The specified bucket is not valid.' for structurally invalid names, `AccessDenied` for reserved prefixes and suffixes.
  Emulator: both directions answer code `InvalidBucketName` with the message `The specified bucket is not valid.` — the name-shape verdict is reached first and the body is never validated against the schema.
  Why: a client is told the name it chose is illegal when the name is legal and the BODY is what does not match it. Directory-bucket provisioning code then renames or gives up instead of correcting the CreateBucketConfiguration it sent, and the two refusal classes (bad name vs bad body) can no longer be told apart.
  Fix: the CreateBucket handler's validation order — the name/configuration pairing must be validated as a payload-schema check that raises MalformedXML with AWS's fixed message, and must be evaluated before (and separately from) the name-validity check that raises InvalidBucketName.
  Traces: s3.create-bucket-reserved-prefix-or-suffix-rejected, s3.directory-bucket-config-on-name-without-x-s3-suffix-rejected

## Evidence
Cause 1 — CopyObject ETag:
  s3.copy-object-defaults-to-the-composite-sources-sha256-as-a-full-object-digest
    expected: CopyObjectResult.ETag == '"358cf407d76108266165766dee82ac5c"' (plain MD5, no part-count suffix)
    actual:   '"64901df69b9e8bb2e2f9c02349874970-2"'
  s3.s3-csv-copy-of-a-multipart-csv-is-a-single-part-object
    expected: a copied SSE-S3 object's ETag is the MD5 of its bytes "ae8dc062d4e1d077db63fe9313ff551e"
    actual:   '"508a3ccd48b640c8ef06db0daeadf07e-2"'
  s3.s3-multipart-object-copied-by-copy-object-lists-the-plain-md5-etag
    expected: plain MD5 '"d7844136bb6090320c16dfae2fa11766"'
    actual:   '"99e1467f23063cea5bbdeed7bf18c5bd-1"'
  (hex digests above are one run's values; the requirement is the FORMAT — quoted 32-hex-digit MD5 of the copied bytes with no -N suffix.)

Cause 2 — CreateBucket name/body mismatch:
  s3.create-bucket-reserved-prefix-or-suffix-rejected — CreateBucket(Bucket='<base>--x-s3', CreateBucketConfiguration={'LocationConstraint': <region>})
    expected: ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema')
    actual:   ('InvalidBucketName', 'The specified bucket is not valid.')
  s3.directory-bucket-config-on-name-without-x-s3-suffix-rejected — CreateBucket(Bucket='<base>-plain', CreateBucketConfiguration={'Bucket': {'Type': 'Directory', ...}, 'Location': {...}})
    expected: ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema')
    actual:   ('InvalidBucketName', 'The specified bucket is not valid.')

## Steps to Reproduce
Cause 1:
1. Create a bucket. Start a multipart upload and write two parts (a >=5 MiB lead part and a smaller tail part), complete it.
2. CopyObject that key to a new key in the same bucket with no checksum or metadata directives.
3. Read CopyObjectResult.ETag (and HeadObject on the destination): it is the source's '<md5-of-md5s>-2' instead of the quoted plain MD5 of the copied bytes. Repeat with a one-part multipart source — the copy still reports a '-1' suffix.

Cause 2:
4. CreateBucket with Bucket='<valid-base>--x-s3' and CreateBucketConfiguration={'LocationConstraint': '<region>'} — the refusal is InvalidBucketName instead of MalformedXML.
5. CreateBucket with a name lacking the '--<zone-id>--x-s3' suffix and a Directory CreateBucketConfiguration — the refusal is again InvalidBucketName instead of MalformedXML.
