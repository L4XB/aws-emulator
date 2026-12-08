Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-a1-c9g
Issue-Step: task#30
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-a1-c9g ec2-catalog-describe-instance-types-c9gd-m6gd ec2-catalog-describe-instance-types-m6i-r4
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8ib.48xlarge"].vCpuInfo.validCores.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8ib.96xlarge"].networkInfo.networkCards.item[*].maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8ib.96xlarge"].vCpuInfo.validCores.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.24xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.24xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.24xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.32xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.96xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8id.metal-48xl"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.12xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.12xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.12xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.16xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.24xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.2xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.4xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.8xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.8xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.large"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.metal-24xl"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i7i.xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="inf1.24xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="inf1.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="inf1.2xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="inf1.6xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="inf1.xlarge"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="inf1.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="inf1.xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.enaSrdSupported
Issue-Related: 20261030T124526Z-ec2-describeinstancetypes-serves-a-synthesized-instance-type-catalog.md
Issue-Related: 20261202T035921Z-ec2-describeinstancetypes-catalog-rows-diverge-per-instance-family-absent.md
Issue-Related: 20261203T142704Z-ec2-describeinstancetypes-m6i-r4-page-rows-are-synthesized.md
Issue-Related: 20261203T223512Z-ec2-describeinstancetypes-omits-gpuinfo-and-derives-accelerator-family.md
Issue-Commit: 2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c

# ec2 instance-type catalog rows carry computed hardware facts instead of AWS catalog values

