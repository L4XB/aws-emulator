Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact.copy-naming-an-absent-version-rejected-and-skips-its-present-sibling codeartifact.copy-package-versions-with-one-missing-version-copies-none-rejected codeartifact.copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite codeartifact.copy-of-a-version-held-only-upstream-rejected-and-its-local-sibling-skipped codeartifact.copy-of-a-version-deleted-from-the-source-rejected-as-not-found codeartifact.copy-onto-a-differing-destination-version-rejected-until-overwrite-is-allowed codeartifact.copy-of-a-disposed-version-onto-a-live-one-rejected-until-overwrite codeartifact.copy-package-versions-with-a-revision-the-source-does-not-hold-rejected codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision codeartifact.asset-read-pinned-to-a-superseded-revision-rejected codeartifact.pinned-asset-read-follows-status-changes-and-a-foreign-revision-is-rejected codeartifact.copy-lands-in-a-package-whose-origin-controls-block-publish-and-upstream codeartifact.eleventh-direct-upstream-rejected-while-ten-are-accepted codeartifact.publish-blocked-through-a-parent-group-rejected-until-that-parent-is-deleted codeartifact.repository-policy-put-replaces-a-deny-on-its-own-action codeartifact.unfinished-version-asset-name-republished-with-other-bytes-rejected
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact.copy-naming-an-absent-version-rejected-and-skips-its-present-sibling|run#19|AssertionError|assert mixed["successfulVersions"] == {}, (
Issue-Key: codeartifact.copy-package-versions-with-one-missing-version-copies-none-rejected|run#16|AssertionError|assert mixed["successfulVersions"] == {}, (
Issue-Key: codeartifact.copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite|run#17|AssertionError|assert blocked["successfulVersions"] == {}, (
Issue-Key: codeartifact.copy-of-a-version-held-only-upstream-rejected-and-its-local-sibling-skipped|run#22|AssertionError|assert failures == expected, (
Issue-Key: codeartifact.copy-of-a-version-deleted-from-the-source-rejected-as-not-found|run#28|AssertionError|assert attempt["failedVersions"] == want, (
Issue-Key: codeartifact.copy-onto-a-differing-destination-version-rejected-until-overwrite-is-allowed|run#20|AssertionError|assert refused["failedVersions"] == want, (
Issue-Key: codeartifact.copy-of-a-disposed-version-onto-a-live-one-rejected-until-overwrite|run#22|AssertionError|assert refused["failedVersions"] == {
Issue-Key: codeartifact.copy-package-versions-with-a-revision-the-source-does-not-hold-rejected|run#20|AssertionError|assert slots, f"the MISMATCHED_REVISION message was {failed['2.2.0']['errorMessage']!r}"
Issue-Key: codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision|run#16|AssertionError|assert both["failedVersions"] == {}, (
Issue-Key: codeartifact.asset-read-pinned-to-a-superseded-revision-rejected|run#22|AssertionError|assert stale == _not_latest(early, current), f"a read pinned to the earlier revision gave {stale!r}"
Issue-Key: codeartifact.pinned-asset-read-follows-status-changes-and-a-foreign-revision-is-rejected|run#15|AssertionError|assert refusal == _not_latest(foreign, mine), (
Issue-Key: codeartifact.copy-lands-in-a-package-whose-origin-controls-block-publish-and-upstream|run#26|AssertionError|assert copied["failedVersions"] == {}, (
Issue-Key: codeartifact.eleventh-direct-upstream-rejected-while-ten-are-accepted|run#18|AssertionError|assert refused == expected, f"updating to 11 upstreams gave {refused!r}, expected {expected!r}"
Issue-Key: codeartifact.publish-blocked-through-a-parent-group-rejected-until-that-parent-is-deleted|_refusal#27|AssertionError|raise AssertionError(f"the call was expected to be refused, but it returned {answer!r}")
Issue-Key: codeartifact|PutRepositoryPermissionsPolicy|AccessDeniedException
Issue-Key: codeartifact.unfinished-version-asset-name-republished-with-other-bytes-rejected|run#18|AssertionError|assert got == expected, f"republishing the name with other bytes gave {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# codeartifact: 9 net-new causes — CopyPackageVersions is not all-or-nothing and re-words every failedVersions message, package-group PUBLISH=BLOCK and pinned-revision/asset conflicts are mis-worded or unenforced, and a repository policy denies its own replacement

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyPackageVersions

