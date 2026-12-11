Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-replication-calls-on-standalone-domain-refused
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-replication-calls-on-standalone-domain-refused opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|DescribeDomain|2xx->2xx|$.DomainStatus.Endpoint
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-de755f97.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-de755f97.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-de755f97.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-de755f97.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-de755f97.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-de755f97.mappings.properties.summary.semantic_enrichment.language_option
Issue-Related: 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 1629d1acb69041c58a010693cb52d5fe76552c5e

# opensearch read-path projections drop modeled and recorded response members on DescribeDomain and GetIndex

> _Note: this issue was identified against the code base at commit `1629d1acb69041c58a010693cb52d5fe76552c5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
Three read paths on the OpenSearch Service surface (sdkId OpenSearch, endpointPrefix `es`, apiVersion 2021-01-01, restJson1) serve a 200 whose body is a strict subset of what AWS returns: the projection drops members the model binds and the recorded wire carries. This issue bundles 3 net-new causes; all three must be closed.

Cause 1 of 3 — DescribeDomain (fixture `opensearch-replication-calls-on-standalone-domain-refused`, step `task#2`).
AWS: Smithy model `services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json`. `DescribeDomain` -> required `DomainStatus`, which binds `CatalogOptions` -> `CatalogOptions` {`Enabled` Boolean required, `Catalog` CatalogConfiguration}, `EncryptionAtRestOptions` -> `EncryptionAtRestOptions` {`Enabled`, `KmsKeyId`, `EncryptionMode`}, and `OffPeakWindowOptions` -> ... -> `WindowStartTime` {`Hours` required, @range 0..23, UTC}. Three documented rules apply: (a) AWS returns `CatalogOptions` on every domain read, with `Enabled` false and no `Catalog` when the domain publishes to no data catalog; (b) `EncryptionAtRestOptions.EncryptionMode` doc: "Valid values are DISK and NATIVE. DISK is the default and uses volume-level encryption" — a domain that did not request NATIVE reads back `EncryptionMode` = `DISK`, the member is present, not elided; (c) `OffPeakWindow` doc: "If you don't specify a window start time, it defaults to 10:00 P.M. local time", which for the recorded Region us-west-2 (local standard time UTC-8) is 06:00 UTC, so `WindowStartTime.Hours` = 6. The requirement is each rule, not the literal number in one recording.
Emulator: the 200 body omits `$.DomainStatus.CatalogOptions` (expected `{'Catalog': None, 'Enabled': False}`, got None), omits `$.DomainStatus.EncryptionAtRestOptions.EncryptionMode` (expected `'DISK'`, got None), and serves `$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours` = 5 instead of 6.
Why: a client cannot tell from the response whether the domain uses volume-level (`DISK`) or engine-native (`NATIVE`) encryption at rest — a one-way setting it must read before attempting a change — and reads it as "unset" instead of the documented default; `CatalogOptions` being absent breaks any catalog-integration check and loses the setting on a read-modify-write through `UpdateDomainConfig`; and the off-peak hour misplaces by one hour the window in which OpenSearch Service applies mandatory configuration changes, so caller-side maintenance scheduling is wrong.
Fix: the DescribeDomain handler's DomainStatus projection must materialize documented defaults instead of eliding them — emit `CatalogOptions` with `Enabled` false, emit `EncryptionAtRestOptions.EncryptionMode` = `DISK` when no mode was requested — and the domain state's off-peak-window default must be computed from the 10:00 P.M. Region-local rule in UTC rather than a hard-coded hour.
Traces: `opensearch-replication-calls-on-standalone-domain-refused#task#2`.

