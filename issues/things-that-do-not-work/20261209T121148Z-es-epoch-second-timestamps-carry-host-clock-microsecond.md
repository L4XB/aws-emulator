Issue-Source: trace-sweep-divergence
Issue-Trace: application-tag-set-lifecycle
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: application-tag-set-lifecycle es-package-version-history-lifecycle opensearch-peer-domains-connection-dry-run-and-package-listing opensearch-dictionary-package-revisions opensearch-domain-dictionary-associations
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|CreateApplication|2xx->2xx|$.createdAt
Issue-Key: es|GetApplication|2xx->2xx|$.createdAt
Issue-Key: es|GetApplication|2xx->2xx|$.lastUpdatedAt
Issue-Key: es|CreatePackage|2xx->2xx|$.PackageDetails.CreatedAt
Issue-Key: es|CreatePackage|2xx->2xx|$.PackageDetails.LastUpdatedAt
Issue-Key: es|DescribePackages|2xx->2xx|$.PackageDetailsList[*].CreatedAt
Issue-Key: es|DescribePackages|2xx->2xx|$.PackageDetailsList[*].LastUpdatedAt
Issue-Key: es|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*].CreatedAt
Issue-Key: es|GetPackageVersionHistory|2xx->2xx|$.PackageVersionHistoryList[*]
Issue-Key: es|ListDomainsForPackage|2xx->2xx|$.DomainPackageDetailsList[*].LastUpdated
Issue-Key: es|DissociatePackage|2xx->2xx|$.DomainPackageDetails.LastUpdated
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: epoch-second timestamps carry host-clock microsecond precision on eight package and application reads

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Every epoch-second timestamp the es crate serializes is written at the raw host clock's sub-millisecond precision instead of the granularity AWS serializes. The divergence is one serializer defect reached through eight operations; each is listed as its own cause because each has its own fixture step a fixer must re-replay. 8 causes.

AWS (common to all eight): Smithy: these members target the service's timestamp shapes (CreatedAt, LastUpdated) and are serialized by the awsJson/restJson epochSeconds rule. The recorded responses carry epoch seconds at millisecond granularity — e.g. the published catalog rows in the same corpus serialize as 1745506273.179 and 1753272650.518, three decimal places. The requirement is the granularity, not any particular instant: a timestamp from one run is never part of the contract.
Emulator (common to all eight): serializes the host clock verbatim, producing six- and seven-digit fractional parts (e.g. 1796816912.988221, 1796817116.5879567).
Why: a client that round-trips the value through a millisecond-precision time type (the JVM Instant/Date path, JavaScript Date, most SQL TIMESTAMP columns) truncates or rounds it, so a value it writes back no longer equals the one it read, and equality-based change detection and conditional updates keyed on a last-updated timestamp fire spuriously.
Fix: the timestamp serializer the es crate's response encoders share — round/format epoch-second timestamps to millisecond granularity at the serialization boundary.

Cause 1 of 8 — CreateApplication.createdAt. Traces: application-tag-set-lifecycle#setup#1.
Cause 2 of 8 — GetApplication.createdAt and .lastUpdatedAt. Traces: application-tag-set-lifecycle#task#2.
Cause 3 of 8 — CreatePackage.PackageDetails.CreatedAt and .LastUpdatedAt. Traces: es-package-version-history-lifecycle#task#4.
Cause 4 of 8 — DescribePackages.PackageDetailsList[].CreatedAt and .LastUpdatedAt. Traces: es-package-version-history-lifecycle#task#5 (cluster also covers #task#8 and opensearch-dictionary-package-revisions#task#5, #task#6, #task#9).
Cause 5 of 8 — GetPackageVersionHistory.PackageVersionHistoryList[].CreatedAt. Traces: es-package-version-history-lifecycle#task#6.
Cause 6 of 8 — GetPackageVersionHistory after an update: the same CreatedAt defect on both history entries, which is what makes both list elements compare unequal. Traces: es-package-version-history-lifecycle#task#9 (cluster also covers opensearch-dictionary-package-revisions#task#10).
Cause 7 of 8 — ListDomainsForPackage.DomainPackageDetailsList[].LastUpdated. Traces: opensearch-domain-dictionary-associations#task#11 (cluster also covers opensearch-peer-domains-connection-dry-run-and-package-listing#task#21).
Cause 8 of 8 — DissociatePackage.DomainPackageDetails.LastUpdated. Traces: opensearch-peer-domains-connection-dry-run-and-package-listing#task#22.

## Evidence
Recorded shape class vs emulator value, per cause:
1. $.createdAt: expected epoch seconds at millisecond granularity, got 1796816912.988221.
2. $.createdAt and $.lastUpdatedAt: got 1796816912.988221.
3. $.PackageDetails.CreatedAt / .LastUpdatedAt: got 1796817116.5879567.
4. $.PackageDetailsList[0].CreatedAt got 1796817116.5879567, .LastUpdatedAt got 1796817117.0879567.
5. $.PackageVersionHistoryList[0].CreatedAt: got 1796817116.5879567.
6. $.PackageVersionHistoryList[0] / [1] compare unequal solely on CreatedAt (1796817121.6273, 1796817116.5879567).
7. $.DomainPackageDetailsList[0].LastUpdated: got 1796817214.5816836.
8. $.DomainPackageDetails.LastUpdated: got 1796817031.5155194.
For contrast, the published catalog rows replayed in the same corpus carry millisecond granularity: CreatedAt 1745506273.179, LastUpdatedAt 1753272650.518.

## Steps to Reproduce
Call each operation and inspect the fractional part of every epoch-second timestamp in the response body; it must have at most three digits:
1. CreateApplication (application-tag-set-lifecycle#setup#1)
2. GetApplication (application-tag-set-lifecycle#task#2)
3. CreatePackage (es-package-version-history-lifecycle#task#4)
4. DescribePackages (es-package-version-history-lifecycle#task#5)
5. GetPackageVersionHistory (es-package-version-history-lifecycle#task#6)
6. GetPackageVersionHistory after UpdatePackage (es-package-version-history-lifecycle#task#9)
7. ListDomainsForPackage (opensearch-domain-dictionary-associations#task#11)
8. DissociatePackage (opensearch-peer-domains-connection-dry-run-and-package-listing#task#22)
