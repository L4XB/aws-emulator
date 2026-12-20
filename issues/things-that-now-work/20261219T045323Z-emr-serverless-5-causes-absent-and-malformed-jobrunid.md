Issue-Source: trace-sweep-divergence
Issue-Trace: emr-serverless-cancel-job-run-refusal-edges
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-serverless-cancel-job-run-refusal-edges emr-serverless-get-dashboard-for-job-run-refusal-edges emr-serverless-get-job-run-application-id-refusals
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless|CancelJobRun|4xx->4xx|$.message
Issue-Key: emr-serverless|CancelJobRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: emr-serverless|CancelJobRun|4xx->4xx|status
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|$.message
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: emr-serverless|GetDashboardForJobRun|4xx->4xx|status
Issue-Key: emr-serverless|GetJobRun|4xx->4xx|$.message
Issue-Key: emr-serverless|GetJobRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: emr-serverless|GetJobRun|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 7f84fe0742d6e214929549681bdb16485e397164

# emr-serverless: 5 causes - absent and malformed jobRunId refusals misreport the missing resource and the error class

> _Note: this issue was identified against the code base at commit `7f84fe0742d6e214929549681bdb16485e397164`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJobRun

## Description
Five net-new root causes in the emr-serverless crate (Cause 1 of 5 .. Cause 5 of 5), all on the job-run-scoped read/cancel path: when the jobRunId in /applications/{applicationId}/jobruns/{jobRunId} cannot be resolved, the emulator reports the WRONG resource as missing (it blames the application, which exists), and for a malformed run id it reports a not-found instead of a validation refusal; GetDashboardForJobRun does the mirror-image thing, reporting a validation refusal where AWS reports not-found. None of these is covered by the open emr-serverless issues 20261216T201334Z-emr-serverless-4-causes-state-gate-refusal-messages (StartJobRun/StartSession/UpdateApplication state-gate wording plus id minting), 20261022T154846Z / 20261024T013257Z / 20261026T072046Z / 20261130T134035Z (the terminal state a job run settles in) or the 20261216T174618Z..20261219T042236Z family (the StopApplication teardown that never completes) - they are named here only for dedup, not as coverage.

Cause 1 of 5 - CancelJobRun for a well-formed but absent jobRunId under an EXISTING application reports the application as missing. Fixture emr-serverless-cancel-job-run-refusal-edges step task#3.
AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json - CancelJobRun DELETE /applications/{applicationId}/jobruns/{jobRunId}, success 200, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400; applicationId and jobRunId are both required @httpLabel members, length 1-64, pattern ^[0-9a-z]+$. The model classifies the error but does not word it; the recorded AWS response for a cancel of a run id that does not exist under an application that DOES exist is HTTP 404 ResourceNotFoundException with message "Job Run with given ID doesn't exist" - that whole sentence is fixed text, interpolating neither the run id nor the application id.
Emulator: answers HTTP 404 with message 'Application does not exist'. The status is right, the named resource is wrong: it reports the path's FIRST segment as absent even though the application resolved, so nothing in the answer says the run id was the unresolvable part.
Why: a client that retries or reconciles on a missing run (poll a cancel until the run is gone, treat an absent run as already-finished) is told instead that its application vanished, and will tear down or re-create the application rather than accept the run's absence. The two conditions require opposite recovery, and the message is the only thing distinguishing them because both share code ResourceNotFoundException and status 404.
Fix: the CancelJobRun handler's resource-resolution path in the emr-serverless ops layer - resolve the application and the job run separately and raise the run-scoped ResourceNotFoundException when the application resolved and the run did not.

Cause 2 of 5 - CancelJobRun with a MALFORMED jobRunId answers ResourceNotFoundException instead of a ValidationException. Fixture emr-serverless-cancel-job-run-refusal-edges step task#4 (same cause also at task#7).
AWS: Smithy: as above, CancelJobRun errors include ValidationException 400. Recorded behavior: a jobRunId that satisfies the modeled pattern/length but is not a well-formed EMR Serverless run id is refused BEFORE lookup with HTTP 400, error type ValidationException, message "Invalid ID: <jobRunId>" - the fixed text is "Invalid ID: " and the only variable part is the offending id copied verbatim from the request path.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message 'Application does not exist' - wrong status class (404 where AWS validates at 400), wrong error code, and again names the application rather than the malformed run id.
Why: 400 ValidationException is non-retryable client-input failure; 404 ResourceNotFoundException is a state condition a client may legitimately wait out. A client handed a 404 for a typo'd or mis-propagated run id polls or re-creates instead of surfacing the bad input, and never sees which id was rejected.
Fix: input validation for the jobRunId path label in the CancelJobRun handler of the emr-serverless ops layer - validate the run id's form and raise ValidationException 400 "Invalid ID: <jobRunId>" ahead of any state lookup.

