Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-m6a-p5
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-m6a-p5 ec2-catalog-describe-instance-types-p5e-r8id ec2-catalog-describe-instance-types-r8idb-z1d
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.efaSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.networkCards.item.interfaceTypeSet.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.24xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.24xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.24xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.24xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.3xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.3xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.3xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.3xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.6xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.6xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.6xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.6xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.6xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.6xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.large"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.large"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.large"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.large"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.large"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.medium"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.medium"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.medium"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-12xl"].networkInfo.efaSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-12xl"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-12xl"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-12xl"].networkInfo.networkCards.item.interfaceTypeSet.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-12xl"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-12xl"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-12xl"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-24xl"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-24xl"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-24xl"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.metal-24xl"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8gb.48xlarge"].networkInfo.maximumNetworkCards
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8gb.48xlarge"].networkInfo.networkCards.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8id.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8id.metal-96xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r5b.24xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.12xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.16xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.24xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.2xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.32xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.48xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.4xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.8xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.large"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.metal"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r6a.xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7a.32xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7a.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="trn1.2xlarge"].currentGeneration
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="trn1.32xlarge"].currentGeneration
Issue-Related: 20261108T233403Z-ec2-describeinstancetypes-catalog-reports-synthesized-attributes-and-omits.md
Issue-Related: 20261202T035921Z-ec2-describeinstancetypes-catalog-rows-diverge-per-instance-family-absent.md
Issue-Related: 20261203T223512Z-ec2-describeinstancetypes-omits-gpuinfo-and-derives-accelerator-family.md
Issue-Related: 20261212T160736Z-ec2-reference-catalogs-for-instance-types-and-endpoint.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: f0df583143ba196cef2d241bd4f844f29d457a52

# ec2 DescribeInstanceTypes catalog rows carry derived hardware facts instead of AWS values (8 causes)

