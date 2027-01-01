Issue-Source: trace-sweep-divergence
Issue-Trace: es-engine-version-and-instance-catalog
Issue-Step: task#2
Issue-Severity: MEDIUM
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
Issue-Commit: a4a4f0dec165d5a06708afb97f7ba798710166b9

# es engine-version catalog advertises OpenSearch_3.9, a version AWS does not offer

> _Note: this issue was identified against the code base at commit `a4a4f0dec165d5a06708afb97f7ba798710166b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
The emulator's es/OpenSearch engine-version reference catalog contains an engine version, OpenSearch_3.9, that the recorded service does not offer (the recorded catalog tops out at OpenSearch_3.7). That one stale catalog leaks into four different reads: the compatible-upgrade-target rows, the unsupported-version refusal message, and the server-assigned default EngineVersion a domain is created with and keeps reporting. 4 causes, all in the es service.

Cause 1 of 4: GetCompatibleVersions serves upgrade-target rows that do not match the service's catalog.
AWS: Smithy (opensearch model) GetCompatibleVersions -> GET /2021-01-01/opensearch/compatibleVersions, output CompatibleVersions: CompatibleVersionsList; the model does not enumerate the rows, so recorded behavior only. The recording shows one row per upgradable SourceVersion whose TargetVersions list holds exactly the versions AWS can upgrade that source to, and the newest version any row names is OpenSearch_3.7 — e.g. SourceVersion OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7], OpenSearch_3.5 -> [OpenSearch_3.7], OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7], OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7].
Emulator: answers 200 but none of those four recorded rows appear anywhere in its CompatibleVersions list; the positions they occupy in the recording are filled by the older Elasticsearch/OpenSearch_1.x rows instead, i.e. the recent-OpenSearch rows the emulator serves carry a different TargetVersions set (consistent with the extra OpenSearch_3.9 target this catalog holds, see causes 2-4).
Why: a client that reads GetCompatibleVersions to choose an upgrade target is offered a target that does not exist, or is not offered the target AWS would accept, so the UpgradeDomain call it plans is either impossible or wrongly rejected.
Fix: the GetCompatibleVersions handler's backing engine-version/upgrade-path catalog in the es service crate.
Traces: es-engine-version-and-instance-catalog#task#2.

Cause 2 of 4: the ListInstanceTypeDetails unsupported-version refusal enumerates a version AWS does not support.
AWS: Smithy ListInstanceTypeDetails -> GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, EngineVersion @required @length(min 14, max 18) @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$; a pattern-conforming but unsupported version is refused 400. Recorded message: "Unsupported Version: <requested version>, allowed Versions are: [<every supported engine version, newest first>]". Fixed text: "Unsupported Version: ", ", allowed Versions are: [", "]" and the ", " separator. Variable parts: the version taken from the request's path label, and the allowed-version list taken from the service's engine-version catalog — the recording's list runs OpenSearch_3.7 down to Elasticsearch_1.5.
Emulator: the status (400) and the error code match; only the message diverges — it emits the same sentence with OpenSearch_3.9 prepended to the allowed-version list.
Why: a client or operator reading the refusal is told OpenSearch_3.9 is selectable; requesting it against AWS fails, and a test asserting the advertised version set disagrees with the service.
Fix: the shared engine-version catalog the ListInstanceTypeDetails validation renders its allowed-version list from.
Traces: es-engine-version-and-instance-catalog#task#6.

Cause 3 of 4: CreateDomain's server-assigned default EngineVersion is the nonexistent OpenSearch_3.9.
AWS: Smithy CreateDomain -> POST /2021-01-01/opensearch/domain; EngineVersion is OPTIONAL, so when the request omits it the service assigns the current default, which the recording shows as the newest version the catalog actually offers, OpenSearch_3.7, and reports it in DomainStatus.EngineVersion. The recording also shows the EngineVersion entry of DomainStatus.ModifyingProperties carrying that same version string as its PendingValue.
Emulator: answers 200 with DomainStatus.EngineVersion 'OpenSearch_3.9'; at the ModifyingProperties position where the recording carries PendingValue 'OpenSearch_3.7' the emulator instead carries a DomainEndpointOptions document ({"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}), so the EngineVersion entry of that list is absent/shifted as well.
Why: every client that creates a domain without pinning a version records an engine version that does not exist, and any follow-up keyed on it (upgrade eligibility, instance-type listing, plugin compatibility) resolves against a version the service has never published.
Fix: the default-version selection in the CreateDomain handler and the ModifyingProperties projection of domain state.
Traces: opensearch-tag-domain-lifecycle#setup#1.

Cause 4 of 4: DeleteDomain's returned DomainStatus repeats the nonexistent engine version.
AWS: Smithy DeleteDomain -> DELETE /2021-01-01/opensearch/domain/{DomainName}, output DomainStatus; the deleted domain is echoed with the attributes it was created with, so DomainStatus.EngineVersion is the version the domain actually ran (recorded: OpenSearch_3.7).
Emulator: answers 200 with DomainStatus.EngineVersion 'OpenSearch_3.9' — the same stale catalog default, carried through the domain's whole lifecycle to its deletion echo.
Why: a client reconciling a teardown against the version it believes the domain ran sees a version it never requested and that the service does not offer.
Fix: follows cause 3 — the stored domain's EngineVersion, serialized by the DeleteDomain handler's DomainStatus projection.
Traces: opensearch-tag-domain-lifecycle#teardown#11.

No open issue covers this: the open es/opensearch issues touching these operations are scoped elsewhere — '20270101T170514Z-es-package-catalog-reads-diverge-again-describepackages-truncated.md' and '20270101T173712Z-opensearch-package-catalog-per-version-plugin-and-configuration.md' cover the package catalog, '20270101T170502Z-opensearch-6-net-new-causes-a-created-package.md' covers resources never reported settled, and '20270101T035916Z-es-upgradedomain-upgradeid-form-and-the-server-assigned.md' covers server-assigned UpgradeId/off-peak-window values.

## Evidence
Replay of simparity-wire-aws-v1 (135 fixtures, 811 steps, 688 passed, 123 mismatched).

Cause 1 — es-engine-version-and-instance-catalog#task#2, GetCompatibleVersions, expected 200 / actual 200:
  $.CompatibleVersions[5]: missing (expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.2', ...})
  $.CompatibleVersions[7]: missing (expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_6.4', ...})
  $.CompatibleVersions[11]: missing (expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'Elasticsearch_7.1', ...})
  $.CompatibleVersions[17]: missing (expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']}, got {'SourceVersion': 'OpenSearch_1.0', ...})

Cause 2 — es-engine-version-and-instance-catalog#task#6, ListInstanceTypeDetails, expected 400 / actual 400, $.message value_mismatch:
  expected 'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.7, OpenSearch_3.5, ... Elasticsearch_1.5]'
  actual   'Unsupported Version: OpenSearch_99.99, allowed Versions are: [OpenSearch_3.9, OpenSearch_3.7, OpenSearch_3.5, ... Elasticsearch_1.5]'
  (identical apart from the leading OpenSearch_3.9 entry)

Cause 3 — opensearch-tag-domain-lifecycle#setup#1, CreateDomain, expected 200 / actual 200:
  $.DomainStatus.EngineVersion: value_mismatch (expected 'OpenSearch_3.7', got 'OpenSearch_3.9')
  $.DomainStatus.ModifyingProperties[23].PendingValue: value_mismatch (expected 'OpenSearch_3.7', got '{"CustomEndpointEnabled":false,"EnforceHTTPS":false,"TLSSecurityPolicy":"Policy-Min-TLS-1-2-2019-07"}')

Cause 4 — opensearch-tag-domain-lifecycle#teardown#11, DeleteDomain, expected 200 / actual 200:
  $.DomainStatus.EngineVersion: value_mismatch (expected 'OpenSearch_3.7', got 'OpenSearch_3.9')

None of these four clusters carries a stub_path or an owned_by entry in the replay report.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: fixture es-engine-version-and-instance-catalog, step task#2 — GET /2021-01-01/opensearch/compatibleVersions and compare the CompatibleVersions rows with the recording (the OpenSearch_3.3/3.5/3.1/2.19 source rows are absent).
4. Cause 2: same fixture, step task#6 — GET /2021-01-01/opensearch/instanceTypeDetails/OpenSearch_99.99 and read the 400 message's allowed-version list (OpenSearch_3.9 is listed).
5. Cause 3: fixture opensearch-tag-domain-lifecycle, step setup#1 — POST /2021-01-01/opensearch/domain with no EngineVersion and read DomainStatus.EngineVersion (OpenSearch_3.9) and the ModifyingProperties EngineVersion entry.
6. Cause 4: same fixture, step teardown#11 — DELETE /2021-01-01/opensearch/domain/{DomainName} and read DomainStatus.EngineVersion (OpenSearch_3.9).
