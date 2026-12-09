Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-2bdbd19c.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-2bdbd19c.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-2bdbd19c.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-2bdbd19c.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-2bdbd19c.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-2bdbd19c.mappings.properties.summary.semantic_enrichment.language_option
Issue-Commit: 91f7bcff2b4612ce0fb6f1fd2802a25d12218e20

# opensearch: the GetIndex IndexSchema projection retains no settings, aliases or per-property enrichment (2 causes)

> _Note: this issue was identified against the code base at commit `91f7bcff2b4612ce0fb6f1fd2802a25d12218e20`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex answers 200, but the IndexSchema document the emulator serializes keeps only the mappings skeleton: the index `settings` block, the `aliases` object and the per-property `semantic_enrichment` sub-object of every semantically enriched field are all absent. 2 causes, both on the same read projection, each a separately re-replayable step.

Ownership note: the replay pass reports BOTH clusters as unowned (owned_by empty). Two open issues describe the same read defect but do not carry these clusters' replay keys, so a fix gated on either of them would never re-run these steps: 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md, and 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md. In both, the Issue-Key lines are bound to a per-run GENERATED index name (items-25658cac / items-1bdbc1a0) instead of to the operation plus the stable JSON path, so they do not join this run's index name (items-2bdbd19c) and ownership is never matched. This issue re-carries the fixture/step bindings for both clusters, keyed on the generic path.

Cause 1 of 2: GetIndex on a freshly created, semantically enriched index omits settings, aliases and the enriched property's semantic_enrichment. Fixture opensearch-semantic-index-lifecycle, step task#4.
AWS: Smithy: GetIndex, GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, success code 200, output GetIndexResponse.IndexSchema — an @required member targeting IndexSchema, which is an untyped `document`, so the model does not enumerate the document's keys. The model's own documentation for GetIndexResponse$IndexSchema does state the contract: "The JSON schema of the index including mappings, settings, and semantic enrichment configuration." Beyond that sentence this is recorded behavior only. The recording shows AWS returning, under IndexSchema.<indexName>: (a) an `aliases` object, present as an empty object `{}` when the index has no aliases — present, not omitted; (b) a `settings` object carrying an `index` block whose keys are number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline and search.default_pipeline, with number_of_shards/number_of_replicas/creation_date rendered as STRINGS; and (c) for every field configured with semantic enrichment, mappings.properties.<field>.semantic_enrichment carrying `embedding_field` and `language_option`. The requirement is the presence of those keys and their derivation — provided_name is the index name as supplied to CreateIndex, default_pipeline and search.default_pipeline are the ingest/search pipelines attached to the index, embedding_field is the vector field the enrichment writes, language_option is the configured enrichment language. The uuid, creation_date and version.created are per-domain/per-run values: they must be present and of that type, but their literals are not part of the requirement.
Emulator: answers 200 with IndexSchema.<indexName> present but `settings` absent (got None), `aliases` absent (got None), and mappings.properties.title.semantic_enrichment.embedding_field and .language_option absent (got None) even though the `title` property itself is serialized.
Why: `settings` and `aliases` are what a client reads to reproduce an index on another domain, to assert shard/replica counts, or to check which ingest/search pipeline is attached; absent, a drift or migration check has nothing to compare and a client that dereferences settings.index faults on a null. `embedding_field` names the vector field the enrichment populates, so without it a client cannot build a k-NN query against the enriched field at all, and `language_option` cannot be verified.
Fix: the GetIndex response projection/serializer in the opensearch crate, together with the index state it reads — the index record must retain the settings and aliases blocks established at CreateIndex time and the per-property semantic-enrichment configuration, and the projection must emit all three (emitting `aliases` as an empty object rather than dropping it).
Traces: opensearch-semantic-index-lifecycle#task#4.

Cause 2 of 2: after a SECOND field is semantically enriched, GetIndex omits semantic_enrichment on BOTH properties, plus settings and aliases. Fixture opensearch-semantic-index-lifecycle, step task#7.
AWS: as cause 1 (model: IndexSchema is a @document whose doc sentence names mappings, settings and semantic enrichment configuration; key-level detail is recorded behavior only), with mappings.properties.title.semantic_enrichment AND mappings.properties.summary.semantic_enrichment each carrying embedding_field and language_option, plus the same settings.index block and `aliases` {}.
Emulator: 200 with settings and aliases absent, and embedding_field / language_option absent on the title property and on the summary property.
Why: same client impact as cause 1, and this step additionally shows the omission is not confined to the first enriched field — a fix that special-cases one property leaves k-NN queries against the second enriched field unbuildable.
Fix: as cause 1, with the projection iterating every enriched property rather than one.
Traces: opensearch-semantic-index-lifecycle#task#7.

## Evidence
Cause 1 — fixture opensearch-semantic-index-lifecycle, step task#4, GetIndex, expected status 200 / actual status 200 (no status or error-code divergence; the defect is the response body):
  $.IndexSchema.<indexName>.settings: missing — expected the index block {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<indexName>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<indexName>', 'default_pipeline': '<indexName>-ingest-pipeline', 'creation_date': '<epoch-millis>', 'number_of_replicas': '1', 'uuid': '<uuid>', 'version': {'created': '<n>'}}} — got None
  $.IndexSchema.<indexName>.aliases: missing — expected {} — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the enriched field's vector field ('title_embedding' for the recorded `title` property) — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the configured language ('ENGLISH' in the recording) — got None

Cause 2 — fixture opensearch-semantic-index-lifecycle, step task#7, GetIndex, expected status 200 / actual status 200:
  $.IndexSchema.<indexName>.settings: missing — got None
  $.IndexSchema.<indexName>.aliases: missing — expected {} — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected 'title_embedding' — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing — expected 'ENGLISH' — got None
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.embedding_field: missing — expected 'summary_embedding' — got None
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.language_option: missing — expected 'ENGLISH' — got None

<indexName> is the per-run generated index name (items-2bdbd19c in this replay) and uuid / creation_date / version.created are per-run values; none of those literals is a requirement. What is required is the presence of the keys, their types (the numeric settings rendered as strings), and their derivation from the CreateIndex request and the index's attached pipelines. The replay reported no divergence on status, x-amzn-errortype or any error message for these steps.

## Steps to Reproduce
1. Replay fixture opensearch-semantic-index-lifecycle against the emulator (replay_wire_corpus; the two clusters are reported at steps task#4 and task#7, verdict mismatch, 200 -> 200).
2. Step task#4: after CreateIndex has created an index on the domain whose `title` property carries a semantic-enrichment configuration, call GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} and inspect IndexSchema.<indexName>. Observe `settings` and `aliases` are absent and mappings.properties.title carries no `semantic_enrichment` object, where AWS returns settings.index (number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline, search.default_pipeline), aliases as {}, and semantic_enrichment with embedding_field and language_option.
3. Step task#7: after a second field (`summary`) is semantically enriched on the same index, call GetIndex again. Observe the same three omissions, now with semantic_enrichment missing on BOTH the title and the summary properties.
