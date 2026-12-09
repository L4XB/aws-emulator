Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-get-package-version-readme-request-validation
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-get-package-version-readme-request-validation codeartifact-list-package-version-assets-request-validation codeartifact-sub-package-group-listing-validation codeartifact-copy-package-versions-version-selector-validation codeartifact-list-package-version-dependencies-absent-coordinates codeartifact-list-package-version-dependencies-version-length-bound
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|GetPackageVersionReadme|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: codeartifact|GetPackageVersionReadme|4xx->4xx|status
Issue-Key: codeartifact|ListPackageVersionAssets|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersionAssets|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: codeartifact|ListPackageVersionAssets|4xx->4xx|status
Issue-Key: codeartifact|ListSubPackageGroups|4xx->4xx|$.message
Issue-Key: codeartifact|ListSubPackageGroups|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: codeartifact|ListSubPackageGroups|4xx->4xx|status
Issue-Key: codeartifact|CopyPackageVersions|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersionDependencies|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersionDependencies|4xx->4xx|$.resourceId
Issue-Key: codeartifact|ListPackageVersionDependencies|4xx->4xx|$.resourceType
Issue-Related: 20261209T220620Z-codeartifact-validationexception-messages-diverge-from-aws-wording.md
Issue-Commit: c77974b65db1f43df6da3b09963fe0a64796a729

# CodeArtifact request validation is skipped or mis-scoped so lookups answer instead

> _Note: this issue was identified against the code base at commit `c77974b65db1f43df6da3b09963fe0a64796a729`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionReadme

