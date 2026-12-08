Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-catalog-describe-cache-parameters
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-catalog-describe-cache-parameters
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*]
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*]
Issue-Commit: 7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9

# ElastiCache DescribeCacheParameters serves a placeholder engine-default parameter catalog and omits CacheNodeTypeSpecificParameters

> _Note: this issue was identified against the code base at commit `7dd39b28dce22ea5237e5a8c91f33af1cf7f56f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
DescribeCacheParameters answers 200 for every cache-parameter-group family, but the body it serves is not the engine-default parameter catalog AWS publishes: the modeled output member CacheNodeTypeSpecificParameters is never populated at all, and the entries in Parameters differ from AWS's in ParameterName, Description, DataType, AllowedValues, ParameterValue, IsModifiable and MinimumEngineVersion. This reproduces independently for all ten engine-default families the corpus probes, so each family's catalog is a separate cause to close. Values quoted below are the recorded examples that identify each family; the requirement is the catalog AWS serves for that family, not these literals.

This bundle carries 10 causes. All ten share one fault: the static engine-default parameter table behind DescribeCacheParameters is synthesised rather than AWS's, and the CacheNodeTypeSpecificParameters member is dropped from the response entirely.

Cause 1 of 10: engine-default family whose per-node-type parameter carries MinimumEngineVersion '1.4.5' (memcached 1.4 defaults). Fixture elasticache-catalog-describe-cache-parameters, step task#1 (same cluster also at task#2, task#3).
  AWS: Smithy: DescribeCacheParameters -> CacheParameterGroupDetails with members Marker, Parameters (ParametersList) and CacheNodeTypeSpecificParameters (CacheNodeTypeSpecificParametersList); errors CacheParameterGroupNotFoundFault (404, awsQueryError CacheParameterGroupNotFound), InvalidParameterCombination, InvalidParameterValue. The model states CacheNodeTypeSpecificParameters is part of the output; beyond that the catalog's contents are recorded behavior only. The recording returns 200 with CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter present (two entries; the first has AllowedValues '1-100000', MinimumEngineVersion '1.4.5' and a CacheNodeTypeSpecificValues list giving a Value per CacheNodeType, e.g. cache.m4.large / cache.m5.xlarge / cache.r4.16xlarge), and Parameters.Parameter[0..29] with AWS's names, descriptions and allowed values.
  Emulator: 200, but $.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0] and [1] are reported 'missing (expected {...}, got None)' — the member is absent — and Parameters.Parameter[0] through [29] all diverge.
  Why: a client that tunes ElastiCache reads this catalog to learn which parameters exist, which are modifiable, and what values are legal. With a synthetic catalog it offers the operator parameters that do not exist on the engine and rejects or accepts values against the wrong AllowedValues; with CacheNodeTypeSpecificParameters absent it cannot size node-type-dependent parameters (maxmemory and friends) at all, and SDK code that iterates that list sees an empty collection instead of the per-node-type table.
  Fix: the ElastiCache engine-default parameter catalog consulted by the DescribeCacheParameters handler (the static per-CacheParameterGroupFamily default table), plus the handler's response builder/serializer, which must emit the CacheNodeTypeSpecificParameters member and its CacheNodeTypeSpecificValues sublist.
  Traces: elasticache-catalog-describe-cache-parameters#task#1 (cluster also covers task#2, task#3).

Cause 2 of 10: engine-default family whose per-node-type parameter carries MinimumEngineVersion '2.6.13' with AllowedValues '0-'.
  AWS: recorded behavior only (same output shape as Cause 1). Recording: 200 with three CacheNodeTypeSpecificParameter entries and AWS's Parameters list.
  Emulator: 200 with CacheNodeTypeSpecificParameter[0], [1], [2] missing and Parameters.Parameter[0..34] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder, for this family.
  Traces: elasticache-catalog-describe-cache-parameters#task#4.

Cause 3 of 10: engine-default family with MinimumEngineVersion '2.8.6'.
  AWS: recorded behavior only. Recording: 200 with three CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with all three CacheNodeTypeSpecificParameter entries missing and Parameters.Parameter[0..34] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#5.

Cause 4 of 10: engine-default family with MinimumEngineVersion '3.2.4'.
  AWS: recorded behavior only. Recording: 200 with three CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with those entries missing and Parameters.Parameter[0], [10], [13..37] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#6 (cluster also covers task#7).

Cause 5 of 10: engine-default family with MinimumEngineVersion '4.0.9'.
  AWS: recorded behavior only. Recording: 200 with three CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with those entries missing and Parameters.Parameter[2], [4..7], [20..23], [30..51] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#8 (cluster also covers task#9).

Cause 6 of 10: engine-default family with MinimumEngineVersion '5.0.0'.
  AWS: recorded behavior only. Recording: 200 with three CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with those entries missing and Parameters.Parameter[7], [19], [21..24], [31..56] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#10 (cluster also covers task#11).

Cause 7 of 10: engine-default family with MinimumEngineVersion '6.0.5' (its per-node-type values cover newer node types such as cache.c7gn.* and cache.caspianr1g.8xlarge).
  AWS: recorded behavior only. Recording: 200 with three CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with those entries missing and Parameters.Parameter[1], [9], [10], [25..27], [32], [36..61] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#12 (cluster also covers task#13).

Cause 8 of 10: engine-default family with MinimumEngineVersion '7.0.0'.
  AWS: recorded behavior only. Recording: 200 with four CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with CacheNodeTypeSpecificParameter[0..3] missing and Parameters.Parameter[38..62] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#14 (cluster also covers task#15, task#16, task#17).

Cause 9 of 10: engine-default family with MinimumEngineVersion '8.0.0' (per-node-type values include cache.c8gn.*).
  AWS: recorded behavior only. Recording: 200 with four CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with CacheNodeTypeSpecificParameter[0..3] missing and Parameters.Parameter[26..29], [31..34], [38..45], [47..64] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#18 (cluster also covers task#19).

Cause 10 of 10: engine-default family with MinimumEngineVersion '9.0.0'.
  AWS: recorded behavior only. Recording: 200 with four CacheNodeTypeSpecificParameter entries plus AWS's Parameters list.
  Emulator: 200 with CacheNodeTypeSpecificParameter[0..3] missing and Parameters.Parameter[3], [23], [27..34], [38..65] diverging.
  Why: same as Cause 1, for this engine family.
  Fix: same catalog table and response builder.
  Traces: elasticache-catalog-describe-cache-parameters#task#20 (cluster also covers task#21).

No open issue covers this: the open ElastiCache issues concern endpoint hosts/ports, slow-log records, engine command families and CloudFormation resource types, none of them the parameter catalog.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture elasticache-catalog-describe-cache-parameters (10 divergence clusters, verdict mismatch, expected_status 200 / actual_status 200 throughout).

Representative (task#1): expected CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0] = {'AllowedValues': '1-100000', 'MinimumEngineVersion': '1.4.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m4.10xlarge', 'Value': '158355'}, {'CacheNodeType': 'cache.m4.large', 'Value': '6573'}, ... ]}}; actual = None (member absent). Parameters.Parameter[0] .. Parameter[29] all reported diverging.

Shape of the Parameters drift, from the elasticache-cache-parameter-group-workflow clusters in the sibling issue and visible in these too: ParameterName/Description/DataType/AllowedValues are from a different, re-worded table (e.g. expected ParameterName 'maxmemory-policy' with DataType 'string' and AllowedValues 'volatile-lru,allkeys-lru,volatile-lfu,allkeys-lfu,volatile-random,allkeys-random,volatile-ttl,noeviction'; emulator serves 'maxmemory-eviction-tenacity' with DataType 'integer' and AllowedValues '0-100'), and AllowedValues is omitted entirely on parameters where AWS publishes one (expected '5000' and '1-65000', got None).

Per-cause expected MinimumEngineVersion of CacheNodeTypeSpecificParameter[0], and the step that exercises it:
  task#1  -> '1.4.5'  (2 per-node-type entries expected, 0 served)
  task#4  -> '2.6.13' (3 expected, 0 served)
  task#5  -> '2.8.6'  (3 expected, 0 served)
  task#6  -> '3.2.4'  (3 expected, 0 served)
  task#8  -> '4.0.9'  (3 expected, 0 served)
  task#10 -> '5.0.0'  (3 expected, 0 served)
  task#12 -> '6.0.5'  (3 expected, 0 served)
  task#14 -> '7.0.0'  (4 expected, 0 served)
  task#18 -> '8.0.0'  (4 expected, 0 served)
  task#20 -> '9.0.0'  (4 expected, 0 served)

Status and error code do not diverge (both 200, no error), so the defect is entirely in the response body: one absent modeled output member plus a substituted parameter table.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay the wire corpus simparity-wire-aws-v1.
3. Fixture elasticache-catalog-describe-cache-parameters, steps task#1, task#4, task#5, task#6, task#8, task#10, task#12, task#14, task#18, task#20 (each the representative of its cluster; task#2/3, task#7, task#9, task#11, task#13, task#15-17, task#19, task#21 are further members).
4. Each step issues a Query-protocol DescribeCacheParameters against one engine-default cache parameter group and compares the XML body with the AWS recording.
5. Observe, on every one of those steps: $.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*] reported 'missing ... got None', and a long run of Parameters.Parameter[n] members diverging in ParameterName / Description / DataType / AllowedValues / ParameterValue / IsModifiable / MinimumEngineVersion.
6. After the fix, re-replay those ten steps plus their cluster members.
