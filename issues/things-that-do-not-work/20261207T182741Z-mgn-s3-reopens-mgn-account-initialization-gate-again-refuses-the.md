Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn__s3.import-inventory-creates-associated-wave-and-application mgn__s3.start-import-reused-token-other-source-rejected mgn__s3.exported-inventory-reimport-updates-application-in-place mgn__s3.start-export-non-csv-key-rejected
Issue-Key: mgn__s3|StartImport|UninitializedAccountException
Issue-Key: mgn|CreateWave|UninitializedAccountException
Issue-Key: mgn|StartExport|UninitializedAccountException
Issue-Commit: 4ad51879d023d409424dc997cc31f008049677ee

# REOPENS: mgn account-initialization gate again refuses the served account — CreateWave, StartImport and StartExport all answer UninitializedAccountException, so the whole S3 inventory import/export flow is unreachable

> _Note: this issue was identified against the code base at commit `4ad51879d023d409424dc997cc31f008049677ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartImport

## Description
REOPENS 20261202T102710Z-mgn-s3-reopens-mgn-startimport-still-refuses-the-s3-inventory.md: its fix left the call refused. The gate has flipped back: the subsequent fix of 20261204T172452Z-mgn-account-initialization-gate-never-refuses-the-served.md (which asked the gate to be able to refuse) now refuses the one account this emulator serves, so every gated mgn control-plane operation is refused again. This is not a new defect, it is the same refusal under a new owner.

This issue carries 1 root cause.

Cause 1 of 1: the account-initialization gate refuses the account the emulator serves, so CreateWave, StartImport and StartExport are all refused with UninitializedAccountException on their first call. Failing check ids for this cause: mgn__s3.import-inventory-creates-associated-wave-and-application, mgn__s3.start-import-reused-token-other-source-rejected, mgn__s3.exported-inventory-reimport-updates-application-in-place, mgn__s3.start-export-non-csv-key-rejected.

AWS: Smithy com.amazonaws.mgn models UninitializedAccountException (httpError 400) on all three operations, but only as the answer for an account the service has NOT been initialized in. StartImport: POST /StartImport, success 202, input clientToken (@idempotencyToken, @length 0..64), s3BucketSource (required), tags (@length 0..50); output importTask; errors ConflictException(409), ResourceNotFoundException(404), ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400). StartExport: POST /StartExport, success 202, input s3Bucket (required, @pattern ^[a-zA-Z0-9.\-_]{1,255}$) and s3Key (required, @pattern ^[^\x00]{1,1020}\.csv$); errors ServiceQuotaExceededException(402), UninitializedAccountException(400), ValidationException(400). CreateWave: POST /CreateWave, success 201, input name (required, @length 1..256, @pattern ^[^\s\x00]( *[^\s\x00])*$); errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400). All four checks declare the prerequisite tag requires:mgn-initialized, i.e. they run against an onboarded account and never call InitializeService; recorded behavior on such an account is that these calls are ACCEPTED — CreateWave answers 201 with a minted wave-[0-9a-zA-Z]{17} waveID, StartImport answers 202 with an importTask that settles SUCCEEDED, StartExport answers 202 with an exportTask that settles SUCCEEDED — and the gate is never the answer. The refusals those checks then assert are the operations' own: a replayed clientToken with a different s3BucketSource is ConflictException with the fixed message "Arguments on this idempotent request are inconsistent with arguments used in previous request(s).", and a StartExport s3Key that does not end in .csv is BadRequestException with the fixed message "Invalid request body" (recorded behavior for the wire code; the variable parts of these flows — bucket name, object key, wave/application names, importID/exportID — come from the request and the emulator's state, never from one recording).

Emulator: every one of the four checks aborts on its first gated call with HTTP 400, error code UninitializedAccountException and the message "Account not initialized" (the whole message is fixed text, so the divergence is the refusal itself, not its wording). Replay details: "botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateWave operation: Account not initialized", and the same for StartImport (twice) and StartExport. Because the gate answers first, nothing downstream is observed: no 202 importTask or exportTask, no SUCCEEDED summary counts, no ListImportErrors read, no wave/application creation, and neither the ConflictException idempotency wording nor the BadRequestException .csv-key refusal (which the model's @pattern on s3Key makes a validation concern that must be reached before any account check).

Why: a client working in the single account this emulator serves — an account that needs no InitializeService call — is told at its very first call to initialize an account that is already onboarded. The bulk wave/application control plane and the entire documented export/edit/re-import workflow are unreachable, and error handling that keys on the gate (initialize, then retry) loops forever because the served account can never satisfy it.

Fix: the account-initialization gate in this crate's state — the default contents of the initialized-accounts set and the is_initialized() predicate that every handler modeling UninitializedAccountException reads. The single account the emulator serves must pass the gate from the moment the store exists, while an account named by an explicit accountID member (one the emulator holds no credentials for) must still answer the modeled UninitializedAccountException; InitializeService must keep being able to conclude in the modeled ValidationException. The handlers themselves (CreateWave, StartImport token replay/quota/sheet read, StartExport key validation and task settlement) need only to become reachable, and StartExport must apply its s3Key @pattern validation ahead of any account check.

Traces: mgn__s3.import-inventory-creates-associated-wave-and-application and mgn__s3.start-import-reused-token-other-source-rejected (both abort on the first StartImport); mgn__s3.exported-inventory-reimport-updates-application-in-place (aborts on CreateWave); mgn__s3.start-export-non-csv-key-rejected (aborts on the control StartExport). Prior owners of this same refusal, all marked fixed: 20261130T003255Z-mgn-s3-reopens-mgn-s3-inventory-import-export-flow-still.md, 20261202T102710Z-mgn-s3-reopens-mgn-startimport-still-refuses-the-s3-inventory.md, 20261204T172452Z-mgn-account-initialization-gate-never-refuses-the-served.md. The still-open 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md describes the opposite polarity (gate never refuses) and does not cover these checks.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading mgn__s3 — 4 failing checks, none marked ALREADY FILED and none marked OWNED, all with the same refusal.

[error] mgn__s3.exported-inventory-reimport-updates-application-in-place
  botocore.errorfactory.UninitializedAccountException: An error occurred (UninitializedAccountException) when calling the CreateWave operation: Account not initialized
  Expected (AWS, onboarded account): HTTP 201 with a minted waveID matching ^wave-[0-9a-zA-Z]{17}$ and the request's name/description echoed.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized'.

[error] mgn__s3.import-inventory-creates-associated-wave-and-application
  botocore.errorfactory.UninitializedAccountException: ... when calling the StartImport operation: Account not initialized
  Expected (AWS): HTTP 202 with importTask echoing s3BucketSource; the task settles SUCCEEDED and the sheet's wave and application exist.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized'.

[error] mgn__s3.start-import-reused-token-other-source-rejected
  botocore.errorfactory.UninitializedAccountException: ... when calling the StartImport operation: Account not initialized
  Expected (AWS): first StartImport 202/SUCCEEDED; same clientToken with a different s3Key refused ConflictException 'Arguments on this idempotent request are inconsistent with arguments used in previous request(s).' starting nothing; token replayed unchanged returns the first importID.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized', on the first StartImport.

[error] mgn__s3.start-export-non-csv-key-rejected
  botocore.errorfactory.UninitializedAccountException: ... when calling the StartExport operation: Account not initialized
  Expected (AWS): StartExport(s3Key='<prefix>/<name>.csv') -> 202 settling SUCCEEDED; StartExport with the same name ending '.txt' refused ('BadRequestException', 'Invalid request body') with nothing written and no extra export task.
  Actual (emulator): HTTP 400, code UninitializedAccountException, message 'Account not initialized', on the control StartExport.

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): CreateWave POST /CreateWave code 201, errors ConflictException(409)/ServiceQuotaExceededException(402)/UninitializedAccountException(400); StartImport POST /StartImport code 202, errors ConflictException(409)/ResourceNotFoundException(404)/ServiceQuotaExceededException(402)/UninitializedAccountException(400)/ValidationException(400); StartExport POST /StartExport code 202, s3Key @pattern ^[^\x00]{1,1020}\.csv$, errors ServiceQuotaExceededException(402)/UninitializedAccountException(400)/ValidationException(400).

All four checks carry the harness tag requires:mgn-initialized and none of them calls InitializeService.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout. Do NOT call mgn InitializeService — the checks model an account that is already onboarded.
2. Call mgn CreateWave(name='<any valid name>'). The emulator answers HTTP 400 / UninitializedAccountException / 'Account not initialized'; AWS answers 201 with a minted waveID.
3. Create an S3 bucket, PutObject a one-row inventory CSV, and call mgn StartImport(s3BucketSource={s3Bucket,s3Key}). Same 400 / UninitializedAccountException; AWS answers 202 with an importTask that settles SUCCEEDED and creates the sheet's wave and application.
4. Call mgn StartExport(s3Bucket=<bucket>, s3Key='reports/inventory.csv'). Same 400 / UninitializedAccountException; AWS answers 202 with an exportTask that settles SUCCEEDED. Then call StartExport with s3Key='reports/inventory.txt': AWS refuses it ('BadRequestException', 'Invalid request body') and writes nothing — that refusal is currently unreachable behind the gate.
5. Re-replay mgn__s3.import-inventory-creates-associated-wave-and-application, mgn__s3.start-import-reused-token-other-source-rejected, mgn__s3.exported-inventory-reimport-updates-application-in-place and mgn__s3.start-export-non-csv-key-rejected; ALL FOUR must pass before closing.
