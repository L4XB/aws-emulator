Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.create-user-profile-for-absent-iam-role-rejected datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted datazone.lineage-run-events-version-job-node-history datazone.lineage-abort-run-event-moves-job-run-to-abort datazone.post-lineage-event-without-event-time-rejected datazone.query-graph-misordered-match-clauses-rejected datazone.time-series-data-points-window-and-summary
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.create-user-profile-for-absent-iam-role-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted|run#25|AssertionError|assert (job_run["typeName"], job_run["sourceIdentifier"]) == (
Issue-Key: datazone.lineage-run-events-version-job-node-history|run#17|AssertionError|assert feeding == [f"{_JOBS}.{job}/{second_run}"], (
Issue-Key: datazone.lineage-abort-run-event-moves-job-run-to-abort|run#15|AssertionError|assert [n["id"] for n in nodes] == [run_node_id], (
Issue-Key: datazone.post-lineage-event-without-event-time-rejected|run#19|AssertionError|assert absent == (
Issue-Key: datazone.query-graph-misordered-match-clauses-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: datazone.time-series-data-points-window-and-summary|run#11|AssertionError|assert echoed == {"passingPercentage": percent, "evaluationsCount": 1}, (
Issue-Commit: 714f28c0b070a9dab816d04fef7c098c95f0de0f

# datazone: lineage graph wires datasets to job nodes instead of job runs, ABORT forks a second run node, and CreateUserProfile / QueryGraph / PostTimeSeriesDataPoints skip AWS's guards and projection — 6 net-new causes

