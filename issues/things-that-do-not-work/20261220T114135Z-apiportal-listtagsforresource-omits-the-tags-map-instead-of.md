Issue-Source: trace-sweep-divergence
Issue-Trace: apiportal-product-request-list-and-length-limits
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apiportal-product-request-list-and-length-limits
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal|ListTagsForResource|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: 4021f9c35202f5891cfb3a6ed489460d4bdd7b01

# apiportal ListTagsForResource omits the tags map instead of reporting an empty map for an untagged resource

> _Note: this issue was identified against the code base at commit `4021f9c35202f5891cfb3a6ed489460d4bdd7b01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
One net-new cause on apiportal's tag read path.

Cause 1 of 1: ListTagsForResource on a resource that carries no tags answers 200 with an EMPTY body instead of a body carrying an empty `tags` map (fixture apiportal-product-request-list-and-length-limits, step task#6).

AWS: recorded behavior only for the empty case. Smithy (services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json): ListTagsForResource is GET /tags/{resourceArn}, success 200, input { resourceArn (httpLabel, required, @length 20..2048, @pattern ^arn:aws[a-z\-]*:[a-z0-9\-]+:[a-z0-9\-]*:([0-9]{12})?:.+$) }, output { tags -> Tags, a map with @length min 1 max 50 }, errors AccessDeniedException 403, BadRequestException 400, LimitExceededException 429, ResourceNotFoundException 404. The recorded 200 response for a resource with no tags is the JSON object `{"tags": {}}` — the `tags` member is PRESENT and its value is an empty map; the response body is never the bare object `{}`. There are no per-run values in that body at all when the resource is untagged; when it is tagged the keys and values are whatever the caller supplied. Hypothesis: the Tags @length min 1 bound governs what a request may SUPPLY to TagResource, not whether a read reports the member, since the recording plainly reports an empty map on the read path.

Emulator: answers 200 with `{}` — the `tags` member is dropped from the body entirely whenever the resource's tag set is empty (replay: `$: empty_body (expected {'tags': {}}, got {})`).

Why: a client that reads `response['tags']` to enumerate, diff or reconcile a resource's tags gets a missing key rather than an empty map. A generated SDK surfaces the member as absent/null, so tag-reconciliation and drift-detection logic takes its "unknown / not reported" branch instead of the "resource has no tags" branch; code that iterates the map directly raises on a null instead of iterating zero entries. The two states — "no tags" and "tags not reported" — become indistinguishable, so an untag-everything operation cannot be confirmed to have succeeded.

Fix: the ListTagsForResource handler's output construction (and the shared apiportal tag reporter it calls, which currently answers None/absent for an empty tag map and so suppresses the member at serialization time). An empty tag set must serialize as `"tags": {}`, not be omitted. Note the open issue 20261220T033618Z-apiportal-getproductsharingpolicy-read-back-diverges-re-serialized-policy.md, whose Cause 2 reports the same empty-tag-map omission on GetProductSharingPolicy's output: it does NOT cover this divergence (it asserts nothing about ListTagsForResource), but the two very likely share the one tag-reporting helper, so fixing that helper should be checked against this step too. The open issue 20261219T214748Z-apiportal-listtagsforresource-not-found-refusal-returns-a-product.md also concerns ListTagsForResource, but only its 404 not-found message, not the 200 success body.

Traces: apiportal-product-request-list-and-length-limits#task#6 (ListTagsForResource, expected 200 / actual 200, body diverges).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up=true, /__admin/health answered 200, data listener accepting).

Cause 1 — fixture `apiportal-product-request-list-and-length-limits`, step `task#6`, operation ListTagsForResource, expected status 200 / actual status 200:
  $: empty_body (expected {'tags': {}}, got {})

That is: the recorded response body is the object `{"tags": {}}`; the emulator's body is the object `{}`. Status, headers and error type are not in dispute — only the presence of the `tags` member on the 200 success body for an untagged resource. The divergence cluster reports affected_count=1 and carries NO `stub_path` and NO `owned_by`, so it is not covered by any already-filed issue.

Model evidence (smithy_query, services/service-com-amazonaws-apiportal-apiportalcontrolservice/smithy-model/com-amazonaws-apiportal-apiportalcontrolservice.json):
  ListTagsForResource: GET /tags/{resourceArn}, http code 200, readonly; input ListTagsForResourceRequest { resourceArn: ResourceArn, httpLabel, required, @length 20..2048, @pattern ^arn:aws[a-z\-]*:[a-z0-9\-]+:[a-z0-9\-]*:([0-9]{12})?:.+$ }; output ListTagsForResourceResponse { tags: Tags (map, @length 1..50) }; errors AccessDeniedException(403), BadRequestException(400), LimitExceededException(429), ResourceNotFoundException(404).

Bootstrap gate: the apiportal service (service-com-amazonaws-apiportal-apiportalcontrolservice) is in get_bootstrap_status().bootstrapped and `pending` is empty, so this is a fidelity finding on a stood-up service, not a bootstrap gap.

## Steps to Reproduce
1. Clone this checkout and boot the apiportal emulator from it.
2. Replay fixture `apiportal-product-request-list-and-length-limits` from trace set simparity-wire-aws-v1.
3. At step `task#6`, call ListTagsForResource (GET /tags/{resourceArn}) against a product ARN that has no tags attached.
4. Observe the response: status 200 with body `{}`, where the recording has status 200 with body `{"tags": {}}` — the `tags` member is omitted rather than serialized as an empty map.
5. Confirm the fix by re-replaying `apiportal-product-request-list-and-length-limits#task#6` and checking that the 200 body contains a present, empty `tags` map.
