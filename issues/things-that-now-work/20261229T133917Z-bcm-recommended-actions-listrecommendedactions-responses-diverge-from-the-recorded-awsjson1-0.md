Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-recommended-actions-filter-value-length-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-recommended-actions-filter-value-length-bounds bcm-recommended-actions-validation-errors-aggregate bcm-recommended-actions-next-token-length-bounds
Issue-Shape-Id: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Key: bcm-recommended-actions|ListRecommendedActions|2xx->2xx|$headers.content-type
Issue-Key: bcm-recommended-actions|ListRecommendedActions|4xx->4xx|$.fieldList[*]
Issue-Key: bcm-recommended-actions|ListRecommendedActions|4xx->4xx|$.message
Issue-Key: bcm-recommended-actions|ListRecommendedActions|4xx->4xx|$headers.content-type
Issue-Finder-Service: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Trace-Services: com.amazonaws.bcmrecommendedactions#AWSBillingAndCostManagementRecommendedActions
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# ListRecommendedActions responses diverge from the recorded awsJson1_0 wire

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecommendedActions

## Description
Three distinct causes, all on the single operation this service binds (ListRecommendedActions), make the emulator's responses differ from the recorded AWS wire. A fixer must close ALL THREE before submitting.

Cause 1 of 3: every response the service produces announces the wrong JSON media type.
  AWS: the service model declares exactly one protocol trait, awsJson1_0 (Smithy: AWSBillingAndCostManagementRecommendedActions, protocols [awsJson1_0], sdkId "BCM Recommended Actions"). Under awsJson1_0 every response — success and modelled failure alike — carries Content-Type: application/x-amz-json-1.0. The recorded 200 ListRecommendedActions response confirms it: content-type is application/x-amz-json-1.0.
  Emulator: answers with Content-Type: application/x-amz-json-1.1 on the success response, and likewise on the handler-raised ValidationException (see Cause 3, whose recorded expectation is also application/x-amz-json-1.0). The service deliberately selects the awsJson1.1 codec in its override_protocol seam, justified by a claim that "every recorded response this SERVICE produces announces application/x-amz-json-1.1" — the recorded corpus says the opposite.
  Why: the media type is how an SDK/client keys protocol selection and content negotiation. A client that pins the modelled protocol's media type (or a proxy/assertion that checks it) sees a protocol it did not negotiate on every call, including the single success path this service has, so the whole operation reads as the wrong protocol.
  Fix: the service's protocol seam — override_protocol must stop overriding the model-derived awsJson1_0 codec, so success responses and handler-raised modelled errors both serialize in the protocol the model declares. The split described in that file's module docs (request-refusals in 1.0, service-produced responses in 1.1) is the defect: both halves are 1.0.
  Traces: bcm-recommended-actions-filter-value-length-bounds#task#1 (and #task#2).

