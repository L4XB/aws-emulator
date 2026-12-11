Issue-Source: trace-sweep-divergence
Issue-Trace: domain-upgrade-eligibility-check-history
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: domain-upgrade-eligibility-check-history opensearch-domain-tls-policy-change-and-upgrade-eligibility
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|DescribeDomain|2xx->2xx|$.DomainStatus.Endpoint
Issue-Key: es|DescribeDomains|2xx->2xx|$.DomainStatusList[*].Endpoint
Issue-Related: 20261209T121148Z-es-domain-reads-omit-catalogoptions-and-report-the.md
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 1629d1acb69041c58a010693cb52d5fe76552c5e

# es domain reads omit DomainStatus.CatalogOptions and default the off-peak window start hour to 5

> _Note: this issue was identified against the code base at commit `1629d1acb69041c58a010693cb52d5fe76552c5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
The domain read projection served on the `es` endpoint (OpenSearch Service, sdkId OpenSearch, endpointPrefix/arnNamespace `es`, apiVersion 2021-01-01, restJson1) diverges from AWS in two independent ways on both the single-domain and the multi-domain read path. This issue bundles 2 net-new causes; both must be closed.

Cause 1 of 2 — DescribeDomain (fixture `domain-upgrade-eligibility-check-history`, step `task#2`).
AWS: Smithy model `services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json`. `DescribeDomain` -> `DescribeDomainResponse.DomainStatus` (required) targets `DomainStatus`, which binds member `CatalogOptions` -> `CatalogOptions` ("The catalog options for the domain."). `CatalogOptions` has a required `Enabled` boolean and an optional `Catalog` -> `CatalogConfiguration`. AWS populates `CatalogOptions` on every domain read, carrying `Enabled` false and no `Catalog` for a domain that publishes nothing to a data catalog; the recorded response shows exactly that structure present. Separately, `DomainStatus.OffPeakWindowOptions` -> `OffPeakWindowOptions.OffPeakWindow` -> `OffPeakWindow.WindowStartTime` -> `WindowStartTime` with required `Hours` (range 0..23, UTC, 24-hour) and required `Minutes` (0..59). The `OffPeakWindow` doc states the rule: "If you don't specify a window start time, it defaults to 10:00 P.M. local time." For the recorded Region (us-west-2, local standard time UTC-8) that default start time is 06:00 UTC, so a domain created without an explicit off-peak window must read back `WindowStartTime.Hours` = 6, `Minutes` = 0. The requirement is the rule (10:00 P.M. Region-local, expressed in UTC), not the literal number from one recording.
Emulator: the response omits `$.DomainStatus.CatalogOptions` entirely (replay: `missing`, expected `{'Catalog': None, 'Enabled': False}`, got None), and serves `$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours` = 5 where AWS serves 6 (replay: `value_mismatch`). HTTP status matches (200 both sides).
Why: a client that reads `CatalogOptions.Enabled` to decide whether a domain already publishes to an S3 Tables catalog dereferences an absent structure and either crashes or silently treats "catalog integration unknown" as "not applicable"; SDK models mark `CatalogOptions.Enabled` required inside the structure, so round-tripping the read into an `UpdateDomainConfig` loses the setting. The off-peak hour is the window during which OpenSearch Service applies mandatory configuration changes, so a caller that schedules its own maintenance, blackout or load test around the reported window plans against a window one hour earlier than the one AWS would actually use, and any assertion that an unspecified window equals the documented 10:00 P.M. Region-local default fails.
Fix: the DescribeDomain handler's DomainStatus projection must emit `CatalogOptions` with `Enabled` = false (and `Catalog` absent) whenever the domain has no catalog integration rather than skipping the member, and the domain-state default for the off-peak window must be derived from the documented 10:00 P.M. Region-local rule converted to UTC instead of the currently hard-coded hour.
Traces: `domain-upgrade-eligibility-check-history#task#2` (cluster also covers `#task#7`).

Cause 2 of 2 — DescribeDomains (fixture `opensearch-domain-tls-policy-change-and-upgrade-eligibility`, step `task#2`).
AWS: same model; `DescribeDomains` (POST /2021-01-01/opensearch/domain-info) -> `DescribeDomainsResponse.DomainStatusList` (required) is a list of the same `DomainStatus` shape, so each element carries the same `CatalogOptions` member and the same documented off-peak-window default.
Emulator: `$.DomainStatusList[0].CatalogOptions` is `missing` (expected `{'Catalog': None, 'Enabled': False}`, got None) and `$.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours` is 5 where AWS serves 6. Status 200 on both sides.
Why: the batch read path is the one clients use to inventory many domains at once, so the same two gaps are reproduced per element — an inventory built from DescribeDomains reports every domain as having no catalog information at all and every off-peak window an hour early.
Fix: the multi-domain read must share one DomainStatus serializer with the single-domain read so the `CatalogOptions` member and the off-peak default are produced once, in the projection, rather than per handler.
Traces: `opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2`.

