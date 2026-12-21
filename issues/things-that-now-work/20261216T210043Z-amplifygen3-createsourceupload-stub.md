Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifygen3.presigned-upload-of-other-zip-rejected amplifygen3.source-upload-records-presigned-zip-size amplifygen3.source-upload-records-the-size-of-the-zip-put-to-its-url amplifygen3.source-upload-url-refuses-a-zip-that-differs-from-its-digest
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|CreateSourceUpload|NotImplemented
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# Implement amplifygen3 CreateSourceUpload: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSourceUpload

## Description
`CreateSourceUpload` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-amplifygen3-omega/src/ops/create_source_upload.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `CreateSourceUpload` call, so each one unblocks only when `CreateSourceUpload` works: `amplifygen3.presigned-upload-of-other-zip-rejected`, `amplifygen3.source-upload-records-presigned-zip-size`, `amplifygen3.source-upload-records-the-size-of-the-zip-put-to-its-url`, `amplifygen3.source-upload-url-refuses-a-zip-that-differs-from-its-digest`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-amplifygen3-omega/src/ops/create_source_upload.rs`. Replaying the corpus, the emulator refused the `CreateSourceUpload` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateSourceUpload operation: operation CreateSourceUpload is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the amplifygen3 emulator
Call CreateSourceUpload and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
