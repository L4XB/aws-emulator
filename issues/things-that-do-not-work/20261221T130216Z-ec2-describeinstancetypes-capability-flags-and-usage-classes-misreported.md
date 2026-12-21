Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-p5e-r8id
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-p5e-r8id ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.12xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.16xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.2xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.4xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.8xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.large"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.medium"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.metal"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6gd.xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.gpuInfo.gpus.item.workloadSet.item[*]
Issue-Related: 20261203T235133Z-ec2-describeinstancetypes-catalog-rows-are-size-derived-instead.md
Issue-Related: 20261211T223901Z-ec2-static-aws-catalogs-are-synthesized-rather-than.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# ec2 DescribeInstanceTypes capability flags and usage classes misreported

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 OK but the per-type capability flags and the shape of its list members do not match what AWS serves. Two clusters of the wire corpus fail on this, both in the DescribeInstanceTypes response assembly.

Cause 1 of 2: capability flags default to 'supported/true/current' for older types (representative: fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#17).
  AWS: each InstanceTypeInfo carries per-type booleans and enums - currentGeneration, networkInfo.enaSrdSupported, rebootMigrationSupport, nitroEnclavesSupport, networkInfo.trafficMirroringSupport - plus the type's own instanceStorageInfo disk sizes (Smithy: DescribeInstanceTypes output member InstanceTypes -> InstanceTypeInfoList, xmlName instanceTypeSet; no modeled errors, so the serialized values are the requirement). For the previous-generation family in this recording AWS reports currentGeneration false, enaSrdSupported false and rebootMigrationSupport 'unsupported' (recorded behavior only).
  Emulator: it answers currentGeneration true, enaSrdSupported true and rebootMigrationSupport 'supported' for those same types, with instanceStorageInfo.disks.item.sizeInGB and totalSizeInGB reported as 475 where the recording has 474 and the ebsOptimizedInfo figures diverging on the same items.
  Why: a client that filters out previous-generation types, or that gates on ENA Express or reboot migration before scheduling maintenance, is told every type supports everything, so it selects a type AWS then refuses the feature on.
  Fix: the instance-type reference catalog behind the DescribeInstanceTypes handler - the capability flags must be per-type data, not defaults.
  Traces: ec2-catalog-describe-instance-types-p5e-r8id#task#17.

Cause 2 of 2: list members are serialized with the wrong cardinality and a GPU workload list is dropped (representative: fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#16).
  AWS: supportedUsageClasses is a list serialized as repeated <item> elements, and the recorded response for this type contains exactly one entry, 'on-demand'; gpuInfo.gpus[].workloadSet carries the GPU's workload entries, 'ml-ai' in the recording (recorded behavior only).
  Emulator: it serves supportedUsageClasses with two entries, ['on-demand', 'spot'], for a type the recording shows as on-demand only, and omits gpuInfo.gpus[].workloadSet entirely.
  Why: a client that reads supportedUsageClasses to decide whether it may request Spot capacity is told Spot is available for a type that has none, and a client that selects GPUs by workload sees no workloads at all.
  Fix: same component - the supportedUsageClasses and gpuInfo.gpus[].workloadSet members of the per-type catalog and their serialization in the DescribeInstanceTypes serializer.
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#16.

The open issue 20261212T160736Z-ec2-reference-catalogs-for-instance-types-and-endpoint.md covers derived ec2 reference-catalog rows generally; the replay does not report these clusters as owned by it, so they are filed here.

## Evidence
Step ec2-catalog-describe-instance-types-p5e-r8id#task#17 (expected 200, got 200): item[instanceType="r6gd.2xlarge"].currentGeneration expected 'false', got 'true'; .networkInfo.enaSrdSupported expected 'false', got 'true'; .rebootMigrationSupport expected 'unsupported', got 'supported'; .instanceStorageInfo.disks.item.sizeInGB and .totalSizeInGB expected '474', got '475'; .ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps expected '2375', got '2300'; item[instanceType="r6gd.metal"].ebsInfo.ebsOptimizedInfo.baselineIops expected '80000', got '60000'.
Step ec2-catalog-describe-instance-types-c9gd-m5zn#task#16 (expected 200, got 200): instanceTypeSet.item.gpuInfo.gpus.item.workloadSet.item[0] missing (expected 'ml-ai', got None); instanceTypeSet.item.supportedUsageClasses.item type_mismatch (expected 'on-demand', got ['on-demand', 'spot']).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture ec2-catalog-describe-instance-types-p5e-r8id step task#17 and compare currentGeneration, networkInfo.enaSrdSupported, rebootMigrationSupport and instanceStorageInfo for the previous-generation family against the recorded response.
3. Replay fixture ec2-catalog-describe-instance-types-c9gd-m5zn step task#16 and compare supportedUsageClasses and gpuInfo.gpus[].workloadSet against the recording.