## Description
Behavioral replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout (123/173 passed) leaves 16 codeartifact checks failing that no open issue owns by replay key. THIS ISSUE HAS 9 CAUSES; all nine must be closed before submitting.

Cause 1 of 9: CopyPackageVersions is not all-or-nothing — when one named version cannot be copied, the other named versions are still copied instead of being left uncopied and reported as SKIPPED.
AWS: Smithy CopyPackageVersions (POST /v1/package/versions/copy, success 200) returns successfulVersions (SuccessfulPackageVersionInfoMap) and failedVersions (PackageVersionErrorMap of PackageVersionError{errorCode, errorMessage}); PackageVersionErrorCode values are ALREADY_EXISTS, MISMATCHED_REVISION, MISMATCHED_STATUS, NOT_ALLOWED, NOT_FOUND, SKIPPED. The SKIPPED code exists precisely because the operation is atomic over the versions it was given: if any named version fails, NO version is copied, the failing version carries its own error code, and every other named version is reported with errorCode SKIPPED and the message 'Version <version> was skipped' (fixed text 'Version ' and ' was skipped'; the only variable part is the version string from the request). successfulVersions is then empty and the destination repository is unchanged.
Emulator: the sibling is copied and reported under successfulVersions while the failing version is reported under failedVersions, and no SKIPPED entry is ever produced. Observed: a copy naming an absent version still copied {'2.4.0': {'revision': ..., 'status': 'Published'}} and {'1.4.0': {...}}; a copy over a differing destination version still copied {'5.1.0': {...}} where AWS reports {'5.0.0': ALREADY_EXISTS, '5.1.0': SKIPPED} with nothing copied; a copy of a version held only upstream reported only {'4.2.0': NOT_FOUND} where AWS also reports {'4.0.0': ('SKIPPED', 'Version 4.0.0 was skipped')}.
Why: a client that batches a release promotion sees a partial copy it never asked for. It reads failedVersions, retries the whole batch, and the retry now fails ALREADY_EXISTS on the versions that leaked through; promotion pipelines that treat the call as transactional publish half a release and cannot roll back, and no client can distinguish 'not attempted' (SKIPPED) from 'attempted and failed'.
Fix: the CopyPackageVersions handler's batch evaluation — validate every named version first, and on any failure copy nothing and emit a SKIPPED PackageVersionError for each remaining named version.
Traces: codeartifact.copy-naming-an-absent-version-rejected-and-skips-its-present-sibling, codeartifact.copy-package-versions-with-one-missing-version-copies-none-rejected, codeartifact.copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite, codeartifact.copy-of-a-version-held-only-upstream-rejected-and-its-local-sibling-skipped.

