Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync.js-extensions-sixth-invalidate-subscriptions-call-rejected
Issue-Shape-Id: com.amazonaws.appsync#AWSDeepdishControlPlaneService
Issue-Key: appsync.js-extensions-sixth-invalidate-subscriptions-call-rejected|run#14|AssertionError|assert over.get("data") == {"revoke": None}, f"six calls still resolved the field: {over!r}"
Issue-Commit: e9687976ea31bc9e49d3f092e5ab9d515535e57f

# AppSync APPSYNC_JS: the 5-per-request extensions.invalidateSubscriptions cap is not enforced — a sixth call resolves the field instead of nulling it with "Only 5 subscription invalidations are allowed per request."

> _Note: this issue was identified against the code base at commit `e9687976ea31bc9e49d3f092e5ab9d515535e57f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GraphQL

## Description
One net-new root cause in the AppSync GraphQL data plane (APPSYNC_JS resolver runtime).

Cause 1 of 1: a mutation response handler that calls extensions.invalidateSubscriptions() more than five times in one request is not refused. Failing check: appsync.js-extensions-sixth-invalidate-subscriptions-call-rejected.

AWS: recorded behavior only — the AppSync GraphQL data plane is not described by the service's Smithy model (the appsync Smithy model covers the control plane; there is no modeled operation, member or error for the resolver runtime), so the requirement comes from the recording and from AWS's documented rule at https://docs.aws.amazon.com/appsync/latest/devguide/extensions-js.html. A response handler may make up to five UNIQUE extensions.invalidateSubscriptions calls per request (uniqueness is per subscriptionField+payload). Up through the fifth call the field resolves normally and the response body carries no `errors` key at all. On the sixth unique call AWS still answers the POST with HTTP 200, but the field is nulled and exactly one GraphQL error is added:
  - data: the mutation field's value is null (the recording shows {"revoke": null} for a field named `revoke`), i.e. the selected field name from the request document with a null value;
  - errors: exactly one entry, whose `errorType` is absent/null (this error class carries no errorType), whose `message` is the fixed text `Only 5 subscription invalidations are allowed per request.` with NO variable part — the literal 5 is the service limit, not a value from the request — and whose `path` is the field's response path (the recording's `["revoke"]` is the request's field name, the variable part).
The refusal is per-request and not sticky: a following request that makes only five calls must resolve the field normally again.

Emulator: the sixth-call request is served as a complete success. The response body is {"data": {"revoke": "six"}} — the resolver's return value is handed back, `data.revoke` is non-null, and no `errors` array is produced at all. No per-request invalidation counter exists, so the cap is never reached and no error is ever synthesized.

Why: a client that relies on AWS's cap sees the opposite outcome. Code paths that exist specifically to handle the partial-failure shape (field null + one error with that message) are dead against the emulator, so a fan-out bug that would be caught in AWS as a hard field error passes silently in the emulator and the client believes all invalidations were delivered. Conversely, any test asserting the documented ceiling cannot pass, and clients cannot discover the ceiling at all until they run against real AWS.

Fix: the APPSYNC_JS resolver runtime's implementation of the `extensions` module — specifically the request-scoped bookkeeping behind extensions.invalidateSubscriptions. It needs a per-request set of unique (subscriptionField, payload) invalidations; on the attempt that would make the set's sixth distinct entry, abort the field's resolution, serialize the field as null in `data`, and append one GraphQL error carrying no errorType, the fixed message above, and the field's response path. The counter must be reset per request so a later five-call request succeeds.

Traces: appsync.js-extensions-sixth-invalidate-subscriptions-call-rejected. The check first proves the at-limit leg (five calls, no `errors`) passes, then fails on the over-limit leg; the subsequent assertions on the error's errorType/message/path and on the five-calls-again recovery leg were never reached, so they must also be re-replayed after the fix. No open issue covers this: the nearest appsync issues (20261029T174359Z-appsync-control-plane-error-semantics-not-found-bad.md, 20261108T213015Z-appsync-2-net-new-causes-updatetype-is-an.md) are control-plane error-code findings and do not touch the resolver runtime's extensions module.

## Evidence
Check appsync.js-extensions-sixth-invalidate-subscriptions-call-rejected, verdict mismatch.

Setup: API_KEY GraphQL API, SDL with `Mutation { revoke(slots: [Int!]!, tag: String!): String }` and `Subscription { onRevoke: String @aws_subscribe(mutations: ["revoke"]) }`, a NONE data source, and an APPSYNC_JS (1.0.0) unit resolver on Mutation.revoke whose response handler loops over ctx.args.slots calling extensions.invalidateSubscriptions({subscriptionField: 'onRevoke', payload: {slot}}) — one unique invalidation per slot — and returns ctx.args.tag.

Leg 1 (at the limit, slots = 0..4, tag "five"): passed — HTTP 200, no `errors`.

Leg 2 (over the limit, slots = 0..5 = six unique invalidations, tag "six"):
  Expected (AWS): HTTP 200 with
    data   = {"revoke": null}
    errors = [ { errorType: <absent>, message: "Only 5 subscription invalidations are allowed per request.", path: ["revoke"] } ]   (exactly one entry)
  Actual (emulator): HTTP 200 with
    {'data': {'revoke': 'six'}}
    — no `errors` key.

Assertion raised:
  File "check_appsync_js_extensions_sixth_invalidate_subscriptions_call_rejected.py", line 140, in run
    assert over.get("data") == {"revoke": None}, f"six calls still resolved the field: {over!r}"
  AssertionError: six calls still resolved the field: {'data': {'revoke': 'six'}}

Message breakdown: `Only 5 subscription invalidations are allowed per request.` is entirely fixed text (the 5 is the service ceiling). The only variable part of the error is `path`, which is the request document's field name (`revoke` in this recording). `errorType` is absent for this class.

## Steps to Reproduce
1. appsync.CreateGraphqlApi(authenticationType="API_KEY"); CreateApiKey.
2. StartSchemaCreation with SDL:
     type Query { ping: String }
     type Mutation { revoke(slots: [Int!]!, tag: String!): String }
     type Subscription { onRevoke: String @aws_subscribe(mutations: ["revoke"]) }
     schema { query: Query mutation: Mutation subscription: Subscription }
   Poll GetSchemaCreationStatus until SUCCESS.
3. CreateDataSource(name="passthrough", type="NONE").
4. CreateResolver(typeName="Mutation", fieldName="revoke", dataSourceName="passthrough", runtime={APPSYNC_JS, 1.0.0}) with code whose request() returns {payload: null} and whose response() loops `for (const slot of ctx.args.slots) extensions.invalidateSubscriptions({subscriptionField: 'onRevoke', payload: {slot}})` then returns ctx.args.tag.
5. POST the API's GRAPHQL URI with x-api-key and
     mutation R($slots: [Int!]!, $tag: String!) { revoke(slots: $slots, tag: $tag) }
   variables {"slots": [0,1,2,3,4], "tag": "five"} — observe a clean 200 with no `errors` (this leg already passes).
6. Repeat with variables {"slots": [0,1,2,3,4,5], "tag": "six"} (six unique invalidations).
   Expected: data = {"revoke": null} and exactly one error, message "Only 5 subscription invalidations are allowed per request.", path ["revoke"], no errorType.
   Observed: data = {"revoke": "six"} and no `errors` key.
7. Repeat step 5 with tag "five-again" and confirm the field resolves normally — the cap must be per-request, not sticky.