> _Note: this issue was identified against the code base at commit `f0df583143ba196cef2d241bd4f844f29d457a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 with the right row set, but the per-type hardware facts in those rows are SYNTHESIZED from the instance type's name/size rather than taken from AWS's published per-type catalog. Eight net-new replay clusters diverge; each is a separate cause below. None of these clusters is carried by an already-open issue (the replay reports no owner for them); the closest open issues are 20261220T083051Z-ec2-describeinstancetypes-catalog-rows-are-size-derived-instead-e99e4c.md, 20261218T152314Z-ec2-describeinstancetypes-seven-catalog-pages-still-serve-wrong.md and 20261218T030201Z-ec2-describeinstancetypes-reports-currentgeneration-true-for-previous-generation.md, which cover other pages/families and do NOT carry these replay keys.

Cause 1 of 8 — m8azn.* rows (fixture ec2-catalog-describe-instance-types-m6a-p5, step task#14).
AWS: Smithy ec2#DescribeInstanceTypes -> InstanceTypeInfo.networkInfo (NetworkInfo.efaSupported, maximumNetworkInterfaces, networkCards -> NetworkCardInfo{baselineBandwidthInGbps, peakBandwidthInGbps, networkPerformance, maximumNetworkInterfaces, defaultEnaQueueCountPerInterface, interfaceTypeSet}), processorInfo.sustainedClockSpeedInGhz and vCpuInfo.validCores (CoreCountList) are per-instance-type facts of the catalog; the recording is the authority for their values. Recorded: m8azn.12xlarge carries efaSupported=false, networkInfo.maximumNetworkInterfaces=16, per-card baseline/peak 100.0 Gbps, networkPerformance '100 Gigabit', defaultEnaQueueCountPerInterface=8, interfaceTypeSet of exactly 'interface', sustainedClockSpeedInGhz=5.0 and a validCores enumeration whose 7th element is 7.
Emulator: serves efaSupported=true, maximumNetworkInterfaces=12, 75.0 Gbps / '75 Gigabit', defaultEnaQueueCountPerInterface=16, interfaceTypeSet ['interface','efa','efa-only'], sustainedClockSpeedInGhz=4.5 and validCores whose 7th element is 12; the same row family also diverges on ebsInfo.ebsOptimizedInfo maxima and on attachmentLimitType/phcSupport for the metal sizes.
Why: a client that sizes EFA/ENA capacity, network bandwidth or CPU-core options from the catalog plans against hardware the type does not have, and a capacity pre-check that the real API passes fails (or wrongly passes) here.
Fix: the instance-type catalog table the handler reads rows from (crate::state::instance_type_info / offered_instance_types), not the serializer.
Traces: ec2-catalog-describe-instance-types-m6a-p5#task#14.

Cause 2 of 8 — m8gb.48xlarge network-card list collapsed (fixture ec2-catalog-describe-instance-types-m6a-p5, step task#16).
AWS: NetworkInfo.maximumNetworkCards and the networkCards list carry one NetworkCardInfo entry per physical card, each with its own networkCardIndex and maximumNetworkInterfaces. Recorded: maximumNetworkCards=2 and two cards (networkCardIndex 0 and 1), each with maximumNetworkInterfaces=12.
Emulator: maximumNetworkCards=1 and a single card (networkCardIndex 0) whose maximumNetworkInterfaces=24 — the two cards are folded into one and their interface budgets summed.
Why: a client that places interfaces per network card (or validates NetworkCardIndex=1) sees only card 0 and concludes the index is invalid.
Fix: the catalog's per-type network-card list in crate::state (one row per card), consumed by the DescribeInstanceTypes handler.
Traces: ec2-catalog-describe-instance-types-m6a-p5#task#16.

Cause 3 of 8 — m8id.* EBS/storage/network attributes (fixture ec2-catalog-describe-instance-types-m6a-p5, step task#22).
AWS: InstanceTypeInfo.ebsInfo{attachmentLimitType, maximumEbsAttachments, ebsOptimizedInfo{baseline/maximum BandwidthInMbps, Iops, ThroughputInMBps}}, instanceStorageInfo.disks{count,sizeInGB}, networkInfo.bandwidthWeightings and processorInfo.supportedFeatures are published per type. Recorded for m8id.96xlarge: attachmentLimitType 'dedicated', maximumEbsAttachments 128, baseline/maximum bandwidth 80000 Mbps, iops 480000, throughput 10000.0 MB/s, 6 disks of 3800 GB, bandwidthWeightings {default, ebs-1, vpc-1}.
Emulator: attachmentLimitType 'shared', maximumEbsAttachments 15, 81600 Mbps, 360000 iops, 10200.0 MB/s, 12 disks of 1900 GB, and bandwidthWeightings absent altogether (the member is omitted); ipv4/ipv6 addresses per interface, connectionTrackingConfiguration, rebootMigrationSupport and secondaryNetworkSupported diverge across the whole m8id.* page.
Why: a client that provisions EBS attachments or sizes instance storage from the catalog gets a limit the instance does not have, and a client reading bandwidthWeightings gets no value where AWS always sends one.
Fix: the per-type catalog rows in crate::state (ebsInfo/instanceStorageInfo/networkInfo), not the handler's paging.
Traces: ec2-catalog-describe-instance-types-m6a-p5#task#22.

Cause 4 of 8 — multi-card row served with size-derived bandwidth (fixture ec2-catalog-describe-instance-types-m6a-p5, step task#39).
AWS recorded: networkInfo.maximumNetworkInterfaces=60, four network cards each with baselineBandwidthInGbps/peakBandwidthInGbps 100.0, networkPerformance '100 Gigabit', defaultEnaQueueCountPerInterface=32 and maximumNetworkInterfaces=15 per card.
Emulator: maximumNetworkInterfaces=15, per-card 25.0 Gbps / '25 Gigabit', defaultEnaQueueCountPerInterface=8 and 4 interfaces per card, plus a wrong sustainedClockSpeedInGhz and a wrong validCores enumeration — i.e. the per-card facts are computed from the size suffix and then divided across cards.
Why: the advertised aggregate and per-card network capacity are both wrong, so interface and ENA-queue placement decisions taken from the catalog are wrong.
Fix: the catalog's per-card facts in crate::state.
Traces: ec2-catalog-describe-instance-types-m6a-p5#task#39.

Cause 5 of 8 — r5b.24xlarge validCores enumeration shifted (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#11).
AWS: vCpuInfo.validCores is 'The valid number of cores that can be configured for the instance type' (Smithy ec2#VCpuInfo$ValidCores). Recorded: the list begins at 2 and steps by 2 (2,4,6,8,...).
Emulator: the list begins at 4 and steps by 2 (4,6,8,10,...), i.e. every element is shifted one step up and the smallest valid core count is missing.
Why: a client that validates CpuOptions.CoreCount against validCores rejects the smallest legal core count and accepts a count past the end of the real list.
Fix: the validCores enumeration generated for the catalog row in crate::state.
Traces: ec2-catalog-describe-instance-types-p5e-r8id#task#11.

Cause 6 of 8 — r6a.* currentGeneration (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#15).
AWS: InstanceTypeInfo.currentGeneration marks whether the type is a current-generation type. Recorded: every r6a size (large, xlarge, 2xlarge, 4xlarge, 8xlarge, 12xlarge, 16xlarge, 24xlarge, 32xlarge, 48xlarge, metal) reports currentGeneration=false.
Emulator: reports currentGeneration=true for all of them.
Why: a client that filters the catalog on current-generation types (or warns on previous-generation ones) gets the wrong answer for a whole family.
Fix: the per-type currentGeneration flag in the catalog table, which must not default to true for every type.
Traces: ec2-catalog-describe-instance-types-p5e-r8id#task#15.

Cause 7 of 8 — r7a.32xlarge/r7a.48xlarge validCores (fixture ec2-catalog-describe-instance-types-p5e-r8id, step task#22).
AWS recorded: r7a.48xlarge validCores enumerates 4,6,8,10,...,24,48,72,... (an AWS-published list, not a dense 1..n sequence).
Emulator: enumerates 1,2,3,4,... — a dense sequence from 1, so both the first element and the step are wrong for both sizes.
Why: as cause 5 — CoreCount validation taken from the catalog admits illegal values and rejects legal ones.
Fix: the validCores enumeration in the catalog table.
Traces: ec2-catalog-describe-instance-types-p5e-r8id#task#22.

Cause 8 of 8 — trn1.* rows (fixture ec2-catalog-describe-instance-types-r8idb-z1d, step task#13).
AWS recorded: trn1.2xlarge carries currentGeneration=false and instanceStorageInfo disks.sizeInGB/totalSizeInGB 474; trn1.32xlarge carries networkInfo.maximumNetworkInterfaces=40 and eight network cards each with baseline/peak 100.0 Gbps, networkPerformance '100 Gigabit', defaultEnaQueueCountPerInterface=32 and maximumNetworkInterfaces=5.
Emulator: trn1.2xlarge reports currentGeneration=true and 475 GB of instance storage; trn1.32xlarge reports maximumNetworkInterfaces=15, per-card 800.0 Gbps / '800 Gigabit', defaultEnaQueueCountPerInterface=8 and 2 interfaces per card — the aggregate bandwidth is put on every card instead of the per-card figure.
Why: accelerator-family capacity planning (ENIs per card, per-card bandwidth, local NVMe size) is wrong, and the family is misreported as current generation.
Fix: the per-type catalog rows for the trn1 family in crate::state.
Traces: ec2-catalog-describe-instance-types-r8idb-z1d#task#13.

## Evidence
All eight clusters: HTTP 200 expected, HTTP 200 received; only member values diverge.
Cause 1 (m6a-p5#task#14): $.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8azn.12xlarge"].networkInfo.efaSupported expected 'false', got 'true'; .networkInfo.maximumNetworkInterfaces expected '16', got '12'; .networkInfo.networkCards.item.baselineBandwidthInGbps expected '100.0', got '75.0'; .networkCards.item.defaultEnaQueueCountPerInterface expected '8', got '16'; .networkCards.item.interfaceTypeSet.item expected 'interface', got ['interface','efa','efa-only']; .networkInfo.networkPerformance expected '100 Gigabit', got '75 Gigabit'; .processorInfo.sustainedClockSpeedInGhz expected '5.0', got '4.5'; .vCpuInfo.validCores.item[6] expected '7', got '12'.
Cause 2 (m6a-p5#task#16): item[instanceType="m8gb.48xlarge"].networkInfo.maximumNetworkCards expected '2', got '1'; .networkInfo.networkCards.item expected two NetworkCardInfo entries (networkCardIndex '0' and '1', maximumNetworkInterfaces '12' each), got a single entry (networkCardIndex '0', maximumNetworkInterfaces '24').
Cause 3 (m6a-p5#task#22): item[instanceType="m8id.96xlarge"].ebsInfo.attachmentLimitType expected 'dedicated', got 'shared'; .ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps expected '80000', got '81600'; .baselineIops expected '480000', got '360000'; .baselineThroughputInMBps expected '10000.0', got '10200.0'; .ebsInfo.maximumEbsAttachments expected '128', got '15'; .instanceStorageInfo.disks.item.count expected '6', got '12'; .disks.item.sizeInGB expected '3800', got '1900'; .networkInfo.bandwidthWeightings expected {'item': ['default','ebs-1','vpc-1']}, got None.
Cause 4 (m6a-p5#task#39): .networkInfo.maximumNetworkInterfaces expected '60', got '15'; .networkCards.item[0..3].baselineBandwidthInGbps/peakBandwidthInGbps expected '100.0', got '25.0'; .networkCards.item[0..3].defaultEnaQueueCountPerInterface expected '32', got '8'; .networkCards.item[0..3].maximumNetworkInterfaces expected '15', got '4'; .networkCards.item[0..3].networkPerformance expected '100 Gigabit', got '25 Gigabit'.
Cause 5 (p5e-r8id#task#11): item[instanceType="r5b.24xlarge"].vCpuInfo.validCores.item[0] expected '2', got '4'; item[1] expected '4', got '6'; ... item[12] expected '26', got '28' (whole list shifted by one step).
Cause 6 (p5e-r8id#task#15): item[instanceType="r6a.<size>"].currentGeneration expected 'false', got 'true' for all 11 r6a sizes.
Cause 7 (p5e-r8id#task#22): item[instanceType="r7a.48xlarge"].vCpuInfo.validCores.item[0] expected '4', got '1'; item[1] expected '6', got '2'; item[11] expected '48', got '12'; item[12] expected '72', got '13'; r7a.32xlarge diverges the same way.
Cause 8 (r8idb-z1d#task#13): item[instanceType="trn1.2xlarge"].currentGeneration expected 'false', got 'true'; .instanceStorageInfo.disks.item.sizeInGB and .totalSizeInGB expected '474', got '475'; item[instanceType="trn1.32xlarge"].networkInfo.maximumNetworkInterfaces expected '40', got '15'; .networkCards.item[0..7].baselineBandwidthInGbps/peakBandwidthInGbps expected '100.0', got '800.0'; .networkCards.item[0..7].defaultEnaQueueCountPerInterface expected '32', got '8'; .networkCards.item[0..7].maximumNetworkInterfaces expected '5', got '2'; .networkPerformance expected '100 Gigabit', got '800 Gigabit'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture ec2-catalog-describe-instance-types-m6a-p5 step task#14 (representative): it issues ec2 DescribeInstanceTypes for the page containing the m8azn.* types and compares the returned InstanceTypeInfo rows field by field.
3. Replay the other bundled steps the same way: ec2-catalog-describe-instance-types-m6a-p5#task#16, #task#22, #task#39; ec2-catalog-describe-instance-types-p5e-r8id#task#11, #task#15, #task#22; ec2-catalog-describe-instance-types-r8idb-z1d#task#13.
4. Each step returns HTTP 200 whose instanceTypeSet rows carry the size-derived values listed under Evidence instead of the recorded AWS catalog values.
