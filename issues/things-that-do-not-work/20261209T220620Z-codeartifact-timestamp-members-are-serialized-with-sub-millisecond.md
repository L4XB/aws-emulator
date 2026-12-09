Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-package-group-created-time-epoch-ms
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-package-group-created-time-epoch-ms codeartifact-package-group-origin-configuration-not-found codeartifact-allowed-repositories-for-absent-group codeartifact-associated-package-group-name-bound-and-absent-domain codeartifact-sub-package-group-listing-validation codeartifact-repository-created-time-epoch-ms
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|CreatePackageGroup|2xx->2xx|$.packageGroup.createdTime
Issue-Key: codeartifact|DescribePackageGroup|2xx->2xx|$.packageGroup.createdTime
Issue-Key: codeartifact|ListPackageGroups|2xx->2xx|$.packageGroups[*].createdTime
Issue-Key: codeartifact|DeletePackageGroup|2xx->2xx|$.packageGroup.createdTime
Issue-Key: codeartifact|UpdatePackageGroupOriginConfiguration|2xx->2xx|$.packageGroup.createdTime
Issue-Key: codeartifact|GetAssociatedPackageGroup|2xx->2xx|$.packageGroup.createdTime
Issue-Key: codeartifact|ListSubPackageGroups|2xx->2xx|$.packageGroups[*].createdTime
Issue-Key: codeartifact|CreateRepository|2xx->2xx|$.repository.createdTime
Issue-Key: codeartifact|DescribeRepository|2xx->2xx|$.repository.createdTime
Issue-Key: codeartifact|DeleteRepository|2xx->2xx|$.repository.createdTime
Issue-Commit: c77974b65db1f43df6da3b09963fe0a64796a729

# CodeArtifact Timestamp members are serialized with sub-millisecond precision

> _Note: this issue was identified against the code base at commit `c77974b65db1f43df6da3b09963fe0a64796a729`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePackageGroup

## Description
Every CodeArtifact response member of Smithy type `Timestamp` is emitted by the emulator as an epoch-seconds JSON number carrying the full precision of the host clock (seven fractional digits, i.e. microseconds). AWS CodeArtifact (restJson1, default epoch-seconds timestamp format) emits epoch seconds with at most MILLISECOND precision, i.e. at most three fractional digits -- the corpus shows this directly in a non-asserted timestamp value recorded from AWS, `publishedTime: 1796318537.046`. The corpus therefore asserts the SHAPE of these timestamps (`<shaped-not-asserted>`) and the emulator's value fails that shape in every operation that returns a PackageGroupDescription, PackageGroupSummary or RepositoryDescription. This is ONE serializer defect with 10 observed causes; the fractional-digit budget is the requirement, never the absolute instant, which differs per run.

