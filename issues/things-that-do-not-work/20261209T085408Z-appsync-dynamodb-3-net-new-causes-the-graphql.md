Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__dynamodb.appsync-js-transact-write-item-over-400kb-rejected-writes-neither-item appsync__dynamodb.appsync-vtl-transact-write-untyped-condition-value-rejected-writes-neither-item appsync__dynamodb.vtl-query-all-attributes-on-keys-only-gsi-rejected
Issue-Key: appsync__dynamodb.appsync-js-transact-write-item-over-400kb-rejected-writes-neither-item|_graphql#25|AssertionError|assert resp.status_code == 200, f"GraphQL answered HTTP {resp.status_code}: {resp.text[:300]!r}"
Issue-Key: appsync__dynamodb.appsync-vtl-transact-write-untyped-condition-value-rejected-writes-neither-item|run#35|AssertionError|assert seen == expected, f"the refusal was {seen!r}, expected {expected!r}"
Issue-Key: appsync__dynamodb.vtl-query-all-attributes-on-keys-only-gsi-rejected|run#26|Timeout|time.sleep(pause)
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# appsync__dynamodb: 3 net-new causes — the GraphQL endpoint refuses a ~400 KB request with HTTP 413, a VTL TransactWriteItems type error names the wrong template path, and the keys-only-GSI Select ladder reaches no verdict

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TransactWriteItems

## Description
THIS BUNDLE CONTAINS 3 CAUSES.

Three independent defects on the AppSync GraphQL data path reached through DynamoDB resolvers. They share the service token `appsync__dynamodb` (the suite heading all three failing checks are listed under) and are bundled for that reason only — each must be closed on its own.

Cause 1 of 3: the served GraphQL endpoint refuses a request body of a few hundred kilobytes with HTTP 413 instead of executing it.
AWS: recorded behavior only for the status — the AppSync GraphQL endpoint accepts the POST and answers HTTP 200; any size refusal that applies to the payload is AppSync's documented 1 MB maximum request payload, and the body in this scenario is a single GraphQL variable holding a blob sized so that the DynamoDB item {pk, blob} is exactly 400 KB (DynamoDB's item-size limit, counted as attribute name plus value bytes), i.e. roughly 0.4 MB of request body — comfortably inside that 1 MB. For that legal request the resolver runs and the TransactWriteItems commits: HTTP 200, `data.stash == ["lid-a", "box-a"]`, both items readable. Only ONE BYTE MORE of blob is refused, and even then AWS still answers HTTP 200 with a GraphQL error carrying errorType `DynamoDB:DynamoDbException` and message `Item size has exceeded the maximum allowed size (Service: DynamoDb, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: 1)` at path ["stash"], with `data.stash` null and neither item written. Fixed text of that message: `Item size has exceeded the maximum allowed size`, the framing `(Service: DynamoDb, Status Code: 400, Request ID: ` + `)` and ` (SDK Attempt Count: 1)`; the only variable part is the DynamoDB request id, which is a per-run value and not part of the requirement.
Emulator: the request never reaches the resolver. The 400 KB (at-the-limit, legal) mutation is answered `HTTP 413` with body `{"errors":[{"errorType":"BadRequestException","message":"This request is larger than this endpoint accepts."}]}`. Because the legal neighbour is refused, the one-byte-over leg of the scenario is never reached at all.
Why: a client cannot write any item approaching DynamoDB's 400 KB limit through an AppSync resolver. Large-document mutations fail at the transport with a non-GraphQL status, so SDK/Apollo-style clients see a transport error rather than the GraphQL `errors` array they are built to read, and no retry or size-reduction logic driven by `DynamoDB:DynamoDbException` can ever be exercised. It also masks the real 400 KB boundary: the emulator refuses legal and illegal payloads with the same wrong answer.
Fix: the request-size limit applied by the AppSync GraphQL endpoint's HTTP front end (the body-size guard in the appsync data-plane/GraphQL request handler) — raise it to AppSync's payload limit so a ~400 KB body is executed, and let item-size enforcement happen where it belongs, in the DynamoDB TransactWriteItems path, surfacing as a 200 response with a GraphQL error.
Traces (failing check id): appsync__dynamodb.appsync-js-transact-write-item-over-400kb-rejected-writes-neither-item.

