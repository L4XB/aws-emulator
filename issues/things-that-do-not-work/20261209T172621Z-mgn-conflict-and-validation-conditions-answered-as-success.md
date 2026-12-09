Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-create-update-archive-delete
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-create-update-archive-delete mgn-connector-name-and-settings-refusals mgn-application-wave-associate-disassociate mgn-vcenter-clients-describe-max-results-bound
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateApplication|4xx->2xx|$.__type
Issue-Key: mgn|CreateApplication|4xx->2xx|$.message
Issue-Key: mgn|CreateApplication|4xx->2xx|$.resourceId
Issue-Key: mgn|CreateApplication|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateApplication|4xx->2xx|status
Issue-Key: mgn|CreateConnector|4xx->2xx|$.__type
Issue-Key: mgn|CreateConnector|4xx->2xx|$.code
Issue-Key: mgn|CreateConnector|4xx->2xx|$.message
Issue-Key: mgn|CreateConnector|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateConnector|4xx->2xx|status
Issue-Key: mgn|AssociateApplications|4xx->2xx|$
Issue-Key: mgn|AssociateApplications|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mgn|AssociateApplications|4xx->2xx|status
Issue-Key: mgn|DisassociateApplications|4xx->2xx|$
Issue-Key: mgn|DisassociateApplications|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mgn|DisassociateApplications|4xx->2xx|status
Issue-Key: mgn|DescribeVcenterClients|4xx->4xx|$.__type
Issue-Key: mgn|DescribeVcenterClients|4xx->4xx|$.message
Issue-Key: mgn|DescribeVcenterClients|4xx->4xx|$.reason
Issue-Key: mgn|DescribeVcenterClients|4xx->4xx|$headers.x-amzn-errortype
Issue-Commit: 8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea

# mgn conflict and validation conditions answered as success or with the wrong error shape