Cause 2 of 9: every failedVersions errorMessage is emulator-authored prose instead of AWS's per-code sentence.
AWS: PackageVersionError.errorMessage accompanies each code with a fixed sentence whose only variable part is the version (and, for MISMATCHED_REVISION, the two revisions). Recorded behavior: NOT_FOUND -> 'Could not find version <version>'; ALREADY_EXISTS -> 'Version <version> already exists'; SKIPPED -> 'Version <version> was skipped'; MISMATCHED_REVISION -> 'current revision: <the version's actual revision>, expected revision: <the revision the request pinned>'. Fixed text is 'Could not find version ', ' already exists', ' was skipped', 'current revision: ' / ', expected revision: '; the version strings and revision tokens come from the request and the repository's state.
Emulator: NOT_FOUND -> "Package version not found in repo. repoId = '<uuid>', packageCoordinate = 'PackageVersionCoordinateEntity{name=..., type=GENERIC, namespace=..., version=..., displayName=.../.../...}'."; ALREADY_EXISTS -> 'Package version <package> <version> already exists in repository <repo>.'; MISMATCHED_REVISION -> 'Package version <package> <version> is at revision <actual>, not the specified revision <pinned>.'. The codes themselves are right; the sentences are not, and the NOT_FOUND one leaks an internal repoId and an internal entity class name.
Why: callers match on the message text (CodeArtifact's batch result carries no other per-version detail), and tooling that logs or surfaces it shows an internal Java entity dump rather than the version it asked about. Open issue 20261108T214908Z-codeartifact-batch-package-version-operations-report-a-failedversions.md describes the same family of defect but does not own these checks' replay keys, which this replay reported unowned.
Fix: the message construction in the CopyPackageVersions handler (shared with the other batch package-version writes) — build each errorMessage from the per-code template above and never from internal state identifiers.
Traces: codeartifact.copy-of-a-version-deleted-from-the-source-rejected-as-not-found, codeartifact.copy-onto-a-differing-destination-version-rejected-until-overwrite-is-allowed, codeartifact.copy-of-a-disposed-version-onto-a-live-one-rejected-until-overwrite, codeartifact.copy-package-versions-with-a-revision-the-source-does-not-hold-rejected, codeartifact.copy-of-a-version-held-only-upstream-rejected-and-its-local-sibling-skipped.

Cause 3 of 9: re-copying a version the destination already holds identically is refused ALREADY_EXISTS instead of succeeding as a no-op.
AWS: recorded behavior — when the destination already holds the named version at the SAME revision as the source (identical content), CopyPackageVersions without allowOverwrite succeeds: failedVersions is empty and successfulVersions reports that version at its unchanged revision with its status, so the call is idempotent. ALREADY_EXISTS is reserved for a destination version whose revision DIFFERS from the source's.
Emulator: the repeat copy is refused with failedVersions {'3.0.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Package version report-kit 3.0.0 already exists in repository <repo>.'}} — existence alone is treated as the conflict, without comparing revisions.
Why: promotion jobs are routinely re-run (retries, idempotent CI steps). Against AWS a re-run is a no-op success; here it fails, so pipelines that gate on failedVersions being empty break on every retry and operators are pushed to set allowOverwrite, which has genuinely destructive semantics.
Fix: the conflict evaluation in the CopyPackageVersions handler — compare the destination version's revision with the source's and treat an identical revision as success at the unchanged revision.
Traces: codeartifact.copy-package-versions-recopy-of-an-identical-version-keeps-its-revision.

Cause 4 of 9: GetPackageVersionAsset pinned to a revision that is not current is refused with an emulator-authored ConflictException message.
AWS: Smithy GetPackageVersionAsset (GET /v1/package/version/asset) binds packageVersionRevision to the 'revision' query member (length 1-50, pattern ^\S+$) and models ConflictException (409). Recorded behavior: a read pinned to any revision other than the version's current one is refused 409 ConflictException with the message "Requested versionRevision is not the latest versionRevision in package. versionRevision = '<the revision the request sent>', packageVersionRevision = '<the version's current revision>'." The fixed text is 'Requested versionRevision is not the latest versionRevision in package. versionRevision = ', ", packageVersionRevision = " and the trailing "'."; the two revision tokens are taken from the request and from state.
Emulator: 409 ConflictException with 'Package version <package> <version> is at revision <current>, not the requested revision <sent>.' — right code, wrong sentence, and it names the package/version rather than the two revisions in the modelled key=value form.
Why: the message is the only place the current revision is reported on this path, and clients parse the 'packageVersionRevision = ...' slot to re-pin and retry; against the emulator that parse fails and the retry loop never recovers.
Fix: the refusal construction in the GetPackageVersionAsset handler's revision check.
Traces: codeartifact.asset-read-pinned-to-a-superseded-revision-rejected, codeartifact.pinned-asset-read-follows-status-changes-and-a-foreign-revision-is-rejected.

