Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-allowed-repositories-domain-and-owner-length-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-allowed-repositories-domain-and-owner-length-edges codeartifact-allowed-repositories-next-token-length codeartifact-allowed-repositories-origin-restriction-type-enum-edge codeartifact-associated-packages-domain-and-owner-length-edges codeartifact-list-package-groups-domain-and-owner-length-edges codeartifact-list-package-versions-domain-and-owner-length-bounds codeartifact-list-package-versions-status-filter-enum codeartifact-list-packages-domain-and-owner-length-edge codeartifact-list-repositories-in-domain-administrator-account-length-bound codeartifact-list-repositories-in-domain-name-and-owner-length-edge codeartifact-list-repositories-prefix-length-bound
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|ListAllowedRepositoriesForGroup|4xx->4xx|$.message
Issue-Key: codeartifact|ListAssociatedPackages|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageGroups|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersions|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackages|4xx->4xx|$.message
Issue-Key: codeartifact|ListRepositoriesInDomain|4xx->4xx|$.message
Issue-Key: codeartifact|ListRepositories|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact list operations order the ValidationException length and pattern clauses backwards

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAllowedRepositoriesForGroup

## Description
On every CodeArtifact LIST operation, a request member that violates BOTH its @length and its @pattern constraint is refused 400 ValidationException with the two violation clauses in the wrong order: pattern clause first, length clause second, where AWS emits the length clause first. Seven causes, one per operation/fixture below; the same defect reached through seven different operation inputs and three different member shapes (DomainName, AccountId, RepositoryName), each needing its own re-replay.

Shared rule (applies to every cause): AWS: the validation envelope is 'N validation errors detected: ' followed by one clause per failed constraint, joined by '; ', length clause BEFORE pattern clause. Clause text is fixed - "Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>" and "... Member must satisfy regular expression pattern: <pattern>" - with the value and member name taken from the request and the max/pattern from the model. Emulator: same 400, same clause texts, reversed order. Fix: the shared input-constraint validator in the centralized request walk (deserialize -> validate -> handle) of the codeartifact crate that composes the multi-violation message. Resolved issue 20261209T220620Z-codeartifact-validationexception-messages-diverge-from-aws-wording is closed and does not cover clause ordering; open issue 20261209T220620Z-codeartifact-request-validation-is-skipped-or-mis-scoped.md owns different steps.

Cause 1 of 7: ListAllowedRepositoriesForGroup, member 'domain'.
AWS: Smithy DomainName @length(min 2, max 50), @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException httpError 400; length clause then pattern clause.
Emulator: pattern clause then length clause.
Why: a client reading or asserting on the first reported violation is told the value has the wrong character set when AWS tells it the value is too long.
Fix: as the shared rule.
Traces: codeartifact-allowed-repositories-domain-and-owner-length-edges#task#4.

Cause 2 of 7: ListAssociatedPackages, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-associated-packages-domain-and-owner-length-edges#task#3.

Cause 3 of 7: ListPackageGroups, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-list-package-groups-domain-and-owner-length-edges#task#3.

Cause 4 of 7: ListPackageVersions, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-list-package-versions-domain-and-owner-length-bounds#task#5.

Cause 5 of 7: ListPackages, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-list-packages-domain-and-owner-length-edge#task#3.

Cause 6 of 7: ListRepositoriesInDomain, member 'administratorAccount'.
AWS: Smithy AccountId @length(min 12, max 12), @pattern ^[0-9]{12}$; a 13-digit value fails both, and AWS reports 'Member must have length less than or equal to 12' before 'Member must satisfy regular expression pattern: [0-9]{12}'.
Emulator: the two clauses are reversed.
Why/Fix: as cause 1.
Traces: codeartifact-list-repositories-in-domain-administrator-account-length-bound#task#4.

Cause 7 of 7: ListRepositories, member 'repositoryPrefix'.
AWS: Smithy RepositoryName @length(min 2, max 100), @pattern ^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$; AWS reports 'Member must have length less than or equal to 100' before the pattern clause.
Emulator: reversed.
Why/Fix: as cause 1.
Traces: codeartifact-list-repositories-prefix-length-bound#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Status matches (400); only $.message diverges, and only in clause order.

Expected (AWS recording, template, domain causes): "2 validation errors detected: Value '<v>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50; Value '<v>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]"
Actual (emulator): the same two clauses with the pattern clause first.

For ListRepositoriesInDomain the member is 'administratorAccount' with max 12 and pattern [0-9]{12}; for ListRepositories the member is 'repositoryPrefix' with max 100 and pattern [A-Za-z0-9][A-Za-z0-9._\-]{1,99}. (Recorded instances used values such as '1234567890123' and a 101-character prefix; those fill the template, they are not part of it.)

Per-cause divergence keys reported by the replay:
- service=codeartifact|ListAllowedRepositoriesForGroup|status=400->400|keys=$.message (codeartifact-allowed-repositories-domain-and-owner-length-edges#task#4, #task#5; codeartifact-allowed-repositories-next-token-length#task#6; codeartifact-allowed-repositories-origin-restriction-type-enum-edge#task#4, #task#5)
- service=codeartifact|ListAssociatedPackages|status=400->400|keys=$.message (codeartifact-associated-packages-domain-and-owner-length-edges#task#3, #task#4)
- service=codeartifact|ListPackageGroups|status=400->400|keys=$.message (codeartifact-list-package-groups-domain-and-owner-length-edges#task#3, #task#4)
- service=codeartifact|ListPackageVersions|status=400->400|keys=$.message (codeartifact-list-package-versions-domain-and-owner-length-bounds#task#5, #task#7; codeartifact-list-package-versions-status-filter-enum#task#8, #task#9)
- service=codeartifact|ListPackages|status=400->400|keys=$.message (codeartifact-list-packages-domain-and-owner-length-edge#task#3, #task#4)
- service=codeartifact|ListRepositoriesInDomain|status=400->400|keys=$.message (codeartifact-list-repositories-in-domain-administrator-account-length-bound#task#4, #task#5; codeartifact-list-repositories-in-domain-name-and-owner-length-edge#task#3, #task#4)
- service=codeartifact|ListRepositories|status=400->400|keys=$.message (codeartifact-list-repositories-prefix-length-bound#task#4)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay codeartifact-allowed-repositories-domain-and-owner-length-edges step task#4: call ListAllowedRepositoriesForGroup with a 'domain' longer than 50 characters that also fails the domain pattern.
3. Read $.message of the 400 response: the pattern clause precedes the length clause; the recording has the length clause first.
4. Repeat for each cause's fixture/step above, including the administratorAccount (ListRepositoriesInDomain) and repositoryPrefix (ListRepositories) members.