Cause 2 of 3: a VTL TransactWriteItems mapping-template type error names the attribute path relative to the single item instead of the full request path through `transactItems[<index>]`.
AWS: recorded behavior only (VTL mapping-template validation is not modeled in Smithy). A TransactWriteItems request template whose SECOND transact item binds a condition expression value as a bare number (not a DynamoDB-typed `{"N": ...}` object) is refused with errorType `MappingTemplate` and message `Expected JSON object for attribute value '$[transactItems][1][condition][expressionValues][:cap]' but got 'NUMBER' instead.` at path ["stackBare"], and neither item is written. Fixed text: `Expected JSON object for attribute value '`, `' but got '` and `' instead.`. Variable parts, all taken from the request: the bracketed template path of the offending value — which MUST include the `[transactItems][<zero-based index of the offending item>]` prefix identifying WHICH transact item it is in — the member name of the value (`:cap` here is the expression-value key the template used), and the JSON type actually supplied (`NUMBER`).
Emulator: same errorType and same GraphQL path, same fixed text, but the path is truncated to the item-local form: `Expected JSON object for attribute value '$[condition][expressionValues][:cap]' but got 'NUMBER' instead.` — the `[transactItems][1]` prefix is dropped.
Why: in a transaction with several items the message is the only thing that says which item is malformed. With the prefix dropped, every item produces an identical message, so a developer (or a template-generating tool parsing the path) cannot locate the fault and must bisect the transaction by hand; two different items with the same expression-value key are indistinguishable.
Fix: the VTL TransactWriteItems request-template validator in the appsync resolver/mapping-template component — carry the enclosing request path (`$[transactItems][<i>]`) into the per-item attribute-value type check rather than validating each transact item against a fresh root path.
Traces (failing check id): appsync__dynamodb.appsync-vtl-transact-write-untyped-condition-value-rejected-writes-neither-item.