Cause 2 of 3 — GetIndex after a single semantic field is added (fixture `opensearch-semantic-index-lifecycle`, step `task#4`).
AWS: `GetIndex` (GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}) -> required `IndexSchema`, a Smithy `document`, so the model constrains no inner key: recorded behavior only. The recording shows AWS returns, under the index-name key, the full OpenSearch index schema document: a `mappings` block in which each semantically enriched property carries a `semantic_enrichment` object with `embedding_field` (the derived embedding property name, `<property>_embedding`) and `language_option` (the configured language, e.g. `ENGLISH`); a `settings` block containing the `index` sub-document (`number_of_shards`, `number_of_replicas`, `provided_name`, `replication.type`, `default_pipeline`, `search.default_pipeline`, plus per-index `creation_date`, `uuid` and `version.created`); and an `aliases` block, present as an empty object when the index has no aliases. Hypothesis: the emulator stores only the mappings it was handed at CreateIndex and never synthesizes the server-side settings/aliases blocks.
Emulator: status 200, but `$.IndexSchema.<index>.settings` is missing, `$.IndexSchema.<index>.aliases` is missing (expected `{}`), and for the enriched property `title` both `mappings.properties.title.semantic_enrichment.embedding_field` (expected `title_embedding`) and `.semantic_enrichment.language_option` (expected `ENGLISH`) are missing.
Why: GetIndex is the only way a client inspects an index it did not just create. With no `settings` block a client cannot read shard/replica counts or the ingest/search pipelines bound to the index, so index-sizing and pipeline-wiring logic sees nothing; with no `aliases` key a client that iterates aliases dereferences an absent object rather than an empty one; and with `semantic_enrichment` stripped, a client cannot discover which property holds the generated embeddings or in which language it was analysed, so semantic-search query construction and any "is this field already enriched?" idempotency check both fail. The per-index `creation_date`, `uuid` and `version.created` values are per-run and are not themselves requirements — their presence and form is.
Fix: the GetIndex handler's IndexSchema projection (and the index state it reads) must retain and serve the whole stored schema document — the `settings.index` sub-document, an `aliases` object defaulting to `{}`, and each property's `semantic_enrichment` sub-object — rather than projecting a mappings-only view.
Traces: `opensearch-semantic-index-lifecycle#task#4`.

Cause 3 of 3 — GetIndex after a second semantic field is added (fixture `opensearch-semantic-index-lifecycle`, step `task#7`).
AWS: same `GetIndex` document contract; recorded behavior only. After a second property is enriched, the recording shows the returned schema carrying `semantic_enrichment` for BOTH properties (`title` -> `title_embedding`/`ENGLISH` and `summary` -> `summary_embedding`/`ENGLISH`) alongside the same `settings` and `aliases` blocks — i.e. enrichment accumulates per property across updates.
Emulator: status 200, but `settings` and `aliases` are again missing and the `semantic_enrichment` sub-objects are missing for `summary` as well as for `title`, so the emulator's GetIndex never reflects enrichment for any property at any point in the index lifecycle.
Why: a client driving an incremental enrichment workflow has no way to confirm that the second field was enriched or to enumerate which fields currently are, so the whole add-field/verify loop is unobservable; this is a distinct step from Cause 2 (post-second-update rather than post-first-update) and must be re-replayed separately.
Fix: same component as Cause 2 — the GetIndex IndexSchema projection and the index state behind it must preserve per-property enrichment as it accumulates across UpdateIndex calls.
Traces: `opensearch-semantic-index-lifecycle#task#7`.

Not filed here (deliberately): the Cause 1 cluster also reports `$.DomainStatus.Endpoint` as `host_not_own` (recorded `...us-west-2.es.amazonaws.com` vs served `...us-west-2.es.localhost`); that is a host/generated-id difference of the environment, not a wire requirement, and the unserved-endpoint behavior is already tracked by open issues such as `20261210T235357Z-kms-opensearch-opensearch-domainstatus-endpoint-is-published-on-an-es.md`.

Related but not covering these: `20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md`, `20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md`, `20261209T193139Z-opensearch-the-getindex-indexschema-projection-retains-no-settings.md`, `20261210T075502Z-opensearch-getindex-indexschema-omits-the-settings-block-aliases.md` and `20261210T224811Z-opensearch-getindex-still-serves-a-mappings-only-indexschema.md` all describe similar GetIndex gaps, but the replay report lists these three clusters as unowned — none of those open issues carries the replay keys above, so re-replaying them would not exercise these steps.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — fixture `opensearch-replication-calls-on-standalone-domain-refused`, step `task#2`, service `opensearch`, operation `DescribeDomain`, verdict mismatch, expected_status 200 / actual_status 200:
  $.DomainStatus.CatalogOptions: missing (expected {'Catalog': None, 'Enabled': False}, got None)
  $.DomainStatus.EncryptionAtRestOptions.EncryptionMode: missing (expected 'DISK', got None)
  $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 6, got 5)
  $.DomainStatus.Endpoint: host_not_own (environment difference, not filed)
  divergence_key: service=opensearch|DescribeDomain|status=200->200|keys=$.DomainStatus.CatalogOptions,$.DomainStatus.EncryptionAtRestOptions.EncryptionMode,$.DomainStatus.Endpoint,$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
  affected (1): opensearch-replication-calls-on-standalone-domain-refused#task#2