Shared statement for all 10 causes:
  AWS: Smithy: PackageGroupDescription.createdTime -> Timestamp (type timestamp); RepositoryDescription.createdTime -> Timestamp; service protocol restJson1, so timestamps are epoch-seconds JSON numbers. Recorded behavior: AWS emits at most 3 fractional digits (millisecond precision), e.g. 1796318537.046.
  Emulator: emits the raw host clock as epoch seconds with 7 fractional digits, e.g. 1796853727.6335256 / 1796853717.4135416 / 1796853722.7815254 / 1796853718.2723763 / 1796853747.5239108.
  Why: a client that round-trips the value through a millisecond-resolution timestamp type (the AWS SDKs' Instant/Date mapping, and any consumer comparing a stored createdTime for equality) sees a value AWS can never produce, and a shape/precision assertion on createdTime fails against the emulator while passing against AWS.
  Fix: the shared response-timestamp serializer for the codeartifact service (truncate/round every `Timestamp` member to millisecond precision before serializing), not in the individual handlers.

Cause 1 of 10: CreatePackageGroup -- $.packageGroup.createdTime. Fixture codeartifact-package-group-created-time-epoch-ms, step task#2.
Cause 2 of 10: DescribePackageGroup -- $.packageGroup.createdTime. Fixture codeartifact-package-group-created-time-epoch-ms, step task#3 (cluster also covers codeartifact-package-group-origin-configuration-not-found#task#5).
Cause 3 of 10: ListPackageGroups -- $.packageGroups[0].createdTime. Fixture codeartifact-package-group-created-time-epoch-ms, step task#4.
Cause 4 of 10: DeletePackageGroup -- $.packageGroup.createdTime. Fixture codeartifact-package-group-created-time-epoch-ms, step task#5.
Cause 5 of 10: UpdatePackageGroupOriginConfiguration -- $.packageGroup.createdTime. Fixture codeartifact-allowed-repositories-for-absent-group, step task#4 (cluster also covers codeartifact-package-group-origin-configuration-not-found#task#4).
Cause 6 of 10: GetAssociatedPackageGroup -- $.packageGroup.createdTime. Fixture codeartifact-associated-package-group-name-bound-and-absent-domain, step task#2.
Cause 7 of 10: ListSubPackageGroups -- $.packageGroups[0].createdTime. Fixture codeartifact-sub-package-group-listing-validation, step task#4.
Cause 8 of 10: CreateRepository -- $.repository.createdTime. Fixture codeartifact-repository-created-time-epoch-ms, step task#2.
Cause 9 of 10: DescribeRepository -- $.repository.createdTime. Fixture codeartifact-repository-created-time-epoch-ms, step task#3.
Cause 10 of 10: DeleteRepository -- $.repository.createdTime. Fixture codeartifact-repository-created-time-epoch-ms, step task#5.

No open issue covers this: the open codeartifact issues concern external-connection ingestion, PublishPackageVersion digest handling, GetRepositoryEndpoint URL shape, failedVersions errorMessage and AssociateExternalConnection 404 text.

## Evidence
Replay of trace set simparity-wire-aws-v1, 10 mismatch clusters, all status 200 -> 200 with only the timestamp member diverging:
- codeartifact-package-group-created-time-epoch-ms#task#2 CreatePackageGroup: $.packageGroup.createdTime expected '<shaped-not-asserted>' (ms-precision epoch seconds), got 1796853727.6335256
- codeartifact-package-group-created-time-epoch-ms#task#3 DescribePackageGroup: got 1796853727.6335256
- codeartifact-package-group-created-time-epoch-ms#task#4 ListPackageGroups: $.packageGroups[0].createdTime got 1796853727.6335256
- codeartifact-package-group-created-time-epoch-ms#task#5 DeletePackageGroup: got 1796853727.6335256
- codeartifact-allowed-repositories-for-absent-group#task#4 UpdatePackageGroupOriginConfiguration: got 1796853722.7815254
- codeartifact-associated-package-group-name-bound-and-absent-domain#task#2 GetAssociatedPackageGroup: got 1796853718.2723763
- codeartifact-sub-package-group-listing-validation#task#4 ListSubPackageGroups: got 1796853747.5239108
- codeartifact-repository-created-time-epoch-ms#task#2 CreateRepository: $.repository.createdTime got 1796853717.4135416
- codeartifact-repository-created-time-epoch-ms#task#3 DescribeRepository: got 1796853717.4135416
- codeartifact-repository-created-time-epoch-ms#task#5 DeleteRepository: got 1796853717.4135416
AWS reference precision from the same corpus (a recorded, non-asserted AWS timestamp): publishedTime 1796318537.046 -- exactly 3 fractional digits.
Expected: epoch-seconds number with at most 3 fractional digits. Actual: 7 fractional digits.

## Steps to Reproduce
1. Replay fixture codeartifact-package-group-created-time-epoch-ms against the emulator and inspect step task#2 (CreatePackageGroup) response body: $.packageGroup.createdTime has 7 fractional digits.
2. Same fixture steps task#3/task#4/task#5 (DescribePackageGroup / ListPackageGroups / DeletePackageGroup) show the same value shape.
3. Replay codeartifact-repository-created-time-epoch-ms steps task#2/task#3/task#5 for $.repository.createdTime.
4. Replay codeartifact-allowed-repositories-for-absent-group#task#4, codeartifact-associated-package-group-name-bound-and-absent-domain#task#2 and codeartifact-sub-package-group-listing-validation#task#4 for the remaining three operations.
5. Compare against the ms-precision epoch-seconds form AWS records.
