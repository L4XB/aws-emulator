Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-theme-tag-set-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-theme-tag-set-lifecycle
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|TagResource|4xx->2xx|$
Issue-Key: amplifyuibuilder|TagResource|4xx->2xx|$headers.content-length
Issue-Key: amplifyuibuilder|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: amplifyuibuilder|TagResource|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# TagResource accepts reserved aws: tag keys instead of refusing them with InvalidParameterException

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Cause 1 of 1: TagResource does not enforce the reserved `aws:` tag-key prefix, so a request carrying such a key is written to the resource and answered as a success instead of being refused.

AWS: The modelled input member `TagResource.tags` targets `com.amazonaws.amplifyuibuilder#Tags`, whose key shape `TagKey` carries `@length(min: 1, max: 128)` and `@pattern("^(?!aws:)[a-zA-Z+-=._:/]+$")` — the leading negative lookahead makes any key beginning with `aws:` unrepresentable. A key violating that constraint is refused with the operation's modelled client error `InvalidParameterException` (`@error("client")`, `@httpError(400)`, doc: "An invalid or out-of-range value was supplied for the input parameter."), i.e. HTTP 400 with `x-amzn-errortype: InvalidParameterException`, a `content-length` for the rendered error document, and a body whose `message` is the fixed sentence `Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)`. That sentence is entirely fixed text for this error class — it embeds no value from the request (it names neither the offending key nor the resourceArn), so it must be reproduced verbatim and the case-insensitivity it states is part of the rule (`AWS:`, `Aws:` and `aws:` are all reserved). Recorded response for the diverging step confirms status 400 and that message.

Emulator: the step is answered HTTP 204 with an EMPTY body and with neither `content-length` nor `x-amzn-errortype` set — i.e. the tag write succeeded. Replay detail: `status: expected 400, got 204` / `$: empty_body (expected {'message': 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)'}, got {})` / `$headers.content-length: missing` / `$headers.x-amzn-errortype: missing`. The handler at services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/ops/tag_resource.rs:167-186 explicitly states "The modelled `Tags` key and value constraints are refused by the framework's own walk before this handler runs" and then merges `input.tags` unconditionally via `with_resource_tags_mut`, so no `aws:` check exists anywhere on the path. Hypothesis: the shared constraint walk cannot honour `TagKey`'s `@pattern` because its negative lookahead `(?!aws:)` is not supported by the emulator's regex engine, so the pattern is dropped rather than enforced.

Why: a client relying on AWS's behaviour treats the reserved `aws:` namespace as unwritable and uses a 400/`InvalidParameterException` as the signal that it must rename a key. Against the emulator the write is accepted and reported as a success, so (a) the client's error path is never exercised and regressions in it go unnoticed, and (b) the resource afterwards carries a tag key AWS would never allow it to hold, which subsequent ListTagsForResource / Get* reads echo back — the stored tag set diverges from anything reachable on real AWS, and code that round-trips tags (copy, re-tag, diff) silently produces sets that real AWS will later reject.

Fix: TagResource's input validation — the constraint walk that applies `Tags`/`TagKey`'s `@pattern` (and, since the emulator's regex engine cannot express the lookahead, an explicit case-insensitive `aws:`-prefix rejection in that validation layer or at the head of the TagResource handler before any tag is merged into state). The refusal must be the modelled `InvalidParameterException` rendered as 400 with `x-amzn-errortype` and the fixed message above, and NOTHING may be written to the resource's tag record when it fires. The same reserved-prefix rule applies to every entry of the submitted map, so the check belongs where all keys are walked rather than at the first key.

Traces: amplifyuibuilder-theme-tag-set-lifecycle#task#5 (TagResource with a reserved `aws:`-prefixed tag key; expected 400 InvalidParameterException, got 204 empty success).

No open issue covers this: the open amplifyuibuilder issues concern ExchangeCodeForToken session docs, ExportForms/StoredForm timestamps, CreateForm enum wording, CreateForm ids, and CreateComponent/StartCodegenJob id shape — none touch tagging or the reserved-prefix constraint.

## Evidence
Fixture amplifyuibuilder-theme-tag-set-lifecycle, step task#5, operation TagResource.

Expected (recorded AWS): HTTP 400; header x-amzn-errortype present (InvalidParameterException); header content-length present; body {"message": "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)"}.

Actual (emulator): HTTP 204; body {} (empty_body); x-amzn-errortype missing (None); content-length missing (None).

Replay detail verbatim: "status: expected 400, got 204 | $: empty_body (expected {'message': 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)'}, got {}) | $headers.content-length: missing (expected '<shaped-not-asserted>', got None) | $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)". divergence_key: service=amplifyuibuilder|TagResource|status=400->204|keys=$,$headers.content-length,$headers.x-amzn-errortype,status. verdict: mismatch; owned_by: none; stub_path: none.

Model evidence (smithy_query on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): TagResource input {resourceArn: String @httpLabel @required, tags: Tags @required}, http POST /tags/{resourceArn}; errors include InvalidParameterException (client, 400). Shape Tags: map key -> TagKey @length(1,128) @pattern("^(?!aws:)[a-zA-Z+-=._:/]+$"), value -> TagValue @length(1,256).

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/ops/tag_resource.rs:149 (SUCCESS_STATUS = NO_CONTENT_SUCCESS_STATUS), :167-186 (comment delegating Tags key/value constraints to the framework walk, then unconditional tags.extend(input.tags)).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay fixture amplifyuibuilder-theme-tag-set-lifecycle (replay_wire_corpus()).
3. Observe step task#5: POST /tags/{resourceArn} (TagResource) on the theme created earlier in the fixture, with a tags map whose key begins with the reserved prefix `aws:` (case-insensitive).
4. Expected: HTTP 400, x-amzn-errortype: InvalidParameterException, body {"message": "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)"}, and the resource's tag set unchanged.
5. Actual: HTTP 204 with an empty body and no error headers; the reserved key is merged into the resource's tag record.
