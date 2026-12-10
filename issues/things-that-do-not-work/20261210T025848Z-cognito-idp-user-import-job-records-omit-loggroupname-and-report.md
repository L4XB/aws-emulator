Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-user-import-job-run-and-stop
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-user-import-job-run-and-stop
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|StartUserImportJob|2xx->2xx|$.UserImportJob.ImportedUsers
Issue-Key: cognito-idp|StartUserImportJob|2xx->2xx|$.UserImportJob.LogGroupName
Issue-Key: cognito-idp|DescribeUserImportJob|2xx->2xx|$.UserImportJob.CompletionMessage
Issue-Key: cognito-idp|DescribeUserImportJob|2xx->2xx|$.UserImportJob.LogGroupName
Issue-Key: cognito-idp|DescribeUserImportJob|2xx->2xx|$.UserImportJob.PreSignedUrl
Issue-Key: cognito-idp|StopUserImportJob|2xx->2xx|$.UserImportJob.CompletionDate
Issue-Key: cognito-idp|StopUserImportJob|2xx->2xx|$.UserImportJob.CompletionMessage
Issue-Key: cognito-idp|StopUserImportJob|2xx->2xx|$.UserImportJob.ImportedUsers
Issue-Key: cognito-idp|StopUserImportJob|2xx->2xx|$.UserImportJob.LogGroupName
Issue-Key: cognito-idp|DescribeUserImportJob|2xx->2xx|$.UserImportJob.ImportedUsers
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|$.__type
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|$.message
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|AdminGetUser|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# User import job records omit LogGroupName and report fabricated import results

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUserImportJob

## Description
SHARED FAULT (5 causes). The emulator's user-import-job state diverges from AWS on every read of UserImportJobType after a job is started: the CloudWatch log group is never populated, the job is reported as having imported users when AWS reports none (the emulator actually materialises a user from the CSV that AWS does not), the completion message uses the job STATUS instead of AWS's sentence, the stop path omits the completion fields, and the pre-signed upload URL is still served after the job has started.

Cause 1 of 5: StartUserImportJob - LogGroupName absent and ImportedUsers wrong. AWS: Smithy StartUserImportJob output -> UserImportJobType; recorded response carries a LogGroupName derived from the pool, of the form /aws/cognito/userpools/<userPoolId>/<poolName>, and ImportedUsers = 0 at start (the job has only just transitioned out of Created). Emulator: LogGroupName is absent entirely and ImportedUsers = 1. The requirement is the derivation /aws/cognito/userpools/<userPoolId>/<poolName> from the request's pool, not the recording's literal path. Traces: cognito-idp-user-import-job-run-and-stop#task#10, #task#15.

Cause 2 of 5: DescribeUserImportJob of a succeeded job - wrong CompletionMessage, missing LogGroupName, PreSignedUrl still present. AWS: Smithy UserImportJobType.CompletionMessage is "the message returned when the user import job is completed" (a separate member from Status, which carries the enum 'Succeeded'); PreSignedUrl is "the pre-signed URL target for uploading the CSV file". Recorded response: CompletionMessage = the fixed sentence 'Import Job Completed Successfully.', LogGroupName present, and PreSignedUrl ABSENT once the job has started (the upload window is closed). Emulator: CompletionMessage = 'Succeeded' (it echoes the Status enum into the message member), LogGroupName absent, and a PreSignedUrl is still emitted. Traces: cognito-idp-user-import-job-run-and-stop#task#11.

Cause 3 of 5: StopUserImportJob - completion fields not set on stop. AWS recorded response: CompletionDate is set (a timestamp), CompletionMessage = the fixed sentence 'The Import Job was stopped by the developer.', ImportedUsers = 0, LogGroupName present. Emulator: CompletionDate and CompletionMessage are absent, ImportedUsers = 1, LogGroupName absent. Traces: cognito-idp-user-import-job-run-and-stop#task#16.

Cause 4 of 5: DescribeUserImportJob after a stop - the stopped job's record stays wrong. Recorded response: CompletionMessage = 'The Import Job was stopped by the developer.', ImportedUsers = 0, LogGroupName present, PreSignedUrl absent. Emulator: CompletionMessage absent, ImportedUsers = 1, LogGroupName absent, and PreSignedUrl emitted. Traces: cognito-idp-user-import-job-run-and-stop#task#17.

