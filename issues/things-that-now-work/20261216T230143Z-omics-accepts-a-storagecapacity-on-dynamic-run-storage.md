Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: omics.create-workflow-storage-capacity-refused-for-dynamic-only omics.delete-reference-store-holding-reference-rejected
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics.create-workflow-storage-capacity-refused-for-dynamic-only|_refusal#8|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: omics.delete-reference-store-holding-reference-rejected|_refused#5|AssertionError|raise AssertionError(f"the read was expected to be refused but returned {resp!r}")
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# omics accepts a storageCapacity on DYNAMIC run storage and deletes a reference store that still holds an ACTIVE reference

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteReferenceStore

## Description
Two HealthOmics refusal paths are missing: a request AWS rejects with 400 ValidationException is accepted, and a destructive call AWS blocks with 409 ConflictException succeeds and removes a non-empty store. Two causes.

Cause 1 of 2: CreateWorkflow accepts storageCapacity together with storageType=DYNAMIC.
AWS: Smithy: CreateWorkflow (POST /workflow, 201) declares storageType (StorageType) and storageCapacity (Integer, range 0-100000) as independent members and models ValidationException with httpError 400; the model does not encode the cross-member rule, so the refusal is recorded behavior: a request naming storageType DYNAMIC and any storageCapacity is refused with HTTP 400, error code ValidationException and the message "You cannot set the storage capacity for workflows that use DYNAMIC run storage type. The system automatically adjusts the storage size as required during the run." The whole message is fixed text for this error class - no part of it comes from the request. The same request without storageCapacity is accepted and reads back storageType DYNAMIC with storageCapacity absent, and nothing is created by the refused call.
Emulator: answers HTTP 201 and creates the workflow (status CREATING, id/arn/uuid issued) for storageType=DYNAMIC with storageCapacity set; no error is raised.
Why: a client that sets a capacity on dynamic storage is silently given a workflow whose storage configuration the real service rejects, so the misconfiguration is never reported and the client's validation-error branch never runs; the workflow also leaks into ListWorkflows under a name AWS left unused.
Fix: CreateWorkflow input validation - reject storageCapacity when storageType is DYNAMIC with 400 ValidationException and that fixed message, before any workflow state is written.
Traces: omics.create-workflow-storage-capacity-refused-for-dynamic-only.

Cause 2 of 2: DeleteReferenceStore removes a reference store that still holds an ACTIVE reference instead of refusing.
AWS: Smithy: DeleteReferenceStore (DELETE /referencestore/{id}, empty output) models ConflictException with httpError 409 and ResourceNotFoundException with httpError 404. A store that still holds a reference is refused with HTTP 409, error code ConflictException and the message "The specified resource is associated with other resources and cannot be deleted." - entirely fixed text, no variable parts. The refusal deletes nothing: GetReferenceStore still returns the store, GetReferenceMetadata still reads ACTIVE with the same md5, and GetReference still serves the reference bytes. Only after the reference is deleted does the same call succeed, after which GetReferenceStore and a repeated DeleteReferenceStore answer 404 ResourceNotFoundException with "The specified reference store does not exist."
Emulator: answers HTTP 200 with an empty body and deletes the store while it still holds an ACTIVE reference; no ConflictException is ever produced.
Why: AWS's guard against destroying populated genomics stores is absent, so a client (or an infrastructure teardown run against the emulator) silently destroys a store and its references that the real service would have protected; code that catches ConflictException and empties the store first is never exercised, and the emulator reports a successful teardown for a sequence AWS fails.
Fix: the DeleteReferenceStore handler's pre-delete check against reference-store state - count the store's non-deleted references and raise ConflictException (409) with that fixed message, leaving store and reference state untouched, rather than removing the store.
Traces: omics.delete-reference-store-holding-reference-rejected.

Neither cause is covered by the open issue 20261209T095419Z-omics-validation-and-not-found-paths-accept-invalid.md (ListReadSets/StartReferenceImportJob/TagResource/ListShares/ListReferenceStores) nor by 20261213T073203Z-omics-resourcenotfoundexception-messages-reword-aws-s-fixed-not.md, which is about not-found message wording, not about a missing conflict refusal.

## Evidence
Cause 1: CreateWorkflow(name=<name>, engine="WDL", definitionZip=<zip>, storageType="DYNAMIC", storageCapacity=1200, requestId=<uuid>). Expected: HTTP 400, ("ValidationException", "You cannot set the storage capacity for workflows that use DYNAMIC run storage type. The system automatically adjusts the storage size as required during the run."). Actual: HTTP 201 with {'arn': 'arn:aws:omics:<region>:<account>:workflow/<id>', 'id': <id>, 'status': 'CREATING', 'uuid': ...}; harness reports "expected a refusal, but the call succeeded".

Cause 2: DeleteReferenceStore(id=<store holding one ACTIVE reference>). Expected: HTTP 409, ("ConflictException", "The specified resource is associated with other resources and cannot be deleted."), store and reference still readable afterwards. Actual: HTTP 200 with an empty JSON body ({} , content-length 2) and the store deleted; harness reports "the read was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}".

## Steps to Reproduce
1. Replay check omics.create-workflow-storage-capacity-refused-for-dynamic-only: CreateWorkflow with storageType=STATIC and no capacity (control, reads back STATIC with no storageCapacity), then CreateWorkflow with storageType=DYNAMIC and storageCapacity=1200 - the emulator answers 201 instead of 400 ValidationException and ListWorkflows(name=...) lists the leaked workflow.
2. Replay check omics.delete-reference-store-holding-reference-rejected: stage a FASTA in S3, CreateReferenceStore, StartReferenceImportJob and wait for the reference to reach ACTIVE, then call DeleteReferenceStore on that store - the emulator answers 200 and removes the store instead of 409 ConflictException with the store and reference left intact.
