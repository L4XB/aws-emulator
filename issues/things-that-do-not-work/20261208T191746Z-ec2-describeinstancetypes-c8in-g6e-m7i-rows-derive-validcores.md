Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-a1-c9g
Issue-Step: task#32
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-a1-c9g ec2-catalog-describe-instance-types-c9gd-m6gd ec2-catalog-describe-instance-types-m6i-r4
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.32xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.8xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.8xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.96xlarge"].networkInfo.networkCards.item[*].baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.96xlarge"].networkInfo.networkCards.item[*].maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.96xlarge"].networkInfo.networkCards.item[*].networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.96xlarge"].networkInfo.networkCards.item[*].peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.96xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-48xl"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-96xl"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-96xl"].networkInfo.networkCards.item[*].baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-96xl"].networkInfo.networkCards.item[*].maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-96xl"].networkInfo.networkCards.item[*].networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-96xl"].networkInfo.networkCards.item[*].peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.12xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.16xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.16xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.24xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.2xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.4xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.8xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="g6e.xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.12xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.16xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.24xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.2xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.48xlarge"].vCpuInfo.validCores.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.4xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.8xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.large"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.metal-24xl"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m7i.xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Related: 20261113T004910Z-ec2-describe-read-paths-return-stale-and-incomplete.md
Issue-Commit: 02ce83c9892f4b0a087af52814f5b2d8b2f58451

# ec2 DescribeInstanceTypes c8in g6e m7i rows derive validCores and network-card facts

> _Note: this issue was identified against the code base at commit `02ce83c9892f4b0a087af52814f5b2d8b2f58451`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 with a body whose per-instance-type hardware facts are computed from the instance type's NAME and SIZE SUFFIX rather than carried as published per-type data. Three catalog pages diverge below, each a separate cause with its own fixture and step. This issue carries 3 causes.

