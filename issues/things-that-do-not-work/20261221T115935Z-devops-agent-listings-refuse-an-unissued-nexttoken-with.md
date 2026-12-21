Issue-Source: trace-sweep-divergence
Issue-Trace: devops-agent-list-chats-max-results-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devops-agent-list-chats-max-results-bounds devops-agent-list-chats-page-size-and-deleted-space-refusals devops-agent-list-goals-filter-validation devops-agent-list-journal-records-input-validation
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent|ListChats|4xx->4xx|$.message
Issue-Key: devops-agent|ListGoals|4xx->4xx|$.message
Issue-Key: devops-agent|ListJournalRecords|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: 6d2493248d0496e1a186e5649c93905d18634328

# devops-agent listings refuse an unissued nextToken with the wrong ValidationException message

> _Note: this issue was identified against the code base at commit `6d2493248d0496e1a186e5649c93905d18634328`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChats

## Description
Three net-new WIRE causes, one per paginated listing, all sharing one root cause: the message this service words its "the nextToken you sent is not one I issued" refusal with is wrong, so the recorded ValidationException diverges in `message` on every non-asset listing the corpus exercises. Status (HTTP 400) and error code (ValidationException) are correct everywhere; only the fixed text of the message diverges.

RELATION TO AN OPEN ISSUE: 20261220T163716Z-devops-agent-every-non-asset-listing-refuses-an.md describes the same shared constant from the BEHAVIORAL corpus, but it carries no wire replay key, so none of the fixture steps below are bound to it (the replay reports `owned_by: []` for all three clusters) and it does not cover ListChats at all. This issue files the wire bindings and adds ListChats; a fixer closing both should change the one shared constant once. 20261219T001852Z-devops-agent-getassetfile-reports-metadata-mimetype-from-the.md (GetAssetFile mimeType) and 20261221T014316Z-cloudformation-devops-agent-a-stack-that-rolls-back.md (CloudFormation rollback events) are unrelated.