Cause 2 — fixture `opensearch-semantic-index-lifecycle`, step `task#4`, service `opensearch`, operation `GetIndex`, verdict mismatch, expected_status 200 / actual_status 200:
  $.IndexSchema.<index>.settings: missing (expected the index settings sub-document: {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': <epoch-ms>, 'number_of_replicas': '1', 'uuid': <uuid>, 'version': {'created': <version>}}}; got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding', got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)
  $.IndexSchema.<index>.aliases: missing (expected {}, got None)
  divergence_key: service=opensearch|GetIndex|status=200->200|keys=$.IndexSchema.<index>.aliases,...semantic_enrichment.embedding_field,...semantic_enrichment.language_option,...settings
  affected (1): opensearch-semantic-index-lifecycle#task#4
  (creation_date / uuid / version.created are per-run values; their presence and form is the requirement, not the recorded literals.)

Cause 3 — fixture `opensearch-semantic-index-lifecycle`, step `task#7`, service `opensearch`, operation `GetIndex`, verdict mismatch, expected_status 200 / actual_status 200:
  $.IndexSchema.<index>.settings: missing (same settings sub-document as above, got None)
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing (expected 'summary_embedding', got None)
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding', got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)
  $.IndexSchema.<index>.aliases: missing (expected {}, got None)
  affected (1): opensearch-semantic-index-lifecycle#task#7

Model evidence (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json):
  DomainStatus.CatalogOptions -> CatalogOptions {Enabled: Boolean (required), Catalog: CatalogConfiguration}
  EncryptionAtRestOptions.EncryptionMode doc: "Valid values are DISK and NATIVE. DISK is the default and uses volume-level encryption"
  WindowStartTime.Hours: long, required, @range 0..23, UTC; OffPeakWindow doc: "If you don't specify a window start time, it defaults to 10:00 P.M. local time" (us-west-2 local standard time UTC-8 -> 06:00 UTC)
  GetIndexResponse.IndexSchema: required, type document (no inner keys modeled) — inner shape is recorded behavior only

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Cause 1: replay fixture `opensearch-replication-calls-on-standalone-domain-refused` and inspect step `task#2`, which calls `GET /2021-01-01/opensearch/domain/{DomainName}` (DescribeDomain) on a domain created without explicit CatalogOptions, EncryptionAtRestOptions.EncryptionMode or OffPeakWindowOptions. The 200 body omits `DomainStatus.CatalogOptions`, omits `DomainStatus.EncryptionAtRestOptions.EncryptionMode` (AWS returns the documented default `DISK`) and reports the off-peak `WindowStartTime.Hours` as 5 instead of the documented 10:00 P.M. us-west-2 local default (06:00 UTC).
3. Cause 2: replay fixture `opensearch-semantic-index-lifecycle` and inspect step `task#4` — after one property is semantically enriched, `GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}` (GetIndex) returns an IndexSchema with no `settings` block, no `aliases` block and no `semantic_enrichment` object on the enriched property.
4. Cause 3: in the same fixture, inspect step `task#7` — after a second property is enriched, GetIndex still returns no `settings`/`aliases` and no `semantic_enrichment` for either property.
5. Re-replay all three steps (`opensearch-replication-calls-on-standalone-domain-refused#task#2`, `opensearch-semantic-index-lifecycle#task#4`, `opensearch-semantic-index-lifecycle#task#7`) after the fix; the `Endpoint` host difference in step 2's cluster is expected to remain and is out of scope.
