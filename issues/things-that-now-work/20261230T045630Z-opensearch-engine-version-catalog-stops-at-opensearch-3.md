Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-get-compatible-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-get-compatible-versions opensearch-catalog-list-versions
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetCompatibleVersions|2xx->2xx|$.CompatibleVersions[*]
Issue-Key: opensearch|ListVersions|2xx->2xx|$.Versions[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: cd37eae9db51bf4dfb43562f574002becbb0fafa

# opensearch engine-version catalog stops at OpenSearch_3.7, so ListVersions and GetCompatibleVersions omit the newest release (2 causes)

> _Note: this issue was identified against the code base at commit `cd37eae9db51bf4dfb43562f574002becbb0fafa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
The emulator's published Amazon OpenSearch Service engine-version catalog is a release behind the recorded service: its newest engine version is OpenSearch_3.7, so every read derived from that catalog drops OpenSearch_3.9 and the upgrade paths that lead to it. Two recorded catalog reads diverge because of it. This is NOT covered by the open issue 20261228T172127Z-opensearch-published-catalog-reads-serve-emulator-generated-rows.md (instance types and reserved-instance offerings) nor by 20261220T010351Z-cloudformation-opensearch-sns-...-instance-type-catalog-offers-the-opensearch-optimized.md: both concern the instance-type/RI catalogs, not the engine-version catalog, and the replay reports these two clusters as unowned.

Cause 1 of 2: GetCompatibleVersions returns an upgrade matrix that has no OpenSearch_3.9 target and no rows for the newest OpenSearch 3.x sources. Fixture opensearch-catalog-get-compatible-versions, step task#1.
  AWS: GET /2021-01-01/opensearch/compatibleVersions returns 200 with CompatibleVersions, a list of {SourceVersion, TargetVersions} rows covering every currently offered engine version and the versions it can be upgraded to. Smithy (com-amazonaws-opensearch-amazonopensearchservice): GetCompatibleVersions input DomainName (httpQuery domainName, @length 3..28, @pattern ^[a-z][a-z0-9\-]+$), output CompatibleVersions -> CompatibleVersionsList, errors BaseException/DisabledOperationException/InternalException/ResourceNotFoundException/ValidationException. The model constrains neither the version strings nor the matrix contents, so the specific rows are recorded behavior only: the recording's matrix includes the rows OpenSearch_3.7 -> [OpenSearch_3.9], OpenSearch_3.5 -> [OpenSearch_3.7, OpenSearch_3.9], OpenSearch_3.3 -> [OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9], OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9] and OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9].
  Emulator: status is 200, but the matrix body differs: 5 recorded rows are absent and 4 rows the recording does not contain are served. Every absent row is one whose TargetVersions include OpenSearch_3.9, and the emulator's own OpenSearch_2.19 row stops at OpenSearch_3.7 (served: OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7]). The positions the replay flags are $.CompatibleVersions[5], [7], [11], [17], [19] (recorded rows missing) and $.CompatibleVersions[29], [30], [31], [32] (rows served that the recording does not have).
  Why: a client that asks which versions a domain may be upgraded to is told the newest reachable version is OpenSearch_3.7. An UpgradeDomain to the newest release is therefore never attempted, or is rejected as an unsupported path, and version-pinning/upgrade-planning logic silently plans one release short of what AWS offers.
  Fix: the opensearch engine-version catalog that backs the compatible-version matrix, and the GetCompatibleVersions handler that derives rows from it — the catalog must carry the same version set the version list publishes, and every source version must list all newer reachable versions including the newest one.
  Traces: opensearch-catalog-get-compatible-versions#task#1.

Cause 2 of 2: ListVersions omits the newest engine version from the published version list. Fixture opensearch-catalog-list-versions, step task#1.
  AWS: GET /2021-01-01/opensearch/versions returns 200 with Versions, the list of engine versions the service offers, newest first. Smithy: ListVersions input MaxResults (httpQuery maxResults, @range max 100, default 0) and NextToken (httpQuery nextToken), output Versions -> VersionList plus NextToken, paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults}; errors BaseException/InternalException/ResourceNotFoundException/ValidationException. The member is an unconstrained string, so the contents are recorded behavior only: the recording's first element is OpenSearch_3.9.
  Emulator: status is 200 but $.Versions[0] is OpenSearch_3.7 — the recorded newest version OpenSearch_3.9 is not present anywhere in the list, so the published catalog's head is the previous release.
  Why: a client enumerating the offered engine versions to choose one for CreateDomain, or to validate a requested EngineVersion, never sees the newest release and cannot create a domain on it; discovery-driven tooling pins the whole account a release behind.
  Fix: the opensearch engine-version catalog/state that ListVersions serializes — the same catalog Cause 1 reads, so both causes must be closed together.
  Traces: opensearch-catalog-list-versions#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (135 fixtures, 811 steps, 688 passed, 123 mismatched, score 84.8%). Two unowned mismatch clusters, both service=opensearch, both with empty stub_path and empty owned_by:

1) fixture opensearch-catalog-get-compatible-versions step task#1, operation GetCompatibleVersions, verdict mismatch, expected status 200, actual status 200.
   divergence_key: service=opensearch|GetCompatibleVersions|status=200->200|keys=$.CompatibleVersions[11],$.CompatibleVersions[17],$.CompatibleVersions[19],$.CompatibleVersions[29],$.CompatibleVersions[30],$.CompatibleVersions[31],$.CompatibleVersions[32],$.CompatibleVersions[5],$.CompatibleVersions[7]
   Expected vs actual, as reported:
     $.CompatibleVersions[5]: missing (expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3', 'Elasticsearch_6.4', 'Elasticsearch_6.5', 'Elasticsearch_6.7', 'Elasticsearch_6.8']})
     $.CompatibleVersions[7]: missing (expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_6.4', ...})
     $.CompatibleVersions[11]: missing (expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_7.1', ...})
     $.CompatibleVersions[17]: missing (expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']})
     $.CompatibleVersions[19]: missing (expected {'SourceVersion': 'OpenSearch_3.7', 'TargetVersions': ['OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.2', 'TargetVersions': ['OpenSearch_1.3']})
     $.CompatibleVersions[29]: extra (got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']}) — the emulator's own newest-source row, truncated one release short
   Net effect: no row anywhere in the emulator's matrix names OpenSearch_3.9 as a target.

2) fixture opensearch-catalog-list-versions step task#1, operation ListVersions, verdict mismatch, expected status 200, actual status 200.
   divergence_key: service=opensearch|ListVersions|status=200->200|keys=$.Versions[0]
   detail: $.Versions[0]: missing (expected 'OpenSearch_3.9', got 'OpenSearch_3.7')

Both clusters agree on the same root cause: the catalog's newest engine version is OpenSearch_3.7 where the recorded service offers OpenSearch_3.9.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture opensearch-catalog-list-versions, step task#1: GET /2021-01-01/opensearch/versions. Observe 200 with $.Versions[0] == 'OpenSearch_3.7' and no 'OpenSearch_3.9' entry anywhere in Versions; the recording's list begins with 'OpenSearch_3.9'.
3. Replay fixture opensearch-catalog-get-compatible-versions, step task#1: GET /2021-01-01/opensearch/compatibleVersions. Observe 200 with a CompatibleVersions matrix in which no row lists 'OpenSearch_3.9' in TargetVersions, the OpenSearch_2.19 row ends at 'OpenSearch_3.7', and the recorded rows for sources OpenSearch_3.1/3.3/3.5/3.7 are absent (replay flags $.CompatibleVersions[5], [7], [11], [17], [19] missing and [29]-[32] extra).
4. After the fix, re-replay both fixture steps: opensearch-catalog-get-compatible-versions#task#1 and opensearch-catalog-list-versions#task#1.
