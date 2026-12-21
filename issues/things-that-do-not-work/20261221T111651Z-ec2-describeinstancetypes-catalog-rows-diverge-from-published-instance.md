Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c1-c9g
Issue-Step: task#17
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c1-c9g ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c7g.xlarge"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.processorInfo.sustainedClockSpeedInGhz
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.12xlarge"].nitroTpmInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.12xlarge"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.16xlarge"].networkInfo.efaInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.16xlarge"].networkInfo.efaSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.16xlarge"].networkInfo.networkCards.item.interfaceTypeSet.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.16xlarge"].nitroTpmInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.16xlarge"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.2xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.2xlarge"].nitroTpmInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.2xlarge"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.4xlarge"].nitroTpmInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.4xlarge"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.8xlarge"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.8xlarge"].nitroTpmInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.8xlarge"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.metal"].networkInfo.efaInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.metal"].networkInfo.efaSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.metal"].networkInfo.networkCards.item.interfaceTypeSet.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.xlarge"].nitroTpmInfo
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g4dn.xlarge"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.12xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.16xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.2xlarge"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.2xlarge"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.2xlarge"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.48xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.8xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.xlarge"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.xlarge"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.xlarge"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[*]
Issue-Related: 20261214T092347Z-ec2-describeinstancetypes-validcores-enumeration-and-per-card-ena.md
Issue-Related: 20261217T094653Z-ec2-instance-type-offering-and-endpoint-service-catalogs.md
Issue-Related: 20261218T014115Z-ec2-describeinstancetypes-instance-type-catalog-data-diverges-from.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e

# ec2 DescribeInstanceTypes catalog rows diverge from published instance type data

