Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-transact-get-items-list-index-and-nested-projection
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-transact-get-items-list-index-and-nested-projection dynamodb-transact-get-items-top-level-vs-cancellation-error-class dynamodb-transact-get-items-no-matching-projection-item-presence dynamodb-transactional-operations
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*].Item
Issue-Key: dynamodb|TransactGetItems|2xx->2xx|$.Responses[*]
Issue-Commit: 357167b06545c43e56946cf3f62bdbaaf8f8fdca

# dynamodb TransactGetItems emits an empty Item member instead of an item-less ItemResponse

> _Note: this issue was identified against the code base at commit `357167b06545c43e56946cf3f62bdbaaf8f8fdca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactGetItems

## Description
TransactGetItems returns 200 with the right number of ItemResponse entries, but every entry always carries an `Item` member. When the requested item does not exist, or exists but the ProjectionExpression selects nothing from it, AWS returns an ItemResponse with NO `Item` member at all (an empty JSON object `{}` in the Responses array); the emulator returns `{"Item": {}}`. All four causes below are the same serialization fault observed through different request shapes, and each is a distinct replayed cluster that must be re-replayed to confirm the fix.

Cause 1 of 4: projection that resolves to nothing on an existing item (list-index and nested document paths).
AWS: Smithy model, dynamodb-20120810 — TransactGetItemsOutput.Responses targets ItemResponseList of ItemResponse; ItemResponse has exactly one OPTIONAL member, `Item` (AttributeMap). TransactGetItemsOutput.Responses documentation: "If a requested item could not be retrieved, the corresponding ItemResponse object is Null, or if the requested item has no projected attributes, the corresponding ItemResponse object is an empty Map." So when a Get's ProjectionExpression names only paths that are absent from the stored item (e.g. a list index past the end, or a nested path under a non-document attribute), the projected attribute set is empty, `Item` is left unset, and the serialized element is `{}`. Status 200, no error.
Emulator: serializes the ItemResponse with `Item` present and set to an empty map. Replay reports `$: value_mismatch (expected {'Responses': [{}]}, got {'Responses': [{'Item': {}}]})` at 200->200.
Why: a client distinguishes "item/projection produced nothing" from "item produced an empty attribute map" by testing whether `Item` is set (SDKs expose `item()` as present/absent, and many expose a `hasItem()`-style probe). The emulator makes the member always present, so code that branches on presence takes the found branch, then reads attributes out of an empty map — yielding silent nulls/defaults instead of the not-found path, and making an absent item indistinguishable from a present one.
Fix: the TransactGetItems response serializer / handler in the dynamodb service crate — build the ItemResponse with `Item` unset (omit the key) whenever the projected attribute map for that transact item is empty, instead of emitting an empty map. The ordering and count of Responses are already correct and must not change.
Traces: dynamodb-transact-get-items-list-index-and-nested-projection#task#7 (representative), plus clustered members dynamodb-transact-get-items-list-index-and-nested-projection#task#8 and dynamodb-transact-get-items-top-level-vs-cancellation-error-class#task#8.

Cause 2 of 4: single Get whose projection matches no attribute — `Item` must be absent on that one response.
AWS: same model members and same Responses documentation as Cause 1; expected wire body has `Responses[0]` with no `Item` key. Status 200.
Emulator: `$.Responses[0].Item: unexpected_present (expected None, got {})` at 200->200.
Why: same as Cause 1 — presence of `Item` is the only signal the client has for "nothing was projected / nothing was retrieved".
Fix: same serializer path as Cause 1; the omission must be decided per ItemResponse, not for the whole array.
Traces: dynamodb-transact-get-items-no-matching-projection-item-presence#task#5, plus clustered member #task#6.

Cause 3 of 4: multiple Gets in one transaction, several of which project nothing — `Item` must be absent on EACH such element independently.
AWS: same model and documentation; expected body has `Responses[0]` and `Responses[1]` both without an `Item` key, while any sibling that did project attributes keeps its `Item`. Status 200.
Emulator: `$.Responses[0].Item: unexpected_present (expected None, got {})` and `$.Responses[1].Item: unexpected_present (expected None, got {})` at 200->200.
Why: a client iterating Responses positionally to pair results with its TransactItems cannot tell which positions resolved to nothing, so every position looks retrieved.
Fix: same serializer path, applied element-wise over the whole Responses list.
Traces: dynamodb-transact-get-items-no-matching-projection-item-presence#task#7.

Cause 4 of 4: TransactGetItems against items written earlier in the same fixture — a response element that AWS serializes as the empty object `{}`.
AWS: same model and documentation; the expected element is exactly `{}`. Status 200.
Emulator: `$.Responses[0]: value_mismatch (expected {}, got {'Item': {}})` at 200->200.
Why: the whole element differs structurally, so strict response-shape comparison and presence checks both fail even though the transaction itself succeeded.
Fix: same serializer path as Cause 1.
Traces: dynamodb-transactional-operations#task#8, plus clustered member #task#10.

No open issue covers this: the open dynamodb issues 20261201T152322Z-dynamodb-validationexception-detail-text-diverges-wrong-reason-wording.md, 20261207T143430Z-dynamodb-validationexception-and-refusal-message-text-diverges-across.md, 20261203T221437Z-dynamodb-4-net-new-causes-request-validation-refusal.md and 20261202T041207Z-dynamodb-4-net-new-causes-an-index-bearing.md are about 400-class ValidationException wording and control-plane/capacity behavior, not the TransactGetItems 200 response shape.

## Evidence
All four clusters are 200->200 response-body mismatches on TransactGetItems; no status or error code is involved.

Cause 1 — fixture dynamodb-transact-get-items-list-index-and-nested-projection, step task#7 (cluster of 3 steps):
  expected body: {"Responses": [{}]}
  actual body:   {"Responses": [{"Item": {}}]}

Cause 2 — fixture dynamodb-transact-get-items-no-matching-projection-item-presence, step task#5 (cluster of 2 steps):
  $.Responses[0].Item: unexpected_present (expected None, got {})

Cause 3 — fixture dynamodb-transact-get-items-no-matching-projection-item-presence, step task#7:
  $.Responses[0].Item: unexpected_present (expected None, got {})
  $.Responses[1].Item: unexpected_present (expected None, got {})

Cause 4 — fixture dynamodb-transactional-operations, step task#8 (cluster of 2 steps):
  $.Responses[0]: value_mismatch (expected {}, got {"Item": {}})

Model evidence (services/service-com-amazonaws-dynamodb-dynamodb-20120810 Smithy model): ItemResponse = structure { Item: AttributeMap } with Item OPTIONAL (not @required, no @default); TransactGetItemsOutput.Responses: ItemResponseList (@length min 1 max 100) documented as "If a requested item could not be retrieved, the corresponding ItemResponse object is Null, or if the requested item has no projected attributes, the corresponding ItemResponse object is an empty Map." The requirement is therefore structural (member omitted), not a value: the emulator must not synthesize an empty AttributeMap for `Item`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus); trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture dynamodb-transact-get-items-list-index-and-nested-projection step task#7 — a TransactGetItems whose Get carries a ProjectionExpression naming a list index / nested document path that is absent from the stored item. Compare the response body against the recorded one: the emulator adds an `Item` key holding an empty map where the recording has a bare `{}`.
3. Cause 2: replay fixture dynamodb-transact-get-items-no-matching-projection-item-presence step task#5 — single Get whose projection matches no attribute; assert `Responses[0]` has no `Item` key.
4. Cause 3: replay the same fixture at step task#7 — two Gets that both project nothing; assert neither `Responses[0]` nor `Responses[1]` carries an `Item` key.
5. Cause 4: replay fixture dynamodb-transactional-operations step task#8 — assert `Responses[0]` serializes as exactly `{}`.
6. After the fix, re-replay all four fixture#step bindings above (plus their clustered members task#8 of the list-index fixture, dynamodb-transact-get-items-top-level-vs-cancellation-error-class#task#8, dynamodb-transact-get-items-no-matching-projection-item-presence#task#6 and dynamodb-transactional-operations#task#10) and confirm that responses that DO project attributes still carry their populated `Item` member.