Not filed here (deliberately): the same two clusters also report `$.DomainStatus.Endpoint` / `$.DomainStatusList[0].Endpoint` as `host_not_own` (recorded `search-<domain>-<id>.us-west-2.es.amazonaws.com` vs served `search-<domain>-<id>.us-west-2.es.localhost`). That is a host/generated-id difference of the environment, not a wire requirement, and the unserved-endpoint behavior is already tracked by open issues such as `20261210T235017Z-logs-opensearch-a-domain-s-published-endpoint-host.md`. Two further clusters in this corpus (`esdef-create-domain-gp3-server-defaults#task#2` for DescribeDomain and `#task#3` for CreateDomain) report ONLY that Endpoint host difference and are therefore not bundled here.

Related but not covering this: `20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md` describes omitted modeled members on domain/index reads, but it is filed under the `opensearch` service token and does not carry the replay keys for these `es` steps, so the replay report lists these clusters as unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cause 1 — fixture `domain-upgrade-eligibility-check-history`, step `task#2`, service `es`, operation `DescribeDomain`, verdict mismatch, expected_status 200 / actual_status 200:
  $.DomainStatus.CatalogOptions: missing (expected {'Catalog': None, 'Enabled': False}, got None)
  $.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 6, got 5)
  $.DomainStatus.Endpoint: host_not_own (environment difference, not filed)
  divergence_key: service=es|DescribeDomain|status=200->200|keys=$.DomainStatus.CatalogOptions,$.DomainStatus.Endpoint,$.DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
  affected (2): domain-upgrade-eligibility-check-history#task#2, domain-upgrade-eligibility-check-history#task#7

Cause 2 — fixture `opensearch-domain-tls-policy-change-and-upgrade-eligibility`, step `task#2`, service `es`, operation `DescribeDomains`, verdict mismatch, expected_status 200 / actual_status 200:
  $.DomainStatusList[0].CatalogOptions: missing (expected {'Catalog': None, 'Enabled': False}, got None)
  $.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours: value_mismatch (expected 6, got 5)
  $.DomainStatusList[0].Endpoint: host_not_own (environment difference, not filed)
  divergence_key: service=es|DescribeDomains|status=200->200|keys=$.DomainStatusList[0].CatalogOptions,$.DomainStatusList[0].Endpoint,$.DomainStatusList[0].OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours
  affected (1): opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#2

Model evidence (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json):
  DomainStatus.CatalogOptions -> CatalogOptions {Enabled: Boolean (required), Catalog: CatalogConfiguration}
  WindowStartTime.Hours: long, required, default 0, @range min 0 max 23, "start hour of the window in Coordinated Universal Time (UTC)"
  OffPeakWindow doc: "If you don't specify a window start time, it defaults to 10:00 P.M. local time."  (us-west-2 local standard time UTC-8 -> 06:00 UTC)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Cause 1: replay fixture `domain-upgrade-eligibility-check-history` and inspect step `task#2` (also `task#7`). It creates an OpenSearch domain with no explicit CatalogOptions and no explicit OffPeakWindowOptions, then calls `GET /2021-01-01/opensearch/domain/{DomainName}` (DescribeDomain) on the `es` endpoint. Compare the 200 body against the recording: `DomainStatus.CatalogOptions` is absent where AWS returns `{"Enabled": false}`, and `DomainStatus.OffPeakWindowOptions.OffPeakWindow.WindowStartTime.Hours` is 5 where AWS returns 6 (10:00 P.M. us-west-2 local = 06:00 UTC).
3. Cause 2: replay fixture `opensearch-domain-tls-policy-change-and-upgrade-eligibility` and inspect step `task#2`, which calls `POST /2021-01-01/opensearch/domain-info` (DescribeDomains). The same two gaps appear on `DomainStatusList[0]`.
4. Re-replay both fixture steps after the fix; both must match on `CatalogOptions` and on the off-peak `WindowStartTime` (the `Endpoint` host difference is expected to remain and is out of scope here).
