Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-domain-tag-key-length-and-deleted-domain
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-domain-tag-key-length-and-deleted-domain connecthealth-domain-tags-refused-after-domain-deleted
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Commit: 416227b247223a884a35613073be6f81f1f65271

# connecthealth tagging refusals: x-amzn-errortype carries the bare shape name instead of the recorded form

> _Note: this issue was identified against the code base at commit `416227b247223a884a35613073be6f81f1f65271`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Every refusal served by this service's TAGGING surface answers `x-amzn-errortype` with the bare Smithy shape name, which is not the form the recorded AWS responses carry. The status, the error code resolved from the header prefix and the message all match; the header VALUE does not. This bundle carries 4 causes — one per operation/status surface the corpus asserts — and all four must be closed.

Shared root cause, stated once: this service takes no seam for the header. services/service-com-amazonaws-connecthealth-connecthealth/src/service.rs lines 67-70 and src/service/error_type_header.rs record the deliberate decision to leave the framework renderer's bare shape name in place, and note that "a replay of the recorded tagging refusals reports this header as differing from the recording while WITHHOLDING the recorded value (it is reported only as a shape, never as a value)" — which is exactly the verdict this replay returns. The shared mechanism for serving a qualified value already exists in-repo (`service_common::error_type_locator`, with a per-service namespace fact as in services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/service/error_type_locator.rs, whose wire carries `<Shape>:http://internal.amazon.com/coral/<namespace>/`).

Scope warning for the fixer: the replay flags ONLY the tagging operations (TagResource, UntagResource, ListTagsForResource). No other refusal of this service in the corpus diverges on this header, so the completion must be scoped to the tagging surface; qualifying every response of the service would regress currently-passing refusals of the control-plane operations.