Cause 1 of 3: the a1-c9g catalog page, c8in rows (fixture ec2-catalog-describe-instance-types-a1-c9g, step task#32).
AWS: Smithy: DescribeInstanceTypes -> InstanceTypeInfo.VCpuInfo.ValidCores (target CoreCountList, xmlName validCores) is documented as "The valid number of cores that can be configured for the instance type" - the discrete core counts that type actually accepts, not 1..N. EbsInfo.MaximumEbsAttachments (xmlName maximumEbsAttachments) is "the maximum number of Amazon EBS volumes that can be attached to the instance type". NetworkInfo.MaximumNetworkInterfaces and NetworkCardInfo.{NetworkPerformance, MaximumNetworkInterfaces, BaselineBandwidthInGbps, PeakBandwidthInGbps, DefaultEnaQueueCountPerInterface, MaximumEnaQueueCount} are likewise per-type facts. The model fixes the shapes but not the values, so for the values this is recorded behavior only: the recording shows c8in.48xlarge validCores ascending in steps of 3 from 6 (6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 36, 39, ...) and c8in.metal-48xl maximumEbsAttachments = 64.
Emulator: validCores is emitted as a plain 1..N enumeration (1, 2, 3, 4, ... in place of 6, 9, 12, 15, ...), c8in.metal-48xl maximumEbsAttachments = 128 (and c8in.metal-96xl likewise diverges), and the networkCards members plus networkInfo.maximumNetworkInterfaces for c8in.8xlarge/.24xlarge/.32xlarge/.96xlarge/.metal-96xl (maximumEnaQueueCount, defaultEnaQueueCountPerInterface, maximumNetworkInterfaces, baselineBandwidthInGbps, peakBandwidthInGbps, networkPerformance) are size-derived instead of per-type.
Why: a client that reads validCores to choose a CpuOptions CoreCount for RunInstances picks a value AWS does not accept for that type; a client that sizes EBS attachments or ENA queues/bandwidth from this catalog provisions against limits that do not exist on the real instance type.
Fix: the instance-type catalog data the DescribeInstanceTypes handler reads (the service's seeded instance-type state/table), not its serializer - the rows must carry AWS's published per-type values instead of formulas over the type name.
Traces: ec2-catalog-describe-instance-types-a1-c9g#task#32.

Cause 2 of 3: the c9gd-m6gd catalog page, g6e rows (fixture ec2-catalog-describe-instance-types-c9gd-m6gd, step task#11).
AWS: same modeled members as Cause 1 (VCpuInfo.ValidCores, NetworkCardInfo.BaselineBandwidthInGbps, NetworkCardInfo.DefaultEnaQueueCountPerInterface). Recorded behavior only for the values: g6e.24xlarge validCores is an 8-entry list in steps of 6 (6, 12, 18, 24, 30, 36, 42, 48) and ends there.
Emulator: emits 2, 4, 6, 8, 10, 12, 14, 16 for those eight positions and then CONTINUES past the end of AWS's list with extra entries (18, 20, 22, 24, 26, ...), so both the values and the list length are wrong; the same collapse affects g6e.12xlarge/.16xlarge/.48xlarge, and networkCards.baselineBandwidthInGbps / defaultEnaQueueCountPerInterface for g6e.xlarge/.2xlarge/.4xlarge/.8xlarge/.16xlarge are derived rather than per-type.
Why: the surplus validCores entries advertise core counts the accelerated g6e types never support, so a client that iterates the list and launches with the last entry is refused by AWS.
Fix: the same instance-type catalog data table, for the accelerated-compute (g6e) family rows; the list must be the type's published core-count set, with the published length.
Traces: ec2-catalog-describe-instance-types-c9gd-m6gd#task#11.

Cause 3 of 3: the m6i-r4 catalog page, m7i rows (fixture ec2-catalog-describe-instance-types-m6i-r4, step task#8).
AWS: NetworkCardInfo.DefaultEnaQueueCountPerInterface, "the default number of the ENA queues for each interface", and VCpuInfo.ValidCores as above. Recorded behavior only for the values: every m7i row (m7i.large, .xlarge, .2xlarge, .4xlarge, .8xlarge, .12xlarge, .16xlarge, .24xlarge, .48xlarge, .metal-24xl) reports defaultEnaQueueCountPerInterface = 8, and m7i.48xlarge validCores ascends 4, 6, 8, 10, ...
Emulator: reports defaultEnaQueueCountPerInterface = 16 for every one of those m7i rows, and m7i.48xlarge validCores collapses to 1, 2, 3, 4, ...
Why: a client sizing ENA queue allocation per interface doubles its expectation for the whole m7i family, and the collapsed validCores again offers core counts AWS rejects.
Fix: the same instance-type catalog data table, for the general-purpose Intel (m7i) family rows.
Traces: ec2-catalog-describe-instance-types-m6i-r4#task#8.

Scope note: 48 DescribeInstanceTypes clusters replayed in this sweep carry no owning issue. The three above are the causes this issue is grounded in and carries replay keys for; the remaining unowned clusters of the same family are NOT covered by this issue's pointer. Existing open issues on this operation describe the same general defect but do not carry these fixture steps, so none of them covers these causes: 20261030T124526Z-ec2-describeinstancetypes-serves-a-synthesized-instance-type-catalog.md, 20261117T072456Z-ec2-describeinstancetypes-a1-c9g-page-rows-carry-formula.md, 20261203T142704Z-ec2-describeinstancetypes-c9gd-m6gd-page-rows-are-synthesized.md, 20261203T142704Z-ec2-describeinstancetypes-m6i-r4-page-rows-are-synthesized.md, 20261207T161827Z-ec2-describeinstancetypes-network-card-ena-queue-ebs-optimized.md.

## Evidence
All three steps return HTTP 200 where AWS returns HTTP 200, so the divergence is in the body only.

Cause 1 - ec2-catalog-describe-instance-types-a1-c9g#task#32 (DescribeInstanceTypes, expected 200, actual 200):
  $.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.metal-48xl"].ebsInfo.maximumEbsAttachments: expected '64', got '128'
  $.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c8in.48xlarge"].vCpuInfo.validCores.item[0..11]: expected '6','9','12','15','18','21','24','27','30','33','36','39'; got '1','2','3','4','5','6','7','8','9','10','11','12'
  further diverging keys in the same cluster: c8in.24xlarge networkInfo.networkCards.item.maximumEnaQueueCount; c8in.32xlarge networkInfo.maximumNetworkInterfaces, networkCards.item.defaultEnaQueueCountPerInterface, networkCards.item.maximumNetworkInterfaces; c8in.8xlarge networkInfo.maximumNetworkInterfaces, networkCards.item.defaultEnaQueueCountPerInterface, networkCards.item.maximumNetworkInterfaces; c8in.96xlarge and c8in.metal-96xl networkCards.item[0]/item[1].{baselineBandwidthInGbps, maximumEnaQueueCount, networkPerformance, peakBandwidthInGbps}; c8in.large networkCards.item.maximumEnaQueueCount; c8in.metal-96xl ebsInfo.maximumEbsAttachments; c8in.96xlarge vCpuInfo.validCores.item[0..95].

Cause 2 - ec2-catalog-describe-instance-types-c9gd-m6gd#task#11 (DescribeInstanceTypes, expected 200, actual 200):
  $...item[instanceType="g6e.24xlarge"].vCpuInfo.validCores.item[0..7]: expected '6','12','18','24','30','36','42','48'; got '2','4','6','8','10','12','14','16'
  $...item[instanceType="g6e.24xlarge"].vCpuInfo.validCores.item[8..13]: expected None (list ends), got '18','20','22','24','26',... (extra entries)
  further diverging keys: g6e.12xlarge / g6e.16xlarge / g6e.48xlarge vCpuInfo.validCores.item[*]; g6e.xlarge/.2xlarge/.4xlarge/.8xlarge/.16xlarge networkInfo.networkCards.item.{baselineBandwidthInGbps, defaultEnaQueueCountPerInterface}.

Cause 3 - ec2-catalog-describe-instance-types-m6i-r4#task#8 (DescribeInstanceTypes, expected 200, actual 200):
  $...item[instanceType="m7i.<size>"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface: expected '8', got '16' - for m7i.large, m7i.xlarge, m7i.2xlarge, m7i.4xlarge, m7i.8xlarge, m7i.12xlarge, m7i.16xlarge, m7i.24xlarge, m7i.48xlarge and m7i.metal-24xl
  $...item[instanceType="m7i.48xlarge"].vCpuInfo.validCores.item[0..3]: expected '4','6','8','10'; got '1','2','3','4' (and the same collapse across item[0..95])

The expected values are those of the recorded AWS responses; the actual values are the emulator's. No per-run value (request id, timestamp, host) is part of any of these assertions.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture ec2-catalog-describe-instance-types-a1-c9g up to step task#32 and compare $.DescribeInstanceTypesResponse.instanceTypeSet for the c8in rows: vCpuInfo.validCores, ebsInfo.maximumEbsAttachments and networkInfo.networkCards.* diverge while the status is 200 on both sides.
3. Replay fixture ec2-catalog-describe-instance-types-c9gd-m6gd step task#11 and compare the g6e rows' vCpuInfo.validCores (values and list length) and networkInfo.networkCards.{baselineBandwidthInGbps,defaultEnaQueueCountPerInterface}.
4. Replay fixture ec2-catalog-describe-instance-types-m6i-r4 step task#8 and compare the m7i rows' networkInfo.networkCards.item.defaultEnaQueueCountPerInterface (8 vs 16) and m7i.48xlarge vCpuInfo.validCores.
5. All three steps must match the recorded bodies before this issue is closed.
