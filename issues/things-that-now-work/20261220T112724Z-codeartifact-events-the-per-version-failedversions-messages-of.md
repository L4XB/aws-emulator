Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__events.copy-naming-a-missing-source-version-rejected-and-emits-no-destination-event codeartifact__events.dispose-with-a-mismatched-expected-status-rejected-and-emits-no-event
Issue-Key: codeartifact__events.copy-naming-a-missing-source-version-rejected-and-emits-no-destination-event|run#31|AssertionError|assert refused["failedVersions"] == {
Issue-Key: codeartifact__events.dispose-with-a-mismatched-expected-status-rejected-and-emits-no-event|run#30|AssertionError|assert mixed["failedVersions"] == {
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: f0c6643bbec37ac1173782226668f77e636c20b0

# codeartifact__events: the per-version failedVersions messages of CopyPackageVersions and DisposePackageVersions are the emulator's own sentences, not AWS's (2 causes)

> _Note: this issue was identified against the code base at commit `f0c6643bbec37ac1173782226668f77e636c20b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyPackageVersions

## Description
Behavioral replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout leaves two codeartifact__events checks failing that no open issue owns by replay key. THIS ISSUE HAS 2 CAUSES; both must be closed before submitting. Both checks were previously covered by the now-fixed 20261216T202848Z-codeartifact-events-batch-package-version-writes-ignore-per.md: that fix landed (the batch is now all-or-nothing, successfulVersions is empty and the per-version preconditions are honoured, and no spurious event is emitted), and the calls still answer HTTP 200 — what remains is purely the per-version message text, which is a distinct defect and not a reopening of that issue.

Cause 1 of 2: CopyPackageVersions reports the NOT_FOUND and SKIPPED entries of failedVersions with emulator-authored prose, and the NOT_FOUND sentence leaks internal state identifiers.
AWS: Smithy CopyPackageVersions (POST /v1/package/versions/copy, success 200) returns failedVersions as a PackageVersionErrorMap of PackageVersionError{errorCode, errorMessage}; PackageVersionErrorCode is one of ALREADY_EXISTS, MISMATCHED_REVISION, MISMATCHED_STATUS, NOT_ALLOWED, NOT_FOUND, SKIPPED. The model does not constrain the message, so the message is recorded behavior only: NOT_FOUND -> 'Could not find version <version>' and SKIPPED -> 'Version <version> was skipped'; fixed text 'Could not find version ' and 'Version ' / ' was skipped', with the version string taken from the request's versions list and no internal identifier of any kind.
Emulator: NOT_FOUND -> "Package version not found in repo. repoId = '<uuid>', packageCoordinate = 'PackageVersionCoordinateEntity{name=<package>, type=GENERIC, namespace=<namespace>, version=<version>, displayName=<namespace>/<package>/<version>}'."; SKIPPED -> 'Package version <package> <version> was skipped because another package version in the same request could not be copied.'.
Why: a promotion pipeline that reads failedVersions to report which version blocked a release gets an internal repository UUID and a Java entity class dump instead of the version it named, and any client matching AWS's sentence never matches.
Fix: the errorMessage construction in the CopyPackageVersions handler's per-version failure path.
Traces: codeartifact__events.copy-naming-a-missing-source-version-rejected-and-emits-no-destination-event.

Cause 2 of 2: DisposePackageVersions reports the MISMATCHED_STATUS and SKIPPED entries of failedVersions with emulator-authored prose.
AWS: Smithy DisposePackageVersions (POST /v1/package/versions/dispose, success 200) returns the same PackageVersionErrorMap and takes expectedStatus (PackageVersionStatus). Recorded behavior only for the text: MISMATCHED_STATUS -> 'current status: <the version's actual status>, expected status: <the expectedStatus sent>' and SKIPPED -> 'version <version> is skipped'. Fixed text is 'current status: ' / ', expected status: ' and 'version ' / ' is skipped'; the status tokens come from state and the request and the version string from the request.
Emulator: MISMATCHED_STATUS -> 'Package version <package> <version> is Published, not the expected status Archived.' (it names the package and version and re-words the clause instead of reporting the two statuses in the modelled key=value form); SKIPPED -> 'Package version <package> <version> was skipped because another package version in the same request could not be disposed.'.
Why: this message is the only place the version's actual status is reported on the dispose path, and clients parse the 'current status: ...' slot to re-issue the dispose with the right expectedStatus; against the emulator that parse fails and the optimistic-lock retry loop never recovers.
Fix: the errorMessage construction in the DisposePackageVersions handler's expectedStatus check (the SKIPPED sentence is shared with the other batch package-version writes).
Traces: codeartifact__events.dispose-with-a-mismatched-expected-status-rejected-and-emits-no-event.

## Evidence
Suite: simparity-behavioral-aws-v1, 128/173 passed (74.0%); codeartifact__events 4/7 (57%), 3 failed, of which 1 is owned and skipped. The two failures below are clustered here. Package, version, repository and uuid values are one run's values filling the template; the requirement is the error code plus the fixed text of each message with the version and statuses from the request and state.

Cause 1 — codeartifact__events.copy-naming-a-missing-source-version-rejected-and-emits-no-destination-event: AssertionError: failedVersions were {'9.9.9': {'errorCode': 'NOT_FOUND', 'errorMessage': "Package version not found in repo. repoId = '0e2dd56f-25af-84be-e087-45741e799e86', packageCoordinate = 'PackageVersionCoordinateEntity{name=artifact, type=GENERIC, namespace=sim2real-promo, version=9.9.9, displayName=sim2real-promo/artifact/9.9.9}'."}, '3.1.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Package version artifact 3.1.0 was skipped because another package version in the same request could not be copied.'}}; expected {'3.1.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Version 3.1.0 was skipped'}, '9.9.9': {'errorCode': 'NOT_FOUND', 'errorMessage': 'Could not find version 9.9.9'}}. successfulVersions was already {} and no destination event was emitted, so only the text diverges.

Cause 2 — codeartifact__events.dispose-with-a-mismatched-expected-status-rejected-and-emits-no-event: AssertionError: failedVersions were {'3.9.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Package version tooling 3.9.0 was skipped because another package version in the same request could not be disposed.'}, '4.0.0': {'errorCode': 'MISMATCHED_STATUS', 'errorMessage': 'Package version tooling 4.0.0 is Published, not the expected status Archived.'}}; expected {'3.9.0': {'errorCode': 'SKIPPED', 'errorMessage': 'version 3.9.0 is skipped'}, '4.0.0': {'errorCode': 'MISMATCHED_STATUS', 'errorMessage': 'current status: Published, expected status: Archived'}}. The statuses were left untouched and no event was emitted, so only the text diverges.

## Steps to Reproduce
Boot the emulator from this checkout and replay the two checks in trace_ids. By hand with codeartifact, eventbridge and sqs clients pointed at the emulator (generic format throughout):

Cause 1: create_domain(domain=D) with repositories SRC and DST; publish_package_version(domain=D, repository=SRC, format='generic', namespace=NS, package=P, packageVersion='3.1.0', assetName='content.txt', assetContent=<bytes>, assetSHA256=<sha256>); copy_package_versions(domain=D, sourceRepository=SRC, destinationRepository=DST, format='generic', namespace=NS, package=P, versions=['3.1.0','9.9.9']) -> expect failedVersions {'9.9.9': {'errorCode':'NOT_FOUND','errorMessage':'Could not find version 9.9.9'}, '3.1.0': {'errorCode':'SKIPPED','errorMessage':'Version 3.1.0 was skipped'}}; observe the 'Package version not found in repo. repoId = ...' and '... was skipped because another package version in the same request could not be copied.' sentences.

Cause 2: in one repository publish '3.9.0' and '4.0.0', then update_package_versions_status(versions=['3.9.0'], targetStatus='Archived'); dispose_package_versions(domain=D, repository=R, format='generic', namespace=NS, package=P, versions=['3.9.0','4.0.0'], expectedStatus='Archived') -> expect failedVersions {'4.0.0': {'errorCode':'MISMATCHED_STATUS','errorMessage':'current status: Published, expected status: Archived'}, '3.9.0': {'errorCode':'SKIPPED','errorMessage':'version 3.9.0 is skipped'}}; observe 'Package version <package> 4.0.0 is Published, not the expected status Archived.' and '... was skipped because another package version in the same request could not be disposed.'.
