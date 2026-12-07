Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni.view-without-a-datastore-is-stored-but-fails-to-bind-in-a-query cloudwatchomni.redefining-a-view-changes-what-a-query-over-it-binds
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni.view-without-a-datastore-is-stored-but-fails-to-bind-in-a-query|run#8|AssertionError|assert message == (
Issue-Key: cloudwatchomni.redefining-a-view-changes-what-a-query-over-it-binds|run#8|AssertionError|assert (code, message) == ("ValidationException", (
Issue-Commit: 2dbbb32f7193fef6329ce9dbe7a4059b417f212d

# cloudwatchomni StartTelemetryQuery: a query over a view whose definition reads no datastore is refused with the generic "no datastore in FROM" message instead of AWS's view-bind failure naming the view

> _Note: this issue was identified against the code base at commit `2dbbb32f7193fef6329ce9dbe7a4059b417f212d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTelemetryQuery

## Description
Cause 1 of 1: StartTelemetryQuery collapses a view-BINDING failure into the refusal of a query that names nowhere to read from, so the message loses the view-bind frame and the name of the view that could not be bound. Failing checks: cloudwatchomni.view-without-a-datastore-is-stored-but-fails-to-bind-in-a-query, cloudwatchomni.redefining-a-view-changes-what-a-query-over-it-binds.

AWS: Smithy (services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json): StartTelemetryQuery input queryString (@length 1..64000, required) + sessionId; modeled errors AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400) — "A parameter is specified incorrectly". CreateView admits a `definition` for being one SQL query without resolving what it reads (its only errors are ValidationException/ConflictException/...), so a view whose body has no FROM clause is stored successfully. The model fixes no message text, so the message is recorded behavior only: a query whose FROM clause names such a view is refused ValidationException / HTTP 400 with
  "Error during planning: Failed to bind view `<viewName>`: Error during planning: view body parse failed: validation error: At least one datastore is required in FROM clause"
The fixed text is everything but <viewName>; the one variable part is the view name as the query's FROM clause named it, rendered inside backticks. The inner clause ("validation error: At least one datastore is required in FROM clause") is the view BODY's own fault, reported through the outer "Failed to bind view" frame that says which relation of the submitted query failed to bind.

Emulator: the refusal carries the right code and status (ValidationException, 400) but the wrong message — the wholly fixed string
  "Invalid SQL: validation error: At least one datastore is required in FROM clause"
which is the refusal AWS gives a query that itself names no datastore at all. The view-bind frame and the view's name are absent, and an "Invalid SQL: " opening the AWS message for this class does not carry is prepended.

Why: a client cannot tell the two distinct faults apart. One says the submitted query forgot its FROM clause; the other says one named view in the FROM clause is unbindable and names WHICH view. Tooling that parses the refusal to point a user at the offending view (or that retries after UpdateView against the named view) gets no view name, and anything matching on the "Failed to bind view" / "view body parse failed" wording never matches. On a multi-relation query the emulator's text misdirects the user to a clause that is in fact present and correct.

Fix: the query-admission path's view-binding step in the telemetry query module of the service state — the branch that turns "every name resolved, but the reading reached no datastore" into a refusal must distinguish a query that named no table/datastore at all (the existing fixed message) from one whose FROM named a view that resolved but whose definition reads no datastore, and for the latter compose the view-bind frame around the view-body fault, carrying the view name from the FROM clause. The reading already knows which view it descended into, so the name is available at the point the refusal is built.

Traces: cloudwatchomni.view-without-a-datastore-is-stored-but-fails-to-bind-in-a-query (asserts the message verbatim after CreateView(definition="SELECT 1") then StartTelemetryQuery("SELECT * FROM `<view>`")); cloudwatchomni.redefining-a-view-changes-what-a-query-over-it-binds (same refusal expected before UpdateView repoints the view at the default dataset; the check never reaches its post-update assertions). Emulator code: services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/state/telemetry_query.rs lines 164-172 (QUERY_MUST_NAME_A_DATASTORE) and lines 523-528 (the `reach.datastore` None branch inside admit_telemetry_query), surfaced by services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/ops/start_telemetry_query.rs lines 201-214.

## Evidence
Check cloudwatchomni.view-without-a-datastore-is-stored-but-fails-to-bind-in-a-query:
  expected Error.Code="ValidationException", Error.Message=
    "Error during planning: Failed to bind view `<view>`: Error during planning: view body parse failed: validation error: At least one datastore is required in FROM clause"
  actual   Error.Code="ValidationException", Error.Message=
    "Invalid SQL: validation error: At least one datastore is required in FROM clause"
  AssertionError: unexpected message 'Invalid SQL: validation error: At least one datastore is required in FROM clause'

Check cloudwatchomni.redefining-a-view-changes-what-a-query-over-it-binds:
  AssertionError: expected the unbindable view to be refused, got ValidationException: 'Invalid SQL: validation error: At least one datastore is required in FROM clause'
  (same expected message; the check then goes on to UpdateView and re-run the query, which it never reaches)

Status and error code match AWS (400 / ValidationException); only the message text diverges. The emulator's string is a compile-time constant with no variable part, so no view name can appear in it: services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend/src/state/telemetry_query.rs:171-172.

## Steps to Reproduce
1. StartTelemetryQuerySession(sessionName=<unique>) -> sessionId.
2. CreateView(name="view.<unique>", definition="SELECT 1")  — accepted by AWS and by the emulator; the definition names no datastore.
3. StartTelemetryQuery(sessionId=<sessionId>, queryString="SELECT * FROM `view.<unique>`").
   AWS: HTTP 400 ValidationException, message "Error during planning: Failed to bind view `view.<unique>`: Error during planning: view body parse failed: validation error: At least one datastore is required in FROM clause".
   Emulator: HTTP 400 ValidationException, message "Invalid SQL: validation error: At least one datastore is required in FROM clause".
4. For contrast, submit a query that names no relation at all (e.g. "SELECT 1"): AWS gives the "Invalid SQL: validation error: At least one datastore is required in FROM clause" text the emulator used in step 3, showing the two faults are collapsed onto one message.
5. (Second check) UpdateView(name=..., definition="SELECT `@message` FROM default WHERE `@timestamp` BETWEEN ...") then re-submit the step-3 query: it must now complete.
