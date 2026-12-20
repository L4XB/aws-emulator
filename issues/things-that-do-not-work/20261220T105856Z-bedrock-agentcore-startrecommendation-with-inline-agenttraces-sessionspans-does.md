Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.list-recommendations-pages-own-recommendations-once
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.list-recommendations-pages-own-recommendations-once|_walk_to_end#5|AssertionError|raise AssertionError(f"listing still had a nextToken after {len(pages)} pages")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: b1d148647e2d46ea7c4a6d96b1008c9ffd301a67

# bedrock-agentcore: StartRecommendation with inline agentTraces.sessionSpans does not return in time, so ListRecommendations is never reached and its paging contract is unobservable

> _Note: this issue was identified against the code base at commit `b1d148647e2d46ea7c4a6d96b1008c9ffd301a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartRecommendation

## Description
One net-new root cause.

Cause 1 of 1: StartRecommendation carrying its agent traces inline (recommendationConfig.systemPromptRecommendationConfig.agentTraces.sessionSpans) does not answer promptly; three such calls consume the caller's entire remaining budget, so the very first ListRecommendations page is never fetched.
AWS: recorded behavior only for the latency (the Smithy model states StartRecommendation POST /recommendations answers @http code 202 with recommendationId/recommendationArn/status, i.e. the job is accepted asynchronously and the call returns immediately, the scoring happening afterwards under GetRecommendation's status). The recording shows three StartRecommendation calls returning accepted ids matching the modeled id pattern `^[0-9a-zA-Z_-]{1,48}-[0-9A-Z]{10}$`, after which ListRecommendations at maxResults=2 pages by nextToken over at least two pages to a last page with no nextToken, listing every recommendation exactly once and each caller-started recommendation on exactly one page.
Emulator: the three StartRecommendation calls are accepted (ids are returned and match the pattern) but do not return until the check's time budget is spent, so `_walk_to_end` aborts before issuing a single ListRecommendations call: `AssertionError: listing still had a nextToken after 0 pages` — zero pages were ever fetched. Hypothesis: the handler performs the span evaluation synchronously inside StartRecommendation instead of accepting the job with 202 and scoring it asynchronously.
Why: StartRecommendation is modeled as an accept-and-poll (202) operation, so a client issues it and then polls GetRecommendation; here it blocks the caller for the duration of the work, and any client with a request timeout shorter than the scoring time sees a failure for a job that was in fact accepted. As a consequence the entire ListRecommendations pagination contract (bounded page size, a terminating page with no nextToken, each recommendation on exactly one page, no repeated token) is unreachable.
Note: the open issue 20261029T215145Z-bedrock-agentcore-startrecommendation-rejects-rfc3339-timestamps-modeled-as-timestampformat-date.md covers StartRecommendation refusing RFC3339 timestamps on the `cloudwatchLogs` trace source. That is a different cause and a different input shape: here the traces are supplied inline as `sessionSpans` (no timestamp members), the call is accepted, and the divergence is that it does not return.
Fix: the StartRecommendation handler (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/start_recommendation.rs) — accept the job and return 202 with the id/status immediately, moving the span evaluation off the request path so GetRecommendation reports PENDING/IN_PROGRESS and then a terminal status, and so ListRecommendations is callable.
Traces: bedrock-agentcore.list-recommendations-pages-own-recommendations-once.

## Evidence
Expected (recorded AWS run): three StartRecommendation calls return quickly with accepted recommendationIds; ListRecommendations(maxResults=2) then walks nextToken over >= 2 pages to a page with no nextToken, every id appearing exactly once and each of the caller's three ids on exactly one page.

Actual (emulator): `File check_bedrock_agentcore_list_recommendations_pages_own_recommendations_once.py, line 116, in _walk_to_end -> AssertionError: listing still had a nextToken after 0 pages` — the paging loop's remaining-time guard fired before the first ListRecommendations request was issued, i.e. the budget was consumed by the preceding StartRecommendation calls and no page was ever retrieved.

## Steps to Reproduce
1. Build and boot the emulator and replay simparity-behavioral-aws-v1.
2. bedrock-agentcore: call StartRecommendation three times with type='SYSTEM_PROMPT_RECOMMENDATION' and recommendationConfig={'systemPromptRecommendationConfig': {'systemPrompt': {'text': ...}, 'agentTraces': {'sessionSpans': [<OTel spans + log events for 3 single-turn sessions>]}, 'evaluationConfig': {'evaluators': [{'evaluatorArn': 'arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness'}]}}}. Observe that each call blocks instead of answering 202 immediately.
3. bedrock-agentcore: call ListRecommendations(maxResults=2) and follow nextToken to the last page. Against the emulator the caller's budget is already exhausted and no page is retrieved.
