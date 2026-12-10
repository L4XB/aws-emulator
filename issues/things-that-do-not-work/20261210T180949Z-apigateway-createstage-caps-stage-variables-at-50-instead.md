Issue-Source: trace-sweep-divergence
Issue-Trace: stage-variable-count-and-value-length-bounds
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: stage-variable-count-and-value-length-bounds
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|CreateStage|2xx->4xx|$.cacheClusterEnabled
Issue-Key: apigateway|CreateStage|2xx->4xx|$.cacheClusterStatus
Issue-Key: apigateway|CreateStage|2xx->4xx|$.createdDate
Issue-Key: apigateway|CreateStage|2xx->4xx|$.deploymentId
Issue-Key: apigateway|CreateStage|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|CreateStage|2xx->4xx|$.methodSettings
Issue-Key: apigateway|CreateStage|2xx->4xx|$.stageName
Issue-Key: apigateway|CreateStage|2xx->4xx|$.tracingEnabled
Issue-Key: apigateway|CreateStage|2xx->4xx|$.variables
Issue-Key: apigateway|CreateStage|2xx->4xx|status
Issue-Key: apigateway|GetStage|2xx->4xx|$.cacheClusterEnabled
Issue-Key: apigateway|GetStage|2xx->4xx|$.cacheClusterStatus
Issue-Key: apigateway|GetStage|2xx->4xx|$.createdDate
Issue-Key: apigateway|GetStage|2xx->4xx|$.deploymentId
Issue-Key: apigateway|GetStage|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|GetStage|2xx->4xx|$.methodSettings
Issue-Key: apigateway|GetStage|2xx->4xx|$.stageName
Issue-Key: apigateway|GetStage|2xx->4xx|$.tracingEnabled
Issue-Key: apigateway|GetStage|2xx->4xx|$.variables
Issue-Key: apigateway|GetStage|2xx->4xx|status
Issue-Key: apigateway|CreateStage|4xx->4xx|$.message
Issue-Key: apigateway|DeleteStage|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f19a7cfde150d31cd5a04dfd72d1eba3c736d89e

# apigateway CreateStage caps stage variables at 50 instead of AWS's 100 (4 causes)

