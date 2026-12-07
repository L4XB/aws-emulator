Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.complete-multipart-empty-parts-list-rejected s3.complete-multipart-with-an-empty-part-list-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.complete-multipart-empty-parts-list-rejected|run#16|AssertionError|assert answer == ("MalformedXML", _MALFORMED, 400), (
Issue-Key: s3.complete-multipart-with-an-empty-part-list-rejected|run#14|AssertionError|assert got == want, f"a completion naming no parts gave {got!r}, expected {want!r}"
Issue-Commit: 674317b97fc776176c916759a2ea6cd07dbd6b4a

# s3: CompleteMultipartUpload with an empty part list is refused InvalidRequest "You must specify at least one part" instead of AWS's MalformedXML

> _Note: this issue was identified against the code base at commit `674317b97fc776176c916759a2ea6cd07dbd6b4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteMultipartUpload

## Description
This issue carries ONE net-new root cause, grounded in two failing checks that both fail on the identical refusal. Neither was marked ALREADY FILED or OWNED by the replay report. The open issue 20261129T083755Z-s3-directory-bucket-unsupported-feature-refusals-createsession-encryption.md touches multipart semantics on DIRECTORY buckets and does not carry either replay key; these two checks use ordinary general-purpose buckets. The fixed issues 20261118T141719Z-s3-multipart-upload-plane-listparts-omits-the-pagination.md and 20261204T180207Z-s3-response-metadata-and-refusal-classification-diverge-on.md are adjacent (per-part checksums, response metadata) but neither addresses the empty-part-list refusal class; they are named only for the neighbourhood.

Cause 1 of 1: CompleteMultipartUpload classifies a request whose CompleteMultipartUpload body carries no Part element as a semantic InvalidRequest with an emulator-authored sentence, where AWS treats it as a body that does not validate against the published schema and answers MalformedXML. Failing checks: s3.complete-multipart-empty-parts-list-rejected, s3.complete-multipart-with-an-empty-part-list-rejected.

AWS: Smithy com.amazonaws.s3#CompleteMultipartUpload is POST /{Bucket}/{Key+}?uploadId=..., with MultipartUpload (xmlName CompleteMultipartUpload) as the httpPayload, and models NO errors at all, so the error class is recorded behavior only. Both recordings pin the same answer for a payload whose part list is empty: HTTP 400, error Code "MalformedXML", error Message "The XML you provided was not well-formed or did not validate against our published schema". That message is entirely fixed text for this error class — it interpolates nothing from the request or from state, so it must be reproduced verbatim. The refusal is also side-effect free: the key stays absent (GetObject answers 404 NoSuchKey "The specified key does not exist.", HeadObject answers 404 Not Found), the open upload survives and ListParts still reports the uploaded part with its PartNumber, ETag and Size, and a subsequent completion naming that part succeeds and stores the part's bytes.

Emulator: the call is refused with HTTP 400 but Code "InvalidRequest" and Message "You must specify at least one part". Both checks compare the refusal triple/pair and stop there:
  - s3.complete-multipart-empty-parts-list-rejected: expected ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema', 400); got ('InvalidRequest', 'You must specify at least one part', 400).
  - s3.complete-multipart-with-an-empty-part-list-rejected: expected ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema'); got ('InvalidRequest', 'You must specify at least one part').
The status is right; the error code and the message are not. Because both checks abort at that assertion, the follow-on requirements (key absent, part retained in the open upload, later completion storing the part's bytes) were not exercised in this run and are unverified either way.

Why: a client branches on the error CODE. Code-driven retry/repair logic keys MalformedXML to "my request body is wrong, rebuild the manifest" while InvalidRequest is a broad semantic class that many S3 operations use for conditions that are not body-shape problems; SDK and tooling error mappers, CLI exit-code handling and log-based alerting therefore route this failure differently against the emulator than against AWS. The invented sentence also breaks any assertion or message-matching on AWS's documented text.

Fix: the CompleteMultipartUpload handler's payload validation in the s3 service crate — the empty-part-list case must be classified as the XML-payload schema-validation refusal (Code MalformedXML, the fixed MalformedXML sentence, HTTP 400) rather than as a semantic InvalidRequest with a hand-written message, and must remain side-effect free (upload and its parts kept, no object created).

Traces: s3.complete-multipart-empty-parts-list-rejected and s3.complete-multipart-with-an-empty-part-list-rejected (replay report, service heading s3).

## Evidence
Failing check 1 (verdict: mismatch): s3.complete-multipart-empty-parts-list-rejected
  File "check_s3_complete_multipart_empty_parts_list_rejected.py", line 77, in run
  assert answer == ("MalformedXML", _MALFORMED, 400)
  AssertionError: an empty part list must be refused MalformedXML/400; got ('InvalidRequest', 'You must specify at least one part', 400)

Failing check 2 (verdict: mismatch): s3.complete-multipart-with-an-empty-part-list-rejected
  File "check_s3_complete_multipart_with_an_empty_part_list_rejected.py", line 74, in run
  assert got == want
  AssertionError: a completion naming no parts gave ('InvalidRequest', 'You must specify at least one part'), expected ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema')

Expected per the recordings (CompleteMultipartUpload models no errors, so this is recorded behavior):
  HTTP status 400
  Error Code: MalformedXML
  Error Message: The XML you provided was not well-formed or did not validate against our published schema   <- fixed text in full; no request- or state-derived parts
Actual from the emulator:
  HTTP status 400 (correct)
  Error Code: InvalidRequest
  Error Message: You must specify at least one part

Both checks set up the same shape: a general-purpose bucket, CreateMultipartUpload on one key, a single UploadPart (PartNumber 1), ListParts confirming that one part, then CompleteMultipartUpload with MultipartUpload={"Parts": []}. Each then goes on to require that the key does not exist (GetObject 404 NoSuchKey "The specified key does not exist." / HeadObject 404 Not Found), that ListParts still shows (1, <etag>, <size>), and that completing with that part stores exactly the uploaded bytes — none of which was reached, because both aborted on the refusal classification above.

## Steps to Reproduce
Boot the emulator and replay s3.complete-multipart-empty-parts-list-rejected and s3.complete-multipart-with-an-empty-part-list-rejected from suite simparity-behavioral-aws-v1, or by hand:
1. s3:CreateBucket (general-purpose bucket; add CreateBucketConfiguration.LocationConstraint outside us-east-1).
2. s3:CreateMultipartUpload(Bucket=<bucket>, Key=<key>) -> UploadId.
3. s3:UploadPart(Bucket=<bucket>, Key=<key>, UploadId=<id>, PartNumber=1, Body=<a few KiB>) -> ETag. s3:ListParts shows that one part.
4. s3:CompleteMultipartUpload(Bucket=<bucket>, Key=<key>, UploadId=<id>, MultipartUpload={"Parts": []}) — i.e. a CompleteMultipartUpload XML payload with no Part element.
   AWS: HTTP 400, Code MalformedXML, Message "The XML you provided was not well-formed or did not validate against our published schema".
   Emulator: HTTP 400, Code InvalidRequest, Message "You must specify at least one part".
5. Then confirm the refusal was side-effect free: s3:GetObject(<bucket>,<key>) -> 404 NoSuchKey "The specified key does not exist."; s3:HeadObject -> 404 Not Found; s3:ListParts still reports (PartNumber 1, <etag>, <size>); and s3:CompleteMultipartUpload naming that one part succeeds and GetObject returns exactly the uploaded bytes.
