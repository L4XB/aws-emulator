Issue-Source: trace-sweep-divergence
Issue-Trace: route53-change-tags-remove-tag-keys-count-bound
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-change-tags-remove-tag-keys-count-bound traffic-policy-versions-listing-bounds
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeTagsForResource|2xx->4xx|$.ChangeTagsForResourceResponse
Issue-Key: route53|ChangeTagsForResource|2xx->4xx|status
Issue-Key: route53|ListTagsForResource|2xx->2xx|$.ListTagsForResourceResponse.ResourceTagSet.Tags.Tag[Key="bound-key-11"]
Issue-Key: route53|ListTagsForResource|2xx->2xx|$.ListTagsForResourceResponse.ResourceTagSet.Tags
Issue-Key: route53|ListTrafficPolicyVersions|2xx->2xx|$.ListTrafficPolicyVersionsResponse.TrafficPolicies.TrafficPolicy.Comment
Issue-Key: route53|ListTrafficPolicyVersions|2xx->2xx|$.ListTrafficPolicyVersionsResponse.TrafficPolicies.TrafficPolicy.Document
Issue-Key: route53|ListTrafficPolicyVersions|2xx->2xx|$.ListTrafficPolicyVersionsResponse.TrafficPolicies.TrafficPolicy.Version
Issue-Key: route53|ListTrafficPolicyVersions|2xx->2xx|$.ListTrafficPolicyVersionsResponse.TrafficPolicyVersionMarker
Issue-Key: route53|ListTrafficPolicyVersions|2xx->2xx|$.ListTrafficPolicyVersionsResponse.TrafficPolicies.TrafficPolicy
Issue-Key: route53|ListTrafficPolicyVersions|2xx->4xx|$.ListTrafficPolicyVersionsResponse
Issue-Key: route53|ListTrafficPolicyVersions|2xx->4xx|status
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# route53 tag batch limit and traffic-policy version listing mishandle collection bounds

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeTagsForResource

## Description
Two collection-bound code paths behave as if their bound were a hard refusal rather than the behavior AWS implements: a tag batch at the edge of the RemoveTagKeys bound is refused outright (so the tags are never changed), and ListTrafficPolicyVersions ignores the version marker and MaxItems, returning the wrong page and then refusing the next request. 6 net-new causes, all in service route53.

Cause 1 of 6: ChangeTagsForResource refuses a tag batch AWS accepts.
AWS: Smithy: ChangeTagsForResource (POST /2013-04-01/tags/{ResourceType}/{ResourceId}) takes AddTags and RemoveTagKeys, each a list with @length 1..10, returns 200 with an EMPTY body, and models InvalidInput (400). The recording shows status 200 and an empty ChangeTagsForResourceResponse for the batch the fixture submits at the bound, so the request as submitted is within what AWS accepts.
Emulator: answers 400 and no ChangeTagsForResourceResponse (`status: expected 200, got 400`, `$.ChangeTagsForResourceResponse: missing (expected '', got None)`).
Why: the tag change never happens and the caller gets a validation error for a request AWS performs. Tagging is how clients attach ownership/cost metadata, so a batch at the bound silently fails for every caller, and retry logic keyed on 400 gives up immediately.
Fix: the ChangeTagsForResource handler's input validation — the AddTags/RemoveTagKeys bound must be applied the way AWS applies it (the list @length is 1..10 per list) and the operation must apply the change and answer 200 with an empty body.
Traces: route53-change-tags-remove-tag-keys-count-bound#task#3 (cluster also covers task#5).

