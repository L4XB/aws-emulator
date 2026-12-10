Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-27e85c5b.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-27e85c5b.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-27e85c5b.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-27e85c5b.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-27e85c5b.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-27e85c5b.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 734a58ea07a543ae8b82997cfb21046938ef66ce

# opensearch GetIndex IndexSchema omits the settings block, aliases and per-property semantic_enrichment

> _Note: this issue was identified against the code base at commit `734a58ea07a543ae8b82997cfb21046938ef66ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex answers 200, but the IndexSchema document the emulator serializes is a mappings-only skeleton: the index `settings` block, the `aliases` object, and the per-property `semantic_enrichment` sub-object of every semantically enriched field are all absent from the response. 2 causes, both on the same read projection, each a separately re-replayable step.

Ownership note: this replay pass reports BOTH clusters as UNOWNED (owned_by empty), so no open issue carries their replay keys and a fix gated on an existing issue would never re-run these steps. Three open issues describe the same read defect but do not join: 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md, 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md, and 20261209T193139Z-opensearch-the-getindex-indexschema-projection-retains-no-settings.md. Each of those pins its Issue-Key lines to a per-run GENERATED index name (items-25658cac / items-1bdbc1a0 / items-2bdbd19c) instead of to the operation plus the stable JSON path, so none of them matches this run's generated index name (items-27e85c5b) and ownership never resolves. The defect is therefore still open and still unmatched; the key must be bound to the operation and the generic path, not to the generated index name.

Cause 1 of 2: GetIndex on a freshly created, semantically enriched index omits settings, aliases and the enriched property's semantic_enrichment. Fixture opensearch-semantic-index-lifecycle, step task#4.
AWS: Smithy: GetIndex, GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, success code 200, input DomainName/IndexName both @httpLabel @required, output GetIndexResponse.IndexSchema an @required member whose target IndexSchema is an untyped `document` — so the model does not enumerate the document's keys. The model's documentation for GetIndexResponse$IndexSchema does state the contract: "The JSON schema of the index including mappings, settings, and semantic enrichment configuration." Beyond that sentence this is recorded behavior only. The recording shows AWS returning, under IndexSchema.<indexName>: (a) an `aliases` object, present as an empty object `{}` when the index has no aliases — present, not omitted; (b) a `settings` object carrying an `index` block whose keys are number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline and search.default_pipeline, with number_of_shards / number_of_replicas / creation_date / version.created rendered as STRINGS; and (c) for every field configured with semantic enrichment, mappings.properties.<field>.semantic_enrichment carrying `embedding_field` and `language_option`. The requirement is the presence of those keys and their derivation: provided_name is the index name as supplied to CreateIndex, default_pipeline and search.default_pipeline are the ingest and search pipelines attached to the index, replication.type is the index's configured replication type, embedding_field is the vector field the enrichment writes for that property, language_option is the configured enrichment language. uuid, creation_date and version.created are per-run/per-domain values: they must be present and of that type, but their literals are not part of the requirement.
Emulator: answers 200 with IndexSchema.<indexName> present, but `settings` absent (got None), `aliases` absent (got None), and mappings.properties.title.semantic_enrichment.embedding_field and .language_option absent (got None) even though the `title` property itself is serialized.
Why: `settings` and `aliases` are what a client reads to reproduce an index on another domain, to assert shard and replica counts, or to check which ingest/search pipeline is attached; absent, a drift or migration check has nothing to compare and a client that dereferences settings.index faults on a null. `embedding_field` names the vector field the enrichment populates, so without it a client cannot build a k-NN query against the enriched field at all, and `language_option` cannot be verified.
Fix: the GetIndex response projection/serializer in the opensearch crate, together with the index state it reads — the index record must retain the settings and aliases blocks established at CreateIndex time and the per-property semantic-enrichment configuration, and the projection must emit all three, emitting `aliases` as an empty object rather than dropping it.
Traces: opensearch-semantic-index-lifecycle#task#4.

Cause 2 of 2: after a SECOND field is semantically enriched on the same index, GetIndex omits semantic_enrichment on BOTH properties, plus settings and aliases. Fixture opensearch-semantic-index-lifecycle, step task#7.
AWS: as cause 1 (model: IndexSchema is an @required `document` whose documentation names mappings, settings and semantic enrichment configuration; key-level detail is recorded behavior only), with mappings.properties.title.semantic_enrichment AND mappings.properties.summary.semantic_enrichment each carrying embedding_field and language_option, plus the same settings.index block and `aliases` as {}.
Emulator: 200 with settings and aliases absent, and embedding_field / language_option absent on the title property and on the summary property.
Why: same client impact as cause 1, and this step additionally shows the omission is not confined to the first enriched field — a fix that special-cases one property leaves k-NN queries against the second enriched field unbuildable.
Fix: as cause 1, with the projection iterating every enriched property rather than one.
Traces: opensearch-semantic-index-lifecycle#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Both clusters verdict=mismatch, service=opensearch, operation=GetIndex, stub_path empty, owned_by EMPTY (unowned).

Cause 1 — fixture opensearch-semantic-index-lifecycle, step task#4, GetIndex, expected status 200 / actual status 200. No status, x-amzn-errortype or error-message divergence was reported for this step; the defect is the response body:
  $.IndexSchema.<indexName>.settings: missing — expected the index block {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<indexName>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<indexName>', 'default_pipeline': '<indexName>-ingest-pipeline', 'creation_date': '<epoch-millis>', 'number_of_replicas': '1', 'uuid': '<uuid>', 'version': {'created': '<n>'}}} — got None
  $.IndexSchema.<indexName>.aliases: missing — expected {} — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the enriched property's vector field ('title_embedding' for the recorded `title` property) — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the configured enrichment language ('ENGLISH' in the recording) — got None

Cause 2 — fixture opensearch-semantic-index-lifecycle, step task#7, GetIndex, expected status 200 / actual status 200:
  $.IndexSchema.<indexName>.settings: missing — got None
  $.IndexSchema.<indexName>.aliases: missing — expected {} — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected 'title_embedding' — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing — expected 'ENGLISH' — got None
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.embedding_field: missing — expected 'summary_embedding' — got None
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.language_option: missing — expected 'ENGLISH' — got None

<indexName> is the per-run generated index name (items-27e85c5b in this replay; earlier replays of the same fixture generated items-25658cac, items-1bdbc1a0 and items-2bdbd19c) and uuid / creation_date / version.created are per-run values — none of those literals is a requirement, and keying the fix on them is exactly why the three prior issues do not match this run. What IS required is the presence of the keys, their types (the numeric settings rendered as strings), and their derivation from the CreateIndex request and the index's attached ingest/search pipelines.

## Steps to Reproduce
1. Replay fixture opensearch-semantic-index-lifecycle against the emulator (replay_wire_corpus). The two clusters are reported at steps task#4 and task#7, verdict mismatch, 200 -> 200, owned_by empty.
2. Step task#4: after CreateIndex has created an index on the domain whose `title` property carries a semantic-enrichment configuration, call GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} and inspect IndexSchema.<indexName>. Observe that `settings` and `aliases` are absent and that mappings.properties.title carries no `semantic_enrichment` object, where AWS returns settings.index (number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline, search.default_pipeline), aliases as {}, and semantic_enrichment with embedding_field and language_option.
3. Step task#7: after a second field (`summary`) is semantically enriched on the same index, call GetIndex again. Observe the same three omissions, now with semantic_enrichment missing on BOTH the title and the summary properties.
4. Confirm a fix by re-replaying both bound steps: opensearch-semantic-index-lifecycle#task#4 and opensearch-semantic-index-lifecycle#task#7.
