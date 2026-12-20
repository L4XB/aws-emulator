Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact.copy-naming-an-absent-version-rejected-and-skips-its-present-sibling codeartifact.copy-package-versions-with-one-missing-version-copies-none-rejected codeartifact.copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact.copy-naming-an-absent-version-rejected-and-skips-its-present-sibling|run#21|AssertionError|assert mixed["failedVersions"] == want, (
Issue-Key: codeartifact.copy-package-versions-with-one-missing-version-copies-none-rejected|run#17|AssertionError|assert mixed["failedVersions"] == {
Issue-Key: codeartifact.copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite|run#18|AssertionError|assert blocked["failedVersions"] == {
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: f0c6643bbec37ac1173782226668f77e636c20b0

# codeartifact: CopyPackageVersions failedVersions errorMessage is emulator-authored prose — NOT_FOUND leaks an internal repoId/entity dump, ALREADY_EXISTS and SKIPPED are re-worded

> _Note: this issue was identified against the code base at commit `f0c6643bbec37ac1173782226668f77e636c20b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyPackageVersions

## Description
Behavioral replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout leaves three codeartifact copy checks failing that no open issue owns by replay key. THIS ISSUE HAS 1 CAUSE; it must be closed before submitting. (Open issue 20261216T233841Z-codeartifact-9-net-new-causes-copypackageversions-is-not.md describes the same family of defect in its Cause 2, but it does not own these three checks' replay keys — this replay reported them unowned, because the batch is now correctly all-or-nothing and the assertion that fails has moved from successfulVersions to failedVersions.)

Cause 1 of 1: every PackageVersionError.errorMessage that CopyPackageVersions puts in failedVersions is the emulator's own sentence instead of AWS's per-code sentence, and the NOT_FOUND one additionally leaks internal state identifiers.
AWS: Smithy CopyPackageVersions (POST /v1/package/versions/copy, success 200) returns failedVersions as a PackageVersionErrorMap of PackageVersionError{errorCode, errorMessage}; PackageVersionErrorCode values are ALREADY_EXISTS, MISMATCHED_REVISION, MISMATCHED_STATUS, NOT_ALLOWED, NOT_FOUND, SKIPPED (the model constrains the code but says nothing about the message, so the message is recorded behavior only). Recorded behavior: NOT_FOUND -> 'Could not find version <version>'; ALREADY_EXISTS -> 'Version <version> already exists'; SKIPPED -> 'Version <version> was skipped'. The fixed text is 'Could not find version ', ' already exists' and ' was skipped'; the only variable part is the version string taken from the request's versions list. No internal identifier (repository id, entity class name, coordinate dump) appears in any of them.
Emulator: the codes are right, the sentences are not. NOT_FOUND -> "Package version not found in repo. repoId = '<uuid>', packageCoordinate = 'PackageVersionCoordinateEntity{name=<package>, type=GENERIC, namespace=<namespace>, version=<version>, displayName=<namespace>/<package>/<version>}'." — an internal repository UUID and a Java entity dump. ALREADY_EXISTS -> 'Package version <package> <version> already exists in repository <repository>.'. SKIPPED -> 'Package version <package> <version> was skipped because another package version in the same request could not be copied.'.
Why: failedVersions carries no per-version detail other than the code and this message, so clients that surface or match the reason get text AWS never sends — a log line or UI that is supposed to name the version it could not copy instead shows an internal repoId and an internal entity class name, and any client keyed on AWS's wording never matches.
Fix: the errorMessage construction in the CopyPackageVersions handler (shared with the other batch package-version writes) — build each message from the per-code template above and never from internal state identifiers.
Traces: codeartifact.copy-naming-an-absent-version-rejected-and-skips-its-present-sibling, codeartifact.copy-package-versions-with-one-missing-version-copies-none-rejected, codeartifact.copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite.

## Evidence
Suite: simparity-behavioral-aws-v1, 128/173 passed (74.0%); codeartifact 113/137 (82%), 24 failed, of which 21 are owned/already filed and skipped. The three failures below are clustered here. All domain, repository, package, version, revision and uuid values are one run's values filling the template; the requirement is the error code plus the fixed text of each message with the version from the request.

- codeartifact.copy-naming-an-absent-version-rejected-and-skips-its-present-sibling: AssertionError: failedVersions was {'2.5.0': {'errorCode': 'NOT_FOUND', 'errorMessage': "Package version not found in repo. repoId = '47445bdb-a8c0-f013-9c54-08619da1b69b', packageCoordinate = 'PackageVersionCoordinateEntity{name=cpabs-pkg-fbb8e7209eb1, type=GENERIC, namespace=promotion, version=2.5.0, displayName=promotion/cpabs-pkg-fbb8e7209eb1/2.5.0}'."}, '2.4.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Package version cpabs-pkg-fbb8e7209eb1 2.4.0 was skipped because another package version in the same request could not be copied.'}}, expected {'2.4.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Version 2.4.0 was skipped'}, '2.5.0': {'errorCode': 'NOT_FOUND', 'errorMessage': 'Could not find version 2.5.0'}}

- codeartifact.copy-package-versions-with-one-missing-version-copies-none-rejected: AssertionError: failedVersions was {'8.8.8': {'errorCode': 'NOT_FOUND', 'errorMessage': "Package version not found in repo. repoId = '4b908d37-d899-4fce-561c-93f301b77297', packageCoordinate = 'PackageVersionCoordinateEntity{name=widget-bundle, type=GENERIC, namespace=promo, version=8.8.8, displayName=promo/widget-bundle/8.8.8}'."}, '1.4.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Package version widget-bundle 1.4.0 was skipped because another package version in the same request could not be copied.'}}; expected {'1.4.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Version 1.4.0 was skipped'}, '8.8.8': {'errorCode': 'NOT_FOUND', 'errorMessage': 'Could not find version 8.8.8'}}

- codeartifact.copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite: AssertionError: failedVersions was {'5.0.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Package version lint-rules 5.0.0 already exists in repository sim2real-release-8b4f843029d6.'}, '5.1.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Package version lint-rules 5.1.0 was skipped because another package version in the same request could not be copied.'}}; expected {'5.0.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Version 5.0.0 already exists'}, '5.1.0': {'errorCode': 'SKIPPED', 'errorMessage': 'Version 5.1.0 was skipped'}}

In all three the successfulVersions/failedVersions split and the error CODES are already correct; only the message text diverges.

## Steps to Reproduce
Boot the emulator from this checkout and replay the three checks in trace_ids. By hand with a codeartifact client pointed at the emulator (generic format throughout):

1. create_domain(domain=D); create_repository for SRC and DST in D.
2. publish_package_version(domain=D, repository=SRC, format='generic', namespace=NS, package=P, packageVersion='1.4.0', assetName='bundle.txt', assetContent=<bytes>, assetSHA256=<sha256>).
3. copy_package_versions(domain=D, sourceRepository=SRC, destinationRepository=DST, format='generic', namespace=NS, package=P, versions=['1.4.0','8.8.8']) -> expect successfulVersions {} and failedVersions {'8.8.8': {'errorCode':'NOT_FOUND','errorMessage':'Could not find version 8.8.8'}, '1.4.0': {'errorCode':'SKIPPED','errorMessage':'Version 1.4.0 was skipped'}}; observe the emulator's 'Package version not found in repo. repoId = ...' / '... was skipped because another package version in the same request could not be copied.' sentences.
4. For ALREADY_EXISTS: publish '5.0.0' and '5.1.0' into SRC and publish '5.0.0' into DST with DIFFERENT bytes, then copy versions=['5.0.0','5.1.0'] without allowOverwrite -> expect failedVersions {'5.0.0': ALREADY_EXISTS 'Version 5.0.0 already exists', '5.1.0': SKIPPED 'Version 5.1.0 was skipped'}; observe 'Package version <package> <version> already exists in repository <repo>.'.
