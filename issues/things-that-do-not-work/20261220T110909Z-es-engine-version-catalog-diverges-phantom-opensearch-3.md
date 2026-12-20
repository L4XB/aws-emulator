Issue-Source: trace-sweep-divergence
Issue-Trace: es-engine-version-and-instance-catalog
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-engine-version-and-instance-catalog opensearch-tag-domain-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|GetCompatibleVersions|2xx->2xx|$.CompatibleVersions[*]
Issue-Key: es|ListInstanceTypeDetails|4xx->4xx|$.message
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.EngineVersion
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.ModifyingProperties[*].PendingValue
Issue-Key: es|DeleteDomain|2xx->2xx|$.DomainStatus.EngineVersion
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 28cb03d2676ca974ee0f9e780542fdba73a8dd70

# es engine-version catalog diverges: phantom OpenSearch_3.9 and missing OpenSearch 3.x upgrade paths

> _Note: this issue was identified against the code base at commit `28cb03d2676ca974ee0f9e780542fdba73a8dd70`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
Four net-new wire causes on the `es` endpoint's OpenSearch (2021-01-01) surface. They share one fault: the emulator's table of engine versions the service offers is not AWS's. It carries a release AWS does not offer (OpenSearch_3.9), which then leaks into the default EngineVersion of every domain and into version-refusal text, and its upgrade matrix omits the OpenSearch 3.x source rows. All four causes must be closed before this issue is submitted.

Cause 1 of 4: GetCompatibleVersions omits the OpenSearch 3.x upgrade rows.
AWS: GET /2021-01-01/opensearch/compatibleVersions returns CompatibleVersions, a list of CompatibleVersionsMap{SourceVersion, TargetVersions} (Smithy: GetCompatibleVersions -> GetCompatibleVersionsResponse.CompatibleVersions : CompatibleVersionsList; the model enumerates no versions, so the membership is recorded behavior only). The recording shows the matrix covering the current OpenSearch 3.x line, with rows such as SourceVersion OpenSearch_3.3 -> TargetVersions [OpenSearch_3.5, OpenSearch_3.7]; OpenSearch_3.5 -> [OpenSearch_3.7]; OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7]; OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7].
Emulator: those rows are absent, so every later element is displaced — at the positions AWS holds the OpenSearch 3.x sources the emulator serves older rows instead (e.g. Elasticsearch_6.2 -> [Elasticsearch_6.3 ...] where OpenSearch_3.3 is expected, OpenSearch_1.0 -> [OpenSearch_1.1, OpenSearch_1.2, OpenSearch_1.3] where OpenSearch_2.19 is expected). Status is 200 both sides; only the list content/order diverges.
Why: a client that resolves a legal upgrade target by looking up its domain's SourceVersion in this matrix finds no entry for an OpenSearch 3.x domain and concludes the domain cannot be upgraded, or picks a target from a displaced row and sends an UpgradeDomain AWS would refuse.
Fix: the compatible-version table behind the es/OpenSearch GetCompatibleVersions handler — it must enumerate the same source rows, in the same order, as the service's supported-version set.
Traces: es-engine-version-and-instance-catalog#task#2.

Cause 2 of 4: the ListInstanceTypeDetails unsupported-version refusal advertises OpenSearch_3.9.
AWS: ListInstanceTypeDetails takes EngineVersion as an httpLabel (Smithy: ListInstanceTypeDetails.EngineVersion : VersionString, @length min 14 max 18, @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$, uri /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}). A pattern-legal version the service does not offer is refused 400 with the message 'Unsupported Version: <EngineVersion>, allowed Versions are: [<supported versions, newest first>]'. The fixed text is 'Unsupported Version: ', ', allowed Versions are: [' and ']'; the variable parts are the EngineVersion taken from the request path and the service's own supported-version list. In the recording that list begins OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... and ends Elasticsearch_1.5.
Emulator: same status (400) and same wording, but the list it substitutes begins 'OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, ...' — it names OpenSearch_3.9, a release the service does not offer, as supported.
Why: the refusal is the documented way to enumerate supported versions, so a client that reads it offers OpenSearch_3.9 to its users and then has every CreateDomain / UpgradeDomain / ListInstanceTypeDetails call built on that choice diverge from AWS.
Fix: the supported-engine-version set used by the es/OpenSearch version validator that composes this refusal (it is the same set the handlers in causes 3 and 4 read).
Traces: es-engine-version-and-instance-catalog#task#6.

Cause 3 of 4: CreateDomain defaults EngineVersion to the phantom OpenSearch_3.9, and the ModifyingProperties sequence diverges with it.
AWS: CreateDomain.EngineVersion is optional (Smithy: CreateDomainRequest.EngineVersion : VersionString, @length min 14 max 18, same pattern as above). Omitted, AWS creates the domain on the newest version the service offers and echoes it in DomainStatus.EngineVersion; the recording shows that newest version is OpenSearch_3.7, and that DomainStatus.ModifyingProperties carries the EngineVersion entry whose PendingValue is that same version string.
Emulator: DomainStatus.EngineVersion comes back as 'OpenSearch_3.9'. At the ModifyingProperties position AWS fills with the EngineVersion pending value 'OpenSearch_3.7' the emulator instead serves a DomainEndpointOptions document ('{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}'), so the ModifyingProperties membership/order diverges too. Status 200 both sides.
Why: a client reads back an engine version that does not exist, so version-gated feature checks and any comparison against a pinned/allowed version list are decided on a value AWS never serves; the ModifyingProperties entry a client polls for the pending engine-version change is not there.
Fix: CreateDomain's default-engine-version resolution (it must select the newest version the service actually offers) and the ModifyingProperties builder in DomainStatus serialization.
Traces: opensearch-tag-domain-lifecycle#setup#1.