> _Note: this issue was identified against the code base at commit `f19a7cfde150d31cd5a04dfd72d1eba3c736d89e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStage

## Description
FOUR net-new causes on the apigateway (REST, BackplaneControlService) wire surface sharing ONE fault: CreateStage enforces a 50-entry maximum on the `variables` map where AWS's limit is 100. A stage with 100 variables - the configuration AT AWS's limit - is refused, so the stage never exists and its read and delete both fail; and the over-limit refusal carries an emulator-composed message naming the wrong limit. All FOUR causes must be closed before this issue is submitted.

Cause 1 of 4: a stage with 100 variables is refused 400 instead of being created (fixture stage-variable-count-and-value-length-bounds, step task#6).
AWS: Smithy CreateStage - POST /restapis/{restApiId}/stages, success code 201; input {restApiId (httpLabel, required), stageName (required), deploymentId (required), description, cacheClusterEnabled (default false), cacheClusterSize, variables: MapOfStringToString, documentationVersion, canarySettings, tracingEnabled, tags}; output Stage{deploymentId, stageName, cacheClusterEnabled, cacheClusterStatus, methodSettings, variables, tracingEnabled, createdDate, lastUpdatedDate, ...}; errors BadRequestException 400, ConflictException 409, LimitExceededException 429, NotFoundException 404, TooManyRequestsException 429, UnauthorizedException 401. The model puts no @length on `variables`, so the limit is RECORDED BEHAVIOR ONLY - and the recorded refusal message states it: 100 stage variables per stage. The recording answers 201 for a 100-entry variables map and echoes every entry, with cacheClusterEnabled false, cacheClusterStatus 'NOT_AVAILABLE', methodSettings {}, tracingEnabled false and the deploymentId/stageName of the request.
Emulator: answers 400 with no Stage members at all (status expected 201, got 400; $.stageName, $.deploymentId, $.variables, $.cacheClusterEnabled, $.cacheClusterStatus, $.methodSettings, $.tracingEnabled, $.createdDate, $.lastUpdatedDate all missing).
Why: 50 to 100 variables is an ordinary configuration for a stage that parameterises integration URIs and backend settings; against the emulator such a stage cannot be created at all, and nothing in the API or model announces a 50 limit.
Fix: CreateStage's `variables` validation in the apigateway control-plane handler - raise the entry-count maximum to AWS's 100 and only refuse beyond it (the same bound belongs on UpdateStage's patch path).
Traces: stage-variable-count-and-value-length-bounds#task#6 (CreateStage, 201 vs 400).

Cause 2 of 4: GetStage on the refused stage answers 404 (fixture stage-variable-count-and-value-length-bounds, step task#7).
AWS: GetStage - GET /restapis/{restApiId}/stages/{stageName}, success 200, output Stage. The recording returns the stage created in cause 1 with its 100 variables and the same defaults (cacheClusterStatus 'NOT_AVAILABLE', methodSettings {}, tracingEnabled false).
Emulator: answers 404 with no Stage members, because cause 1 never wrote the stage.
Why: every stage-scoped operation downstream (invoke, UpdateStage, usage-plan apiStages, deployment pinning) is unreachable for such a stage in the emulator.
Fix: state follow-on of cause 1 - no separate change expected once CreateStage accepts 100 variables.
Traces: stage-variable-count-and-value-length-bounds#task#7 (GetStage, 200 vs 404).

Cause 3 of 4: the over-limit refusal message is emulator-composed and states the wrong limit (fixture stage-variable-count-and-value-length-bounds, step task#8; same cluster also covers task#12).
AWS: for a variables map PAST the limit AWS answers 400 BadRequestException whose message is the fixed sentence 'Too many stage variables defined.  Limit is 100.' - the entire sentence is fixed text (including the two spaces after the period), with 100 being the service's own bound; no count from the request appears in it.
Emulator: answers 400 with 'variables may carry at most 50 entries, got 101' - wholly different fixed text, a wrong limit (50) and a request-derived count (101) that AWS's template does not contain.
Why: a client or operator reading the refusal is told the limit is 50, so configurations get trimmed to half of what AWS allows; assertions written against AWS's message text fail.
Fix: CreateStage's variables-count validation error construction - emit BadRequestException 400 with AWS's exact sentence 'Too many stage variables defined.  Limit is 100.'.
Traces: stage-variable-count-and-value-length-bounds#task#8 (CreateStage, 400 vs 400, key $.message); the same cluster also covers stage-variable-count-and-value-length-bounds#task#12.

Cause 4 of 4: DeleteStage for the never-created stage answers 404 where AWS answers 202 (fixture stage-variable-count-and-value-length-bounds, step teardown#14).
AWS: DeleteStage - DELETE /restapis/{restApiId}/stages/{stageName}, success code 202 with an empty body; the recording deletes the stage created in cause 1 and answers 202.
Emulator: answers 404 - the stage is absent, so the teardown of a fixture that AWS completes fails.
Why: a client's cleanup path breaks and leaves the caller unable to tell a genuine missing-stage 404 from this one.
Fix: state follow-on of cause 1.
Traces: stage-variable-count-and-value-length-bounds#teardown#14 (DeleteStage, 202 vs 404).

Related but NOT covering: open issue 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md includes a stage-variable KEY-length validation cause and owns its own steps; the variables ENTRY-COUNT bound and its message are not in it, and all four clusters here report owned_by [].

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 269 fixtures replayed, 2592 steps (2539 passed, 50 mismatched, 0 errored, 3 blocked), score_pct 98.0, 35 clusters, bootstrap_signal false. All four clusters: service apigateway, verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture stage-variable-count-and-value-length-bounds, step task#6, operation CreateStage, divergence_key service=apigateway|CreateStage|status=201->400|keys=$.cacheClusterEnabled,$.cacheClusterStatus,$.createdDate,$.deploymentId,$.lastUpdatedDate,$.methodSettings,$.stageName,$.tracingEnabled,$.variables,status, affected_count 1:
  status: expected 201, got 400.
  $.variables: missing - expected the 100-entry map submitted ({'v000':'x0' ... 'v099':'x99'}; the literal names are per-run fixture data, the 100 entries are the point), got None.
  $.stageName / $.deploymentId missing (expected the requested stage name and deployment id), $.cacheClusterEnabled missing (expected False), $.cacheClusterStatus missing (expected 'NOT_AVAILABLE'), $.methodSettings missing (expected {}), $.tracingEnabled missing (expected False), $.createdDate / $.lastUpdatedDate missing.
  Smithy: CreateStage POST /restapis/{restApiId}/stages code 201, input variables: MapOfStringToString with no @length; BadRequestException 400 modeled.

Cause 2 - fixture stage-variable-count-and-value-length-bounds, step task#7, operation GetStage, divergence_key service=apigateway|GetStage|status=200->404|keys=...,status, affected_count 1:
  status: expected 200, got 404; every Stage member missing (same expected set as cause 1).

Cause 3 - fixture stage-variable-count-and-value-length-bounds, step task#8, operation CreateStage, divergence_key service=apigateway|CreateStage|status=400->400|keys=$.message, affected_count 2 (also task#12):
  status: expected 400, got 400 (the refusal itself is right).
  $.message: value_mismatch - expected 'Too many stage variables defined.  Limit is 100.' (entirely fixed text, two spaces before 'Limit'), got 'variables may carry at most 50 entries, got 101'.

Cause 4 - fixture stage-variable-count-and-value-length-bounds, step teardown#14, operation DeleteStage, divergence_key service=apigateway|DeleteStage|status=202->404|keys=status, affected_count 1:
  status: expected 202, got 404.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). The four clusters are in Evidence (service=apigateway, verdict mismatch, owned_by []).
2. Cause 1: create a REST API and a deployment, then POST /restapis/{restApiId}/stages with a variables map of exactly 100 entries. Expect 201 with all 100 variables echoed; actual 400 with no Stage body. Replay stage-variable-count-and-value-length-bounds (task#6).
3. Cause 2: GET /restapis/{restApiId}/stages/{stageName} for that stage. Expect 200 with the Stage; actual 404. Replay stage-variable-count-and-value-length-bounds (task#7).
4. Cause 3: POST the same stage with 101 variables. Expect 400 BadRequestException message exactly 'Too many stage variables defined.  Limit is 100.'; actual 'variables may carry at most 50 entries, got 101'. Replay stage-variable-count-and-value-length-bounds (task#8 and task#12).
5. Cause 4: DELETE /restapis/{restApiId}/stages/{stageName} for the stage of step 2. Expect 202 with an empty body; actual 404. Replay stage-variable-count-and-value-length-bounds (teardown#14).
