Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.attached-file-upload-serves-bytes-then-deleted-file-refused
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect.attached-file-upload-serves-bytes-then-deleted-file-refused|run#58|AssertionError|assert re.fullmatch(_UNFOUND, errors[0][2] or "") and never in errors[0][2], (
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 2f3a4ffa932544e9e3d034d2c7d816cfd2efe7fc

# connect BatchGetAttachedFileMetadata reports an unresolvable FileId with the single-read not-found message instead of AWS's "Failed to find resource for fileId: <fileId>"

> _Note: this issue was identified against the code base at commit `2f3a4ffa932544e9e3d034d2c7d816cfd2efe7fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetAttachedFileMetadata

## Description
Cause 1 of 1: the per-file error entry BatchGetAttachedFileMetadata returns for a FileId it cannot resolve carries the wrong ErrorMessage sentence.

Failing check ids for this cause: connect.attached-file-upload-serves-bytes-then-deleted-file-refused

AWS: BatchGetAttachedFileMetadata answers 200 and reports, per requested FileId, either an entry in `Files` or an entry in `Errors`. Smithy (services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json): AttachedFileError has members ErrorCode ("Status code describing the failure"), ErrorMessage ("Why the attached file couldn't be retrieved") and FileId; BatchGetAttachedFileMetadataResponse has Files (AttachedFilesList) and Errors (AttachedFileErrorsList). The model fixes no text for ErrorMessage, so the wording is recorded behavior only: for an identifier that names no attached file of the AssociatedResourceArn, AWS sets ErrorCode "404" and ErrorMessage to the fixed text `Failed to find resource for fileId: ` followed by the requested FileId. The fixed part of that message is the sentence `Failed to find resource for fileId: `; the only variable part is the FileId, taken verbatim from the request's FileIds entry. This is the batch's OWN sentence and is distinct from the single-read refusal: GetAttachedFile on the same identifier is refused 404 ResourceNotFoundException with message `Resource not found` (which the emulator already gets right — that assertion passes).

The same wording is required for both classes of unresolvable identifier the operation sees: an id that was never issued, and an id whose file DeleteAttachedFile has since removed. Both are "no file of this resource under that id" and both take the same ErrorCode/ErrorMessage pair.

Emulator: ErrorCode is correct ("404") and the FileId echo is correct, but ErrorMessage is the single-read not-found sentence with the id appended. The replay shows, for a freshly generated UUID that was never issued as a FileId:
  expected ErrorMessage: "Failed to find resource for fileId: <requested FileId>"
  actual   ErrorMessage: "Attached file not found: 02455e27-4ef4-4678-8c67-5e986c2c0f74"
so the check fails with `AssertionError: the never-issued id's ErrorMessage is 'Attached file not found: 02455e27-4ef4-4678-8c67-5e986c2c0f74'`. (The uuid in that line is the per-run generated id and is not part of the requirement; the diverging fixed text is `Attached file not found: ` where AWS words it `Failed to find resource for fileId: `.) Because the handler takes the message from one shared helper, the deleted-file read later in the same check would diverge identically — it is one cause, not two.

Why: a client that distinguishes per-file batch failures by their message — logging, surfacing the reason to an agent, or matching the documented sentence to decide whether to re-issue an upload versus treat the id as malformed — reads a sentence AWS never emits. The batch's per-file reason is also made indistinguishable from the single-read refusal, collapsing two refusals AWS words differently into one.

Fix: the BatchGetAttachedFileMetadata handler's per-file error construction. It currently sources ErrorMessage from the single-read not-found helper (`crate::state::attached_file_not_found(file_id).message`) rather than from the batch's own fixed sentence; the batch needs its own message template parameterised on the requested FileId, leaving the ResourceNotFoundException helper to keep serving GetAttachedFile/DeleteAttachedFile unchanged.

Traces: connect.attached-file-upload-serves-bytes-then-deleted-file-refused (assertion at check line 351, on the Errors entry for the never-issued id). Handler: services/service-com-amazonaws-connect-amazonconnectservice/src/ops/batch_get_attached_file_metadata.rs:187-192.

## Evidence
Check: connect.attached-file-upload-serves-bytes-then-deleted-file-refused [mismatch]

Request: BatchGetAttachedFileMetadata(InstanceId=<instance>, AssociatedResourceArn=<task contact ARN>, FileIds=[<uploaded, APPROVED FileId>, <freshly generated UUID never issued as a FileId>])

HTTP status 200 and Files are correct; Errors[0].FileId and Errors[0].ErrorCode are correct:
  Errors[0].FileId    = the never-issued id        (correct)
  Errors[0].ErrorCode = "404"                      (correct)

ErrorMessage diverges:
  Expected (AWS): "Failed to find resource for fileId: <requested FileId>"
                  fixed text: "Failed to find resource for fileId: "
                  variable:   the FileId copied from the request's FileIds entry
  Actual (emulator): "Attached file not found: <requested FileId>"
                  fixed text: "Attached file not found: "

Replay assertion:
  File "check_connect_attached_file_upload_serves_bytes_then_deleted_file_refused.py", line 351, in run
    assert re.fullmatch(_UNFOUND, errors[0][2] or "") and never in errors[0][2]
  AssertionError: the never-issued id's ErrorMessage is 'Attached file not found: 02455e27-4ef4-4678-8c67-5e986c2c0f74'
where _UNFOUND = r"Failed to find resource for fileId: [0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}".

Contrast that the emulator already serves correctly, showing the two refusals must differ:
  GetAttachedFile(<deleted FileId>) -> ("ResourceNotFoundException", "Resource not found", 404)  (matches AWS)

Source of the divergence, services/service-com-amazonaws-connect-amazonconnectservice/src/ops/batch_get_attached_file_metadata.rs:187-192:
    None => errors.push(AttachedFileError {
        error_code: Some(FILE_NOT_FOUND_CODE.to_string()),
        error_message: crate::state::attached_file_not_found(file_id).message,
        file_id: Some(file_id.clone()),
    }),
The batch borrows the single-read helper's message instead of its own sentence, so every unresolvable id in the batch (never-issued or deleted) gets the wrong text.

## Steps to Reproduce
1. CreateInstance (IdentityManagementType=CONNECT_MANAGED) and wait for InstanceStatus ACTIVE.
2. Create an S3 bucket and AssociateInstanceStorageConfig(ResourceType=ATTACHMENTS, StorageType=S3) for the instance.
3. CreateHoursOfOperation, CreateQueue and CreateContactFlow, then StartTaskContact against that flow; take the contact ARN from DescribeContact.
4. StartAttachedFileUpload(InstanceId, FileName="delivery-note.txt", FileSizeInBytes=<len>, FileUseCaseType=ATTACHMENT, AssociatedResourceArn=<contact ARN>), PUT the bytes to UploadUrlMetadata.Url, then CompleteAttachedFileUpload. Poll GetAttachedFile until FileStatus is APPROVED.
5. Call BatchGetAttachedFileMetadata(InstanceId, AssociatedResourceArn=<contact ARN>, FileIds=[<the APPROVED FileId>, <a freshly generated UUID that was never issued>]).
6. Inspect Errors[0]: ErrorCode is "404" and FileId echoes the never-issued id (both correct), but ErrorMessage reads "Attached file not found: <id>" where AWS returns "Failed to find resource for fileId: <id>".
7. DeleteAttachedFile on the real FileId, then call BatchGetAttachedFileMetadata again with FileIds=[<that FileId>]: Files is [] and Errors[0].ErrorCode is "404", but ErrorMessage carries the same wrong sentence (same helper, same cause).
