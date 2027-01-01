Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound bedrock-agent-runtime-managed-search-reranking-model-type-enum
Issue-Shape-Id: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Key: bedrock-agent-runtime|GetExecutionFlowSnapshot|4xx->4xx|$.message
Issue-Key: bedrock-agent-runtime|GetExecutionFlowSnapshot|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agent-runtime|GetExecutionFlowSnapshot|4xx->4xx|status
Issue-Key: bedrock-agent-runtime|RetrieveAndGenerate|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Trace-Services: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Commit: 5a99a80cb1f04e801b87cdfc59e3570334c61f05

# bedrock-agent-runtime: 3 causes — ValidationException responses diverge (ARN executionIdentifier answered 404, wrong message text)

> _Note: this issue was identified against the code base at commit `5a99a80cb1f04e801b87cdfc59e3570334c61f05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExecutionFlowSnapshot

## Description
Three net-new wire causes on bedrock-agent-runtime, all of them the same shared fault class: the request-fault channel. Requests that AWS refuses as a REQUEST fault (ValidationException, HTTP 400) are either answered as a different error class entirely, or answered 400 with text that is not AWS's wording. A caller that branches on the error type or parses the validation sentence is misled in all three. All three must be closed before this issue is submitted.

=== Cause 1 of 3: an executionIdentifier given in ARN form that this emulator could not have minted is answered 404 ResourceNotFoundException instead of 400 ValidationException ===
Operation: GetExecutionFlowSnapshot (GET /flows/{flowIdentifier}/aliases/{flowAliasIdentifier}/executions/{executionIdentifier}/flowsnapshot).
AWS: the modelled FlowExecutionIdentifier admits either the bare name or the execution ARN (Smithy: GetExecutionFlowSnapshot.executionIdentifier @httpLabel, @required, @length max 2048, @pattern ^[a-zA-Z0-9-]{1,36}$|^(arn:aws:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:flow/[0-9a-zA-Z]{10}/alias/[0-9a-zA-Z]{10}/execution/[a-zA-Z0-9-]{1,36})$). When the value is supplied in ARN form but is not a well-formed flow-execution ARN for the addressed flow/alias, AWS treats it as a malformed REQUEST, not as an absent resource: recorded response is HTTP 400, error shape ValidationException (Smithy: GetExecutionFlowSnapshot errors include ValidationException @httpError 400 and ResourceNotFoundException @httpError 404), with the message 'Invalid flow execution arn provided in the request'. That sentence is entirely FIXED text for this class — it interpolates nothing from the request or from state, so it is reproduced verbatim.
Emulator: answers HTTP 404 with x-amzn-errortype ResourceNotFoundException and message 'Resource not found, type: FlowExecution'. It routes every non-mintable ARN down the not-found path instead of the validation path.
Why: a client cannot distinguish 'you sent me a bad ARN, fix the request' from 'that execution does not exist'. A 404 is a legitimate, retry-after-create outcome, so SDK/caller logic that treats ResourceNotFoundException as a benign miss will silently swallow a malformed-identifier bug, and a client branching on ValidationException for input repair never sees it. The x-amzn-errortype header is wrong too, so typed-exception dispatch in every AWS SDK binds the wrong variant.
Fix: the GetExecutionFlowSnapshot handler's identifier resolution — an executionIdentifier that starts with 'arn:' and does not parse as this plane's flow-execution ARN (or does not address the flow/alias in the path) must raise the modelled ValidationException with the fixed sentence above, BEFORE the execution store is consulted; it must not fall through to the shared not-found frame. The same ARN-form/bare-name split is used by the sibling execution-scoped reads, so the validation belongs in the shared identifier helper rather than in this one handler.
Traces: bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound#task#2 (expected 400, got 404).

=== Cause 2 of 3: the 400 for an over-length flowAliasIdentifier carries the wrong message text ===
Operation: GetExecutionFlowSnapshot.
AWS: Smithy: GetExecutionFlowSnapshot.flowAliasIdentifier @httpLabel, @required, @length max 2048. A value longer than the bound is refused with HTTP 400 ValidationException whose message is AWS's standard constraint sentence: "<N> validation error detected: Value '<the submitted value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to 2048". Fixed text: '<N> validation error detected: Value ', "' at '", "' failed to satisfy constraint: Member must ", and the constraint clause itself. Variable parts: the error count, the value taken verbatim from the request, the member path of the offending member, and the bound taken from the model. The recorded response for this step is HTTP 400 and the message begins '1 validation error detected: Value \'QQQQ…\' at …' — the long run of Q characters is the value THIS recording happened to submit and is not part of the requirement; only the template is.
Emulator: answers HTTP 400 (the status matches) but $.message is a value_mismatch — the sentence it serves is not the sentence above for this over-length @httpLabel member.
Why: the status alone is not the contract. Clients, test suites and CLI users read the validation sentence to learn WHICH member and WHICH constraint failed; a divergent sentence means an automated remediation path keyed on the member path or the constraint clause cannot find them, and a human sees a bound that AWS would not report.
Fix: the shared ValidationException message builder used by this service's constraint enforcement (the layer that renders @length failures for httpLabel-bound members), so it emits AWS's '<N> validation error detected: Value …' template with the submitted value, the member path and the modelled bound.
Traces: bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound#task#3 ($.message value_mismatch at status 400).

=== Cause 3 of 3: the enum value set in a constraint message is rendered in sorted order instead of AWS's declared order ===
Operation: RetrieveAndGenerate (POST /retrieveAndGenerate).
AWS: Smithy: ManagedSearchConfiguration.rerankingModelType targets enum RerankingModelType; recorded behavior only for the ORDER in which the value set is listed (the model declares CUSTOM, MANAGED, NONE, but the recorded AWS response lists them differently). An unmodelled value is refused with HTTP 400 ValidationException and the message "1 validation error detected: Value '<submitted value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [CUSTOM, NONE, MANAGED]". Fixed text: the template and the bracketed value set in that exact order, CUSTOM then NONE then MANAGED. Variable parts: the error count, the submitted value and the member path (here retrieveAndGenerateConfiguration.knowledgeBaseConfiguration.retrievalConfiguration.managedSearchConfiguration.rerankingModelType), both read from the request.
Emulator: serves HTTP 400 with the same template but the value set alphabetised — '[CUSTOM, MANAGED, NONE]' instead of '[CUSTOM, NONE, MANAGED]'.
Why: the enum value set is the actionable half of the message — it is what tells a caller which values are accepted. A client, snapshot test or documentation generator that compares the message against AWS's sees a mismatch on every rejected enum, and any consumer that parses the bracketed list positionally reads a different set ordering than AWS publishes. Because the emulator sorts rather than preserving a declared order, every enum-constraint message in this service whose AWS order is not alphabetical diverges, not just this member.
Fix: the validation-error serializer's enum value-set rendering — emit the value set in the order the service declares it rather than sorting the variants, so the whole family of enum-constraint messages matches AWS.
Traces: bedrock-agent-runtime-managed-search-reranking-model-type-enum#task#2 and #task#3 (same cluster, 2 affected steps).

Neither open bedrock-agent-runtime issue covers any of these: 20261129T065013Z-bedrock-agent-runtime-rerank-relevancescore-values-diverge-from.md is about Rerank relevanceScore values, and 20261229T205943Z-bedrock-agent-runtime-retrieveandgenerate-2-net-new-causes.md is about RetrieveAndGenerate metadata-filter matching over ingested metadataAttributes — none of them carries the replay keys above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (64 fixtures, 306 steps, 295 passed, 11 mismatched, score 96.4%, emulator_up=true, bootstrap_signal=false). 3 divergence clusters, all service=bedrock-agent-runtime, none with a stub_path and none owned_by an open issue.

Cause 1 — fixture bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound, step task#2, operation GetExecutionFlowSnapshot, verdict mismatch:
  status: expected 400, got 404
  $.message: expected 'Invalid flow execution arn provided in the request', got 'Resource not found, type: FlowExecution'
  $headers.x-amzn-errortype: expected <shaped-not-asserted>, got 'ResourceNotFoundException'
  affected: [bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound#task#2]
  Source in the checkout for the behavior: services/service-com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice/src/ops/get_execution_flow_snapshot.rs lines 188-194 (execution_name_from_identifier -> None => not_found()), and services/.../src/state/flow_execution.rs lines 218-250 (execution_name_from_identifier returns None for an ARN of another vendor/account/flow/alias; execution_not_found() renders 'Resource not found, type: FlowExecution' via flow_resource_not_found("FlowExecution")).

Cause 2 — same fixture, step task#3, operation GetExecutionFlowSnapshot, verdict mismatch:
  expected_status 400, actual_status 400 (status agrees)
  $.message: value_mismatch — expected "1 validation error detected: Value '<submitted over-length flowAliasIdentifier>' at '<member path>' failed to satisfy constraint: Member must …" (the recording submits a >2048-character identifier; that literal value is this run's input, not a requirement), got a different sentence.
  affected: [bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound#task#3]

Cause 3 — fixture bedrock-agent-runtime-managed-search-reranking-model-type-enum, step task#2 (affected also task#3), operation RetrieveAndGenerate, verdict mismatch:
  expected_status 400, actual_status 400 (status agrees)
  $.message: value_mismatch —
    expected: "1 validation error detected: Value 'AUTOMATIC' at 'retrieveAndGenerateConfiguration.knowledgeBaseConfiguration.retrievalConfiguration.managedSearchConfiguration.rerankingModelType' failed to satisfy constraint: Member must satisfy enum value set: [CUSTOM, NONE, MANAGED]"
    actual:   "1 validation error detected: Value 'AUTOMATIC' at 'retrieveAndGenerateConfiguration.knowledgeBaseConfiguration.retrievalConfiguration.managedSearchConfiguration.rerankingModelType' failed to satisfy constraint: Member must satisfy enum value set: [CUSTOM, MANAGED, NONE]"
  The only difference is the ordering of the bracketed enum value set.

Model evidence (smithy_query on services/service-com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice/smithy-model/com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice.json):
  GetExecutionFlowSnapshot: GET /flows/{flowIdentifier}/aliases/{flowAliasIdentifier}/executions/{executionIdentifier}/flowsnapshot, 200; errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400; executionIdentifier @httpLabel @required @length max 2048 @pattern ^[a-zA-Z0-9-]{1,36}$|^(arn:aws:bedrock:…/execution/[a-zA-Z0-9-]{1,36})$; flowAliasIdentifier @httpLabel @required @length max 2048.
  RetrieveAndGenerate: POST /retrieveAndGenerate; errors include ValidationException 400.
  RerankingModelType: enum values [CUSTOM, MANAGED, NONE]; ValidationException: @error client, @httpError 400, member message; ResourceNotFoundException: @error client, @httpError 404.

## Steps to Reproduce
Prerequisite: boot the emulator built from this checkout and replay trace set simparity-wire-aws-v1.

Cause 1 — replay fixture bedrock-agent-runtime-execution-snapshot-alias-identifier-length-bound, step task#2:
  1. Issue GET /flows/{flowIdentifier}/aliases/{flowAliasIdentifier}/executions/{executionIdentifier}/flowsnapshot with executionIdentifier supplied in ARN form but not a well-formed flow-execution ARN for the addressed flow/alias (e.g. an ARN of another account/namespace, or one whose resource path does not spell flow/<id>/alias/<id>/execution/<name>).
  2. Observe HTTP 404, x-amzn-errortype: ResourceNotFoundException, message 'Resource not found, type: FlowExecution'.
  3. AWS answers HTTP 400 ValidationException with message 'Invalid flow execution arn provided in the request'.

Cause 2 — replay the same fixture, step task#3:
  1. Issue the same GET with a flowAliasIdentifier longer than the modelled @length max 2048.
  2. Observe HTTP 400 (correct) but a $.message that is not AWS's "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to 2048".

Cause 3 — replay fixture bedrock-agent-runtime-managed-search-reranking-model-type-enum, step task#2 (and task#3):
  1. POST /retrieveAndGenerate with retrieveAndGenerateConfiguration.knowledgeBaseConfiguration.retrievalConfiguration.managedSearchConfiguration.rerankingModelType set to an unmodelled value such as 'AUTOMATIC'.
  2. Observe HTTP 400 ValidationException whose message ends 'Member must satisfy enum value set: [CUSTOM, MANAGED, NONE]'.
  3. AWS ends the same sentence 'Member must satisfy enum value set: [CUSTOM, NONE, MANAGED]'.