## Description
CodeArtifact rejects several request-shape problems with 400 ValidationException BEFORE it looks anything up in the domain. The emulator omits those semantic validations, so the request falls through to a state lookup and the client gets a 404 ResourceNotFoundException (or, in one case, a 400 whose message is the emulator's own prose). A related defect in the same error-construction path: when the lookup legitimately fails, the emulator fills ResourceNotFoundException with internal identifiers instead of AWS's fields.

Cause 1 of 5 -- GetPackageVersionReadme: missing 'namespace is required for generic' validation:
  AWS: for format 'generic' the namespace parameter is mandatory and its absence is a request-validation failure, answered 400 ValidationException with message "'namespace' is required when 'format' is 'generic'." (fixed text; 'namespace', 'format' and 'generic' are the member names and the requested format value). Smithy: GetPackageVersionReadme.namespace -> PackageNamespace, optional in the shape (@length 1..255, @pattern ^[^#/\s]+$), format -> PackageFormat required; the generic-format requirement is recorded behavior only, and the status/code come from the recorded response.
  Emulator: skips the check, looks the package up without a namespace and answers 404 with x-amzn-errortype ResourceNotFoundException and message "The generic package 'widget' does not exist in repository '<repo>'."
  Why: a client that omits namespace is told the package is absent rather than that its request is malformed; retry/branching logic keyed on 400 ValidationException vs 404 ResourceNotFoundException takes the wrong branch, and a caller may create the package it already has.
  Fix: the operation's input validation, ahead of the state lookup in the GetPackageVersionReadme handler.
  Traces: codeartifact-get-package-version-readme-request-validation#task#5.

Cause 2 of 5 -- ListPackageVersionAssets: same missing validation:
  AWS: 400 ValidationException, message "'namespace' is required when 'format' is 'generic'." (Smithy: ListPackageVersionAssets.namespace optional in the shape, format required; generic requirement is recorded behavior only.)
  Emulator: 404 ResourceNotFoundException, "The generic package 'widget' does not exist in repository '<repo>'."
  Why / Fix: as cause 1, in the ListPackageVersionAssets handler's input validation.
  Traces: codeartifact-list-package-version-assets-request-validation#task#5.

Cause 3 of 5 -- ListSubPackageGroups: package-group pattern terminator not validated:
  AWS: a packageGroup pattern must end in one of the match characters * ~ $, and a pattern ending otherwise is a request-validation failure: 400 ValidationException, message "1 validation error detected: Value '<pattern>' at 'packageGroup' failed to satisfy constraint: Pattern cannot end with '<last character>'. Pattern must end with one of the following match characters: *~$" -- fixed text apart from the submitted pattern and its final character. Smithy: ListSubPackageGroups.packageGroup -> PackageGroupPattern @length 2..520, @pattern ^[^\p{C}\p{IsWhitespace}]+$ (the terminator rule is recorded behavior only, not in the model).
  Emulator: accepts the pattern, fails the package-group lookup and answers 404 with x-amzn-errortype ResourceNotFoundException and message "Package Group not found not found. Package Group '<pattern>' in domain <domain> owned by account <account> does not exist" (which also doubles the words "not found").
  Why: a caller that builds a group pattern programmatically is told the group is missing instead of that the pattern is invalid, so it retries or creates a group under a pattern AWS would never accept.
  Fix: the ListSubPackageGroups handler's packageGroup validation (shared pattern-terminator check), ahead of the lookup.
  Traces: codeartifact-sub-package-group-listing-validation#task#7.

Cause 4 of 5 -- CopyPackageVersions: version-selector message is the emulator's own prose:
  AWS: when neither `versions` nor `versionRevisions` is supplied, 400 ValidationException with message "1 validation error detected: Must provide either version list or version revision map." (entirely fixed text). Smithy: CopyPackageVersions.versions -> PackageVersionList (@length 0..100) and versionRevisions -> PackageVersionRevisionMap, both optional in the model; error ValidationException (httpError 400). The requirement that exactly one be present is recorded behavior.
  Emulator: right status and error type, but message "either versions or versionRevisions must be specified to name the package versions to copy." -- different wording and missing the "1 validation error detected: " prefix AWS puts on this class of error.
  Why: the message text of an error is part of the contract; a client asserting on or surfacing AWS's wording shows text AWS never sends.
  Fix: the CopyPackageVersions handler's selector validation message.
  Traces: codeartifact-copy-package-versions-version-selector-validation#task#5 (cluster also covers task#6).

Cause 5 of 5 -- ListPackageVersionDependencies: ResourceNotFoundException carries internal identifiers:
  AWS: an absent package coordinate is reported as 404 ResourceNotFoundException whose message names the coordinate in customer terms -- "The <format> package '<package>' with namespace '<namespace>' does not exist in repository '<repository>'." -- with resourceId set to the package name and resourceType set to the enum value `package`. Smithy: ResourceNotFoundException { message (required), resourceId, resourceType -> ResourceType enum [domain, repository, package, package-version, asset] }, httpError 404.
  Emulator: same 404, but message "Package version not found in repo. repoId = '<internal uuid>', packageCoordinate = 'PackageVersionCoordinateEntity{name=..., type=GENERIC, namespace=..., version=..., displayName=...}'.", resourceId set to the '<namespace>/<package>/<version>' display string, and resourceType set to `package-version`.
  Why: the message leaks an internal entity dump and an internal repository id instead of the repository/package names the caller sent, and resourceId/resourceType are the fields SDK error handlers switch on -- a caller keying on resourceType == package mis-routes, and the message is unusable for display. (The internal uuid and the version string are per-run/request values filling the template; the requirement is the template and the resourceId/resourceType choice.)
  Fix: the ResourceNotFoundException construction in the ListPackageVersionDependencies handler (and the shared package-coordinate not-found error builder it uses).
  Traces: codeartifact-list-package-version-dependencies-absent-coordinates#task#4 (cluster also covers codeartifact-list-package-version-dependencies-version-length-bound#task#5).

No open codeartifact issue covers these: the existing ones concern external-connection ingestion, PublishPackageVersion digest handling, GetRepositoryEndpoint URL shape, failedVersions errorMessage, AssociateExternalConnection 404 text and the ListRepositories stub.

## Evidence
Replay of trace set simparity-wire-aws-v1 -- 5 mismatch clusters:
1. codeartifact-get-package-version-readme-request-validation#task#5 GetPackageVersionReadme: status expected 400, got 404; $.message expected "'namespace' is required when 'format' is 'generic'.", got "The generic package 'widget' does not exist in repository 'sim2real-probe-ca-repo-84ed85bc'."; x-amzn-errortype got 'ResourceNotFoundException' where a ValidationException envelope was expected.
2. codeartifact-list-package-version-assets-request-validation#task#5 ListPackageVersionAssets: status expected 400, got 404; same expected message; got "The generic package 'widget' does not exist in repository 'sim2real-probe-ca-repo-7c643537'."; x-amzn-errortype 'ResourceNotFoundException'.
3. codeartifact-sub-package-group-listing-validation#task#7 ListSubPackageGroups: status expected 400, got 404; $.message expected "1 validation error detected: Value '/generic/sim2real-ns-5f4cad35/x' at 'packageGroup' failed to satisfy constraint: Pattern cannot end with 'x'. Pattern must end with one of the following match characters: *~$", got "Package Group not found not found. Package Group '/generic/sim2real-ns-5f4cad35/x' in domain sim2real-probe-casub-bd4a95a8 owned by account 000000000000 does not exist"; x-amzn-errortype 'ResourceNotFoundException'.
4. codeartifact-copy-package-versions-version-selector-validation#task#5 CopyPackageVersions: 400 -> 400; $.message expected "1 validation error detected: Must provide either version list or version revision map.", got "either versions or versionRevisions must be specified to name the package versions to copy."
5. codeartifact-list-package-version-dependencies-absent-coordinates#task#4 ListPackageVersionDependencies: 404 -> 404; $.message expected "The generic package 'widget' with namespace 'examples' does not exist in repository 'sim2real-probe-ca-repo-7c94eaac'.", got "Package version not found in repo. repoId = '53b65112-34c7-89ca-de02-39e9a1824331', packageCoordinate = 'PackageVersionCoordinateEntity{name=widget, type=GENERIC, namespace=examples, version=9.9.9, displayName=examples/widget/9.9.9}'."; $.resourceId expected 'widget', got 'examples/widget/9.9.9'; $.resourceType expected 'package', got 'package-version'.

## Steps to Reproduce
1. GET /v1/package/version/readme with format=generic and NO namespace against an existing domain/repository (fixture codeartifact-get-package-version-readme-request-validation, step task#5): emulator answers 404 ResourceNotFoundException instead of 400 ValidationException "'namespace' is required when 'format' is 'generic'."
2. POST /v1/package/version/assets with the same shape (codeartifact-list-package-version-assets-request-validation#task#5): same substitution.
3. POST /v1/package-groups/sub-groups with package-group='/generic/<ns>/x' (a pattern not ending in * ~ or $) -- codeartifact-sub-package-group-listing-validation#task#7: emulator answers 404 instead of the 400 pattern-terminator ValidationException.
4. POST /v1/package/versions/copy with neither versions nor versionRevisions (codeartifact-copy-package-versions-version-selector-validation#task#5): 400 carries the emulator's own wording.
5. POST /v1/package/version/dependencies for a package version that does not exist (codeartifact-list-package-version-dependencies-absent-coordinates#task#4): inspect message, resourceId and resourceType in the 404 body.
