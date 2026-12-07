Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-inventory-export-import-request-validation-rejected
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-inventory-export-import-request-validation-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.__type
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.message
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.resourceId
Issue-Key: mgn|ListImportErrors|4xx->4xx|$.resourceType
Issue-Key: mgn|ListImportErrors|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListImportErrors|4xx->4xx|status
Issue-Commit: 014a2136a0b446e1a3106ed04f034e88176a7c1b

# mgn ListImportErrors answers UninitializedAccountException instead of the recorded 404 ResourceNotFoundException for an unknown importID

> _Note: this issue was identified against the code base at commit `014a2136a0b446e1a3106ed04f034e88176a7c1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListImportErrors

## Description
This issue carries 1 root cause.

Cause 1 of 1: mgn ListImportErrors, called for an importID that is syntactically valid but names no import, is refused by the account-initialization gate with HTTP 400 / UninitializedAccountException instead of answering the recorded HTTP 404 ResourceNotFoundException. Fixture mgn-inventory-export-import-request-validation-rejected, step task#4.

AWS: Smithy com.amazonaws.mgn#ListImportErrors is POST /ListImportErrors, success code 200, input importID (required, target ImportID, @length min 24 max 24, @pattern ^import-[0-9a-zA-Z]{17}$), maxResults (@range 1..1000) and nextToken (@length 0..2048); the model binds errors UninitializedAccountException (httpError 400) and ValidationException (httpError 400). The model does NOT bind ResourceNotFoundException to this operation, so for the unknown-import case this is recorded behavior only: the recording shows AWS answering HTTP 404 with __type com.amazonaws.mgn#ResourceNotFoundException (Smithy: com.amazonaws.mgn#ResourceNotFoundException, errorKind client, httpError 404, members message/code/resourceId "Resource ID not found error"/resourceType "Resource type not found error"), x-amzn-errortype ResourceNotFoundException, and a body carrying three members: message, resourceId and resourceType. In that message the fixed text is "Import with Id: '" ... "' was not found" and the only variable part is the importID echoed from the request (the recording's import-00000000000000000 is one request's value filling that template, not part of it); resourceId is likewise the importID taken from the request, and resourceType is the fixed literal "Import". UninitializedAccountException is reserved by the model's documentation ("Uninitialized account exception") for an account the service has not been initialized in, which is not the case for the single account this emulator serves.

Emulator: the step answers HTTP 400 with __type com.amazonaws.mgn#UninitializedAccountException, header x-amzn-errortype: UninitializedAccountException and body {"message": "Account not initialized"}. Replay detail: status: expected 404, got 400; $.message value_mismatch (expected "Import with Id: 'import-00000000000000000' was not found", got 'Account not initialized'); $.resourceId missing (expected the request's importID, got None); $.resourceType missing (expected 'Import', got None); $.__type value_mismatch; $headers.x-amzn-errortype shape_mismatch. The whole "Account not initialized" message is fixed text, so the divergence is the refusal itself and the absent not-found shape, not wording of a per-run value.

Why: a client that reads import errors for an import id it no longer holds (a stale id, a typo, an import from another account) gets a 400 telling it to initialize an account that is already onboarded, instead of the 404 that says the import does not exist. Retry-and-initialize error handling loops forever and never terminates, and the resourceId/resourceType members a client uses to report WHICH resource was missing are absent, so the unknown-import branch of the inventory import/export flow is unreachable and unreportable.

Fix: two components in the mgn crate. (1) The account-initialization gate in the crate's state — the predicate every gated handler consults must admit the single account the emulator serves, while still answering the modeled UninitializedAccountException for an account named explicitly that the emulator holds no credentials for. (2) The ListImportErrors handler's lookup path, which must, once past the gate, resolve importID against the stored import tasks and raise ResourceNotFoundException (404) with message "Import with Id: '<importID>' was not found", resourceId = the request's importID and resourceType = "Import", and its serializer must emit the x-amzn-errortype header and the __type com.amazonaws.mgn#ResourceNotFoundException for that error.

Traces: mgn-inventory-export-import-request-validation-rejected#task#4. Related open issues that do NOT cover this step: 20261207T182741Z-mgn-s3-reopens-mgn-account-initialization-gate-again-refuses-the.md describes the same gate refusal but is grounded only in the behavioral checks for CreateWave/StartImport/StartExport and never reaches ListImportErrors or its not-found shape; 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md describes the opposite polarity of the gate. Neither carries this fixture step's replay key.

## Evidence
Wire corpus simparity-wire-aws-v1, fixture mgn-inventory-export-import-request-validation-rejected, step task#4, operation mgn ListImportErrors. Verdict: mismatch. Not marked as blocked by a stub and not owned by any open issue (owned_by: []).

Expected (recorded AWS response):
  HTTP 404
  header x-amzn-errortype: ResourceNotFoundException
  body {"message": "Import with Id: '<importID from request>' was not found", "resourceId": "<importID from request>", "resourceType": "Import", "__type": "com.amazonaws.mgn#ResourceNotFoundException"}

Actual (emulator):
  HTTP 400
  header x-amzn-errortype: UninitializedAccountException
  body {"message": "Account not initialized", "__type": "com.amazonaws.mgn#UninitializedAccountException"}

Replay diff keys: status (404 -> 400), $.message, $.resourceId (missing), $.resourceType (missing), $.__type, $headers.x-amzn-errortype.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): ListImportErrors POST /ListImportErrors code 200, input importID required with @length 24..24 and @pattern ^import-[0-9a-zA-Z]{17}$, bound errors UninitializedAccountException(400) and ValidationException(400); ResourceNotFoundException is modelled with httpError 404 and members message/code/resourceId/resourceType.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay wire fixture mgn-inventory-export-import-request-validation-rejected and observe step task#4.
3. Equivalently by hand: POST /ListImportErrors to the mgn endpoint with body {"importID": "import-00000000000000000"} (any id matching ^import-[0-9a-zA-Z]{17}$ that no stored import task uses), without calling InitializeService first.
4. The emulator answers HTTP 400, x-amzn-errortype: UninitializedAccountException, {"message": "Account not initialized"}. AWS answers HTTP 404, x-amzn-errortype: ResourceNotFoundException, {"message": "Import with Id: '<that importID>' was not found", "resourceId": "<that importID>", "resourceType": "Import"}.
5. Re-replay mgn-inventory-export-import-request-validation-rejected#task#4; it must pass before closing.
