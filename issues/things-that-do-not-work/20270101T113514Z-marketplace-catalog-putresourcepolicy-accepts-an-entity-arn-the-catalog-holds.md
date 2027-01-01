Issue-Source: trace-sweep-divergence
Issue-Trace: marketplace-catalog-resource-policy-error-lifecycle-v2
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: marketplace-catalog-resource-policy-error-lifecycle-v2
Issue-Shape-Id: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Key: marketplace-catalog|PutResourcePolicy|4xx->2xx|$
Issue-Key: marketplace-catalog|PutResourcePolicy|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: marketplace-catalog|PutResourcePolicy|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Trace-Services: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 2e11d9e0fa84f918be0ed81ea4fc3ff157243b44

# PutResourcePolicy accepts an entity ARN the catalog holds no record of, answering 200 instead of ResourceNotFoundException 404

> _Note: this issue was identified against the code base at commit `2e11d9e0fa84f918be0ed81ea4fc3ff157243b44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
Cause 1 of 1: PutResourcePolicy does not refuse a `ResourceArn` whose entity id names no entity of the catalog; it attaches the policy and answers an empty 200.

AWS: PutResourcePolicy "attaches a resource-based policy to an entity", and its `ResourceArn` is documented as "the Amazon Resource Name (ARN) of the entity resource you want to associate with a resource policy". When that entity does not exist the service refuses the call with its modeled `ResourceNotFoundException`. Smithy: `PutResourcePolicy` errors include `ResourceNotFoundException` (errorKind client, httpError 404, doc "The specified resource wasn't found. HTTP status code: 404"); `ResourceNotFoundException$Message` targets `ExceptionMessageContent` (@length 1..2048, @pattern `^(.)+$`). The recorded AWS response for this step is HTTP 404 with body `{"Message": "Requested entity '<entity-id>' does not exist."}` and an `x-amzn-errortype` header naming the shape. Message template: the fixed text is `Requested entity '` … `' does not exist.` and the single variable part is the entity id, taken from the request — the id segment of the submitted `ResourceArn` (the last `/`-separated segment of the ARN's resource portion). The recording's `prod-b2c3d4e5f6g7h` is that request's value filling the template, not part of it. This is the same sentence the crate already emits from `entity_missing_message` / `policy_resource_not_found` for other missing-entity surfaces, so the wording is not in question — only whether the refusal is reached.

Emulator: the step replays as HTTP 200 with an EMPTY body and NO `x-amzn-errortype` header, i.e. the policy was stored against an entity that does not exist. The cause is deliberate in the state layer: `ComAmazonawsMarketplacecatalogAwsmpseymourState::policy_key_for` returns `Some(policy_key)` for ANY ARN whose resource kind is `Entity` with a known entity type, refusing only a non-entity resource kind or an id the store holds under a *different* kind/type (`contradicts_record`). An entity id the catalog simply has no record of is treated as an existing entity of this account's catalog, so the handler's `ResourceNotFoundException` branch is never taken and `store_resource_policy` runs.

Why: a client that relies on AWS's behavior loses the only signal that its target entity is absent. Instead of a 404 it reads a success, so a typo'd or stale entity id looks like a completed policy attachment; the policy is silently written under an id nothing will ever read it back for, and an error-handling path keyed on `ResourceNotFoundException` (retry against a corrected id, surface "entity does not exist" to the user, abort a provisioning step) is never exercised. Any SDK or IaC flow that distinguishes "attached" from "no such entity" cannot do so against this emulator.

Fix: the resource-existence decision behind the resource-policy surface — `policy_key_for` in `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs`, which the `PutResourcePolicy` handler consults before storing. It must also return `None` (driving `policy_resource_not_found` -> `ResourceNotFoundException`) when the entity id the ARN names is not a record the catalog holds, rather than only when a record of another kind contradicts it. `GetResourcePolicy` and `DeleteResourcePolicy` consult the same predicate, so the existence rule belongs in that one place and not in the individual handlers.

Traces: marketplace-catalog-resource-policy-error-lifecycle-v2#task#2 (PutResourcePolicy, expected 404 ResourceNotFoundException, got 200 empty body).

## Evidence
Replayed step `marketplace-catalog-resource-policy-error-lifecycle-v2#task#2`, operation `PutResourcePolicy`, verdict `mismatch`:

  status: expected 404, got 200
  $: empty_body (expected {'Message': "Requested entity 'prod-b2c3d4e5f6g7h' does not exist."}, got {})
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Expected (AWS): HTTP 404, error shape `ResourceNotFoundException`, `x-amzn-errortype` header present, body `{"Message": "Requested entity '<id-from-request-ResourceArn>' does not exist."}` — fixed text `Requested entity '` / `' does not exist.`, variable part the entity id segment of the submitted ARN.

