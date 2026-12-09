Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-approved-subscription-cancel
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked datazone-subscription-grant-custom-target-lifecycle
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$.items[*]
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$.items[*].status
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$
Issue-Key: datazone|DeleteProject|4xx->2xx|$
Issue-Key: datazone|DeleteProject|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|DeleteProject|4xx->2xx|status
Issue-Key: datazone|DeleteProject|2xx->4xx|status
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone approved subscriptions never appear in ListSubscriptions and DeleteProject has no subscription guard

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSubscriptions

## Description
Accepting a subscription request does not create the subscription in state, so every read of the subscription collection is empty, and project deletion is not guarded by the subscriptions AWS counts. 5 net-new causes are bundled here.

Cause 1 of 5 — ListSubscriptions returns no items after a subscription request is approved.
AWS: the recorded ListSubscriptions (filtered by the approved request) returns one item with domainId, id, status APPROVED, pushedSubscription, subscriptionRequestId, the subscribedListing snapshot (id, name, revision, ownerProjectId/ownerProjectName, item.assetListing) and the subscribedPrincipal project. The ids and names are one run's values; the requirement is that an accepted request yields exactly one APPROVED subscription visible to ListSubscriptions.
Emulator: items is empty — the fixture polls 30 times for status APPROVED and never sees it.
Why: a consumer can never discover the grant it was given; every downstream grant/revoke flow is blocked.
Fix: the AcceptSubscriptionRequest handler's state write (materialise the subscription) and ListSubscriptions' query over it.
Traces: datazone-approved-subscription-cancel#task#12 (also #task#15, datazone-subscription-approved-then-revoked#task#11).

Cause 2 of 5 — ListSubscriptions returns no items for the approved-then-revoked fixture.
AWS: the recorded response lists the APPROVED subscription with its listing snapshot (including item.assetListing.glossaryTerms []) and subscribedPrincipal.
Emulator: items empty.
Why/Fix: as cause 1; this is a second cluster a fixer must re-replay.
Traces: datazone-subscription-approved-then-revoked#task#13.

Cause 3 of 5 — ListSubscriptions polls out with {"items": []} on the grant-target fixture.
AWS: the recorded step observes the subscription reaching status APPROVED.
Emulator: items stays empty for 21 attempts / 60s.
Why/Fix: as cause 1.
Traces: datazone-subscription-grant-custom-target-lifecycle#setup#20.

Cause 4 of 5 — DeleteProject succeeds for a project that still has subscriptions.
AWS: the recorded DeleteProject for a project with subscriptions is 400 with body {"message": "Project could not be deleted. Subscriptions found"} — fixed text, no variable parts.
Emulator: 204 with an empty body; the project is deleted.
Why: destructive — the project and its memberships disappear while subscriptions still reference it, and the client never learns it had to revoke them first.
Fix: the DeleteProject handler's pre-delete guard (validation) over subscription state.
Traces: datazone-subscription-approved-then-revoked#task#20.

Cause 5 of 5 — the subsequent intended DeleteProject returns 404 instead of 204.
AWS: after revoking, the recorded DeleteProject is 204.
Emulator: 404 — the project was already removed by cause 4.
Why: the delete that should succeed fails, so teardown cannot complete.
Fix: fixing cause 4 restores the state; confirm DeleteProject returns 204 on the success path.
Traces: datazone-subscription-approved-then-revoked#teardown#24.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-approved-subscription-cancel#task#12 (ListSubscriptions 200/200, 3 affected): "$.items[0]: missing (expected {... 'status': 'APPROVED', 'subscribedListing': {...}, 'subscribedPrincipal': {...}, 'subscriptionRequestId': '0mxg2ygzh00007' ...}, got None)" and "$.items[0].status: poll: not in ['APPROVED'] after 30 attempt(s)".
- datazone-subscription-approved-then-revoked#task#13: "$.items[0]: missing (expected {...'status': 'APPROVED'...}, got None)".
- datazone-subscription-grant-custom-target-lifecycle#setup#20: "$: poll capped at 60s (expected None, got {'items': []})", "$.items[0].status: poll: not in ['APPROVED'] after 21 attempt(s)".
- datazone-subscription-approved-then-revoked#task#20 (DeleteProject): "status: expected 400, got 204"; expected {'message': 'Project could not be deleted. Subscriptions found'}, actual {}.
- #teardown#24 (DeleteProject): "status: expected 204, got 404".

## Steps to Reproduce
1. Publish a listing, create a subscription request and accept it.
2. GET .../subscriptions?subscriptionRequestIdentifier=... — items is empty; AWS lists one APPROVED subscription.
3. DELETE the consumer project while that subscription exists — 204 instead of 400 'Project could not be deleted. Subscriptions found'.
4. Revoke, then DELETE the project — 404 because it was already removed.
5. Replay datazone-approved-subscription-cancel step task#12 and the steps in trace_ids.
