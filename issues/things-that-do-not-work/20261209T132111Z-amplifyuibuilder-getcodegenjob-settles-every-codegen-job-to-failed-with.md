Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-codegen-job-start-and-read
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-codegen-job-start-and-read amplifyuibuilder-list-codegen-jobs-after-start
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|GetCodegenJob|2xx->2xx|$.asset
Issue-Key: amplifyuibuilder|GetCodegenJob|2xx->2xx|$.dependencies
Issue-Key: amplifyuibuilder|GetCodegenJob|2xx->2xx|$.status
Issue-Key: amplifyuibuilder|GetCodegenJob|2xx->2xx|$.statusMessage
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# GetCodegenJob settles every codegen job to failed with no asset and no dependencies

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCodegenJob

## Description
One cause.

AWS: the model declares CodegenJob$status as the CodegenJobStatus enum [in_progress, failed, succeeded], with statusMessage, asset (CodegenJobAsset{downloadUrl}) and dependencies (a CodegenDependency list of {name, supportedVersion, isSemVer, reason}) all read-only members (smithy_query query=shape shape=CodegenJob,CodegenJobAsset,CodegenDependency). The recorded wire shows a job started by StartCodegenJob reaching the TERMINAL status "succeeded" without the caller doing anything but polling GetCodegenJob, and the succeeded job carrying: asset.downloadUrl (a URL, per-run value, not asserted); dependencies listing the Amplify UI packages required to run the generated code (recorded: @aws-amplify/ui-react ^6.0.0, aws-amplify ^6.0.0, @aws-amplify/ui-react-storage ^3.0.0, each with isSemVer true and the reason the package is needed); and statusMessage as a JSON document reporting the finished job and an empty codegen-error list (recorded text: {"message":"Finished job","codegenErrors":[]} - fixed text, with codegenErrors holding whatever errors the job produced).
Emulator: GetCodegenJob answers 200 with status "failed", statusMessage "this emulator does not run the Amplify UI code generator, so no code was generated and no asset was published for this job", and no asset and no dependencies member at all. The replay poller gives up on the second attempt because "failed" is a terminal failure for it.
Why: the whole point of a codegen job is to poll it to completion and fetch the generated source. Against this emulator every job that a client starts ends in a permanent failure, so client code that waits for "succeeded", downloads asset.downloadUrl, or installs the reported dependencies can never take its success path, and nothing distinguishes this from a genuine generation error.
Fix: the codegen job's status settle in crate::state (the StoredCodegenJob due-instant transition that settle_codegen_jobs materialises, src/state.rs around StoredCodegenJob::settle / next_status_due) and the CodegenJob projection the GetCodegenJob and ListCodegenJobs handlers report: the owed terminal status must be succeeded, with a statusMessage of the finished-job form, an asset carrying a downloadUrl, and the dependency list.
Traces: amplifyuibuilder-codegen-job-start-and-read#task#4 (also amplifyuibuilder-list-codegen-jobs-after-start#task#5).

## Evidence
Replay of trace set simparity-wire-aws-v1, GetCodegenJob, fixture amplifyuibuilder-codegen-job-start-and-read, step task#4 (2 steps affected), verdict mismatch, status matched 200 -> 200:

  "$.status: value_mismatch (expected 'succeeded', got 'failed')"
  "$.asset: missing (expected {'downloadUrl': '<shaped-not-asserted>'}, got None)"
  "$.statusMessage: value_mismatch (expected '{\"message\":\"Finished job\",\"codegenErrors\":[]}', got 'this emulator does not run the Amplify UI code generator, so no code was generated and no asset was published for this job')"
  "$.dependencies: missing (expected [{'name': '@aws-amplify/ui-react', 'supportedVersion': '^6.0.0', 'isSemVer': True, 'reason': 'Required to leverage Amplify UI primitives, and Amplify Studio component helper functions.'}, {'name': 'aws-amplify', 'supportedVersion': '^6.0.0', 'isSemVer': True, 'reason': 'Required to leverage DataStore.'}, {'name': '@aws-amplify/ui-react-storage', 'supportedVersion': '^3.0.0', 'isSemVer': True, 'reason': 'Required to leverage StorageManager.'}], got None)"
  "$.status: poll: 'failed' is in fail_on after 2 attempt(s) (expected 'succeeded', got 'failed')"

Code evidence: src/state.rs module docs - "The job AWS returns is `in_progress` ... so the service owes it a terminal status without anybody calling again. That owed transition is held as a DUE INSTANT (StoredCodegenJob::next_status_due) and materialised by settle_codegen_jobs"; the terminal status that settle applies is CODEGEN_JOB_FAILED (src/state.rs:262).

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/codegen-jobs with a valid codegenJobToCreate -> 200, job in_progress.
2. GET /app/{appId}/environment/{environmentName}/codegen-jobs/{id} until the status is terminal -> emulator reports status "failed" with the emulator's own statusMessage and no asset/dependencies; the recording reports "succeeded" with asset.downloadUrl, the dependency list and the finished-job statusMessage.
Replay fixtures amplifyuibuilder-codegen-job-start-and-read and amplifyuibuilder-list-codegen-jobs-after-start.
