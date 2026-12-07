Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-catalog-describe-instance-types-a1-c9g
Issue-Step: task#34
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-catalog-describe-instance-types-a1-c9g ec2-catalog-describe-instance-types-m6i-r4 ec2-catalog-describe-instance-types-r5-r8in ec2-catalog-describe-instance-types-r9g-z1d
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.16xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.16xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.16xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.2xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.2xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.4xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.4xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.4xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.8xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.8xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.8xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.8xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="c9g.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.vCpuInfo.validCores.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.maximumNetworkCards
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item[*]
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item.networkInfo.networkCards.item[*].interfaceTypeSet.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.12xlarge"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.12xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.12xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.16xlarge"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.16xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.16xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.2xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.2xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.4xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.4xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.4xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.8xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.8xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.large"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.large"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.large"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.large"].nitroEnclavesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.medium"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.medium"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.metal"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.metal"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.metal"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.metal"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.metal"].phcSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.metal"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.xlarge"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7g.xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.12xlarge"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.12xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.12xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.12xlarge"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.12xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.12xlarge"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.16xlarge"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.16xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.16xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.16xlarge"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.16xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.16xlarge"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.2xlarge"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.4xlarge"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.8xlarge"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.8xlarge"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.8xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.8xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.8xlarge"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.8xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.8xlarge"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].nitroEnclavesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.large"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.medium"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.metal"].ebsInfo.maximumEbsAttachments
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.metal"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.metal"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.metal"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.metal"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.metal"].phcSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].ebsInfo.ebsOptimizedInfo.baselineThroughputInMBps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].networkInfo.enaSrdSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].networkInfo.flexibleEnaQueuesSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].networkInfo.ipv4AddressesPerSecondaryInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].networkInfo.ipv6Supported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].networkInfo.secondaryNetworkSupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r7gd.xlarge"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.12xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.12xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.12xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.12xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.16xlarge"].vCpuInfo.validCores.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.24xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.24xlarge"].networkInfo.networkCards.item.defaultEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.24xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.24xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.2xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.2xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.2xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.2xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.2xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.2xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.2xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.48xlarge"].vCpuInfo.validCores.item
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.4xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.4xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.4xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.4xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.4xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.4xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.4xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkCards.item.maximumNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkCards.item.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkCards.item.peakBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.8xlarge"].networkInfo.networkPerformance
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.large"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.large"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.large"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.large"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.medium"].networkInfo.ipv4AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.medium"].networkInfo.ipv6AddressesPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.medium"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.medium"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.medium"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.medium"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.metal-48xl"].autoRecoverySupported
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.metal-48xl"].nitroTpmSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.metal-48xl"].rebootMigrationSupport
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.xlarge"].ebsInfo.ebsOptimizedInfo.baselineIops
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.xlarge"].networkInfo.networkCards.item.additionalFlexibleNetworkInterfaces
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.xlarge"].networkInfo.networkCards.item.baselineBandwidthInGbps
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.xlarge"].networkInfo.networkCards.item.maximumEnaQueueCount
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="r9gd.xlarge"].networkInfo.networkCards.item.maximumEnaQueueCountPerInterface
Issue-Key: ec2|DescribeInstanceTypes|2xx->2xx|$.DescribeInstanceTypesResponse.instanceTypeSet.item[instanceType="t3.2xlarge"].vCpuInfo.validCores.item
Issue-Related: 20261030T124526Z-ec2-describeinstancetypes-serves-a-synthesized-instance-type-catalog.md
Issue-Related: 20261129T051558Z-ec2-static-reference-catalogs-serve-synthesized-rows-instead.md
Issue-Related: 20261202T035921Z-ec2-describeinstancetypes-catalog-rows-diverge-per-instance-family-absent.md
Issue-Related: 20261203T142704Z-ec2-describeinstancetypes-m6i-r4-page-rows-are-synthesized.md
Issue-Related: 20261203T223512Z-ec2-describeinstancetypes-omits-gpuinfo-and-derives-accelerator-family.md
Issue-Related: 20261203T235133Z-ec2-describeinstancetypes-catalog-rows-are-size-derived-instead.md
Issue-Commit: 93bfde7e0f443f8056b6f98a0f68338e97fc2614

# ec2 DescribeInstanceTypes network-card, ENA-queue, EBS-optimized and validCores attributes diverge from the published catalog (7 causes)

> _Note: this issue was identified against the code base at commit `93bfde7e0f443f8056b6f98a0f68338e97fc2614`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceTypes

