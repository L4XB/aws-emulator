Issue-Source: trace-sweep-divergence
Issue-Trace: imagebuilder-list-container-recipes-filters-and-bounds
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: imagebuilder-list-container-recipes-filters-and-bounds list-container-recipes-name-filter-and-filter-validation imagebuilder-send-workflow-step-action-member-bounds list-workflow-step-executions-page-size-bound-and-unissued-token
Issue-Shape-Id: com.amazonaws.imagebuilder#imagebuilder
Issue-Key: imagebuilder|ListContainerRecipes|4xx->4xx|$.message
Issue-Key: imagebuilder|SendWorkflowStepAction|4xx->4xx|$.message
Issue-Key: imagebuilder|SendWorkflowStepAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: imagebuilder|ListWorkflowStepExecutions|4xx->4xx|$.message
Issue-Key: imagebuilder|ListWorkflowStepExecutions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: imagebuilder|ListWorkflowStepExecutions|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.imagebuilder#imagebuilder
Issue-Trace-Services: com.amazonaws.imagebuilder#imagebuilder
Issue-Commit: 138ddd8cba22faca337dae9e1d28bf7095887a3f

# imagebuilder: 5 net-new divergences — list maxResults bound capped at 25 instead of 100, and clientToken/nextToken refusals use the wrong error shape, wording and ordering

