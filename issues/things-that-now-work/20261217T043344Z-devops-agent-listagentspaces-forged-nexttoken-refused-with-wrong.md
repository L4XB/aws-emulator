Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one|run#12|AssertionError|assert got == ("ValidationException", "Invalid `nextToken` provided."), f"a nextToken ListAgentSpaces never issued answered {got!r}"
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: 65a6cf15c003d7fc9756a04d98ff89d41c0d9a90

# devops-agent ListAgentSpaces: forged nextToken refused with wrong ValidationException message ("Invalid pagination token format" instead of "Invalid `nextToken` provided.")

> _Note: this issue was identified against the code base at commit `65a6cf15c003d7fc9756a04d98ff89d41c0d9a90`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAgentSpaces

## Description
Cause 1 of 1: the ValidationException message ListAgentSpaces answers with for a `nextToken` the service never issued does not match the message AWS words that refusal in. Failing check: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one.

AWS: Smithy (services/service-com-amazonaws-devopsagent-devopsagent/smithy-model/com-amazonaws-devopsagent-devopsagent.json) — ListAgentSpaces input member `nextToken` (target NextToken, @length 1..2048, httpQuery nextToken), paginated {inputToken: nextToken, outputToken: nextToken, pageSize: maxResults, items: agentSpaces}; modeled error ValidationException, errorKind client, httpError 400 ("The input fails to satisfy the constraints specified by the service."). The model does not state the refusal text, so the message is recorded behavior only: a well-formed token (length within 1..2048) that this service never issued is refused with HTTP 400, error code `ValidationException` and the message `Invalid `nextToken` provided.` — that text is WHOLLY FIXED, with no variable part: AWS echoes neither the offending token nor the member name, and reports no fieldList entry. The status (400) and code (ValidationException) the emulator returns are already correct; only the message diverges.

Emulator: the same call answers HTTP 400 / `ValidationException` with the message `Invalid pagination token format`. The replay asserted (code, message) == ("ValidationException", "Invalid `nextToken` provided.") and got ('ValidationException', 'Invalid pagination token format'). The wording comes from one shared constant that this service applies to every non-asset listing, so the divergence is this service's general wording of the class, not a one-off in this handler: the handler decodes `nextToken` and, on failure, raises ValidationException carrying `crate::state::INVALID_PAGINATION_TOKEN_MESSAGE`, whose value is "Invalid pagination token format". Note the asset-plane listings deliberately carry their own recorded wording ("The provided NextToken is invalid or corrupted.") and are NOT what this issue is about.

Why: a client that classifies a stale or forged cursor by the refusal message — retry logic that restarts a walk from the beginning when AWS says the token is invalid, log/alarm matchers, and test assertions written against recorded AWS responses — does not recognise the emulator's text and treats a known-bad-cursor refusal as an unknown validation failure. The pagination contract otherwise holds (the issued token still resumes correctly after the refusal), so the only observable divergence is the message text, and it is exactly the part such a client reads.

Fix: the refusal message for an un-issued pagination token in this service's non-asset listings — the ValidationException constructed in the ListAgentSpaces handler's `nextToken` decode path and the shared message constant it uses in this service's state module. The constant's doc comment should be corrected along with its value, since it currently claims the recorded refusals carry "exactly these words". Nothing about the status, error code, fieldList (absent) or paging behaviour needs to change.

Traces: devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one (mismatch).

## Evidence
Failing check devops-agent.list-agent-spaces-refuses-forged-token-but-resumes-issued-one:

  assert got == ("ValidationException", "Invalid `nextToken` provided.")
  AssertionError: a nextToken ListAgentSpaces never issued answered ('ValidationException', 'Invalid pagination token format')

Request (after two agent spaces were created and walked at maxResults=1):
  ListAgentSpaces(maxResults=1, nextToken=<a well-formed base64 token the service never issued>)

Expected (AWS, recorded): HTTP 400, Error.Code "ValidationException", Error.Message "Invalid `nextToken` provided." — fixed text in full, no variable part, no echoed token, no member name, no fieldList.
Actual (emulator): HTTP 400, Error.Code "ValidationException", Error.Message "Invalid pagination token format".

Source of the emulator's wording:
  services/service-com-amazonaws-devopsagent-devopsagent/src/ops/list_agent_spaces.rs:172-180 — on `decode_next_token` returning None, raises ValidationException { message: crate::state::INVALID_PAGINATION_TOKEN_MESSAGE, field_list: None }
  services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:2651 — pub const INVALID_PAGINATION_TOKEN_MESSAGE: &str = "Invalid pagination token format";

Model reference: smithy_query(query="operation", operation="ListAgentSpaces") → nextToken @length(1..2048), ValidationException httpError 400 (client).

## Steps to Reproduce
1. Boot the emulator and point a devops-agent client at it.
2. CreateAgentSpace twice (any names), so the listing has more than one page at maxResults=1.
3. Walk ListAgentSpaces(maxResults=1), following each returned nextToken, to confirm paging works and to obtain a genuine issued token.
4. Call ListAgentSpaces(maxResults=1, nextToken="Zm9yZ2VkLXBhZ2UtbWFya2VyLTAwMDE=") — a well-formed token within the modeled 1..2048 length that the service never issued.
5. Observe the refusal: the emulator returns HTTP 400 / ValidationException with message "Invalid pagination token format"; AWS returns HTTP 400 / ValidationException with message "Invalid `nextToken` provided."
6. Re-send the genuine token from step 3 and confirm it still returns the same single space (this part already matches AWS and must keep working after the fix).
