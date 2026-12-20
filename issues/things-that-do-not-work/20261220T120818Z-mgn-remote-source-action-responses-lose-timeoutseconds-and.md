Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-remote-source-action-job-unknown-connector-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-remote-source-action-job-unknown-connector-rejected mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|StartRemoteSourceActionJob|4xx->4xx|$.message
Issue-Key: mgn|StartRemoteSourceActionJob|4xx->4xx|$.resourceId
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-25f16ddd354d06650"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 4acd4656f74f3015a1f6daa67ba77d25d1e1bd76

# mgn remote-source-action responses lose timeoutSeconds and report connector ARNs where AWS reports connector ids

> _Note: this issue was identified against the code base at commit `4acd4656f74f3015a1f6daa67ba77d25d1e1bd76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRemoteSourceActionJob

## Description
Two independent fidelity defects in the remote-source-action surface. 2 causes.

Cause 1 of 2: StartRemoteSourceActionJob's ResourceNotFoundException echoes the whole connector ARN instead of the connector id (fixture mgn-remote-source-action-job-unknown-connector-rejected, step task#5).
AWS: Smithy: StartRemoteSourceActionJob takes connectorArn (ConnectorArn, @pattern ^arn:[\w-]+:mgn:...:connector\/(connector-[0-9a-zA-Z]{17})$) and models ResourceNotFoundException (httpError 404) with members message, code, resourceId and resourceType - resourceId being documented as '<p>Resource ID not found error.</p>'. The recorded service answers 404 ResourceNotFoundException for an unknown connector with message "Connector with Id: '<connectorId>' was not found" and resourceId '<connectorId>', where the fixed text is "Connector with Id: '" ... "' was not found" and <connectorId> is the connector-<17> id captured from the connectorArn in the request - i.e. the ARN's resource-id tail, not the ARN. (The recording's value connector-b8148ae607476104c is one request's id filling that slot, not part of the template.)
Emulator: answers the right status (404) and error type but substitutes the full ARN for the id in both places: message "Connector with Id: 'arn:aws:mgn:<region>:<account>:connector/<connectorId>' was not found" and resourceId 'arn:aws:mgn:<region>:<account>:connector/<connectorId>'.
Why: resourceId is the field a client reads to learn which resource was missing, and clients that re-look-up or log by connector id get an ARN where an id is contracted; message text asserted against AWS's wording does not match either.
Fix: the StartRemoteSourceActionJob handler's connector-lookup error path - parse the connector id out of connectorArn and use it for both ResourceNotFoundException.message and .resourceId.
Traces: mgn-remote-source-action-job-unknown-connector-rejected#task#5.

Cause 2 of 2: ListRemoteSourceActions omits timeoutSeconds for an action created with an explicit timeout (fixture mgn-remote-source-action-paging, step task#5).
AWS: Smithy: ListRemoteSourceActions.items -> RemoteSourceActionsList -> RemoteSourceAction, whose timeoutSeconds member is RemoteSourceActionTimeoutSeconds (integer, @range min 60 max 5400) and is documented '<p>The maximum time, in seconds, that the script can run on each source server.</p>'. The recorded service returns, for every listed action, the timeoutSeconds value that was supplied at CreateRemoteSourceAction (the recording's 1800 is that request's value, not a constant).
Emulator: serves the listed action with timeoutSeconds absent, so the configured timeout is unobservable after creation.
Why: a client that creates an action with a non-default timeout and then lists actions to confirm or re-apply its configuration reads no timeout at all, and round-tripping a listed action back through an update silently drops the setting.
Fix: the remote-source-action state must persist timeoutSeconds from CreateRemoteSourceAction, and the ListRemoteSourceActions serializer must emit it when set. Open issues 20261218T024951Z-mgn-listremotesourceactions-omits-timeoutseconds-for-a-remote-source.md, 20261218T232606Z-mgn-listremotesourceactions-omits-timeoutseconds-from-listed-remote-source.md, 20261217T104942Z-mgn-drops-persisted-optional-fields-from-responses-targetdeployment.md and 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md describe related losses of this field, but none of them carries this cluster's replay key (the replay report lists owned_by as empty for it), so it is filed here to keep the binding.
Traces: mgn-remote-source-action-paging#task#5.

## Evidence
Cause 1 (StartRemoteSourceActionJob, HTTP 404 both sides, fixture mgn-remote-source-action-job-unknown-connector-rejected step task#5):
  $.message: expected "Connector with Id: 'connector-b8148ae607476104c' was not found", got "Connector with Id: 'arn:aws:mgn:us-west-2:000000000000:connector/connector-b8148ae607476104c' was not found"
  $.resourceId: expected 'connector-b8148ae607476104c', got 'arn:aws:mgn:us-west-2:000000000000:connector/connector-b8148ae607476104c'
  Fixed text matches; only the substituted identifier (an ARN instead of the request's connector id) diverges.

Cause 2 (ListRemoteSourceActions, HTTP 200 both sides, fixture mgn-remote-source-action-paging step task#5):
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-25f16ddd354d06650"].timeoutSeconds: expected 1800 (the value passed to CreateRemoteSourceAction in the same fixture), got nothing.

Both clusters are reported with empty stub_path and empty owned_by.

## Steps to Reproduce
Cause 1:
1. Replay fixture mgn-remote-source-action-job-unknown-connector-rejected up to step task#5.
2. Call StartRemoteSourceActionJob with a valid remoteSourceActionArns/sourceServerArns and a connectorArn whose connector-<17> id does not exist.
3. The response is 404 ResourceNotFoundException, but message and resourceId contain the full ARN rather than the connector id.

Cause 2:
1. Replay fixture mgn-remote-source-action-paging: CreateRemoteSourceAction with an explicit timeoutSeconds within the modeled range 60-5400 (the fixture uses 1800) at step task#3.
2. At step task#5 call ListRemoteSourceActions and locate the item with the created action's arn.
3. timeoutSeconds is absent from that item.
