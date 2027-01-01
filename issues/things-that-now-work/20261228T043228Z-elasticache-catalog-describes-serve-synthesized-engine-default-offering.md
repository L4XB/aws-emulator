Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-catalog-describe-engine-default-parameters
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-catalog-describe-engine-default-parameters elasticache-catalog-describe-cache-parameters elasticache-catalog-describe-reserved-cache-nodes-offerings elasticache-catalog-describe-service-updates
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*]
Issue-Key: elasticache|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: elasticache|DescribeReservedCacheNodesOfferings|2xx->2xx|$.DescribeReservedCacheNodesOfferingsResponse.DescribeReservedCacheNodesOfferingsResult.ReservedCacheNodesOfferings.ReservedCacheNodesOffering[*]
Issue-Key: elasticache|DescribeServiceUpdates|2xx->2xx|$.DescribeServiceUpdatesResponse.DescribeServiceUpdatesResult.ServiceUpdates.ServiceUpdate[*]
Issue-Related: 20261228T043228Z-elasticache-describecacheparameters-returns-a-synthesized-parameter-catalog-diverging.md
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# ElastiCache catalog describes serve synthesized engine-default, offering and service-update data

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultParameters

## Description
The ElastiCache read-only catalog operations all answer 200 but serve locally invented reference data instead of the catalog AWS publishes. Four distinct causes, all in the same service and all the same root fault — the emulator generates catalog rows at runtime instead of serving the real catalog. A fixer must close all FOUR before submitting.

Cause 1 of 4 — DescribeEngineDefaultParameters omits the node-type-scaled defaults and mis-serves the parameter defaults.
AWS: Smithy (com-amazonaws-elasticache-amazonelasticachev9): DescribeEngineDefaultParameters(CacheParameterGroupFamily required) -> DescribeEngineDefaultParametersResult { EngineDefaults }, where EngineDefaults carries Marker, Parameters and CacheNodeTypeSpecificParameters; paginated via EngineDefaults.Marker / EngineDefaults.Parameters. The model fixes the shape only — WHICH defaults a family has, and which of them are node-type-scaled, is recorded behavior only. Recorded status 200, no error.
Emulator: 200, but $.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.CacheNodeTypeSpecificParameters is served with no members — CacheNodeTypeSpecificParameter[0]..[3] are all reported missing — and EngineDefaults.Parameters.Parameter[47]..[61] diverge from the recorded defaults.
Why: a client that reads the engine defaults to diff a custom parameter group against them, or to size a node-type-scaled default such as the memory/connection limits, sees no node-type-scaled defaults at all and a parameter default set that does not exist on AWS, so every drift calculation and every default-derived sizing decision is wrong.
Fix: the per-family engine-default seed data and the DescribeEngineDefaultParameters handler that projects it into EngineDefaults.Parameters / EngineDefaults.CacheNodeTypeSpecificParameters.
Traces: elasticache-catalog-describe-engine-default-parameters#task#1.

Cause 2 of 4 — DescribeCacheParameters for the newest engine family (node-type-scaled defaults carrying MinimumEngineVersion 9.0.0) has the same catalog gap as the families covered by the companion issue 'ElastiCache DescribeCacheParameters returns a synthesized parameter catalog diverging from AWS', but is a separate cluster and is NOT covered by it.
AWS: DescribeCacheParameters -> CacheParameterGroupDetails { Marker, Parameters, CacheNodeTypeSpecificParameters }; recorded behavior only for the catalog contents. Recorded status 200.
Emulator: 200 with CacheNodeTypeSpecificParameter[0]..[3] missing (each expected entry carries AllowedValues '0-', MinimumEngineVersion '9.0.0' and a CacheNodeTypeSpecificValues table with one CacheNodeTypeSpecificValue per supported CacheNodeType, including the newest types the recording lists) and Parameters.Parameter[3],[23],[27]..[34],[42],[44],[47]..[65] divergent.
Why: same as Cause 1 — parameter enumeration and value validation for the newest family read a catalog that does not exist on AWS.
Fix: same parameter catalog seed data/handler, extended to this family.
Traces: elasticache-catalog-describe-cache-parameters#task#20 (same cluster: task#21).

