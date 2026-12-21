Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-c9gd-m5zn
Issue-Step: task#20
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-c9gd-m5zn ec2-catalog-describe-instance-types-m6a-p5
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="i3en.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8idn.metal-48xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="m8idn.metal-96xl"].ebsInfo.attachmentLimitType
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.ebsInfo.maximumEbsAttachments
Issue-Related: 20261207T145149Z-ec2-describeinstancetypes-serves-wrong-instance-type-catalog-attributes.md
Issue-Related: 20261212T203927Z-ec2-describeinstancetypes-m8idb-m8idn-r6i-and-r9g-z1d.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# ec2 DescribeInstanceTypes EBS attachment and ebs-optimized figures synthesized

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 OK but the ebsInfo block it serves is computed from a generic rule rather than read from the per-type AWS data, so the EBS-optimized bandwidth/IOPS/throughput figures, the attachment limit type and the attachment count all diverge. Three clusters of the wire corpus fail on this, all in the same component.

Cause 1 of 3: ebsInfo.ebsOptimizedInfo figures are scaled wrongly for storage-optimized types (representative: fixture ec2-catalog-describe-instance-types-c9gd-m5zn, step task#20).
  AWS: DescribeInstanceTypes returns per-type InstanceTypeInfo (Smithy: output member InstanceTypes -> InstanceTypeInfoList, xmlName instanceTypeSet; no modeled errors). Each item's ebsInfo.ebsOptimizedInfo carries that type's published baselineBandwidthInMbps, baselineIops, baselineThroughputInMBps and the matching maximum* members, and ebsInfo.maximumEbsAttachments its published attachment count (recorded behavior only).
  Emulator: it serves derived numbers for the same types - the recording has baselineBandwidthInMbps 9500 / baselineIops 40000 / baselineThroughputInMBps 1187.5 where the emulator answers 15200 / 60000 / 1900.0, with the maximum* members off by the same factor, and networkCards.item.baselineBandwidthInGbps and defaultEnaQueueCountPerInterface diverging on the same items. The throughput member is also rounded ('288.4' where AWS reports '288.3875').
  Why: a client that provisions volumes against the type's EBS ceiling is told it has 60% more bandwidth and IOPS than the type really provides, so a plan the emulator validates fails on AWS.
  Fix: the instance-type reference catalog behind the DescribeInstanceTypes handler - ebsOptimizedInfo must come from the per-type data, including the unrounded throughput value.
  Traces: ec2-catalog-describe-instance-types-c9gd-m5zn#task#20.

Cause 2 of 3: ebsInfo.attachmentLimitType, maximumEbsAttachments and connection-tracking defaults are generic (representative: fixture ec2-catalog-describe-instance-types-m6a-p5, step task#24).
  AWS: for types with dedicated EBS attachment slots, ebsInfo.attachmentLimitType is 'dedicated' and maximumEbsAttachments is that type's count; networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout is the type's default, and enaSrdSupported/phcSupport/rebootMigrationSupport/secondaryNetworkSupported/trafficMirroringSupport are per-type capability flags (recorded behavior only).
  Emulator: it answers attachmentLimitType 'shared' where the recording has 'dedicated', maximumEbsAttachments 26 where it has 32, ebsOptimizedInfo maximumBandwidthInMbps 4750 where it has 10000 (and maximumIops 18750 where it has 40000), defaultTcpEstablishedTimeout 432000 where it has 350, enaSrdSupported true where it is false, and ipv4AddressesPerInterface 30 where it has 50.
  Why: a client that counts dedicated EBS attachment slots, or that relies on the reported idle-connection timeout, configures the instance against values AWS does not report for that type.
  Fix: same component - the ebsInfo and networkInfo.connectionTrackingConfiguration rows of the per-type catalog.
  Traces: ec2-catalog-describe-instance-types-m6a-p5#task#24.

Cause 3 of 3: maximumEbsAttachments is reported far above the type's real limit (representative: fixture ec2-catalog-describe-instance-types-m6a-p5, step task#30, also failing at step task#32).
  AWS: ebsInfo.maximumEbsAttachments is the type's published attachment count - the recording reports 9 for the queried type (recorded behavior only).
  Emulator: it answers 31.
  Why: a client that attaches volumes up to the advertised maximum is told it may attach 31 where AWS permits 9, so the attachments that exceed the real limit are refused on AWS after the emulator admitted them.
  Fix: same component - the maximumEbsAttachments column of the per-type catalog.
  Traces: ec2-catalog-describe-instance-types-m6a-p5#task#30, ec2-catalog-describe-instance-types-m6a-p5#task#32.

The open issue 20261212T160736Z-ec2-reference-catalogs-for-instance-types-and-endpoint.md covers derived ec2 reference-catalog rows generally; the replay does not report these clusters as owned by it, so they are filed here.

## Evidence
Step ec2-catalog-describe-instance-types-c9gd-m5zn#task#20 (expected 200, got 200): item[instanceType="i3en.12xlarge"].ebsInfo.ebsOptimizedInfo.baselineBandwidthInMbps expected '9500', got '15200'; .baselineIops expected '40000', got '60000'; .baselineThroughputInMBps expected '1187.5', got '1900.0'; maximumBandwidthInMbps expected '9500', got '15200'; maximumIops expected '40000', got '60000'; item[instanceType="i3en.2xlarge"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps expected '288.3875', got '288.4'; .networkInfo.networkCards.item.baselineBandwidthInGbps expected '8.4', got '8.3'; .defaultEnaQueueCountPerInterface expected '8', got '16'.
Step ec2-catalog-describe-instance-types-m6a-p5#task#24 (expected 200, got 200): item[instanceType="m8idn.4xlarge"].ebsInfo.attachmentLimitType expected 'dedicated', got 'shared'; .ebsInfo.maximumEbsAttachments expected '32', got '26'; .ebsOptimizedInfo.maximumBandwidthInMbps expected '10000', got '4750'; .maximumIops expected '40000', got '18750'; networkInfo.connectionTrackingConfiguration.defaultTcpEstablishedTimeout expected '350', got '432000'; networkInfo.enaSrdSupported expected 'false', got 'true'; networkInfo.ipv4AddressesPerInterface expected '50', got '30'.
Step ec2-catalog-describe-instance-types-m6a-p5#task#30 (expected 200, got 200): instanceTypeSet.item.ebsInfo.maximumEbsAttachments expected '9', got '31'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture ec2-catalog-describe-instance-types-c9gd-m5zn step task#20 and compare each item's ebsInfo.ebsOptimizedInfo members against the recorded response.
3. Replay fixture ec2-catalog-describe-instance-types-m6a-p5 steps task#24, task#30 and task#32 and compare ebsInfo.attachmentLimitType, ebsInfo.maximumEbsAttachments and networkInfo.connectionTrackingConfiguration against the recording.