> _Note: this issue was identified against the code base at commit `138ddd8cba22faca337dae9e1d28bf7095887a3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListContainerRecipes

## Description
Five net-new wire divergences in the imagebuilder emulator's request-parameter validation for paginated list operations and for SendWorkflowStepAction. They share one fault family: the emulator enforces its own page-size ceiling instead of the modelled one, and it refuses out-of-range/ill-formed members with an error shape, wording and evaluation order that are not Image Builder's. All five must be closed before this issue is submitted.

Cause 1 of 5: ListContainerRecipes rejects a legal maxResults because the ceiling is 25, not 100.
AWS: Smithy (services/service-com-amazonaws-imagebuilder-imagebuilder) ListContainerRecipes.maxResults targets RestrictedInteger with @range min 1, max 100, so any maxResults in 1..100 is accepted and only a value above 100 is refused. The recording shows the refusal above the ceiling as HTTP 400 with message "The value supplied for parameter 'maxResults' is not valid. maxResults must be smaller than or equal to 100" — fixed text is "The value supplied for parameter '<member>' is not valid. <member> must be smaller than or equal to <max>"; the variable parts are the member name taken from the request (maxResults) and the modelled maximum (100). The error is the InvalidParameterValue family (imagebuilder models InvalidParameterValueException at httpError 400).
Emulator: answers 400 but with "...maxResults must be smaller than or equal to 25" — it carries a hard-coded ceiling of 25, so it both states the wrong limit and rejects every request with 26..100.
Why: a client paginating with the SDK default or any page size between 26 and 100 — perfectly legal against AWS — gets a hard 400 instead of a page of container recipes, and a client that reads the limit out of the message retries with a page size 4x smaller than the service allows.
Fix: the pagination/page-size validation for ListContainerRecipes' handler — the maxResults bound must come from the modelled @range max (100), and the message must interpolate that same bound.
Traces: imagebuilder-list-container-recipes-filters-and-bounds#task#7 (also list-container-recipes-name-filter-and-filter-validation#task#3).

Cause 2 of 5: SendWorkflowStepAction refuses an over-long clientToken with the generic framework ValidationException instead of Image Builder's InvalidParameterValueException wording.
AWS: Smithy SendWorkflowStepAction.clientToken targets ClientToken, @required, @idempotencyToken, @length min 1 max 64; the operation models InvalidParameterValueException (httpError 400). The recording shows HTTP 400 with message "The value supplied for parameter 'clientToken' is not valid. clientToken must be shorter than or equal to 64 characters" — fixed text is "The value supplied for parameter '<member>' is not valid. <member> must be shorter than or equal to <max> characters", with the member name from the request and the modelled length maximum (64) as the only variable parts; the recorded x-amzn-errortype is not the Smithy constraint-framework ValidationException.
Emulator: answers 400 but serialises the generic constraint-engine message "1 validation error detected: Value '<value>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64" with header x-amzn-errortype: ValidationException. Both the error code and the message template are wrong, and the message echoes the submitted token value, which AWS's wording does not.
Why: a client that branches on the error code sees ValidationException, an error SendWorkflowStepAction does not model, so its InvalidParameterValueException handling never runs and the failure surfaces as an unmodelled/unknown error; message-matching clients get entirely different text, and the echoed token leaks into logs.
Fix: SendWorkflowStepAction's input validation — member-bound failures for this service must raise the service's InvalidParameterValueException with the Image Builder parameter-message template rather than falling through to the generic Smithy constraint validator.
Traces: imagebuilder-send-workflow-step-action-member-bounds#task#1 (also #task#4).

Cause 3 of 5: ListWorkflowStepExecutions turns a legal maxResults into a 400, masking the 404 the request should get.
AWS: Smithy ListWorkflowStepExecutions.maxResults also targets RestrictedInteger @range min 1 max 100, and workflowExecutionId is @required with pattern ^wf-[0-9a-fA-F]{8}-...$. With a maxResults inside 1..100 and a workflow execution that does not exist, the recording shows HTTP 404 with message "The following required resource 'WorkflowExecution' cannot be found: '<workflowExecutionId>'." — fixed text "The following required resource '<ResourceType>' cannot be found: '<id>'." with the resource type and the id taken from the request (ResourceNotFoundException, httpError 404).
Emulator: answers 400 "The value supplied for parameter 'maxResults' is not valid. maxResults must be smaller than or equal to 25" with x-amzn-errortype InvalidParameterValueException — the same 25 ceiling as Cause 1, applied before the resource lookup, so the request never reaches the not-found path at all.
Why: a client polling workflow step executions with a normal page size gets a parameter error for a parameter that is valid, and never learns that the workflow execution id it holds is unknown — the retry/abort decision keyed off 404 vs 400 is inverted.
Fix: same page-size bound as Cause 1, in ListWorkflowStepExecutions' handler; once the bound is 100 the existing resource lookup produces the modelled 404.
Traces: list-workflow-step-executions-page-size-bound-and-unissued-token#task#1.

Cause 4 of 5: ListWorkflowStepExecutions states the wrong maxResults limit in its genuine out-of-range refusal.
AWS: for a maxResults above the modelled @range max of 100, HTTP 400 with "The value supplied for parameter 'maxResults' is not valid. maxResults must be smaller than or equal to 100" — the limit in the message is the modelled maximum, not an emulator-local constant.
Emulator: answers 400 with the same template but "...smaller than or equal to 25".
Why: the request is correctly refused, but the message tells the client the service's page-size ceiling is 25; a client that clamps to the advertised limit permanently paginates at a quarter of the real page size.
Fix: interpolate the modelled bound into the message in ListWorkflowStepExecutions' validation (one change with Cause 3).
Traces: list-workflow-step-executions-page-size-bound-and-unissued-token#task#2.

Cause 5 of 5: ListWorkflowStepExecutions does not validate the pagination token's format, and checks resource existence first.
AWS: Smithy ListWorkflowStepExecutions.nextToken targets PaginationToken (@length 1..65535) and the operation models InvalidPaginationTokenException (httpError 400). The recording shows that a nextToken the service never issued is refused BEFORE the workflow execution is resolved: HTTP 400 with message "The value supplied for parameter 'nextToken' is not valid. The provided token does not meet the required format." — the whole sentence is fixed text apart from the member name 'nextToken' taken from the request. Token-format validation therefore precedes the resource lookup (the same request without a token yields the 404 of Cause 3).
Emulator: ignores the token's format entirely and performs the resource lookup first, answering HTTP 404 "The following required resource 'WorkflowExecution' cannot be found: 'wf-...'" with x-amzn-errortype ResourceNotFoundException.
Why: a client that replays a stale, truncated or foreign continuation token is told the workflow execution disappeared instead of that its token is unusable, so it abandons a live execution rather than restarting pagination from the first page.
Fix: ListWorkflowStepExecutions' handler — validate/decode nextToken against the emulator's issued-token format and raise the modelled 400 pagination-token error before resolving workflowExecutionId.
Traces: list-workflow-step-executions-page-size-bound-and-unissued-token#task#4.

Related open issues, none of which own these replay keys: "Implement imagebuilder ListContainerRecipes: unimplemented scaffold stub" (20261216T203321Z-imagebuilder-listcontainerrecipes-stub.md) — the operation now answers on the wire, so the divergences above are fidelity gaps beyond that stub; and "imagebuilder: CreateInfrastructureConfiguration's unknown-instance-profile refusal still words the message with the 'The value supplied for parameter ...' template" (20261216T221435Z-...), which concerns a different operation and the opposite direction of the same message family.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 530 steps, 470 passed, score 88.7%). Five net-new imagebuilder clusters:

1) fixture imagebuilder-list-container-recipes-filters-and-bounds step task#7, ListContainerRecipes, status 400 -> 400, $.message value_mismatch: expected "The value supplied for parameter 'maxResults' is not valid. maxResults must be smaller than or equal to 100", got "...must be smaller than or equal to 25". Cluster also covers list-container-recipes-name-filter-and-filter-validation#task#3.

2) fixture imagebuilder-send-workflow-step-action-member-bounds step task#1, SendWorkflowStepAction, status 400 -> 400, $.message value_mismatch: expected "The value supplied for parameter 'clientToken' is not valid. clientToken must be shorter than or equal to 64 characters", got "1 validation error detected: Value 'tttt...t' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 64"; $headers.x-amzn-errortype shape_mismatch: expected <shaped-not-asserted>, got ValidationException. Cluster also covers #task#4.

3) fixture list-workflow-step-executions-page-size-bound-and-unissued-token step task#1, ListWorkflowStepExecutions, status expected 404 got 400; expected $.message "The following required resource 'WorkflowExecution' cannot be found: 'wf-7c3e9b10-4d2a-4f6e-8a1b-92a4830cf98f'.", got "The value supplied for parameter 'maxResults' is not valid. maxResults must be smaller than or equal to 25"; x-amzn-errortype got InvalidParameterValueException. Cluster also covers #task#3.

4) fixture list-workflow-step-executions-page-size-bound-and-unissued-token step task#2, ListWorkflowStepExecutions, status 400 -> 400, $.message expected "...maxResults must be smaller than or equal to 100", got "...smaller than or equal to 25".

5) fixture list-workflow-step-executions-page-size-bound-and-unissued-token step task#4, ListWorkflowStepExecutions, status expected 400 got 404; expected $.message "The value supplied for parameter 'nextToken' is not valid. The provided token does not meet the required format.", got "The following required resource 'WorkflowExecution' cannot be found: 'wf-...'."; x-amzn-errortype got ResourceNotFoundException.

Model evidence (smithy_query, services/service-com-amazonaws-imagebuilder-imagebuilder/smithy-model/com-amazonaws-imagebuilder-imagebuilder.json): ListContainerRecipes.maxResults and ListWorkflowStepExecutions.maxResults -> RestrictedInteger @range {min:1,max:100}; nextToken -> PaginationToken @length {1,65535}; both ops model InvalidPaginationTokenException (400); SendWorkflowStepAction.clientToken -> ClientToken @length {1,64} @required @idempotencyToken, op models InvalidParameterValueException (400) and ResourceNotFoundException (404). No modelled maximum of 25 exists anywhere in these inputs.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or drive the steps directly:
   a. POST /ListContainerRecipes with maxResults above the modelled bound -> observe the 400 message quoting 25 instead of 100 (fixture imagebuilder-list-container-recipes-filters-and-bounds, step task#7).
   b. PUT /SendWorkflowStepAction with a 65-character clientToken plus valid stepExecutionId/imageBuildVersionArn/action -> observe x-amzn-errortype: ValidationException and the generic "1 validation error detected..." body instead of the InvalidParameterValueException parameter message (fixture imagebuilder-send-workflow-step-action-member-bounds, step task#1).
   c. POST /ListWorkflowStepExecutions with an unknown workflowExecutionId and a maxResults between 26 and 100 -> observe 400 maxResults instead of the modelled 404 ResourceNotFound (fixture list-workflow-step-executions-page-size-bound-and-unissued-token, step task#1).
   d. POST /ListWorkflowStepExecutions with maxResults above 100 -> observe the limit quoted as 25 (same fixture, step task#2).
   e. POST /ListWorkflowStepExecutions with a nextToken the emulator never issued -> observe 404 ResourceNotFound instead of the 400 invalid-pagination-token refusal (same fixture, step task#4).
3. Compare each response's status, x-amzn-errortype and $.message against the recorded expectations above.
