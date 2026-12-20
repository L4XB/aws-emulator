Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr-serverless.cancel-job-run-on-terminal-state-rejected emr-serverless.cancel-job-run-transitions-to-cancelled emr-serverless.job-run-cancelled-before-it-runs-reads-cancelled emr-serverless.start-job-run-on-deleted-application-rejected
Issue-Shape-Id: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Key: emr-serverless|CancelJobRun|ValidationException
Issue-Finder-Service: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Trace-Services: com.amazonaws.emrserverless#AwsToledoWebService
Issue-Commit: 852929fcbaebd87361218b43e0a562adfc9a2110

# EMR Serverless: CancelJobRun refuses shutdownGracePeriodInSeconds=0 with ValidationException 'Shutdown grace period must be between 15 seconds and 1800 seconds.' — an unmodelled lower bound AWS does not enforce

> _Note: this issue was identified against the code base at commit `852929fcbaebd87361218b43e0a562adfc9a2110`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelJobRun

## Description
One net-new root cause in the emr-serverless crate.

Cause 1 of 1: CancelJobRun rejects an explicit `shutdownGracePeriodInSeconds=0` with ValidationException (HTTP 400) and the message "Shutdown grace period must be between 15 seconds and 1800 seconds.". On AWS that request is ACCEPTED: 0 means "do not wait, terminate the job immediately after cancellation is requested". Because the refusal is raised before anything else in the handler, every client that cancels a run promptly is blocked at the cancel call and can never observe CANCELLING/CANCELLED at all. Failing checks: emr-serverless.cancel-job-run-on-terminal-state-rejected, emr-serverless.cancel-job-run-transitions-to-cancelled, emr-serverless.job-run-cancelled-before-it-runs-reads-cancelled, emr-serverless.start-job-run-on-deleted-application-rejected.

AWS: Smithy model services/service-com-amazonaws-emrserverless-awstoledowebservice/smithy-model/com-amazonaws-emrserverless-awstoledowebservice.json — CancelJobRun input member `shutdownGracePeriodInSeconds` targets `com.amazonaws.emrserverless#ShutdownGracePeriodInSeconds`, a plain `integer` with NO `@range` trait and no `@length`/`@pattern`; it is an optional `@httpQuery("shutdownGracePeriodInSeconds")` member documented only as "The duration in seconds to wait before forcefully terminating the job after cancellation is requested." The model therefore states no lower bound of 15 and no upper bound of 1800 for this member, and CancelJobRun's modelled errors (InternalServerException 500, ResourceNotFoundException 404, ValidationException 400) are not bound to any range condition on it. Recorded behavior for the accepted value: all four checks issue `CancelJobRun(applicationId=..., jobRunId=..., shutdownGracePeriodInSeconds=0)` against real AWS and the recording shows a 200 with `{applicationId, jobRunId}` and the run moving to CANCELLING/CANCELLED; none of them anticipates a refusal there (three of them do not wrap the call in an error catcher at all, and the one that does — cancel-job-run-on-terminal-state-rejected — uses the 0-grace cancel as its POSITIVE control). Hypothesis: the 15..1800 window the emulator applies is a shutdown/idle window belonging to a different member or a different service and was generalised onto this one.

Emulator: `CancelJobRun` answers ValidationException, HTTP 400, code `ValidationException`, message "Shutdown grace period must be between 15 seconds and 1800 seconds." for `shutdownGracePeriodInSeconds=0`. The whole message is fixed text in the emulator: `15` and `1800` are the hard-coded bounds, nothing in it is taken from the request or from state, and the member's own value is not echoed. The refusal is raised in `handle` BEFORE the job-run id form check, before the application/job-run lookup and before any state is read, so a 0-grace cancel is refused identically whether or not the application and run exist and whatever state the run is in. Consequences across the failing checks: cancel-job-run-transitions-to-cancelled and job-run-cancelled-before-it-runs-reads-cancelled never get a cancel accepted, so the run never reaches CANCELLING or CANCELLED; cancel-job-run-on-terminal-state-rejected gets its Part-A terminal-state refusal right (ValidationException / "Job run is not in a cancellable state") and is then killed on the Part-B positive control; start-job-run-on-deleted-application-rejected is killed while winding its accepted run down. The ValidationException leaks out of the checks as a raw botocore error rather than an assertion, which is why all four report verdict `error`.

Why: `shutdownGracePeriodInSeconds=0` is the normal way a client asks EMR Serverless to stop a run at once — it is what orchestrators, CI teardown paths and the AWS CLI's own cancel-then-wait recipes send when they do not want to pay a grace wait. Against this emulator every such caller gets a 400 on a request AWS accepts, so the cancel never happens: runs keep consuming the application, StopApplication stays blocked behind them, and teardown code that does not expect a ValidationException on a cancel aborts. A client that catches the error cannot recover either, since there is no legal value below 15 to retry with, and the 400 is indistinguishable from a genuine input fault. Any value in 1..14 (and any above 1800) is refused the same way.

Fix: the CancelJobRun handler's input validation in the emr-serverless crate — the pre-lookup range guard on `shutdownGracePeriodInSeconds` and the helper pair it calls (`crate::state::is_shutdown_grace_period` / `crate::state::shutdown_grace_period_out_of_range`). The member carries no modelled range, so the guard must not impose a 15-second floor; 0 must be accepted and must mean an immediate transition to CANCELLED (the handler already uses the supplied value as the pending-state due span, so accepting 0 needs no further change). Whatever upper bound genuinely applies must be grounded in a recording of a refusal rather than carried over from an unrelated window, and any surviving refusal must be ordered against the id-form and not-found checks the way the recordings show.

