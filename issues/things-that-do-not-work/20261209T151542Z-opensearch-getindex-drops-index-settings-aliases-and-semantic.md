Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-1bdbc1a0.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-1bdbc1a0.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-1bdbc1a0.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-1bdbc1a0.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-1bdbc1a0.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-1bdbc1a0.mappings.properties.summary.semantic_enrichment.language_option
Issue-Commit: 035d361da6fc30172e3e15e9334c2595b1da7428

# opensearch GetIndex drops index settings, aliases and semantic_enrichment

> _Note: this issue was identified against the code base at commit `035d361da6fc30172e3e15e9334c2595b1da7428`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex answers 200 but the IndexSchema document it serializes is missing whole blocks the engine reports: the index `settings` block, the `aliases` object, and the per-property `semantic_enrichment` sub-object on every semantically enriched field. 2 causes, both on the same read path, both re-replayable steps.

Related open issue: 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md describes this same read defect, but it does NOT carry these clusters' replay keys — its Issue-Key lines are bound to a per-run generated index name (items-25658cac) rather than to the operation and JSON paths, so the replay pass reports both clusters as unowned and a fix gated on that issue would never re-run these steps. This issue carries the fixture/step bindings for them.

Cause 1 of 2: GetIndex on a freshly created, semantically enriched index omits settings, aliases and the enriched property's semantic_enrichment.
AWS: Smithy: GetIndex (GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, 200) returns GetIndexResponse.IndexSchema, an @required `document` member — the model does not name the document's keys, so this is recorded behavior only. The recording shows AWS returning, under IndexSchema.<indexName>: an `aliases` object (an empty object `{}` when the index has no aliases); a `settings` object carrying the `index` block with number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline and search.default_pipeline; and, for each field with semantic enrichment configured, mappings.properties.<field>.semantic_enrichment with `embedding_field` and `language_option`. The requirement is that fixed structure and the keys' derivation (provided_name is the index name, default_pipeline / search.default_pipeline are the index's attached ingest/search pipelines, embedding_field is the vector field the enrichment writes, language_option is the configured language). The uuid, creation_date and version.created are per-domain/per-run values and are not part of the requirement.
Emulator: returns 200 with IndexSchema.<indexName> present but `settings` absent (got None), `aliases` absent (got None), and mappings.properties.title.semantic_enrichment.embedding_field and .language_option absent (got None) although the property itself is serialized.
Why: `settings` and `aliases` are what a client reads to reproduce an index on another domain or to assert shard/replica counts and which ingest/search pipelines are attached; absent, a migration or drift check has nothing to compare and a client that dereferences settings.index faults. `embedding_field` names the vector field the enrichment populates — without it a client cannot build a k-NN query against the enriched field at all, and `language_option` cannot be verified.
Fix: the GetIndex response projection in the opensearch crate — the index-schema state must retain the settings and aliases blocks recorded at CreateIndex time and the per-property semantic_enrichment configuration, and the GetIndex serializer must emit all three (including `aliases` as an empty object rather than omitting it).
Traces: opensearch-semantic-index-lifecycle#task#4.

Cause 2 of 2: after a second field is semantically enriched, GetIndex omits semantic_enrichment on BOTH properties, plus settings and aliases.
AWS: as cause 1, with mappings.properties.title.semantic_enrichment and mappings.properties.summary.semantic_enrichment each carrying embedding_field and language_option (recorded behavior only — IndexSchema is a @document).
Emulator: 200 with settings and aliases absent, and embedding_field / language_option absent on both the title and the summary properties.
Why: same client impact as cause 1; this step additionally shows the omission is not specific to the first enriched field, so a fix that special-cases one property still leaves k-NN queries against the second field unbuildable.
Fix: as cause 1 — the projection must iterate all enriched properties, not the first.
Traces: opensearch-semantic-index-lifecycle#task#7.

## Evidence
Cause 1 — fixture opensearch-semantic-index-lifecycle, step task#4, GetIndex, expected 200 / got 200:
  $.IndexSchema.<indexName>.settings: missing (expected the index block {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<indexName>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<indexName>', 'default_pipeline': '<indexName>-ingest-pipeline', 'creation_date': <epoch-millis>, 'number_of_replicas': '1', 'uuid': <uuid>, 'version': {'created': <n>}}}, got None)
  $.IndexSchema.<indexName>.aliases: missing (expected {}, got None)
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding', got None)
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)

Cause 2 — fixture opensearch-semantic-index-lifecycle, step task#7, GetIndex, expected 200 / got 200:
  $.IndexSchema.<indexName>.settings: missing (got None)
  $.IndexSchema.<indexName>.aliases: missing (expected {}, got None)
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding', got None)
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.embedding_field: missing (expected 'summary_embedding', got None)
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)

(<indexName> and <uuid>/<creation_date>/<version.created> are per-run generated values; the required part is the presence and derivation of the keys, not the recorded literals. No status or error-code divergence: both steps answer 200 as AWS does.)

## Steps to Reproduce
1. Replay fixture opensearch-semantic-index-lifecycle against the emulator.
2. At step task#4: after CreateIndex has created an index whose `title` property carries a semantic-enrichment configuration, call GetIndex on that domain/index and inspect the returned IndexSchema.<indexName>. Observe that `settings` and `aliases` are absent and that mappings.properties.title has no `semantic_enrichment` object (AWS returns settings.index with shards/replicas/provided_name/uuid/creation_date/version/replication/default_pipeline/search.default_pipeline, aliases as {}, and semantic_enrichment with embedding_field 'title_embedding' and language_option 'ENGLISH').
3. At step task#7: after a second field (`summary`) is semantically enriched, call GetIndex again. Observe the same omissions, now on both the title and summary properties.