> _Note: this issue was identified against the code base at commit `2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 with rows whose hardware attributes are computed from the instance-type name/size rather than read from AWS's per-type catalog. The replay produced 53 net-new divergence clusters for this operation, all 200->200 body mismatches, spread across the ec2-catalog-describe-instance-types-* fixtures; the five causes below are the representatives filed here, and they are instances of one root defect in the instance-type catalog data the ops handler projects. A fixer must re-replay every ec2-catalog-describe-instance-types-* fixture, not only the five steps named, before closing this issue.

Several open issues describe the same area but none carries these replay keys (the replay reports owned_by=[] for all 53 clusters): 20261207T161827Z-ec2-describeinstancetypes-network-card-ena-queue-ebs-optimized.md, 20261206T073215Z-ec2-describeinstancetypes-validcores-collapse-and-name-derived-ebs.md, 20261203T142704Z-ec2-describeinstancetypes-c9gd-m6gd-page-rows-are-synthesized.md and 20261203T142704Z-ec2-describeinstancetypes-m6i-r4-page-rows-are-synthesized.md. This issue is net-new coverage for the steps listed below.

Cause 1 of 5: vCpuInfo.validCores is emitted as a single value, and network-card ENA maxima are doubled.
AWS: Smithy VCpuInfo.ValidCores -> CoreCountList (xmlName validCores), documented "The valid number of cores that can be configured for the instance type" - a LIST of every selectable core count for the type; Smithy NetworkCardInfo.MaximumEnaQueueCount (xmlName maximumEnaQueueCount) is the per-card ENA queue maximum published per type. The recording for the c8ib rows carries validCores as a multi-element list stepping through the selectable core counts (for the 48xlarge row: 6,9,...,96; for the 96xlarge row: 12,18,...,192) and maximumEnaQueueCount 768 on both network cards of the 96xlarge row.
Emulator: validCores collapses to the single highest value (item = '96' / '192' - the checker reports type_mismatch list vs scalar) and maximumEnaQueueCount is reported as 1536, i.e. twice the published value.
Why: a client sizing a CPU-options request reads validCores to decide which CoreCount values are legal; with one value it believes only the maximum is selectable and rejects or mis-sends every smaller, legal core count. A client sizing ENA queues against maximumEnaQueueCount provisions twice the queues the real type allows.
Fix: the instance-type catalog data behind the DescribeInstanceTypes handler's row projection (validCores must come from the catalog's enumerated core counts, not be derived from the vCPU count; maximumEnaQueueCount must be the catalog value, not a per-card multiple).
Traces: ec2-catalog-describe-instance-types-a1-c9g#task#30.

Cause 2 of 5: validCores is emitted as a 1..N counting sequence and EBS/network interface limits are size-derived.
AWS: recorded behavior only for the concrete numbers (the model types the members but not their values): the c8id.96xlarge row's validCores steps 12,18,24,...,192 and the c8id.metal-48xl row reports ebsInfo.maximumEbsAttachments 64.
Emulator: validCores for c8id.96xlarge is 1,2,3,4,... (a plain counting sequence, so every element after the first diverges), and maximumEbsAttachments is 39 instead of 64; networkInfo.maximumNetworkInterfaces and the per-card maximumNetworkInterfaces diverge in the same row set.
Why: both members are capacity contracts. A client that enumerates validCores to build a CPU-options picker offers illegal core counts; a client that checks maximumEbsAttachments before attaching volumes stops attaching long before the real limit (39 vs 64) or over-attaches where the derived number is higher.
Fix: the instance-type catalog data and the row projection in the DescribeInstanceTypes handler - validCores, maximumEbsAttachments and maximumNetworkInterfaces must be looked up per type, not computed from the size token in the name.
Traces: ec2-catalog-describe-instance-types-a1-c9g#task#31.

Cause 3 of 5: per-network-card ENA queue defaults, network performance and baseline bandwidth are size-derived.
AWS: Smithy NetworkCardInfo.DefaultEnaQueueCountPerInterface ("The default number of the ENA queues for each interface"), NetworkCardInfo.NetworkPerformance and NetworkCardInfo.BaselineBandwidthInGbps are published per instance type. The recording for the i7i family carries defaultEnaQueueCountPerInterface 8 for i7i.metal-24xl/2xlarge/16xlarge and 4 for i7i.xlarge, and distinct networkPerformance/baselineBandwidthInGbps strings per size.
Emulator: defaultEnaQueueCountPerInterface is a flat 16 on every i7i size (so both the 8 and the 4 rows diverge), validCores again counts 1,2,3,..., and networkInfo.networkPerformance / networkCards.networkPerformance / baselineBandwidthInGbps diverge for i7i.8xlarge and i7i.12xlarge.
Why: ENA queue defaults and network-performance strings are what drivers and capacity planners read to size interfaces; a constant 16 tells every size it has the same queue budget, so a client provisions interfaces the real type cannot back.
Fix: the instance-type catalog data behind the DescribeInstanceTypes handler's networkInfo/networkCards projection.
Traces: ec2-catalog-describe-instance-types-c9gd-m6gd#task#23.

Cause 4 of 5: accelerator-family rows get formula-derived bandwidth, ENA queue and EBS-optimized IOPS values.
AWS: recorded behavior only for the values: the inf1 rows carry networkCards.baselineBandwidthInGbps 5.0 for inf1.xlarge and inf1.2xlarge, defaultEnaQueueCountPerInterface 32 across inf1.xlarge/2xlarge/6xlarge/24xlarge, and ebsInfo.ebsOptimizedInfo.baselineIops 4000 for inf1.xlarge.
Emulator: baselineBandwidthInGbps is computed per size (8.33 for the 2xlarge, 4.16 for the xlarge), defaultEnaQueueCountPerInterface scales with size (8, 8, 8, 4 instead of a uniform 32) and baselineIops is 6000 instead of 4000.
Why: the accelerator families deliberately break the size-proportional pattern the emulator assumes, so every derived number is wrong for them; a client that sizes EBS or network throughput from these fields plans against capacity that does not exist.
Fix: the instance-type catalog data behind the DescribeInstanceTypes handler (per-type lookup for ebsOptimizedInfo and networkCards members).
Traces: ec2-catalog-describe-instance-types-c9gd-m6gd#task#28.

Cause 5 of 5: whole rows are synthesized - gpuInfo is omitted and EBS, storage, processor and host-support members all diverge.
AWS: Smithy InstanceTypeInfo.GpuInfo is modeled and the recording carries it populated for the accelerated row (gpus.item with count 8, manufacturer NVIDIA, name H200, memoryInfo.sizeInMiB 144384, totalGpuMemoryInMiB 1155072); the same row records dedicatedHostsSupported false, ebsInfo.attachmentLimitType 'dedicated', ebsInfo.maximumEbsAttachments 64, ebsOptimizedInfo baseline/maximum bandwidth 100000 Mbps, IOPS 400000, throughput 12500.0 MBps, and instanceStorageInfo disks count 8 of 3800 GB (30400 GB total).
Emulator: gpuInfo is absent from the row altogether; dedicatedHostsSupported is true, attachmentLimitType 'shared', maximumEbsAttachments 14, ebsOptimizedInfo baseline/maximum bandwidth 40800, IOPS 180000, throughput 5100.0, and instanceStorageInfo reports 13 disks of 1846 GB. The same cluster also diverges on memoryInfo.sizeInMiB, processorInfo.sustainedClockSpeedInGhz, networkInfo.efaInfo.maximumEfaInterfaces, enaSrdSupported, encryptionInTransitSupported, trafficMirroringSupport, rebootMigrationSupport and every networkCards element.
Why: a client selecting an accelerated instance type cannot see any GPU at all (an omitted modeled member reads as 'no GPU'), and every capacity field it would plan against - EBS throughput, local storage, EFA interfaces - is a different machine than AWS describes.
Fix: the instance-type catalog data and the row projection in the DescribeInstanceTypes handler, including serialization of the optional gpuInfo block.
Traces: ec2-catalog-describe-instance-types-m6i-r4#task#40.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator: 53 net-new DescribeInstanceTypes clusters, every one expected_status 200 / actual_status 200 with body mismatches, owned_by=[] and stub_path="" (so no open issue carries their replay keys and no unimplemented operation blocks them).

Cause 1 - ec2-catalog-describe-instance-types-a1-c9g#task#30:
  $...item[instanceType="c8ib.48xlarge"].vCpuInfo.validCores.item: type_mismatch (expected ['6','9','12',...,'96'], got '96')
  $...item[instanceType="c8ib.96xlarge"].vCpuInfo.validCores.item: type_mismatch (expected ['12','18',...,'192'], got '192')
  $...item[instanceType="c8ib.96xlarge"].networkInfo.networkCards.item[0].maximumEnaQueueCount: expected '768', got '1536'
  $...item[instanceType="c8ib.96xlarge"].networkInfo.networkCards.item[1].maximumEnaQueueCount: expected '768', got '1536'

Cause 2 - ec2-catalog-describe-instance-types-a1-c9g#task#31:
  $...item[instanceType="c8id.metal-48xl"].ebsInfo.maximumEbsAttachments: expected '64', got '39'
  $...item[instanceType="c8id.96xlarge"].vCpuInfo.validCores.item[0..11]: expected '12','18','24','30','36','42','48','54','60','66','72','78', got '1','2','3','4','5','6','7','8','9','10','11','12'
  divergence_key also lists networkInfo.maximumNetworkInterfaces and networkCards.item.maximumNetworkInterfaces for the c8id.24xlarge row

Cause 3 - ec2-catalog-describe-instance-types-c9gd-m6gd#task#23:
  $...item[instanceType="i7i.metal-24xl"|"i7i.2xlarge"|"i7i.16xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface: expected '8', got '16'
  $...item[instanceType="i7i.xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface: expected '4', got '16'
  $...item[instanceType="i7i.48xlarge"].vCpuInfo.validCores.item[0..7]: expected '4','6','8','10','12','14','16','18', got '1','2','3','4','5','6','7','8'
  divergence_key also lists i7i.12xlarge networkPerformance and i7i.8xlarge baselineBandwidthInGbps

Cause 4 - ec2-catalog-describe-instance-types-c9gd-m6gd#task#28:
  $...item[instanceType="inf1.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps: expected '5.0', got '8.33'
  $...item[instanceType="inf1.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps: expected '5.0', got '4.16'
  $...item[instanceType="inf1.2xlarge"|"inf1.6xlarge"|"inf1.24xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface: expected '32', got '8'
  $...item[instanceType="inf1.xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface: expected '32', got '4'
  $...item[instanceType="inf1.xlarge"].ebsInfo.ebsOptimizedInfo.baselineIops: expected '4000', got '6000'

Cause 5 - ec2-catalog-describe-instance-types-m6i-r4#task#40:
  $...item.gpuInfo: missing (expected gpus.item{count 8, manufacturer NVIDIA, name H200, memoryInfo.sizeInMiB 144384}, totalGpuMemoryInMiB 1155072; got None)
  $...item.dedicatedHostsSupported: expected 'false', got 'true'
  $...item.ebsInfo.attachmentLimitType: expected 'dedicated', got 'shared'
  $...item.ebsInfo.maximumEbsAttachments: expected '64', got '14'
  $...item.ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps / maximumBandwidthInMbps: expected '100000', got '40800'
  $...item.ebsInfo.ebsOptimizedInfo.baselineIops / maximumIops: expected '400000', got '180000'
  $...item.ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps / maximumThroughputInMBps: expected '12500.0', got '5100.0'
  $...item.instanceStorageInfo.disks.item.count: expected '8', got '13'; disks.item.sizeInGB: expected '3800', got '1846'; totalSizeInGB: expected '30400', got '23998...'
  divergence_key additionally lists memoryInfo.sizeInMiB, processorInfo.sustainedClockSpeedInGhz, networkInfo.efaInfo.maximumEfaInterfaces, enaSrdSupported, encryptionInTransitSupported, ipv4AddressesPerSecondaryInterface, trafficMirroringSupport, rebootMigrationSupport and all 16 networkCards elements.

Model references used: Smithy com.amazonaws.ec2#VCpuInfo.ValidCores (CoreCountList, xmlName validCores); com.amazonaws.ec2#NetworkCardInfo.{MaximumEnaQueueCount,DefaultEnaQueueCountPerInterface,BaselineBandwidthInGbps,NetworkPerformance,MaximumNetworkInterfaces}; DescribeInstanceTypes declares no modeled errors, so the expected values above are recorded behavior only.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Inspect fixture ec2-catalog-describe-instance-types-a1-c9g step task#30 (representative): the DescribeInstanceTypes 200 body differs from the recording on vCpuInfo.validCores and networkCards.maximumEnaQueueCount.
4. Repeat for ec2-catalog-describe-instance-types-a1-c9g#task#31, ec2-catalog-describe-instance-types-c9gd-m6gd#task#23, ec2-catalog-describe-instance-types-c9gd-m6gd#task#28 and ec2-catalog-describe-instance-types-m6i-r4#task#40.
5. After fixing the catalog, re-replay ALL ec2-catalog-describe-instance-types-* fixtures: the same root cause produces 53 clusters in total and only these five steps are named here.
