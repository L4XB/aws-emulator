Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: devops-agent.list-backlog-tasks-rejects-malformed-next-token devops-agent.list-backlog-tasks-rejects-unissued-next-token devops-agent.list-goals-rejects-unissued-next-token devops-agent.list-journal-records-rejects-next-token-it-never-issued devops-agent.list-triggers-rejects-malformed-next-token
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent.list-backlog-tasks-rejects-malformed-next-token|run#8|AssertionError|assert got == ("ValidationException", "Invalid pagination token format"), f"malformed nextToken answered {got!r}"
Issue-Key: devops-agent.list-backlog-tasks-rejects-unissued-next-token|run#4|AssertionError|assert got == ("ValidationException", "Invalid pagination token format"), (
Issue-Key: devops-agent.list-goals-rejects-unissued-next-token|run#7|AssertionError|assert got == ("ValidationException", "Invalid pagination token format"), (
Issue-Key: devops-agent.list-journal-records-rejects-next-token-it-never-issued|run#10|AssertionError|assert got == ("ValidationException", "Invalid pagination token format"), (
Issue-Key: devops-agent.list-triggers-rejects-malformed-next-token|run#8|AssertionError|assert refusal == ("ValidationException", "Invalid pagination token format"), (
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: ab724470c3d1ad4d29526eecbe9258ea6c28f667

# devops-agent: every non-asset listing refuses an unissued/malformed nextToken with the wrong ValidationException message ("Invalid `nextToken` provided." instead of "Invalid pagination token format")

> _Note: this issue was identified against the code base at commit `ab724470c3d1ad4d29526eecbe9258ea6c28f667`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBacklogTasks

## Description
Cause 1 of 1: the shared refusal message this service answers a non-issuable `nextToken` with is worded wrongly, so every listing outside the asset plane (ListBacklogTasks, ListGoals, ListJournalRecords, ListTriggers) diverges in the `Message` of its ValidationException.

AWS: for these paginated listings the model declares `nextToken` as `NextToken` with `@length(min: 1, max: 2048)` and marks each operation `@paginated(inputToken: nextToken, outputToken: nextToken, ...)`; `ValidationException` (HTTP 400, errorKind client, httpError defaulted) is the modeled refusal — "The input fails to satisfy the constraints specified by the service." (Smithy: ListBacklogTasks/ListGoals/ListJournalRecords/ListTriggers input member `nextToken` -> NextToken @length(1..2048); error ValidationException @error(client) 400). The model does not state the refusal text, so the required wording is recorded behavior only: the recording shows AWS refusing a token it never issued — whether it is simply not in pagination-token format or merely unissued — with error code `ValidationException` and the message `Invalid pagination token format`. That message is wholly FIXED text: it has no variable part, echoes neither the offending token value nor the member name, and carries no `fieldList`.

Emulator: the same calls are refused with the right code and status (ValidationException / HTTP 400) but the message `Invalid `nextToken` provided.` — different fixed text. The text comes from one shared constant, `INVALID_PAGINATION_TOKEN_MESSAGE`, which every one of these handlers raises verbatim, so all four operations diverge identically. Both token classes the checks exercise reach it: a value that is within NextToken's 1..2048 length but not in pagination-token format (e.g. a bare base64-ish string) and a plausible-looking token this service never issued; and both the `order=ASC` and `order=DESC` variants of ListBacklogTasks, and ListGoals both alone and beside a `status` or `goalType` filter, answer in the same wrong words.

Why: a client that keys off the refusal text — a pagination wrapper that distinguishes "this cursor is not readable, restart the listing" from other validation failures, a retry/alerting rule, or a test asserting on the message — does not recognise the emulator's refusal. Code and status match, so the divergence is invisible until a consumer reads `Error.Message`, and then it silently takes the wrong branch (commonly treating a corrupt-cursor refusal as an unrelated input error, or failing to restart the listing).

Fix: the message constant the listing handlers share, in this service's state module — the single place these four handlers word this refusal; the handlers themselves already raise the correct error shape (ValidationException, no fieldList), so only the fixed text is wrong. Note that the asset plane deliberately words this refusal differently (its own constants); no failing check in this run exercises the asset-plane listings, so this issue does not claim their wording is wrong — change only the shared non-asset constant and leave the asset-plane ones alone unless a check grounds them.

Traces: five failing behavioral checks, listed in trace_ids, covering ListBacklogTasks (malformed token, and unissued token under both sort orders), ListGoals (unissued token alone and beside each filter), ListJournalRecords (made-up token) and ListTriggers (malformed token). Citations: services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:2695 defines `INVALID_PAGINATION_TOKEN_MESSAGE = "Invalid `nextToken` provided."`; services/service-com-amazonaws-devopsagent-devopsagent/src/ops/list_triggers.rs:175-183 shows a handler raising it.

Not covered by either open issue: 20261109T130414Z-cloudformation-devops-agent-3-net-new-causes-aws.md is about unregistered AWS::DevOpsAgent::* CloudFormation resource types, and 20261219T001852Z-devops-agent-getassetfile-reports-metadata-mimetype-from-the.md is about GetAssetFile mimeType.

## Evidence
Expected (AWS, per recording): error code `ValidationException`, HTTP 400, Message exactly `Invalid pagination token format` (fixed text, no variable parts).
Actual (emulator): error code `ValidationException`, HTTP 400, Message `Invalid `nextToken` provided.`

Failure output, per check:
- list-backlog-tasks-rejects-malformed-next-token: AssertionError: malformed nextToken answered ('ValidationException', 'Invalid `nextToken` provided.')
- list-backlog-tasks-rejects-unissued-next-token: AssertionError: an unissued nextToken with order ASC was answered with ('ValidationException', 'Invalid `nextToken` provided.')
- list-goals-rejects-unissued-next-token: AssertionError: an unissued nextToken was answered with ('ValidationException', 'Invalid `nextToken` provided.')
- list-journal-records-rejects-next-token-it-never-issued: AssertionError: made-up nextToken answered ('ValidationException', 'Invalid `nextToken` provided.')
- list-triggers-rejects-malformed-next-token: AssertionError: ListTriggers with a malformed nextToken answered ('ValidationException', 'Invalid `nextToken` provided.')

Each check first confirms the tokenless listing of a fresh agent space succeeds with an empty page and no nextToken, and (for ListBacklogTasks/ListTriggers) that the refused page leaves the tokenless listing unchanged — so only the refusal's message diverges.

Source of the emulator's text: services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:2695.

## Steps to Reproduce
1. CreateAgentSpace(name=<any unique name>) and take agentSpaceId from the response.
2. Call any of the following with a nextToken this service never issued but within NextToken's 1..2048 length (e.g. "Zm9yZ2VkLXBhZ2luZy1jdXJzb3ItMDAwMQ"):
   - ListBacklogTasks(agentSpaceId=<id>, limit=1, nextToken=<token>) — also with order=ASC and order=DESC
   - ListGoals(agentSpaceId=<id>, limit=1, nextToken=<token>) — also beside status=ACTIVE and goalType=CUSTOMER_DEFINED
   - ListJournalRecords(agentSpaceId=<id>, executionId=<any>, nextToken=<token>)
   - ListTriggers(agentSpaceId=<id>, maxResults=1, nextToken=<token>)
3. Observe the refusal: code is ValidationException with HTTP 400 (correct), but Error.Message is `Invalid `nextToken` provided.` where AWS answers `Invalid pagination token format`.
4. Confirm the shape is otherwise correct: the preceding tokenless listing returns an empty page with no nextToken, and repeating it after the refusal is unchanged.