Traces: failing behavioral checks emr-serverless.cancel-job-run-on-terminal-state-rejected, emr-serverless.cancel-job-run-transitions-to-cancelled, emr-serverless.job-run-cancelled-before-it-runs-reads-cancelled, emr-serverless.start-job-run-on-deleted-application-rejected. Code: services/service-com-amazonaws-emrserverless-awstoledowebservice/src/ops/cancel_job_run.rs lines 154-167 (the guard), line 201-205 (where the accepted value is used as the grace span). Not covered by the open emr-serverless issues 20261216T222858Z / 20261217T004200Z / 20261217T040559Z / 20261217T165336Z / 20261218T080201Z / 20261218T141907Z / 20261218T162617Z / 20261218T222847Z / 20261219T042236Z (the concurrent-StartJobRun → cancel → StopApplication family, all of which concern StopApplication staying refused AFTER a cancel was ACCEPTED), nor by 20261220T120759Z-emr-serverless-a-sparksubmit-job-run-stalls-in.md or 20261130T134035Z (job-run state machine stalls) — here the cancel itself is refused at the API boundary. They are named for dedup only, not as coverage.

## Evidence
Behavioral suite replay against this checkout: 58/77 checks passed; emr-serverless 56/62, with these four checks all verdict `error`:

  [error] emr-serverless.cancel-job-run-on-terminal-state-rejected
  [error] emr-serverless.cancel-job-run-transitions-to-cancelled
  [error] emr-serverless.job-run-cancelled-before-it-runs-reads-cancelled
  [error] emr-serverless.start-job-run-on-deleted-application-rejected

All four end with the identical uncaught client error:

  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CancelJobRun operation: Shutdown grace period must be between 15 seconds and 1800 seconds.

The call each of them makes at that point:
  cancel-job-run-on-terminal-state-rejected, check line 2842 of the report listing:
    emrs.cancel_job_run(applicationId=app_id, jobRunId=run2_id, shutdownGracePeriodInSeconds=0)
    — reached only after Part A already passed: the FAILED run's cancel was correctly refused
      ValidationException / "Job run is not in a cancellable state" and left the state at FAILED.
  cancel-job-run-transitions-to-cancelled:
    emrs.cancel_job_run(applicationId=app_id, jobRunId=job_run_id, shutdownGracePeriodInSeconds=0)
  job-run-cancelled-before-it-runs-reads-cancelled:
    cancelled = emrs.cancel_job_run(applicationId=app_id, jobRunId=run_id, shutdownGracePeriodInSeconds=0)
    then asserts (cancelled["applicationId"], cancelled["jobRunId"]) == (app_id, run_id)
  start-job-run-on-deleted-application-rejected:
    emrs.cancel_job_run(applicationId=app_id, jobRunId=live_run, shutdownGracePeriodInSeconds=0)

Expected (AWS): HTTP 200 with body {"applicationId": <the request's applicationId>, "jobRunId": <the request's jobRunId>}, and the run transitioning CANCELLING -> CANCELLED with no grace wait.
Actual (emulator): HTTP 400, Error.Code "ValidationException", Error.Message "Shutdown grace period must be between 15 seconds and 1800 seconds." — the entire message is emulator-authored fixed text with hard-coded bounds 15 and 1800; no part of it comes from the request or from state.

Smithy: ShutdownGracePeriodInSeconds = {"type": "integer"} with no range trait; CancelJobRunRequest.shutdownGracePeriodInSeconds is optional, httpQuery-bound, documented as "The duration in seconds to wait before forcefully terminating the job after cancellation is requested."

The application ids, job run ids, role ARNs, bucket names and timestamps in these checks are per-run generated values and are not part of the requirement; the requirement is that shutdownGracePeriodInSeconds=0 is accepted.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS client at its data listener.
2. iam CreateRole with an emr-serverless.amazonaws.com AssumeRole trust policy; keep the role ARN.
3. emr-serverless CreateApplication(name=<any>, type='SPARK', releaseLabel='emr-7.9.0', clientToken=<any>); poll GetApplication until state == 'CREATED'.
4. StartJobRun(applicationId=<that application>, executionRoleArn=<the role>, clientToken=<any>, jobDriver={sparkSubmit:{entryPoint:'s3://<any>/job.py'}}); keep the jobRunId.
5. CancelJobRun(applicationId=<that application>, jobRunId=<that run>, shutdownGracePeriodInSeconds=0).
   Observed: HTTP 400 ValidationException "Shutdown grace period must be between 15 seconds and 1800 seconds."
   Expected: HTTP 200 with {applicationId, jobRunId}, and GetJobRun subsequently reading CANCELLING then CANCELLED.
6. Repeat with shutdownGracePeriodInSeconds=1..14 — each is refused with the same message; omit the member entirely and the cancel is accepted, confirming the guard is the only thing refusing it.
7. Or replay the behavioral checks emr-serverless.cancel-job-run-transitions-to-cancelled, emr-serverless.job-run-cancelled-before-it-runs-reads-cancelled, emr-serverless.cancel-job-run-on-terminal-state-rejected and emr-serverless.start-job-run-on-deleted-application-rejected.
