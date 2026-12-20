Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: quicksight.dashboard-snapshot-job-unknown-sheet-rejected quicksight.dashboard-snapshot-job-without-anonymous-user-rejected
Issue-Shape-Id: com.amazonaws.quicksight#QuickSight_20180401
Issue-Key: quicksight.dashboard-snapshot-job-unknown-sheet-rejected|run#9|AssertionError|assert refused == (
Issue-Key: quicksight.dashboard-snapshot-job-without-anonymous-user-rejected|run#8|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.quicksight#QuickSight_20180401
Issue-Trace-Services: com.amazonaws.quicksight#QuickSight_20180401
Issue-Commit: 7a0d8374249cce4a5c74563094c3517d78ea40de

# quicksight: StartDashboardSnapshotJob refusals use the wrong error class for an unknown sheet and the wrong message for a missing anonymous user

> _Note: this issue was identified against the code base at commit `7a0d8374249cce4a5c74563094c3517d78ea40de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDashboardSnapshotJob

## Description
StartDashboardSnapshotJob's input validation refuses bad requests, but it refuses them differently from AWS: one class of bad request gets the wrong HTTP status AND the wrong error code, and another gets AWS's status and code with a message AWS never emits. Two distinct causes, both in the StartDashboardSnapshotJob request-validation path of the quicksight service.

Note on an existing issue: open issue 20261215T062103Z-quicksight-dashboard-snapshot-job-errors-diverge-from-aws.md covers snapshot-job refusals on a dashboard that does not exist (not-found message text, DescribeDashboardSnapshotJob parent/child attribution, and validation running AFTER the dashboard-existence check). It does not cover either cause below: both are observed on a dashboard that DOES exist and has built successfully, where the emulator does reach the validation and then answers with the wrong class (Cause 1) or the wrong fixed text (Cause 2). That issue's Cause 3 asserts the AnonymousUsers constraint is never evaluated; here it is evaluated, and its message template is wrong.

Cause 1 of 2: a SheetSelection naming a sheet the dashboard does not contain is refused as an invalid parameter (400) instead of a missing resource (404).
AWS: Smithy: StartDashboardSnapshotJob (POST /accounts/{AwsAccountId}/dashboards/{DashboardId}/snapshot-jobs) models both InvalidParameterValueException (errorKind client, httpError 400, doc "One or more parameters has a value that isn't valid.") and ResourceNotFoundException (errorKind client, httpError 404, doc "One or more resources can't be found."); SnapshotConfiguration.FileGroups[].Files[].SheetSelections targets SnapshotFileSheetSelection whose SheetId is @required ShortRestrictiveResourceId (length 1..512, pattern ^[\\w\\-]+$) and is documented as "The sheet ID of the dashboard to generate the snapshot artifact from". The model does not say which error a non-existent sheet id draws; recorded behavior: a sheet id that is well-formed but absent from the dashboard's definition is a MISSING RESOURCE, answered HTTP 404 with error code ResourceNotFoundException and Message "Sheet <SheetId> was not found in dashboard" — fixed text "Sheet " ... " was not found in dashboard", with <SheetId> the sheet id taken verbatim from the request's SheetSelections entry and no other interpolated value (the dashboard id does NOT appear in the message).
Emulator: answers HTTP 400 with error code InvalidParameterValueException and Message "Sheet <SheetId> is not found in dashboard <DashboardId>" — wrong status class, wrong error code, and a message that both uses "is not found" instead of "was not found" and appends the dashboard id that AWS omits. (The dashboard id in the replayed run is a generated per-run name; the defect is the template, not that value.)
Why: a client cannot distinguish the two conditions AWS distinguishes. SDK and application error handling keyed on ResourceNotFoundException (re-resolve the dashboard definition, pick a valid sheet, surface "sheet not found") never fires; the caller instead sees a generic malformed-parameter error, and 400 vs 404 also changes retry/classification behavior in generated clients. Message-based assertions on the AWS text fail.
Fix: the StartDashboardSnapshotJob handler's sheet-resolution step — when a requested SheetId is not present in the dashboard version's Sheets, raise ResourceNotFoundException (404) with the fixed message template above instead of InvalidParameterValueException (400).
Traces: quicksight.dashboard-snapshot-job-unknown-sheet-rejected.

Cause 2 of 2: a request with no UserConfiguration at all is refused with the right status and code but the wrong message text.
AWS: Smithy: StartDashboardSnapshotJob.UserConfiguration targets SnapshotUserConfiguration, whose AnonymousUsers member is a list with @length min 1 max 1 ("An array of records that describe the anonymous users that the dashboard snapshot is generated for"); the operation models InvalidParameterValueException (client, httpError 400). Recorded behavior: omitting UserConfiguration entirely is answered HTTP 400, error code InvalidParameterValueException, Message exactly "No anonymous user objects were defined. At least one should even if it is empty" — the whole string is fixed text for this error class, with no request- or state-derived parts, and no job is created for the supplied SnapshotJobId.
Emulator: the same 400 and the same InvalidParameterValueException code, but Message "UserConfiguration must be provided with at least one anonymous user" — a wording that never appears in AWS.
Why: the error message is part of the contract a client sees. Tools, tests and operator-facing surfaces that match or display QuickSight's documented text get a string AWS never returns, so a caller that recognizes the AWS sentence (and would respond by sending UserConfiguration={"AnonymousUsers":[{}]}) does not recognize the emulator's, and recorded-vs-emulated comparisons diverge even though status and code agree.
Fix: the StartDashboardSnapshotJob input validation that enforces the SnapshotUserConfiguration/AnonymousUsers requirement — emit AWS's fixed message text for this error class.
Traces: quicksight.dashboard-snapshot-job-without-anonymous-user-rejected.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 against the emulator from this checkout (service heading: quicksight, 25/27 passed).

Cause 1 — check quicksight.dashboard-snapshot-job-unknown-sheet-rejected:
The check builds an S3 bucket, Athena workgroup, IAM role, ATHENA data source, DIRECT_QUERY data set and a dashboard with a single sheet SheetId="overview" that reaches CREATION_SUCCESSFUL, then calls StartDashboardSnapshotJob with SheetSelections=[{SheetId: "appendix", SelectionScope: "ALL_VISUALS"}].
  expected (status, code, message) = (404, 'ResourceNotFoundException', 'Sheet appendix was not found in dashboard')
  actual   (status, code, message) = (400, 'InvalidParameterValueException', 'Sheet appendix is not found in dashboard sim2real-qsnap-dash-2bff1d8bd5b2')
Fixed text of the expected message: 'Sheet ' + <SheetId> + ' was not found in dashboard'. Variable part: <SheetId> ('appendix' here) copied from the request's SheetSelections entry. The trailing dashboard id the emulator appends ('sim2real-qsnap-dash-2bff1d8bd5b2' here) is a generated per-run name and is not part of the AWS message at all.
Assertion site: check_quicksight_dashboard_snapshot_job_unknown_sheet_rejected.py line 206 — AssertionError: a snapshot of an unknown sheet answered (400, 'InvalidParameterValueException', 'Sheet appendix is not found in dashboard sim2real-qsnap-dash-2bff1d8bd5b2').

Cause 2 — check quicksight.dashboard-snapshot-job-without-anonymous-user-rejected:
Same dashboard build, then StartDashboardSnapshotJob with a valid SnapshotConfiguration for the dashboard's real sheet and NO UserConfiguration member.
  expected (status, code, message) = (400, 'InvalidParameterValueException', 'No anonymous user objects were defined. At least one should even if it is empty')
  actual   (status, code, message) = (400, 'InvalidParameterValueException', 'UserConfiguration must be provided with at least one anonymous user')
The expected message is entirely fixed text; no segment of it comes from the request or from emulator state. Status and error code match; only the message diverges.
Assertion site: check_quicksight_dashboard_snapshot_job_without_anonymous_user_rejected.py line 204.

Model evidence (services/service-com-amazonaws-quicksight-quicksight-20180401/smithy-model/com-amazonaws-quicksight-quicksight-20180401.json): StartDashboardSnapshotJob errors = {AccessDenied 401, InternalFailure 500, InvalidParameterValue 400, LimitExceeded 409, ResourceExists 409, ResourceNotFound 404, Throttling 429, UnsupportedPricingPlan 403, UnsupportedUserEdition 403}; SnapshotUserConfiguration.AnonymousUsers @length min 1 max 1; SnapshotFileSheetSelection.SheetId @required, ShortRestrictiveResourceId length 1..512 pattern ^[\\w\\-]+$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1 (quicksight checks).
2. Common setup (both causes): subscribe the account to QuickSight if needed, create an S3 bucket, an Athena workgroup writing results to it, an IAM role QuickSight can assume, an ATHENA data source (poll to CREATION_SUCCESSFUL), a DIRECT_QUERY data set over a CustomSql table, and a dashboard whose Definition has exactly one sheet with SheetId 'overview'; poll DescribeDashboard until Version.Status == CREATION_SUCCESSFUL.
3. Cause 1: POST /accounts/{AwsAccountId}/dashboards/{DashboardId}/snapshot-jobs with UserConfiguration={'AnonymousUsers':[{}]} and SnapshotConfiguration.FileGroups[0].Files[0] = {FormatType: 'PDF', SheetSelections: [{SheetId: 'appendix', SelectionScope: 'ALL_VISUALS'}]} — i.e. a sheet id the dashboard does not contain. Observe HTTP 400 / InvalidParameterValueException with Message 'Sheet appendix is not found in dashboard <dashboard-id>' instead of HTTP 404 / ResourceNotFoundException with Message 'Sheet appendix was not found in dashboard'.
4. Cause 2: POST the same path with a valid SnapshotConfiguration for the dashboard's real sheet ('overview') and NO UserConfiguration member. Observe HTTP 400 / InvalidParameterValueException with Message 'UserConfiguration must be provided with at least one anonymous user' instead of AWS's 'No anonymous user objects were defined. At least one should even if it is empty'.
5. In both cases DescribeDashboardSnapshotJob for the refused SnapshotJobId must still answer 404 ResourceNotFoundException 'Requested dashboard snapshot job could not be found.' (no job created), and the same request with the valid sheet / with UserConfiguration={'AnonymousUsers':[{}]} must start a job that reaches COMPLETED.