## Description
DescribeInstanceTypes answers 200 with the right XML shape, but the per-instance-type attribute VALUES the emulator serves are computed from internal formulas (bandwidth scaled linearly by size, a single validCores entry, fixed ENA queue counts, blanket capability booleans) instead of being the published per-instance-type catalog AWS returns. Seven distinct attribute groups diverge; each is a separate cause below. All seven are DescribeInstanceTypes 200->200 value divergences on the ec2 service.

Note on existing issues: four open issues already describe this operation's catalog as synthesized (20261030T124526Z-ec2-describeinstancetypes-serves-a-synthesized-instance-type-catalog.md, 20261124T131456Z-ec2-describeinstancetypes-serves-a-locally-minted-instance-type.md, 20261130T131753Z-ec2-describeinstancetypes-serves-a-synthesized-instance-type-catalog-16c302.md, 20261207T145149Z-ec2-describeinstancetypes-serves-wrong-instance-type-catalog-attributes.md). None of them carries the replay keys of the seven clusters below (the replay reports them as unowned), so they are filed here; a fixer should treat them as additional rows/fields of the same catalog table.

Cause 1 of 7 - EBS-optimized and network figures scaled by a formula for the c9g family (fixture ec2-catalog-describe-instance-types-a1-c9g, step task#34).
AWS: Smithy: DescribeInstanceTypes -> InstanceTypeInfo.ebsInfo.ebsOptimizedInfo (EbsOptimizedInfo.baselineBandwidthInMbps integer 'The baseline bandwidth performance for an EBS-optimized instance type, in Mbps', baselineIops, baselineThroughputInMBps double) and networkInfo.networkCards (NetworkCardInfo.baselineBandwidthInGbps/peakBandwidthInGbps double, networkPerformance string). These are published per-instance-type constants; recorded behavior shows AWS returning the published values for each size of the family.
Emulator: returns derived figures instead - for c9g.2xlarge baselineBandwidthInMbps 12160 instead of 3000, baselineIops 12160 instead of 12000, baselineThroughputInMBps 380.0 instead of 375.0, networkCards.item.baselineBandwidthInGbps 4.2 instead of 4.25, networkPerformance 'Up to 20 Gigabit' instead of 'Up to 17 Gigabit', peakBandwidthInGbps 20.0 instead of 17.0; the same drift repeats at c9g.8xlarge (12160/48640/1520.0 instead of 12000/48000/1500.0) and across the other sizes in the cluster.
Why: a client sizing EBS or network capacity, or asserting on a catalog row, reads throughput and bandwidth numbers that do not exist for the instance type, so capacity planning, cost models and golden-file comparisons are all wrong.
Fix: the DescribeInstanceTypes catalog data (the instance-type attribute table the operation's handler reads), not the serializer - the shape and status are already correct.
Traces: ec2-catalog-describe-instance-types-a1-c9g#task#34.

Cause 2 of 7 - per-network-card ENA queue count and per-card networkPerformance are constants instead of the card's published values (fixture ec2-catalog-describe-instance-types-m6i-r4, step task#39).
AWS: Smithy: NetworkCardInfo.defaultEnaQueueCountPerInterface integer 'The default number of the ENA queues for each interface' and NetworkCardInfo.networkPerformance 'The network performance of the network card'. Recorded behavior: every network card of the multi-card type reports defaultEnaQueueCountPerInterface 32 and the per-card networkPerformance '100 Gigabit' (the card's own rate, not the instance total).
Emulator: reports defaultEnaQueueCountPerInterface 8 on every card and per-card networkPerformance '3200 Gigabit' - i.e. a fixed queue count and the instance-wide aggregate bandwidth repeated on each card entry.
Why: a client that sizes ENA queues or picks a card by its rate sees one card appearing to carry the whole instance's bandwidth and a queue budget four times too small.
Fix: the DescribeInstanceTypes catalog data - per-network-card rows must carry the card's own published rate and queue counts.
Traces: ec2-catalog-describe-instance-types-m6i-r4#task#39.

Cause 3 of 7 - multi-card network topology, EFA limits and dedicated-host support wrong for a large accelerated type (fixture ec2-catalog-describe-instance-types-m6i-r4, step task#42).
AWS: Smithy: NetworkInfo.maximumNetworkCards/maximumNetworkInterfaces integers, NetworkInfo.efaInfo.maximumEfaInterfaces, NetworkInfo.ipv4AddressesPerSecondaryInterface, NetworkCardInfo.maximumNetworkInterfaces, NetworkCardInfo.interfaceTypeSet (list, 'The supported interface types for the network card'), InstanceTypeInfo.dedicatedHostsSupported boolean. Recorded behavior: maximumNetworkCards 17, maximumNetworkInterfaces 68, maximumEfaInterfaces 16, ipv4AddressesPerSecondaryInterface present with value 0, per-card maximumNetworkInterfaces 4, per-card interfaceTypeSet a single 'interface' entry, dedicatedHostsSupported false, per-card baselineBandwidthInGbps/peakBandwidthInGbps the published card rates (350.0 on card 0, 400.0 on card 1).
Emulator: maximumNetworkCards 8, maximumNetworkInterfaces 15, maximumEfaInterfaces 8, ipv4AddressesPerSecondaryInterface omitted entirely, per-card maximumNetworkInterfaces 1, per-card interfaceTypeSet ['interface','efa','efa-only'], dedicatedHostsSupported true, and every card's bandwidth flattened to 12.5 Gbps with networkPerformance '12.5 Gigabit'.
Why: a client that plans EFA placement, counts attachable interfaces or branches on dedicated-host support gets a topology that cannot be realized, and an absent ipv4AddressesPerSecondaryInterface member makes a strict client treat the field as unsupported rather than zero.
Fix: the DescribeInstanceTypes catalog data (network/EFA/host-support columns of the instance-type table).
Traces: ec2-catalog-describe-instance-types-m6i-r4#task#42.

Cause 4 of 7 - secondary-IP and ENA-SRD capability flags inverted for the r7g family (fixture ec2-catalog-describe-instance-types-r5-r8in, step task#16).
AWS: Smithy: NetworkInfo.ipv4AddressesPerSecondaryInterface, NetworkInfo.secondaryNetworkSupported, NetworkInfo.enaSrdSupported, NetworkCardInfo.baselineBandwidthInGbps, EbsOptimizedInfo.baselineThroughputInMBps, EbsInfo.maximumEbsAttachments, InstanceTypeInfo.nitroTpmSupport/phcSupport/rebootMigrationSupport/nitroEnclavesSupport. Recorded behavior for r7g sizes: ipv4AddressesPerSecondaryInterface 0, secondaryNetworkSupported false, enaSrdSupported true on r7g.16xlarge, baselineBandwidthInGbps 3.75 on r7g.2xlarge and 1.876 on r7g.xlarge, baselineThroughputInMBps 156.25039999999998 on r7g.xlarge.
Emulator: ipv4AddressesPerSecondaryInterface 30/15/50 (scaled with size), secondaryNetworkSupported true, enaSrdSupported false on r7g.16xlarge, baselineBandwidthInGbps 3.12 and 1.56 (a size-linear derivation), baselineThroughputInMBps rounded to 156.25, plus divergent maximumEbsAttachments, nitroTpmSupport, phcSupport and rebootMigrationSupport on r7g.metal.
Why: a client that checks secondaryNetworkSupported or ENA-SRD before enabling a feature takes the wrong branch, and the rounded throughput breaks exact catalog comparisons.
Fix: the DescribeInstanceTypes catalog data - capability booleans must be per-instance-type published values, not defaults, and doubles must be stored at full published precision.
Traces: ec2-catalog-describe-instance-types-r5-r8in#task#16.

Cause 5 of 7 - IPv6 support reported as unsupported and flexible-ENA-queue support as supported for the r7gd family (fixture ec2-catalog-describe-instance-types-r5-r8in, step task#17).
AWS: Smithy: NetworkInfo.ipv6Supported boolean, NetworkInfo.ipv6AddressesPerInterface integer, NetworkInfo.flexibleEnaQueuesSupport, InstanceTypeInfo.rebootMigrationSupport. Recorded behavior for r7gd sizes: ipv6Supported true with ipv6AddressesPerInterface equal to the per-interface IPv4 allowance (50 on r7gd.16xlarge, 15 on r7gd.xlarge), ipv4AddressesPerSecondaryInterface 0, flexibleEnaQueuesSupport 'unsupported', rebootMigrationSupport 'unsupported'.
Emulator: ipv6Supported false with ipv6AddressesPerInterface 0, ipv4AddressesPerSecondaryInterface 50/15, flexibleEnaQueuesSupport 'supported', rebootMigrationSupport 'supported' - the IPv4/IPv6 columns are effectively swapped and the two enum-valued capabilities are defaulted to 'supported'.
Why: a client that selects an instance type for a dual-stack subnet is told the type cannot do IPv6 at all, and one that enables flexible ENA queues or reboot migration is told an unsupported feature is available.
Fix: the DescribeInstanceTypes catalog data (IPv6 and capability-enum columns).
Traces: ec2-catalog-describe-instance-types-r5-r8in#task#17.

Cause 6 of 7 - ENA-queue members omitted and card bandwidth truncated for the r9gd family; validCores collapsed to one value (fixture ec2-catalog-describe-instance-types-r9g-z1d, step task#2).
AWS: Smithy: NetworkCardInfo.additionalFlexibleNetworkInterfaces, NetworkCardInfo.maximumEnaQueueCount ('The maximum number of the ENA queues'), NetworkCardInfo.maximumEnaQueueCountPerInterface, NetworkCardInfo.defaultEnaQueueCountPerInterface, NetworkCardInfo.baselineBandwidthInGbps/peakBandwidthInGbps, VCpuInfo.validCores (CoreCountList, 'The valid number of cores that can be configured for the instance type'). Recorded behavior on r9gd.16xlarge: additionalFlexibleNetworkInterfaces 0, maximumEnaQueueCount 256, maximumEnaQueueCountPerInterface 64, defaultEnaQueueCountPerInterface 16, baselineBandwidthInGbps 34.0, networkPerformance '34 Gigabit', and validCores the full even-numbered list 4..64.
Emulator: omits additionalFlexibleNetworkInterfaces, maximumEnaQueueCount and maximumEnaQueueCountPerInterface entirely, reports defaultEnaQueueCountPerInterface 8, baselineBandwidthInGbps/peakBandwidthInGbps 33.33 with networkPerformance '33.33 Gigabit', and emits validCores as the single value 64 instead of a list; the same pattern repeats across the r9gd sizes in the cluster.
Why: a client reading the ENA queue budget finds the members missing and must guess; a client enumerating configurable core counts for CPU-options sees exactly one choice, so a legal core count is rejected client-side.
Fix: the DescribeInstanceTypes catalog data plus the validCores projection in the operation's response construction - the member is a list of every configurable core count, not just the maximum.
Traces: ec2-catalog-describe-instance-types-r9g-z1d#task#2.

Cause 7 of 7 - validCores returns a scalar instead of the full core-count list on t3 sizes (fixture ec2-catalog-describe-instance-types-r9g-z1d, step task#5).
AWS: Smithy: VCpuInfo.validCores targets CoreCountList, 'The valid number of cores that can be configured for the instance type'. Recorded behavior for t3.2xlarge: validCores.item is the list ['2','4'].
Emulator: validCores.item is the single value '4' (type_mismatch - a scalar where a repeated element is required).
Why: an XML/SDK client deserializing CoreCountList gets a one-element list, so CPU-options validation rejects the smaller legal core count; a client that indexes the list sees a shape it cannot parse consistently across instance types.
Fix: the DescribeInstanceTypes response construction for VCpuInfo.validCores - always serialize every configurable core count as repeated <item> elements, sourced from the catalog row.
Traces: ec2-catalog-describe-instance-types-r9g-z1d#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (458 fixtures, 4304 steps, 3873 passed, score 90.0%) reports 291 divergence clusters; 53 are unowned and unstubbed and ALL 53 are ec2 DescribeInstanceTypes 200->200 value divergences. The seven clusters bundled here, expected (AWS, recorded) vs actual (emulator):

1) ec2-catalog-describe-instance-types-a1-c9g#task#34 - c9g.2xlarge ebsOptimizedInfo.baselineBandwidthInMbps expected 3000 got 3040; baselineIops expected 12000 got 12160; baselineThroughputInMBps expected 375.0 got 380.0; networkCards.item.baselineBandwidthInGbps expected 4.25 got 4.2; networkCards.item.networkPerformance expected 'Up to 17 Gigabit' got 'Up to 20 Gigabit'; peakBandwidthInGbps expected 17.0 got 20.0; networkInfo.networkPerformance expected 'Up to 17 Gigabit' got 'Up to 20 Gigabit'; c9g.8xlarge baselineBandwidthInMbps expected 12000 got 12160, baselineIops expected 48000 got 48640, baselineThroughputInMBps expected 1500.0 got 1520.0, maximumBandwidthInMbps expected 12000 got 12160.

2) ec2-catalog-describe-instance-types-m6i-r4#task#39 - networkCards.item[0..5+].defaultEnaQueueCountPerInterface expected 32 got 8; networkCards.item[0..5+].networkPerformance expected '100 Gigabit' got '3200 Gigabit'; vCpuInfo.validCores.item also diverges.

3) ec2-catalog-describe-instance-types-m6i-r4#task#42 - dedicatedHostsSupported expected false got true; networkInfo.efaInfo.maximumEfaInterfaces expected 16 got 8; networkInfo.ipv4AddressesPerSecondaryInterface expected '0' got None (member missing); maximumNetworkCards expected 17 got 8; maximumNetworkInterfaces expected 68 got 15; networkCards.item[0].baselineBandwidthInGbps expected 350.0 got 12.5; networkCards.item[0].defaultEnaQueueCountPerInterface expected 32 got 8; networkCards.item[0].interfaceTypeSet.item expected 'interface' got ['interface','efa','efa-only']; networkCards.item[0].maximumNetworkInterfaces expected 4 got 1; networkCards.item[0].networkPerformance expected '400 Gigabit' got '12.5 Gigabit'; networkCards.item[1].baselineBandwidthInGbps expected 400.0 got 12.5; plus nitroEnclavesSupport, processorInfo.sustainedClockSpeedInGhz, rebootMigrationSupport, trafficMirroringSupport and the whole validCores list.

4) ec2-catalog-describe-instance-types-r5-r8in#task#16 - r7g.8xlarge ipv4AddressesPerSecondaryInterface expected 0 got 30; secondaryNetworkSupported expected false got true; r7g.2xlarge ipv4AddressesPerSecondaryInterface expected 0 got 15, networkCards.item.baselineBandwidthInGbps expected 3.75 got 3.12; r7g.16xlarge enaSrdSupported expected true got false, ipv4AddressesPerSecondaryInterface expected 0 got 50; r7g.xlarge ebsOptimizedInfo.baselineThroughputInMBps expected 156.25039999999998 got 156.25, networkCards.item.baselineBandwidthInGbps expected 1.876 got 1.56; r7g.metal maximumEbsAttachments, nitroTpmSupport, phcSupport, rebootMigrationSupport also diverge.

5) ec2-catalog-describe-instance-types-r5-r8in#task#17 - r7gd.16xlarge flexibleEnaQueuesSupport expected 'unsupported' got 'supported'; ipv4AddressesPerSecondaryInterface expected 0 got 50; ipv6AddressesPerInterface expected 50 got 0; ipv6Supported expected true got false; secondaryNetworkSupported expected false got true; rebootMigrationSupport expected 'unsupported' got 'supported'; r7gd.xlarge baselineThroughputInMBps expected 156.25039999999998 got 156.25, enaSrdSupported expected false got true, ipv6AddressesPerInterface expected 15 got 0.

6) ec2-catalog-describe-instance-types-r9g-z1d#task#2 - r9gd.16xlarge networkCards.item.additionalFlexibleNetworkInterfaces expected '0' got None; maximumEnaQueueCount expected '256' got None; maximumEnaQueueCountPerInterface expected '64' got None; defaultEnaQueueCountPerInterface expected 16 got 8; baselineBandwidthInGbps expected 34.0 got 33.33; networkPerformance expected '34 Gigabit' got '33.33 Gigabit'; peakBandwidthInGbps expected 34.0 got 33.33; vCpuInfo.validCores.item expected ['4','6',...,'64'] got '64'; same pattern on r9gd.12xlarge/24xlarge/2xlarge/4xlarge/8xlarge/large/medium/xlarge and r9gd.metal-48xl.

7) ec2-catalog-describe-instance-types-r9g-z1d#task#5 - t3.2xlarge vCpuInfo.validCores.item type_mismatch: expected ['2','4'] got '4'.

All seven answered HTTP 200 with HTTP 200 expected; no error code or message is involved - the divergence is in the served attribute values and in two cases in member presence/cardinality.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Representative: replay fixture ec2-catalog-describe-instance-types-a1-c9g step task#34 - a DescribeInstanceTypes call over the c9g family - and diff the DescribeInstanceTypesResponse.instanceTypeSet items against the recorded response; ebsOptimizedInfo and networkCards figures differ as listed in the evidence.
3. Repeat for the other six bundled causes, each of which must be re-replayed to confirm the fix: ec2-catalog-describe-instance-types-m6i-r4#task#39, ec2-catalog-describe-instance-types-m6i-r4#task#42, ec2-catalog-describe-instance-types-r5-r8in#task#16, ec2-catalog-describe-instance-types-r5-r8in#task#17, ec2-catalog-describe-instance-types-r9g-z1d#task#2, ec2-catalog-describe-instance-types-r9g-z1d#task#5.
4. For cause 7, the shortest check: call DescribeInstanceTypes with InstanceType=t3.2xlarge and confirm vCpuInfo.validCores serializes two <item> elements (2 and 4), not one.
