Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-application-create-read-list-update-delete
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-application-create-read-list-update-delete securityagent-application-role-update-lifecycle securityagent-membership-application-input-errors
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|GetApplication|2xx->2xx|$.applicationName
Issue-Key: securityagent|ListApplications|2xx->2xx|$.applicationSummaries[*]
Issue-Key: securityagent|GetApplication|4xx->4xx|$.message
Issue-Key: securityagent|CreateApplication|2xx->2xx|$.applicationId
Issue-Key: securityagent|ListApplications|2xx->2xx|$.applicationSummaries[*].applicationName
Issue-Key: securityagent|UpdateApplication|4xx->4xx|$.message
Issue-Key: securityagent|UpdateApplication|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: securityagent|UpdateApplication|4xx->4xx|status
Issue-Key: securityagent|CreateApplication|4xx->2xx|$.message
Issue-Key: securityagent|CreateApplication|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: securityagent|CreateApplication|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: 62eca8dcef7fea96f11ee35ffba50018c05ec9f4

# securityagent Application APIs diverge on identity naming domain and input validation

> _Note: this issue was identified against the code base at commit `62eca8dcef7fea96f11ee35ffba50018c05ec9f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApplication

## Description
This bundle carries SIX distinct causes in the securityagent Application resource (CreateApplication / GetApplication / ListApplications / UpdateApplication). All six must be closed before this issue is resolved.

Cause 1 of 6: applicationName is a service-assigned constant, not a generated per-instance name.
AWS: Smithy: CreateApplication input members are idcInstanceArn, roleArn, defaultKmsKeyId, tags — there is NO applicationName input member, so the caller cannot name an application. GetApplicationResponse.applicationName (target String) and ApplicationSummary.applicationName (required) are therefore populated by the service itself. Recorded behavior: both independent fixtures, created in separate runs with different application ids, read back applicationName 'SecurityAgent' — the fixed service-assigned name of the Identity Center application.
Emulator: returns a counter-derived name, 'application-1', from GetApplication and from ListApplications.
Why: a client that keys on, displays, or asserts the application name sees an emulator-local sequence name that no AWS account ever returns, and the name changes per creation order instead of being stable.
Fix: the CreateApplication handler's state (the field it stores for applicationName) and the GetApplication/ListApplications projections that read it.
Traces: securityagent-application-create-read-list-update-delete#task#4, securityagent-application-create-read-list-update-delete#task#5, securityagent-application-role-update-lifecycle#task#5.

Cause 2 of 6: the application domain uses a regional console-style suffix instead of the global application suffix.
AWS: Smithy: ApplicationSummary.domain / GetApplicationResponse.domain target ApplicationDomain (string, 'Domain where the application is available.', no pattern in the model) — recorded behavior only. The recording shows the domain formed as '<applicationId>.securityagent.global.app.aws': the application-id label followed by the fixed, region-independent suffix 'securityagent.global.app.aws'.
Emulator: forms '<applicationId>.securityagent.us-west-2.on.aws' — a region-qualified 'on.aws' suffix. Only the suffix is at issue here; the id label is a per-run value.
Why: the domain is the address a client uses to reach the application, so a client that resolves or pins the returned domain targets a host AWS never publishes, and it wrongly becomes region-dependent.
Fix: the domain-construction helper used by the CreateApplication/GetApplication/ListApplications serializers.
Traces: securityagent-application-create-read-list-update-delete#task#5.

Cause 3 of 6: applicationId is not minted in the modeled 'app-<UUID>' form.
AWS: Smithy: ApplicationId (string, 'Application identifier.'), returned required from CreateApplication/UpdateApplication and required in ApplicationSummary. The service states its own format in its validation message, recorded verbatim at securityagent-application-role-update-lifecycle#task#8: "Application ID must follow pattern 'app-<UUID>' or 'papp-<UUID>'". A recorded live id matching that rule is 'app-<UUID>' (lowercase hyphenated UUID after the 'app-' prefix).
Emulator: CreateApplication returns a bare 32-character hex string with no 'app-' prefix and no UUID hyphenation, which fails the recorded shape assertion on $.applicationId.
Why: any client, or any downstream securityagent operation, that validates the id against the documented 'app-<UUID>'/'papp-<UUID>' pattern rejects every id the emulator mints, so ids that AWS would accept cannot be round-tripped.
Fix: the id generator used by the CreateApplication handler (and whatever accepts it on lookup).
Traces: securityagent-application-role-update-lifecycle#task#3.

Cause 4 of 6: the not-found error message is reworded.
AWS: recorded behavior only (no errors are modeled on these operations). HTTP 404 with message 'Application not found: <applicationId>' — fixed text 'Application not found: ' followed by the applicationId taken verbatim from the request. Recorded for GetApplication and for UpdateApplication.
Emulator: HTTP 404 (status matches) with message 'No application found with id <applicationId>' — different fixed text, same request-supplied id.
Why: the message is part of the error contract; a client that matches on AWS's wording when surfacing or classifying the failure does not recognise the emulator's.
Fix: the shared not-found error construction for the Application resource (its message template), used by the GetApplication and UpdateApplication handlers.
Traces: securityagent-application-create-read-list-update-delete#task#9, securityagent-application-role-update-lifecycle#task#11, securityagent-application-role-update-lifecycle#task#9.

Cause 5 of 6: a malformed applicationId is treated as not-found instead of being rejected as invalid.
AWS: recorded behavior only. For an applicationId that does not match the id pattern, UpdateApplication answers HTTP 400 with message "Application ID must follow pattern 'app-<UUID>' or 'papp-<UUID>', got: <applicationId>" — fixed text up to 'got: ', then the rejected value copied from the request — i.e. format validation runs BEFORE any state lookup. The recording does not assert the error code, so only status and message are required here.
Emulator: HTTP 404 with x-amzn-errortype 'ResourceNotFoundException' and message 'No application found with id <applicationId>' — it skips format validation and goes straight to the lookup miss.
Why: a client distinguishing 'you sent a bad id' (non-retryable client bug, 400) from 'that application is gone' (404) gets the wrong class, and the message that tells it which pattern to use is never produced.
Fix: UpdateApplication's input validation (an applicationId pattern check ahead of the state lookup).
Traces: securityagent-application-role-update-lifecycle#task#8.

Cause 6 of 6: CreateApplication accepts a request with no roleArn.
AWS: Smithy: CreateApplicationRequest.roleArn targets RoleArn ('ARN of the IAM role that the application uses to access AWS resources on your behalf.'); the service additionally enforces it as non-empty at runtime. Recorded behavior: HTTP 400 with message 'roleArn is required and cannot be empty.' — a fixed sentence with no variable parts — and an x-amzn-errortype header (its value is not asserted by the recording).
Emulator: answers HTTP 200 and creates the application, emitting no message and no x-amzn-errortype header at all.
Why: the emulator silently creates an application with no execution role, so a client's missing-required-field bug passes in the emulator and fails against AWS, and later operations run against a resource AWS would never have created.
Fix: CreateApplication's input validation (required/non-empty check on roleArn, emitting the modeled 400).
Traces: securityagent-membership-application-input-errors#task#2.

## Evidence
Cause 1 — GetApplication, securityagent-application-create-read-list-update-delete#task#4 (also task#7 and securityagent-application-role-update-lifecycle#task#4, task#7): status 200 both sides; $.applicationName expected 'SecurityAgent', got 'application-1'.
Causes 1+2 — ListApplications, securityagent-application-create-read-list-update-delete#task#5: $.applicationSummaries[0] expected {applicationName: 'SecurityAgent', domain: '<id>.securityagent.global.app.aws'}, got {applicationName: 'application-1', domain: '<id>.securityagent.us-west-2.on.aws'}. Also securityagent-application-role-update-lifecycle#task#5: $.applicationSummaries[0].applicationName expected 'SecurityAgent', got 'application-1'.
Cause 3 — CreateApplication, securityagent-application-role-update-lifecycle#task#3: status 200 both sides; $.applicationId failed its shape assertion ('<shaped-not-asserted>'), actual 'e74b9fe8f93bf1510000000000000001' (32 hex chars, no 'app-' prefix).
Cause 4 — GetApplication, securityagent-application-create-read-list-update-delete#task#9 (also securityagent-application-role-update-lifecycle#task#11): status 404 both sides; $.message expected 'Application not found: <id>', got 'No application found with id <id>'. Same divergence for UpdateApplication at securityagent-application-role-update-lifecycle#task#9.
Cause 5 — UpdateApplication, securityagent-application-role-update-lifecycle#task#8: status expected 400, got 404; $.message expected "Application ID must follow pattern 'app-<UUID>' or 'papp-<UUID>', got: <value>", got 'No application found with id <value>'; $headers.x-amzn-errortype actual 'ResourceNotFoundException' where the recording asserts only that a type header is present.
Cause 6 — CreateApplication, securityagent-membership-application-input-errors#task#2: status expected 400, got 200; $.message expected 'roleArn is required and cannot be empty.', got None; $headers.x-amzn-errortype expected present, got None.

## Steps to Reproduce
1. Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator.
2. Cause 1/2: fixture securityagent-application-create-read-list-update-delete, steps task#4 and task#5 — CreateApplication, then GetApplication and ListApplications; compare $.applicationName and $.applicationSummaries[0].domain.
3. Cause 3: fixture securityagent-application-role-update-lifecycle, step task#3 — CreateApplication; check $.applicationId against the 'app-<UUID>' form.
4. Cause 4: same fixture step task#9 (and securityagent-application-create-read-list-update-delete#task#9) — call UpdateApplication/GetApplication with a well-formed but absent applicationId; compare the 404 $.message text.
5. Cause 5: same fixture step task#8 — call UpdateApplication with an applicationId that does not match 'app-<UUID>'; expect 400 with the pattern message, observe 404 ResourceNotFoundException.
6. Cause 6: fixture securityagent-membership-application-input-errors, step task#2 — call CreateApplication with roleArn absent/empty; expect 400 'roleArn is required and cannot be empty.', observe 200.
