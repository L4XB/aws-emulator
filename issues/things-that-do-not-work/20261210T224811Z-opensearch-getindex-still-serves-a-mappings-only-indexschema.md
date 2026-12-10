Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-e0b9adf3.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-e0b9adf3.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-e0b9adf3.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-e0b9adf3.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-e0b9adf3.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-e0b9adf3.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 69387f7b1e94ef975f9765217af70a79fb49dd8e

# opensearch GetIndex still serves a mappings-only IndexSchema document with no settings block (2 causes)

> _Note: this issue was identified against the code base at commit `69387f7b1e94ef975f9765217af70a79fb49dd8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
TWO net-new causes, both on the GetIndex response projection of the OpenSearch control plane (Smithy service com.amazonaws.opensearch#AmazonOpenSearchService). GetIndex answers 200, but the IndexSchema document the emulator serializes is a mappings-only skeleton: the index `settings` block, the `aliases` object, and the per-property `semantic_enrichment` sub-object of every semantically enriched field are all absent. A fixer MUST close BOTH causes before submitting, and each is a separately re-replayable step.

OWNERSHIP NOTE a fixer needs first. This replay reports BOTH clusters with owned_by EMPTY and stub_path empty, so no open issue carries their replay keys and a fix gated on an existing issue would never re-run these steps. FOUR open issues describe the same read defect but do not join, because each pins its Issue-Key lines to the per-run GENERATED index name instead of to the operation plus the stable JSON path: 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md, 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md (items-25658cac / items-1bdbc1a0 / items-2bdbd19c in its keys), 20261209T193139Z-opensearch-the-getindex-indexschema-projection-retains-no-settings.md, and 20261210T075502Z-opensearch-getindex-indexschema-omits-the-settings-block-aliases.md (keys pinned to items-27e85c5b). This run's generated index name is items-e0b9adf3, so ownership again fails to resolve and the divergence is still reported unowned. Two consequences for whoever fixes this: (a) the defect has now survived four filings and is still live, so re-argue or close it deliberately rather than declining it a fifth time; (b) the replay key must be bound to the operation plus the generic JSON path (opensearch|GetIndex|2xx->2xx|$.IndexSchema.*.settings and friends), never to the generated index name, or the next replay will file a sixth duplicate.

Cause 1 of 2: GetIndex on a freshly created, semantically enriched index omits settings, aliases and the enriched property's semantic_enrichment. Fixture opensearch-semantic-index-lifecycle, step task#4.
AWS: Smithy com.amazonaws.opensearch#GetIndex — GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, success code 200; DomainName @required @httpLabel (length 3..28, pattern ^[a-z][a-z0-9\-]+$) and IndexName @required @httpLabel (length 1..255, pattern ^(?!\.\.?$)[^_ ,:\"+/*\\|?#><A-Z-][^ ,:\"+/*\\|?#><A-Z]*$); output GetIndexResponse.IndexSchema is an @required member whose target com.amazonaws.opensearch#IndexSchema is an untyped `document`, so the MODEL does not enumerate the document's keys; modeled errors AccessDeniedException(403), DependencyFailureException(424), DisabledOperationException(409), InternalException(500), ResourceNotFoundException(409), ThrottlingException(429), ValidationException(400). Beyond the fact that the member is required, this is recorded behavior only. The recording shows AWS returning, under IndexSchema.<indexName>: (a) an `aliases` object, PRESENT as an empty object {} when the index has no aliases — present, not omitted; (b) a `settings` object carrying an `index` block whose keys are number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline and search.default_pipeline, with number_of_shards / number_of_replicas / creation_date / version.created rendered as STRINGS; and (c) for every field configured with semantic enrichment, mappings.properties.<field>.semantic_enrichment carrying `embedding_field` and `language_option`. The requirement is the presence of those keys and their derivation: provided_name is the index name as supplied to CreateIndex, default_pipeline and search.default_pipeline are the ingest and search pipelines attached to the index, replication.type is the index's configured replication type, embedding_field is the vector field the enrichment writes for that property, language_option is the configured enrichment language. uuid, creation_date and version.created are per-run/per-domain values: they must be present and of the recorded type, but their literals are not part of the requirement.
Emulator: answers 200 with IndexSchema.<indexName> present, but `settings` absent (got None), `aliases` absent (got None), and mappings.properties.title.semantic_enrichment.embedding_field and .language_option absent (got None) even though the `title` property itself is serialized.
Why: `settings` and `aliases` are what a client reads to reproduce an index on another domain, to assert shard and replica counts, or to check which ingest/search pipeline is attached; absent, a drift or migration check has nothing to compare and a client that dereferences settings.index faults on a null. `embedding_field` names the vector field the enrichment populates, so without it a client cannot build a k-NN query against the enriched field at all, and `language_option` cannot be verified.
Fix: the GetIndex response projection/serializer in the opensearch service crate, together with the index state it reads — the index record must retain the settings and aliases blocks established at CreateIndex time and the per-property semantic-enrichment configuration, and the projection must emit all three, emitting `aliases` as an empty object rather than dropping it.
Traces: opensearch-semantic-index-lifecycle#task#4 (service opensearch, operation GetIndex, 200 -> 200).

Cause 2 of 2: after a SECOND field is semantically enriched on the same index, GetIndex omits semantic_enrichment on BOTH properties, plus settings and aliases. Fixture opensearch-semantic-index-lifecycle, step task#7.
AWS: as cause 1 (model: IndexSchema is an @required `document`; key-level detail is recorded behavior only), with mappings.properties.title.semantic_enrichment AND mappings.properties.summary.semantic_enrichment each carrying embedding_field and language_option, plus the same settings.index block and `aliases` as {}.
Emulator: answers 200 with settings and aliases absent, and embedding_field / language_option absent on the title property AND on the summary property.
Why: same client impact as cause 1, and this step additionally shows the omission is not confined to the first enriched field — a fix that special-cases one property leaves k-NN queries against the second enriched field unbuildable, so this cause must be re-replayed separately.
Fix: as cause 1, with the projection iterating every enriched property rather than one.
Traces: opensearch-semantic-index-lifecycle#task#7 (service opensearch, operation GetIndex, 200 -> 200).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true ("/__admin/health answered 200 and the :42519 data listener accepts"), bootstrap_signal=false, 134 fixtures replayed, 800 steps, 582 passed, 216 mismatched, 2 errored, 0 blocked, score_pct 72.8, 85 divergence clusters. Both clusters below: verdict 'mismatch', service 'opensearch', operation GetIndex, stub_path="", owned_by=[] (unowned). 82 of the 85 clusters are owned by open issues and are not re-filed.

Cause 1 — fixture opensearch-semantic-index-lifecycle, step task#4, expected_status 200, actual_status 200, affected_count 1. No status, x-amzn-errortype or error-message divergence was reported for this step; the defect is the response body:
  $.IndexSchema.<indexName>.settings: missing — expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<indexName>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<indexName>', 'default_pipeline': '<indexName>-ingest-pipeline', 'creation_date': '<epoch-millis>', 'number_of_replicas': '1', 'uuid': '<uuid>', 'version': {'created': '<n>'}}} — got None
  $.IndexSchema.<indexName>.aliases: missing — expected {} — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the enriched property's vector field ('title_embedding' for the recorded `title` property) — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the configured enrichment language ('ENGLISH' in the recording) — got None
  divergence_key: service=opensearch|GetIndex|status=200->200|keys=$.IndexSchema.<indexName>.aliases,...mappings.properties.title.semantic_enrichment.embedding_field,...language_option,...settings

Cause 2 — fixture opensearch-semantic-index-lifecycle, step task#7, expected_status 200, actual_status 200, affected_count 1:
  $.IndexSchema.<indexName>.settings: missing — got None
  $.IndexSchema.<indexName>.aliases: missing — expected {} — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected 'title_embedding' — got None
  $.IndexSchema.<indexName>.mappings.properties.title.semantic_enrichment.language_option: missing — expected 'ENGLISH' — got None
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.embedding_field: missing — expected 'summary_embedding' — got None
  $.IndexSchema.<indexName>.mappings.properties.summary.semantic_enrichment.language_option: missing — expected 'ENGLISH' — got None
  divergence_key: service=opensearch|GetIndex|status=200->200|keys=$.IndexSchema.<indexName>.aliases,...summary.semantic_enrichment.embedding_field,...summary.semantic_enrichment.language_option,...title.semantic_enrichment.embedding_field,...title.semantic_enrichment.language_option,...settings

<indexName> is the per-run generated index name (items-e0b9adf3 in this replay; earlier replays of the same fixture generated items-25658cac, items-1bdbc1a0, items-2bdbd19c and items-27e85c5b), and uuid / creation_date / version.created are per-run values — none of those literals is a requirement, and keying the fix on them is exactly why the four prior issues do not match this run. What IS required is the presence of the keys, their types (the numeric settings rendered as strings), and their derivation from the CreateIndex request and the index's attached ingest/search pipelines.

Smithy grounding (smithy_query query="operation"/"shape", model_path services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json):
  GetIndex: GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, code 200; DomainName @required @httpLabel (length 3..28, pattern ^[a-z][a-z0-9\-]+$); IndexName @required @httpLabel (length 1..255, pattern ^(?!\.\.?$)[^_ ,:\"+/*\\|?#><A-Z-][^ ,:\"+/*\\|?#><A-Z]*$); output IndexSchema @required, target com.amazonaws.opensearch#IndexSchema, type `document` (document: true) — the document's keys are NOT enumerated by the model, hence "recorded behavior only" for them; errors AccessDeniedException(403), DependencyFailureException(424), DisabledOperationException(409), InternalException(500), ResourceNotFoundException(409), ThrottlingException(429), ValidationException(400).

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from that checkout, then call replay_wire_corpus() over trace set simparity-wire-aws-v1 and confirm the two clusters come back at fixture opensearch-semantic-index-lifecycle steps task#4 and task#7 with verdict 'mismatch', service 'opensearch', operation GetIndex, stub_path="" and owned_by=[].
2. Cause 1: replay opensearch-semantic-index-lifecycle#task#4 — after CreateIndex has created an index on the domain whose `title` property carries a semantic-enrichment configuration, call GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} and inspect IndexSchema.<indexName>. Observe that `settings` and `aliases` are absent and that mappings.properties.title carries no `semantic_enrichment` object, where AWS returns settings.index (number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline, search.default_pipeline — the numeric ones as strings), aliases as {}, and semantic_enrichment with embedding_field and language_option.
3. Cause 2: replay opensearch-semantic-index-lifecycle#task#7 — after a second field (`summary`) is semantically enriched on the same index, call GetIndex again. Observe the same three omissions, now with semantic_enrichment missing on BOTH the title and the summary properties, which rules out a one-property special case.
4. Check that provided_name echoes the CreateIndex index name, that default_pipeline / search.default_pipeline name the pipelines actually attached to the index, and that replication.type reflects the index's configured replication — do not hard-code the recorded literals, and do not assert uuid / creation_date / version.created values (they are per-run).
5. When binding the replay key for this fix, key it on the operation plus the generic path ($.IndexSchema.*.settings, $.IndexSchema.*.aliases, $.IndexSchema.*.mappings.properties.*.semantic_enrichment.*), NOT on the generated index name — the four prior issues failed to own this cluster precisely because they pinned their keys to a generated name.
6. Confirm the fix by re-replaying BOTH bound steps: opensearch-semantic-index-lifecycle#task#4 and opensearch-semantic-index-lifecycle#task#7.