Cause 2 of 3: a constrained list ELEMENT violation is reported at the element's own path with a single constraint clause, instead of at the list member's path with the element shape's constraints aggregated.
  AWS: ActionFilter$values targets FilterValues, a list whose member FilterValue is @length(min 1, max 1024) and @pattern "[\\S\\s]*" (Smithy: shape FilterValues / FilterValue; errors ValidationException, httpError 400, members message/reason/fieldList). When an element violates one of those, AWS reports ONE validation error naming the LIST member — not the element — and states the element shape's whole constraint set as a bracketed aggregate. The recorded 400 body is:
    message: "1 validation error detected: Value at 'filter.actions.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*[\\S\\s]*.*]"
    fieldList[0]: {name: "filter.actions.1.member.values", message: "Value [redacted] failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*[\\S\\s]*.*]"}
  Fixed text vs variable parts: "<n> validation error detected: ", "Value at '", "' failed to satisfy constraint: Member must satisfy constraint: [", the comma-space joiner, "]" and the per-constraint clauses ("Member must have length less than or equal to <max>", "Member must have length greater than or equal to <min>", "Member must satisfy regular expression pattern: .*<pattern>.*") are FIXED; the dotted path (member names, the 1-based filter index) comes from the request, and the bounds and pattern come from the model's FilterValue constraints. The value is withheld (no echoed value in the message; "Value [redacted]" in the fieldList entry) — do not read the recorded indices or the digits 1024/1 as literals of the template.
  Emulator: reports the violation at the ELEMENT path and with only the one constraint that happened to fail:
    message: "1 validation error detected: Value at 'filter.actions.1.member.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 1024"
    fieldList[0]: {name: "filter.actions.1.member.values.1.member", message: "Value [redacted] failed to satisfy constraint: Member must have length less than or equal to 1024"}
  The status (400) and the error shape (ValidationException) are right; the field name and the constraint clause are not.
  Why: a client that routes on ValidationException.fieldList[].name — to highlight the offending request field, or to map it back onto its own request model — gets a path naming a position (".1.member") that AWS never reports, so the lookup misses and the error surfaces as unattributed. A client that matches the constraint text sees one constraint where AWS states the member's whole constraint set.
  Fix: the constraint-boundary validation that renders list-element violations — the validating walk's path/clause construction for a collection whose MEMBER carries constraints (it must collapse the element step onto the collection member and aggregate that shape's constraints into the bracketed "Member must satisfy constraint: [...]" form), plus whatever of this operation's own validation restates it. Today the walk pushes a per-constraint violation at the element path.
  Traces: bcm-recommended-actions-filter-value-length-bounds#task#3 (and #task#4), bcm-recommended-actions-validation-errors-aggregate#task#2 (and #task#3).

Cause 3 of 3: an unusable nextToken is refused with a fabricated "payload wrapping schema" number instead of AWS's decoding-error wording.
  AWS: nextToken is modelled @length(1, 8192), @pattern "^[\\S\\s]*$" (Smithy: ListRecommendedActions.nextToken / shape NextToken), and a token the service cannot use is answered 400 ValidationException. The recorded message is:
    "Pagination token exception in operation 'ListRecommendedActions': decoding error; possible tampering detected"
  Fixed text vs variable parts: "Pagination token exception in operation '", "': decoding error; possible tampering detected" is FIXED; only the operation name between the quotes comes from the request. Nothing in the message is derived from the token's bytes. (Recorded behavior only for the exact sentence; the 400 status and the ValidationException shape are the model's.)
  Emulator: answers 400 ValidationException with "Pagination token exception in operation 'ListRecommendedActions': invalid payload wrapping schema 0" — a trailing integer it computes by base64-decoding the leading quantum of the caller's token and reading its first two bytes as a signed big-endian i16. AWS states no such schema number, and the value is a function of caller-supplied bytes, so the sentence varies with the token presented. (It also carries the wrong media type; see Cause 1.)
  Why: a client or test that matches on the documented pagination-token refusal never sees it, and is instead handed an internal notion ("payload wrapping schema <n>") that does not exist in AWS's vocabulary and that changes per token — so the refusal cannot be matched at all, and a retry/relist path keyed on it does not fire.
  Fix: the operation's token-refusal wording — the pagination_token_exception helper in the ListRecommendedActions handler must state the fixed decoding-error sentence, and the payload_wrapping_schema reader that invents the number should go with it (the token is opaque: nothing read out of it belongs in the message).
  Traces: bcm-recommended-actions-next-token-length-bounds#task#1.

Not covered by anything already open: the two open bcm-recommended-actions issues (20261222T151457Z-...-maintainability--r6 and 20261228T094041Z-...-wrong-behavior--r5) are static readings of the handler's maxResults backstop and its member-presence predicate; neither names the media type, the fieldList path, or the token-refusal wording, and the replay reports no owner for any of these clusters.

## Evidence
Replay of trace set simparity-wire-aws-v1 (9 fixtures, 16 steps, 9 passed, 7 mismatched, score 56.2%) against the emulator booted from this checkout. All three clusters: service "bcm-recommended-actions", operation ListRecommendedActions, verdict "mismatch", stub_path empty, owned_by empty.

