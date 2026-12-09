Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle opensearch-replication-calls-on-standalone-domain-refused opensearch-legacy-engine-domain-newer-api-refusals
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-25658cac.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-25658cac.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-25658cac.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-25658cac.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-25658cac.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-25658cac.mappings.properties.summary.semantic_enrichment.language_option
Issue-Key: opensearch|DescribeDomain|2xx->2xx|$.DomainStatus.CatalogOptions
Issue-Key: opensearch|DescribeDomain|2xx->2xx|$.DomainStatus.ChangeProgressDetails.LastUpdatedTime
Issue-Key: opensearch|DescribeDomain|2xx->2xx|$.DomainStatus.ChangeProgressDetails.StartTime
Issue-Key: opensearch|DescribeDomain|2xx->2xx|$.DomainStatus.EncryptionAtRestOptions.EncryptionMode
Issue-Key: opensearch|DescribeDomain|2xx->2xx|$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
Issue-Key: opensearch|CompareDomainConfiguration|2xx->2xx|$.Categories.cluster_settings.Truncated
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# opensearch: domain and index reads omit modeled members

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
Four opensearch read responses drop members AWS serializes (or send containers AWS omits). 4 causes.

Cause 1 of 4 — GetIndex omits the index settings, aliases and semantic-enrichment mapping.
AWS: GetIndex returns the index schema as the engine reports it: an `aliases` object (empty {} when there are none), a `settings` object carrying the index block (number_of_shards, number_of_replicas, provided_name, uuid, creation_date, version.created, replication.type, default_pipeline, search.default_pipeline), and, for a semantically enriched field, mappings.properties.<field>.semantic_enrichment with embedding_field and language_option. The fixed structure is the requirement — the uuid, creation_date and version numbers are per-domain values (recorded behavior only: GetIndex's IndexSchema is a document, so the model does not name these keys).
Emulator: omits `settings` and `aliases` entirely and omits semantic_enrichment.embedding_field / .language_option from the enriched property.
Why: settings and aliases are what a client reads to reproduce an index elsewhere or to check shard/replica counts and the attached pipelines; absent, a migration or drift check has nothing to compare. embedding_field names the vector field the enrichment writes to — without it a client cannot build a k-NN query against the enriched field at all.
Fix: the GetIndex schema projection in the opensearch crate — carry the settings/aliases blocks and the per-property semantic_enrichment members.
Traces: opensearch-semantic-index-lifecycle#task#4.

Cause 2 of 4 — GetIndex after a second enriched field: the same omissions on both properties.
AWS: as cause 1, with semantic_enrichment on both the title and summary properties.
Emulator: settings and aliases absent; semantic_enrichment.embedding_field / .language_option absent on both properties.
Why/Fix: as cause 1; listed separately because it is a distinct step a fixer must re-replay (it is the step that shows the omission is not specific to the first field).
Traces: opensearch-semantic-index-lifecycle#task#7.

Cause 3 of 4 — DescribeDomain omits CatalogOptions and EncryptionAtRestOptions.EncryptionMode and reports the wrong off-peak hour.
AWS: Smithy: CatalogOptions {Enabled (@required boolean), Catalog} is a member of DomainStatus and is serialized on every domain read, defaulted to {"Enabled": false, "Catalog": null}. EncryptionAtRestOptions.EncryptionMode is documented as "Valid values are DISK and NATIVE. DISK is the default" — AWS reports DISK on a domain that has not opted into NATIVE. OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours is 6 for the service-assigned default window (recorded behavior only).
Emulator: omits CatalogOptions and EncryptionMode entirely and reports hour 5. (The same response also carries the microsecond-precision timestamp defect filed separately.)
Why: the absent EncryptionMode means a client cannot tell whether a domain uses volume-level or engine-native encryption — a compliance check that requires NATIVE cannot be evaluated, and one that reads the member without a null guard faults. CatalogOptions absent makes the domain's catalog integration unreadable, and the wrong window hour makes a client schedule its own maintenance into the service's window.
Fix: the DomainStatus projection in the opensearch crate's domain state/serializer — default CatalogOptions, serialize the defaulted EncryptionMode, and assign the service's default off-peak hour.
Traces: opensearch-replication-calls-on-standalone-domain-refused#task#2.

Cause 4 of 4 — CompareDomainConfiguration sends a Truncated member AWS omits.
AWS: the per-category comparison result carries no Truncated member when the category was not truncated — AWS omits it rather than sending false.
Emulator: sends "Truncated": false on the category.
Why: a client that tests for the presence of Truncated to decide whether to request the remainder of a category reaches the opposite conclusion, and one that round-trips the response emits a member AWS never sent.
Fix: the CompareDomainConfiguration category serializer — omit Truncated when it is not set.
Traces: opensearch-legacy-engine-domain-newer-api-refusals#task#5.

## Evidence
Cause 1: $.IndexSchema.<index>.settings missing (expected the index block {'index': {'number_of_shards': '5', 'number_of_replicas': '1', 'provided_name': <index>, 'uuid': <uuid>, 'creation_date': <millis>, 'version': {'created': <n>}, 'replication': {'type': 'DOCUMENT'}, 'default_pipeline': '<index>-ingest-pipeline', 'search': {'default_pipeline': '<index>-search-pipeline'}}}, got None); $.IndexSchema.<index>.aliases missing (expected {}, got None); $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field missing (expected 'title_embedding', got None) and .language_option missing (expected 'ENGLISH', got None).
Cause 2: the same, plus mappings.properties.summary.semantic_enrichment.embedding_field (expected 'summary_embedding') and .language_option (expected 'ENGLISH') missing.
Cause 3: $.DomainStatus.CatalogOptions missing (expected {'Catalog': None, 'Enabled': False}, got None); $.DomainStatus.EncryptionAtRestOptions.EncryptionMode missing (expected 'DISK', got None); $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours expected 6, got 5.
Cause 4: $.Categories.cluster_settings.Truncated type_mismatch (expected None, got False).

## Steps to Reproduce
1. Create a semantically enriched index, then GetIndex and inspect IndexSchema.<index>.settings, .aliases and mappings.properties.<field>.semantic_enrichment (opensearch-semantic-index-lifecycle#task#4).
2. Add a second enriched field and GetIndex again; both properties must carry semantic_enrichment (#task#7).
3. DescribeDomain on a standalone domain and read DomainStatus.CatalogOptions, .EncryptionAtRestOptions.EncryptionMode and .OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours (opensearch-replication-calls-on-standalone-domain-refused#task#2).
4. CompareDomainConfiguration and check that Categories.cluster_settings carries no Truncated member (opensearch-legacy-engine-domain-newer-api-refusals#task#5).