Cause 3 of 5 - GetDashboardForJobRun classifies an absent job run as a 400 ValidationException instead of a 404 ResourceNotFoundException, and appends a trailing period to the message. Fixture emr-serverless-get-dashboard-for-job-run-refusal-edges step task#3.
AWS: Smithy: GetDashboardForJobRun GET /applications/{applicationId}/jobruns/{jobRunId}/dashboard, success 200 (output url), errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400. Recorded behavior: requesting the dashboard of a run id that does not exist answers HTTP 404, ResourceNotFoundException, message "Job Run with given ID doesn't exist" - entirely fixed text, with NO terminating period.
Emulator: answers HTTP 400 with x-amzn-errortype ValidationException and message "Job Run with given ID doesn't exist." - the right sentence but punctuated with a trailing '.', carried on the wrong status and the wrong error code.
Why: the dashboard URL is normally fetched for a run a client already believes exists, so the refusal is how it learns the run is gone; a 400 ValidationException tells it the REQUEST was malformed, so a retry-on-not-found or a 'run expired' branch never fires and the condition is logged as a client bug. The stray period additionally breaks exact-message matching even for clients that ignore the status.
Fix: the GetDashboardForJobRun handler's run-lookup path in the emr-serverless ops layer - raise the run-scoped ResourceNotFoundException (404) with the message's fixed text and no trailing period.

Cause 4 of 5 - GetJobRun with a MALFORMED jobRunId answers ResourceNotFoundException instead of a ValidationException. Fixture emr-serverless-get-job-run-application-id-refusals step task#3.
AWS: Smithy: GetJobRun GET /applications/{applicationId}/jobruns/{jobRunId}, success 200, errors InternalServerException 500 / ResourceNotFoundException 404 / ValidationException 400; jobRunId required @httpLabel, length 1-64, pattern ^[0-9a-z]+$. Recorded behavior: a jobRunId that is not a well-formed run id is refused with HTTP 400, ValidationException, message "Invalid ID: <jobRunId>" (fixed text "Invalid ID: " plus the id taken from the request path).
Emulator: answers HTTP 404, x-amzn-errortype ResourceNotFoundException, message 'Application does not exist'.
Why: identical to cause 2 but on the read path, which is the one clients poll: a bad run id is reported as a missing application, so a poller loops on a request that can never succeed instead of failing fast on invalid input.
Fix: input validation for the jobRunId path label in the GetJobRun handler of the emr-serverless ops layer - the same run-id form check cause 2 needs, applied before lookup.

Cause 5 of 5 - GetJobRun for a well-formed but absent jobRunId under an EXISTING application reports the application as missing. Fixture emr-serverless-get-job-run-application-id-refusals step task#4.
AWS: Smithy: as in cause 4. Recorded behavior: HTTP 404 ResourceNotFoundException, message "Job Run with given ID doesn't exist" (whole sentence fixed text) when the application resolves and the run id does not - this is also the answer AWS gives when a real run id is read under a DIFFERENT application than the one that owns it, because run ids are scoped to their application.
Emulator: answers HTTP 404 with message 'Application does not exist', naming the resource that did resolve.
Why: this is the refusal that tells a client a run id is not valid under the application it asked about (a mis-routed or cross-application read); hearing that the application is absent sends it to re-create or re-discover the application instead of correcting the run scope, and any assertion on the documented sentence fails.
Fix: the GetJobRun handler's resource-resolution path in the emr-serverless ops layer - same split as cause 1: application-missing and run-missing are distinct refusals and must not share one message.

Across all five causes the requirement is the HTTP status, the x-amzn-errortype error code and the fixed text of the message; the particular ids in the recorded fixtures are per-run values that only fill the "Invalid ID: <jobRunId>" template.

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: 119/127 steps passed (93.7%), 8 mismatched, 1 errored, 5 divergence clusters - all five in emr-serverless, none stub-blocked and none owned by an open issue.