Cause 1 of 3 — ListChats (fixture devops-agent-list-chats-max-results-bounds, step task#6; same cluster also covers devops-agent-list-chats-page-size-and-deleted-space-refusals#task#5).
AWS: Smithy: ListChats is GET /agents/agent-space/{agentSpaceId}/chat/list with input member `nextToken` bound @httpQuery("nextToken") -> String, and the modeled refusal is ValidationException @error(client), httpError 400 (defaulted). The model does not state the refusal text, so the required wording is recorded behavior only: the recorded response is HTTP 400, code `ValidationException`, message `Invalid pagination token format`. That message is wholly FIXED text — it has no variable part, echoes neither the offending token value nor the member name, and carries no fieldList.
Emulator: HTTP 400 and code ValidationException (both correct), but `$.message` is `Invalid \`nextToken\` provided.` — different fixed text. Replay detail: `$.message: value_mismatch (expected 'Invalid pagination token format', got 'Invalid \`nextToken\` provided.')`.
Why: a client that branches on the refusal text — a pagination wrapper distinguishing "this cursor is unreadable, restart the listing" from other input errors, an alerting rule, or an assertion on Error.Message — does not recognise the emulator's refusal and silently takes the wrong branch. Code and status match, so the divergence is invisible until a consumer reads the message.
Fix: the shared refusal-message constant in this service's state module, which every listing handler raises verbatim; the handlers already raise the correct error shape (ValidationException, HTTP 400, no fieldList), so only the fixed text is wrong. Leave the asset-plane constants alone — the asset plane words this refusal its own way and no step here exercises it.
Traces: devops-agent-list-chats-max-results-bounds#task#6, devops-agent-list-chats-page-size-and-deleted-space-refusals#task#5. Citation: services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:2705 defines INVALID_PAGINATION_TOKEN_MESSAGE = "Invalid `nextToken` provided."; state.rs:2695 is the separate asset-plane constant that must NOT be changed.

Cause 2 of 3 — ListGoals (fixture devops-agent-list-goals-filter-validation, step task#7).
AWS: Smithy: ListGoals is POST /backlog/agent-space/{agentSpaceId}/goals/list, @paginated(inputToken: nextToken, outputToken: nextToken, pageSize: limit, items: goals), input member `nextToken` -> NextToken @length(min 1, max 2048); error ValidationException @error(client) 400 (defaulted). Refusal text is recorded behavior only: HTTP 400, code `ValidationException`, message `Invalid pagination token format` (wholly fixed text, no variable parts).
Emulator: HTTP 400 / ValidationException with message `Invalid \`nextToken\` provided.`. Replay detail: `$.message: value_mismatch (expected 'Invalid pagination token format', got 'Invalid \`nextToken\` provided.')`.
Why: same as cause 1 — a token within NextToken's 1..2048 length that this service never issued is refused with the right class but the wrong words, so cursor-recovery logic keyed on the message does not fire.
Fix: same shared constant in the state module; ListGoals' handler itself is correct.
Traces: devops-agent-list-goals-filter-validation#task#7.

Cause 3 of 3 — ListJournalRecords (fixture devops-agent-list-journal-records-input-validation, step task#8).
AWS: Smithy: ListJournalRecords is POST /journal/agent-space/{agentSpaceId}/journalRecords, @paginated(inputToken: nextToken, outputToken: nextToken, pageSize: limit, items: records), input member `nextToken` -> NextToken @length(min 1, max 2048); error ValidationException @error(client) 400 (defaulted). Refusal text is recorded behavior only: HTTP 400, code `ValidationException`, message `Invalid pagination token format` (wholly fixed text).
Emulator: HTTP 400 / ValidationException with message `Invalid \`nextToken\` provided.`. Replay detail: `$.message: value_mismatch (expected 'Invalid pagination token format', got 'Invalid \`nextToken\` provided.')`.
Why: same as above.
Fix: same shared constant in the state module.
Traces: devops-agent-list-journal-records-input-validation#task#8.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 209 steps, 198 passed, 11 mismatched, 4 divergence clusters. Three clusters (4 steps) are this fault; none carries a stub_path or an owned_by.

Expected (recorded AWS response), identical in all three causes: HTTP 400, error code `ValidationException`, `$.message` exactly `Invalid pagination token format`. Fixed text: the whole string. Variable parts: none — the message names no member, echoes no token value, and carries no fieldList.

Actual (emulator), identical in all three causes: HTTP 400, error code `ValidationException`, `$.message` = `Invalid \`nextToken\` provided.`

Per-cluster replay records:
- service=devops-agent | ListChats | status=400->400 | keys=$.message | fixture devops-agent-list-chats-max-results-bounds step task#6 (affected also: devops-agent-list-chats-page-size-and-deleted-space-refusals#task#5) | detail: $.message: value_mismatch (expected 'Invalid pagination token format', got 'Invalid `nextToken` provided.')
- service=devops-agent | ListGoals | status=400->400 | keys=$.message | fixture devops-agent-list-goals-filter-validation step task#7 | detail: $.message: value_mismatch (expected 'Invalid pagination token format', got 'Invalid `nextToken` provided.')
- service=devops-agent | ListJournalRecords | status=400->400 | keys=$.message | fixture devops-agent-list-journal-records-input-validation step task#8 | detail: $.message: value_mismatch (expected 'Invalid pagination token format', got 'Invalid `nextToken` provided.')

Source of the emulator's text: services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:2705 (INVALID_PAGINATION_TOKEN_MESSAGE), raised verbatim by every non-asset listing handler (e.g. services/service-com-amazonaws-devopsagent-devopsagent/src/ops/list_triggers.rs:175-183).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or reproduce by hand:
2. CreateAgentSpace(name=<any unique name>); take agentSpaceId from the response.
3. Call each listing with a nextToken this service never issued, within NextToken's 1..2048 length (e.g. a bare base64-ish string):
   - ListChats(agentSpaceId=<id>, maxResults=<1..20>, nextToken=<token>)  [GET /agents/agent-space/{agentSpaceId}/chat/list?nextToken=...]
   - ListGoals(agentSpaceId=<id>, limit=1, nextToken=<token>)
   - ListJournalRecords(agentSpaceId=<id>, executionId=<any>, nextToken=<token>)
4. Each answers HTTP 400 with code ValidationException (correct) but `message` = "Invalid `nextToken` provided." where AWS answers exactly "Invalid pagination token format".
5. Confirm the rest of the shape is right: no fieldList, and the preceding tokenless listing returns a page unchanged by the refusal.
6. Re-replay fixtures devops-agent-list-chats-max-results-bounds#task#6, devops-agent-list-chats-page-size-and-deleted-space-refusals#task#5, devops-agent-list-goals-filter-validation#task#7 and devops-agent-list-journal-records-input-validation#task#8 to confirm the fix.
