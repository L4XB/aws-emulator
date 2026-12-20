Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent-runtime__bedrock-agentcore.session-binding-to-deleted-memory-rejected bedrock-agent-runtime__bedrock-agentcore.agentic-retrieve-memory-records-without-retrieve-permission-rejected
Issue-Key: bedrock-agent-runtime__bedrock-agentcore.session-binding-to-deleted-memory-rejected|run#32|AssertionError|assert (code, message) == (
Issue-Key: bedrock-agent-runtime__bedrock-agentcore.agentic-retrieve-memory-records-without-retrieve-permission-rejected|_long_term#28|Timeout|time.sleep(min(2 ** attempt, 15))
Issue-Finder-Service: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Commit: b1d148647e2d46ea7c4a6d96b1008c9ffd301a67

# AgenticRetrieveStream AgentCore-memory integration diverges: a deleted memory is refused as 404 ResourceNotFoundException instead of 400 ValidationException, and RetrieveMemoryRecords permission is never enforced (2 causes)

> _Note: this issue was identified against the code base at commit `b1d148647e2d46ea7c4a6d96b1008c9ffd301a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AgenticRetrieveStream

## Description
Two net-new root causes in how bedrock-agent-runtime's AgenticRetrieveStream resolves and authorizes the AgentCore memory named by `memoryConfiguration`. Both are grounded in failing checks of the behavioral suite listed under `### bedrock-agent-runtime__bedrock-agentcore`.

Cause 1 of 2: the refusal for a memoryConfiguration naming a deleted memory has the wrong error class, the wrong HTTP status and reworded message text.
  AWS:      AgenticRetrieveStream models both ValidationException (httpError 400) and ResourceNotFoundException (httpError 404) (Smithy: AgenticRetrieveStream errors = AccessDeniedException 403, BadGatewayException 502, ConflictException 409, DependencyFailedException 424, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 400, ThrottlingException 429, ValidationException 400), and the model does not state which one covers an unresolvable memoryConfiguration.memoryId — recorded behavior only. The recording shows that when `memoryConfiguration.memoryId` names a memory that has been deleted (GetMemory on it already answers ResourceNotFoundException), the request is refused BEFORE any event is emitted with `ValidationException` (HTTP 400) and the message `Memory resource <memoryId> not found in account <accountId>`. Fixed text of that message: `Memory resource ` / ` not found in account `; variable parts: `<memoryId>` is taken verbatim from the request's memoryConfiguration.memoryId and `<accountId>` is the caller's account id — never the literal id or account of any one run. The recording also shows the stream carries zero events before the refusal, and that an otherwise identical request with no memoryConfiguration still succeeds and ends on a `result` event.
  Emulator: refuses the same request with `ResourceNotFoundException` and the message `Memory not found: <memoryId>` (replay: `ResourceNotFoundException': 'Memory not found: sim2real_xsvc_gone_5cef6b96b319-85jshbtl5n'`), i.e. the wrong modeled error shape, a 404 instead of a 400, and an emulator-authored sentence instead of AWS's wording.
  Why:      a client that classifies this refusal by error code sees a not-found instead of an input-validation fault — botocore/SDK error-shape dispatch and retry/catch blocks written against ValidationException do not match, and any code branching on the 400 vs 404 status (for example treating 404 as "retry after propagation" and 400 as "fix the request") takes the wrong branch. The reworded message also breaks assertions and operator diagnostics that quote AWS's text.
  Fix:      the AgenticRetrieveStream handler's memoryConfiguration resolution/validation step in the bedrock-agent-runtime service crate — the memory-lookup failure path must raise the ValidationException with AWS's message template instead of the generic not-found of the AgentCore memory store.
  Traces:   bedrock-agent-runtime__bedrock-agentcore.session-binding-to-deleted-memory-rejected

Cause 2 of 2: agentic retrieval over an AgentCore memory never reaches a verdict for the bedrock-agentcore:RetrieveMemoryRecords permission, and the check is killed at its 60 s budget with nothing settling.
  AWS:      recorded behavior only (the Smithy model describes no trace-event attributes and no per-retriever authorization). The recording shows a three-part behavior for AgenticRetrieveStream with a memoryConfiguration: (a) a request whose memoryConfiguration carries only `sessionBinding` needs no RetrieveMemoryRecords — it traces a terminal `SessionHistoryLoad` step with status `SUCCEEDED`, whose memory retrieval item reports the bound session id with the session's event and message counts, no step reports FAILED and no long-term memory record is read; (b) with `retrievalConfigs` present and the caller lacking the action, the trace naming the memory retriever (`retrievalType` = `BedrockAgentCoreMemory`) carries exactly one failure whose message is `AccessDeniedException (bedrock-agentcore:RetrieveMemoryRecords)` — fixed text `AccessDeniedException (` + `)` around the denied IAM action name — and returns no memory records; (c) once the same action is granted on the memory's ARN, the identical request reports no failures and returns the stored record (record count 1). The stored record itself must become searchable through RetrieveMemoryRecords for the namespace it was written to.
  Emulator: the whole flow never settles — the check is terminated at its 60 s budget (`Check timed out after 60.0s`) with no assertion reached, so the emulator produced neither the denial nor the granted hit within budget. Hypothesis: a loop in the flow never reaches its terminal condition because the memory retriever is not authorized at all (failures stay empty, so the "wait for the denial" retry loop burns its full backoff) and/or a record written with BatchCreateMemoryRecords never becomes searchable via RetrieveMemoryRecords for its namespace, so the "record searchable" poll never completes.
  Why:      a client cannot tell permitted from denied long-term memory retrieval: an under-privileged caller silently gets the same result as a privileged one, so IAM-scoping of agentic retrieval cannot be exercised or relied on, and any caller that waits for the AgentCore memory retriever to report a verdict hangs instead of receiving one.
  Fix:      the AgenticRetrieveStream handler's memory-retriever path in the bedrock-agent-runtime service crate — the per-retriever authorization check for bedrock-agentcore:RetrieveMemoryRecords and the trace-event emission that reports its failure, plus the AgentCore memory record store the retriever reads (BatchCreateMemoryRecords → RetrieveMemoryRecords visibility for a namespace).
  Traces:   bedrock-agent-runtime__bedrock-agentcore.agentic-retrieve-memory-records-without-retrieve-permission-rejected

