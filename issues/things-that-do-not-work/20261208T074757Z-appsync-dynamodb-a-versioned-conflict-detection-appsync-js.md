Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__dynamodb.versioned-put-metadata-pushes-item-over-size-limit-rejected
Issue-Key: appsync__dynamodb.versioned-put-metadata-pushes-item-over-size-limit-rejected|run#30|AssertionError|assert not roomy.get("errors"), f"a versioned put with {RESERVE} bytes to spare answered {roomy!r}"
Issue-Commit: e9687976ea31bc9e49d3f092e5ab9d515535e57f

# appsync__dynamodb: a versioned (conflict-detection) APPSYNC_JS put is refused by a bogus 262144-byte "this endpoint holds" cap — items well inside DynamoDB's 400 KB item limit are rejected instead of written

> _Note: this issue was identified against the code base at commit `e9687976ea31bc9e49d3f092e5ab9d515535e57f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutItem

## Description
One net-new root cause spanning the AppSync APPSYNC_JS DynamoDB helper and the versioned data source. Failing check: appsync__dynamodb.versioned-put-metadata-pushes-item-over-size-limit-rejected.

Cause 1 of 1: the emulator applies a 262,144-byte ceiling to the value an APPSYNC_JS resolver builds and refuses the request, instead of letting the put through to DynamoDB, which enforces its own 400 KB (409,600-byte) per-ITEM limit.

AWS: recorded behavior only for the resolver runtime — the AppSync GraphQL data plane and the APPSYNC_JS `put()` helper are not described by the appsync Smithy model (it models only the control plane), and DynamoDB's item-size rule is a service limit, not a modeled constraint on PutItem's members. The requirement, from the recording plus https://docs.aws.amazon.com/appsync/latest/devguide/versioned-data-sources.html: the size ceiling that applies to a DynamoDB put through AppSync is DynamoDB's item-size limit — 400 KB counted as attribute-name bytes plus attribute-value bytes for the whole item — and nothing else. A put whose item is comfortably under that limit (the recording leaves 600 bytes plus the key to spare, matching the guide's advice to reserve ~500 bytes plus the key size for the versioned metadata) MUST succeed: HTTP 200, no `errors` key at all, the mutation field resolving to the item with `_version` = 1, and the stored base-table item carrying `_version` = "1", a `_lastChangedAt` attribute, and the full payload attribute at the requested length. Only when the item plus the injected `_version`/`_lastChangedAt` metadata actually crosses DynamoDB's limit does AWS refuse, and then it refuses with DynamoDB's own error surfaced through the resolver: one GraphQL error whose `errorType` is the fixed `DynamoDB:DynamoDbException` and whose `message` is DynamoDB's fixed text `Item size has exceeded the maximum allowed size` followed by the origin suffix ` (Service: DynamoDb, Status Code: 400, Request ID: <id>)` — `DynamoDb`, `Status Code: 400` and the labels are fixed; only the request id is a per-run value — with the field nulled, nothing stored under that key, and no delta-sync entry for it. There is no 262,144-byte limit anywhere in this path: 262144 is not a DynamoDB or AppSync item/response bound (it is the SQS/SNS message-size number) and must not gate a put.

Emulator: a versioned put sized 600 bytes plus the key BELOW DynamoDB's 400 KB limit is refused. The POST answers HTTP 200 with the field nulled and one GraphQL error:
  {'path': ['pack'], 'message': 'This template built a value larger than this endpoint holds: 262144 bytes.', 'locations': [{'line': 1, 'column': 34, 'sourceName': None}]}
The error carries no `errorType`, its message is emulator-invented wording that AWS never emits for this class, and the cap it names (262144) is roughly 36% of the limit that actually applies. Because the refusal happens at the resolver/serializer boundary, the put never reaches the DynamoDB side at all, so no item and no delta-sync entry are written.

Why: a client doing exactly what AWS's versioned-data-sources guide recommends — sizing items against DynamoDB's 400 KB limit with a few hundred bytes reserved for `_version`/`_lastChangedAt` — has every write of a large-but-legal item rejected by the emulator. Writes that succeed in AWS fail here, so the application's data never lands, optimistic-concurrency versions are never established, and the delta-sync log stays empty. The client also cannot distinguish the real oversize case: when an item genuinely exceeds 400 KB, AWS hands back `DynamoDB:DynamoDbException` / "Item size has exceeded the maximum allowed size" / Status Code 400, which retry and fallback logic keys on; the emulator instead emits an untyped error with unrecognizable wording and a wrong byte count, so that logic never fires and operators are told the wrong limit.

Fix: the APPSYNC_JS resolver runtime's DynamoDB request serializer and its size validation — remove the 262,144-byte gate on the value a template builds for a DynamoDB request, and let the request be sized against DynamoDB's own 400 KB per-item rule (attribute names plus values, including the `_version`/`_lastChangedAt` attributes the versioned data source injects) in the DynamoDB put path. The over-limit refusal must then be surfaced as DynamoDB's error through the resolver's error mapping (errorType `DynamoDB:DynamoDbException`, DynamoDB's message text plus the `(Service: DynamoDb, Status Code: 400, Request ID: …)` origin suffix), with the field nulled, no item stored and no delta-sync row.

Traces: appsync__dynamodb.versioned-put-metadata-pushes-item-over-size-limit-rejected. The check fails on its first data-plane leg (the under-limit put that must succeed), so the later legs — `_version` = 1 in the answer and in the stored item, `_lastChangedAt` present, the genuine over-limit refusal's errorType/message/status, nothing stored for the refused key, and the delta-sync table recording only the stored put — were never reached and must be re-replayed after the fix. No open issue covers this: 20261206T094907Z-appsync-dynamodb-an-appsync-js-deleteitem-request-s.md is about `condition` blocks never being evaluated on DeleteItem, and 20261207T103159Z-appsync-dynamodb-the-batchwriteitem-over-25-requestitems-refusal.md is about BatchWriteItem's over-25 RequestItems wording; neither touches the resolver's value-size gate or the versioned put path.

## Evidence
Check appsync__dynamodb.versioned-put-metadata-pushes-item-over-size-limit-rejected, verdict mismatch.

Setup: two on-demand DynamoDB tables (a base table keyed on `id`, a delta-sync table keyed on `ds_pk`/`ds_sk`); an IAM role AppSync can assume with GetItem/PutItem/UpdateItem/DeleteItem/Query/Scan on both; an API_KEY GraphQL API with SDL `type Crate { id: ID! _version: Int _lastChangedAt: AWSTimestamp }` / `type Mutation { pack(id: ID!, fill: Int!): Crate }`; an AMAZON_DYNAMODB data source with dynamodbConfig.versioned = true and a deltaSyncConfig; an APPSYNC_JS (1.0.0) resolver on Mutation.pack with syncConfig {conflictDetection: VERSION, conflictHandler: OPTIMISTIC_CONCURRENCY} whose request() builds a single string attribute `cargo` of ctx.args.fill characters and returns put({key: {id}, item: {cargo}}).

Sizing: ITEM_LIMIT = 400*1024 = 409600. tight_fill = ITEM_LIMIT - 16 - (len("id") + len(id) + len("cargo")). A direct ddb.PutItem of `cargo` at tight_fill succeeded and was read back whole, proving the size is legal for DynamoDB. The failing leg then asks for tight_fill - 600, i.e. 600 bytes plus the key BELOW the limit — the headroom AWS's guide tells you to reserve for the versioned metadata.

  Expected (AWS): HTTP 200, no `errors` key; data.pack._version == 1; stored base-table item has _version = "1", a _lastChangedAt attribute, and cargo of length tight_fill-600.
  Actual (emulator): HTTP 200 with
    {'data': {'pack': None},
     'errors': [{'path': ['pack'],
                 'message': 'This template built a value larger than this endpoint holds: 262144 bytes.',
                 'locations': [{'line': 1, 'column': 34, 'sourceName': None}]}]}

Assertion raised:
  File "check_appsync__dynamodb_versioned_put_metadata_pushes_item_over_size_limit_rejected.py", line 232, in run
    assert not roomy.get("errors"), f"a versioned put with {RESERVE} bytes to spare answered {roomy!r}"
  AssertionError: a versioned put with 600 bytes to spare answered {'data': {'pack': None}, 'errors': [{'path': ['pack'], 'message': 'This template built a value larger than this endpoint holds: 262144 bytes.', ...}]}

Message breakdown: the emulator's entire sentence `This template built a value larger than this endpoint holds: <n> bytes.` is invented — AWS emits no such text for a DynamoDB put, and 262144 is not the limit that governs this path (DynamoDB's is 409600 bytes per item). For the genuinely-oversized case AWS's requirement is: errorType = `DynamoDB:DynamoDbException` (fixed); message = `Item size has exceeded the maximum allowed size` (fixed) + ` (Service: DynamoDb, Status Code: 400, Request ID: <request id>)` where `DynamoDb`, `400` and the labels are fixed and only the request id varies per run; `path` = the request document's field name (`pack` here).

## Steps to Reproduce
1. dynamodb.CreateTable(base, PAY_PER_REQUEST, HASH key `id` (S)); CreateTable(delta, HASH `ds_pk` (S) / RANGE `ds_sk` (S)); wait for both ACTIVE.
2. iam.CreateRole trusting appsync.amazonaws.com; PutRolePolicy allowing GetItem/PutItem/UpdateItem/DeleteItem/Query/Scan on both table ARNs.
3. appsync.CreateGraphqlApi(authenticationType="API_KEY"); CreateApiKey; StartSchemaCreation with
     schema { query: Query mutation: Mutation }
     type Crate { id: ID! _version: Int _lastChangedAt: AWSTimestamp }
     type Query { noop: String }
     type Mutation { pack(id: ID!, fill: Int!): Crate }
   poll GetSchemaCreationStatus to SUCCESS.
4. appsync.CreateDataSource(name="crates", type="AMAZON_DYNAMODB", serviceRoleArn=<role>, dynamodbConfig={tableName: base, awsRegion: <region>, versioned: true, deltaSyncConfig: {baseTableTTL: 0, deltaSyncTableName: delta, deltaSyncTableTTL: 30}}).
5. appsync.CreateResolver(typeName="Mutation", fieldName="pack", dataSourceName="crates", runtime={APPSYNC_JS, 1.0.0}, syncConfig={conflictDetection: VERSION, conflictHandler: OPTIMISTIC_CONCURRENCY}) with request() = `put({key: {id: ctx.args.id}, item: {cargo: <ctx.args.fill characters>}})` and response() re-raising ctx.error via util.error else returning ctx.result.
6. Compute tight_fill = 400*1024 - 16 - (len("id") + len(<id>) + len("cargo")). Direct dynamodb.PutItem of {id, cargo: "q"*tight_fill} into the base table and GetItem it back — it stores whole, so the size is legal for DynamoDB.
7. POST the API's GRAPHQL URI with x-api-key:
     mutation P($id: ID!, $n: Int!) { pack(id: $id, fill: $n) { id _version _lastChangedAt } }
   variables {"id": <fresh id>, "n": tight_fill - 600} — 600 bytes plus the key under the limit.
   Expected: 200, no `errors`, data.pack._version == 1, and the base-table item holding _version "1", a _lastChangedAt, and cargo of length tight_fill-600.
   Observed: data.pack = null and one error 'This template built a value larger than this endpoint holds: 262144 bytes.'; nothing stored.
8. Then POST the same mutation with n = tight_fill (the item that fit directly, which the injected _version/_lastChangedAt push over 400 KB) and confirm the refusal is DynamoDB's: exactly one error, errorType "DynamoDB:DynamoDbException", message "Item size has exceeded the maximum allowed size (Service: DynamoDb, Status Code: 400, Request ID: …)", data.pack null, nothing stored for that key.
9. Scan the delta table: it must record the stored put from step 7 and nothing for the refused put from step 8.
