Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-index-schema-create-update-delete
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-index-schema-create-update-delete
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|GetIndex|2xx->2xx|$.indexSchema.catalog-books
Issue-Key: aoss|CreateIndex|4xx->2xx|$
Issue-Key: aoss|CreateIndex|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: b2f6d19b21fb210e582f413517a62298cdc09e2c

# CreateIndex accepts a duplicate index and GetIndex omits the index-metadata envelope

> _Note: this issue was identified against the code base at commit `b2f6d19b21fb210e582f413517a62298cdc09e2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
The emulator's index store treats an index schema as an opaque blob it echoes back, and treats a repeated create of a name it already holds as a successful no-op. AWS does neither: it renders the stored index as an OpenSearch index-metadata envelope keyed by the index name, and it refuses a create against a name that already exists. Both causes come from the same place — the index record and the two handlers that write and read it.

Cause 1 of 2: GetIndex returns the caller's submitted document instead of the index-metadata envelope.
AWS: recorded behavior only — Smithy: GetIndex output member `indexSchema` targets `IndexSchema`, which is a @document, so the model fixes no structure; the recording is the contract. A GetIndex of an existing index answers HTTP 200 with `indexSchema` set to the OpenSearch index-metadata envelope KEYED BY THE INDEX NAME: `{"<indexName>": {"settings": {"index": {"creation_date": <string>, "number_of_shards": "<n>", "number_of_replicas": "<n>", "uuid": <string>, "version": {"created": "<n>"}, "provided_name": "<indexName>"}}, "mappings": {"properties": {...as created/updated...}}, "aliases": {}}}`. The structure, the index-name key, `provided_name` = the requested index name, the string-typed settings values and the always-present `aliases` object are the requirement; `creation_date`, `uuid` and `version.created` are server-generated per run (the fixture asserts them as shaped-not-asserted only).
Emulator: answers 200, but `indexSchema` is the document the caller handed CreateIndex/UpdateIndex, verbatim — `services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/get_index.rs:192-196` returns `index_schema: index.index_schema.clone()`. There is therefore no `<indexName>` key at all: the replay reports `$.indexSchema.catalog-books: missing (expected {settings/mappings/aliases...}, got None)`, and the same miss repeats after UpdateIndex.
Why: a client reads index settings and mappings out of the index-name key, exactly as it would from the OpenSearch `GET /<index>` response — number of shards/replicas, the provided name, the mapping properties. Against this emulator every such read sees `undefined`, and nothing server-derived (shards, replicas, creation date, uuid) is ever reported, so a caller cannot tell a created index's effective settings.
Fix: GetIndex's output rendering plus the stored index record it renders from (`src/ops/get_index.rs` and the schema the create/update path keeps in `crate::state` / `crate::state::index_schema`): store or derive the envelope — index-name key, `settings.index` with the server-filled values, `mappings`, `aliases` — instead of echoing the submitted document.
Traces: opensearchserverless-index-schema-create-update-delete#task#7 and #task#10 (same cluster, GetIndex before and after the update).

Cause 2 of 2: a repeated CreateIndex for an existing index name answers 200 instead of ConflictException.
AWS: recorded behavior only for the status/code pairing — Smithy: CreateIndex is @idempotent and declares ConflictException (httpError 409), ResourceNotFoundException (404) and ValidationException (400); the recording shows the conflict answered with HTTP 400 and body `{"__type": "com.amazon.aoss#ConflictException", "message": "Index [catalog-books] already exists"}`. So a CreateIndex naming an index that already exists in the collection is REFUSED, even when the submitted `indexSchema` is identical to the stored one — the @idempotent trait does not make a second create succeed. Message template: the fixed text "Index [" + the `indexName` from the request + "] already exists".
Emulator: answers HTTP 200 with an empty body. `src/ops/create_index.rs:204-211` short-circuits a repeat whose schema equals the stored one to `Ok(CreateIndexOutput {})`, and only a repeat with a DIFFERENT schema conflicts — and that conflict carries a different message, "An index with name '<indexName>' already exists in the collection with ID <id>." (`src/ops/create_index.rs:212-218`), where AWS's text is "Index [<indexName>] already exists".
Why: a caller that uses CreateIndex to claim a name cannot tell that the name was already taken — it reads 200 as "I created this index" and proceeds to write documents into someone else's index, and any error-handling branch keyed on ConflictException/`__type` never runs.
Fix: CreateIndex's duplicate-name branch in `src/ops/create_index.rs`: refuse ANY create whose `indexName` is already present in the collection with `ConflictException`, worded as AWS words it, instead of comparing schemas and returning success. (The existing open issue 20261029T175047Z-opensearchserverless-updateindex-validation.md concerns UpdateIndex's missing collection-status guard and covers neither cause here.)
Traces: opensearchserverless-index-schema-create-update-delete#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture opensearchserverless-index-schema-create-update-delete.

Cause 1 — step task#7 (also affects task#10), operation GetIndex, status expected 200 / actual 200:
  $.indexSchema.catalog-books: missing — expected {'settings': {'index': {'creation_date': '<shaped-not-asserted>', 'number_of_shards': '2', 'number_of_replicas': '0', 'uuid': '<shaped-not-asserted>', 'version': {'created': '136387827'}, 'provided_name': 'catalog-books'}}, 'mappings': {'properties': {'title': {'type': 'text'}}}, 'aliases': {}}, got None.
  Emulator source: src/ops/get_index.rs:192-196 — "Answered from the STORED record" / `index_schema: index.index_schema.clone()`.

Cause 2 — step task#8, operation CreateIndex, status expected 400 / actual 200:
  $: empty_body — expected {'__type': 'com.amazon.aoss#ConflictException', 'message': 'Index [catalog-books] already exists'}, got {}.
  Emulator source: src/ops/create_index.rs:204-219 — `if existing.index_schema == input.index_schema { return Ok(CreateIndexOutput {}); }`, otherwise a ConflictException whose message reads "An index with name '{}' already exists in the collection with ID {}."
  Status note: this emulator deliberately collapses every modeled 4xx to 400 (src/scaffolded.rs:180-205), which matches the recorded 400 for the conflict — so the divergence is the 200, and the message wording, not the status mapping.

Model, via smithy_query(query="operation", operation="CreateIndex,GetIndex"): CreateIndex input {id: CollectionId required, indexName: IndexName required, indexSchema: document}, output {}, errors ConflictException(409)/ResourceNotFoundException(404)/ValidationException(400), idempotent; GetIndex output {indexSchema: document}.

## Steps to Reproduce
1. Boot the emulator and address the aoss (OpenSearchServerless, awsJson1_0) endpoint.
2. CreateSecurityPolicy(type="encryption", ...) and CreateCollection(name=...); poll BatchGetCollection until the collection is ACTIVE; note its id.
3. CreateIndex(id=<collection id>, indexName="catalog-books", indexSchema={"settings":{"index":{"number_of_shards":2,"number_of_replicas":0}},"mappings":{"properties":{"title":{"type":"text"}}}}) -> 200.
4. GetIndex(id=<collection id>, indexName="catalog-books"): the emulator returns the document from step 3 verbatim. AWS returns indexSchema["catalog-books"] = {settings:{index:{creation_date, number_of_shards:"2", number_of_replicas:"0", uuid, version:{created}, provided_name:"catalog-books"}}, mappings:{...}, aliases:{}} — Cause 1.
5. Call CreateIndex again with the SAME id, indexName and indexSchema: the emulator answers 200 with an empty body. AWS answers 400 with {"__type":"com.amazon.aoss#ConflictException","message":"Index [catalog-books] already exists"} — Cause 2.
6. Replay fixture opensearchserverless-index-schema-create-update-delete (steps task#7, task#8, task#10) to confirm.