No open issue covers either cause: the AgentCore issues already filed concern the control plane, gateways, browser/code-interpreter sessions and memory-data-plane limits, not AgenticRetrieveStream's memoryConfiguration handling (searching the open issues for "agentic" returns nothing).

## Evidence
Cause 1 — check bedrock-agent-runtime__bedrock-agentcore.session-binding-to-deleted-memory-rejected [mismatch]:
  Expected (AWS, recorded): code=ValidationException, HTTP 400, Message="Memory resource <memoryId> not found in account <accountId>", and zero stream events before the refusal.
  Actual (emulator): AssertionError: the request naming the deleted memory was refused with 'ResourceNotFoundException': 'Memory not found: sim2real_xsvc_gone_5cef6b96b319-85jshbtl5n' (HTTP 404 per the modeled httpError of that shape).
  The control leg of the same check passes: while the memory is ACTIVE the bound stream restores the seeded turn and traces SessionHistoryLoad SUCCEEDED, so only the deleted-memory refusal diverges.

Cause 2 — check bedrock-agent-runtime__bedrock-agentcore.agentic-retrieve-memory-records-without-retrieve-permission-rejected [mismatch]:
  Expected (AWS, recorded): without bedrock-agentcore:RetrieveMemoryRecords the BedrockAgentCoreMemory retriever trace carries failures == [{"message": "AccessDeniedException (bedrock-agentcore:RetrieveMemoryRecords)"}] and no memory record hits; with the action granted on the memory ARN the same request reports failures == [] and a memory record count of 1; a sessionBinding-only request traces SessionHistoryLoad SUCCEEDED with the bound session's event/message counts and reads no long-term records.
  Actual (emulator): Check timed out after 60.0s — no assertion was ever reached, so no denial, no granted hit and no settled retrieval was produced in budget.

## Steps to Reproduce
Cause 1:
1. Create an IAM service role trusted by bedrock.amazonaws.com and a MANAGED knowledge base with it; wait for ACTIVE.
2. bedrock-agentcore-control CreateMemory (eventExpiryDuration=7); wait for ACTIVE. bedrock-agentcore CreateEvent for an actorId/sessionId with one conversational USER+ASSISTANT turn.
3. Call bedrock-agent-runtime AgenticRetrieveStream with the knowledge-base retriever and memoryConfiguration {memoryId, sessionBinding{actorId, sessionId}, persistenceMode NONE}; observe the SessionHistoryLoad restore succeed (control leg).
4. DeleteMemory and poll GetMemory until it answers ResourceNotFoundException.
5. Re-issue the identical AgenticRetrieveStream request. Expected: 400 ValidationException "Memory resource <memoryId> not found in account <accountId>" with no events streamed. Observed: ResourceNotFoundException "Memory not found: <memoryId>".

Cause 2:
1. CreateMemory (ACTIVE) and a MANAGED knowledge base with no data source (ACTIVE).
2. bedrock-agentcore BatchCreateMemoryRecords one record into namespace /prefs/<actor>, then poll RetrieveMemoryRecords on that namespace until the record's text is searchable; CreateEvent one turn for <actor>/<session>.
3. Create a caller role granting bedrock:AgenticRetrieveStream / bedrock:Retrieve / bedrock:InvokeModelWithResponseStream plus bedrock-agentcore:GetMemory, ListEvents, CreateEvent on the memory ARN — but NOT RetrieveMemoryRecords — and assume it.
4. As that role, call AgenticRetrieveStream with memoryConfiguration {memoryId, sessionBinding...} (restore only): expect SessionHistoryLoad SUCCEEDED and no failures.
5. Call it again with memoryConfiguration {memoryId, retrievalConfigs:[{namespace}]}: expect the BedrockAgentCoreMemory trace to report failures [{"message": "AccessDeniedException (bedrock-agentcore:RetrieveMemoryRecords)"}] and no record hits.
6. Add bedrock-agentcore:RetrieveMemoryRecords to the role policy and repeat step 5: expect no failures and a record count of 1. Observed: the flow never settles and the check is killed at 60 s.