Cause 3 of 3: the keys-only-GSI Select ladder never reaches a verdict — the resolver path stalls until the check's 60 s cap.
AWS: recorded behavior only for the AppSync framing; the DynamoDB rule is modeled behavior. A VTL Query resolver reading a KEYS_ONLY global secondary index with `select: ALL_PROJECTED_ATTRIBUTES` answers HTTP 200 with the projected key attributes only — each lap carries its `rider` and `course` and a null `time`, because the index does not project `time`. The same resolver with `select: ALL_ATTRIBUTES` is refused, because a global secondary index cannot fetch from its table: HTTP 200 with exactly one GraphQL error, errorType `DynamoDB:DynamoDbException`, and (after AppSync's SDK framing `(Service: ...)` / `(SDK Attempt Count: N)` is stripped) message `One or more parameter values were invalid: Select type ALL_ATTRIBUTES is not supported for global secondary index <indexName> because its projection type is not ALL`, with `data.board` null and the table still holding every non-projected attribute. Fixed text: `One or more parameter values were invalid: Select type `, ` is not supported for global secondary index ` and ` because its projection type is not ALL`; variable parts are the Select value from the request (`ALL_ATTRIBUTES`) and the index name from the request.
Emulator: no verdict. The check is killed by `Check timed out after 60.0s`. Hypothesis: the stall is in the ALL_PROJECTED_ATTRIBUTES control that precedes the refusal — that leg is retried up to 10 times with exponential backoff (1,2,4,8,16,16,... s, ~95 s in total) until the index query returns BOTH riders with `time` absent, so the check exhausts its cap whenever the keys-only index query never settles on exactly that keys-only shape (an index that never fills, or one that returns the un-projected `time` attribute as well). The alternative stall — the ALL_ATTRIBUTES refusal not being produced — cannot be reached before the cap and so cannot be distinguished from the replay output alone. Neither the model nor the recording states which, so the diagnosis is marked as a hypothesis; what IS established is that the emulator does not serve this ladder to a verdict within the cap, while real AWS answers both legs in a handful of calls.
Why: a client reading a KEYS_ONLY index through AppSync either never gets its keys-only page or is silently handed attributes the index does not project, and the refusal that is supposed to stop an ALL_ATTRIBUTES read of a non-ALL index never arrives — so an application that would be refused in AWS appears to work (or hangs) here.
Fix: the DynamoDB Query path's index-projection handling (projection filtering for KEYS_ONLY/INCLUDE global secondary indexes, plus the Select-vs-projection validation that must refuse ALL_ATTRIBUTES on a non-ALL index) and, if the stall is on the AppSync side, the appsync VTL Query resolver's `index`/`select` plumbing. Start by running the two legs directly as described under Steps to Reproduce to see which side stalls.
Traces (failing check id): appsync__dynamodb.vtl-query-all-attributes-on-keys-only-gsi-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 2500/2617 passed; 117 failures, of which 87 are marked OWNED by an existing open issue. The three failures grounding this bundle are all listed under the `### appsync__dynamodb` heading and carry no owner.

Cause 1 — GraphQL request-size refusal.
  check appsync__dynamodb.appsync-js-transact-write-item-over-400kb-rejected-writes-neither-item
  Setup: PAY_PER_REQUEST table keyed pk (S); IAM role trusted by appsync.amazonaws.com with dynamodb:PutItem on the table; AWS_IAM GraphQL API with an APPSYNC_JS resolver on Mutation.stash issuing TransactWriteItems with two PutItems — one small item, one holding the mutation's `blob` argument.
  Request: POST <graphql uri>, SigV4-signed for appsync, body {"query": "mutation S($s: ID!, $l: ID!, $b: String!) { stash(small: $s, large: $l, blob: $b) }", "variables": {...}} where blob is sized so the stored item is EXACTLY 400 KB.
    expected: HTTP 200, no `errors`, data.stash == ["lid-a","box-a"], both items readable with ConsistentRead
    actual:   HTTP 413, body {"errors":[{"errorType":"BadRequestException","message":"This request is larger than this endpoint accepts."}]}
    AssertionError: GraphQL answered HTTP 413: '{"errors":[{"errorType":"BadRequestException","message":"This request is larger than this endpoint accepts."}]}'
  The one-byte-over leg (expected: HTTP 200 + single GraphQL error DynamoDB:DynamoDbException "Item size has exceeded the maximum allowed size (Service: DynamoDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: 1)" at path ["stash"], data.stash null, neither item written) was never reached and is not claimed either way.

Cause 2 — VTL TransactWriteItems error path.
  check appsync__dynamodb.appsync-vtl-transact-write-untyped-condition-value-rejected-writes-neither-item
  Request template: TransactWriteItems (version 2018-05-29) with two items; item[1] carries a condition whose expressionValues[":cap"] is a bare number instead of $util.dynamodb.toDynamoDBJson(...).
    expected: ('MappingTemplate', "Expected JSON object for attribute value '$[transactItems][1][condition][expressionValues][:cap]' but got 'NUMBER' instead.", ['stackBare'])
    actual:   ('MappingTemplate', "Expected JSON object for attribute value '$[condition][expressionValues][:cap]' but got 'NUMBER' instead.", ['stackBare'])
    AssertionError: the refusal was ('MappingTemplate', "Expected JSON object for attribute value '$[condition][expressionValues][:cap]' but got 'NUMBER' instead.", ['stackBare']), expected ('MappingTemplate', "Expected JSON object for attribute value '$[transactItems][1][condition][expressionValues][:cap]' but got 'NUMBER' instead.", ['stackBare'])
  errorType, GraphQL path and the fixed sentence already match; only the bracketed template path diverges (the `[transactItems][1]` prefix is missing).

Cause 3 — keys-only GSI Select ladder.
  check appsync__dynamodb.vtl-query-all-attributes-on-keys-only-gsi-rejected
  Setup: table keyed rider (S) with a KEYS_ONLY GSI `byCourse` keyed course (S); two items each with rider, course and a non-projected `time`; role granted dynamodb:Query on <tableArn>/index/byCourse only; VTL Query resolver with "index": "byCourse" and "select" taken from the caller.
    expected leg 1: ALL_PROJECTED_ATTRIBUTES -> HTTP 200, no errors, both laps with rider+course set and time null
    expected leg 2: ALL_ATTRIBUTES -> HTTP 200 with one error, errorType DynamoDB:DynamoDbException, message (SDK framing stripped) "One or more parameter values were invalid: Select type ALL_ATTRIBUTES is not supported for global secondary index byCourse because its projection type is not ALL", data.board null, table still holding both time values
    actual: no verdict — `Check timed out after 60.0s`. Leg 1 is retried 10 times with backoff totalling ~95 s, so a leg-1 shape that never matches consumes the whole cap.

Model evidence (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): DynamoDB's 400 KB item limit and the Select-vs-projection rule are the DynamoDB-side requirements the two TransactWriteItems/Query causes ride on; the AppSync-side framing (errorType strings, mapping-template message text, GraphQL error paths) is recorded behavior only — it is not expressed in either service's Smithy model.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). All three checks are under the `### appsync__dynamodb` heading.

