Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-data-source-without-environment-or-connection-rejected
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-data-source-without-environment-or-connection-rejected datazone-project-data-source-listing
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateDataSource|4xx->2xx|$.message
Issue-Key: datazone|CreateDataSource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|CreateDataSource|4xx->2xx|status
Issue-Key: datazone|ListDataSources|2xx->2xx|$.items[*]
Issue-Key: datazone|GetDataSourceRun|4xx->4xx|$.message
Issue-Key: datazone|ListDataSources|4xx->5xx|$.message
Issue-Key: datazone|ListDataSources|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: datazone|ListDataSources|4xx->5xx|status
Issue-Key: datazone|ListDataSources|2xx->4xx|$.items
Issue-Key: datazone|ListDataSources|2xx->4xx|status
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone data source create and list skip required validation and route handling

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataSource

## Description
A data source that AWS refuses is created and then listed, ListDataSources has an unimplemented route branch and a wrong empty-result behaviour, and a not-found message is reworded. 5 net-new causes are bundled here.

Cause 1 of 5 — CreateDataSource with neither environmentIdentifier nor connectionIdentifier returns 201 instead of 400.
AWS: the recorded response is 400 with body {"message": "Both ConnectionIdentifier and EnvironmentIdentifier cannot be empty, either one has to be present"} — fixed text, no variable parts — plus an x-amzn-errortype header (ValidationException, modeled httpError 400).
Emulator: 201, creating a data source with no environment or connection at all.
Why: a malformed data source is persisted and later run attempts fail far from the cause; the client is told its invalid request succeeded.
Fix: the CreateDataSource handler's cross-member validation.
Traces: datazone-data-source-without-environment-or-connection-rejected#task#5.

Cause 2 of 5 — ListDataSources then returns the data source that should not exist.
AWS: the recorded ListDataSources for that project is an empty items list, because the create was rejected.
Emulator: items contains the bogus data source (domainId, dataSourceId, name, type GLUE, status CREATING, enableSetting, createdAt/updatedAt).
Why: the invalid resource becomes visible to every consumer of the list, and project teardown trips over it.
Fix: fixing cause 1 removes the row; this is a separate failing step to re-replay.
Traces: datazone-data-source-without-environment-or-connection-rejected#task#6.

Cause 3 of 5 — GetDataSourceRun's 404 message does not match AWS.
AWS: the recorded 404 body is "Data Source Run not found with domainId = <domainId> and dataSourceRunId = <dataSourceRunId>" — fixed text "Data Source Run not found with domainId = " ... " and dataSourceRunId = " with the domain id and run id taken from the request path.
Emulator: "Data source run not found" with no identifiers.
Why: clients that match AWS's wording or extract the identifiers from the message fail; operators lose the context AWS puts in the error.
Fix: the ResourceNotFoundException message in the GetDataSourceRun handler.
Traces: datazone-data-source-without-environment-or-connection-rejected#task#8.

Cause 4 of 5 — ListDataSources without the required projectIdentifier returns 501 NotImplemented instead of 400.
AWS: Smithy ListDataSources -> GET /v2/domains/{domainIdentifier}/data-sources with projectIdentifier bound @httpQuery and REQUIRED. Omitting it is a validation error: the recorded response is 400 with message "1 validation error detected: Value at 'projectIdentifier' failed to satisfy constraint: Member must not be null" — fixed template "<N> validation error detected: Value at '<member>' failed to satisfy constraint: Member must not be null" with the member name from the model.
Emulator: 501 with x-amzn-errortype NotImplemented and message "operation GET /v2/domains/<domainId>/data-sources is not implemented in this emulator" — the route is only matched when the query string carries projectIdentifier, so a request missing it falls through to the not-implemented handler.
Why: a 501 tells the client the whole operation is unsupported (and is not a client error), so SDK retry/validation logic and any capability probe draw the wrong conclusion.
Fix: route matching for GET .../data-sources must not depend on the query string; the missing required member must be rejected by input validation with ValidationException 400.
Traces: datazone-project-data-source-listing#task#7.

Cause 5 of 5 — ListDataSources for a project with no data sources returns 404 instead of 200 with an empty list.
AWS: the recorded response is 200 with items [] (ListDataSources output requires items).
Emulator: 404 and no items member.
Why: a client paging a project's data sources must treat "no data sources" as an error, and pagination loops abort.
Fix: the ListDataSources handler's lookup — an empty result is 200 with an empty list, not ResourceNotFoundException.
Traces: datazone-project-data-source-listing#task#9.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-data-source-without-environment-or-connection-rejected#task#5 (CreateDataSource): "status: expected 400, got 201"; expected message 'Both ConnectionIdentifier and EnvironmentIdentifier cannot be empty, either one has to be present' and x-amzn-errortype, both missing.
- #task#6 (ListDataSources): "$.items[0]: extra (expected None, got {'domainId': ..., 'dataSourceId': ..., 'type': 'GLUE', 'status': 'CREATING', ...})".
- #task#8 (GetDataSourceRun 404/404): expected 'Data Source Run not found with domainId = dzd_0mxg25d6q00001 and dataSourceRunId = sim2realdzabsentb095e805b6', got 'Data source run not found'.
- datazone-project-data-source-listing#task#7 (ListDataSources): "status: expected 400, got 501"; expected "1 validation error detected: Value at 'projectIdentifier' failed to satisfy constraint: Member must not be null", got 'operation GET /v2/domains/dzd_0mxg29v0f00001/data-sources is not implemented in this emulator' with errortype NotImplemented.
- #task#9 (ListDataSources): "status: expected 200, got 404"; "$.items: missing (expected [], got None)".
Model: ListDataSources GET /v2/domains/{domainIdentifier}/data-sources, projectIdentifier @httpQuery required, output requires items; ValidationException httpError 400.

## Steps to Reproduce
1. POST .../data-sources with no environmentIdentifier and no connectionIdentifier — 201 instead of 400.
2. GET .../data-sources?projectIdentifier=... — the bogus data source is listed.
3. GET .../data-source-runs/{unknown} — message lacks the domainId/dataSourceRunId AWS includes.
4. GET .../data-sources with no projectIdentifier query parameter — 501 NotImplemented instead of 400 ValidationException.
5. GET .../data-sources?projectIdentifier=<project with none> — 404 instead of 200 {"items": []}.
6. Replay datazone-data-source-without-environment-or-connection-rejected step task#5 and the steps in trace_ids.