Cause 1 — fixture bcm-recommended-actions-filter-value-length-bounds, step task#1 (also task#2), expected 200 / actual 200:
  $headers.content-type: value_mismatch (expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1')
  Source of the override: services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/service.rs:469 builds `aws_smithy_schema_server::rpc::AwsJson11()` and :527-534 returns it from `override_protocol`; the module docs at :53-60 state the (contradicted) justification. The model's declared protocol: smithy_query(query="digest") on services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/smithy-model/com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions.json -> protocols: ["awsJson1_0"].

Cause 2 — fixture bcm-recommended-actions-filter-value-length-bounds, step task#3 (also task#4; and bcm-recommended-actions-validation-errors-aggregate task#2, task#3), expected 400 / actual 400:
  $.message: value_mismatch
    expected "1 validation error detected: Value at 'filter.actions.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*[\\S\\s]*.*]"
    got      "1 validation error detected: Value at 'filter.actions.1.member.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 1024"
  $.fieldList[0]: expected {'name': 'filter.actions.1.member.values', 'message': 'Value [redacted] failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*[\\S\\s]*.*]'}, got {'name': 'filter.actions.1.member.values.1.member', 'message': 'Value [redacted] failed to satisfy constraint: Member must have length less than or equal to 1024'}
  Where the element path and the single clause are produced: vendor/smithy-schema-server/src/constraints.rs — `path::element` at :86-89 appends "<1-based index>.member", and `Violation::requirement`/`Violation::message` at :140-186 render exactly one constraint per violation; the crate's own tests pin that shape (:2172-2181 expects path "names.2.member" with a single length clause). Model constraints: smithy_query(query="closure", operation="ListRecommendedActions") -> FilterValues.member -> FilterValue, length {min 1, max 1024}, pattern "[\\S\\s]*"; ValidationException httpError 400 with members message/reason/fieldList.

Cause 3 — fixture bcm-recommended-actions-next-token-length-bounds, step task#1, expected 400 / actual 400:
  $.message: value_mismatch (expected "Pagination token exception in operation 'ListRecommendedActions': decoding error; possible tampering detected", got "Pagination token exception in operation 'ListRecommendedActions': invalid payload wrapping schema 0")
  $headers.content-type: value_mismatch (expected 'application/x-amz-json-1.0', got 'application/x-amz-json-1.1')
  Where the wording comes from: services/service-com-amazonaws-bcmrecommendedactions-awsbillingandcostmanagementrecommendedactions/src/ops/list_recommended_actions.rs:883-895 (`pagination_token_exception`, which interpolates the schema number) and :909-926 (`payload_wrapping_schema`, which derives that number from the caller's own token bytes); it is raised from `parse_token` at :959-1006, reached from the handler at :1122-1125.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus against the emulator built from the checkout (trace set simparity-wire-aws-v1).

Cause 1: replay fixture bcm-recommended-actions-filter-value-length-bounds, step task#1 — a ListRecommendedActions call that is served successfully. Inspect the 200 response's Content-Type header: the emulator sends application/x-amz-json-1.1 where the recording (and the model's sole awsJson1_0 protocol trait) requires application/x-amz-json-1.0. Step task#2 of the same fixture shows it again.

Cause 2: replay fixture bcm-recommended-actions-filter-value-length-bounds, step task#3 — a ListRecommendedActions call whose filter.actions[i].values carries an element longer than FilterValue's modelled 1024-character maximum. The emulator answers 400 ValidationException, but $.message and $.fieldList[0].name name 'filter.actions.1.member.values.1.member' (the element) and state only 'Member must have length less than or equal to 1024', where AWS names the list member 'filter.actions.1.member.values' and states the element shape's whole constraint set as 'Member must satisfy constraint: [<max length>, <min length>, <pattern>]'. Steps task#4 of that fixture and task#2/task#3 of bcm-recommended-actions-validation-errors-aggregate reproduce the same rendering.

Cause 3: replay fixture bcm-recommended-actions-next-token-length-bounds, step task#1 — a ListRecommendedActions call presenting a nextToken this service did not mint (within the modelled 1..8192 length). The emulator answers 400 ValidationException whose message ends 'invalid payload wrapping schema <n>', with <n> decoded from the supplied token's leading base64 quantum, instead of the fixed "Pagination token exception in operation '<Operation>': decoding error; possible tampering detected". Present a different unusable token and <n> changes, confirming the sentence is a function of caller bytes.