Cause 4 of 4: DeleteDomain echoes the same phantom engine version.
AWS: DeleteDomain returns the deleted domain's DomainStatus (Smithy: DeleteDomain -> DeleteDomainResponse.DomainStatus : DomainStatus, DELETE /2021-01-01/opensearch/domain/{DomainName}), whose EngineVersion is the version the domain was created on — OpenSearch_3.7 in the recording.
Emulator: DomainStatus.EngineVersion is 'OpenSearch_3.9'. Status 200 both sides.
Why: the non-existent version persists through the whole domain lifecycle, so the teardown read a client uses to confirm what it deleted reports a release AWS never served.
Fix: the stored domain record's engine version (same default-resolution defect as cause 3) as it is serialized by the DeleteDomain handler.
Traces: opensearch-tag-domain-lifecycle#teardown#11.

Related open issues that do NOT cover these causes: '20261220T042237Z-es-instance-type-catalog-diverges-listinstancetypedetails-rows-and.md' and '20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md' concern the instance-type catalog, not the engine-version set; '20261213T222510Z-es-domain-responses-author-their-own-off-peak.md' concerns OffPeakWindow defaults on the same responses.

## Evidence
Replay of trace set simparity-wire-aws-v1 (135 fixtures, 811 steps, 678 passed, 133 mismatched):

Cause 1 — es GetCompatibleVersions, fixture es-engine-version-and-instance-catalog step task#2, expected 200 / actual 200:
  $.CompatibleVersions[5]: expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3', 'Elasticsearch_6.4', 'Elasticsearch_6.5', 'Elasticsearch_6.7', 'Elasticsearch_6.8']}
  $.CompatibleVersions[7]: expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.4', ...}
  $.CompatibleVersions[11]: expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_7.1', ...}
  $.CompatibleVersions[17]: expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']}

Cause 2 — es ListInstanceTypeDetails, fixture es-engine-version-and-instance-catalog step task#6, expected 400 / actual 400, $.message:
  expected 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... Elasticsearch_1.5]'
  got      'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, OpenSearch_3.3, OpenSearch_3.1, OpenSearch_2.19, ... Elasticsearch_1.5]'
  (identical except for the leading, non-existent OpenSearch_3.9; 'OpenSearch_99.99' is the request's path value, not part of the fixed text)

Cause 3 — es CreateDomain, fixture opensearch-tag-domain-lifecycle step setup#1, expected 200 / actual 200:
  $.DomainStatus.EngineVersion: expected 'OpenSearch_3.7', got 'OpenSearch_3.9'
  $.DomainStatus.ModifyingProperties[23].PendingValue: expected 'OpenSearch_3.7', got '{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}'

Cause 4 — es DeleteDomain, fixture opensearch-tag-domain-lifecycle step teardown#11, expected 200 / actual 200:
  $.DomainStatus.EngineVersion: expected 'OpenSearch_3.7', got 'OpenSearch_3.9'

Smithy consulted (services/service-com-amazonaws-opensearch-amazonopensearchservice): GetCompatibleVersions (GET /2021-01-01/opensearch/compatibleVersions, output CompatibleVersions : CompatibleVersionsList); ListInstanceTypeDetails.EngineVersion : VersionString @length 14..18 @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$ (httpLabel); CreateDomainRequest.EngineVersion : VersionString (optional, same constraints) -> DomainStatus; DeleteDomain -> DomainStatus. The model constrains the version's SHAPE only, so which versions are offered is recorded behavior.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture es-engine-version-and-instance-catalog step task#2 — GET /2021-01-01/opensearch/compatibleVersions on the es endpoint. Compare CompatibleVersions element by element against the recorded matrix; the OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.1 and OpenSearch_2.19 source rows are missing and every later element is displaced.
3. Cause 2: replay fixture es-engine-version-and-instance-catalog step task#6 — GET /2021-01-01/opensearch/instanceTypeDetails/OpenSearch_99.99. The 400 body's message lists OpenSearch_3.9 ahead of OpenSearch_3.7 in 'allowed Versions are: [...]'.
4. Cause 3: replay fixture opensearch-tag-domain-lifecycle step setup#1 — POST /2021-01-01/opensearch/domain with no EngineVersion. DomainStatus.EngineVersion comes back 'OpenSearch_3.9' instead of the newest offered version, and ModifyingProperties[23].PendingValue is a DomainEndpointOptions document instead of the pending EngineVersion.
5. Cause 4: replay fixture opensearch-tag-domain-lifecycle step teardown#11 — DELETE /2021-01-01/opensearch/domain/{DomainName}. The returned DomainStatus.EngineVersion is still 'OpenSearch_3.9'.
6. After the fix, re-replay all four fixture#step bindings: es-engine-version-and-instance-catalog#task#2, es-engine-version-and-instance-catalog#task#6, opensearch-tag-domain-lifecycle#setup#1 and opensearch-tag-domain-lifecycle#teardown#11.