Cause 5 of 9: a package whose origin configuration blocks PUBLISH and UPSTREAM also blocks CopyPackageVersions, which AWS allows.
AWS: recorded behavior — package origin controls restrict publishing into the package and ingesting it from upstream; a copy between two repositories in the domain is neither, so CopyPackageVersions into a package with restrictions PUBLISH=BLOCK / UPSTREAM=BLOCK succeeds and the copied version lands with failedVersions empty. NOT_ALLOWED is reserved for operations the origin controls actually cover.
Emulator: the copy is refused with failedVersions {'4.0.0': {'errorCode': 'NOT_ALLOWED', 'errorMessage': 'Copying into package locked-cli is blocked by its package origin configuration in repository <repo>.'}} — the origin check is applied to the copy path.
Why: locking a package against direct publishes and upstream ingestion is the documented way to make a repository promotion-only; on the emulator that same configuration makes promotion impossible, so the only supported path for getting a version into a locked package is refused.
Fix: the origin-control evaluation reached from the CopyPackageVersions handler — scope the PUBLISH/UPSTREAM restrictions to publish and upstream ingestion, not to copies.
Traces: codeartifact.copy-lands-in-a-package-whose-origin-controls-block-publish-and-upstream.

Cause 6 of 9: the direct-upstream quota refusal on UpdateRepository is worded by the emulator.
AWS: Smithy UpdateRepository (PUT /v1/repository) models ServiceQuotaExceededException (402) and takes upstreams (UpstreamRepositoryList). Recorded behavior: an update naming more than the ten permitted direct upstreams is refused ServiceQuotaExceededException with "Failed to create/update repository '<repository>' with a list of <n> upstreams. Cannot exceed limit of 10 direct upstreams per repository." — fixed text apart from the repository name and the count of upstreams sent.
Emulator: the right code with 'Cannot update repository <repository>: upstreams has 11 entries, more than the maximum of 10.' — a generic list-length sentence that does not name the quota as AWS words it.
Why: the message names the limit and the resource; operators and tooling key remediation on that wording, and a generic constraint sentence reads as request validation rather than a service quota that can be raised.
Fix: the quota refusal in the UpdateRepository handler's upstream validation (the same sentence must be used by CreateRepository).
Traces: codeartifact.eleventh-direct-upstream-rejected-while-ten-are-accepted.

