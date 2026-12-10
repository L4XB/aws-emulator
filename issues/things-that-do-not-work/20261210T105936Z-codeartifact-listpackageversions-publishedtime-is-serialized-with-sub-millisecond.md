Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-copy-package-versions-version-selector-validation
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-copy-package-versions-version-selector-validation
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|ListPackageVersions|2xx->2xx|$.versions[*].publishedTime
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 00f5430af5b9bee0cde3828dc250b2b408a4c9f3

# CodeArtifact ListPackageVersions publishedTime is serialized with sub-millisecond precision

> _Note: this issue was identified against the code base at commit `00f5430af5b9bee0cde3828dc250b2b408a4c9f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPackageVersions

## Description
ONE cause.

Cause 1 of 1: ListPackageVersions -- $.versions[0].publishedTime is emitted as an epoch-seconds JSON number carrying the full precision of the host clock (seven fractional digits, i.e. microseconds). Fixture codeartifact-copy-package-versions-version-selector-validation, step task#9.

AWS: Smithy (services/service-com-amazonaws-codeartifact-codeartifactcontrolplaneservice): ListPackageVersions -> ListPackageVersionsResult.versions -> PackageVersionSummaryList of PackageVersionSummary; the service protocol is restJson1 with the default (epoch-seconds) timestamp format, so a Timestamp member is serialized as a JSON number of epoch seconds. The on-disk model's PackageVersionSummary declares version/revision/status/origin and no publishedTime member, so for that member this is 'recorded behavior only': the recording shows AWS returning versions[].publishedTime as an epoch-seconds number with at most MILLISECOND precision -- exactly three fractional digits, 1796318537.046. The fractional-digit budget (at most 3 digits) is the requirement; the absolute instant in the recording is a per-run clock value from when the version was published during recording and is NOT a requirement.

Emulator: returns status 200 with the member present but valued from the raw host clock, e.g. 1796900252.4733708 -- seven fractional digits (microsecond precision), a value AWS can never emit.

Why: a client that round-trips the value through a millisecond-resolution timestamp type (the AWS SDKs' Instant/Date mapping for an epoch-seconds restJson1 timestamp) or that compares a stored publishedTime for equality against a value it previously read sees a precision AWS never produces, so a shape/precision assertion on publishedTime passes against AWS and fails against the emulator.

Fix: the shared response-timestamp serialization for the codeartifact service -- round/truncate every Timestamp-typed response member to millisecond precision before serializing -- rather than patching the ListPackageVersions handler alone. If the member is kept on PackageVersionSummary to match the recording, it must be emitted through that same serializer.

Related but NOT covering: open issue 20261209T220620Z-codeartifact-timestamp-members-are-serialized-with-sub-millisecond.md reports the same serializer fault for createdTime on PackageGroupDescription / PackageGroupSummary / RepositoryDescription. Its replay keys enumerate only those ten createdTime clusters (CreatePackageGroup, DescribePackageGroup, ListPackageGroups, DeletePackageGroup, UpdatePackageGroupOriginConfiguration, GetAssociatedPackageGroup, ListSubPackageGroups, CreateRepository, DescribeRepository, DeleteRepository) and do not include ListPackageVersions or $.versions[*].publishedTime; the replay reports this cluster as unowned, so fixing that issue's keys alone leaves this member unexercised.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 479 steps, 49 mismatched), cluster service=codeartifact|ListPackageVersions|status=200->200|keys=$.versions[0].publishedTime:
- codeartifact-copy-package-versions-version-selector-validation#task#9 ListPackageVersions: status expected 200, got 200; $.versions[0].publishedTime value_mismatch -- expected 1796318537.046, got 1796900252.4733708.

Expected: an epoch-seconds JSON number with at most 3 fractional digits (the recorded AWS form, 1796318537.046 -- 3 digits). Actual: an epoch-seconds JSON number with 7 fractional digits (1796900252.4733708). The diverging property is the fractional-digit count only; the absolute instant differs per run and is not asserted as a requirement here.

## Steps to Reproduce
1. Replay fixture codeartifact-copy-package-versions-version-selector-validation against the emulator (it creates a domain/repository, publishes a generic package version, exercises the CopyPackageVersions version selectors).
2. Inspect step task#9 (ListPackageVersions) response body: $.versions[0].publishedTime is an epoch-seconds number with 7 fractional digits, e.g. 1796900252.4733708.
3. Compare with the recorded AWS response for the same step, whose publishedTime has exactly 3 fractional digits (1796318537.046).
4. Count the fractional digits rather than comparing the instants: any value with more than 3 fractional digits is the divergence.