> _Note: this issue was identified against the code base at commit `714f28c0b070a9dab816d04fef7c098c95f0de0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostLineageEvent

## Description
Six independent net-new causes in the DataZone data plane: the OpenLineage graph builder links and versions the wrong nodes, two refusals AWS performs are missing, and one response projects too much. They are bundled because they all belong to the datazone service; each needs its own change.

The open issue 20261209T121748Z-datazone-lineage-events-and-graph-queries-use-the.md covers four *other* lineage causes (GetLineageEvent content-type, read-after-delete, QueryGraph node edge/typeRevision projection, and a QueryGraph traversal wrongly rejected 400) and carries only GetLineageEvent/QueryGraph wire keys; it does not describe the dataset->job-run edge, the ABORT fork, the GetLineageNode not-found wording, the QueryGraph match-clause ordering guard, CreateUserProfile or PostTimeSeriesDataPoints. The open issue 20261209T121748Z-datazone-entity-owners-and-iam-user-profiles-are.md covers missing details.iam.principalId and owner guards, not the IAM-role existence check in cause 1. The open stub issues (GetLineageNode, DeleteLineageEvent) name unimplemented operations, not these behaviours.

Cause 1 of 6 — CreateUserProfile registers an IAM role ARN that names no role.
AWS: CreateUserProfile validates the principal against IAM before creating a profile; for an ARN in the caller's own account naming a role that does not exist the call is refused with AccessDeniedException (Smithy: CreateUserProfile declares AccessDeniedException httpError 403; POST /v2/domains/{domainIdentifier}/user-profiles, success @http code 201) and the message is "Failed to validate IAM role with error: '" + IAM's own detail, which begins "The role with name <roleName> cannot be found." and ends with the closing single quote. The fixed text is "Failed to validate IAM role with error: 'The role with name " ... " cannot be found." and the trailing "'"; the role name is taken from the request's userIdentifier, and the IAM request id relayed inside the quotes is a per-run value. No profile is left behind, so GetUserProfile for that ARN is refused with ResourceNotFoundException "User profile not found".
Emulator: returns HTTP 201 with a fully ACTIVATED IAM profile ({'type': 'IAM', 'status': 'ACTIVATED', 'details': {'iam': {'arn': 'arn:aws:iam::<account>:role/<absent role>'}}}) — no IAM existence check at all.
Why: a client that typos a role ARN (or whose role was deleted) believes it granted DataZone access to a principal that cannot be assumed; the profile is a dangling identity that AWS would never have created, and the negative path (403 + the quoted IAM detail) that callers branch on never occurs.
Fix: the CreateUserProfile handler's validation — resolve userIdentifier against IAM state before writing the profile and raise AccessDeniedException with the message template above.
Traces: datazone.create-user-profile-for-absent-iam-role-rejected.

Cause 2 of 6 — an output dataset node's upstream is the job node, not the job-run node.
AWS: processing an OpenLineage COMPLETE run event materialises three node kinds and wires dataset -> job RUN -> dataset: the output dataset node (amazon.datazone.DatasetLineageNodeType, sourceIdentifier "<namespace>/<name>") has exactly one upstream node, and that node is the run, typeName amazon.datazone.JobRunLineageNodeType with sourceIdentifier "<job namespace>.<job name>/<runId>", whose own single upstream is the input dataset node. Smithy: GetLineageNode returns typeName, sourceIdentifier, upstreamNodes, downstreamNodes.
Emulator: the output dataset's upstream is the JOB node — typeName amazon.datazone.JobLineageNodeType with sourceIdentifier "<job namespace>.<job name>" (no runId) — so the per-run hop is missing from the graph.
Why: impact analysis and lineage UIs cannot tell which *run* produced a dataset version; every run of a job collapses onto one edge, and a client walking upstream from a dataset never reaches the run's inputs.
Fix: the PostLineageEvent processing/graph-builder state that creates the dataset/job/job-run nodes and their edges (the output dataset must be attached to the run node, the run node to the job and to the inputs).
Traces: datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted, datazone.lineage-run-events-version-job-node-history.

Cause 3 of 6 — an ABORT event for an existing runId creates a second job-run node instead of moving the existing one to ABORT.
AWS: a START run event creates one job-run node (amazon.datazone.JobRunLineageNodeType) whose JobRunForm reports status START; an ABORT event carrying the same run.runId updates that same node — ListLineageNodeHistory for "<job namespace>.<job name>/<runId>" still reports exactly one node id, now with JobRunForm status ABORT and jobRunSourceIdentifier "<namespace>.<name>/<runId>" / job {"id": "<namespace>.<name>"}.
Emulator: after the ABORT the history for the same run source holds 2 nodes, i.e. a second run node was created for the same runId.
Why: a client counting runs or reading "the" run node sees duplicate runs and cannot tell which record is current; run status transitions are not idempotent on runId.
Fix: the PostLineageEvent run-event processing — key job-run nodes by (job, runId) and update the existing node's JobRunForm status rather than inserting a new node.
Traces: datazone.lineage-abort-run-event-moves-job-run-to-abort.

Cause 4 of 6 — GetLineageNode's not-found message is reworded.
AWS: GetLineageNode for a sourceIdentifier that was never materialised is refused with ResourceNotFoundException (Smithy: ResourceNotFoundException httpError 404 on GetLineageNode) and the message is exactly "The given LineageNode doesn't exist. Try creating LineageNode before accessing it." — entirely fixed text, no variable parts. ListLineageNodeHistory for the same identifier is refused with the same code and message.
Emulator: ResourceNotFoundException with message "Lineage node not found".
Why: clients and tests that match on AWS's message text (and support tooling that keys on it) do not recognise the refusal; the emulator's wording is not AWS's.
Fix: the GetLineageNode / ListLineageNodeHistory handlers' not-found error construction (validation/serializer).
Traces: datazone.post-lineage-event-without-event-time-rejected.

Cause 5 of 6 — QueryGraph does not validate match-clause ordering (and, per the model, clause count).
AWS: QueryGraph requires the first match clause to be an entityPattern and the second a relationPattern; a relationPattern placed first is refused with ValidationException (Smithy: QueryGraph declares ValidationException httpError 400; POST /v2/domains/{domainIdentifier}/graph/query, success 200) and message "First Match Clause must be an EntityPattern" (fixed text). Two entity patterns are refused with "Second Match Clause must be a RelationPattern", and more than two clauses with "1 validation error detected: Value at 'match' failed to satisfy constraint: Member must have length less than or equal to 2" — the model backs the last one directly (QueryGraph.input.match @length min 2 max 2).
Emulator: match=[relationPattern, entityPattern] is answered HTTP 200 with an items page (a lineageNode item), so no ordering guard exists. The two further refusals above were not reached by the check once the first one returned 200, but they are the same guard family on the same input.
Why: a client with a mis-built traversal gets arbitrary results instead of being told its query is malformed, so it silently reads the wrong part of the graph rather than failing fast.
Fix: the QueryGraph input validation (clause ordering and the modeled 2-clause length), raising ValidationException with the messages above.
Traces: datazone.query-graph-misordered-match-clauses-rejected.

Cause 6 of 6 — PostTimeSeriesDataPoints echoes the whole posted form content instead of only the form type's summary members.
AWS: the response's forms[].content carries only the members the managed form type marks with the @amazon.datazone#timeSeriesSummary trait — for amazon.datazone.DataQualityResultFormType those are passingPercentage and evaluationsCount — while the full document (evaluations, description, applicableFields, details, status, ...) is returned by GetTimeSeriesDataPoint/ListTimeSeriesDataPoints. Recorded/documented behavior: the check reads the trait out of GetFormType(amazon.datazone.DataQualityResultFormType).model.smithy, so the summary member set is whatever that managed type declares, not a hardcoded pair; Smithy models PostTimeSeriesDataPoints -> forms (TimeSeriesDataPointFormOutputList) with @http code 201.
Emulator: returns the posted content verbatim, e.g. {'evaluations': [...], 'passingPercentage': 100.0, 'evaluationsCount': 1} where AWS returns {'passingPercentage': 100.0, 'evaluationsCount': 1}.
Why: a client that treats the post response as the summary projection (the cheap read AWS designed it to be) cannot distinguish summary from detail, and sees payloads AWS never returns on that path — the point of the timeSeriesSummary trait is lost.
Fix: the PostTimeSeriesDataPoints handler's response projection — filter forms[].content to the summary members declared by the referenced form type.
Traces: datazone.time-series-data-points-window-and-summary.

## Evidence
Replay of simparity-behavioral-aws-v1 (datazone 59/75 passed; these are 7 of the failures).

Cause 1 — datazone.create-user-profile-for-absent-iam-role-rejected: AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'domainId': 'dzd_...', 'id': '000001a2-5ae6-96f3-0000-000000000003', 'type': 'IAM', 'status': 'ACTIVATED', 'details': {'iam': {'arn': 'arn:aws:iam::<account>:role/<absent role name>'}}}. Expected: AccessDeniedException (403) with a message starting "Failed to validate IAM role with error: 'The role with name <roleName> cannot be found." and ending with "'".

Cause 2 — datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted: AssertionError: upstream of the output is 'amazon.datazone.JobLineageNodeType' '<jobNamespace>.<jobName>'; expected ('amazon.datazone.JobRunLineageNodeType', '<jobNamespace>.<jobName>/<runId>'). datazone.lineage-run-events-version-job-node-history: AssertionError: the latest curated version is fed by ['<jobsNamespace>.<job>'], expected the second run's node ('<jobsNamespace>.<job>/<runId>').

Cause 3 — datazone.lineage-abort-run-event-moves-job-run-to-abort: AssertionError: the aborted run is 2 node(s), not the one node the START created (ListLineageNodeHistory for "<namespace>.<name>/<runId>").

Cause 4 — datazone.post-lineage-event-without-event-time-rejected: AssertionError: once the accepted event's node exists, the refused event's output dataset read as ('ResourceNotFoundException', 'Lineage node not found'); expected ('ResourceNotFoundException', "The given LineageNode doesn't exist. Try creating LineageNode before accessing it."). (The eventTime rejection itself passed.)

Cause 5 — datazone.query-graph-misordered-match-clauses-rejected: AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'items': [{'lineageNode': {..., 'typeName': 'amazon.datazone.JobLineageNodeType', ...}}]} for match=[relationPattern, entityPattern]; expected ('ValidationException', 'First Match Clause must be an EntityPattern').

Cause 6 — datazone.time-series-data-points-window-and-summary: AssertionError: post answered content {'evaluations': [{'types': ['Completeness'], 'description': 'Completeness "order_id" >= 0.9', 'details': {}, 'applicableFields': ['order_id'], 'status': 'PASS'}], 'passingPercentage': 100.0, 'evaluationsCount': 1}, expected only the summary members {'passingPercentage': <percent>, 'evaluationsCount': 1}.

Model (service-com-amazonaws-datazone-datazone): CreateUserProfile POST /v2/domains/{domainIdentifier}/user-profiles, 201, AccessDeniedException 403 / ResourceNotFoundException 404 / ValidationException 400; QueryGraph POST /v2/domains/{domainIdentifier}/graph/query, 200, input match @length min 2 max 2, ValidationException 400; GetLineageNode GET /v2/domains/{domainIdentifier}/lineage/nodes/{identifier} with typeName/sourceIdentifier/upstreamNodes/downstreamNodes and ResourceNotFoundException 404; ListLineageNodeHistory GET .../history -> nodes, ResourceNotFoundException 404; PostTimeSeriesDataPoints POST .../time-series-data-points, 201 -> forms.

## Steps to Reproduce
1. CreateDomain, wait for AVAILABLE. Call CreateUserProfile(domainIdentifier=<domain>, userIdentifier="arn:aws:iam::<account>:role/<a role that does not exist>", userType="IAM_ROLE") -> observed HTTP 201 with an ACTIVATED IAM profile; expected 403 AccessDeniedException "Failed to validate IAM role with error: 'The role with name <roleName> cannot be found. ...'" and GetUserProfile for that ARN refused ResourceNotFoundException "User profile not found".
2. PostLineageEvent with an OpenLineage COMPLETE run event (job {namespace,name}, run.runId, one input and one output dataset); wait for processingStatus SUCCESS. GetLineageNode on the output dataset's upstream node -> observed typeName amazon.datazone.JobLineageNodeType / sourceIdentifier "<ns>.<name>"; expected amazon.datazone.JobRunLineageNodeType / "<ns>.<name>/<runId>" whose own upstream is the input dataset.
3. PostLineageEvent a START event for a runId, then an ABORT event with the same runId; ListLineageNodeHistory("<ns>.<name>/<runId>") -> observed 2 nodes; expected 1 node (the START's node) whose JobRunForm status is now ABORT.
4. GetLineageNode(domainIdentifier=<domain>, identifier="<namespace>/<never-created dataset>") -> observed ResourceNotFoundException "Lineage node not found"; expected "The given LineageNode doesn't exist. Try creating LineageNode before accessing it.".
5. QueryGraph(domainIdentifier=<domain>, match=[{"relationPattern": {"relationType": "LINEAGE", "relationDirection": "OUT"}}, {"entityPattern": {"entityType": "LINEAGE_NODE", "identifier": <node id>}}]) -> observed 200 with items; expected 400 ValidationException "First Match Clause must be an EntityPattern". Also try [entity, entity] (expect "Second Match Clause must be a RelationPattern") and [entity, relation, relation] (expect "1 validation error detected: Value at 'match' failed to satisfy constraint: Member must have length less than or equal to 2").
6. PostTimeSeriesDataPoints on an owned ASSET with one form of typeIdentifier amazon.datazone.DataQualityResultFormType -> observed forms[0].content echoing the whole posted document; expected only the form type's @amazon.datazone#timeSeriesSummary members (passingPercentage, evaluationsCount).
7. Replay the seven check ids in trace_ids.