Cause 1 of 4 — TagResource, 400 ValidationException (fixture connecthealth-domain-tag-key-length-and-deleted-domain, step task#3; the same cluster also covers task#4).
AWS: Smithy: TagResource (POST /tags/{resourceArn}, success 204) declares `errors: []`; the service models ValidationException with errorKind client / httpError 400 and doc "This error is thrown when the client supplies invalid input to the API"; TagMap bounds its key at @length 1..128 and its value at @length 0..256, so a longer key is invalid client input. The status (400) and the error class (ValidationException) are confirmed by the recording and by the model. The header's recorded VALUE is withheld by the harness (reported as a shape, never a literal), so for the header itself: recorded behavior only — the recording's value is asserted by shape and the bare name "ValidationException" does not satisfy it. Hypothesis: the recorded form is the qualified Coral form `ValidationException:http://internal.amazon.com/coral/<namespace>/`, the form this emulator's other recorded services carry; the namespace is not derivable from this checkout, so a fixer must read it off the recording rather than invent it.
Emulator: 400 with `x-amzn-errortype: ValidationException`, the framework renderer's bare shape name; replay verdict `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')`. The shape name itself is right — it is the only text in the value that is.
Why: a client that reads or validates the whole header value (a proxy, a recorder, a contract test, or an SDK that string-compares the header rather than splitting on the separator) sees a value AWS never sent for a tagging refusal, so a test pinned to the real wire fails against the emulator even though the refusal is otherwise correct.
Fix: the response-rendering seam for this service's tagging surface (the error-type completion documented in src/service/error_type_header.rs), via the shared wrappers in `service_common::error_type_locator`; NOT in the handler, which must keep answering the same shape, status and message.
Traces: connecthealth-domain-tag-key-length-and-deleted-domain#task#3 (cluster also: #task#4).

Cause 2 of 4 — TagResource, 404 ResourceNotFoundException (fixture connecthealth-domain-tag-key-length-and-deleted-domain, step task#8; the cluster also covers connecthealth-domain-tags-refused-after-domain-deleted#task#6).
AWS: Smithy: ResourceNotFoundException, errorKind client, httpError 404, doc "This error is thrown when the requested resource is not found" — the shape GetDomain declares and the one a tag write against an ARN that names no live resource is refused with. Recorded status 404 matches; the header value is shape-asserted and withheld, as above.
Emulator: 404 with `x-amzn-errortype: ResourceNotFoundException`; verdict `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`.
Why: same as cause 1, on the not-found surface — the one a client exercises after a domain is deleted, i.e. the most commonly asserted tagging failure.
Fix: same seam; this cause is listed separately because it is a different status/shape pair on the wire and is replayed by its own step.
Traces: connecthealth-domain-tag-key-length-and-deleted-domain#task#8 (cluster also: connecthealth-domain-tags-refused-after-domain-deleted#task#6).

Cause 3 of 4 — ListTagsForResource, 404 ResourceNotFoundException (fixture connecthealth-domain-tags-refused-after-domain-deleted, step task#7).
AWS: Smithy: ListTagsForResource (GET /tags/{resourceArn}, success 200) declares `errors: []`; the 404 is the service-modelled ResourceNotFoundException (errorKind client, httpError 404). Recorded status 404 matches; header value shape-asserted and withheld.
Emulator: 404 with `x-amzn-errortype: ResourceNotFoundException`; verdict `shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`.
Why: same as above, on the READ half of the tagging surface, so a client cannot get a wire-accurate failure from either reading or writing tags.
Fix: same seam; the read path must be covered by the same completion as the write paths so the three cannot drift.
Traces: connecthealth-domain-tags-refused-after-domain-deleted#task#7.

Cause 4 of 4 — UntagResource, 404 ResourceNotFoundException (fixture connecthealth-domain-tags-refused-after-domain-deleted, step task#8).
AWS: Smithy: UntagResource (DELETE /tags/{resourceArn}, success 204, tagKeys @httpQuery required, @length 1..50) declares `errors: []`; the 404 is the service-modelled ResourceNotFoundException. Recorded status 404 matches; header value shape-asserted and withheld.
Emulator: 404 with `x-amzn-errortype: ResourceNotFoundException`; verdict `shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`.
Why: same as above, completing the surface: all three tagging operations answer a header value AWS did not record.
Fix: same seam.
Traces: connecthealth-domain-tags-refused-after-domain-deleted#task#8.

Not covered by any open issue: the open connecthealth issues (StartPatientInsightsJob clientToken/patientId, scribe streaming TLS/h2, DeleteDomain's refusal for a never-allocated domainId) say nothing about x-amzn-errortype and carry none of these replay keys; src/service/error_type_header.rs is a note in the code, not a filed issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 117 steps, 8 mismatched). Four divergence clusters, all on the header only — the expected and actual statuses are IDENTICAL in every one, and no body or message divergence is reported:

1) fixture connecthealth-domain-tag-key-length-and-deleted-domain, step task#3, operation TagResource, expected_status 400, actual_status 400:
   "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')"  [affected: task#3, task#4]
2) fixture connecthealth-domain-tag-key-length-and-deleted-domain, step task#8, operation TagResource, expected_status 404, actual_status 404:
   "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"  [affected: ...#task#8, connecthealth-domain-tags-refused-after-domain-deleted#task#6]
3) fixture connecthealth-domain-tags-refused-after-domain-deleted, step task#7, operation ListTagsForResource, expected_status 404, actual_status 404:
   "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"
4) fixture connecthealth-domain-tags-refused-after-domain-deleted, step task#8, operation UntagResource, expected_status 404, actual_status 404:
   "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')"

Expected (recorded AWS): a header value the harness asserts by SHAPE and withholds as a literal; the bare shape name does not satisfy that shape. The shape name before the separator stays ValidationException / ResourceNotFoundException.
Actual (emulator): exactly the bare shape name — "ValidationException" (400) and "ResourceNotFoundException" (404).

Fixed vs variable text: the error class names ("ValidationException", "ResourceNotFoundException") and the statuses 400/404 are fixed requirements taken from the model and the recording. Any locator/namespace suffix is a per-service wire fact that must be read off the recording, not copied from another service and not invented.

Source citations (not a patch):
- services/service-com-amazonaws-connecthealth-connecthealth/src/service.rs lines 67-70 — nothing overrides the header.
- services/service-com-amazonaws-connecthealth-connecthealth/src/service/error_type_header.rs lines 1-24 — records that the replayed tagging refusals differ on this header and that the recorded value is withheld in this checkout.
- services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/service/error_type_locator.rs lines 8-28, 42-69 — the shared `service_common::error_type_locator` wrappers and the per-service namespace fact a qualified form is built from.
- smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource") -> errors: []; smithy_query(query="shape",shape="ValidationException,ResourceNotFoundException") -> httpError 400 / 404, errorKind client; service_info -> restJson1, x-amzn-errortype in cors additionalExposedHeaders.

## Steps to Reproduce
1. Boot the emulator from this checkout (cargo run -p aws-emulator-router).
2. Replay fixture connecthealth-domain-tag-key-length-and-deleted-domain from trace set simparity-wire-aws-v1 and inspect the RESPONSE HEADERS (not just the bodies):
   - step task#3: TagResource (POST /tags/{resourceArn}) carrying a tag key longer than the modelled 128-character maximum -> 400; `x-amzn-errortype` is "ValidationException" where the recording's value is a different, shape-asserted form. Step task#4 is the same cluster.
   - step task#8: TagResource against the ARN of a domain that has been deleted and purged -> 404; `x-amzn-errortype` is "ResourceNotFoundException" where the recording's value differs.
3. Replay fixture connecthealth-domain-tags-refused-after-domain-deleted:
   - step task#6: TagResource after the domain is deleted (same cluster as 2's task#8).
   - step task#7: ListTagsForResource (GET /tags/{resourceArn}) for the deleted domain's ARN -> 404, same header divergence.
   - step task#8: UntagResource (DELETE /tags/{resourceArn}?tagKeys=...) for the deleted domain's ARN -> 404, same header divergence.
4. After the fix, re-replay all four representative steps: connecthealth-domain-tag-key-length-and-deleted-domain#task#3, connecthealth-domain-tag-key-length-and-deleted-domain#task#8, connecthealth-domain-tags-refused-after-domain-deleted#task#7 and connecthealth-domain-tags-refused-after-domain-deleted#task#8 — and confirm the non-tagging refusals of this service that pass today still pass.
