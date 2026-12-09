Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: 23d86e3ccbd19c4205eb0859160d5ee7d6c9e215

# GetRecommendationSummaries ignores maxResults and refuses every nextToken, though the model pages recommendationSummaries by maxResults

_Filed: 2026-12-09T01:16:08Z_
_Operation: GetRecommendationSummaries | Class: pagination_

> _Note: this issue was identified against the code base at commit `23d86e3ccbd19c4205eb0859160d5ee7d6c9e215`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler answers the whole summary set in one response whatever `maxResults` the request carries, and refuses any `nextToken` with a 400.

The model declares this operation paginated over the response list: `@paginated` is `{"inputToken": "nextToken", "outputToken": "nextToken", "items": "recommendationSummaries", "pageSize": "maxResults"}`, and the two input members' own documentation says what they do — `maxResults` is "The maximum number of recommendation summaries to return with a single request" and `nextToken` is "The token to advance to the next page of recommendation summaries".

The handler instead reads `maxResults` as bounding the number of summarised ACCOUNTS ("the size asked for bounds how many summarised ACCOUNTS an answer carries and never shortens the group list of one account's roll-up"), and then never applies it to anything: it pushes one `RecommendationSummary` per entry of `crate::state::TRACKED_SOURCE_TYPES` with no size bound, and always answers `next_token: None`. That reading cannot hold, because the same request shape documents `accountIds` as "Only one account ID can be specified per request" — so a size that bounds accounts can never bound anything, and `maxResults`/`nextToken` become inert members of a paginated operation.

Consequence for a client: a request asking for `maxResults=1` is answered with every tracked resource type's summary (the crate's own test asserts there are more than two), and a client that hands back a token — the documented way to "retrieve the remaining results" — is refused 400 InvalidParameterValueException instead of being answered.

## Evidence

Model (smithy_query query="operation" operation="GetRecommendationSummaries"):
- `"paginated": {"inputToken": "nextToken", "outputToken": "nextToken", "items": "recommendationSummaries", "pageSize": "maxResults"}`
- `GetRecommendationSummariesRequest$maxResults`: "The maximum number of recommendation summaries to return with a single request." / "To retrieve the remaining results, make another request with the returned nextToken value."
- `GetRecommendationSummariesRequest$nextToken`: "The token to advance to the next page of recommendation summaries."
- `GetRecommendationSummariesRequest$accountIds`: "Only one account ID can be specified per request."

Handler, services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_recommendation_summaries.rs:
- :248-252 — `if input.next_token.is_some() { return Err(invalid_parameter(crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string())); }`
- :254-260 — the comment that re-reads the member: "\"The maximum number of recommendation summaries to return with a single request\": what a single request summarises is ONE ACCOUNT (\"Only one account ID can be specified per request\"), so the size asked for bounds how many summarised ACCOUNTS an answer carries and never shortens the group list of one account's roll-up. Every group of this account is therefore reported, whatever `maxResults` the request carries" — no `crate::state::page_size(...)` call appears anywhere in the file, unlike every sibling reader (e.g. get_ec2_instance_recommendations.rs:270).
- :440-455 — `for resource_type in crate::state::TRACKED_SOURCE_TYPES.iter().copied() { ... recommendation_summaries.push(summarise(...)); }` — unbounded.
- :460-462 — `Ok(GetRecommendationSummariesOutput { next_token: None, ... })`.

Test coverage (pins the current behaviour with the reason kind A contradicts), tests/all/recommendation_summaries.rs:580-583: "`maxResults` never changes WHAT is summarised, and it does not shorten the group list of the one account a request summarises: one account's roll-up is answered whole, in the same order whatever size is asked for, and with no `nextToken`, since after one account's groups there are no more pages." and :613-622 asserting `summaries_of(&body) == unpaged` for `maxResults` of 1, 2, len, 1000, 0 and absent, plus `body["nextToken"].is_null()`.

## Steps to Reproduce

1. Start the emulator and call UpdateEnrollmentStatus with {"status":"Active","includeMemberAccounts":false} so the account is opted in.
2. Call GetRecommendationSummaries with {} and note that the response carries several `recommendationSummaries` entries (one per tracked resource type).
3. Call GetRecommendationSummaries with {"maxResults":1}. Expected per `maxResults` ("the maximum number of recommendation summaries to return with a single request") and `@paginated(items=recommendationSummaries, pageSize=maxResults)`: at most one entry, plus a `nextToken` to retrieve the remaining results. Actual: every entry is returned and `nextToken` is null.
4. Call GetRecommendationSummaries with {"nextToken":"<any value>"}. Expected: a page of summaries (or at worst a refusal only for a token the service never minted). Actual: HTTP 400 InvalidParameterValueException for every value, because the handler refuses the member unconditionally.