Cause 5 of 5: AdminGetUser finds a user the import job must not have created. AWS: Smithy AdminGetUser models UserNotFoundException. Recorded response: 400, __type 'UserNotFoundException', message with the fixed text 'User does not exist.' - the CSV row was not imported in the recorded run, consistent with ImportedUsers = 0 in causes 1, 3 and 4. Emulator: 200 with a user record, so the emulator's import path fabricates users. This is the state consequence of the same defect, and it changes the result of a read a client makes after the job. Traces: cognito-idp-user-import-job-run-and-stop#task#18.

Why: a client polling DescribeUserImportJob cannot tell success from stop (CompletionMessage carries a status token, not AWS's sentence) and cannot find the job's CloudWatch log group to read per-row import diagnostics, which is the documented way to debug a CSV import. ImportedUsers = 1 against AWS's 0 makes reconciliation logic believe rows landed, and the fabricated user makes a post-import AdminGetUser succeed where AWS raises UserNotFoundException - so cleanup and "did the import work?" checks both reach the wrong conclusion. Serving PreSignedUrl after start invites a client to upload into a closed window.

Fix: the user-import-job state plus the StartUserImportJob / StopUserImportJob / DescribeUserImportJob handlers and serializer - populate LogGroupName from the pool, set CompletionDate/CompletionMessage from the terminal transition using AWS's fixed sentences, suppress PreSignedUrl once the job has started, and stop having the import path create users / increment ImportedUsers.

Traces: see each cause; representative cognito-idp-user-import-job-run-and-stop#task#10.

## Evidence
All five causes replay in fixture cognito-idp-user-import-job-run-and-stop.

task#10 (StartUserImportJob) expected $.UserImportJob.ImportedUsers = 0 and $.UserImportJob.LogGroupName = '/aws/cognito/userpools/<userPoolId>/<poolName>' (recording: '/aws/cognito/userpools/us-west-2_132e6f4aa/sim2real-probe-cip-import-pool-eaa495b4'); actual ImportedUsers = 1, LogGroupName = None.

task#11 (DescribeUserImportJob) expected CompletionMessage = 'Import Job Completed Successfully.', LogGroupName present, PreSignedUrl absent; actual CompletionMessage = 'Succeeded', LogGroupName = None, PreSignedUrl present (a signed URL against the emulator's own host).

task#16 (StopUserImportJob) expected CompletionDate set, CompletionMessage = 'The Import Job was stopped by the developer.', ImportedUsers = 0, LogGroupName present; actual CompletionDate = None, CompletionMessage = None, ImportedUsers = 1, LogGroupName = None.

task#17 (DescribeUserImportJob) expected CompletionMessage = 'The Import Job was stopped by the developer.', ImportedUsers = 0, LogGroupName present, PreSignedUrl absent; actual CompletionMessage = None, ImportedUsers = 1, LogGroupName = None, PreSignedUrl present.

task#18 (AdminGetUser) expected 400 __type 'UserNotFoundException' message 'User does not exist.'; actual 200 with a user record.

The pool id, pool name and the signed-URL host/signature above are per-run values; the requirements are the LogGroupName derivation, the two fixed completion sentences, ImportedUsers = 0, PreSignedUrl absence after start, and the UserNotFoundException.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus.
2. Representative: fixture cognito-idp-user-import-job-run-and-stop, step task#10 - CreateUserImportJob then StartUserImportJob; inspect $.UserImportJob.LogGroupName and .ImportedUsers.
3. task#11: DescribeUserImportJob on the finished job; inspect CompletionMessage, LogGroupName and whether PreSignedUrl is still emitted.
4. task#16 / task#17: start a second job, StopUserImportJob, then DescribeUserImportJob; inspect CompletionDate, CompletionMessage, ImportedUsers, LogGroupName, PreSignedUrl.
5. task#18: AdminGetUser for the username in the import CSV; observe 200 instead of 400 UserNotFoundException.
6. Re-replay all 5 bindings after the fix.
