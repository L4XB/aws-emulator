Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-instance-types-m6a-p5
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].dedicatedHostsSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].gpuInfo.gpus.item.count
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].gpuInfo.gpus.item.logicalGpuCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].gpuInfo.totalGpuMemoryInMiB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.ipv4AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].dedicatedHostsSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.ipv4AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.24xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].instanceStorageInfo.disks.item.sizeInGB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].instanceStorageInfo.totalSizeInGB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.ipv4AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.2xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].dedicatedHostsSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.efaInfo.maximumEfaInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.ipv4AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.48xlarge"].vCpuInfo.validCores.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].instanceStorageInfo.disks.item.sizeInGB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].instanceStorageInfo.totalSizeInGB
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.ipv4AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g7.4xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkPerformance
Issue-Related: 20261203T223512Z-ec2-describeinstancetypes-omits-gpuinfo-and-derives-accelerator-family.md
Issue-Related: 20261218T014115Z-ec2-describeinstancetypes-instance-type-catalog-data-diverges-from.md
Issue-Related: 20261220T210241Z-ec2-describeinstancetypes-catalog-rows-carry-derived-hardware-facts.md
Issue-Related: 20261221T111651Z-ec2-describeinstancetypes-catalog-rows-diverge-from-published-instance.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# ec2 DescribeInstanceTypes network card attributes diverge from AWS

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 OK but the networkInfo block it serves for an instance type is derived from a generic template instead of that type's real AWS network configuration. Two clusters of the wire corpus fail on this, both on the same component (the instance-type reference catalog that backs the DescribeInstanceTypes handler).

Cause 1 of 2: networkInfo/networkCards members are wrong or absent for GPU-accelerated types (representative: fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#13).
  AWS: DescribeInstanceTypes returns InstanceTypes[] of InstanceTypeInfo (Smithy: DescribeInstanceTypes output member InstanceTypes -> InstanceTypeInfoList, xmlName instanceTypeSet; the operation models no errors, so the only requirement is the serialized value). Per the recorded responses AWS reports, for each type, a networkInfo with maximumNetworkInterfaces, ipv4AddressesPerInterface, ipv6AddressesPerInterface and a networkCards list whose entries carry additionalFlexibleNetworkInterfaces, baselineBandwidthInGbps, peakBandwidthInGbps, networkPerformance, maximumNetworkInterfaces, defaultEnaQueueCountPerInterface, maximumEnaQueueCountPerInterface and maximumEnaQueueCount - the per-type values recorded for the g7 family. dedicatedHostsSupported, gpuInfo.gpus[].count/logicalGpuCount, gpuInfo.totalGpuMemoryInMiB and vCpuInfo.validCores are likewise per-type values (recorded behavior only: the model constrains none of them).
  Emulator: for the same types it serves a template row - the ENA queue members additionalFlexibleNetworkInterfaces, maximumEnaQueueCount and maximumEnaQueueCountPerInterface are omitted entirely, and the remaining members carry generic values (e.g. ipv4AddressesPerInterface and ipv6AddressesPerInterface 30 where the recording has 64, maximumNetworkInterfaces 8 where it has 12, networkCards[].baselineBandwidthInGbps 150.0 where it has 175.0, defaultEnaQueueCountPerInterface 8 where it has 16, gpuInfo.gpus[].count 4 where it has 2, dedicatedHostsSupported false where it is true).
  Why: clients size launches off this catalog. A caller that reads maximumEnaQueueCountPerInterface to decide how many ENA queues it may request gets no value at all, and a caller that reads ipv4AddressesPerInterface or maximumNetworkInterfaces plans a smaller interface budget than the type allows - and the same catalog is what the launch path must validate ENA queue counts against, so the two disagree.
  Fix: the instance-type reference catalog that the DescribeInstanceTypes handler reads - the per-type networkInfo/networkCards and gpuInfo rows must carry the real per-type values and emit the ENA queue members, rather than defaulting them from a shared template.
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#13.

Cause 2 of 2: multi-network-card types collapse onto a single-card bandwidth class (representative: fixture ec2-catalog-describe-instance-types-m6a-p5, step task#39, also failing at step task#40).
  AWS: for a type with several network cards, every networkCards entry reports that card's own bandwidth class and interface budget, and networkInfo.networkPerformance/maximumNetworkInterfaces aggregate across cards - the recording shows four cards each at 100.0 Gbps baseline and peak, networkPerformance '100 Gigabit', 15 interfaces per card, defaultEnaQueueCountPerInterface 32, and networkInfo.maximumNetworkInterfaces 60 (recorded behavior only).
  Emulator: every card is served at 25.0 Gbps baseline and peak with networkPerformance '25 Gigabit', 4 interfaces per card and defaultEnaQueueCountPerInterface 8, and networkInfo.maximumNetworkInterfaces is 15 - a quarter of the real figures - with processorInfo.sustainedClockSpeedInGhz and vCpuInfo.validCores diverging on the same types.
  Why: a client that places interfaces per card, or that checks aggregate bandwidth before choosing a type, is told the type is four times smaller than it is and rejects a placement AWS accepts.
  Fix: same component - the per-type network-card rows in the DescribeInstanceTypes catalog, which must be enumerated per card instead of replicating one default card.
  Traces: ec2-catalog-describe-instance-types-m6a-p5#task#39, ec2-catalog-describe-instance-types-m6a-p5#task#40.

The open issue 20261212T160736Z-ec2-reference-catalogs-for-instance-types-and-endpoint.md describes derived rows in ec2 reference catalogs generally; the replay does not report these clusters as owned by it, so they are filed here and that issue is named for context.

## Evidence
Step ec2-catalog-describe-instance-types-c9gd-m5zn#task#13 (expected 200, got 200): $...instanceTypeSet.item[instanceType="g7.12xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount missing (expected '192', got None); .maximumEnaQueueCountPerInterface missing (expected '64', got None); .additionalFlexibleNetworkInterfaces missing (expected '0', got None); .defaultEnaQueueCountPerInterface expected '16', got '8'; .baselineBandwidthInGbps expected '175.0', got '150.0'; networkInfo.ipv4AddressesPerInterface and ipv6AddressesPerInterface expected '64', got '30'; networkInfo.maximumNetworkInterfaces expected '12', got '8'; dedicatedHostsSupported expected 'true', got 'false'; gpuInfo.gpus.item.count and logicalGpuCount expected '2', got '4'; gpuInfo.totalGpuMemoryInMiB expected '65536', got '131072'.
Step ec2-catalog-describe-instance-types-m6a-p5#task#39 (expected 200, got 200): networkInfo.maximumNetworkInterfaces expected '60', got '15'; networkCards.item[0..3].baselineBandwidthInGbps and peakBandwidthInGbps expected '100.0', got '25.0'; .networkPerformance expected '100 Gigabit', got '25 Gigabit'; .defaultEnaQueueCountPerInterface expected '32', got '8'; .maximumNetworkInterfaces expected '15', got '4'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture ec2-catalog-describe-instance-types-c9gd-m5zn step task#13: DescribeInstanceTypes for the g7 family; compare the networkInfo/networkCards and gpuInfo members of each instanceTypeSet item against the recorded response.
3. Replay fixture ec2-catalog-describe-instance-types-m6a-p5 steps task#39 and task#40: DescribeInstanceTypes for a multi-network-card type; compare every networkCards entry's bandwidth, interface and ENA queue members against the recording.