> _Note: this issue was identified against the code base at commit `8b9a386fc5e45601b3f36aa73a218f09e5d2d2ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
mgn's modeled client-error paths are not implemented: four conditions that AWS refuses with ConflictException (HTTP 409) are answered as ordinary successes, and a parameter-range violation that AWS refuses with ValidationException is answered with a non-modeled BadRequestException and a generic message. This is ONE bundle of 5 causes; ALL FIVE must be closed before this issue is submitted.

Cause 1 of 5 — CreateApplication with an already-used name succeeds instead of 409 ConflictException.
AWS: Smithy: CreateApplication errors include `ConflictException` (errorKind client, @httpError 409); `ConflictException` members are message, code, resourceId, resourceType, errors. Recorded behavior: creating a second application with a name that already exists returns 409 with __type 'com.amazon.mgn#ConflictException', an x-amzn-errortype header, resourceId set to the EXISTING application's applicationID, and message of the fixed form 'Application with name <name> already exists' where <name> is the `name` member of the request.
Emulator: answers 201 with a freshly created application; no message, no resourceId, no __type, no x-amzn-errortype header.
Why: a client relying on 409 to detect and reconcile a name collision instead creates a duplicate application, and its error handler never runs.
Fix: the CreateApplication handler's pre-insert validation against application state — reject a duplicate name with ConflictException.
Traces: mgn-application-create-update-archive-delete#task#5.

Cause 2 of 5 — CreateConnector with an already-used name succeeds instead of 409 ConflictException.
AWS: Smithy: CreateConnector -> @http POST /CreateConnector code 201, errors UninitializedAccountException and ValidationException; recorded behavior for a duplicate connector name is 409 with __type 'com.amazon.mgn#ConflictException', code 'ConnectorNameAlreadyExists' and the fixed message 'Connector with the same name already exists.' (entirely fixed text — no request values interpolated), plus an x-amzn-errortype header.
Emulator: answers 201 and creates a second connector with the same name; no message, code, __type or x-amzn-errortype.
Why: connector names stop being unique in the emulator, so a client that keys on the name gets two resources and never sees the refusal it is written against.
Fix: the CreateConnector handler's name-uniqueness validation plus the ConflictException serializer.
Traces: mgn-connector-name-and-settings-refusals#task#2.

Cause 3 of 5 — AssociateApplications on an application already in another wave succeeds instead of 409 ConflictException.
AWS: Smithy: AssociateApplications -> @http POST /AssociateApplications code 200, errors include `ConflictException` @httpError 409. Recorded behavior: associating an application that is already associated with a different wave returns 409 with __type 'com.amazon.mgn#ConflictException', the fixed message 'Application is already associated with another wave.', and an `errors` list entry carrying message 'ErrorMessages.APPLICATION_ALREADY_ASSOCIATED_WITH_WAVE', code '', resourceType 'Application' and resourceId set to the offending applicationID from the request.
Emulator: answers 200 with an empty body and silently re-associates.
Why: the single-wave-per-application invariant is not enforced, so an application can end up in two waves and a client never learns its association was a conflict.
Fix: the AssociateApplications handler's validation against wave/application association state.
Traces: mgn-application-wave-associate-disassociate#task#6.

Cause 4 of 5 — DisassociateApplications for a pair that is not associated succeeds instead of 409 ConflictException.
AWS: Smithy: DisassociateApplications -> @http POST /DisassociateApplications code 200, errors include `ConflictException` @httpError 409. Recorded behavior: 409 with __type 'com.amazon.mgn#ConflictException', `errors` null, and a message of the fixed form 'Application <applicationID> is not associated with wave <waveID>.' where both ids come from the request members `applicationIDs` and `waveID`.
Emulator: answers 200 with an empty body.
Why: a client cannot tell a real disassociation from a no-op, so it reports success for a wave membership that never existed.
Fix: the DisassociateApplications handler's validation against association state.
Traces: mgn-application-wave-associate-disassociate#task#11.

Cause 5 of 5 — DescribeVcenterClients with maxResults above the modeled bound returns BadRequestException 'Invalid request body' instead of the modeled ValidationException.
AWS: Smithy: DescribeVcenterClients -> @http GET /DescribeVcenterClients, input `maxResults` targets `MaxResultsType` with @range min 1 max 1000, bound via @httpQuery('maxResults'); errors include `ValidationException` (errorKind client, @httpError 400) whose members are message, code, reason (target `ValidationExceptionReason`) and fieldList. Recorded behavior: a maxResults above 1000 returns 400 with __type 'com.amazon.mgn#ValidationException', reason 'FIELD_VALIDATION_FAILED', an x-amzn-errortype header naming ValidationException, and a message whose fixed frame is "Validation Failed for parameter '<ValidationException(message='<Request>.<member> must be equal or smaller than <max>')>'" — here "Validation Failed for parameter '<ValidationException(message='DescribeVcenterClientsRequest.max_results must be equal or smaller than 1000')>'", with the request shape name, the member name and the @range max taken from the model and the request.
Emulator: returns 400 but with __type 'BadRequestException', x-amzn-errortype 'BadRequestException', message 'Invalid request body', and no `reason` member.
Why: the status matches but the error TYPE does not, so every SDK's modeled-error dispatch falls through to a generic/unknown error: a client that catches ValidationException (or inspects `reason`) to report which field was out of range sees an unmodeled BadRequestException and an unactionable message.
Fix: the DescribeVcenterClients handler's input validation — raise the modeled ValidationException with reason FIELD_VALIDATION_FAILED and the range message, instead of the generic request-body rejection.
Traces: mgn-vcenter-clients-describe-max-results-bound#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 (mgn-application-create-update-archive-delete#task#5, CreateApplication): status expected 409, got 201
  $.message: missing (expected 'Application with name SIM2REAL-PROBE-MGN-APP-r87367fe701-RENAMED already exists', got None)
  $.resourceId: missing (expected 'app-e3333719416690720', got None)
  $.__type: missing (expected 'com.amazon.mgn#ConflictException', got None)
  $headers.x-amzn-errortype: missing (expected a ValidationException/ConflictException errortype header, got None)
  [the application name and app- id above are per-run values that fill the message template]

Cause 2 (mgn-connector-name-and-settings-refusals#task#2, CreateConnector): status expected 409, got 201
  $.message: missing (expected 'Connector with the same name already exists.', got None)
  $.code: missing (expected 'ConnectorNameAlreadyExists', got None)
  $.__type: missing (expected 'com.amazon.mgn#ConflictException', got None)
  $headers.x-amzn-errortype: missing
  (cluster also covers mgn-connector-name-and-settings-refusals#task#8)

Cause 3 (mgn-application-wave-associate-disassociate#task#6, AssociateApplications): status expected 409, got 200
  $: empty_body — expected {'message': 'Application is already associated with another wave.', 'errors': [{'message': 'ErrorMessages.APPLICATION_ALREADY_ASSOCIATED_WITH_WAVE', 'code': '', 'resourceId': 'app-65d3c93dd085b86a0', 'resourceType': 'Application'}], '__type': 'com.amazon.mgn#ConflictException'}, got {}
  $headers.x-amzn-errortype: missing
  [the app- id is a per-run value]

Cause 4 (mgn-application-wave-associate-disassociate#task#11, DisassociateApplications): status expected 409, got 200
  $: empty_body — expected {'message': 'Application app-65d3c93dd085b86a0 is not associated with wave wave-a018f6366296e7d50.', 'errors': None, '__type': 'com.amazon.mgn#ConflictException'}, got {}
  $headers.x-amzn-errortype: missing
  [both ids are per-run values that fill the message template]

Cause 5 (mgn-vcenter-clients-describe-max-results-bound#task#2, DescribeVcenterClients, 400 vs 400):
  $.message: value_mismatch (expected "Validation Failed for parameter '<ValidationException(message='DescribeVcenterClientsRequest.max_results must be equal or smaller than 1000')>'", got 'Invalid request body')
  $.reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  $.__type: value_mismatch (expected 'com.amazon.mgn#ValidationException', got 'BadRequestException')
  $headers.x-amzn-errortype: shape_mismatch (expected a ValidationException errortype, got 'BadRequestException')

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Representative step: fixture mgn-application-create-update-archive-delete, step task#5 — POST /CreateApplication twice with the same `name`; the second call answers 201 instead of 409 ConflictException.
4. POST /CreateConnector twice with the same `name` (mgn-connector-name-and-settings-refusals#task#2): 201 instead of 409 / code ConnectorNameAlreadyExists.
5. POST /AssociateApplications for an application already associated with another wave (mgn-application-wave-associate-disassociate#task#6): 200 instead of 409.
6. POST /DisassociateApplications for an unassociated (waveID, applicationID) pair (task#11): 200 instead of 409.
7. GET /DescribeVcenterClients?maxResults=<value above 1000> (mgn-vcenter-clients-describe-max-results-bound#task#2): 400 BadRequestException 'Invalid request body' instead of ValidationException with reason FIELD_VALIDATION_FAILED.
8. Re-replay every fixture#step listed in Traces/trace_ids to confirm all five causes are closed.
