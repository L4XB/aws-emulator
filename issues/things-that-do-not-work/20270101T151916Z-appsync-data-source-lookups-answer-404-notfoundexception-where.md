Issue-Source: trace-sweep-divergence
Issue-Trace: appsync-create-resolver-conflict-detection-enum
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appsync-create-resolver-conflict-detection-enum
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync|CreateResolver|4xx->4xx|$.message
Issue-Key: appsync|CreateResolver|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: appsync|CreateResolver|4xx->4xx|status
Issue-Key: appsync|DeleteDataSource|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Commit: 85d19735d7735969ddac61cd1c65bd32024d411d

# appsync data-source lookups answer 404 NotFoundException where AWS answers the operation's own result (CreateResolver syncConfig refusal, DeleteDataSource)

> _Note: this issue was identified against the code base at commit `85d19735d7735969ddac61cd1c65bd32024d411d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResolver

## Description
Two net-new root causes in how the AppSync emulator resolves a data-source NAME inside an operation whose result does not depend on that name resolving. 2 causes in this issue; BOTH must be closed before submitting. Both were replayed in the same wire fixture (appsync-create-resolver-conflict-detection-enum) and both end in the same wrong answer: a 404 NotFoundException produced by a per-API data-source `contains_key` guard, where AWS answers the operation's own modelled result. The open issue 20261029T174359Z-appsync-control-plane-error-semantics-not-found-bad.md describes a related family of inverted not-found/bad-request classification in AppSync, but it is a BEHAVIORAL issue carrying none of the replay keys below (its checks are a different set), so neither cause here is covered by it.

=== Cause 1 of 2: CreateResolver refuses a syncConfig with 404 NotFoundException for the named data source instead of the modelled 400 BadRequestException about versioned items ===
AWS: Smithy (appsync) CreateResolver — POST /v1/apis/{apiId}/types/{typeName}/resolvers, http code 200 — models BadRequestException|400, ConcurrentModificationException|409, InternalFailureException|500, NotFoundException|404, UnauthorizedException|401, and documents CreateResolverRequest$syncConfig as "The SyncConfig for a resolver attached to a versioned data source". Recorded behavior for a CreateResolver that specifies syncConfig (conflict detection/handler) while its dataSourceName does not resolve to a DynamoDB data source configured for versioned items is 400 BadRequestException with the message 'Data source must be configured for versioned items when specifying SyncConfig on the resolver.' — that message is entirely FIXED text: it interpolates no request value, no data-source name and no api id. I.e. the versioned-data-source precondition is decided for the request as submitted and refused as a permanent INPUT error, and it is decided ahead of (or instead of) reporting the named data source as a missing resource.
Emulator: 404 with x-amzn-errortype: NotFoundException and the message 'No data source found named <dataSourceName>' — fixed text 'No data source found named ' plus the dataSourceName taken verbatim from the request (recorded here as the fixture's probe data-source name). The HTTP status (404 vs 400), the error code (NotFoundException vs BadRequestException) and the message all diverge.
Why: a client cannot tell a permanently invalid resolver definition from a transient missing dependency. SDK/IaC code that treats NotFoundException as "the dependency is not there yet, create it and retry" retries forever, and code that branches on BadRequestException to surface "your syncConfig needs a versioned data source" to the user never fires — so the actual defect in the caller's resolver definition is never reported.
Fix: the CreateResolver handler's refusal ordering — its dataSourceName existence check runs and returns NotFoundException before the syncConfig/versioned-data-source precondition is ever evaluated, so the versioned refusal is unreachable whenever the named data source does not resolve. The syncConfig precondition must be decided first (and must cover an unresolvable dataSourceName) so the operation answers its modelled BadRequestException with AWS's fixed sentence.
Traces: appsync-create-resolver-conflict-detection-enum#task#17 (expected 400 / 'Data source must be configured for versioned items when specifying SyncConfig on the resolver.', got 404 NotFoundException / 'No data source found named sim2real_probe_cdtable_187aaab4'). Code: services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/ops/create_resolver.rs lines 366-375 (the data-source existence guard returning NotFoundException) vs lines 408-420 (crate::state::versioned_data_source_refusal, reached only when the lookup succeeded).

=== Cause 2 of 2: DeleteDataSource answers 404 NotFoundException for a data-source name the API's store does not hold, where the recorded response is 200 with an empty body ===
AWS: Smithy (appsync) DeleteDataSource — DELETE /v1/apis/{apiId}/datasources/{name}, output shape DeleteDataSourceResponse is EMPTY and the operation's http code is 200; it models BadRequestException|400, ConcurrentModificationException|409, InternalFailureException|500, NotFoundException|404, UnauthorizedException|401. Recorded behavior only: the teardown delete of this fixture's data source is 200 with an empty body. Hypothesis: AWS either still holds the data source at this point in the fixture (so the emulator dropped a write the recording kept) or answers the delete of an already-absent name idempotently; either way the recorded contract for this request is 200 with an empty body, not a refusal.
Emulator: 404 NotFoundException, produced by the handler's `contains_key` guard over the API's per-API data-source map — the same per-API map whose miss produces Cause 1's 404 for the same name in the same fixture.
Why: teardown and infrastructure-as-code loops delete unconditionally and tolerate a repeated or redundant delete; a hard 404 turns an idempotent cleanup into a failed stack/teardown, and the divergence is a status class change (success -> client error) rather than a message detail.
Fix: the DeleteDataSource handler's not-found branch (and, if the record is genuinely missing, the data-source persistence/lookup the create and the delete share in this service's state) — the delete must answer 200 with an empty body for this request rather than refusing it.
Traces: appsync-create-resolver-conflict-detection-enum#teardown#23 (expected 200, got 404). Code: services/service-com-amazonaws-appsync-awsdeepdishcontrolplaneservice/src/ops/delete_data_source.rs lines 179-184 (the contains_key not-found guard) and src/state.rs lines 3113-3124 (data_sources_of_mut, the per-API map both the create and the delete key by the request's apiId).

## Evidence
Cause 1 — fixture appsync-create-resolver-conflict-detection-enum, step task#17, operation CreateResolver: 'status: expected 400, got 404'; '$.message: value_mismatch (expected "Data source must be configured for versioned items when specifying SyncConfig on the resolver.", got "No data source found named sim2real_probe_cdtable_187aaab4")'; '$headers.x-amzn-errortype: shape_mismatch (expected <shaped-not-asserted>, got "NotFoundException")'. Expected message is wholly fixed text; the emulator's message is fixed text plus the request's dataSourceName.
Cause 2 — same fixture, step teardown#23, operation DeleteDataSource: 'status: expected 200, got 404'. Recorded response body for the step is empty, matching the model's empty DeleteDataSourceResponse and http code 200; the emulator answers 404 NotFoundException instead.
Replay summary: trace_set simparity-wire-aws-v1, 1551 steps, 1530 passed, 20 mismatched; these two clusters carry no stub_path and no owned_by, i.e. no already-filed issue carries their replay keys.

## Steps to Reproduce
Cause 1: CreateGraphqlApi, then CreateResolver(apiId=<that api>, typeName=<existing type>, fieldName=<field>, dataSourceName=<a name that is not a DynamoDB data source configured for versioned items — e.g. the fixture's probe name>, syncConfig={conflictDetection: 'VERSION', conflictHandler: 'OPTIMISTIC_CONCURRENCY'}, requestMappingTemplate/responseMappingTemplate set). Expect 400 BadRequestException with message exactly 'Data source must be configured for versioned items when specifying SyncConfig on the resolver.'; the emulator returns 404 NotFoundException 'No data source found named <dataSourceName>'.
Cause 2: on the same api, DELETE /v1/apis/{apiId}/datasources/{name} for the fixture's data-source name as the teardown does. Expect 200 with an empty JSON body; the emulator returns 404 NotFoundException.
Both: replay fixture appsync-create-resolver-conflict-detection-enum and confirm steps task#17 and teardown#23 pass.