Cause 2 of 6: a tag AWS added is absent from ListTagsForResource.
AWS: Smithy: ListTagsForResource (GET /2013-04-01/tags/{ResourceType}/{ResourceId}) returns required ResourceTagSet carrying the resource's Tags. The recording shows the tag set including the key added by the preceding batch, as Tag{Key, Value}.
Emulator: that Tag element is absent (`$.ListTagsForResourceResponse.ResourceTagSet.Tags.Tag[Key="bound-key-11"]: missing`), because the batch in cause 1 was refused.
Why: the client's view of a resource's tags is missing an entry it successfully created against AWS, so cost allocation, access policies keyed on tags and inventory all see a differently tagged resource.
Fix: follows from cause 1 — once the batch is applied, the listing path reports it.
Traces: route53-change-tags-remove-tag-keys-count-bound#task#4.

Cause 3 of 6: tags AWS removed are still listed.
AWS: Smithy: same operation; the recording shows an EMPTY Tags element after the removal batch — every key was removed.
Emulator: still lists ten Tag entries (`$.ListTagsForResourceResponse.ResourceTagSet.Tags: type_mismatch (expected '', got {...10 tags...})`), because the removal batch was refused.
Why: a client that removes tags and reads back sees them all still present, so a cleanup or re-tag workflow loops or concludes removal is impossible; a policy that grants access by tag keeps granting it after the tag was supposedly deleted.
Fix: follows from cause 1.
Traces: route53-change-tags-remove-tag-keys-count-bound#task#6.

Cause 4 of 6: ListTrafficPolicyVersions ignores TrafficPolicyVersionMarker and returns the wrong version.
AWS: Smithy: ListTrafficPolicyVersions (GET /2013-04-01/trafficpolicies/{Id}/versions) takes TrafficPolicyVersionMarker as @httpQuery("trafficpolicyversion") and MaxItems as @httpQuery("maxitems"), and returns TrafficPolicies plus required IsTruncated, TrafficPolicyVersionMarker and MaxItems. The recording shows the marker-driven page containing version 2 of the policy (its own Document and Comment) and the response's TrafficPolicyVersionMarker echoing the position AWS reports for the next page.
Emulator: returns version 1 — its Document and Comment — and a TrafficPolicyVersionMarker of '2' where the recording has '1'.
Why: a client paginating a policy's versions is served a page it has already seen and a marker that does not advance the way AWS's does, so a version walk either repeats entries or skips them; code that fetches "the version after the marker" to diff two revisions diffs the wrong pair.
Fix: the ListTrafficPolicyVersions handler's paging — the marker must select the page AWS selects and the echoed TrafficPolicyVersionMarker must be computed from the page actually returned.
Traces: traffic-policy-versions-listing-bounds#task#3.