Cause 1 — GraphQL request-size refusal (check appsync__dynamodb.appsync-js-transact-write-item-over-400kb-rejected-writes-neither-item):
1. CreateTable, PAY_PER_REQUEST, key pk (S); wait ACTIVE.
2. CreateRole trusted by appsync.amazonaws.com, inline policy allowing dynamodb:PutItem on the table ARN.
3. CreateGraphqlApi authenticationType=AWS_IAM; StartSchemaCreation with `schema { query: Query mutation: Mutation } type Query { health: String } type Mutation { stash(small: ID!, large: ID!, blob: String!): [ID] }`; poll GetSchemaCreationStatus to SUCCESS.
4. CreateDataSource type=AMAZON_DYNAMODB on the table with that service role; CreateResolver on Mutation.stash, runtime APPSYNC_JS 1.0.0, whose request() returns a TransactWriteItems with two PutItems — one small, one storing the `blob` argument.
5. POST the mutation to the API's GRAPHQL uri, SigV4-signed for `appsync`, with blob length = 400*1024 - len("pk") - len(pk value) - len("blob") so the stored item is exactly 400 KB. Assert HTTP 200, no `errors`, data.stash == [the two pks], and both items readable with ConsistentRead. The emulator answers HTTP 413 BadRequestException "This request is larger than this endpoint accepts."
6. Repeat with blob one byte longer. Assert HTTP 200 with exactly one GraphQL error: errorType "DynamoDB:DynamoDbException", message "Item size has exceeded the maximum allowed size (Service: DynamoDb, Status Code: 400, Request ID: <id>) (SDK Attempt Count: 1)", path ["stash"], data.stash null, and NEITHER item written.

Cause 2 — VTL TransactWriteItems template path (check appsync__dynamodb.appsync-vtl-transact-write-untyped-condition-value-rejected-writes-neither-item):
7. On a table with the same shape, create a VTL (non-JS) resolver whose request template is a TransactWriteItems with two items, where item index 1 carries "condition": {"expressionValues": {":cap": <bare number>}} instead of a DynamoDB-typed object.
8. Invoke the field. Assert errorType "MappingTemplate" and message "Expected JSON object for attribute value '$[transactItems][1][condition][expressionValues][:cap]' but got 'NUMBER' instead." — the path must carry the transactItems index of the offending item. Assert neither item was written.
9. Regression guard: put the same fault in item index 0 and assert the path reads `$[transactItems][0]...`, so the index is genuinely derived and not hard-coded.

Cause 3 — keys-only GSI Select ladder (check appsync__dynamodb.vtl-query-all-attributes-on-keys-only-gsi-rejected):
10. CreateTable keyed rider (S) with GSI `byCourse` keyed course (S), Projection KEYS_ONLY, PAY_PER_REQUEST; wait ACTIVE; PutItem two items each carrying rider, course and `time` (N).
11. Create an AWS_IAM API with a VTL Query resolver using "index": "byCourse" and "select" from the caller; data source role granted dynamodb:Query on <tableArn>/index/byCourse only.
12. Query with select=ALL_PROJECTED_ATTRIBUTES. Assert HTTP 200, no errors, and both laps returned with rider and course set and `time` NULL (the index must not project it). Do this directly, without the suite's retry loop, to see whether this leg is the one that stalls.
13. Query with select=ALL_ATTRIBUTES. Assert HTTP 200 with exactly one error: errorType "DynamoDB:DynamoDbException" and, with AppSync's trailing "(Service: ...)" / "(SDK Attempt Count: N)" framing stripped, message "One or more parameter values were invalid: Select type ALL_ATTRIBUTES is not supported for global secondary index byCourse because its projection type is not ALL"; data.board null.
14. Scan the table with ConsistentRead and assert both `time` values are still stored.
15. Also exercise the same two Selects straight against DynamoDB Query (no AppSync) on a KEYS_ONLY index, to localise the stall to the DynamoDB index path or to the AppSync resolver.

16. All three causes must pass before closing.