Cause 3 of 4 — DescribeReservedCacheNodesOfferings returns generated offerings with generated ids and mismatched pricing.
AWS: Smithy: DescribeReservedCacheNodesOfferings -> ReservedCacheNodesOfferingMessage { Marker, ReservedCacheNodesOfferings: ReservedCacheNodesOfferingList }. The offering catalog itself — the ReservedCacheNodesOfferingId values, and for each offering the Duration, CacheNodeType, ProductDescription, OfferingType, FixedPrice, UsagePrice and RecurringCharges — is recorded behavior only; the recording shows a STABLE catalog whose offering ids are fixed values, and whose OfferingType and charge structure agree (an 'All Upfront' offering has a non-zero FixedPrice and a RecurringChargeAmount of 0.0; a 'No Upfront' offering has FixedPrice 0.0 and a non-zero hourly RecurringChargeAmount). Recorded status 200.
Emulator: 200, but every ReservedCacheNodesOffering member is reported missing against the recording: offering ids are freshly generated per run rather than the catalog's fixed ids, and the offerings are emitted in a different order with the OfferingType/FixedPrice/RecurringChargeAmount combination attached to the wrong offering id.
Why: a client that calls DescribeReservedCacheNodesOfferings and then PurchaseReservedCacheNodesOffering with an id it read earlier, or that filters by OfferingType/Duration to pick a plan, cannot resolve a stable offering id and gets pricing attached to the wrong plan. (Per-run generated ids are not themselves the requirement; the requirement is that the catalog be the fixed set the recording shows, so an id read in one call is resolvable in the next.)
Fix: the reserved-cache-node offering catalog seed data and the DescribeReservedCacheNodesOfferings handler/state that currently synthesizes offerings instead of serving it.
Traces: elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1 (same cluster: task#2, task#3).

Cause 4 of 4 — DescribeServiceUpdates returns a synthesized service-update list instead of the published one.
AWS: Smithy: DescribeServiceUpdates(ServiceUpdateName, ServiceUpdateStatus list max 3, MaxRecords, Marker) -> ServiceUpdatesMessage { Marker, ServiceUpdates: ServiceUpdateList }. The update list is recorded behavior only: the recording returns ~78 ServiceUpdate members, each with ServiceUpdateName, ServiceUpdateReleaseDate, ServiceUpdateEndDate, ServiceUpdateSeverity, ServiceUpdateRecommendedApplyByDate, ServiceUpdateStatus, ServiceUpdateDescription, ServiceUpdateType, Engine, EngineVersion, AutoUpdateAfterRecommendedApplyByDate and EstimatedUpdateTime. Recorded status 200.
Emulator: 200, but ServiceUpdate[0]..[77] are all reported missing against the recording — the emulator emits its own invented updates (e.g. a 'elasticache-memcached-security-update-001' row with ServiceUpdateStatus 'expired' and Engine 'memcached') where the recording's first member is the released patch update covering 'valkey, redis' with ServiceUpdateStatus 'available' and ServiceUpdateType 'engine-update'.
Why: a client that enumerates service updates to find what is applicable to its clusters, filters by ServiceUpdateStatus, or passes a ServiceUpdateName to BatchApplyUpdateAction / DescribeUpdateActions gets names that do not exist on AWS and misses every update that does, so patch-compliance tooling reports the wrong posture.
Fix: the service-update catalog seed data and the DescribeServiceUpdates handler that currently generates rows rather than serving it (status filtering must then be applied over the real catalog).
Traces: elasticache-catalog-describe-service-updates#task#1.

No open ElastiCache issue covers these catalogs; the existing elasticache issues concern endpoints/DNS, slow-log delivery, data-plane sessions, SNS eventing and CloudFormation resource types. The DescribeServerlessCaches port divergence in the same replay is already owned by 20261206T201956Z-elasticache-describeserverlesscaches-publishes-emulator-allocated-ports-on-the-serverless.md and is NOT included here.

## Evidence
Replay of trace set simparity-wire-aws-v1: 4 mismatch clusters, service=elasticache, expected_status=200 / actual_status=200, stub_path empty, owned_by empty.

Cause 1 — elasticache-catalog-describe-engine-default-parameters#task#1, DescribeEngineDefaultParameters:
  $.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing — expected {'AllowedValues': '0-', 'MinimumEngineVersion': '7.0.0', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.c7gn.12xlarge', 'Value': '8435798600'}, ... ]}}
  CacheNodeTypeSpecificParameter[1]..[3] likewise missing; EngineDefaults.Parameters.Parameter[47]..[61] divergent.

Cause 2 — elasticache-catalog-describe-cache-parameters#task#20, DescribeCacheParameters:
  $...CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing — expected {'AllowedValues': '0-', 'MinimumEngineVersion': '9.0.0', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.c7gn.12xlarge', 'Value': '8435798600'}, {'CacheNodeType': 'cache.c8gn.12xlarge', 'Value': '8435798600'}, {'CacheNodeType': 'cache.i8ge.48xlarge', 'Value': '162942628659'}, ...]}}
  CacheNodeTypeSpecificParameter[1]..[3] missing; Parameters.Parameter[3],[23],[27]..[34],[42],[44],[47]..[65] divergent.

Cause 3 — elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1, DescribeReservedCacheNodesOfferings:
  ReservedCacheNodesOffering[0]: missing — expected {'Duration': '31536000', 'ReservedCacheNodesOfferingId': '27302640-2dbe-415a-9cd7-f437b57f0ee4', 'UsagePrice': '0.0', 'CacheNodeType': 'cache.r6g.large', 'OfferingType': 'No Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.141'}}, 'FixedPrice': '0.0', 'ProductDescription': 'redis'}
    got {'ReservedCacheNodesOfferingId': 'c02f16fe-6ebd-b685-7d85-ccce1b894c88', 'CacheNodeType': 'cache.r6g.large', 'Duration': '31536000', 'FixedPrice': '1261.44', 'UsagePrice': '0.0', 'ProductDescription': 'redis', 'OfferingType': 'All Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0.0', 'RecurringChargeFrequency': 'Hourly'}}}
  ReservedCacheNodesOffering[1]: expected the 'All Upfront' offering (FixedPrice '1146.0', RecurringChargeAmount '0.0'), got a 'No Upfront' one (FixedPrice '0.0', RecurringChargeAmount '0.18') under another generated id. ReservedCacheNodesOffering[0]..[5] all divergent.

