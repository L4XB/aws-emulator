Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.directory-bucket-delete-objects-with-a-wrong-size-rejected-for-that-key-only s3.directory-bucket-delete-objects-last-modified-time-mismatch-entry-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.directory-bucket-delete-objects-with-a-wrong-size-rejected-for-that-key-only|run#15|AssertionError|assert errors == [("batch/bravo.csv", "412 Precondition Failed", _PRECONDITION)], (
Issue-Key: s3.directory-bucket-delete-objects-last-modified-time-mismatch-entry-rejected|run#12|AssertionError|assert errors == [(guarded, _ENTRY_CODE, _PRECONDITION_MESSAGE)], (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 35e71864f9fb65ae856c4a5ea9dc96ca72e7d251

# s3: DeleteObjects on a directory bucket reports a failed Size/LastModifiedTime precondition with Code 'PreconditionFailed' instead of the HTTP status line '412 Precondition Failed'

> _Note: this issue was identified against the code base at commit `35e71864f9fb65ae856c4a5ea9dc96ca72e7d251`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteObjects

## Description
Cause 1 of 1: the per-key Error.Code the emulator writes for a conditional-delete precondition failure inside a directory-bucket DeleteObjects batch is the wrong token.

AWS:      ObjectIdentifier.Size and ObjectIdentifier.LastModifiedTime are directory-bucket-only conditional members of DeleteObjects (Smithy: com.amazonaws.s3#ObjectIdentifier$Size "If present, the objects are deleted only if its size matches the provided size in bytes" / $LastModifiedTime, timestampFormat http-date, both noted "This functionality is only supported for directory buckets"). When one identifier's Size or LastModifiedTime does not match the stored object, that key alone is refused and reported in the Errors list as an Error element (Smithy: com.amazonaws.s3#Error with members Key, Code, Message; Code is a free-form string that "uniquely identifies an error condition"). For this refusal class on a directory bucket, the recorded AWS response writes the HTTP status line as the code rather than a code word: Code = '412 Precondition Failed' and Message = 'At least one of the pre-conditions you specified did not hold'. Fixed text: the Code string '412 Precondition Failed' and the whole Message sentence. Variable parts: Key, taken from the request identifier that failed. The sibling identifiers whose Size/LastModifiedTime match are deleted in the same call and appear under Deleted.

Emulator: the same batch is refused for the same single key, with the same Message, but Error.Code is 'PreconditionFailed' — a code word, not the status line. Observed entries: ('batch/guarded.bin', 'PreconditionFailed', 'At least one of the pre-conditions you specified did not hold') and ('batch/bravo.csv', 'PreconditionFailed', 'At least one of the pre-conditions you specified did not hold'). The key names are request values, not part of the requirement; the diverging token is the Code. Scoping and message text are already correct — only the code string is wrong.

Why:    a client that branches on the batch Error.Code to tell a precondition failure apart from NoSuchKey, AccessDenied or InternalError sees an unknown code and takes the wrong branch — typically treating the refusal as a retryable or fatal error instead of re-reading the object's current size/mtime and retrying the conditional delete. Code-driven retry and reconciliation logic written against AWS silently stops working.

Fix:     the DeleteObjects handler's per-identifier conditional-delete evaluation for directory buckets, where it builds the Error element for a failed Size/LastModifiedTime precondition — that path must emit the '412 Precondition Failed' status-line form in Error.Code for directory-bucket batch entries.

Traces:  the 2 failing checks under '### s3' listed in trace_ids. Related but not covering: the open issue 20261129T083755Z-s3-directory-bucket-unsupported-feature-refusals-createsession-encryption.md owns other directory-bucket refusal checks (including directory-bucket-delete-objects-size-mismatch-entry-rejected) but does not carry these two replay keys.

## Evidence
Check s3.directory-bucket-delete-objects-with-a-wrong-size-rejected-for-that-key-only:
  Expected Errors == [('batch/bravo.csv', '412 Precondition Failed', 'At least one of the pre-conditions you specified did not hold')]
  Actual   Errors == [('batch/bravo.csv', 'PreconditionFailed', 'At least one of the pre-conditions you specified did not hold')]
  AssertionError: DeleteObjects reported errors [('batch/bravo.csv', 'PreconditionFailed', 'At least one of the pre-conditions you specified did not hold')], expected one 412 Precondition Failed entry for the identifier whose Size was one byte short

Check s3.directory-bucket-delete-objects-last-modified-time-mismatch-entry-rejected:
  Expected one entry for the guarded key with Code '412 Precondition Failed'
  Actual   [('batch/guarded.bin', 'PreconditionFailed', 'At least one of the pre-conditions you specified did not hold')]

In both cases the Key and the Message match AWS and only the Code token diverges: 'PreconditionFailed' where AWS writes '412 Precondition Failed'. The key names shown ('batch/bravo.csv', 'batch/guarded.bin') are request values from these runs, not part of the requirement.

## Steps to Reproduce
1. CreateBucket a directory bucket: Bucket '<prefix>--<az-id>--x-s3' with CreateBucketConfiguration {Location:{Type:AvailabilityZone,Name:<az-id>}, Bucket:{Type:Directory,DataRedundancy:SingleAvailabilityZone}}.
2. PutObject several keys with known bodies; HeadObject one of them to capture its LastModified.
3. Call DeleteObjects with a Delete.Objects list mixing (a) identifiers whose Size / LastModifiedTime match the stored object and (b) one identifier whose Size is one byte short (or whose LastModifiedTime is offset).
4. Read the response Errors list.
Observed: the mismatching key is the only entry in Errors, but with Code 'PreconditionFailed'.
Expected: that entry carries Code '412 Precondition Failed' with Message 'At least one of the pre-conditions you specified did not hold'; the matching keys appear under Deleted.
