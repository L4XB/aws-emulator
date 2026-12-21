Issue-Source: trace-sweep-divergence
Issue-Trace: s3-conditional-deletes
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-conditional-deletes s3-conditional-deletes-versions-and-batches
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Deleted
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error[Key="x1.txt"].Code
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error[Key="x1.txt"].Message
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error[Key="x2.txt"].Code
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error[Key="x2.txt"].Message
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: d873b0503ba9ed9f667c2ff567bf5e336bf7cef6

# S3 DeleteObjects refuses per-object delete entries as NotImplemented

> _Note: this issue was identified against the code base at commit `d873b0503ba9ed9f667c2ff567bf5e336bf7cef6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteObjects

## Description
Three causes in the multi-object delete handler: entries in the Delete document are rejected wholesale as NotImplemented, so objects that exist are not deleted and objects that are missing are mis-reported. All three are service s3 in DeleteObjects; a fixer must close all three.

Cause 1 of 3: entries carrying per-object fields are answered with a NotImplemented error instead of being deleted.
AWS: Smithy: DeleteObjects http POST /{Bucket}?delete, input Delete (required, httpPayload), output (xmlName DeleteResult) carries Deleted (list of DeletedObject, xmlFlattened) and Errors (xmlName Error, xmlFlattened); the operation models no operation-specific errors because per-key outcomes are reported inside the 200 body. For a batch mixing an existing key with a missing key, S3 returns 200 with a Deleted entry whose Key is the deleted object's key, and an Error entry for the missing key with Code 'NoSuchKey' and the fixed message 'The specified key does not exist.' (Error.Key is the key from the request).
Emulator: returns 200 but with NO Deleted entries at all and an Error entry for EVERY requested key, each with Code 'NotImplemented' and 'A form field you provided implies functionality that is not implemented'.
Why: the batch delete silently performs nothing while returning 200 — a client that treats 200 as success leaves objects behind, and the per-key error code it reads is a stub rather than the real outcome.
Fix: the DeleteObjects handler, which must process each Object entry of the Delete document (including its optional per-object members) rather than refusing the batch, and emit one Deleted or one Error per entry.
Traces: s3-conditional-deletes#task#17.

Cause 2 of 3: a successfully deletable key produces no Deleted entry.
AWS: as above, every key the delete succeeds for appears as a DeletedObject in the DeleteResult.Deleted list, with Key set to that key.
Emulator: omits the Deleted entry entirely for a key S3 reports as deleted.
Why: a client reconciling which keys were removed (the documented way to drive a retry of the remainder) sees none and either re-deletes everything or reports a false failure.
Fix: the DeleteObjects handler's result assembly / Deleted list serialization.
Traces: s3-conditional-deletes#task#18.

Cause 3 of 3: missing keys are reported with the NotImplemented stub code instead of NoSuchKey.
AWS: a key absent from the bucket yields an Error entry with Code 'NoSuchKey' and the fixed message 'The specified key does not exist.'; Key is the requested key.
Emulator: yields Code 'NotImplemented' and 'A form field you provided implies functionality that is not implemented' for each such key.
Why: the per-key error code is what clients branch on to decide whether a key was already gone (benign) or the delete must be retried; the stub code makes every missing key look like an unsupported request.
Fix: the per-key error classification in the DeleteObjects handler.
Traces: s3-conditional-deletes-versions-and-batches#task#16.

## Evidence
Cause 1 - expected 200 DeleteResult with Deleted{Key=<existing key>} and Error{Key=<missing key>, Code='NoSuchKey', Message='The specified key does not exist.'}; got 200 with no Deleted and an Error entry per key with Code 'NotImplemented' / 'A form field you provided implies functionality that is not implemented'.
Cause 2 - expected DeleteResult.Deleted{Key=<key>}; got no Deleted member.
Cause 3 - expected per-key Error.Code 'NoSuchKey' and Error.Message 'The specified key does not exist.' for each missing key; got Code 'NotImplemented' and the form-field message for each.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: fixture s3-conditional-deletes step task#17 - POST /{Bucket}?delete with a Delete document mixing an existing key and a missing key; inspect DeleteResult.
3. Cause 2: fixture s3-conditional-deletes step task#18 - POST ?delete for a key that exists; expect a Deleted entry.
4. Cause 3: fixture s3-conditional-deletes-versions-and-batches step task#16 - POST ?delete for keys that do not exist; expect Error.Code NoSuchKey per key.