> _Note: this issue was identified against the code base at commit `e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 but the instance-type rows it serves are derived/synthesised rather than the published per-type data, so field after field disagrees with the recording. The replay reports 42 DescribeInstanceTypes clusters with no owning issue and no stub, spread over the ec2-catalog-describe-instance-types-* fixture family; the six below are the distinct symptoms, and all of them share one root cause — the instance-type reference catalog. The open issue 20261212T160736Z-ec2-reference-catalogs-for-instance-types-and-endpoint.md records the same root cause but only carries the r9g/m6i and vpc-endpoint-services replay keys, so none of the keys below are covered by it.

AWS (applies to every cause): Smithy com.amazonaws.ec2#AmazonEC2 DescribeInstanceTypes returns instanceTypeSet/item per instance type with per-type facts that are properties of the hardware, not of the request: currentGeneration, autoRecoverySupported, nitroTpmSupport plus nitroTpmInfo/supportedVersions, dedicatedHostsSupported, processorInfo.sustainedClockSpeedInGhz, vCpuInfo.validCores, ebsInfo.maximumEbsAttachments and ebsInfo.ebsOptimizedInfo (baselineBandwidthInMbps/baselineIops/baselineThroughputInMBps), networkInfo (efaSupported, efaInfo.maximumEfaInterfaces, ipv4AddressesPerInterface, ipv6AddressesPerInterface, maximumNetworkInterfaces, networkCards.item.maximumNetworkInterfaces/defaultEnaQueueCountPerInterface/baselineBandwidthInGbps, interfaceTypeSet) and supportedBootModes. The recorded responses are the contract for those values (recorded behavior only — the model types the members but not their per-type values). The ec2Query serializer must also render doubles exactly as AWS does.

Cause 1 of 6: generation flag is wrong for previous-generation families. Emulator reports currentGeneration 'true' for every c7g size (medium, large, xlarge, 2xlarge, 4xlarge, 8xlarge, 12xlarge, 16xlarge, metal) where the recording has 'false'. Why: clients filter on current-generation to pick launchable types and will offer types AWS marks previous-generation. Fix: the instance-type reference catalog feeding the DescribeInstanceTypes handler. Traces: ec2-catalog-describe-instance-types-c1-c9g#task#17.

Cause 2 of 6: double members are rounded during serialization. Emulator renders ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps as '156.2504' where the recording has '156.25039999999998' for c7g.xlarge. Why: a client comparing or re-serializing the value sees a different number than AWS sends; it is a serializer-level rounding of a double, not a catalog value. Fix: double rendering in the ec2Query response serializer. Traces: ec2-catalog-describe-instance-types-c1-c9g#task#17.

Cause 3 of 6: per-type capability flags and clock speeds are invented. For the recorded type in ec2-catalog-describe-instance-types-c9gd-m5zn#task#5 the emulator reports autoRecoverySupported 'true' (recording 'false'), nitroTpmSupport 'supported' (recording 'unsupported'), processorInfo.sustainedClockSpeedInGhz '3.5' (recording '2.5') and networkCards.item.defaultEnaQueueCountPerInterface '8' (recording '32'). Why: capability gating (NitroTPM, auto-recovery) and capacity planning read these directly. Fix: the reference catalog. Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#5.

Cause 4 of 6: whole sub-structures are absent and network facts are formula-derived for accelerated families. For g4dn.* the emulator omits networkInfo.efaInfo and nitroTpmInfo entirely, reports efaSupported 'false' where the recording says 'true', interfaceTypeSet as the single value 'interface' instead of the list ['interface','efa','efa-only'], ipv4AddressesPerInterface/ipv6AddressesPerInterface '50' instead of '15', maximumNetworkInterfaces '15' instead of '4' (networkCards too), maximumEbsAttachments '26' instead of '25', dedicatedHostsSupported 'true' instead of 'false', nitroTpmSupport 'unsupported' instead of 'supported', and vCpuInfo.validCores starting at 1 instead of the type's real core steps. Why: EFA/placement-group and ENI-budget logic reads exactly these members and will plan launches the real API rejects. Fix: the reference catalog plus the handler's omission of optional sub-structures. Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#7.

Cause 5 of 6: EBS-optimized baselines and validCores steps are computed instead of catalogued for g6.*. Emulator reports g6.xlarge baselineBandwidthInMbps '2000' (recording '1000'), baselineIops '8000' (recording '4000'), baselineThroughputInMBps '250.0' (recording '125.0'), networkCards.item.baselineBandwidthInGbps '0.52' (recording '2.5'), and g6.12xlarge validCores as 1,2,3... where the recording has the type's real steps 3,6,9,12,.... Why: throughput sizing and core-count pinning (cpuOptions) are taken from these values. Fix: the reference catalog. Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#10.

Cause 6 of 6: filtered DescribeInstanceTypes queries answer with fewer/other rows than the matching set. For the filter queries in ec2-catalog-describe-instance-types-c9gd-m5zn#task#11 and #task#12 whole instanceTypeSet items are missing from the response (item[0]..item[7] expected, absent in the emulator's reply) — the expected rows describe L40S/L4 GPU types with their gpuInfo, instanceStorageInfo and networkInfo blocks. Why: a client enumerating types that satisfy a filter gets an incomplete answer and concludes capacity/capability does not exist. Fix: filter evaluation in the DescribeInstanceTypes handler over a complete reference catalog. Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#11, #task#12.

Because all 42 unowned clusters are the same reference-catalog defect, a fixer should re-replay the entire ec2-catalog-describe-instance-types-* fixture family, not only the steps named above.

## Evidence
Replay summary: 42 DescribeInstanceTypes divergence clusters returned with owned_by=[] and stub_path="" (status 200 on both sides — the rows, not the protocol, diverge).
Cause 1/2 — ec2-catalog-describe-instance-types-c1-c9g#task#17: `item[instanceType="c7g.8xlarge"].currentGeneration: expected 'false', got 'true'` (same for c7g.metal/.12xlarge/.xlarge/.4xlarge/.16xlarge/.2xlarge/.medium/.large); `item[instanceType="c7g.xlarge"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps: expected '156.25039999999998', got '156.2504'`.
Cause 3 — ec2-catalog-describe-instance-types-c9gd-m5zn#task#5: `autoRecoverySupported: expected 'false', got 'true'`; `networkInfo.networkCards.item.defaultEnaQueueCountPerInterface: expected '32', got '8'`; `nitroTpmSupport: expected 'unsupported', got 'supported'`; `processorInfo.sustainedClockSpeedInGhz: expected '2.5', got '3.5'`.
Cause 4 — ...#task#7: `g4dn.16xlarge.networkInfo.efaInfo: missing (expected {'maximumEfaInterfaces': '1'}, got None)`; `efaSupported: expected 'true', got 'false'`; `ipv4AddressesPerInterface: expected '15', got '50'`; `maximumNetworkInterfaces: expected '4', got '15'`; `networkCards.item.interfaceTypeSet.item: type_mismatch (expected ['interface','efa','efa-only'], got 'interface')`; `nitroTpmInfo: missing (expected {'supportedVersions': {'item': '2.0'}}, got None)`; `nitroTpmSupport: expected 'supported', got 'unsupported'`; `dedicatedHostsSupported: expected 'false', got 'true'`; `ebsInfo.maximumEbsAttachments: expected '25', got '26'`; `vCpuInfo.validCores.item[0]: expected '2', got '1'`.
Cause 5 — ...#task#10: `g6.xlarge.ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps: expected '1000', got '2000'`; `baselineIops: expected '4000', got '8000'`; `baselineThroughputInMBps: expected '125.0', got '250.0'`; `networkCards.item.baselineBandwidthInGbps: expected '2.5', got '0.52'`; `g6.12xlarge.vCpuInfo.validCores.item[0..8]: expected '3','6','9','12','15','18','21','24',... got '1','2','3','4','5','6','7','8',...`.
Cause 6 — ...#task#11 and #task#12: `instanceTypeSet.item[0]..item[7]: missing (expected {...gpuInfo L40S / L4 ...}, got None)`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay ec2-catalog-describe-instance-types-c1-c9g step task#17 and diff the c7g rows (currentGeneration, baselineThroughputInMBps).
3. Replay ec2-catalog-describe-instance-types-c9gd-m5zn steps task#5, task#7, task#10, task#11, task#12 and diff the per-type members listed in the evidence.
4. Re-replay the whole ec2-catalog-describe-instance-types-* fixture family: all 42 clusters must pass, since they share the reference-catalog root cause.