Actual (emulator): HTTP 200, empty JSON body `{}`, no `x-amzn-errortype` header — the modeled 404 is never produced and the policy is stored.

Model citations: `smithy_query(query="operation", operation="PutResourcePolicy")` -> errors include `{"shape": "ResourceNotFoundException", "errorKind": "client", "httpError": 404}`; `smithy_query(query="shape", shape="ResourceNotFoundException")` -> `{"httpError": 404, "members": {"Message": {"target": "ExceptionMessageContent", "length": {"min": 1, "max": 2048}, "pattern": "^(.)+$"}}, "doc": "The specified resource wasn't found. HTTP status code: 404"}`.

Code evidence: `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/put_resource_policy.rs:194-199` takes the `ResourceNotFoundException` branch only when `store.policy_key_for(&resource)` is `None`; `services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state.rs:2646-2657` (`policy_key_for`) returns `resource.policy_key()` for any well-typed `CatalogResource::Entity` that does not `contradicts_record`, and its doc comment at lines 2637-2645 states the intent that "absence from them is not evidence that an ARN names no resource" — which is the behavior the recorded AWS answer contradicts. The refusal payload it would have produced already exists and is correctly worded: `state.rs:4540-4542` (`policy_resource_not_found`) -> `state.rs:4474-4478` / `4497-4499` (`entity_not_found` / `entity_missing_message`, `Requested entity '<id>' does not exist.`).

No open marketplace-catalog issue covers this: the five open ones concern StartChangeSet id minting, a `\w` re-spelling in `is_resource_arn`, ValidationExceptionFieldList population, AssessmentRecord provenance and DescribeChangeSet's ChangeSummary$Entity$Identifier. The divergence reported no `owned_by` and no `stub_path`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `marketplace-catalog-resource-policy-error-lifecycle-v2`, step `task#2`.
2. That step sends `POST /PutResourcePolicy` with a syntactically valid `ResourceArn` in this service's namespace whose resource portion names an entity type the catalog has and an entity id the catalog holds NO record of (the recording uses `prod-b2c3d4e5f6g7h`), plus a valid IAM resource-policy JSON document in `Policy`.
3. Observe the response: HTTP 200 with an empty JSON body and no `x-amzn-errortype` header.
4. Expected against AWS: HTTP 404 with `x-amzn-errortype` naming `ResourceNotFoundException` and body `{"Message": "Requested entity '<the entity id from the request's ResourceArn>' does not exist."}`.
5. Root cause: `state.rs` `policy_key_for` returns `Some` for an entity-typed ARN whose id is merely absent from the store, so `put_resource_policy.rs`'s `ResourceNotFoundException` branch is unreachable for an unknown entity and `store_resource_policy` runs instead.
6. Confirm the fix by re-replaying `marketplace-catalog-resource-policy-error-lifecycle-v2#task#2`; the same predicate backs `GetResourcePolicy` and `DeleteResourcePolicy`, so re-replay the rest of that fixture's lifecycle steps to confirm they still pass.