Cause 7 of 9: a PUBLISH=BLOCK restriction inherited from a parent package group is not enforced on PublishPackageVersion.
AWS: Smithy PublishPackageVersion (POST /v1/package/version/publish) models ValidationException (400). Recorded behavior: when the package's associated package group has effectiveMode BLOCK for PUBLISH (here inherited from its parent group, mode INHERIT / inheritedFrom the parent pattern), the publish is refused 400 ValidationException with the fixed sentence 'The associated package-group is configured to block new versions from being published.' and nothing is stored — DescribePackageVersion afterwards answers ResourceNotFoundException. Once the blocking parent group is deleted and the child re-parents to '/*' with effectiveMode ALLOW, the identical publish succeeds.
Emulator: the publish returns HTTP 200 with status 'Published' and a full asset summary; the effective (inherited) PUBLISH restriction is never consulted. The group state itself is reported correctly (mode INHERIT, effectiveMode BLOCK, inheritedFrom the parent), so only the enforcement is missing.
Why: package groups are the control that keeps a namespace read-only; a client relying on them believes publishing is blocked while the emulator accepts and stores every version, which is a silent policy bypass rather than a visible error.
Fix: the origin-control/package-group check in the PublishPackageVersion handler — resolve the associated package group's effective PUBLISH mode (including inheritance) before accepting the asset.
Traces: codeartifact.publish-blocked-through-a-parent-group-rejected-until-that-parent-is-deleted.

Cause 8 of 9: PutRepositoryPermissionsPolicy is refused by the very repository policy it is replacing.
AWS: Smithy PutRepositoryPermissionsPolicy (PUT /v1/repository/permissions/policy) models AccessDeniedException (403). Recorded behavior: the stored repository policy is NOT evaluated against this call for the resource owner — a policy whose only statement denies codeartifact:PutRepositoryPermissionsPolicy (and codeartifact:GetPackageVersionAsset) to the account root is still replaceable: the put returns 200 with a NEW opaque revision, GetRepositoryPermissionsPolicy then holds only the replacement document, and the replacement lifts the deny (the asset read succeeds again). The deny does bind the data-plane call it names: the asset read under that policy is refused 403 AccessDeniedException 'User: <caller arn> is not authorized to perform: codeartifact:GetPackageVersionAsset on resource: <package arn> with an explicit deny in a resource-based policy'.
Emulator: the replacing put is refused 403 AccessDeniedException 'User: arn:aws:iam::<account>:user/emulator is not authorized to perform: codeartifact:PutRepositoryPermissionsPolicy on resource: <repository arn> with an explicit deny in a resource-based policy' — the stored policy is applied to the policy-write path itself.
Why: this is the lockout case. A policy that denies its own replacement can never be repaired through the API, so a repository is permanently bricked by one bad put; on AWS the owner can always replace the document.
Fix: the authorization step of the PutRepositoryPermissionsPolicy handler — exclude the resource policy being replaced from the evaluation of that call for the resource owner (DeleteRepositoryPermissionsPolicy has the same property).
Traces: codeartifact.repository-policy-put-replaces-a-deny-on-its-own-action.

Cause 9 of 9: republishing an existing asset name with different bytes is refused with an emulator-authored ConflictException message.
AWS: Smithy PublishPackageVersion models ConflictException (409). Recorded behavior: re-publishing an asset name that an unfinished generic version already holds, with different bytes, is refused 409 ConflictException with "Asset '<assetName>' already exists for generic package '<namespace>/<package>/<version>'" — fixed text "Asset '", "' already exists for generic package '" and the closing quote; the asset name and the namespace/package/version coordinate come from the request.
Emulator: 409 ConflictException with 'Asset <assetName> already exists in <package> version <version> with different content.' — unquoted asset name, no namespace-qualified coordinate, and an added 'with different content' clause.
Why: generic publishers retry uploads and branch on this exact sentence to decide whether to re-publish under a new asset name; a reworded message defeats that match and omits the coordinate that identifies which package version holds the conflicting asset.
Fix: the duplicate-asset refusal in the PublishPackageVersion handler.
Traces: codeartifact.unfinished-version-asset-name-republished-with-other-bytes-rejected.

## Evidence
Suite: simparity-behavioral-aws-v1, 123/173 passed (71.1%); codeartifact 111/137 (81%), 26 failed, of which 9 are already filed/owned and skipped. The 16 failures below are the ones clustered here.

Cause 1:
- copy-naming-an-absent-version-rejected-and-skips-its-present-sibling: AssertionError: a copy naming an absent version still copied {'2.4.0': {'revision': 'orrhKzJZOBKpxmu71i5fC0E8OIa+4fCH/wPP6Z/YhYc=', 'status': 'Published'}}
- copy-package-versions-with-one-missing-version-copies-none-rejected: AssertionError: a copy naming an absent version still copied {'1.4.0': {'revision': 'SwDmvpHiLjUjyIeo/H7U4xkZRmC3z9xbc0PH0PpXHx4=', 'status': 'Published'}}
- copy-package-versions-over-a-differing-destination-version-rejected-until-overwrite: AssertionError: a copy over differing content still copied {'5.1.0': {...}}; expected successfulVersions {} and failedVersions {'5.0.0': ALREADY_EXISTS 'Version 5.0.0 already exists', '5.1.0': SKIPPED 'Version 5.1.0 was skipped'}
- copy-of-a-version-held-only-upstream-rejected-and-its-local-sibling-skipped: got {'4.2.0': ('NOT_FOUND', ...)}, expected {'4.2.0': ('NOT_FOUND', 'Could not find version 4.2.0'), '4.0.0': ('SKIPPED', 'Version 4.0.0 was skipped')}
(the revisions and version numbers above are one run's values filling the template)

Cause 2:
- copy-of-a-version-deleted-from-the-source-rejected-as-not-found: failedVersions was {'0.9.0': {'errorCode': 'NOT_FOUND', 'errorMessage': "Package version not found in repo. repoId = '891e7be5-67f3-acf4-0625-9d67612036e5', packageCoordinate = 'PackageVersionCoordinateEntity{name=pkg-d188df4a4e67, type=GENERIC, namespace=handoff, version=0.9.0, displayName=handoff/pkg-d188df4a4e67/0.9.0}'."}}, expected {'0.9.0': {'errorCode': 'NOT_FOUND', 'errorMessage': 'Could not find version 0.9.0'}}
- copy-onto-a-differing-destination-version-rejected-until-overwrite-is-allowed: failedVersions was {'3.1.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Package version cpovw-pkg-0c6ba774c559 3.1.0 already exists in repository sim2real-cpovw-dst-2b9627553334.'}}, expected {'3.1.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Version 3.1.0 already exists'}}
- copy-of-a-disposed-version-onto-a-live-one-rejected-until-overwrite: failedVersions was {'3.0.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Package version old-agent 3.0.0 already exists in repository sim2real-disp-dst-24c9b2db791b.'}}, expected {'3.0.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Version 3.0.0 already exists'}}
- copy-package-versions-with-a-revision-the-source-does-not-hold-rejected: the MISMATCHED_REVISION message was 'Package version bootstrap-scripts 2.2.0 is at revision GLc4Sp/5e8WPZgNzygLcMZVW7kKyLC73nS3BeqVSQyo=, not the specified revision Qid/ymmDbGdEFt334YpEmyxYmF8ih0+3J+esM+tjwQ0=.'; expected the form 'current revision: <actual>, expected revision: <pinned>'

Cause 3:
- copy-package-versions-recopy-of-an-identical-version-keeps-its-revision: re-copying an identical version failed: {'3.0.0': {'errorCode': 'ALREADY_EXISTS', 'errorMessage': 'Package version report-kit 3.0.0 already exists in repository sim2real-into-ce3914fe20a4.'}}; expected failedVersions {} and the version reported at its unchanged source revision

Cause 4:
- asset-read-pinned-to-a-superseded-revision-rejected: got ('ConflictException', 'Package version pkg-b629cc11f45b 2.4.0 is at revision khf9fptMqMW0ukJgPPKdi5G8p6RSOjShy7t1FJSCAsk=, not the requested revision ekWYizVJX4iXR7Ohm7cIOxKLWPleEgQpWFpmXG8212U=.'); expected ('ConflictException', "Requested versionRevision is not the latest versionRevision in package. versionRevision = '<sent>', packageVersionRevision = '<current>'.")
- pinned-asset-read-follows-status-changes-and-a-foreign-revision-is-rejected: same divergence, observed in status Unlisted ('Package version blob-7a8e6daf5b53 3.1.0 is at revision 8zl6zGv+YQwInhtOCKzq5ov/+PCb3b1QdwryPDio36w=, not the requested revision R75CWFqMEXdakKxyK1a/qzoFuS6XOsL3yiBbuO0n+Uo=.')

Cause 5:
- copy-lands-in-a-package-whose-origin-controls-block-publish-and-upstream: the copy into the blocked package failed: {'4.0.0': {'errorCode': 'NOT_ALLOWED', 'errorMessage': 'Copying into package locked-cli is blocked by its package origin configuration in repository sim2real-gate-dst-089f2e109b74.'}}; expected the copy to succeed

Cause 6:
- eleventh-direct-upstream-rejected-while-ten-are-accepted: got ('ServiceQuotaExceededException', 'Cannot update repository sim2real-hub-a563141b2b17: upstreams has 11 entries, more than the maximum of 10.'), expected ('ServiceQuotaExceededException', "Failed to create/update repository 'sim2real-hub-a563141b2b17' with a list of 11 upstreams. Cannot exceed limit of 10 direct upstreams per repository.")

Cause 7:
- publish-blocked-through-a-parent-group-rejected-until-that-parent-is-deleted: the call was expected to be refused, but it returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'format': 'generic', 'namespace': 'ns91319b0fdbe8', 'package': 'release-notes', 'version': '1.0.0', 'status': 'Published', 'asset': {...}}; expected ('ValidationException', 'The associated package-group is configured to block new versions from being published.') and no stored version

Cause 8:
- repository-policy-put-replaces-a-deny-on-its-own-action: botocore.errorfactory.AccessDeniedException: An error occurred (AccessDeniedException) when calling the PutRepositoryPermissionsPolicy operation: User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: codeartifact:PutRepositoryPermissionsPolicy on resource: arn:aws:codeartifact:us-west-2:000000000000:repository/sim2real-rp-5109cb600deb/sim2real-rp-repo-dcca5e98d35c with an explicit deny in a resource-based policy; expected 200 with a new policy revision

Cause 9:
- unfinished-version-asset-name-republished-with-other-bytes-rejected: got ('ConflictException', 'Asset payload.bin already exists in bundle-07ceec0fc9b7 version 1.2.3 with different content.'), expected ('ConflictException', "Asset 'payload.bin' already exists for generic package 'sim2real/bundle-07ceec0fc9b7/1.2.3'")

All domain/repository/package names, revisions and ids above are per-run values; the requirements are the codes, statuses and the fixed text of each message.

## Steps to Reproduce
Boot the emulator from this checkout and replay the 16 checks listed in trace_ids. By hand with a codeartifact client pointed at the emulator (generic format throughout):

Cause 1: create domain D with repositories SRC and DST; publish versions 1.0.0 and 2.0.0 into SRC; publish 1.0.0 into DST with DIFFERENT bytes. copy_package_versions(domain=D, sourceRepository=SRC, destinationRepository=DST, format='generic', namespace=NS, package=P, versions=['1.0.0','2.0.0']) -> expect successfulVersions {} and failedVersions {'1.0.0': ALREADY_EXISTS 'Version 1.0.0 already exists', '2.0.0': SKIPPED 'Version 2.0.0 was skipped'}; observe 2.0.0 copied. Repeat with a version name that does not exist in SRC.

Cause 2: inspect the errorMessage of each failedVersions entry produced above and of a copy pinned with versionRevisions to a revision the source does not hold; compare with 'Could not find version <v>', 'Version <v> already exists', 'Version <v> was skipped', 'current revision: <actual>, expected revision: <pinned>'.

Cause 3: copy 3.0.0 from SRC to DST with allowOverwrite=True, then repeat the identical copy without allowOverwrite -> expect failedVersions {} and successfulVersions {'3.0.0': {'revision': <source revision>, 'status': 'Published'}}; observe ALREADY_EXISTS.

Cause 4: publish 2.4.0 with asset first.txt, note revision R1; publish another asset into the same version so the revision becomes R2; get_package_version_asset(..., packageVersion='2.4.0', asset='first.txt', packageVersionRevision=R1) -> expect 409 ConflictException "Requested versionRevision is not the latest versionRevision in package. versionRevision = 'R1', packageVersionRevision = 'R2'.".

Cause 5: in DST set the package's origin configuration restrictions to PUBLISH=BLOCK, UPSTREAM=BLOCK (put_package_origin_configuration), then copy a version into it from SRC -> expect it to land with failedVersions {}; observe NOT_ALLOWED.

Cause 6: update_repository(domain=D, repository=R, upstreams=[11 repositories]) -> expect ServiceQuotaExceededException "Failed to create/update repository '<R>' with a list of 11 upstreams. Cannot exceed limit of 10 direct upstreams per repository.".

Cause 7: create_package_group(domain=D, packageGroup='/generic/<ns>/*'), update_package_group_origin_configuration(restrictions={'PUBLISH':'BLOCK'}), create_package_group(domain=D, packageGroup='/generic/<ns>/<pkg>$'); wait until get_associated_package_group resolves the package to the child group and confirm its PUBLISH restriction reads mode INHERIT / effectiveMode BLOCK; publish_package_version into <ns>/<pkg> -> expect 400 ValidationException 'The associated package-group is configured to block new versions from being published.' and DescribePackageVersion ResourceNotFoundException; observe 200 Published. Delete the parent group, wait for the child to re-parent to '/*' with effectiveMode ALLOW, and the same publish must then succeed.

Cause 8: publish an asset into D/R; put_repository_permissions_policy with a document whose single statement Denies ['codeartifact:GetPackageVersionAsset','codeartifact:PutRepositoryPermissionsPolicy'] to arn:aws:iam::<account>:root; confirm the asset read is now refused AccessDeniedException; then put_repository_permissions_policy with an Allow document -> expect 200 with a new revision, the stored document replaced, and the asset read working again; observe AccessDeniedException on the second put.

Cause 9: publish_package_version(..., packageVersion='1.2.3', assetName='payload.bin', unfinished=True) then publish the SAME assetName with different bytes -> expect 409 ConflictException "Asset 'payload.bin' already exists for generic package '<ns>/<pkg>/1.2.3'".