Cause 4 — elasticache-catalog-describe-service-updates#task#1, DescribeServiceUpdates:
  ServiceUpdate[0]: missing — expected {'ServiceUpdateName': 'elasticache-dec-patch-update-202612', 'Engine': 'valkey, redis', 'EngineVersion': 'redis 4.x and onwards', 'ServiceUpdateStatus': 'available', 'ServiceUpdateType': 'engine-update', 'ServiceUpdateSeverity': 'important', 'EstimatedUpdateTime': '30 minutes per node', ...}
    got {'ServiceUpdateName': 'elasticache-memcached-security-update-001', 'Engine': 'memcached', 'EngineVersion': '1.6.22', 'ServiceUpdateStatus': 'expired', 'ServiceUpdateType': 'security-update', 'ServiceUpdateSeverity': 'critical', 'EstimatedUpdateTime': '15 minutes per node', ...}
  ServiceUpdate[0] through ServiceUpdate[77] all reported divergent.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture elasticache-catalog-describe-engine-default-parameters step task#1 (DescribeEngineDefaultParameters for a cache parameter group family) and assert EngineDefaults.CacheNodeTypeSpecificParameters carries the recorded members (AllowedValues, MinimumEngineVersion, one CacheNodeTypeSpecificValue per CacheNodeType) and EngineDefaults.Parameters matches the recorded defaults member-for-member.
3. Cause 2: replay fixture elasticache-catalog-describe-cache-parameters step task#20 (newest engine family) and assert the same for DescribeCacheParametersResult.
4. Cause 3: replay fixture elasticache-catalog-describe-reserved-cache-nodes-offerings step task#1 and assert ReservedCacheNodesOfferings is the fixed recorded catalog — each offering resolvable by its catalog ReservedCacheNodesOfferingId, with OfferingType, FixedPrice, UsagePrice and RecurringCharges consistent for that id across runs.
5. Cause 4: replay fixture elasticache-catalog-describe-service-updates step task#1 and assert ServiceUpdates is the recorded update list (names, engines, statuses, types, severities, dates and EstimatedUpdateTime), not generated rows.
6. Re-replay all four fixture#step bindings; all four must pass.
