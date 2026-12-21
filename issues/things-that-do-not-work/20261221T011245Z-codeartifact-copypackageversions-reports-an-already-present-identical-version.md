Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision|run#17|AssertionError|assert both["successfulVersions"] == {
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: e3b9b254ef613686d82454b4adaba7ea4546cf09

# codeartifact: CopyPackageVersions reports an already-present identical version in successfulVersions instead of skipping it

> _Note: this issue was identified against the code base at commit `e3b9b254ef613686d82454b4adaba7ea4546cf09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyPackageVersions

## Description
One net-new root cause.

Cause 1 of 1: CopyPackageVersions does not recognise that the destination repository already holds a requested version at the same revision, so it re-reports that version as freshly copied. Failing check id: codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision.

AWS: Smithy (codeartifact CopyPackageVersions, POST /v1/package/versions/copy, output CopyPackageVersionsResult{successfulVersions: SuccessfulPackageVersionInfoMap, failedVersions: PackageVersionErrorMap}) documents allowOverwrite as: "Set to true to overwrite a package version that already exists in the destination repository. If set to false and the package version already exists in the destination repository, the package version is returned in the failedVersions field of the response with an ALREADY_EXISTS error code." The model says nothing further about a version that already exists and is byte-identical, so for that case this is recorded behavior only: when a requested version is already present in the destination at the SAME revision as the source, AWS performs no copy for it and the version appears in NEITHER map — it is absent from successfulVersions and absent from failedVersions (so it is not an ALREADY_EXISTS failure either). A request naming only such a version is the exception: with nothing new to copy, the recording shows the version reported in successfulVersions at its existing, unchanged revision with status "Published". Either way the destination keeps exactly one copy of each version, at the source's revision, serving the source's bytes.

Emulator: a mixed request naming one already-present identical version and one new version returns BOTH in successfulVersions. In the replay, after 3.0.0 had already been copied, CopyPackageVersions(versions=["3.0.0","3.1.0"]) answered successfulVersions = {'3.1.0': {'revision': <rev>, 'status': 'Published'}, '3.0.0': {'revision': <rev>, 'status': 'Published'}} (the revision strings and version numbers here are this run's values, not part of the requirement) where AWS returns only the new version's entry. failedVersions was correctly empty, and the status 200 and envelope are otherwise right, so the divergence is purely which versions the successfulVersions map is keyed by.

Why: successfulVersions is how a client learns which versions this call actually moved. Publishing/promotion tooling that diffs source against destination by copying a whole version list and acting on successfulVersions (emitting notifications, bumping counters, triggering downstream builds, writing an audit record of "newly promoted" versions) re-announces every version the destination already held on every run, turning an idempotent re-copy into repeated work and duplicate events. It also hides the real signal: a client cannot distinguish "this copy was a no-op" from "this version was newly copied".

Fix: the CopyPackageVersions handler's per-version copy loop in the codeartifact crate — before recording a version as successful, compare the destination's existing version revision with the source's; when they match, perform no copy and omit the version from successfulVersions (and do not add it to failedVersions), except when the request resolves to no newly copied version at all, where the already-present version is reported at its unchanged revision. State and serializer are unaffected.

Note: this is NOT covered by the open issues 20261220T112724Z-codeartifact-copypackageversions-failedversions-errormessage-is-emulator-authored-prose.md (failedVersions errorMessage wording) or 20261218T232223Z-codeartifact-copypackageversions-and-three-package-version-list-reads.md (ValidationException length/pattern clause order); both concern refusal text, while this one concerns which versions the success map contains.

Traces: codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision.

## Evidence
Check: codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision (verdict: mismatch)

Sequence: create domain + two repositories (src, dst); PublishPackageVersion of generic/ledger/report-kit versions 3.0.0 and 3.1.0 into src (distinct revisions); CopyPackageVersions(versions=["3.0.0"]) src -> dst succeeds and returns 3.0.0 at the source revision (this first copy matched AWS); then CopyPackageVersions(versions=["3.0.0","3.1.0"]).

Expected (AWS): successfulVersions == {"3.1.0": {"revision": <source revision of 3.1.0>, "status": "Published"}}, failedVersions == {} — the already-present identical 3.0.0 is left out of both maps.

Actual (emulator): failedVersions == {} (correct), but
successfulVersions == {'3.1.0': {'revision': 'f7hD8/xMFttgOfCvWGF+drLCk8fBoeRBcDhHR5cah4w=', 'status': 'Published'}, '3.0.0': {'revision': 'l/pjcgEio+NcfWevZpQINvbxcA7WShVoItLWemwIWR0=', 'status': 'Published'}}

Assertion raised: "successfulVersions was {...}; expected only the new 3.1.0, with the already-present identical 3.0.0 left out" (check file line 110). The revision strings above are this run's generated values; the requirement is that the already-present version key is absent, not any particular revision string.

## Steps to Reproduce
1. ca.create_domain(domain=D); ca.create_repository(domain=D, repository=SRC); ca.create_repository(domain=D, repository=DST)
2. For version in ("3.0.0", "3.1.0"): ca.publish_package_version(domain=D, repository=SRC, format="generic", namespace="ledger", package="report-kit", packageVersion=version, assetName="kit.tar", assetContent=<bytes unique per version>, assetSHA256=<sha256 of those bytes>) and keep the returned versionRevision.
3. ca.copy_package_versions(domain=D, sourceRepository=SRC, destinationRepository=DST, format="generic", namespace="ledger", package="report-kit", versions=["3.0.0"]) -> successfulVersions has 3.0.0 at its source revision.
4. ca.copy_package_versions(..., versions=["3.0.0", "3.1.0"]) -> OBSERVE successfulVersions contains both 3.0.0 and 3.1.0; AWS returns only 3.1.0 (failedVersions empty in both).
5. ca.copy_package_versions(..., versions=["3.0.0"]) alone -> should report 3.0.0 at its unchanged source revision, and the destination should still hold exactly one 3.0.0 with one asset "kit.tar" at the source bytes.
