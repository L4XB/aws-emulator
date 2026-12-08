Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-cache-parameter-group-workflow
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-cache-parameter-group-workflow elasticache-catalog-describe-reserved-cache-nodes-offerings elasticache-catalog-describe-service-updates
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].AllowedValues
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].DataType
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].Description
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].IsModifiable
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].MinimumEngineVersion
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterName
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterValue
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].Source
Issue-Key: elasticache|DescribeReservedCacheNodesOfferings|2xx->2xx|$.DescribeReservedCacheNodesOfferingsResponse.DescribeReservedCacheNodesOfferingsResult.ReservedCacheNodesOfferings.ReservedCacheNodesOffering[*]
Issue-Key: elasticache|DescribeServiceUpdates|2xx->2xx|$.DescribeServiceUpdatesResponse.DescribeServiceUpdatesResult.ServiceUpdates.ServiceUpdate[*]
Issue-Related: 20261208T133103Z-elasticache-describecacheparameters-serves-a-placeholder-engine-default-parameter.md
Issue-Commit: 7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9

# ElastiCache reference-data reads return synthesised catalogs and lose the user Source flag

> _Note: this issue was identified against the code base at commit `7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
Three ElastiCache read operations answer 200 with bodies built from the emulator's own invented reference data rather than the service's catalogs, and in one of them the parameter-group state machine also fails to mark a modified parameter as user-supplied. Values quoted are the recorded examples; the requirement is the catalog/flag AWS serves, not these literals (offering ids and generated names are per-run and are NOT requirements).

This bundle carries 4 causes.

Cause 1 of 4: DescribeCacheParameters on a customer cache parameter group serves a substituted parameter table.
  AWS: Smithy: DescribeCacheParameters -> CacheParameterGroupDetails{Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters}; errors CacheParameterGroupNotFoundFault (404 / CacheParameterGroupNotFound), InvalidParameterCombination (400), InvalidParameterValue (400). The catalog's contents are recorded behavior only. The recording returns 200 whose Parameters list carries AWS's engine parameters, e.g. ParameterName 'maxmemory-policy' with DataType 'string', AllowedValues 'volatile-lru,allkeys-lru,volatile-lfu,allkeys-lfu,volatile-random,allkeys-random,volatile-ttl,noeviction' and Description 'Max memory policy.'; the Lua-timeout parameter with AllowedValues '5000' and Description 'Max execution time of a Lua script in milliseconds. 0 for unlimited execution without warnings.'; the client-limit parameter with AllowedValues '1-65000' and Description 'The maximum number of Redis clients.'; and a parameter at the same ordinal with IsModifiable 'false' and ParameterValue '-2'.
  Emulator: 200, but at the same ordinals it serves a different, re-worded table: ParameterName 'maxmemory-eviction-tenacity' with DataType 'integer' and AllowedValues '0-100' where AWS has 'maxmemory-policy'/'string'; Descriptions rewritten ('How long, in milliseconds, a Lua script may run before the node starts answering other clients with BUSY.' for AWS's 'Max execution time of a Lua script in milliseconds. 0 for unlimited execution without warnings.'; 'The maximum number of client connections a node accepts.' for AWS's 'The maximum number of Redis clients.'); AllowedValues omitted entirely where AWS publishes one (expected '5000' -> None, expected '1-65000' -> None); and IsModifiable 'false'->'true' with ParameterValue '-2'->'128'.
  Why: a client that drives ModifyCacheParameterGroup reads this list to learn which parameters exist, which are modifiable and what values are legal. Against this table it offers parameters the engine does not have, believes a non-modifiable parameter can be changed, and validates values against the wrong AllowedValues (or against none, since AllowedValues is missing).
  Fix: the ElastiCache parameter catalog consulted by the DescribeCacheParameters handler and its response builder.
  Traces: elasticache-cache-parameter-group-workflow#task#5.

Cause 2 of 4: after a parameter is modified, DescribeCacheParameters still reports Source 'system' instead of 'user'.
  AWS: recorded behavior only (Parameter.Source is a plain String in the model). AWS marks a parameter whose value the customer set through ModifyCacheParameterGroup with Source 'user', leaving untouched parameters at 'system'; the recording for this step shows Source 'user' on the modified parameters.
  Emulator: 200, but the modified parameters still carry Source 'system' ($...Parameters.Parameter[41].Source and Parameter[42].Source: expected 'user', got 'system'), alongside the same catalog drift as Cause 1.
  Why: Source is how a client distinguishes engine defaults from the operator's own overrides — it is what consoles and drift-detection tooling use to show 'modified' parameters and what reset/compare logic keys on. With Source pinned to 'system' a modification is invisible after the fact, so a client re-applies or wrongly resets it.
  Fix: the cache-parameter-group state (ModifyCacheParameterGroup must record the override and set the parameter's Source to 'user') and the DescribeCacheParameters handler that projects it.
  Traces: elasticache-cache-parameter-group-workflow#task#7.

Cause 3 of 4: DescribeReservedCacheNodesOfferings serves an offering catalog whose pricing does not match AWS's, and formats its Double members without a decimal point.
  AWS: Smithy: DescribeReservedCacheNodesOfferings -> ReservedCacheNodesOfferingMessage{Marker, ReservedCacheNodesOfferings}; errors ReservedCacheNodesOfferingNotFoundFault (404 / ReservedCacheNodesOfferingNotFound), InvalidParameterCombination (400), InvalidParameterValue (400). Catalog contents are recorded behavior only. The recording returns 200 where, for a given CacheNodeType/ProductDescription/Duration, each OfferingType is paired with the matching price triple: a 'No Upfront' offering has FixedPrice '0.0', UsagePrice '0.0' and a non-zero Hourly RecurringChargeAmount, while an 'All Upfront' offering has a non-zero FixedPrice and RecurringChargeAmount '0.0'. Double members are rendered with a decimal point ('0.0', '1146.0').
  Emulator: 200 with a different catalog: for the same cache.r6g.large / redis / 31536000 query it serves an 'All Upfront' offering with FixedPrice '1261.44' where the recording's All-Upfront price is '1146.0', a 'No Upfront' offering with Hourly RecurringChargeAmount '0.18' where the recording has '0.141', the offerings in a different order, and every Double member serialized without a decimal point ('0' instead of '0.0').
  Why: a client pricing a reservation reads FixedPrice/UsagePrice/RecurringCharges to choose an offering; wrong price triples make it pick and quote the wrong one. The '0' vs '0.0' rendering is a serializer defect in its own right: strict parsers and golden-output comparisons of the Query/XML payload see a different scalar form than AWS emits for a Double.
  Fix: the ElastiCache reserved-cache-node offering catalog behind the DescribeReservedCacheNodesOfferings handler, and the Query/XML serializer's Double rendering. (ReservedCacheNodesOfferingId values differ per run and are not a requirement.)
  Traces: elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1 (cluster also covers task#2, task#3).

Cause 4 of 4: DescribeServiceUpdates serves a single invented update instead of the ElastiCache service-update catalog.
  AWS: Smithy: DescribeServiceUpdates -> ServiceUpdatesMessage{Marker, ServiceUpdates}; input ServiceUpdateName, ServiceUpdateStatus (list, @length max 3), MaxRecords, Marker; errors ServiceUpdateNotFoundFault (404), InvalidParameterCombination (400), InvalidParameterValue (400). Catalog contents are recorded behavior only. The recording returns 200 with a long ServiceUpdates list (indices 0..72 are reported divergent, so on the order of 73 entries) made of real ElastiCache updates — engine EOL / major-version updates and security updates across redis, valkey and memcached — e.g. ServiceUpdateName 'elasticache-redis-oss-v6-eol-replication-groups' with Engine 'redis', EngineVersion 'redis 6.x', ServiceUpdateType 'engine-major-version-update', ServiceUpdateSeverity 'important', ServiceUpdateStatus 'available', AutoUpdateAfterRecommendedApplyByDate 'false', EstimatedUpdateTime '30 minutes per node', and a companion '...-cache-clusters' entry.
  Emulator: 200 with a catalog that shares none of those entries; the first member it serves is ServiceUpdateName 'elasticache-memcached-security-update-001', Engine 'memcached', EngineVersion '1.6.22', ServiceUpdateType 'security-update', ServiceUpdateSeverity 'critical', ServiceUpdateStatus 'expired', AutoUpdateAfterRecommendedApplyByDate 'true', EstimatedUpdateTime '15 minutes', and every one of the recording's ~73 entries is reported 'missing ... got {...}'.
  Why: a client that audits pending maintenance lists service updates and then calls BatchApplyUpdateAction on the ones it finds. Against this catalog it sees one expired memcached security update and no engine-EOL or version-upgrade work at all, so it reports a fleet as fully patched and any apply it attempts names an update that does not exist. ServiceUpdateStatus filtering is also unexercisable when the only entry is 'expired'.
  Fix: the ElastiCache service-update catalog behind the DescribeServiceUpdates handler (it must carry the engine-EOL / major-version-update and security-update families for redis, valkey and memcached, with ServiceUpdateStatus derived from the release/end/recommended-apply-by dates). Hypothesis: the handler is backed by a single hand-written sample row rather than a catalog table. Note the recorded ServiceUpdateReleaseDate/EndDate/RecommendedApplyByDate values are one recording's data, not fixed text.
  Traces: elasticache-catalog-describe-service-updates#task#1.

No open issue covers these: the open ElastiCache issues concern endpoint hosts/ports, slow-log record contents, engine command families, shard-reconfiguration conflicts and CloudFormation resource types.

## Evidence
Replay of trace set simparity-wire-aws-v1. All four clusters are verdict 'mismatch' with expected_status 200 and actual_status 200 — the divergence is wholly in the response body.

Cause 1 — elasticache-cache-parameter-group-workflow#task#5, DescribeCacheParameters:
  $...Parameters.Parameter[38].IsModifiable: expected 'false', got 'true'
  $...Parameters.Parameter[38].ParameterValue: expected '-2', got '128'
  $...Parameters.Parameter[39].AllowedValues: expected '5000', got None
  $...Parameters.Parameter[39].Description: expected 'Max execution time of a Lua script in milliseconds. 0 for unlimited execution without warnings.', got 'How long, in milliseconds, a Lua script may run before the node starts answering other clients with BUSY.'
  $...Parameters.Parameter[40].AllowedValues: expected '1-65000', got None
  $...Parameters.Parameter[40].Description: expected 'The maximum number of Redis clients.', got 'The maximum number of client connections a node accepts.'
  $...Parameters.Parameter[41].ParameterName: expected 'maxmemory-policy', got 'maxmemory-eviction-tenacity'
  $...Parameters.Parameter[41].DataType: expected 'string', got 'integer'
  $...Parameters.Parameter[41].AllowedValues: expected 'volatile-lru,allkeys-lru,volatile-lfu,allkeys-lfu,volatile-random,allkeys-random,volatile-ttl,noeviction', got '0-100'
  $...Parameters.Parameter[41].Description: expected 'Max memory policy.', got 'How much effort, as a percentage, is spent evicting keys when the data stored reaches maxmemory.'
  (divergence continues through Parameter[64])

Cause 2 — elasticache-cache-parameter-group-workflow#task#7, DescribeCacheParameters, same fixture after the modify step:
  $...Parameters.Parameter[41].Source: expected 'user', got 'system'
  $...Parameters.Parameter[42].Source: expected 'user', got 'system'
  (plus the same catalog drift as task#5)

Cause 3 — elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1 (cluster also task#2, task#3), DescribeReservedCacheNodesOfferings; ReservedCacheNodesOffering[0..5] all reported missing:
  expected [0] = {'Duration': '31536000', 'UsagePrice': '0.0', 'CacheNodeType': 'cache.r6g.large', 'OfferingType': 'No Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.141'}}, 'FixedPrice': '0.0', 'ProductDescription': 'redis'}
  actual   [0] = {'CacheNodeType': 'cache.r6g.large', 'Duration': '31536000', 'FixedPrice': '1261.44', 'UsagePrice': '0', 'ProductDescription': 'redis', 'OfferingType': 'All Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0', 'RecurringChargeFrequency': 'Hourly'}}}
  expected [1] = {'Duration': '31536000', 'UsagePrice': '0.0', 'CacheNodeType': 'cache.r6g.large', 'OfferingType': 'All Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.0'}}, 'FixedPrice': '1146.0', 'ProductDescription': 'redis'}
  actual   [1] = {'CacheNodeType': 'cache.r6g.large', 'Duration': '31536000', 'FixedPrice': '0', 'UsagePrice': '0', 'ProductDescription': 'redis', 'OfferingType': 'No Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0.18', 'RecurringChargeFrequency': 'Hourly'}}}
  Note both the price/OfferingType pairing and the Double rendering ('0.0'/'1146.0' vs '0'/'1261.44').

Cause 4 — elasticache-catalog-describe-service-updates#task#1, DescribeServiceUpdates; ServiceUpdate[0..72] all reported missing:
  expected [0] = {'ServiceUpdateName': 'elasticache-redis-oss-v6-eol-replication-groups', 'Engine': 'redis', 'EngineVersion': 'redis 6.x', 'ServiceUpdateType': 'engine-major-version-update', 'ServiceUpdateSeverity': 'important', 'ServiceUpdateStatus': 'available', 'AutoUpdateAfterRecommendedApplyByDate': 'false', 'EstimatedUpdateTime': '30 minutes per node', 'ServiceUpdateReleaseDate': '2026-09-30T21:00:00Z', 'ServiceUpdateRecommendedApplyByDate': '2027-02-20T20:59:59Z', 'ServiceUpdateEndDate': '2027-09-25T20:59:59Z', 'ServiceUpdateDescription': 'ElastiCache for Redis OSS major version upgrade. ...'}
  actual   [0] = {'ServiceUpdateName': 'elasticache-memcached-security-update-001', 'Engine': 'memcached', 'EngineVersion': '1.6.22', 'ServiceUpdateType': 'security-update', 'ServiceUpdateSeverity': 'critical', 'ServiceUpdateStatus': 'expired', 'AutoUpdateAfterRecommendedApplyByDate': 'true', 'EstimatedUpdateTime': '15 minutes', ...}
  expected [1] = the companion 'elasticache-redis-oss-v6-eol-cache-clusters' entry.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Cause 1: fixture elasticache-cache-parameter-group-workflow, step task#5 — a Query-protocol DescribeCacheParameters on the fixture's cache parameter group. Compare Parameters.Parameter[38..64] with the recording: ParameterName/DataType/AllowedValues/Description/IsModifiable/ParameterValue diverge and AllowedValues is dropped where AWS publishes one.
4. Cause 2: same fixture, step task#7 — the DescribeCacheParameters that follows the ModifyCacheParameterGroup step. Observe the modified parameters still report Source 'system' where the recording has 'user'.
5. Cause 3: fixture elasticache-catalog-describe-reserved-cache-nodes-offerings, step task#1 (cluster also task#2, task#3) — DescribeReservedCacheNodesOfferings for cache.r6g.large / redis. Observe the OfferingType-to-price pairing differs from the recording and that Double members render as '0' rather than '0.0'.
6. Cause 4: fixture elasticache-catalog-describe-service-updates, step task#1 — DescribeServiceUpdates with no filter. Observe one synthetic memcached entry in place of the recording's ~73 engine-EOL / major-version / security updates.
7. After the fix, re-replay all four steps plus the cluster members listed above.
