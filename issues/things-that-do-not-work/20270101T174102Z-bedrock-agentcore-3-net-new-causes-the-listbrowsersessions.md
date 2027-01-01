Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.list-browser-sessions-pages-each-open-session-once bedrock-agentcore.list-code-interpreter-sessions-pages-each-live-session-once bedrock-agentcore.list-recommendations-pages-own-recommendations-once
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.list-browser-sessions-pages-each-open-session-once|_all_pages#13|AssertionError|raise AssertionError(f"{status} listing still paging after {len(collected)} page(s)")
Issue-Key: bedrock-agentcore.list-code-interpreter-sessions-pages-each-live-session-once|_walk#13|AssertionError|raise AssertionError(f"still paging {status} sessions after {len(pages)} page(s)")
Issue-Key: bedrock-agentcore.list-recommendations-pages-own-recommendations-once|_walk_to_end#5|AssertionError|raise AssertionError(f"listing still had a nextToken after {len(pages)} pages")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 89be7c4fd543bd50bcd7fff277b16584640a0dc1

# bedrock-agentcore: 3 net-new causes — the ListBrowserSessions, ListCodeInterpreterSessions and ListRecommendations paging walks never reach a verdict, because the create/start path ahead of each one does not answer in bounded time

> _Note: this issue was identified against the code base at commit `89be7c4fd543bd50bcd7fff277b16584640a0dc1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecommendations

## Description
Three bedrock-agentcore data-plane pagination scenarios reach no verdict at all: in each one the check's whole time budget is consumed by the create/start calls that set the scenario up, and the harness's 'still paging' guard (which trips as soon as ctx.time_left() falls under its floor) fires with 0 or 1 page collected. None of the paging assertions — page width under maxResults, each resource listed exactly once, the summary's name/parent/status, the status transition after a stop — is ever graded. The three are filed together as one bundle because they share a service and a shape (a list operation whose walk is never reached), but each names a distinct resource flow and each must be closed separately.

Cause 1 of 3: ListRecommendations paging is never exercised — the three StartRecommendation calls that create the recommendations consume the check budget before the first page is even requested. Failing check id for this cause: bedrock-agentcore.list-recommendations-pages-own-recommendations-once.
AWS: Smithy (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model) — StartRecommendation is @http(POST /recommendations, code 202); it is an asynchronous start that answers 202 immediately with recommendationId (@pattern ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$), recommendationArn, name, type, recommendationConfig, status, createdAt and updatedAt, and the job then runs in the background — the accepted answer does not wait for the evaluation of the submitted sessionSpans. ListRecommendations is @http(GET /recommendations) with @paginated(items: recommendationSummaries, inputToken/outputToken: nextToken, pageSize: maxResults), maxResults @range 1..100, nextToken @length 1..2048 @pattern ^\S*$; at maxResults=2 over three recommendations it must serve two or more pages and the last page must carry no nextToken. Recorded behavior: each StartRecommendation round trip returns in seconds regardless of how many session spans the recommendationConfig carries.
Emulator: the check is killed before its first ListRecommendations call. Replay output: `AssertionError: listing still had a nextToken after 0 pages`, raised at the top of the walk loop (`left = ctx.time_left(); if left is not None and left < 120: raise`) — i.e. fewer than 120 s of the check's budget remained after only three StartRecommendation calls, so not one page of recommendationSummaries was ever read.
Why: a client that starts a recommendation job and then enumerates its jobs gets no usable answer — StartRecommendation blocks for the length of the job instead of acknowledging it 202 and returning, so an operator's submit loop stalls, and ListRecommendations' page boundaries, token chain and terminal no-token page are unverifiable.
Fix: the StartRecommendation handler in the bedrock-agentcore data-plane crate — accepting a recommendation must be bounded work that answers 202 and defers the evaluation of the submitted agentTraces/sessionSpans to the background job; the ListRecommendations handler and its page-token state must then serve the walk.

Cause 2 of 3: the ListBrowserSessions one-at-a-time walk is never completed — CreateBrowser, the wait for READY, the three StartBrowserSession calls and the maxResults=100 listing leave under 60 s of the budget, so the walk aborts after its first page. Failing check id for this cause: bedrock-agentcore.list-browser-sessions-pages-each-open-session-once.
AWS: Smithy — ListBrowserSessions is @http(POST /browsers/{browserIdentifier}/sessions/list, code 200), @readonly, input maxResults @range 1..100, nextToken @length 1..2048 @pattern ^\S*$, status BrowserSessionStatus; output items (required) plus an optional nextToken. With three READY sessions and maxResults=1 the walk is three pages of one item each followed by a page with no nextToken, every sessionId appearing exactly once, each summary carrying its own name, its status READY and the browserIdentifier it was started on; after StopBrowserSession the stopped session leaves the READY pages and appears on the TERMINATED pages. Recorded behavior: StartBrowserSession answers in seconds and the started session is listable immediately.
Emulator: replay output `AssertionError: READY listing still paging after 1 page(s)`, raised from the walk's budget guard (`if (ctx.time_left() or 900.0) < 60: raise`) immediately after the first page returned a nextToken — so under 60 s of the budget remained by the time the walk started, and the per-page assertions, the name/browserIdentifier echo and the READY→TERMINATED move were never graded.
Why: a client paging a browser's sessions cannot enumerate them at all inside a normal client timeout; the setup path (CreateBrowser → READY → StartBrowserSession) costs so much wall clock that nothing downstream of it is reachable.
Fix: the StartBrowserSession / browser-session state and the CreateBrowser status machine in the bedrock-agentcore data-plane crate — reaching READY and starting a session must be bounded work — and the ListBrowserSessions handler's page-token state.

Cause 3 of 3: the same for ListCodeInterpreterSessions — CreateCodeInterpreter, the wait for READY and the three StartCodeInterpreterSession calls exhaust the budget, so the one-at-a-time walk aborts after its first page. Failing check id for this cause: bedrock-agentcore.list-code-interpreter-sessions-pages-each-live-session-once.
AWS: Smithy — ListCodeInterpreterSessions is @http(POST /code-interpreters/{codeInterpreterIdentifier}/sessions/list, code 200), @readonly, input maxResults @range 1..100, nextToken @length 1..2048 @pattern ^\S*$, status CodeInterpreterSessionStatus; output items (required) plus an optional nextToken. With three READY sessions at maxResults=1 the walk is three single-item pages then a page with no nextToken; each row carries its name, status READY and the codeInterpreterIdentifier it was started on, and a stopped session moves to the TERMINATED pages.
Emulator: replay output `AssertionError: still paging READY sessions after 1 page(s)`, raised from the identical budget guard right after the first page returned a nextToken; no page-width, identity or status-transition assertion was reached.
Why: the same — a client cannot enumerate a sandbox's live sessions, and the READY/TERMINATED split of the listing is unverifiable.
Fix: the StartCodeInterpreterSession / code-interpreter-session state and the CreateCodeInterpreter status machine in the bedrock-agentcore data-plane crate, plus the ListCodeInterpreterSessions handler's page-token state.

Hypothesis (neither the model nor the recordings state it): these three flows share the pattern already reported for the runtime-session path in open issue 20270101T153228Z-bedrock-agentcore-the-runtime-session-process-memory-scenario.md — a start/accept operation performs the whole job's work synchronously instead of acknowledging it and deferring, so the cost of setting a scenario up grows with its size and the rest of the scenario is unreachable. That issue carries only the runtime-session check's replay key and names InvokeAgentRuntime, so it does not cover these three; open issue 20261221T142207Z-bedrock-agentcore-code-interpreter-sandbox-libraries-and-request-body-cap.md concerns sandbox libraries and the request-body cap, not session listing, and does not cover cause 3 either.

Traces: bedrock-agentcore.list-recommendations-pages-own-recommendations-once, bedrock-agentcore.list-browser-sessions-pages-each-open-session-once, bedrock-agentcore.list-code-interpreter-sessions-pages-each-live-session-once.

## Evidence
Cause 1 — ListRecommendations.
Expected (AWS): three StartRecommendation calls each answer 202 within seconds with a recommendationId matching ^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$; ListRecommendations(maxResults=2) then returns pages of at most 2 recommendationSummaries, hands out a fresh nextToken on each non-final page, never repeats a token, lists every recommendation exactly once and ends on a page with no nextToken, with each of the caller's three ids on exactly one page.
Actual (emulator): `[mismatch] bedrock-agentcore.list-recommendations-pages-own-recommendations-once — AssertionError: listing still had a nextToken after 0 pages`, raised at check_bedrock_agentcore_list_recommendations_pages_own_recommendations_once.py line 116, which is the guard `if left is not None and left < 120` evaluated before the first list_recommendations call. Zero pages were requested: the three StartRecommendation calls had already consumed the budget down past 120 s.

Cause 2 — ListBrowserSessions.
Expected (AWS): CreateBrowser → status READY, three StartBrowserSession calls each answering a sessionId in [0-9a-zA-Z]{1,40}, then ListBrowserSessions(status=READY, maxResults=1) walks three single-item pages to a page with no nextToken; each summary's name is the one it was started with, status is READY and browserIdentifier is the browser it was started on; after StopBrowserSession on one session the READY pages hold exactly the other two and the TERMINATED pages hold exactly the stopped one with status TERMINATED.
Actual (emulator): `[mismatch] bedrock-agentcore.list-browser-sessions-pages-each-open-session-once — AssertionError: READY listing still paging after 1 page(s)`, raised at check_bedrock_agentcore_list_browser_sessions_pages_each_open_session_once.py line 77, the guard `if (ctx.time_left() or 900.0) < 60` reached right after page 1 returned a nextToken. Under 60 s of budget remained once the browser and its three sessions existed, so none of the above was graded.

Cause 3 — ListCodeInterpreterSessions.
Expected (AWS): CreateCodeInterpreter → status READY, three StartCodeInterpreterSession calls each answering a sessionId in [0-9a-zA-Z]{1,40}, then ListCodeInterpreterSessions(status=READY, maxResults=1) walks three single-item pages to a page with no nextToken, each row echoing its name, status READY and codeInterpreterIdentifier; after StopCodeInterpreterSession the stopped session is on the TERMINATED pages with status TERMINATED and the READY pages hold exactly the other two.
Actual (emulator): `[mismatch] bedrock-agentcore.list-code-interpreter-sessions-pages-each-live-session-once — AssertionError: still paging READY sessions after 1 page(s)`, raised at check_bedrock_agentcore_list_code_interpreter_sessions_pages_each_live_session_once.py line 78, the same budget guard reached right after page 1 returned a nextToken.

Common: in all three the emulator's answers to the list calls that were made were not themselves rejected — the failure is that the scenario's setup calls do not return in bounded time, so the paging behaviour is never reached. 262 of 278 bedrock-agentcore checks pass in the same run, so the service is serving.

## Steps to Reproduce
Cause 1 (ListRecommendations):
1. Call StartRecommendation three times with type=SYSTEM_PROMPT_RECOMMENDATION and a recommendationConfig.systemPromptRecommendationConfig carrying a systemPrompt, agentTraces.sessionSpans holding three single-turn agent sessions of OTel spans + log events, and evaluationConfig.evaluators=[arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness].
   Expected: each call answers 202 in seconds with a recommendationId matching the modelled pattern.
   Actual: the three calls consume essentially the whole check budget.
2. Call ListRecommendations(maxResults=2) and follow nextToken to the page that has none.
   Expected: >= 2 pages, page width <= 2, no token repeated, every recommendation once, each of the three started ids on exactly one page.
   Actual: never reached — step 1 left under 120 s, so the walk aborts with 0 pages read.

Cause 2 (ListBrowserSessions):
1. CreateBrowser(name=<label>, networkConfiguration={networkMode: PUBLIC}); poll GetBrowser until status is READY.
2. StartBrowserSession three times on that browserIdentifier with distinct names and sessionTimeoutSeconds=600.
3. ListBrowserSessions(browserIdentifier=<id>, status=READY, maxResults=1), following nextToken to the page that has none.
   Expected: three pages of one item, then a page with no nextToken; each summary echoes its name, status READY and the browserIdentifier.
   Actual: the walk aborts right after page 1 — under 60 s of the check budget is left by the time step 3 starts.
4. StopBrowserSession on one session, then re-walk status=READY and status=TERMINATED at maxResults=1.
   Expected: the other two on the READY pages, only the stopped one on the TERMINATED pages with status TERMINATED.
   Actual: never reached.

Cause 3 (ListCodeInterpreterSessions):
1. CreateCodeInterpreter(name=<label>, networkConfiguration={networkMode: SANDBOX}); poll GetCodeInterpreter until status is READY.
2. StartCodeInterpreterSession three times on that codeInterpreterIdentifier with distinct names and sessionTimeoutSeconds=600.
3. ListCodeInterpreterSessions(codeInterpreterIdentifier=<id>, status=READY, maxResults=1), following nextToken to the page that has none.
   Expected: three pages of one item, then a page with no nextToken; each row echoes its name, status READY and the codeInterpreterIdentifier.
   Actual: the walk aborts right after page 1 for the same reason.
4. StopCodeInterpreterSession on one session and re-walk READY then TERMINATED.
   Expected: the other two READY, only the stopped one TERMINATED.
   Actual: never reached.