Cause 1 - fixture emr-serverless-cancel-job-run-refusal-edges, step task#3, CancelJobRun, verdict mismatch:
  expected status 404, actual 404
  $.message: value_mismatch (expected "Job Run with given ID doesn't exist", got 'Application does not exist')

Cause 2 - fixture emr-serverless-cancel-job-run-refusal-edges, step task#4 (also affects task#7), CancelJobRun, verdict mismatch:
  status: expected 400, got 404
  $.message: value_mismatch (expected 'Invalid ID: 00sim2realabsentrun0000', got 'Application does not exist')
  $headers.x-amzn-errortype: shape_mismatch (expected the modeled ValidationException shape, got 'ResourceNotFoundException')

Cause 3 - fixture emr-serverless-get-dashboard-for-job-run-refusal-edges, step task#3, GetDashboardForJobRun, verdict mismatch:
  status: expected 404, got 400
  $.message: value_mismatch (expected "Job Run with given ID doesn't exist", got "Job Run with given ID doesn't exist.")
  $headers.x-amzn-errortype: shape_mismatch (expected the modeled ResourceNotFoundException shape, got 'ValidationException')

Cause 4 - fixture emr-serverless-get-job-run-application-id-refusals, step task#3, GetJobRun, verdict mismatch:
  status: expected 400, got 404
  $.message: value_mismatch (expected 'Invalid ID: 00sim2realabsentrun0000', got 'Application does not exist')
  $headers.x-amzn-errortype: shape_mismatch (expected the modeled ValidationException shape, got 'ResourceNotFoundException')

Cause 5 - fixture emr-serverless-get-job-run-application-id-refusals, step task#4, GetJobRun, verdict mismatch:
  expected status 404, actual 404
  $.message: value_mismatch (expected "Job Run with given ID doesn't exist", got 'Application does not exist')

The literal id '00sim2realabsentrun0000' is the fixture's chosen value and only fills the variable slot of "Invalid ID: <jobRunId>"; the statuses (400 vs 404), the error codes (ValidationException vs ResourceNotFoundException) and the fixed sentences are the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at its data listener.
2. emr-serverless CreateApplication(type='SPARK', a valid releaseLabel, clientToken=...) and poll GetApplication until application.state == 'CREATED'. Keep that applicationId - it exists for every step below.
3. Cause 1: CancelJobRun(applicationId=<that application>, jobRunId=<a well-formed run id that was never started, e.g. 16 lowercase alphanumerics>). Observe HTTP 404 with message 'Application does not exist'; expected HTTP 404 ResourceNotFoundException "Job Run with given ID doesn't exist".
4. Cause 2: CancelJobRun(applicationId=<that application>, jobRunId='00sim2realabsentrun0000') - an id that satisfies pattern ^[0-9a-z]+$ but is not a well-formed run id. Observe HTTP 404 ResourceNotFoundException 'Application does not exist'; expected HTTP 400 ValidationException 'Invalid ID: 00sim2realabsentrun0000'.
5. Cause 3: GetDashboardForJobRun(applicationId=<that application>, jobRunId=<a well-formed but absent run id>). Observe HTTP 400 ValidationException "Job Run with given ID doesn't exist."; expected HTTP 404 ResourceNotFoundException "Job Run with given ID doesn't exist" (no trailing period).
6. Cause 4: GetJobRun(applicationId=<that application>, jobRunId='00sim2realabsentrun0000'). Observe HTTP 404 ResourceNotFoundException 'Application does not exist'; expected HTTP 400 ValidationException 'Invalid ID: 00sim2realabsentrun0000'.
7. Cause 5: GetJobRun(applicationId=<that application>, jobRunId=<a well-formed but absent run id>). Observe HTTP 404 'Application does not exist'; expected HTTP 404 ResourceNotFoundException "Job Run with given ID doesn't exist".
8. Or replay the corpus: fixtures emr-serverless-cancel-job-run-refusal-edges (steps task#3, task#4, task#7), emr-serverless-get-dashboard-for-job-run-refusal-edges (step task#3) and emr-serverless-get-job-run-application-id-refusals (steps task#3, task#4).
