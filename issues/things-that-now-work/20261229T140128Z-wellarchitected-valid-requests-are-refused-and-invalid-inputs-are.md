Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-agent-recommendation-items-page-size-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-agent-recommendation-items-page-size-bounds wellarchitected-lens-share-status-filter-values wellarchitected-notification-listing-bounds wellarchitected-profile-tag-key-characters
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListAgentRecommendationItems|2xx->4xx|$.items
Issue-Key: wellarchitected|ListAgentRecommendationItems|2xx->4xx|status
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$.Message
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$.Reason
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|ListLensShares|4xx->2xx|status
Issue-Key: wellarchitected|ListNotifications|2xx->4xx|$.NotificationSummaries
Issue-Key: wellarchitected|ListNotifications|2xx->4xx|status
Issue-Key: wellarchitected|CreateProfile|4xx->2xx|$.Message
Issue-Key: wellarchitected|CreateProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|CreateProfile|4xx->2xx|status
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*]
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# Valid requests are refused and invalid inputs are accepted across four operations

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAgentRecommendationItems

## Description
This bundle has 4 causes. In each one the emulator's accept/refuse decision is inverted relative to AWS: two operations refuse a request AWS serves, and two accept input AWS rejects (one of which then leaks state into a later listing).

Cause 1 of 4 — ListAgentRecommendationItems 404s on a recommendation that exists (fixture wellarchitected-agent-recommendation-items-page-size-bounds, step task#1).
AWS: a GET on /api/v1/agent-recommendations/{recommendationArn}/items for a recommendation created in the same session returns 200 with items present — an empty list while no items have been produced. Smithy: ListAgentRecommendationItems output member items is REQUIRED (AgentRecommendationItemSummaries), errors include ResourceNotFoundException only for an unknown recommendation.
Emulator: 404, and items is absent.
Why: a caller that starts a generation and then polls its items — the documented flow — cannot read the recommendation at all, and the required output member never arrives, so paging over a fresh recommendation is impossible.
Fix: the agent-recommendation state — the ARN minted by StartAgentRecommendationGeneration must be resolvable by the ListAgentRecommendationItems handler, which should return an empty items list rather than a miss.
Traces: wellarchitected-agent-recommendation-items-page-size-bounds#task#1 (also #task#2).

Cause 2 of 4 — ListLensShares accepts a Status value AWS refuses (fixture wellarchitected-lens-share-status-filter-values, step task#4).
AWS: 400 ValidationException. The accepted filter values AWS names are PENDING, EXPIRED, ACCEPTED, REJECTED, ASSOCIATING, ASSOCIATED, FAILED — REVOKED is modelled in the ShareStatus enum but is NOT accepted as a ListLensShares Status filter, so a request using it is a field-validation failure (the body envelope is the embedded-JSON form described in the ValidationException-envelope issue).
Emulator: 200 with a normal listing body and no error at all.
Why: a client filtering on an unsupported status silently receives an unfiltered/empty success instead of being told the value is invalid, which hides the bug in the caller.
Fix: ListLensShares Status query-parameter validation — gate against the accepted filter set, not the full ShareStatus enum.
Traces: wellarchitected-lens-share-status-filter-values#task#4.

Cause 3 of 4 — ListNotifications refuses a request AWS serves (fixture wellarchitected-notification-listing-bounds, step task#8).
AWS: 200 with NotificationSummaries present (an empty list when nothing is pending) for this request form. Smithy: ListNotifications input members WorkloadId, ResourceArn, NextToken, MaxResults are all optional.
Emulator: 400.
Why: a legitimate listing call fails outright, so a client polling notifications sees a client error where AWS returns an empty page.
Fix: ListNotifications input validation — it rejects an input combination the model and the recording both allow.
Traces: wellarchitected-notification-listing-bounds#task#8.

Cause 4 of 4 — CreateProfile accepts a tag key outside the permitted character set, and the profile then shows up in ListProfiles (fixture wellarchitected-profile-tag-key-characters, steps task#2 and task#3).
AWS (recorded behavior only — the TagMap shape carries no pattern): 400 with Message 'Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @' (entirely fixed text), and no profile is created, so the subsequent ListProfiles returns no ProfileSummaries for it.
Emulator: 200, mints a profile ARN, and the created profile is then returned by ListProfiles.
Why: the request is accepted and persisted, so the emulator's state diverges from AWS for every later call (list, get, share, delete) and the caller never learns its tag key is illegal.
Fix: tag-key character validation in the CreateProfile handler (and the shared tag validator used by the tagging path), before the profile is written to state.
Traces: wellarchitected-profile-tag-key-characters#task#2 (refusal) and #task#3 (the resulting extra ProfileSummaries entry).

## Evidence
Replay of trace set simparity-wire-aws-v1. Expected vs actual per cause:
1. ListAgentRecommendationItems (wellarchitected-agent-recommendation-items-page-size-bounds#task#1, same cluster #task#2): status expected 200, got 404; $.items expected [], got None.
2. ListLensShares (wellarchitected-lens-share-status-filter-values#task#4): status expected 400, got 200; $.Message expected the embedded-JSON validation envelope naming 'Invalid Status (allowed values are: PENDING, EXPIRED, ACCEPTED, REJECTED, ASSOCIATING, ASSOCIATED, FAILED)', got None; x-amzn-errortype expected present, got None.
3. ListNotifications (wellarchitected-notification-listing-bounds#task#8): status expected 200, got 400; $.NotificationSummaries expected [], got None.
4. CreateProfile (wellarchitected-profile-tag-key-characters#task#2): status expected 400, got 200; $.Message expected 'Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @', got None. Follow-on ListProfiles (#task#3): 200->200 but $.ProfileSummaries[0] is 'extra (expected None, got {ProfileArn .../profile/<id>, ProfileVersion 1.0.0, ProfileName sim2real-probe-watagkey-..., ...})' — the profile AWS never created.

## Steps to Reproduce
1. git clone the repo and boot the emulator.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Inspect wellarchitected-agent-recommendation-items-page-size-bounds#task#1, wellarchitected-lens-share-status-filter-values#task#4, wellarchitected-notification-listing-bounds#task#8, and wellarchitected-profile-tag-key-characters#task#2 followed by #task#3.
4. The first and third return 4xx where AWS returns 200; the second and fourth return 200 where AWS returns 400, and the fourth additionally leaves a profile visible in ListProfiles.