Cause 5 of 6: ListTrafficPolicyVersions returns every version where AWS returns one page.
AWS: Smithy: same operation; with the fixture's MaxItems the recording shows a single TrafficPolicy element (version 1) in TrafficPolicies.
Emulator: returns both versions (`type_mismatch (expected {single TrafficPolicy}, got [two TrafficPolicy entries])`).
Why: the page size is not honoured, so a client that sizes its buffers or its UI page from MaxItems receives more entries than it asked for, and its own truncation logic (rather than the service's) decides what the user sees — diverging from AWS for any policy with more versions than the page size.
Fix: the same paging path — MaxItems must cut the page before serialization, and IsTruncated/marker must describe that cut.
Traces: traffic-policy-versions-listing-bounds#task#4.

Cause 6 of 6: ListTrafficPolicyVersions refuses a listing AWS serves.
AWS: Smithy: same operation, success 200 with TrafficPolicies, IsTruncated and MaxItems all required. The recording shows status 200 with one TrafficPolicy (version 1), IsTruncated=false and MaxItems=5 for the fixture's request.
Emulator: answers 400 with no ListTrafficPolicyVersionsResponse (`status: expected 200, got 400`).
Why: the version listing is unavailable at the bounds the fixture exercises, so a client cannot enumerate a policy's versions at all on that request shape — it sees a validation error for a request AWS answers successfully.
Fix: the ListTrafficPolicyVersions handler's marker/MaxItems validation — a marker or page size at the bound AWS accepts must not be refused; it must serve the page.
Traces: traffic-policy-versions-listing-bounds#task#5 (cluster also covers task#6).

## Evidence
Replay of trace set simparity-wire-aws-v1 (80 fixtures, 566 steps, 496 passed, 69 mismatched, score 87.6%). All 6 bundled clusters are verdict=mismatch on route53:

1) route53-change-tags-remove-tag-keys-count-bound#task#3 (ChangeTagsForResource, cluster also covers task#5): status: expected 200, got 400; $.ChangeTagsForResourceResponse: missing (expected '', got None).
2) route53-change-tags-remove-tag-keys-count-bound#task#4 (ListTagsForResource, 200->200): $.ListTagsForResourceResponse.ResourceTagSet.Tags.Tag[Key="bound-key-11"]: missing (expected {'Key': 'bound-key-11', 'Value': 'v-bound-key-11'}, got None).
3) route53-change-tags-remove-tag-keys-count-bound#task#6 (ListTagsForResource, 200->200): $.ListTagsForResourceResponse.ResourceTagSet.Tags: type_mismatch (expected '', got {'Tag': [bound-key-01 ... bound-key-10]}).
4) traffic-policy-versions-listing-bounds#task#3 (ListTrafficPolicyVersions, 200->200): TrafficPolicies.TrafficPolicy.Version: expected '2', got '1'; .Document: expected the version-2 document, got the version-1 document; .Comment: expected 'second version', got 'versions listing'; $.ListTrafficPolicyVersionsResponse.TrafficPolicyVersionMarker: expected '1', got '2'.
5) traffic-policy-versions-listing-bounds#task#4 (ListTrafficPolicyVersions, 200->200): TrafficPolicies.TrafficPolicy: type_mismatch — expected one TrafficPolicy (Version 1), got a list of two (Version 1 and Version 2).
6) traffic-policy-versions-listing-bounds#task#5 (ListTrafficPolicyVersions, cluster also covers task#6): status: expected 200, got 400; $.ListTrafficPolicyVersionsResponse: missing (expected {'TrafficPolicies': {'TrafficPolicy': {...Version 1...}}, 'IsTruncated': 'false', 'MaxItems': '5'}, got None).

Model evidence: ChangeTagsForResource AddTags/RemoveTagKeys are lists with @length min 1 max 10, output is empty with success 200, errors InvalidInput(400) / NoSuchHostedZone(404) / NoSuchHealthCheck(404) / PriorRequestNotComplete(400) / ThrottlingException(400); ListTagsForResource returns required ResourceTagSet; ListTrafficPolicyVersions input TrafficPolicyVersionMarker is @httpQuery("trafficpolicyversion") with @length 0..4 and MaxItems is @httpQuery("maxitems"), output members TrafficPolicies, IsTruncated, TrafficPolicyVersionMarker and MaxItems are all required.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1, fixture route53-change-tags-remove-tag-keys-count-bound.
3. Cause 1: step task#3 (also task#5) — POST /2013-04-01/tags/hostedzone/<id> with the fixture's AddTags/RemoveTagKeys batch; the emulator answers 400 where the recording is 200 with an empty body.
4. Cause 2: step task#4 — GET the same tags path; the key added by step task#3 is missing.
5. Cause 3: step task#6 — GET the tags path after the removal batch; ten tags are still listed where the recorded Tags element is empty.
6. Replay fixture traffic-policy-versions-listing-bounds.
7. Cause 4: step task#3 — GET /2013-04-01/trafficpolicies/<id>/versions with the fixture's trafficpolicyversion marker; the wrong version is returned and the echoed marker differs.
8. Cause 5: step task#4 — the same listing with the fixture's maxitems; two TrafficPolicy elements come back instead of one.
9. Cause 6: step task#5 (also task#6) — the listing request the recording answers 200 with IsTruncated=false and MaxItems=5 is refused 400.
